//! Generates Rhai custom-syntax registration code from a small Ungrammar subset.
//!
//! The pipeline has three parts:
//!
//! 1. Normalize the grammar and encode each repeat as an ordinary
//!    Ungrammar node reference with bounds in a side table. Ungrammar parses
//!    the resulting source without needing to know about repeat syntax.
//! 2. Lower the parsed rules to a graph and check each starting keyword for
//!    ambiguous patterns and unsupported lookahead decisions.
//! 3. Emit the graph and shared callbacks. Rhai parses the expressions and
//!    blocks; the callbacks recognize the surrounding syntax and reconstruct
//!    the named captures from the matched path.

mod graph;

const MAX_NORMALIZED_GRAMMAR_BYTES: usize = 4 * 1024 * 1024;
const MAX_NESTED_REPETITIONS: usize = 128;

/// Repetition bounds and optional one-character separator for a normalized node.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RepeatSpec {
    /// Minimum number of matched occurrences.
    min: usize,
    /// Maximum number of matched occurrences, or `None` for an unbounded repeat.
    max: Option<usize>,
    /// Punctuation token required between occurrences, never after the final one.
    separator: Option<String>,
}

type Repetitions = std::collections::BTreeMap<String, RepeatSpec>;

/// Generated source and registration metadata.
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
    /// Whether this rule contains a raw-text marker.
    pub raw: bool,
}

/// Generate Rust custom-syntax registration from the supported ungrammar subset.
pub fn generate(source: &str) -> Result<GeneratedSyntax, String> {
    generate_with_crate(source, "rhai")
}

fn generate_with_crate(source: &str, rhai_crate: &str) -> Result<GeneratedSyntax, String> {
    // Normalize line endings before preprocessing so generated files and
    // `--check` results do not depend on the input file's line-ending style.
    let source = source.replace("\r\n", "\n").replace('\r', "\n");
    let (normalized, repetitions) = expand_bounded_repetitions(&source)?;
    let grammar = normalized
        .parse::<ungrammar::Grammar>()
        .map_err(|error| format!("grammar syntax error: {error}"))?;

    let (graph, rules, keywords) = graph::Graph::compile(&grammar, &repetitions)?;
    let source = graph.render(&rules, &keywords, rhai_crate);
    Ok(GeneratedSyntax { source, rules })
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
        "symbol_rule".to_string()
    } else if value.chars().next().unwrap().is_ascii_digit() {
        format!("rule_{value}")
    } else {
        value
    }
}

// Normalize repeat operators to fresh node references, append each unit's
// definition, and record its bounds and optional separator. An outer repeat can
// reference an inner synthetic node without copying its body. The graph builder
// lowers these nodes without exposing them as registrations.
fn expand_bounded_repetitions(source: &str) -> Result<(String, Repetitions), String> {
    let mut output = String::new();
    let mut rest = source;
    let mut repetitions = std::collections::BTreeMap::new();
    let mut depths = std::collections::BTreeMap::new();
    let mut definitions = String::new();
    let mut next_name = 0usize;
    let identifiers = source
        .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
        .collect::<std::collections::BTreeSet<_>>();
    while let Some(open) = find_repeat_open(rest) {
        ensure_normalized_size(output.len(), open)?;
        output.push_str(&rest[..open]);
        let (close, minimum, maximum) = if rest.as_bytes()[open] == b'{' {
            let close = open
                + rest[open..]
                    .find('}')
                    .ok_or("malformed bounded repetition: missing `}`")?;
            let bounds = rest[open + 1..close].trim();
            let (minimum, maximum) = if let Some((min, max)) = bounds.split_once(',') {
                (
                    parse_bound(min, "minimum")?,
                    if max.trim().is_empty() {
                        None
                    } else {
                        Some(parse_bound(max, "maximum")?)
                    },
                )
            } else {
                let value = parse_bound(bounds, "bound")?;
                (value, Some(value))
            };
            (close, minimum, maximum)
        } else {
            // Normalize both postfix operators through the same repeat-node
            // path as braces, so nesting, naming, and validation stay shared.
            (open, usize::from(rest.as_bytes()[open] == b'+'), None)
        };
        if maximum.map_or(false, |max| minimum > max) {
            return Err(format!(
                "malformed bounded repetition: minimum {minimum} exceeds maximum {}",
                maximum.unwrap()
            ));
        }
        let (prefix_end, separator) = if rest.as_bytes()[open] == b'{' {
            (output.len(), None)
        } else {
            match unquoted_separator(&output)? {
                Some((start, separator)) => (start, Some(separator)),
                None => (output.len(), None),
            }
        };
        let unit_start = find_repeat_unit_start(&output[..prefix_end], rest, open);
        let unit = output[unit_start..prefix_end].trim_end().to_string();
        output.truncate(unit_start);
        let remainder = &rest[close + 1..];

        if maximum != Some(0) {
            let depth = unit
                .split(|ch: char| !ch.is_alphanumeric() && ch != '_')
                .filter_map(|name| depths.get(name))
                .copied()
                .max()
                .unwrap_or(0)
                + 1;
            if depth > MAX_NESTED_REPETITIONS {
                return Err(format!(
                    "repetitions cannot be nested more than {MAX_NESTED_REPETITIONS} levels"
                ));
            }
            // Ungrammar node names do not accept digits. Use a letter suffix
            // and skip any identifier present in the input.
            let name = loop {
                let mut suffix = String::new();
                let mut number = next_name;
                loop {
                    suffix.push(char::from(b'a' + (number % 26) as u8));
                    number /= 26;
                    if number == 0 {
                        break;
                    }
                }
                let name = format!("RhaiSyntaxGenRepeat{suffix}");
                next_name += 1;
                if !identifiers.contains(name.as_str()) {
                    break name;
                }
            };
            ensure_normalized_size(output.len(), name.len() + 2)?;
            output.push(' ');
            output.push_str(&name);
            output.push(' ');
            let definition = format!("\n{name} = {unit}\n");
            ensure_normalized_size(definitions.len(), definition.len())?;
            definitions.push_str(&definition);
            depths.insert(name.clone(), depth);
            repetitions.insert(
                name,
                RepeatSpec {
                    min: minimum,
                    max: maximum,
                    separator,
                },
            );
        }

        // One bare punctuation character immediately before `*` or `+` is
        // generator sugar for a separator between repeated units. Require it to
        // touch the unit: `'item'.+` is dot-separated items, while `'item' .+`
        // is not sugar. Keep multi-character operators out of this extension:
        // Rhai may tokenize them as one symbol rather than individual characters.
        fn unquoted_separator(prefix: &str) -> Result<Option<(usize, String)>, String> {
            let mut start = prefix.len();
            for (index, ch) in prefix.char_indices().rev() {
                if !unquoted_separator_char(ch) {
                    break;
                }
                start = index;
            }
            if start == prefix.len()
                || start == 0
                || prefix[..start]
                    .chars()
                    .next_back()
                    .map_or(true, char::is_whitespace)
            {
                return Ok(None);
            }
            if prefix[start..].chars().count() > 1 {
                return Err("separated repetition supports one punctuation character".into());
            }
            Ok(Some((start, prefix[start..].to_string())))
        }

        fn unquoted_separator_char(ch: char) -> bool {
            ch.is_ascii_punctuation()
                && !matches!(
                    ch,
                    '\'' | '(' | ')' | '{' | '}' | '?' | '*' | '+' | '|' | '/' | '\\'
                )
        }
        rest = remainder;
    }
    ensure_normalized_size(output.len(), rest.len())?;
    output.push_str(rest);
    ensure_normalized_size(output.len(), definitions.len())?;
    output.push_str(&definitions);
    Ok((output, repetitions))
}

fn ensure_normalized_size(current: usize, additional: usize) -> Result<(), String> {
    if current.saturating_add(additional) > MAX_NORMALIZED_GRAMMAR_BYTES {
        Err(normalized_size_error())
    } else {
        Ok(())
    }
}

fn normalized_size_error() -> String {
    format!(
        "bounded-repetition normalization exceeds the {MAX_NORMALIZED_GRAMMAR_BYTES}-byte limit; \
         simplify nested repetitions"
    )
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
        } else if matches!(ch, '{' | '*' | '+') {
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

// Scan backward from a repeat operator to find the preceding parenthesized
// group, quoted token, or identifier to repeat. Keep an adjacent label with a
// quoted token so captures remain attached to each occurrence. This is a
// preprocessing step, not a general parser for Ungrammar or Rhai expressions.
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
            let label_prefix = before[..start].trim_end();
            if label_prefix.ends_with(':') {
                let label_end = label_prefix.len() - 1;
                let label_start = label_prefix[..label_end]
                    .char_indices()
                    .rev()
                    .take_while(|(_, ch)| ch.is_ascii_alphanumeric() || *ch == '_')
                    .map(|(index, _)| index)
                    .last();
                if let Some(label_start) = label_start {
                    start = label_start;
                }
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
        if rule.raw {
            output.push_str(&format!(
                "pub fn parse_{rust_name}_raw(_text: &mut String, _ch: char) -> bool {{\n\
                 \x20   todo!(\"implement the {rust_name} raw character callback\")\n\
                 }}\n\n"
            ));
        }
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
        assert_eq!(generated.source, generate(
            "Query = 'find' target:'$expr$' ('where' filter:'$expr$')? ('order' key:'$ident$'){1,2}",
        ).unwrap().source);
    }

    #[test]
    fn rejects_nullable_unbounded_repetition_and_unknown_marker() {
        let error = generate("Query = 'find' ('a'?)*").unwrap_err();
        assert!(error.contains("unbounded"));

        let error = generate("Query = 'find' '$float$'").unwrap_err();
        assert!(error.contains("unsupported Rhai marker"));
    }

    #[test]
    fn raw_rules_require_deterministic_unbuffered_sequences() {
        for source in [
            "Query = 'find' ('a' | 'b') '$raw$'",
            "Query = 'find' 'a'? '$raw$'",
            "Query = 'find' '$expr$' '$raw$'",
            "Query = 'find' '$raw$'\nOther = 'find' 'other'",
        ] {
            assert!(generate(source).is_err(), "{source}");
        }
        let generated = generate("Raw = 'raw' text:'$raw$'\nOther = 'other' ('a' | 'b')").unwrap();
        let stub = render_callback_stub(&generated.rules, "generated_syntax", "rhai");
        assert!(stub.contains("pub fn parse_raw_raw("));
        assert!(!stub.contains("pub fn parse_other_raw("));
    }

    #[test]
    fn repetition_normalization_preserves_nested_units_without_copying() {
        let source = format!(
            "Query = 'find' {}'a'{}",
            "(".repeat(16),
            "){0,64}".repeat(16)
        );
        let (normalized, repetitions) = expand_bounded_repetitions(&source).unwrap();
        assert_eq!(repetitions.len(), 16);
        assert!(normalized.len() < 2_000);
        assert!(normalized.parse::<ungrammar::Grammar>().is_ok());

        let nested = |count: usize| {
            format!(
                "Query = 'find' {}'a'{}",
                "(".repeat(count),
                "){1}".repeat(count)
            )
        };
        assert!(expand_bounded_repetitions(&nested(MAX_NESTED_REPETITIONS)).is_ok());
        let error = expand_bounded_repetitions(&nested(MAX_NESTED_REPETITIONS + 1)).unwrap_err();
        assert!(error.contains("nested more than 128 levels"), "{error}");

        let error = generate("Query = 'find' ('$float$'){1,2}").unwrap_err();
        assert!(error.contains("unsupported Rhai marker"), "{error}");
        let error = generate("Query = 'find' (('a'?)* ){1,2}").unwrap_err();
        assert!(error.contains("unbounded"), "{error}");
    }

    #[test]
    fn rejects_duplicate_patterns() {
        for source in [
            "Query = 'find' 'name' | 'find' 'name'",
            "Query = 'find' ('a'? 'b'){1,2} | 'find' 'b' 'b'",
            "Query = 'find' ('a'?)? 'b'",
            "Query = 'find' ('a'{0,64}){0,64}",
        ] {
            let error = generate(source).unwrap_err();
            assert!(error.contains("duplicate pattern"), "{error}");
        }
        assert!(generate("Query = 'find' ('a' 'b' | 'a' 'c') 'd'").is_ok());
    }

    #[test]
    fn repeated_bodies_are_shared_independently_of_the_bound() {
        let generate = |n| {
            let source = format!("Query = 'find' ('a' | 'b'){{1,{n}}}");
            let (normalized, repetitions) = expand_bounded_repetitions(&source).unwrap();
            let grammar = normalized.parse().unwrap();
            let (graph, rules, keywords) = graph::Graph::compile(&grammar, &repetitions).unwrap();
            graph.render(&rules, &keywords, "rhai")
        };
        let small = generate(13);
        let large = generate(64);
        let tokens = |source: &str| {
            source
                .lines()
                .filter(|line| line.starts_with("Token {"))
                .count()
        };
        assert_eq!(tokens(&small), 3);
        assert_eq!(tokens(&large), 3);
        assert_eq!(
            large
                .lines()
                .filter(|line| line.starts_with("RepeatStart {"))
                .count(),
            1
        );
        // Only choice names and bound digits grow, not copies of the body.
        assert!(large.len() - small.len() < 1_000);
    }

    #[test]
    fn fixed_sequences_omit_graph_parsing_support() {
        let source = generate("Query = 'find' group:('(' value:'$expr$' ')')")
            .unwrap()
            .source;
        assert!(!source.contains("struct Cursor"));
        assert!(!source.contains("const GRAPH:"));
        assert!(source.len() < 16_000, "{}", source.len());
    }

    #[test]
    fn graph_and_lookahead_limits_report_errors() {
        let error = generate("Query = 'find' (('a'{64}){64}){64}").unwrap_err();
        assert!(error.contains("lookahead analysis limit"), "{error}");
        let error = generate("Query = 'find' ('a' | 'b'){0,20} 'a' ('a' | 'b'){20}").unwrap_err();
        assert!(error.contains("lookahead analysis limit"), "{error}");
    }

    #[test]
    fn repetition_bounds_are_limited_by_graph_and_analysis() {
        assert!(generate("Query = 'find' 'a'{65}").is_ok());
        assert!(generate("Query = 'find' 'a'{1,65} 'done'").is_ok());

        for bounds in [format!("{}", usize::MAX), format!("0,{}", usize::MAX)] {
            let error = generate(&format!("Query = 'find' 'a'{{{bounds}}}")).unwrap_err();
            assert!(error.contains("lookahead analysis limit"), "{error}");
        }

        let error = generate("Query = 'find' 'a'{16385}").unwrap_err();
        assert!(error.contains("lookahead analysis limit"), "{error}");
    }

    #[test]
    fn fixed_repetition_of_empty_graph_finishes() {
        // Build an empty synthetic repeat directly: normalization normally
        // removes {0}, but lowering must remain bounded if it receives one.
        let grammar = "Query = 'find' Outer\nOuter = Inner\nInner = 'a'"
            .parse()
            .unwrap();
        let repetitions = [
            (
                "Outer".into(),
                RepeatSpec {
                    min: usize::MAX,
                    max: Some(usize::MAX),
                    separator: None,
                },
            ),
            (
                "Inner".into(),
                RepeatSpec {
                    min: 0,
                    max: Some(0),
                    separator: None,
                },
            ),
        ]
        .into_iter()
        .collect();
        graph::Graph::compile(&grammar, &repetitions).unwrap();
    }

    #[test]
    fn unquoted_separator_sugar_requires_adjacency_and_keeps_quoted_terminals() {
        let (normalized, repetitions) =
            expand_bounded_repetitions("Query = 'find' item:'$ident$',*").unwrap();
        assert_eq!(
            repetitions.values().next().unwrap().separator.as_deref(),
            Some(",")
        );
        assert!(normalized.contains("= item:'$ident$'"));

        let (normalized, repetitions) =
            expand_bounded_repetitions("Query = 'find' item:'$ident$'.+").unwrap();
        assert_eq!(
            repetitions.values().next().unwrap().separator.as_deref(),
            Some(".")
        );
        assert!(normalized.contains("= item:'$ident$'"));

        let error = expand_bounded_repetitions("Query = 'find' item:'$ident$'::+").unwrap_err();
        assert!(error.contains("one punctuation character"), "{error}");

        let (_, repetitions) = expand_bounded_repetitions("Query = 'find' 'item' ','*").unwrap();
        assert_eq!(repetitions.values().next().unwrap().separator, None);

        for source in [
            "Query = 'find' item:'$ident$' ,*",
            "Query = 'find' item:'$ident$', *",
            "Query = 'find' item:'$ident$'. +",
        ] {
            let (_, repetitions) = expand_bounded_repetitions(source).unwrap();
            assert_eq!(
                repetitions.values().next().unwrap().separator,
                None,
                "{source}"
            );
        }
    }

    #[test]
    fn unbounded_repetitions_validate_cycles_without_expansion() {
        for source in [
            "Query = 'find' 'a'* 'done'",
            "Query = 'find' 'a'+ 'done'",
            "Query = 'find' 'a'{2,} 'done'",
            "Query = 'find' ('begin' 'a'+ 'end')+ 'done'",
            "Query = 'find' 'a'* 'a' 'done'",
        ] {
            assert!(generate(source).is_ok(), "{source}");
        }
        for source in [
            "Query = 'find' ('a'?)*",
            "Query = 'find' ('a'*)+",
            "Query = 'find' ('a'{0,3}){1,}",
            "Query = 'find' Empty*\nEmpty = 'a'?",
        ] {
            let error = generate(source).unwrap_err();
            assert!(
                error.contains("unbounded repetition body can match empty input"),
                "{source}: {error}"
            );
        }
        for source in [
            "Query = 'find' 'a'* 'a'* 'done'",
            "Query = 'find' 'a'+ | 'find' 'a'+",
            "Query = 'find' ('a'+){2} 'done'",
        ] {
            let error = generate(source).unwrap_err();
            assert!(error.contains("duplicate pattern"), "{source}: {error}");
        }
        for source in ["Query = 'find' 'a'{,3}", "Query = 'find' 'a'{}"] {
            assert!(generate(source).is_err(), "{source}");
        }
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
        assert!(generated
            .source
            .contains(r#"["}", "$ident$", "{", "find"]"#));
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
            ("@", "symbol_rule"),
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
        let collision = generate(
            "ReadCommand = 'other'\nUserRead = 'readCommand' 'user'\nHTTPServer = 'readCommand' 'http'",
        )
        .unwrap();
        assert!(collision.source.contains("pub fn register_read_command<"));
        assert!(collision
            .source
            .contains("pub fn register_read_command_keyword<"));

        let collision = generate("Rule = 'rule'\nRuleA = '@' 'a'\nRuleB = '@' 'b'").unwrap();
        assert!(collision.source.contains("pub fn register_rule<"));
        assert!(collision.source.contains("pub fn register_symbol_rule<"));

        let collision = generate(
            "SymbolRule = 'named'\n\
             SymbolRuleKeyword = 'named_keyword'\n\
             RuleA = '@' 'a'\n\
             RuleB = '@' 'b'",
        )
        .unwrap();
        assert!(collision.source.contains("pub fn register_symbol_rule<"));
        assert!(collision
            .source
            .contains("pub fn register_symbol_rule_keyword_2<"));
    }

    #[test]
    fn generated_variant_parses_expression_postfix_access() {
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
            raw: false,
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
