//! Compile an Ungrammar rule tree into an acyclic nondeterministic automaton.
//!
//! Each graph node is either a token (literal or Rhai marker), a stop, or an
//! instruction that advances without consuming a token (an epsilon edge).
//! Epsilon edges model alternatives, capture boundaries, and repetition
//! metadata. For example, `('a' | 'b') 'c'` has two edges out of a fork for
//! `a` and `b`, then both join at the *same* `c` instruction. Choices change
//! which route is taken, not how many copies of the rest of the rule exist.
//!
//! The validator explores reachable sets of positions for each starting
//! keyword. This is a bounded subset construction used only to check the
//! graph, not to emit a separate parser state for every set or every path.
//! The generated parser walks the original graph directly.

use std::collections::{BTreeMap, BTreeSet};

use super::{rust_identifier, GeneratedRule, Repetitions};

const MAX_GRAPH_NODES: usize = 65_536;
const MAX_RULE_DEPTH: usize = 256;
const MAX_DECISIONS: usize = 16_384;
const MAX_ANALYSIS_STEPS: usize = 1_000_000;

include!("instructions.rs");

// Each pair is a token or accept instruction and the number of paths reaching
// it on the same input prefix (1 or 2, where 2 means "ambiguous if accepted").
// Descending instruction order makes frontiers canonical for `seen`.
type Frontier = Vec<(usize, u8)>;

pub(super) struct Keyword {
    text: String,
    owners: Vec<usize>,
}

#[derive(Default)]
pub(super) struct Graph {
    nodes: Vec<Instruction<String, Vec<usize>>>,
    tokens: Vec<String>,
    token_ids: BTreeMap<String, usize>,
    roots: Vec<usize>,
    raw_nodes: Vec<bool>,
}

impl Graph {
    pub(super) fn compile(
        grammar: &ungrammar::Grammar,
        repetitions: &Repetitions,
    ) -> Result<(Self, Vec<GeneratedRule>, Vec<Keyword>), String> {
        let mut graph = Self::default();
        let mut rules = Vec::new();
        let mut names = BTreeSet::new();
        // A shared keyword has one Rhai registration. Validate its rules
        // together from the successors of the already matched keyword.
        let mut keywords = BTreeMap::<usize, (Vec<usize>, Frontier)>::new();
        let mut budget = Budget::default();

        for node in grammar.iter() {
            let data = &grammar[node];
            if repetitions.contains_key(&data.name) {
                continue;
            }
            let name = rust_identifier(&data.name);
            if !names.insert(name.clone()) {
                return Err(format!(
                    "rule names including `{}` map to the same Rust identifier `{name}`",
                    data.name
                ));
            }
            // An accept instruction carries the handler index, so a combined
            // registration dispatches to the rule that actually matched.
            let owner = rules.len();
            let end = graph.push(Instruction::Accept(owner))?;
            let root = graph
                .lower(
                    grammar,
                    repetitions,
                    &data.rule,
                    &data.name,
                    end,
                    &mut vec![node],
                    0,
                )
                .map_err(|error| format!("rule `{}`: {error}", data.name))?;
            graph.roots.push(root);
            let raw = graph.raw_nodes[root];
            let first = graph.closure([(root, 1)], &mut budget)?;
            let mut first_tokens = BTreeSet::new();
            for (position, count) in first {
                let Instruction::Token(token, next) = graph.nodes[position] else {
                    return Err(format!(
                        "rule `{}` has an empty custom-syntax variant",
                        data.name
                    ));
                };
                if marker(&graph.tokens[token]) {
                    return Err(format!(
                        "rule `{}` cannot begin with a Rhai marker; use a literal keyword or identifier",
                        data.name
                    ));
                }
                let (owners, seeds) = keywords.entry(token).or_default();
                if first_tokens.insert(token) {
                    owners.push(owner);
                }
                seeds.push((next, count));
            }
            rules.push(GeneratedRule {
                name: data.name.clone(),
                raw,
            });
        }

        if rules.is_empty() {
            return Err("grammar contains no rules".into());
        }
        let keywords = keywords
            .into_iter()
            .map(|(token, (owners, seeds))| {
                let text = &graph.tokens[token];
                if owners.iter().any(|&owner| rules[owner].raw) {
                    if owners.len() != 1 {
                        return Err(format!(
                            "keyword `{text}`: raw syntax cannot share a keyword with another rule"
                        ));
                    }
                    graph
                        .validate_raw_sequence(seeds.clone(), &mut budget)
                        .map_err(|error| format!("keyword `{text}`: {error}"))?;
                }
                graph
                    .validate(seeds, &mut budget)
                    .map_err(|error| format!("keyword `{text}`: {error}"))?;
                let name = rust_identifier(text);
                if owners.len() > 1 && !names.insert(name.clone()) {
                    return Err(format!(
                        "keyword `{text}` conflicts with generated registration name `{name}`"
                    ));
                }
                Ok(Keyword {
                    text: text.clone(),
                    owners,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok((graph, rules, keywords))
    }

    fn push(&mut self, instruction: Instruction<String, Vec<usize>>) -> Result<usize, String> {
        let index = self.nodes.len();
        if index == MAX_GRAPH_NODES {
            return Err(format!(
                "grammar exceeds the {MAX_GRAPH_NODES}-node syntax graph limit"
            ));
        }
        let raw = match &instruction {
            Instruction::Token(token, next) => {
                self.tokens[*token] == "$raw$" || self.raw_nodes[*next]
            }
            other => other.epsilon().map_or(false, |children| {
                children.iter().any(|&child| self.raw_nodes[child])
            }),
        };
        self.nodes.push(instruction);
        self.raw_nodes.push(raw);
        Ok(index)
    }

    fn validate_raw_sequence(&self, seeds: Frontier, budget: &mut Budget) -> Result<(), String> {
        let mut frontier = self.closure(seeds, budget)?;
        let mut previous_marker = false;
        loop {
            if frontier.len() != 1 || frontier[0].1 != 1 {
                return Err(
                    "raw syntax requires a fixed sequence without alternatives or optional clauses"
                        .into(),
                );
            }
            match self.nodes[frontier[0].0] {
                Instruction::Accept(_) => return Ok(()),
                Instruction::Token(token, next) => {
                    let text = self.tokens[token].as_str();
                    if text == "$raw$" && previous_marker {
                        return Err("`$raw$` must follow a literal, not another marker".into());
                    }
                    previous_marker = marker(text);
                    frontier = self.closure([(next, 1)], budget)?;
                }
                _ => unreachable!("closure contains only tokens and accepting nodes"),
            }
        }
    }

    // Build backwards: `next` is the continuation after this rule, and the
    // return value is its entry instruction. This gives alternatives a shared
    // suffix and makes every edge point to a lower index, including repeat
    // exits. No recursion through the graph is needed to walk epsilon edges.
    fn lower(
        &mut self,
        grammar: &ungrammar::Grammar,
        repetitions: &Repetitions,
        rule: &ungrammar::Rule,
        label: &str,
        next: usize,
        stack: &mut Vec<ungrammar::Node>,
        depth: usize,
    ) -> Result<usize, String> {
        use ungrammar::Rule;
        if depth == MAX_RULE_DEPTH {
            return Err(format!(
                "grammar nesting exceeds the {MAX_RULE_DEPTH}-level syntax graph limit"
            ));
        }
        let depth = depth + 1;
        match rule {
            Rule::Token(token) => {
                let text = &grammar[*token].name;
                if text.len() > 1 && text.starts_with('$') && text.ends_with('$') && !marker(text) {
                    return Err(format!(
                        "unsupported Rhai marker `{text}`; supported markers are `$ident$`, `$expr$`, `$block$`, and `$raw$`"
                    ));
                }
                let token = *self.token_ids.entry(text.clone()).or_insert_with(|| {
                    let index = self.tokens.len();
                    self.tokens.push(text.clone());
                    index
                });
                self.push(Instruction::Token(token, next))
            }
            Rule::Seq(children) => children.iter().rev().try_fold(next, |next, child| {
                self.lower(grammar, repetitions, child, label, next, stack, depth)
            }),
            Rule::Alt(children) => {
                let mut entries = Vec::with_capacity(children.len());
                for (choice, child) in children.iter().enumerate() {
                    let entry =
                        self.lower(grammar, repetitions, child, label, next, stack, depth)?;
                    entries.push(self.push(Instruction::Branch(
                        label.into(),
                        format!("alt_{choice}"),
                        entry,
                    ))?);
                }
                self.push(Instruction::Fork(entries))
            }
            Rule::Opt(child) => {
                let entry = self.lower(grammar, repetitions, child, label, next, stack, depth)?;
                self.push(Instruction::Fork(vec![entry, next]))
            }
            Rule::Rep(_) => {
                Err("unbounded `*` repetition; use a bounded repeat such as `{1,3}`".into())
            }
            Rule::Labeled { label: name, rule } => {
                // A label on a choice names a branch rather than capturing
                // the consumed segments. Other labels delimit a capture.
                let choice = match rule.as_ref() {
                    Rule::Alt(_) => true,
                    Rule::Node(node) => repetitions
                        .get(&grammar[*node].name)
                        .map_or(false, |&(min, max)| min > 0 && min < max),
                    _ => false,
                };
                if choice {
                    self.lower(grammar, repetitions, rule, name, next, stack, depth)
                } else {
                    let end = self.push(Instruction::Close(name.clone(), next))?;
                    let entry = self.lower(grammar, repetitions, rule, label, end, stack, depth)?;
                    self.push(Instruction::Open(entry))
                }
            }
            Rule::Node(node) => {
                let data = &grammar[*node];
                if stack.contains(node) {
                    return Err(format!(
                        "recursive node reference `{}` is unsupported",
                        data.name
                    ));
                }
                stack.push(*node);
                let result = if let Some(&(min, max)) = repetitions.get(&data.name) {
                    let first = min.max(1);
                    let branch = max > first;
                    let mut entry = next;
                    // At each count, make one edge to the next occurrence and,
                    // when allowed, one exit to the shared continuation. A
                    // `{1,3}` has one required copy and two possible extra
                    // copies, not separate chains of lengths 1, 2, and 3.
                    for count in (0..=max).rev() {
                        if count < max {
                            let nodes_before = self.nodes.len();
                            entry = self.lower(
                                grammar,
                                repetitions,
                                &data.rule,
                                label,
                                entry,
                                stack,
                                depth,
                            )?;
                            // A fixed repetition of a no-op body has no graph
                            // effect. Avoid an unbounded loop if lowering such
                            // a body does not consume the graph-node budget.
                            if min == max && self.nodes.len() == nodes_before {
                                break;
                            }
                        }
                        if count < min {
                            continue;
                        }
                        // The count is only known at the exit; the decoder
                        // reserves its place before any nested choices.
                        let stop = if branch {
                            let choice = (count > 0).then(|| format!("alt_{}", count - first));
                            self.push(Instruction::RepeatEnd(label.into(), choice, next))?
                        } else {
                            next
                        };
                        entry = if count == max {
                            stop
                        } else {
                            self.push(Instruction::Fork(vec![entry, stop]))?
                        };
                    }
                    if branch {
                        self.push(Instruction::RepeatStart(entry))
                    } else {
                        Ok(entry)
                    }
                } else {
                    self.lower(
                        grammar,
                        repetitions,
                        &data.rule,
                        &data.name,
                        next,
                        stack,
                        depth,
                    )
                };
                stack.pop();
                result
            }
        }
    }

    fn closure(
        &self,
        seeds: impl IntoIterator<Item = (usize, u8)>,
        budget: &mut Budget,
    ) -> Result<Frontier, String> {
        let mut pending = BTreeMap::new();
        let mut frontier = Vec::new();
        for (index, count) in seeds {
            budget.step()?;
            add_count(&mut pending, index, count);
        }
        // Follow only epsilon edges until another token or the end of the
        // rule. Descending order visits every predecessor before its target,
        // so we can merge counts and process each instruction once here.
        while let Some((index, count)) = pending.pop_last() {
            budget.step()?;
            match self.nodes[index].epsilon() {
                Some(children) => {
                    for &child in children {
                        budget.step()?;
                        add_count(&mut pending, child, count);
                    }
                }
                None => frontier.push((index, count)),
            }
        }
        Ok(frontier)
    }

    // Explore a frontier once per keyword. Different consumed prefixes can
    // have the same frontier and path counts and therefore the same futures.
    fn validate(&self, seeds: Frontier, budget: &mut Budget) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        let mut pending = Vec::new();
        let start = self.closure(seeds, budget)?;
        seen.insert(start.clone());
        pending.push(start);
        while let Some(frontier) = pending.pop() {
            budget.decisions += 1;
            if budget.decisions > MAX_DECISIONS {
                return Err(format!(
                    "grammar exceeds the {MAX_DECISIONS}-state lookahead analysis limit"
                ));
            }
            let mut end_count = 0;
            let mut next = BTreeMap::<_, Frontier>::new();
            // Multiple edges asking Rhai for the same token are compatible:
            // follow them together and defer the choice. Two routes accepting
            // *now* are ambiguous even if their captures would be identical.
            for (index, count) in frontier {
                match self.nodes[index] {
                    Instruction::Token(token, next_index) => {
                        next.entry(self.tokens[token].as_str())
                            .or_default()
                            .push((next_index, count));
                    }
                    Instruction::Accept(_) => end_count += usize::from(count),
                    _ => unreachable!("epsilon closure contains only tokens and accepting nodes"),
                }
            }
            if end_count > 1 {
                return Err("ambiguous duplicate pattern".into());
            }
            self.validate_lookahead(next.keys().copied(), end_count == 1)?;
            for seeds in next.into_values() {
                let dest = self.closure(seeds, budget)?;
                if seen.insert(dest.clone()) {
                    pending.push(dest);
                }
            }
        }
        Ok(())
    }

    fn validate_lookahead<'a>(
        &self,
        tokens: impl Iterator<Item = &'a str> + Clone,
        complete: bool,
    ) -> Result<(), String> {
        // Unlike shared edges for one token, two different parse operations
        // must be distinguishable before Rhai consumes anything. `$expr$`
        // has no useful single-token discriminator; a block starts with `{`.
        let markers: Vec<_> = tokens.clone().filter(|token| marker(token)).collect();
        let overlap = markers.iter().any(|&operation| {
            tokens.clone().any(|token| match (operation, token) {
                (a, b) if a == b => false,
                ("$expr$" | "$raw$", _) => true,
                ("$block$", "{") => true,
                ("$ident$", literal) if !marker(literal) => literal
                    .chars()
                    .next()
                    .map_or(true, |ch| ch.is_alphabetic() || ch == '_'),
                _ => false,
            })
        });
        if overlap || (complete && !markers.is_empty()) {
            return Err("ambiguous grammar: marker overlaps another branch or a completed syntax; one-token lookahead cannot distinguish them".into());
        }
        // At an accepting position, don't steal tokens that could continue
        // the surrounding Rhai expression instead of the custom syntax.
        if complete
            && tokens.into_iter().any(|token| {
                matches!(
                    token,
                    "." | "?."
                        | "["
                        | "("
                        | "+"
                        | "-"
                        | "*"
                        | "/"
                        | "%"
                        | "**"
                        | "=="
                        | "!="
                        | "<"
                        | ">"
                        | "<="
                        | ">="
                        | "&&"
                        | "||"
                        | "&"
                        | "|"
                        | "^"
                        | "<<"
                        | ">>"
                        | "??"
                        | "in"
                )
            })
        {
            return Err("ambiguous grammar: a branch continuation overlaps ordinary Rhai postfix or operator syntax".into());
        }
        Ok(())
    }

    pub(super) fn render(
        &self,
        rules: &[GeneratedRule],
        keywords: &[Keyword],
        rhai_crate: &str,
    ) -> String {
        use std::fmt::Write;
        let mut output = format!("// Generated by rhai-syntax-gen; do not edit.\nuse {rhai_crate} as __rhai_syntax_gen_rhai;\n");
        // Emit the same instruction layout used by validation, with borrowed
        // literals and edge slices. There is only one graph and interpreter
        // per module; the registrations select their entry points.
        output.push_str(include_str!("types.rs"));
        output.push_str(include_str!("instructions.rs"));
        output.push_str(include_str!("runtime.rs"));
        writeln!(output, "\nconst TOKENS: &[&str] = &{:?};", self.tokens).unwrap();
        // Rule names by owner index, for the `main` branch of a match with no choices.
        let names = rules.iter().map(|rule| &rule.name).collect::<Vec<_>>();
        writeln!(output, "const RULE_NAMES: &[&str] = &{names:?};").unwrap();
        output.push_str("const GRAPH: &[SyntaxInstruction] = &{\nuse Instruction::*;\n[\n");
        for node in &self.nodes {
            if let Instruction::Fork(children) = node {
                writeln!(output, "Fork(&{children:?}),").unwrap();
            } else {
                writeln!(output, "{node:?},").unwrap();
            }
        }
        output.push_str("]\n};\n");
        // A caller can register one rule by itself or register all rules
        // sharing a keyword with the combined entry point.
        for (owner, rule) in rules.iter().enumerate() {
            let selected = keywords
                .iter()
                .filter(|keyword| keyword.owners.contains(&owner));
            self.render_registration(
                &mut output,
                &rust_identifier(&rule.name),
                &[owner],
                rules,
                selected,
            );
        }
        for keyword in keywords.iter().filter(|keyword| keyword.owners.len() > 1) {
            self.render_registration(
                &mut output,
                &rust_identifier(&keyword.text),
                &keyword.owners,
                rules,
                std::iter::once(keyword),
            );
        }
        output
    }

    fn render_registration<'a>(
        &self,
        output: &mut String,
        name: &str,
        owners: &[usize],
        rules: &[GeneratedRule],
        keywords: impl Iterator<Item = &'a Keyword>,
    ) {
        use std::fmt::Write;
        let mut generics = owners
            .iter()
            .map(|index| format!("H{index}"))
            .collect::<Vec<_>>();
        let mut args = owners
            .iter()
            .map(|index| format!("handler_{index}: H{index}"))
            .collect::<Vec<_>>();
        for &index in owners {
            if rules[index].raw {
                generics.push(format!("R{index}"));
                args.push(format!("raw_{index}: R{index}"));
            }
        }
        let generics = generics.join(", ");
        let args = args.join(", ");
        writeln!(output, "\npub fn register_{name}<{generics}>(engine: &mut Engine, {args}) -> Result<(), ParseError>\nwhere").unwrap();
        for index in owners {
            writeln!(output, "H{index}: for<'a> Fn(&mut EvalContext, SyntaxCaptures<'a>) -> RhaiResult + Send + Sync + 'static,").unwrap();
            if rules[*index].raw {
                writeln!(
                    output,
                    "R{index}: Fn(&mut String, char) -> bool + Send + Sync + 'static,"
                )
                .unwrap();
            }
        }
        output.push_str("{\n");
        for index in owners {
            writeln!(
                output,
                "let handler_{index} = Shared::new(handler_{index});"
            )
            .unwrap();
            if rules[*index].raw {
                writeln!(output, "let raw_{index} = Shared::new(raw_{index});").unwrap();
            }
        }
        for keyword in keywords {
            let selected = owners
                .iter()
                .copied()
                .filter(|owner| keyword.owners.contains(owner))
                .collect::<Vec<_>>();
            let roots = selected
                .iter()
                .map(|&owner| self.roots[owner])
                .collect::<Vec<_>>();
            output.push_str("{\n");
            for index in &selected {
                writeln!(
                    output,
                    "let handler_{index} = Shared::clone(&handler_{index});"
                )
                .unwrap();
            }
            let keyword = &keyword.text;
            if rules[selected[0]].raw {
                let index = selected[0];
                writeln!(output, "let raw_{index} = Shared::clone(&raw_{index});\nlet parse = syntax_raw_parser(engine, {keyword:?}, &{roots:?}, move |text, ch| raw_{index}(text, ch))?;\nengine.register_custom_syntax_without_look_ahead_raw({keyword:?}, parse, false, move |context, inputs, state| {{\neval_syntax(context, inputs, state, |context, owner, captures| match owner {{").unwrap();
            } else {
                writeln!(output, "let parse = syntax_parser(engine, {keyword:?}, &{roots:?})?;\nengine.register_custom_syntax_with_state_raw({keyword:?}, parse, false, move |context, inputs, state| {{\neval_syntax(context, inputs, state, |context, owner, captures| match owner {{").unwrap();
            }
            for &index in &selected {
                writeln!(output, "{index} => handler_{index}(context, captures),").unwrap();
            }
            output.push_str("_ => Err(\"invalid custom syntax handler\".into()),\n})\n});\n}\n");
        }
        output.push_str("Ok(())\n}\n");
    }
}

fn add_count(pending: &mut BTreeMap<usize, u8>, node: usize, count: u8) {
    let total = pending.entry(node).or_default();
    *total = (*total + count).min(2);
}

#[derive(Default)]
struct Budget {
    // Shared across keywords: several individually modest rule sets can
    // otherwise add up to unbounded validation work for one grammar.
    decisions: usize,
    steps: usize,
}

impl Budget {
    fn step(&mut self) -> Result<(), String> {
        self.steps += 1;
        if self.steps > MAX_ANALYSIS_STEPS {
            Err(format!(
                "grammar exceeds the {MAX_ANALYSIS_STEPS}-step lookahead analysis limit"
            ))
        } else {
            Ok(())
        }
    }
}
