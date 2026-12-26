// This interpreter runs while Rhai compiles a script, never while it evaluates
// one. Ordinary callbacks replay the already consumed segment prefix. Raw
// callbacks instead retain progress because character callbacks may have side
// effects and must not run twice. Both paths finalize the same record format.
use __rhai_syntax_gen_alloc::{collections::BTreeSet, format, string::String};
use __rhai_syntax_gen_rhai::{LexError, Position};
type SyntaxInstruction = Instruction<&'static str, &'static [usize]>;
// A label and half-open range in Match.values. Nested groups share the same
// flat value storage; their capture spans are emitted before enclosing spans.
type Span = (&'static str, usize, usize);

/// A value held temporarily while reconstructing the accepted path.
#[derive(Clone)]
enum Value {
    /// Index into Rhai's expression inputs.
    Input(usize),
    /// Static grammar token retained inside a labeled capture.
    Literal(&'static str),
    /// Text returned by the `$raw$` character callback.
    Raw(String),
}

/// Capture data for one candidate path through the syntax graph.
#[derive(Clone, Default)]
struct Match {
    /// Whether this pass should retain capture metadata or only match position.
    record: bool,
    /// Flat, match-ordered values referenced by the capture spans.
    values: Vec<Value>,
    /// Named captures as (label, start, end) ranges into `values`.
    spans: Vec<Span>,
    /// Branches in grammar order; unset repeat slots are removed on acceptance.
    branches: Vec<SyntaxBranch>,
    /// Start offsets for nested labeled groups currently being parsed.
    groups: Vec<usize>,
    /// Next Rhai expression-input index, including unnamed markers but excluding raw text.
    inputs: usize,
}

impl Match {
    fn consume(&mut self, token: usize, raw: Option<&str>) -> Result<(), ParseError> {
        if !self.record {
            return Ok(());
        }
        let text = TOKENS[token];
        let value = if text == "$raw$" {
            Value::Raw(
                raw.ok_or_else(|| syntax_error(text, "missing raw text"))?
                    .into(),
            )
        } else if marker(text) {
            let input = self.inputs;
            self.inputs += 1;
            Value::Input(input)
        } else {
            Value::Literal(text)
        };
        if !self.groups.is_empty() {
            self.values.push(value);
        }
        Ok(())
    }

    fn finish(mut self, owner: usize) -> Result<String, ParseError> {
        if !self.record || !self.groups.is_empty() {
            return Err(syntax_error("", "unclosed custom syntax capture"));
        }
        // A zero-count repeat leaves its reserved branch slot unset. Removing
        // only those slots preserves the order of all real, nested choices.
        self.branches.retain(|branch| branch.choice.is_some());
        // Use a built-in string, not a custom Rust value: Grain can serialize
        // it, even with no_object/no_index. Byte lengths delimit arbitrary raw
        // text without JSON escaping or a second parser dependency.
        let mut text = format!(
            "syntax {owner} {} {} {} {}\n",
            self.inputs,
            self.values.len(),
            self.spans.len(),
            self.branches.len()
        );
        for value in self.values {
            match value {
                Value::Input(index) => text.push_str(&format!("input {index}\n")),
                Value::Literal(value) => {
                    text.push_str(&format!("literal {}:{value}\n", value.len()))
                }
                Value::Raw(value) => text.push_str(&format!("raw {}:{value}\n", value.len())),
            }
        }
        for (name, start, end) in self.spans {
            text.push_str(&format!("span {name} {start} {end}\n"));
        }
        for branch in self.branches {
            if let Some(choice) = branch.choice {
                text.push_str(&format!("branch {} {choice}\n", branch.label));
            }
        }
        Ok(text)
    }
}

/// Runtime count for one active repetition on a candidate parser path.
#[derive(Clone)]
struct RepeatCounter {
    /// Graph index of the repetition that owns this counter.
    start: usize,
    /// Number of completed body matches.
    count: usize,
    /// Reserved branch position, if this repeat reports a count choice.
    branch_slot: Option<usize>,
}

/// One candidate path through the generated graph.
#[derive(Clone)]
struct Cursor {
    /// Next graph instruction to process.
    node: usize,
    /// Active repetition counters, ordered outermost to innermost.
    repeats: Vec<RepeatCounter>,
    /// Capture metadata accumulated by this path when recording is enabled.
    matched: Match,
}

fn syntax_error(token: &str, message: impl Into<String>) -> ParseError {
    LexError::ImproperSymbol(token.into(), message.into()).into_err(Position::NONE)
}

fn close(mut pending: Vec<Cursor>) -> Result<Vec<Cursor>, ParseError> {
    let mut frontier = Vec::new();
    let mut visited = BTreeSet::new();
    while let Some(mut cursor) = pending.pop() {
        let key = (
            cursor.node,
            cursor
                .repeats
                .iter()
                .map(|counter| (counter.start, counter.count))
                .collect::<Vec<_>>(),
        );
        // Identity includes the repeat stack, not just the instruction: two
        // bounded counts can have different legal exits. Capture histories are
        // excluded because validation rejects two routes accepting the same
        // input. Once routes converge, retaining either cannot lose a unique
        // accepted suffix. Keep this invariant in sync with graph::closure.
        if !visited.insert(key) {
            continue;
        }
        match GRAPH[cursor.node] {
            Instruction::Token { .. } | Instruction::Accept { .. } => frontier.push(cursor),
            Instruction::Fork { children } => {
                for &node in children {
                    let mut child = cursor.clone();
                    child.node = node;
                    pending.push(child);
                }
            }
            Instruction::Open { next } => {
                if cursor.matched.record {
                    cursor.matched.groups.push(cursor.matched.values.len());
                }
                cursor.node = next;
                pending.push(cursor);
            }
            Instruction::Close { name, next } => {
                if cursor.matched.record {
                    let start = cursor
                        .matched
                        .groups
                        .pop()
                        .ok_or_else(|| syntax_error(name, "invalid capture boundary"))?;
                    cursor
                        .matched
                        .spans
                        .push((name, start, cursor.matched.values.len()));
                }
                cursor.node = next;
                pending.push(cursor);
            }
            Instruction::Branch {
                label,
                choice,
                next,
            } => {
                if cursor.matched.record {
                    cursor.matched.branches.push(SyntaxBranch {
                        label,
                        choice: Some(choice),
                    });
                }
                cursor.node = next;
                pending.push(cursor);
            }
            Instruction::RepeatStart {
                label,
                min,
                max,
                body,
                next,
            } => {
                // Reserve the repeat's choice before its inner choices. The
                // count is known only at exit, but branch order is entry order.
                let slot = if cursor.matched.record && max.map_or(true, |max| max > min.max(1)) {
                    let slot = cursor.matched.branches.len();
                    cursor.matched.branches.push(SyntaxBranch {
                        label,
                        choice: None,
                    });
                    Some(slot)
                } else {
                    None
                };
                cursor.repeats.push(RepeatCounter {
                    start: cursor.node,
                    count: 0,
                    branch_slot: slot,
                });
                if min == 0 {
                    let mut exit = cursor.clone();
                    exit.repeats.pop();
                    exit.node = next;
                    pending.push(exit);
                }
                if max != Some(0) {
                    cursor.node = body;
                    pending.push(cursor);
                }
            }
            Instruction::RepeatEnd {
                start,
                next_iteration,
            } => {
                let counter = cursor
                    .repeats
                    .last_mut()
                    .ok_or_else(|| syntax_error("", "missing repetition counter"))?;
                if counter.start != start {
                    return Err(syntax_error("", "invalid repetition counter"));
                }
                let Instruction::RepeatStart {
                    min,
                    max,
                    next,
                    ..
                } = GRAPH[start]
                else {
                    return Err(syntax_error("", "invalid repetition instruction"));
                };
                counter.count = counter
                    .count
                    .checked_add(1)
                    .ok_or_else(|| syntax_error("", "repetition count overflow"))?;
                // Above an unbounded minimum, future matching behavior is
                // identical. Selection can saturate; finalization must keep
                // the exact count to report the handler's numeric choice.
                if max.is_none() && !cursor.matched.record {
                    counter.count = counter.count.min(min);
                }
                let (count, slot) = (counter.count, counter.branch_slot);
                if count >= min {
                    let mut exit = cursor.clone();
                    exit.repeats.pop();
                    if let Some(slot) = slot {
                        exit.matched.branches[slot].choice = Some(count - min.max(1));
                    }
                    exit.node = next;
                    pending.push(exit);
                }
                if max.map_or(true, |max| count < max) {
                    cursor.node = next_iteration;
                    pending.push(cursor);
                }
            }
        }
    }
    Ok(frontier)
}

fn advance(
    frontier: Vec<Cursor>,
    token: usize,
    raw: Option<&str>,
) -> Result<Vec<Cursor>, ParseError> {
    let mut pending = Vec::new();
    for mut cursor in frontier {
        if let Instruction::Token {
            token: expected,
            next,
        } = GRAPH[cursor.node]
        {
            if expected == token {
                cursor.matched.consume(token, raw)?;
                cursor.node = next;
                pending.push(cursor);
            }
        }
    }
    close(pending)
}

fn matching(
    roots: &[usize],
    symbols: &[ImmutableString],
    record: bool,
) -> Result<Vec<Cursor>, ParseError> {
    let mut frontier = close(
        roots
            .iter()
            .map(|&node| Cursor {
                node,
                repeats: Vec::new(),
                matched: Match {
                    record,
                    ..Match::default()
                },
            })
            .collect(),
    )?;
    for symbol in symbols {
        let mut pending = Vec::new();
        for mut cursor in frontier {
            if let Instruction::Token { token, next } = GRAPH[cursor.node] {
                let expected = TOKENS[token];
                // Rhai retains $expr$/$block$ in this history but replaces
                // $ident$ with the identifier's spelling. These strings have
                // already been parsed by Rhai; do not parse expressions here.
                // Grammar validation excludes ambiguous literal/marker cases.
                let matches = expected == symbol.as_str()
                    || (expected == "$ident$"
                        && symbol
                            .chars()
                            .next()
                            .map_or(false, |ch| ch == '_' || ch.is_alphabetic()));
                if matches {
                    cursor.matched.consume(token, None)?;
                    cursor.node = next;
                    pending.push(cursor);
                }
            }
        }
        frontier = close(pending)?;
    }
    Ok(frontier)
}

fn select(frontier: &[Cursor], lookahead: &str) -> Option<usize> {
    // Select a Rhai parse operation, not a single grammar route. All routes
    // requesting that operation remain eligible on the next prefix replay.
    let mut fallback = None;
    for cursor in frontier {
        if let Instruction::Token { token, .. } = GRAPH[cursor.node] {
            match TOKENS[token] {
                "$block$" if lookahead == "{" => return Some(token),
                "$block$" if fallback.is_none() => fallback = Some(token),
                "$ident$" | "$expr$" => fallback = Some(token),
                literal if !marker(literal) && literal == lookahead => return Some(token),
                _ => {}
            }
        }
    }
    fallback
}

fn finish(frontier: Vec<Cursor>, keyword: &str) -> Result<Dynamic, ParseError> {
    for cursor in frontier {
        if let Instruction::Accept { owner } = GRAPH[cursor.node] {
            if !cursor.repeats.is_empty() {
                return Err(syntax_error(keyword, "unfinished repetition"));
            }
            return Ok(cursor.matched.finish(owner)?.into());
        }
    }
    Err(syntax_error(
        keyword,
        format!("unexpected token in `{keyword}` syntax"),
    ))
}

fn syntax_parser(
    engine: &mut Engine,
    keyword: &'static str,
    roots: &'static [usize],
) -> Result<
    impl Fn(&[ImmutableString], &str, &mut Dynamic) -> Result<Option<ImmutableString>, ParseError>,
    ParseError,
> {
    let tokens: Vec<_> = TOKENS
        .iter()
        .map(|&token| engine.get_interned_string(token))
        .collect();
    Ok(
        move |symbols: &[ImmutableString], lookahead: &str, state: &mut Dynamic| {
            // This deliberately trades persistent trace machinery for O(n^2)
            // prefix work. n counts custom-syntax segments, not expression
            // tokens. Unbounded grammars opt into this cost for long clauses.
            let frontier = matching(roots, symbols, false)?;
            if let Some(token) = select(&frontier, lookahead) {
                return Ok(Some(tokens[token].clone()));
            }
            // Only acceptance reconstructs captures. The final state contains
            // no frontier/counters; eval_syntax reads records, not the graph.
            *state = finish(matching(roots, symbols, true)?, keyword)?;
            Ok(None)
        },
    )
}

/// Incremental state for `$raw$` parsing, whose callback must not be replayed.
#[derive(Clone)]
struct RawProgress {
    /// Reachable graph positions after the most recently consumed segment.
    frontier: Vec<Cursor>,
    /// Active raw token and its accumulated text, if character mode is active.
    active: Option<(usize, String)>,
}

fn syntax_raw_parser(
    engine: &mut Engine,
    keyword: &'static str,
    roots: &'static [usize],
    raw: impl Fn(&mut String, char) -> bool,
) -> Result<
    impl Fn(&[ImmutableString], &mut Dynamic) -> Result<Option<ImmutableString>, ParseError>,
    ParseError,
> {
    let tokens: Vec<_> = TOKENS
        .iter()
        .map(|&token| engine.get_interned_string(token))
        .collect();
    Ok(move |symbols: &[ImmutableString], state: &mut Dynamic| {
        if state.is_unit() {
            *state = Dynamic::from(RawProgress {
                frontier: matching(roots, symbols, true)?,
                active: None,
            });
        }
        let mut progress = state
            .write_lock::<RawProgress>()
            .ok_or_else(|| syntax_error(keyword, "invalid raw parser state"))?;
        if let Some((token, mut text)) = progress.active.take() {
            let mut chars = symbols
                .last()
                .ok_or_else(|| syntax_error(keyword, "missing raw character"))?
                .chars();
            let ch = chars.next().ok_or_else(|| {
                syntax_error(
                    keyword,
                    format!("unterminated raw text in `{keyword}` syntax"),
                )
            })?;
            if chars.next().is_some() {
                return Err(syntax_error(keyword, "invalid raw character"));
            }
            if raw(&mut text, ch) {
                progress.active = Some((token, text));
                return Ok(Some(tokens[token].clone()));
            }
            // The terminating character was consumed by Rhai. The callback
            // decides whether it belongs in text; never replay it or the
            // preceding characters when returning to token-mode parsing.
            progress.frontier =
                advance(core::mem::take(&mut progress.frontier), token, Some(&text))?;
        }
        if let Some(token) = progress
            .frontier
            .iter()
            .find_map(|cursor| match GRAPH[cursor.node] {
                Instruction::Token { token, .. } => Some(token),
                _ => None,
            })
        {
            if TOKENS[token] == "$raw$" {
                progress.active = Some((token, String::new()));
            } else {
                // Advance before asking Rhai to consume the literal/marker.
                // The next callback occurs only after successful consumption;
                // on failure Rhai discards this unfinished syntax entirely.
                progress.frontier = advance(core::mem::take(&mut progress.frontier), token, None)?;
            }
            return Ok(Some(tokens[token].clone()));
        }
        let finalized = finish(core::mem::take(&mut progress.frontier), keyword)?;
        drop(progress);
        *state = finalized;
        Ok(None)
    })
}
