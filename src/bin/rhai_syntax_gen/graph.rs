//! Compile an Ungrammar rule tree into a non-deterministic automaton.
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
//! Validation and emission share repeat bodies. Validation saturates unbounded
//! counters at their minimum, giving them a finite set of future behaviors.

use std::collections::{BTreeMap, BTreeSet};

use super::{rust_identifier, GeneratedRule, RepeatSpec, Repetitions};

const MAX_GRAPH_NODES: usize = 65_536;
const MAX_RULE_DEPTH: usize = 256;
const MAX_DECISIONS: usize = 16_384;
const MAX_ANALYSIS_STEPS: usize = 1_000_000;

include!("instructions.rs");

impl<Text, Edges: AsRef<[usize]>> Instruction<Text, Edges> {
    fn epsilon(&self) -> Option<&[usize]> {
        match self {
            Self::Fork { children } => Some(children.as_ref()),
            Self::Open { next } | Self::Close { next, .. } | Self::Branch { next, .. } => {
                Some(std::slice::from_ref(next))
            }
            Self::Token { .. }
            | Self::Accept { .. }
            | Self::RepeatStart { .. }
            | Self::RepeatEnd { .. } => None,
        }
    }
}

// A state is (instruction, active repeats), with repeat entries (start, count)
// in outer-to-inner order. Bounded counters are exact; unbounded counters are
// saturated at their minimum. Captures/branch labels are not part of identity:
// ambiguity is about accepted token paths, even if their metadata differs.
type State = (usize, Vec<(usize, usize)>);

// Each entry also counts routes reaching that state on the same consumed
// prefix. One is unique; two means "ambiguous if any suffix accepts". Counts
// greater than two convey no additional information and are saturated.
type Frontier = Vec<(State, u8)>;

/// Registration metadata grouped by a starting literal token.
pub(super) struct Keyword {
    /// Literal token that Rhai uses as the custom-syntax registration key.
    text: String,
    /// Rule indices whose first literal token is `text`.
    owners: Vec<usize>,
    /// Rust name for the combined registration function, when needed.
    registration_name: String,
}

/// Compiled grammar graph, token table, and fixed-sequence specializations.
#[derive(Default)]
pub(super) struct Graph {
    /// Lowered grammar instructions. Repeat bodies are shared and may loop.
    nodes: Vec<Instruction<String, Vec<usize>>>,
    /// Unique literal and marker strings referenced by `nodes`.
    tokens: Vec<String>,
    /// Reverse lookup used to reuse token-table entries while lowering.
    token_ids: BTreeMap<String, usize>,
    /// Entry instruction for each generated rule, in handler-index order.
    roots: Vec<usize>,
    /// Whether a node can reach a raw-text instruction.
    raw_nodes: Vec<bool>,
    /// Precomputed parser and capture records for eligible fixed sequences.
    sequences: Vec<Option<(Vec<String>, String)>>,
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
            let end = graph.push(Instruction::Accept { owner })?;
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
            // A keyword can itself be inside a repeat. Carry its counter
            // stack into the successor seeds; Rhai consumes the keyword before
            // calling the generated parser, but the grammar still contains it.
            let first = graph.closure([((root, Vec::new()), 1)], &mut budget)?;
            let mut first_tokens = BTreeSet::new();
            for (position, count) in first {
                let Instruction::Token { token, next } = graph.nodes[position.0] else {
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
                seeds.push(((next, position.1), count));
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
                let mut registration_name = rust_identifier(text);
                if owners.len() > 1 && !names.insert(registration_name.clone()) {
                    let base = registration_name;
                    let mut suffix = 0;
                    loop {
                        suffix += 1;
                        let candidate = if suffix == 1 {
                            format!("{base}_keyword")
                        } else {
                            format!("{base}_keyword_{suffix}")
                        };
                        if names.insert(candidate.clone()) {
                            registration_name = candidate;
                            break;
                        }
                    }
                }
                Ok(Keyword {
                    text: text.clone(),
                    owners,
                    registration_name,
                })
            })
            .collect::<Result<_, String>>()?;
        // Validation is shared by both execution paths. Only afterward may a
        // fixed rule bypass the graph with static token/capture tables.
        graph.sequences = graph
            .roots
            .iter()
            .map(|&root| graph.sequence(root))
            .collect();
        Ok((graph, rules, keywords))
    }

    fn push(&mut self, instruction: Instruction<String, Vec<usize>>) -> Result<usize, String> {
        let index = self.nodes.len();
        if index == MAX_GRAPH_NODES {
            return Err(format!(
                "grammar exceeds the {MAX_GRAPH_NODES}-node syntax graph limit"
            ));
        }
        // Lowering ordinary edges backwards makes their children's raw flags
        // available here. Repeat back-edges are the exception: repeat() fills
        // the reserved start node and its flag after lowering the shared body.
        let raw = match &instruction {
            Instruction::Token { token, next } => {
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
            match self.nodes[frontier[0].0 .0] {
                Instruction::Accept { .. } => return Ok(()),
                Instruction::Token { token, next } => {
                    let text = self.tokens[token].as_str();
                    if text == "$raw$" && previous_marker {
                        return Err("`$raw$` must follow a literal, not another marker".into());
                    }
                    previous_marker = marker(text);
                    frontier = self.closure([((next, frontier[0].0 .1.clone()), 1)], budget)?;
                }
                _ => unreachable!("closure contains only tokens and accepting nodes"),
            }
        }
    }

    // Build backwards from the shared continuation. Repeat bodies loop through
    // a counter instruction rather than copying their continuation.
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
                self.push(Instruction::Token { token, next })
            }
            Rule::Seq(children) => children.iter().rev().try_fold(next, |next, child| {
                self.lower(grammar, repetitions, child, label, next, stack, depth)
            }),
            Rule::Alt(children) => {
                let mut entries = Vec::with_capacity(children.len());
                for (choice, child) in children.iter().enumerate() {
                    let entry =
                        self.lower(grammar, repetitions, child, label, next, stack, depth)?;
                    entries.push(self.push(Instruction::Branch {
                        label: label.into(),
                        choice,
                        next: entry,
                    })?);
                }
                self.push(Instruction::Fork { children: entries })
            }
            Rule::Opt(child) => {
                let entry = self.lower(grammar, repetitions, child, label, next, stack, depth)?;
                self.push(Instruction::Fork {
                    children: vec![entry, next],
                })
            }
            Rule::Rep(body) => self.repeat(
                grammar,
                repetitions,
                body,
                label,
                &RepeatSpec {
                    min: 0,
                    max: None,
                    separator: None,
                },
                next,
                stack,
                depth,
            ),
            Rule::Labeled { label: name, rule } => {
                // A label on a choice names a branch rather than capturing
                // the consumed segments. Positive, variable-count repeats use
                // that convention too. A zero-minimum repeat can capture an
                // empty group, so its outer label remains a capture boundary.
                let choice = match rule.as_ref() {
                    Rule::Alt(_) => true,
                    Rule::Node(node) => repetitions
                        .get(&grammar[*node].name)
                        .map_or(false, |repeat| {
                            repeat.min > 0 && repeat.max.map_or(true, |max| repeat.min < max)
                        }),
                    _ => false,
                };
                if choice {
                    self.lower(grammar, repetitions, rule, name, next, stack, depth)
                } else {
                    let end = self.push(Instruction::Close {
                        name: name.clone(),
                        next,
                    })?;
                    let entry = self.lower(grammar, repetitions, rule, label, end, stack, depth)?;
                    self.push(Instruction::Open { next: entry })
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
                let result = if let Some(repeat) = repetitions.get(&data.name) {
                    self.repeat(
                        grammar,
                        repetitions,
                        &data.rule,
                        label,
                        repeat,
                        next,
                        stack,
                        depth,
                    )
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

    fn repeat(
        &mut self,
        grammar: &ungrammar::Grammar,
        repetitions: &Repetitions,
        rule: &ungrammar::Rule,
        label: &str,
        repeat: &RepeatSpec,
        next: usize,
        stack: &mut Vec<ungrammar::Node>,
        depth: usize,
    ) -> Result<usize, String> {
        if repeat.max == Some(0) {
            return Ok(next);
        }
        // Reserve the start before lowering its body: the end must point back
        // to this exact node. `body: next` is only a placeholder, never emitted
        // or validated before it is replaced with the completed body entry.
        let start = self.push(Instruction::RepeatStart {
            label: label.into(),
            min: repeat.min,
            max: repeat.max,
            body: next,
            next,
        })?;
        let end = self.push(Instruction::RepeatEnd {
            start,
            next_iteration: next,
        })?;
        let body = self.lower(grammar, repetitions, rule, label, end, stack, depth)?;
        // A fixed repeat of a no-op body has no graph effect. In particular,
        // do not iterate a huge count just to rediscover the same empty path.
        if body == end && repeat.max == Some(repeat.min) {
            self.nodes.truncate(start);
            self.raw_nodes.truncate(start);
            return Ok(next);
        }
        // Any zero-consuming route through an unbounded body would allow
        // infinitely many iterations on one input prefix. Reject before
        // closure/ambiguity analysis, rather than relying on its work budget.
        if repeat.max.is_none() && self.nullable(body, end)? {
            return Err("unbounded repetition body can match empty input".into());
        }
        // Enter the body directly for the first item. Subsequent items pass
        // through the separator before returning to the same shared body.
        let mut next_iteration = body;
        if let Some(separator) = &repeat.separator {
            let token = *self.token_ids.entry(separator.clone()).or_insert_with(|| {
                let index = self.tokens.len();
                self.tokens.push(separator.clone());
                index
            });
            next_iteration = self.push(Instruction::Token {
                token,
                next: next_iteration,
            })?;
        }
        self.nodes[end] = Instruction::RepeatEnd {
            start,
            next_iteration,
        };
        self.nodes[start] = Instruction::RepeatStart {
            label: label.into(),
            min: repeat.min,
            max: repeat.max,
            body,
            next,
        };
        self.raw_nodes[start] = self.raw_nodes[body] || self.raw_nodes[next];
        Ok(start)
    }

    fn nullable(&self, body: usize, end: usize) -> Result<bool, String> {
        let mut budget = Budget::default();
        let mut pending = vec![(body, Vec::new())];
        let mut visited = BTreeSet::new();
        while let Some(state) = pending.pop() {
            budget.step()?;
            // The dedicated end is the target, not the whole rule's Accept.
            // Token/marker instructions have no epsilon successors, so this
            // walk proves that an iteration can finish without asking Rhai to
            // consume anything. Capture boundaries and nested repeat controls
            // are non-consuming edges too, not evidence of progress.
            if state.0 == end {
                return Ok(true);
            }
            if visited.insert(state.clone()) {
                if let Some(children) = self.epsilon(state) {
                    pending.extend(children);
                }
            }
        }
        Ok(false)
    }

    fn epsilon(&self, mut state: State) -> Option<Vec<State>> {
        match &self.nodes[state.0] {
            Instruction::RepeatStart {
                min,
                max,
                body,
                next,
                ..
            } => {
                let mut children = Vec::new();
                if *min == 0 {
                    children.push((*next, state.1.clone()));
                }
                if *max != Some(0) {
                    state.1.push((state.0, 0));
                    children.push((*body, state.1));
                }
                Some(children)
            }
            Instruction::RepeatEnd {
                start,
                next_iteration,
            } => {
                let Instruction::RepeatStart { min, max, next, .. } = self.nodes[*start] else {
                    unreachable!("repeat end points to its start");
                };
                // Every RepeatEnd was emitted by repeat() inside its matching
                // start/body pair. Nested ends pop only their own stack entry.
                let counter = state
                    .1
                    .last_mut()
                    .expect("repeat end has an active counter");
                debug_assert_eq!(counter.0, *start);
                counter.1 = counter.1.saturating_add(1);
                // This is validation, not handler metadata. Once an unbounded
                // count reaches min, its body/exit choices never change.
                // Saturation makes the reachable-state graph finite without
                // imposing a runtime maximum or enumerating arbitrary counts.
                if max.is_none() {
                    counter.1 = counter.1.min(min);
                }
                let count = counter.1;
                let mut children = Vec::new();
                if count >= min {
                    let mut exit = state.1.clone();
                    exit.pop();
                    children.push((next, exit));
                }
                if max.map_or(true, |max| count < max) {
                    children.push((*next_iteration, state.1));
                }
                Some(children)
            }
            node => node.epsilon().map(|children| {
                children
                    .iter()
                    .map(|&child| (child, state.1.clone()))
                    .collect()
            }),
        }
    }

    fn closure(
        &self,
        seeds: impl IntoIterator<Item = (State, u8)>,
        budget: &mut Budget,
    ) -> Result<Frontier, String> {
        let mut counts = BTreeMap::new();
        let mut pending = Vec::new();
        let mut frontier = BTreeMap::new();
        for (state, count) in seeds {
            budget.step()?;
            let delta = add_count(&mut counts, state.clone(), count);
            if delta > 0 {
                pending.push((state, delta));
            }
        }
        // Repeat edges need not point backwards in instruction order, so an
        // index-sorted pass is no longer topological. Use a worklist and
        // propagate only newly discovered route counts. Propagating a state's
        // total twice would falsely report ambiguity when paths merely join.
        while let Some((state, count)) = pending.pop() {
            budget.step()?;
            match self.epsilon(state.clone()) {
                Some(children) => {
                    for child in children {
                        budget.step()?;
                        let delta = add_count(&mut counts, child.clone(), count);
                        if delta > 0 {
                            pending.push((child, delta));
                        }
                    }
                }
                None => {
                    add_count(&mut frontier, state, count);
                }
            }
        }
        // BTreeMap order makes frontier identity canonical for validate()'s
        // seen set, independently of worklist traversal order.
        Ok(frontier.into_iter().collect())
    }

    // Explore each distinct frontier once per keyword. Prefixes with the same
    // positions, counter stacks, and route counts have the same legal futures.
    // Acceptance by two routes is invalid even when captures look identical.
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
            for (state, count) in frontier {
                match self.nodes[state.0] {
                    Instruction::Token {
                        token,
                        next: next_index,
                    } => {
                        next.entry(self.tokens[token].as_str())
                            .or_default()
                            .push(((next_index, state.1), count));
                    }
                    Instruction::Accept { .. } => end_count += usize::from(count),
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

    fn sequence(&self, mut node: usize) -> Option<(Vec<String>, String)> {
        // Execute only compile-time-fixed repetitions. Any choice, optional
        // clause, variable repeat, or raw token sends the rule to the general
        // parser instead. There is no speculative path selection here.
        let (mut tokens, mut values, mut spans, mut groups) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut inputs = 0;
        let mut repeats = Vec::<(usize, usize)>::new();
        let owner = loop {
            match &self.nodes[node] {
                Instruction::Token { token, next } => {
                    let text = &self.tokens[*token];
                    if text == "$raw$" {
                        return None;
                    }
                    // Token IDs change when compact lowering reorders the table.
                    tokens.push(text.clone());
                    let value = if marker(text) {
                        inputs += 1;
                        format!("input {}\n", inputs - 1)
                    } else {
                        format!("literal {}:{text}\n", text.len())
                    };
                    // Unnamed markers still advance inputs. Only values inside
                    // a labeled group are retained, including nested labels.
                    if !groups.is_empty() {
                        values.push(value);
                    }
                    node = *next;
                }
                Instruction::Open { next } => {
                    groups.push(values.len());
                    node = *next;
                }
                Instruction::Close { name, next } => {
                    spans.push(format!("span {name} {} {}\n", groups.pop()?, values.len()));
                    node = *next;
                }
                Instruction::RepeatStart {
                    min,
                    max: Some(max),
                    body,
                    next,
                    ..
                } if min == max => {
                    if *min == 0 {
                        node = *next;
                    } else {
                        repeats.push((node, 0));
                        node = *body;
                    }
                }
                Instruction::RepeatEnd {
                    start,
                    next_iteration,
                } => {
                    let counter = repeats.last_mut()?;
                    if counter.0 != *start {
                        return None;
                    }
                    counter.1 += 1;
                    let Instruction::RepeatStart {
                        max: Some(max),
                        next,
                        ..
                    } = self.nodes[*start]
                    else {
                        return None;
                    };
                    if counter.1 < max {
                        node = *next_iteration;
                    } else {
                        repeats.pop();
                        node = next;
                    }
                }
                Instruction::Accept { owner } => break owner,
                _ => return None,
            }
        };
        let mut records = format!(
            "syntax {owner} {inputs} {} {} 0\n",
            values.len(),
            spans.len()
        );
        records.extend(values);
        records.extend(spans);
        Some((tokens, records))
    }

    pub(super) fn render(
        &self,
        rules: &[GeneratedRule],
        keywords: &[Keyword],
        rhai_crate: &str,
    ) -> String {
        use std::fmt::Write;
        let mut output = format!(
            "// Generated by rhai-syntax-gen; do not edit.\nuse {rhai_crate} as __rhai_syntax_gen_rhai;\n"
        );
        // Individually fixed rules can still need a graph when registered
        // together under one shared keyword. Do not omit that combined parser.
        let general = self.sequences.iter().any(Option::is_none)
            || keywords.iter().any(|keyword| keyword.owners.len() > 1);
        let needs_syntax_parser = keywords.iter().any(|keyword| keyword.owners.len() > 1)
            || rules
                .iter()
                .enumerate()
                .any(|(owner, rule)| !rule.raw && self.sequences[owner].is_none());
        output.push_str(include_str!("types.rs"));
        output.push_str(include_str!("runtime.rs"));
        if general {
            output.push_str(include_str!("instructions.rs"));
            output.push_str(include_str!("parser.rs"));
        }
        writeln!(output, "\nconst TOKENS: &[&str] = &{:?};", self.tokens).unwrap();
        // Rule names by owner index, for the `main` branch of a match with no choices.
        let names = rules.iter().map(|rule| &rule.name).collect::<Vec<_>>();
        writeln!(output, "const RULE_NAMES: &[&str] = &{names:?};").unwrap();
        let mut labels = names.iter().copied().collect::<BTreeSet<_>>();
        for node in &self.nodes {
            match node {
                Instruction::Close { name: label, .. }
                | Instruction::Branch { label, .. }
                | Instruction::RepeatStart { label, .. } => {
                    labels.insert(label);
                }
                _ => {}
            }
        }
        writeln!(
            output,
            "const LABELS: &[&str] = &{:?};",
            labels.into_iter().collect::<Vec<_>>()
        )
        .unwrap();
        if general {
            output.push_str("const GRAPH: &[SyntaxInstruction] = &{\nuse Instruction::*;\n[\n");
            for node in &self.nodes {
                match node {
                    Instruction::Fork { children } => {
                        writeln!(output, "Fork {{ children: &{children:?} }},").unwrap();
                    }
                    Instruction::Branch {
                        label,
                        choice,
                        next,
                    } => {
                        writeln!(
                            output,
                            "Branch {{ label: {label:?}, choice: {choice}, next: {next} }},"
                        )
                        .unwrap();
                    }
                    _ => writeln!(output, "{node:?},").unwrap(),
                }
            }
            output.push_str("]\n};\n");
            if needs_syntax_parser {
                output.push_str(include_str!("syntax_parser.rs"));
            }
            if rules.iter().any(|rule| rule.raw) {
                output.push_str(include_str!("raw_parser.rs"));
            }
        }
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
                &keyword.registration_name,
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
        let argument_count =
            owners.len() + owners.iter().filter(|&&index| rules[index].raw).count() + 1;
        if argument_count > 7 {
            output.push_str("\n#[allow(clippy::too_many_arguments)]\n");
        } else {
            output.push('\n');
        }
        writeln!(output, "pub fn register_{name}<{generics}>(engine: &mut Engine, {args}) -> Result<(), ParseError>\nwhere").unwrap();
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
            } else if selected.len() == 1 && self.sequences[selected[0]].is_some() {
                let (tokens, records) = self.sequences[selected[0]].as_ref().unwrap();
                let tokens = tokens
                    .iter()
                    .map(|text| self.token_ids[text])
                    .collect::<Vec<_>>();
                writeln!(output, "let parse = syntax_sequence_parser(engine, &{tokens:?}, {records:?});\nengine.register_custom_syntax_with_state_raw({keyword:?}, parse, false, move |context, inputs, state| {{\neval_syntax(context, inputs, state, |context, owner, captures| match owner {{").unwrap();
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

fn add_count(pending: &mut BTreeMap<State, u8>, node: State, count: u8) -> u8 {
    let total = pending.entry(node).or_default();
    let previous = *total;
    *total = (*total + count).min(2);
    *total - previous
}

/// Shared budget for validation across all registered starting keywords.
#[derive(Default)]
struct Budget {
    /// Distinct reachable frontiers visited during lookahead analysis.
    decisions: usize,
    /// Closure and transition operations performed during analysis.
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
