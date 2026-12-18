//! Generates Rhai custom-syntax registration code from a small Ungrammar subset.
//!
//! The pipeline is deliberately separate from Rhai's parser:
//!
//! 1. Rewrite bounded repetitions into ordinary Ungrammar alternatives, then
//!    parse and validate the grammar.
//! 2. Expand each rule into concrete variants, recording capture positions
//!    and alternative choices alongside their literal and marker segments.
//! 3. Group variants by their initial keyword and validate a lookahead trie
//!    for each group. Rhai permits only one custom parser per keyword.
//! 4. Emit one raw custom-syntax parser per keyword. Its integer state is a
//!    trie node; the terminal node identifies the handler and capture layout.
//!
//! Markers are handed back to Rhai's parser, which parses expressions and
//! blocks. The generator does not parse or evaluate their contents. At runtime,
//! the generated evaluator presents borrowed captures to the handwritten handler,
//! which decides whether and when to evaluate expressions.
//!
//! # Grammar versus Rhai parsing
//!
//! The grammar describes the *shape* of a custom syntax, not the contents of
//! Rhai expressions. For example, `Find = 'find' value:'$expr$' 'then'`
//! describes a literal, a named expression, and another literal. The raw
//! custom-syntax API asks the generated parser which segment should come next;
//! when it receives `$expr$`, Rhai itself parses the expression. In particular,
//! this tool must not attempt to split `a.b + f(x)` into its own tokens or
//! evaluate that expression while it is compiling the surrounding script.
//!
//! # Expansion and decisions
//!
//! The input grammar is a tree, while the raw parser needs a sequence of
//! decisions. A rule like `'choose' ('small' | 'large') ('fast')?` expands to
//! four concrete paths. Each path keeps its own capture layout and branch
//! choices, even if it shares a prefix with another path. A trie merges those
//! shared prefixes: nodes represent parser states and edges represent the next
//! literal or marker. Validation rejects duplicate paths and decisions this
//! implementation cannot disambiguate with one lookahead token.
//!
//! An end-of-syntax node may also have literal children: for example, an
//! optional `where` clause can follow a complete prefix. The parser chooses a
//! child when the lookahead matches, otherwise it ends the custom syntax.
//! Some continuations, such as `.` and `[`, are rejected at such a node
//! because those tokens could instead be ordinary Rhai postfix syntax.
//!
//! # Two different moments
//!
//! Registration installs the generated closures on an `Engine`. During script
//! parsing, Rhai repeatedly calls the parse closure and carries its `Dynamic`
//! state from one call to the next. The generated closure uses that state as a
//! trie index. Later, during script evaluation, Rhai invokes the evaluator with
//! the final state and parsed expression inputs. Only then is the handwritten
//! handler called. A compiled syntax can be evaluated many times, so the
//! generated evaluator constructs branch and capture views using borrowed
//! slices rather than allocating vectors for each invocation.
//!
//! The parse callback does not receive `EvalContext` or an engine reference.
//! The separate evaluation callback does receive `EvalContext`. Do not assume
//! an evaluation-time API is available while emitting the parse callback.
//!
//! See `README.md` in this directory for the supported grammar and workflow.

use rhai as __rhai_syntax_gen_rhai;

// This same source is embedded verbatim in generated output by `render_rust`.
// Compiling it here catches Rust type errors before a consumer uses the output.
include!("types.rs");

// A variant is a linear sequence after alternatives, optional clauses, and
// bounded repetitions have been expanded. Markers name Rhai parser operations;
// their strings do not contain the surrounding `$` characters.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    Literal(String),
    Marker(String),
}

// Capture indices address `Variant::segments`, not Rhai's expression inputs.
// For example, in `find value:'$expr$' 'where' test:'$expr$'`, the two markers
// occupy segment positions 1 and 3, but expression-input positions 0 and 1.
// `render_registration` constructs that mapping after expansion.
//
// Literal captures are stored directly because Rhai supplies marker inputs,
// not the matched literal tokens, to the evaluation callback. A labeled group
// retains its segment order, including both literals and marker expressions;
// nested named captures remain available separately in the named capture list.
#[derive(Debug, Clone)]
enum CaptureExpr {
    Segment(usize),
    Literal(String),
    Group(Vec<CaptureExpr>),
}

#[derive(Debug, Clone)]
struct CaptureSpec {
    name: String,
    expr: CaptureExpr,
}

#[derive(Debug, Clone)]
struct Variant {
    segments: Vec<Segment>,
    captures: Vec<CaptureSpec>,
    // Alternative label and `alt_N` choice, in expansion/grammar order.
    // Several alternatives can be selected in a single variant.
    branches: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
struct RuleDefinition {
    name: String,
    variants: Vec<Variant>,
}

// Node indices are stable within the vector returned by `make_trie`. The
// generated parser stores the current index in Rhai's per-syntax Dynamic state.
// Terminal pairs identify (rule index, variant index), not input positions.
#[derive(Default)]
struct TrieNode {
    children: Vec<(Segment, usize)>,
    terminal: Option<(usize, usize)>,
}

// Merge all variants of one starting keyword. The keyword itself is omitted:
// Rhai has already recognized it before invoking the raw parse callback.
//
// Reject decisions the generated callback cannot safely make from one
// lookahead token. Consider `'find' ('$ident$' | 'fixed')`: `fixed` can be
// interpreted as an identifier, so lookahead alone cannot choose the intended
// branch. An expression marker is even less constrained; the generator cannot
// know its boundary by inspecting a single token. This check is intentionally
// conservative: admitting an unsafe decision could consume input that belongs
// to the surrounding Rhai script.
fn make_trie(
    rules: &[RuleDefinition],
    variants: &[(usize, usize)],
) -> Result<Vec<TrieNode>, String> {
    let mut nodes = vec![TrieNode::default()];
    for &(rule_index, variant_index) in variants {
        let variant = &rules[rule_index].variants[variant_index];
        let mut current = 0;
        for segment in variant.segments.iter().skip(1) {
            let existing = nodes[current]
                .children
                .iter()
                .find(|(edge, _)| edge == segment)
                .map(|(_, index)| *index);
            current = if let Some(index) = existing {
                index
            } else {
                let index = nodes.len();
                nodes.push(TrieNode::default());
                nodes[current].children.push((segment.clone(), index));
                index
            };
        }
        if nodes[current]
            .terminal
            .replace((rule_index, variant_index))
            .is_some()
        {
            return Err(format!(
                "ambiguous duplicate pattern for rule `{}`",
                rules[rule_index].name
            ));
        }
    }
    for node in &nodes {
        let markers = node
            .children
            .iter()
            .filter_map(|(segment, _)| match segment {
                Segment::Marker(marker) => Some(marker.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        // `$expr$` may start with a wide range of tokens. `$ident$` and
        // `$block$` are treated as disjoint because a block starts with `{`.
        // The literal/identifier check errs on the side of rejection.
        let overlap = markers.iter().any(|marker| {
            node.children.iter().any(|(segment, _)| match segment {
                Segment::Literal(literal) => match *marker {
                    "block" => literal == "{",
                    "ident" => literal
                        .chars()
                        .next()
                        .map_or(true, |ch| ch.is_alphabetic() || ch == '_'),
                    _ => true,
                },
                Segment::Marker(other) => {
                    marker != &other.as_str()
                        && !matches!(
                            (*marker, other.as_str()),
                            ("block", "ident") | ("ident", "block")
                        )
                }
            })
        });
        if overlap || (!markers.is_empty() && node.terminal.is_some()) {
            return Err("ambiguous grammar: marker overlaps another branch or a completed syntax; one-token lookahead cannot distinguish them".into());
        }
        // After a complete custom syntax, postfixes and operators must remain
        // available to Rhai. For example, if `find` is complete and `.` could
        // also extend the custom grammar, `find.name` has two interpretations:
        // custom continuation or property access on the result. A continuation
        // using one of these tokens cannot be distinguished at this point.
        if node.terminal.is_some()
            && node.children.iter().any(|(segment, _)| {
                matches!(segment,
                    Segment::Literal(literal) if matches!(literal.as_str(),
                        "." | "?." | "[" | "(" | "+" | "-" | "*" | "/" | "%" |
                        "**" | "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" |
                        "||" | "&" | "|" | "^" | "<<" | ">>" | "??" | "in")
                )
            })
        {
            return Err("ambiguous grammar: a branch continuation overlaps ordinary Rhai postfix or operator syntax".into());
        }
    }
    Ok(nodes)
}

// Keep first-seen keyword and variant order stable. A second registration for
// the same keyword replaces the first in Rhai, so cross-rule variants must be
// considered together when validating and producing combined registrations.
fn keyword_groups(rules: &[RuleDefinition]) -> Vec<(String, Vec<(usize, usize)>)> {
    let mut groups: Vec<(String, Vec<(usize, usize)>)> = Vec::new();
    for (rule_index, rule) in rules.iter().enumerate() {
        for (variant_index, variant) in rule.variants.iter().enumerate() {
            let Segment::Literal(keyword) = &variant.segments[0] else {
                unreachable!()
            };
            if let Some((_, variants)) = groups.iter_mut().find(|(key, _)| key == keyword) {
                variants.push((rule_index, variant_index));
            } else {
                groups.push((keyword.clone(), vec![(rule_index, variant_index)]));
            }
        }
    }
    groups
}

/// Generated source and all registration patterns.
#[derive(Debug, Clone)]
pub struct GeneratedSyntax {
    /// The complete generated Rust source.
    pub source: String,
    /// Registration metadata for each Ungrammar node.
    pub rules: Vec<GeneratedRule>,
}

/// Metadata for one generated registration function.
#[derive(Debug, Clone)]
pub struct GeneratedRule {
    /// Ungrammar node name.
    pub name: String,
    /// Expanded custom-syntax patterns.
    pub patterns: Vec<Vec<String>>,
}

/// Generate Rust custom-syntax registration from the supported ungrammar subset.
pub fn generate(source: &str) -> Result<GeneratedSyntax, String> {
    generate_with_crate(source, "rhai")
}

fn generate_with_crate(source: &str, rhai_crate: &str) -> Result<GeneratedSyntax, String> {
    // Normalize line endings before preprocessing so generated files and
    // `--check` results do not depend on the input file's line-ending style.
    let source = source.replace("\r\n", "\n").replace('\r', "\n");
    let normalized = expand_bounded_repetitions(&source)?;
    let grammar = normalized
        .parse::<ungrammar::Grammar>()
        .map_err(|error| format!("grammar syntax error: {error}"))?;

    let mut rules = Vec::new();
    let mut rust_rule_names = Vec::<String>::new();

    for node in grammar.iter() {
        let node_data = &grammar[node];
        validate_rule(&grammar, &node_data.rule, &node_data.name)?;

        // Validate every expanded pattern before constructing the rule table.
        // In particular, the first segment must be a literal discriminator
        // and duplicate patterns cannot select distinct captures or handlers.
        let mut variants =
            expand_rule(&grammar, &node_data.rule, &node_data.name, &mut Vec::new())?;
        let mut patterns = Vec::new();
        let mut seen = std::collections::BTreeSet::<String>::new();
        for variant in variants.drain(..) {
            if variant.segments.is_empty() {
                return Err(format!(
                    "rule `{}` has an empty custom-syntax variant",
                    node_data.name
                ));
            }
            if matches!(variant.segments[0], Segment::Marker(_)) {
                return Err(format!(
                    "rule `{}` cannot begin with a Rhai marker; use a literal keyword or identifier",
                    node_data.name
                ));
            }

            let pattern = variant
                .segments
                .iter()
                .map(|segment| match segment {
                    Segment::Literal(text) => text.clone(),
                    Segment::Marker(marker) => format!("${marker}$"),
                })
                .collect::<Vec<_>>();
            let signature = pattern.join("\x1f");
            if !seen.insert(signature) {
                return Err(format!(
                    "ambiguous duplicate pattern in rule `{}`: {}",
                    node_data.name,
                    pattern.join(" ")
                ));
            }
            patterns.push(pattern);
        }

        let rust_name = rust_identifier(&node_data.name);
        if rust_rule_names.contains(&rust_name) {
            return Err(format!(
                "rule names `{}` map to the same Rust identifier `{rust_name}`",
                node_data.name
            ));
        }
        rust_rule_names.push(rust_name);

        rules.push(RuleDefinition {
            name: node_data.name.clone(),
            variants: expand_rule(&grammar, &node_data.rule, &node_data.name, &mut Vec::new())?,
        });
    }

    if rules.is_empty() {
        return Err("grammar contains no rules".to_string());
    }
    // Check cross-rule duplicates and ambiguous decisions, too. Individual
    // rule validation cannot see a conflict introduced by another rule with
    // the same keyword. Also reserve names of combined registration functions.
    let mut registration_names = rust_rule_names.clone();
    for (keyword, variants) in keyword_groups(&rules) {
        make_trie(&rules, &variants).map_err(|error| format!("keyword `{keyword}`: {error}"))?;
        let mut owners = variants.iter().map(|(rule, _)| *rule).collect::<Vec<_>>();
        owners.sort_unstable();
        owners.dedup();
        if owners.len() > 1 {
            let name = rust_identifier(&keyword);
            if registration_names.contains(&name) {
                return Err(format!(
                    "keyword `{keyword}` conflicts with generated registration name `{name}`"
                ));
            }
            registration_names.push(name);
        }
    }

    let generated_rules = rules
        .iter()
        .map(|rule| GeneratedRule {
            name: rule.name.clone(),
            patterns: rule
                .variants
                .iter()
                .map(|variant| {
                    variant
                        .segments
                        .iter()
                        .map(|segment| match segment {
                            Segment::Literal(text) => text.clone(),
                            Segment::Marker(marker) => format!("${marker}$"),
                        })
                        .collect()
                })
                .collect(),
        })
        .collect();

    let source = render_rust(&rules, rhai_crate);
    Ok(GeneratedSyntax {
        source,
        rules: generated_rules,
    })
}

// Registration and handler names are normalized independently of grammar
// matching. Split a run of capitals before its last capital when that letter
// starts a lowercase word: `HTTPServer` becomes `http_server`, not
// `h_t_t_p_server`. Callers check for collisions after normalization.
fn rust_identifier(name: &str) -> String {
    let mut value = String::new();
    let mut pending_underscore = false;
    let mut previous: Option<char> = None;
    let mut chars = name.chars().enumerate().peekable();
    while let Some((index, ch)) = chars.next() {
        if ch.is_ascii_alphanumeric() {
            let word_boundary = ch.is_ascii_uppercase()
                && previous.map_or(false, |prev| {
                    prev.is_ascii_lowercase()
                        || prev.is_ascii_digit()
                        || (prev.is_ascii_uppercase()
                            && chars
                                .peek()
                                .map_or(false, |(_, next)| next.is_ascii_lowercase()))
                });
            if (pending_underscore || word_boundary) && !value.is_empty() {
                value.push('_');
            }
            pending_underscore = false;
            value.push(ch.to_ascii_lowercase());
        } else if index > 0 {
            pending_underscore = true;
        }
        previous = Some(ch);
    }
    if value.is_empty() {
        "_rule".to_string()
    } else if value.chars().next().unwrap().is_ascii_digit() {
        format!("rule_{value}")
    } else {
        value
    }
}

// Reject unsupported syntax before expansion. Node references are checked
// during expansion, where the recursion stack is available.
fn validate_rule(
    grammar: &ungrammar::Grammar,
    rule: &ungrammar::Rule,
    owner: &str,
) -> Result<(), String> {
    match rule {
        ungrammar::Rule::Rep(_) => Err(format!(
            "rule `{owner}` uses unbounded `*` repetition; use a bounded repeat such as `{{1,3}}`"
        )),
        ungrammar::Rule::Node(node) => {
            let name = &grammar[*node].name;
            if name.is_empty() {
                Err(format!("rule `{owner}` contains an empty node reference"))
            } else {
                Ok(())
            }
        }
        ungrammar::Rule::Token(token) => {
            let marker = &grammar[*token].name;
            if marker.starts_with('$') && marker.ends_with('$') {
                let marker = &marker[1..marker.len() - 1];
                if !matches!(marker, "ident" | "expr" | "block") {
                    Err(format!(
                        "rule `{owner}` uses unsupported Rhai marker `${}${}`; supported markers are `$ident$`, `$expr$`, and `$block$`",
                        marker, ""
                    ))
                } else {
                    Ok(())
                }
            } else {
                Ok(())
            }
        }
        ungrammar::Rule::Labeled { rule, .. } => validate_rule(grammar, rule, owner),
        ungrammar::Rule::Seq(rules) => {
            for rule in rules {
                validate_rule(grammar, rule, owner)?;
            }
            Ok(())
        }
        ungrammar::Rule::Alt(rules) => {
            if rules.is_empty() {
                Err(format!("rule `{owner}` contains an empty alternative"))
            } else {
                for rule in rules {
                    validate_rule(grammar, rule, owner)?;
                }
                Ok(())
            }
        }
        ungrammar::Rule::Opt(rule) => validate_rule(grammar, rule, owner),
    }
}

// Produce concrete paths through a rule, retaining semantic metadata rather
// than only token sequences. Sequence expansion forms a Cartesian product;
// optional nodes add an empty path; alternatives prepend their branch choice.
// `stack` tracks the active reference chain, not every previously visited node,
// so repeated non-recursive references are allowed.
//
// For instance, `('a' | 'b') ('c')?` produces paths `a c`, `a`, `b c`, and
// `b`. Expansion also records which branch supplied `a` or `b`; a consumer
// need not infer the choice from the captures. Since products multiply, a
// compact grammar with many alternatives can produce a large generated file.
fn expand_rule(
    grammar: &ungrammar::Grammar,
    rule: &ungrammar::Rule,
    owner: &str,
    stack: &mut Vec<String>,
) -> Result<Vec<Variant>, String> {
    match rule {
        ungrammar::Rule::Node(node) => {
            let name = &grammar[*node].name;
            if stack.contains(name) {
                return Err(format!(
                    "recursive node reference `{name}` in rule `{owner}` is unsupported"
                ));
            }
            stack.push(name.clone());
            let referenced = expand_rule(grammar, &grammar[*node].rule, name, stack)?;
            stack.pop();
            Ok(referenced)
        }
        ungrammar::Rule::Token(token) => {
            let text = &grammar[*token].name;
            let segment = if text.starts_with('$') && text.ends_with('$') {
                Segment::Marker(text[1..text.len() - 1].to_string())
            } else {
                Segment::Literal(text.clone())
            };
            Ok(vec![Variant {
                segments: vec![segment],
                captures: Vec::new(),
                branches: Vec::new(),
            }])
        }
        ungrammar::Rule::Seq(rules) => {
            let mut variants = vec![Variant {
                segments: Vec::new(),
                captures: Vec::new(),
                branches: Vec::new(),
            }];
            for child in rules {
                let child_variants = expand_rule(grammar, child, owner, stack)?;
                let mut combined = Vec::new();
                for left in &variants {
                    for right in &child_variants {
                        combined.push(merge_variants(left, right));
                    }
                }
                variants = combined;
            }
            Ok(variants)
        }
        ungrammar::Rule::Alt(alternatives) => {
            let mut variants = Vec::new();
            for (index, alternative) in alternatives.iter().enumerate() {
                for mut variant in expand_rule(grammar, alternative, owner, stack)? {
                    variant
                        .branches
                        .insert(0, (owner.to_string(), format!("alt_{index}")));
                    variants.push(variant);
                }
            }
            Ok(variants)
        }
        ungrammar::Rule::Opt(child) => {
            let mut variants = expand_rule(grammar, child, owner, stack)?;
            variants.push(Variant {
                segments: Vec::new(),
                captures: Vec::new(),
                branches: Vec::new(),
            });
            Ok(variants)
        }
        ungrammar::Rule::Labeled { label, rule } => {
            // A labeled alternative names its branch choice. Other labels
            // capture their expanded segments; nested captures already found
            // inside those segments remain in the variant as well.
            if matches!(rule.as_ref(), ungrammar::Rule::Alt(_)) {
                expand_rule(grammar, rule, label, stack)
            } else {
                let mut variants = expand_rule(grammar, rule, owner, stack)?;
                for variant in &mut variants {
                    let start = 0;
                    let expr = capture_for_segments(&variant.segments, start);
                    variant.captures.push(CaptureSpec {
                        name: label.clone(),
                        expr,
                    });
                }
                Ok(variants)
            }
        }
        ungrammar::Rule::Rep(_) => Err(format!(
            "rule `{owner}` uses unbounded `*`; use bounded repetition"
        )),
    }
}

// A single segment remains a direct capture; zero or multiple segments form a
// group. The resulting indices are local until `merge_variants` offsets them.
fn capture_for_segments(segments: &[Segment], start: usize) -> CaptureExpr {
    if segments.len() - start == 1 {
        match &segments[start] {
            Segment::Marker(_) => CaptureExpr::Segment(start),
            Segment::Literal(text) => CaptureExpr::Literal(text.clone()),
        }
    } else {
        CaptureExpr::Group(
            segments[start..]
                .iter()
                .enumerate()
                .map(|(offset, segment)| match segment {
                    Segment::Marker(_) => CaptureExpr::Segment(start + offset),
                    Segment::Literal(text) => CaptureExpr::Literal(text.clone()),
                })
                .collect(),
        )
    }
}

// Append a sequence component and translate its capture indices to positions
// in the combined sequence. Branch choices retain left-to-right order.
fn merge_variants(left: &Variant, right: &Variant) -> Variant {
    let offset = left.segments.len();
    let mut captures = left.captures.clone();
    captures.extend(right.captures.iter().cloned().map(|capture| CaptureSpec {
        name: capture.name,
        expr: offset_capture_expr(capture.expr, offset),
    }));
    let mut segments = left.segments.clone();
    segments.extend(right.segments.iter().cloned());
    let mut branches = left.branches.clone();
    branches.extend(right.branches.iter().cloned());
    Variant {
        segments,
        captures,
        branches,
    }
}

fn offset_capture_expr(expr: CaptureExpr, offset: usize) -> CaptureExpr {
    match expr {
        CaptureExpr::Segment(index) => CaptureExpr::Segment(index + offset),
        CaptureExpr::Literal(text) => CaptureExpr::Literal(text),
        CaptureExpr::Group(items) => CaptureExpr::Group(
            items
                .into_iter()
                .map(|item| offset_capture_expr(item, offset))
                .collect(),
        ),
    }
}

// Ungrammar does not parse this generator's `{min,max}` extension. Rewrite a
// bounded repeat to alternatives of explicit sequences before parsing, e.g.
// `X{1,2}` becomes `(X | X X)`. A zero minimum makes the result optional.
// The maximum bound is capped at 64; subsequent sequence/alternative
// expansion can still produce many variants for complex grammars.
//
// The scanner locates a bound outside quoted terminals/comments, then scans
// backward in the already copied prefix to isolate the repeated unit. It
// replaces only that unit and resumes scanning after the closing brace. For
// `X{0,2}` the replacement is `(X | X X)?`; for `X{0}` it is empty.
// Ungrammar parses the rewritten source and reports its own syntax errors.
fn expand_bounded_repetitions(source: &str) -> Result<String, String> {
    let mut output = String::new();
    let mut rest = source;
    while let Some(open) = find_repeat_open(rest) {
        output.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('}') else {
            return Err("malformed bounded repetition: missing `}`".to_string());
        };
        let close = open + close;
        let bounds = rest[open + 1..close].trim();
        let (minimum, maximum) = if let Some((min, max)) = bounds.split_once(',') {
            (parse_bound(min, "minimum")?, parse_bound(max, "maximum")?)
        } else {
            let value = parse_bound(bounds, "bound")?;
            (value, value)
        };
        if minimum > maximum {
            return Err(format!(
                "malformed bounded repetition: minimum {minimum} exceeds maximum {maximum}"
            ));
        }
        if maximum > 64 {
            return Err("bounded repetition maximum cannot exceed 64".to_string());
        }

        let unit_start = find_repeat_unit_start(&output, rest, open);
        let unit = output[unit_start..].to_string();
        output.truncate(unit_start);
        let remainder = &rest[close + 1..];

        // A maximum of zero contributes no unit at all. For a zero minimum
        // with positive maximum, `?` supplies the empty case without
        // emitting an empty alternative in Ungrammar syntax.
        if maximum > 0 {
            let choices = (minimum.max(1)..=maximum)
                .map(|count| vec![unit.as_str(); count].join(" "))
                .collect::<Vec<_>>();
            output.push('(');
            output.push_str(&choices.join(" | "));
            output.push(')');
            if minimum == 0 {
                output.push('?');
            }
        }
        rest = remainder;
    }
    output.push_str(rest);
    Ok(output)
}

// Braces inside quoted terminals and `//` comments are grammar text, not
// repetition bounds. Escaped quotes must not end the quoted terminal.
fn find_repeat_open(source: &str) -> Option<usize> {
    let mut chars = source.char_indices().peekable();
    let mut quoted = false;
    let mut escaped = false;
    let mut comment = false;
    while let Some((index, ch)) = chars.next() {
        if comment {
            if ch == '\n' {
                comment = false;
            }
        } else if quoted {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '\'' {
                quoted = false;
            }
        } else if ch == '\'' {
            quoted = true;
        } else if ch == '/' && chars.peek().map_or(false, |(_, next)| *next == '/') {
            chars.next();
            comment = true;
        } else if ch == '{' {
            return Some(index);
        }
    }
    None
}

fn parse_bound(value: &str, kind: &str) -> Result<usize, String> {
    value
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("malformed bounded repetition: invalid {kind} `{value}`"))
}

// Scan backward from `{` to find the preceding parenthesized group, quoted
// token, or identifier to duplicate. This is a preprocessing step, not a
// general parser for either Ungrammar or Rhai expressions.
fn find_repeat_unit_start(prefix: &str, rest: &str, open: usize) -> usize {
    let before = prefix;
    let mut chars = before.char_indices().rev();
    let mut start = before.len();
    while let Some((index, ch)) = chars.next() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        if ch == ')' {
            let mut depth = 1usize;
            start = index;
            for (back, back_ch) in before[..index].char_indices().rev() {
                if back_ch == ')' {
                    depth += 1;
                } else if back_ch == '(' {
                    depth -= 1;
                    if depth == 0 {
                        start = back;
                        break;
                    }
                }
            }
            break;
        }
        if ch == '\'' {
            if let Some(open_quote) = before[..index].rfind('\'') {
                start = open_quote;
            } else {
                start = index;
            }
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' {
            start = index;
            for (back, back_ch) in before[..index].char_indices().rev() {
                if !back_ch.is_ascii_alphanumeric() && back_ch != '_' {
                    break;
                }
                start = back;
            }
            break;
        }
        start = index;
        break;
    }
    let _ = (rest, open);
    start
}

// Generated modules carry their own capture types. Using a stable local alias
// lets the same type source compile here and in consumers that renamed Rhai,
// without rewriting grammar literals that happen to contain a crate name.
fn render_rust(rules: &[RuleDefinition], rhai_crate: &str) -> String {
    let mut output = String::from(
        "// Generated by rhai-syntax-gen; do not edit.\n\
         use __rhai_syntax_gen_rhai::{Engine, EvalContext, ParseError, Dynamic, EvalAltResult, Shared, INT};\n\
         type RhaiResult = Result<Dynamic, Box<EvalAltResult>>;\n\n",
    );
    output.insert_str(0, &format!("use {rhai_crate} as __rhai_syntax_gen_rhai;\n"));
    output.push_str(include_str!("types.rs"));
    output.push_str("\n\n");

    // Emit individual rule registrations for callers that need only one rule.
    // Also emit a combined registration for each keyword owned by multiple
    // rules; otherwise registering those rules separately replaces the parser.
    let groups = keyword_groups(rules);
    for (rule_index, rule) in rules.iter().enumerate() {
        let selected = groups
            .iter()
            .filter_map(|(keyword, variants)| {
                let variants = variants
                    .iter()
                    .copied()
                    .filter(|(index, _)| *index == rule_index)
                    .collect::<Vec<_>>();
                (!variants.is_empty()).then_some((keyword.clone(), variants))
            })
            .collect::<Vec<_>>();
        render_registration(
            &mut output,
            &rust_identifier(&rule.name),
            rules,
            &[rule_index],
            &selected,
        );
    }
    for (keyword, variants) in &groups {
        let mut owners = variants.iter().map(|(index, _)| *index).collect::<Vec<_>>();
        owners.sort_unstable();
        owners.dedup();
        if owners.len() > 1 {
            render_registration(
                &mut output,
                &rust_identifier(keyword),
                rules,
                &owners,
                &[(keyword.clone(), variants.clone())],
            );
        }
    }
    output
}

// Emit a registration function for the selected rules and keyword groups.
// Each raw registration has two callbacks:
// - the parse callback walks a trie, returns the next literal/marker for Rhai
//   to parse, and leaves the node index in `state`;
// - the evaluation callback uses the final node to choose the handler and
//   build its capture/branch views. It does not evaluate marker expressions.
//
// The state starts as `Dynamic::UNIT`, which the emitted parser changes to
// node zero. Before requesting a segment, it stores the destination node;
// Rhai parses that segment and invokes the parser again with the same state.
// At a terminal node, `Ok(None)` ends custom-syntax parsing. A nonterminal
// with no matching literal reports an error instead. Rhai retains the final
// state for evaluation, so a match on its integer identifies the variant.
//
// Handler bounds use `for<'a>` because each evaluation supplies fresh,
// short-lived borrowed slices. The handler may inspect them during the call;
// it cannot retain those borrows after the call returns. Runtime values that
// must persist need to be evaluated or copied by the handler itself.
fn render_registration(
    output: &mut String,
    name: &str,
    rules: &[RuleDefinition],
    owners: &[usize],
    groups: &[(String, Vec<(usize, usize)>)],
) {
    let generics = owners
        .iter()
        .map(|index| format!("H{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let args = owners
        .iter()
        .map(|index| format!("handler_{index}: H{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    output.push_str(&format!("pub fn register_{name}<{generics}>(engine: &mut Engine, {args}) -> Result<(), ParseError>\nwhere\n"));
    // A handler can be needed by more than one keyword registration. `Shared`
    // follows Rhai's Rc/Arc choice, so each closure can own a cheap clone.
    for index in owners {
        output.push_str(&format!("H{index}: for<'a> Fn(&mut EvalContext, SyntaxCaptures<'a>) -> RhaiResult + Send + Sync + 'static,\n"));
    }
    output.push_str("{\n");
    for index in owners {
        output.push_str(&format!(
            "let handler_{index} = Shared::new(handler_{index});\n"
        ));
    }
    for (keyword, variants) in groups {
        let nodes = make_trie(rules, variants).expect("validated trie");
        // The parse callback has no engine parameter. Intern tokens at
        // registration and clone their shared strings when a transition is
        // taken. This eagerly constructs all distinct tokens for the keyword,
        // even those not used by a particular script. The captured strings
        // remain usable if the interner is disabled; the tradeoff is that the
        // parser does not consult an interner enabled later. Sorted collections
        // make token numbering deterministic across generation runs.
        let tokens = nodes
            .iter()
            .flat_map(|node| {
                node.children.iter().map(|(segment, _)| match segment {
                    Segment::Literal(text) => text.clone(),
                    Segment::Marker(marker) => format!("${marker}$"),
                })
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .enumerate()
            .map(|(index, token)| (token, index))
            .collect::<std::collections::BTreeMap<_, _>>();
        output.push_str("{\n");
        for index in owners {
            if variants.iter().any(|(owner, _)| owner == index) {
                output.push_str(&format!(
                    "let handler_{index} = Shared::clone(&handler_{index});\n"
                ));
            }
        }
        for (token, index) in &tokens {
            output.push_str(&format!(
                "let token_{index} = engine.get_interned_string({token:?});\n"
            ));
        }
        output.push_str(&format!(
            "engine.register_custom_syntax_with_state_raw({keyword:?}, move |_, lookahead, state| {{\n"
        ));
        output.push_str("let _ = lookahead;\nif state.is_unit() { *state = Dynamic::from_int(0); }\nlet node = state.as_int().map_err(|_| __rhai_syntax_gen_rhai::LexError::ImproperSymbol(String::new(), \"invalid syntax parser state\".into()).into_err(__rhai_syntax_gen_rhai::Position::NONE))?;\nmatch node {\n");
        for (index, node) in nodes.iter().enumerate() {
            output.push_str(&format!("{index} => {{\n"));
            for (segment, next) in &node.children {
                if let Segment::Literal(text) = segment {
                    let token = tokens[text];
                    output.push_str(&format!("if lookahead == {text:?} {{ *state = Dynamic::from_int({next} as INT); return Ok(Some(token_{token}.clone())); }}\n"));
                }
            }
            let markers = node
                .children
                .iter()
                .filter_map(|(segment, next)| match segment {
                    Segment::Marker(marker) => Some((marker, next)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            // Validation permits only the disjoint ident/block marker pair.
            // `{` selects a block; otherwise ask Rhai to parse an identifier.
            if markers.len() == 2 {
                let next = markers
                    .iter()
                    .find(|(marker, _)| marker.as_str() == "block")
                    .unwrap()
                    .1;
                let token = tokens["$block$"];
                output.push_str(&format!("if lookahead == \"{{\" {{ *state = Dynamic::from_int({next} as INT); return Ok(Some(token_{token}.clone())); }}\n"));
                let next = markers
                    .iter()
                    .find(|(marker, _)| marker.as_str() == "ident")
                    .unwrap()
                    .1;
                let token = tokens["$ident$"];
                output.push_str(&format!(
                    "*state = Dynamic::from_int({next} as INT); return Ok(Some(token_{token}.clone()));\n"
                ));
            } else if let Some((marker, next)) = markers.first() {
                let token = tokens[&format!("${marker}$")];
                output.push_str(&format!(
                    "*state = Dynamic::from_int({next} as INT); return Ok(Some(token_{token}.clone()));\n",
                ));
            }
            if node.terminal.is_some() {
                output.push_str("Ok(None)\n");
            } else if node
                .children
                .iter()
                .all(|(segment, _)| matches!(segment, Segment::Literal(_)))
            {
                output.push_str(&format!("Err(__rhai_syntax_gen_rhai::LexError::ImproperSymbol(lookahead.into(), {:?}.into()).into_err(__rhai_syntax_gen_rhai::Position::NONE))\n", format!("unexpected token in `{keyword}` syntax")));
            }
            output.push_str("}\n");
        }
        output.push_str("_ => Err(__rhai_syntax_gen_rhai::LexError::ImproperSymbol(String::new(), \"invalid syntax parser state\".into()).into_err(__rhai_syntax_gen_rhai::Position::NONE)),\n}\n}, false, move |context, inputs, state| {\nlet _ = inputs;\nmatch state.as_int() {\n");
        // A terminal state determines the exact variant, so captures need no
        // runtime search through the grammar or reconstruction from tokens.
        for (index, node) in nodes.iter().enumerate() {
            let Some((owner, variant_index)) = node.terminal else {
                continue;
            };
            let variant = &rules[owner].variants[variant_index];
            // Rhai's `inputs` contains marker expressions only; literal
            // segments do not consume an input slot. Map segment indices from
            // capture metadata to the corresponding marker-input indices.
            // Include *all* markers in the mapping, not only named captures:
            // an unnamed earlier marker still occupies an input position.
            let positions = variant
                .segments
                .iter()
                .enumerate()
                .filter_map(|(index, segment)| {
                    matches!(segment, Segment::Marker(_)).then_some(index)
                })
                .enumerate()
                .map(|(input, segment)| (segment, input))
                .collect::<std::collections::BTreeMap<_, _>>();
            // A rule with no alternatives still exposes a `main` branch.
            let branches = if variant.branches.is_empty() {
                vec![(rules[owner].name.clone(), "main".to_string())]
            } else {
                variant.branches.clone()
            };
            // Groups and captures are local arrays borrowed by the handler.
            // Generate group bindings first so their slices live through the
            // call, including when a group contains another group.
            let mut group_declarations = String::new();
            let mut next_group = 0;
            let captures = variant
                .captures
                .iter()
                .map(|capture| {
                    let value = render_capture_expr(
                        &capture.expr,
                        &positions,
                        &mut group_declarations,
                        &mut next_group,
                    );
                    (capture.name.as_str(), value)
                })
                .collect::<Vec<_>>();
            output.push_str(&format!(
                "Ok({index}) => {{\n{group_declarations}let captures = [\n"
            ));
            for (name, value) in captures {
                output.push_str(&format!("SyntaxNamedCapture::new({name:?}, {value}),\n"));
            }
            output.push_str("];\n");
            let branches = branches
                .iter()
                .map(|(label, choice)| {
                    format!("SyntaxBranch {{ label: {label:?}, choice: {choice:?} }}")
                })
                .collect::<Vec<_>>()
                .join(", ");
            output.push_str(&format!(
                "handler_{owner}(context, SyntaxCaptures::new(&[{branches}], &captures))\n}}\n"
            ));
        }
        output.push_str("_ => Err(\"invalid custom syntax parser state\".into()),\n}\n});\n}\n");
    }
    output.push_str("Ok(())\n}\n\n");
}

// Emit an expression for a capture. Nested group arrays are declared in
// dependency order, giving every borrowed slice a lifetime covering the call.
fn render_capture_expr(
    expr: &CaptureExpr,
    marker_position: &std::collections::BTreeMap<usize, usize>,
    output: &mut String,
    next_group: &mut usize,
) -> String {
    match expr {
        CaptureExpr::Segment(segment) => format!(
            "SyntaxCaptureValue::Expression(&inputs[{}])",
            marker_position.get(segment).copied().unwrap_or(0)
        ),
        CaptureExpr::Literal(text) => {
            format!("SyntaxCaptureValue::Literal(\"{}\")", rust_string(text))
        }
        CaptureExpr::Group(items) => {
            let items = items
                .iter()
                .map(|item| render_capture_expr(item, marker_position, output, next_group))
                .collect::<Vec<_>>();
            let group = *next_group;
            *next_group += 1;
            output.push_str(&format!("let group_{group} = [{}];\n", items.join(", ")));
            format!("SyntaxCaptureValue::Group(&group_{group})")
        }
    }
}

fn rust_string(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

/// Write generated source to a file, or compare it in check mode.
pub fn write_output(path: &std::path::Path, source: &str, check: bool) -> Result<bool, String> {
    // `--check` compares exact bytes as text, not a hash or formatted Rust.
    // Missing generated output is stale; other read errors are reported.
    if check {
        match std::fs::read_to_string(path) {
            Ok(existing) => Ok(existing == source),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(format!(
                "cannot read `{}` for --check: {error}",
                path.display()
            )),
        }
    } else {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    format!(
                        "cannot create output directory `{}`: {error}",
                        parent.display()
                    )
                })?;
            }
        }
        std::fs::write(path, source)
            .map_err(|error| format!("cannot write `{}`: {error}", path.display()))?;
        Ok(true)
    }
}

/// Render a write-once callback implementation file.
pub fn render_callback_stub(
    rules: &[GeneratedRule],
    module_name: &str,
    rhai_crate: &str,
) -> String {
    let mut output = String::from(
        "// Generated callback stubs by rhai-syntax-gen.\n\
         // This file is write-once: rerunning the generator never overwrites it.\n\
         type RhaiResult = Result<Dynamic, Box<EvalAltResult>>;\n",
    );
    output.push_str(&format!(
        "use {rhai_crate}::{{EvalContext, Dynamic, EvalAltResult}};\n"
    ));
    output.push_str(&format!(
        "use crate::{module_name}::{{SyntaxCaptures, SyntaxCaptureValue, SyntaxBranch}};\n\n"
    ));
    for rule in rules {
        let rust_name = rust_identifier(&rule.name);
        output.push_str(&format!(
            "pub fn handle_{rust_name}<'a>(\n\
             \x20   _context: &mut EvalContext,\n\
             \x20   captures: SyntaxCaptures<'a>,\n\
             ) -> RhaiResult {{\n\
             // TODO: implement `{0}` using captures.branch and captures.captures.\n\
             let _ = (captures.branch, captures.captures);\n\
             todo!(\"implement the {1} callback\")\n\
             }}\n\n",
            rule.name, rust_name
        ));
    }
    output
}

/// Create callback stubs only when they do not already exist.
pub fn write_callback_stub(
    path: &std::path::Path,
    rules: &[GeneratedRule],
    module_name: &str,
    rhai_crate: &str,
    check: bool,
) -> Result<bool, String> {
    // Callback files are intended for handwritten code. Never replace or
    // compare an existing file, including in `--check` mode; check only its
    // presence. Generated registration output has a separate freshness check.
    if path.exists() {
        return Ok(true);
    }
    if check {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "cannot create callback directory `{}`: {error}",
                    parent.display()
                )
            })?;
        }
    }
    std::fs::write(path, render_callback_stub(rules, module_name, rhai_crate))
        .map_err(|error| format!("cannot write callback stubs `{}`: {error}", path.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhai::{Dynamic, Engine, Map};

    #[test]
    fn alternatives_optional_bounded_and_captures() {
        let generated = generate(
            "Query = 'find' target:'$expr$' ('where' filter:'$expr$')? ('order' key:'$ident$'){1,2}",
        )
        .unwrap();
        assert!(!generated.source.is_empty());
        assert!(generated.source.contains("SyntaxNamedCapture"));
        assert!(generated.source.contains("SyntaxBranch"));
        assert!(generated.source.contains("Shared::new(handler_0)"));
        assert!(!generated.source.contains("std::sync::Arc"));
        assert_eq!(generated.source, generate(
            "Query = 'find' target:'$expr$' ('where' filter:'$expr$')? ('order' key:'$ident$'){1,2}",
        ).unwrap().source);
    }

    #[test]
    fn expanded_fixture_covers_alternatives_and_clause_combinations() {
        let generated = generate(include_str!(
            "../../../tests/rhai_syntax_gen/rhai-syntax-gen-example.ungram"
        ))
        .unwrap();
        let find = generated
            .rules
            .iter()
            .find(|rule| rule.name == "Find")
            .unwrap();
        assert_eq!(find.patterns.len(), 12);
        for has_filter in [false, true] {
            for count in 1..=3 {
                for mode in ["ascending", "descending"] {
                    let mut expected = vec!["find", "$expr$"];
                    if has_filter {
                        expected.extend(["where", "$expr$"]);
                    }
                    for _ in 0..count {
                        expected.extend(["order", "$ident$"]);
                    }
                    expected.push(mode);
                    assert!(
                        find.patterns.iter().any(|pattern| pattern
                            .iter()
                            .map(String::as_str)
                            .eq(expected.iter().copied())),
                        "missing {expected:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn rejects_unbounded_repetition_and_unknown_marker() {
        let error = generate("Query = 'find' '$expr$'*").unwrap_err();
        assert!(error.contains("unbounded"));

        let error = generate("Query = 'find' '$float$'").unwrap_err();
        assert!(error.contains("unsupported Rhai marker"));
    }

    #[test]
    fn rejects_duplicate_patterns() {
        let error = generate("Query = 'find' 'name' | 'find' 'name'").unwrap_err();
        assert!(error.contains("duplicate pattern"));
    }

    #[test]
    fn rejects_overlapping_lookahead_and_cross_rule_duplicates() {
        for grammar in [
            "Query = 'find' ('$ident$' 'x' | '$expr$' 'y')",
            "Query = 'find' ('$ident$' 'x' | 'fixed' 'y')",
            "Query = 'find' ('$expr$')?",
            "One = 'find' 'same'\nTwo = 'find' 'same'",
            "Query = 'find' ('.' '$ident$')?",
            "Query = 'find' ('+' '$expr$')?",
            "Query = 'find' ('{' | '$block$')",
        ] {
            let error = generate(grammar).unwrap_err();
            assert!(error.contains("ambiguous"), "{grammar}: {error}");
        }
    }

    #[test]
    fn braces_in_literals_and_comments_are_not_repetition() {
        let generated = generate("// {not a bound}\nQuery = 'find' '{' '$ident$' '}'").unwrap();
        assert_eq!(
            generated.rules[0].patterns[0],
            ["find", "{", "$ident$", "}"]
        );
    }

    #[test]
    fn renamed_crate_does_not_change_grammar_literals() {
        let generated = generate_with_crate("Query = 'find' 'rhai::item'", "renamed_rhai").unwrap();
        assert!(generated
            .source
            .contains("use renamed_rhai as __rhai_syntax_gen_rhai;"));
        assert!(generated.source.contains("\"rhai::item\""));
        assert!(!generated
            .source
            .contains("\"__rhai_syntax_gen_rhai::item\""));
        assert!(validate_rhai_crate("r#type").is_ok());
    }

    #[test]
    fn generated_names_use_snake_case_and_reject_collisions() {
        for (input, expected) in [
            ("UserRead", "user_read"),
            ("HTTPServer", "http_server"),
            ("URL", "url"),
            ("HTTP2Server", "http2_server"),
            ("user_read", "user_read"),
        ] {
            assert_eq!(rust_identifier(input), expected);
        }

        let generated =
            generate("UserRead = 'read_user' '$expr$'\nHTTPServer = 'serve_http'").unwrap();
        let stub = render_callback_stub(&generated.rules, "generated_syntax", "rhai");
        assert!(generated.source.contains("pub fn register_user_read<"));
        assert!(generated.source.contains("pub fn register_http_server<"));
        assert!(stub.contains("pub fn handle_user_read<'a>"));
        assert!(stub.contains("pub fn handle_http_server<'a>"));

        let combined =
            generate("UserRead = 'readCommand' 'user'\nHTTPServer = 'readCommand' 'http'").unwrap();
        assert!(combined.source.contains("pub fn register_read_command<"));

        let error = generate("UserRead = 'read_user'\nUser_read = 'read_other'").unwrap_err();
        assert!(
            error.contains("same Rust identifier `user_read`"),
            "{error}"
        );
        let error = generate(
            "ReadCommand = 'other'\nUserRead = 'readCommand' 'user'\nHTTPServer = 'readCommand' 'http'",
        )
        .unwrap_err();
        assert!(
            error.contains("conflicts with generated registration name `read_command`"),
            "{error}"
        );
    }

    #[test]
    fn parser_reuses_interned_tokens() {
        let generated = generate("Query = 'find' ('item' value:'$expr$'){1,2}").unwrap();
        assert_eq!(
            generated
                .source
                .matches("engine.get_interned_string(\"item\")")
                .count(),
            1
        );
        assert_eq!(
            generated
                .source
                .matches("engine.get_interned_string(\"$expr$\")")
                .count(),
            1
        );
        assert!(!generated.source.contains("Some(\"item\".into())"));
        assert!(!generated.source.contains("Some(\"$expr$\".into())"));
        assert!(generated.source.contains(".clone()));"));
    }

    #[test]
    fn handler_inputs_use_borrowed_slices() {
        let generated =
            generate("Query = 'find' group:('(' '$expr$' ')') ('first' | 'last')").unwrap();
        assert!(generated.source.contains(include_str!("types.rs")));
        assert!(generated
            .source
            .contains("SyntaxCaptures::new(&[SyntaxBranch"));
        assert!(generated.source.contains("let captures = ["));
        assert!(generated.source.contains("let group_0 = ["));
        assert!(!generated.source.contains("vec!["));
        assert!(!generated.source.contains("Vec<"));
    }

    #[test]
    fn generated_variant_parses_expression_postfix_access() {
        let generated = generate("Probe = 'probe' key:'$expr$' 'tail' value:'$expr$'").unwrap();
        let rule = &generated.rules[0];
        assert_eq!(rule.patterns.len(), 1);

        let mut engine = Engine::new();
        engine
            .register_custom_syntax(
                ["probe", "$expr$", "tail", "$expr$"],
                false,
                |context, inputs| {
                    let key = context.eval_expression_tree(&inputs[0])?;
                    let value = context.eval_expression_tree(&inputs[1])?;
                    if key.is::<Map>()
                        && value
                            .clone()
                            .into_string()
                            .map_or(false, |text| text == "ok")
                    {
                        Ok(Dynamic::from(context.engine().get_interned_string("ok")))
                    } else {
                        Ok(Dynamic::UNIT)
                    }
                },
            )
            .unwrap();

        let result = engine
            .eval::<String>("let item = #{email: \"ok\"}; probe item tail item.email")
            .unwrap();
        assert_eq!(result, "ok");
    }

    #[test]
    fn callback_stubs_are_write_once() {
        let path = std::path::PathBuf::from("target/callback_stub_test.rs");
        let _ = std::fs::remove_file(&path);
        let rules = vec![GeneratedRule {
            name: "Find".to_string(),
            patterns: vec![vec!["find".to_string(), "$expr$".to_string()]],
        }];
        write_callback_stub(&path, &rules, "generated_syntax", "rhai", false).unwrap();
        std::fs::write(&path, "// handwritten implementation\n").unwrap();
        write_callback_stub(&path, &rules, "generated_syntax", "rhai", false).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "// handwritten implementation\n"
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn crlf_grammar_and_callback_stub_rendering() {
        let generated = generate("Query = 'find' target:'$expr$'\r\n").unwrap();
        assert_eq!(generated.rules.len(), 1);
        let stub = render_callback_stub(&generated.rules, "generated_syntax", "rhai");
        assert!(stub.contains("pub fn handle_query<'a>"));
        assert!(stub.contains("This file is write-once"));
    }

    #[test]
    fn rejects_recursive_and_empty_grammars() {
        let error = generate("A = B\nB = A").unwrap_err();
        assert!(error.contains("recursive"));
        let error = generate("").unwrap_err();
        assert!(error.contains("no rules"));
    }

    #[test]
    fn bounded_repetition_expands_deterministically() {
        let generated = generate("Query = 'find' ('a' '$expr$'){1,2}");
        let generated = generated.unwrap();
        assert_eq!(
            generated.rules[0].patterns,
            vec![
                vec!["find".to_string(), "a".to_string(), "$expr$".to_string(),],
                vec![
                    "find".to_string(),
                    "a".to_string(),
                    "$expr$".to_string(),
                    "a".to_string(),
                    "$expr$".to_string(),
                ],
            ]
        );
    }

    #[test]
    fn zero_bounded_repetition_and_node_references_expand() {
        let generated = generate("Query = 'find' ('step'){0,2}").unwrap();
        let patterns = &generated.rules[0].patterns;
        assert_eq!(patterns.len(), 3);
        assert!(patterns.contains(&vec!["find".into()]));
        assert!(patterns.contains(&vec!["find".into(), "step".into()]));
        assert!(patterns.contains(&vec!["find".into(), "step".into(), "step".into()]));
        let generated = generate("Query = 'find' Part{2}\nPart = 'step'").unwrap();
        assert_eq!(generated.rules[0].patterns[0], ["find", "step", "step"]);
    }

    #[test]
    fn output_check_detects_missing_or_stale_files() {
        let path = std::path::PathBuf::from("target/syntax_check_test.rs");
        let _ = std::fs::remove_file(&path);
        assert!(!write_output(&path, "new", true).unwrap());
        assert!(write_output(&path, "new", false).unwrap());
        assert!(write_output(&path, "new", true).unwrap());
        assert!(!write_output(&path, "changed", true).unwrap());
        std::fs::remove_file(path).unwrap();
    }
}

fn usage() -> &'static str {
    "usage: rhai-syntax-gen --grammar <file> [--output <file>] [--callbacks <file>] [--callbacks-module <name>] [--rhai-crate <name>] [--check] [--help]"
}

fn parse_args() -> Result<
    (
        std::path::PathBuf,
        Option<std::path::PathBuf>,
        Option<std::path::PathBuf>,
        String,
        String,
        bool,
    ),
    String,
> {
    let mut args = std::env::args().skip(1);
    let mut grammar = None;
    let mut output = None;
    let mut callbacks = None;
    let mut callbacks_module = "generated_syntax".to_string();
    let mut rhai_crate = "rhai".to_string();
    let mut check = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!(
                    "{}\n\n\
                     Options:\n\
                     \x20 --grammar <file>  Read the Ungrammar source.\n\
                     \x20 --output <file>   Write generated Rust; omit for stdout.\n\
                     \x20 --callbacks <file>  Write missing callback stubs only.\n\
                     \x20 --callbacks-module <name>  Module containing generated types.\n\
                     \x20 --rhai-crate <name>  Rhai crate identifier (default: rhai).\n\
                     \x20 --check           Check that the output file is current.\n",
                    usage()
                );
                std::process::exit(0);
            }
            "--grammar" => {
                grammar = Some(std::path::PathBuf::from(
                    args.next()
                        .ok_or_else(|| "missing value for --grammar".to_string())?,
                ));
            }
            "--output" => {
                output = Some(std::path::PathBuf::from(
                    args.next()
                        .ok_or_else(|| "missing value for --output".to_string())?,
                ));
            }
            "--callbacks" => {
                callbacks =
                    Some(std::path::PathBuf::from(args.next().ok_or_else(|| {
                        "missing value for --callbacks".to_string()
                    })?));
            }
            "--callbacks-module" => {
                callbacks_module = args
                    .next()
                    .ok_or_else(|| "missing value for --callbacks-module".to_string())?;
            }
            "--rhai-crate" => {
                rhai_crate = args
                    .next()
                    .ok_or_else(|| "missing value for --rhai-crate".to_string())?;
            }
            "--check" => check = true,
            value if grammar.is_none() && !value.starts_with('-') => {
                grammar = Some(std::path::PathBuf::from(value));
            }
            value if output.is_none() && !value.starts_with('-') => {
                output = Some(std::path::PathBuf::from(value));
            }
            value => return Err(format!("unknown argument `{value}`")),
        }
    }

    let grammar = grammar.ok_or_else(|| usage().to_string())?;
    if check && output.is_none() {
        return Err("--check requires --output <file>".to_string());
    }
    validate_rhai_crate(&rhai_crate)?;
    Ok((
        grammar,
        output,
        callbacks,
        callbacks_module,
        rhai_crate,
        check,
    ))
}

fn validate_rhai_crate(name: &str) -> Result<(), String> {
    // Only one Rust identifier is accepted, not an arbitrary path or source
    // fragment: this value is inserted into a generated `use` statement.
    // Raw identifiers allow keyword crate aliases, except Rust's path roots.
    let (raw, identifier) = name
        .strip_prefix("r#")
        .map_or((false, name), |name| (true, name));
    let mut chars = identifier.chars();
    let valid = chars
        .next()
        .map_or(false, |ch| ch.is_ascii_alphabetic() || ch == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && identifier != "_"
        && !matches!(identifier, "self" | "Self" | "super" | "crate")
        && (raw
            || !matches!(
                identifier,
                "as" | "async"
                    | "await"
                    | "break"
                    | "const"
                    | "continue"
                    | "dyn"
                    | "else"
                    | "enum"
                    | "extern"
                    | "false"
                    | "fn"
                    | "for"
                    | "if"
                    | "impl"
                    | "in"
                    | "let"
                    | "loop"
                    | "match"
                    | "mod"
                    | "move"
                    | "mut"
                    | "pub"
                    | "ref"
                    | "return"
                    | "static"
                    | "struct"
                    | "trait"
                    | "true"
                    | "type"
                    | "unsafe"
                    | "use"
                    | "where"
                    | "while"
                    | "abstract"
                    | "become"
                    | "box"
                    | "do"
                    | "final"
                    | "macro"
                    | "override"
                    | "priv"
                    | "typeof"
                    | "unsized"
                    | "virtual"
                    | "yield"
                    | "try"
            ));
    if valid {
        Ok(())
    } else {
        Err(format!("invalid --rhai-crate identifier `{name}`"))
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("rhai-syntax-gen: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let (grammar_path, output_path, callbacks_path, callbacks_module, rhai_crate, check) =
        parse_args()?;
    let source = std::fs::read_to_string(&grammar_path)
        .map_err(|error| format!("cannot read grammar `{}`: {error}", grammar_path.display()))?;
    let generated = generate_with_crate(&source, &rhai_crate)?;

    // Registration output is reproducible and may be checked/replaced; the
    // optional callback file is write-once and remains the consumer's code.
    match output_path {
        Some(path) => {
            let current = write_output(&path, &generated.source, check)?;
            if check && !current {
                eprintln!("generated syntax is stale: {}", path.display());
                std::process::exit(1);
            }
        }
        None => {
            if check {
                return Err("--check requires --output <file>".to_string());
            }
            print!("{}", generated.source);
        }
    }
    if let Some(callbacks_path) = callbacks_path {
        let current = write_callback_stub(
            &callbacks_path,
            &generated.rules,
            &callbacks_module,
            &rhai_crate,
            check,
        )?;
        if check && !current {
            eprintln!("callback stubs are missing: {}", callbacks_path.display());
            std::process::exit(1);
        }
    }
    Ok(())
}
