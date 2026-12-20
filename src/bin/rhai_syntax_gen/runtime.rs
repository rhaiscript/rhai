// Generated custom-syntax parsing has two phases:
//
// - While compiling a script, Rhai asks for each next segment. ParseProgress
//   keeps the reachable graph positions and their partial traces in the
//   per-parse Dynamic. Rhai, not this code, parses marker inputs.
// - When the parser accepts, it stores only the matched trace as a built-in
//   string in the compiled syntax. Evaluation replays that trace against the
//   marker expressions provided by Rhai, without walking alternatives again.

use __rhai_syntax_gen_rhai::{
    Dynamic, Engine, EvalAltResult, EvalContext, Expression, ImmutableString, LexError, ParseError,
    Position, Shared,
};
extern crate alloc as __rhai_syntax_gen_alloc;
use __rhai_syntax_gen_alloc::{
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec::Vec,
};

type RhaiResult = Result<Dynamic, Box<EvalAltResult>>;
type SyntaxInstruction = Instruction<&'static str, &'static [usize]>;
// Instruction ID plus a back-pointer to the previous trace entry.
type Cursor = (usize, Option<usize>);

#[derive(Clone, Default)]
struct ParseProgress {
    // Positions waiting for Rhai to consume a segment, or ready to accept.
    frontier: Vec<Cursor>,
    // Append-only arena: positions that share a history share its back-pointers
    // instead of cloning their path. Only the accepting chain is persisted.
    trace: Vec<Cursor>,
    raw: Vec<String>,
    raw_active: Option<(usize, String)>,
}

impl ParseProgress {
    fn record(&mut self, step: Cursor) -> Option<usize> {
        let index = self.trace.len();
        self.trace.push(step);
        Some(index)
    }

    // Walk the non-consuming (epsilon) edges, recording capture and choice
    // events until reaching a token or an accept instruction.
    fn close(&mut self, mut pending: Vec<Cursor>) {
        // If two paths reach the same instruction on this prefix, any suffix
        // accepted from there would match twice. The generator rejects such
        // grammars, so keeping just one cursor cannot lose a unique match.
        let mut visited = BTreeSet::new();
        while let Some(step @ (node, previous)) = pending.pop() {
            if !visited.insert(node) {
                continue;
            }
            if let Some(children) = GRAPH[node].epsilon() {
                let previous = if matches!(GRAPH[node], Instruction::Fork(_)) {
                    previous
                } else {
                    self.record(step)
                };
                pending.extend(children.iter().map(|&child| (child, previous)));
            } else {
                self.frontier.push(step);
            }
        }
    }

    // Keep every path that requests this token; a common prefix is not a
    // decision. The next closure can still contain several possible paths.
    fn advance(&mut self, token: usize) {
        let mut pending = Vec::new();
        for step @ (node, _) in core::mem::take(&mut self.frontier) {
            if let Instruction::Token(expected, next) = GRAPH[node] {
                if token == expected {
                    pending.push((next, self.record(step)));
                }
            }
        }
        self.close(pending);
    }

    // Pick a token or marker operation, not a path. Prefer an exact literal
    // or a block starting at `{`. For a marker fallback, let Rhai report any
    // expression, identifier, or block parsing error with its usual position.
    fn select(&self, lookahead: &str) -> Option<usize> {
        let mut fallback = None;
        for &(node, _) in &self.frontier {
            if let Instruction::Token(token, _) = GRAPH[node] {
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

    fn finish(&self) -> Option<String> {
        let mut cursor = self
            .frontier
            .iter()
            .copied()
            .find(|&(node, _)| matches!(GRAPH[node], Instruction::Accept(_)));
        // The back-pointers yield accept-to-start order; replay reads the
        // string in reverse. Each bounded instruction ID fits in one Unicode
        // scalar above the surrogate range. A built-in string can be stored
        // in Grain bytecode even without Rhai's optional array support.
        let mut encoded = String::new();
        while let Some((node, previous)) = cursor {
            encoded.push(char::from_u32(0x10000 + node as u32)?);
            cursor = previous.map(|index| self.trace[index]);
        }
        if encoded.is_empty() {
            return None;
        }
        if !self.raw.is_empty() {
            // Separate the instruction trace from byte-length-prefixed raw text.
            encoded.push('\0');
            for text in &self.raw {
                encoded.push_str(&format!("{}:", text.len()));
                encoded.push_str(text);
            }
        }
        Some(encoded)
    }
}

fn syntax_error(token: &str, message: impl Into<String>) -> ParseError {
    LexError::ImproperSymbol(token.into(), message.into()).into_err(Position::NONE)
}

fn parser_start(
    engine: &mut Engine,
    keyword: &'static str,
    roots: &'static [usize],
) -> Result<(ParseProgress, BTreeMap<usize, ImmutableString>), ParseError> {
    let keyword_id = TOKENS
        .iter()
        .position(|&token| token == keyword)
        .ok_or_else(|| syntax_error(keyword, "invalid syntax graph keyword"))?;
    // Rhai has already recognized the keyword on entry to the callback.
    // Consume it in the initial graph state anyway: a label can capture it,
    // and advancing it prunes other keywords of a multi-keyword rule.
    let mut initial = ParseProgress::default();
    initial.close(roots.iter().map(|&root| (root, None)).collect());
    initial.advance(keyword_id);

    // Intern only tokens reachable from this keyword and these handlers.
    let mut tokens = BTreeMap::new();
    let mut visited = BTreeSet::new();
    let mut pending: Vec<_> = initial.frontier.iter().map(|&(node, _)| node).collect();
    while let Some(node) = pending.pop() {
        if visited.insert(node) {
            if let Instruction::Token(token, next) = GRAPH[node] {
                tokens
                    .entry(token)
                    .or_insert_with(|| engine.get_interned_string(TOKENS[token]));
                pending.push(next);
            } else if let Some(children) = GRAPH[node].epsilon() {
                pending.extend_from_slice(children);
            }
        }
    }

    Ok((initial, tokens))
}

fn syntax_parser(
    engine: &mut Engine,
    keyword: &'static str,
    roots: &'static [usize],
) -> Result<
    impl Fn(&[ImmutableString], &str, &mut Dynamic) -> Result<Option<ImmutableString>, ParseError>,
    ParseError,
> {
    let (initial, tokens) = parser_start(engine, keyword, roots)?;
    Ok(
        move |_: &[ImmutableString], lookahead: &str, state: &mut Dynamic| {
            if state.is_unit() {
                *state = Dynamic::from(initial.clone());
            }
            let mut progress = state
                .write_lock::<ParseProgress>()
                .ok_or_else(|| syntax_error(lookahead, "invalid syntax parser state"))?;
            if let Some(token) = progress.select(lookahead) {
                let text = tokens
                    .get(&token)
                    .ok_or_else(|| syntax_error(lookahead, "invalid syntax graph token"))?;
                // The next callback only happens if Rhai consumes the
                // requested segment successfully, so advance before returning it.
                progress.advance(token);
                return Ok(Some(text.clone()));
            }
            let trace = progress.finish().ok_or_else(|| {
                syntax_error(lookahead, format!("unexpected token in `{keyword}` syntax"))
            })?;
            // End the borrow before replacing scratch state with the trace
            // that will be carried into evaluation.
            drop(progress);
            *state = trace.into();
            Ok(None)
        },
    )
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
    let (initial, tokens) = parser_start(engine, keyword, roots)?;
    Ok(move |symbols: &[ImmutableString], state: &mut Dynamic| {
        if state.is_unit() {
            *state = Dynamic::from(initial.clone());
        }
        let mut progress = state
            .write_lock::<ParseProgress>()
            .ok_or_else(|| syntax_error(keyword, "invalid syntax parser state"))?;
        if let Some((token, mut text)) = progress.raw_active.take() {
            if symbols.last().map_or(false, |symbol| symbol.is_empty()) {
                return Err(syntax_error(keyword, format!("unterminated raw text in `{keyword}` syntax")));
            }
            let mut chars = symbols
                .last()
                .ok_or_else(|| syntax_error(keyword, "missing raw character"))?
                .chars();
            let ch = chars.next().ok_or_else(|| syntax_error(keyword, "missing raw character"))?;
            if chars.next().is_some() {
                return Err(syntax_error(keyword, "invalid raw character"));
            }
            if raw(&mut text, ch) {
                progress.raw_active = Some((token, text));
                let marker = tokens
                    .get(&token)
                    .ok_or_else(|| syntax_error(keyword, "invalid syntax graph token"))?;
                return Ok(Some(marker.clone()));
            }
            progress.raw.push(text);
            progress.advance(token);
        }
        if let Some(token) = progress.frontier.iter().find_map(|&(node, _)| {
            match GRAPH[node] {
                Instruction::Token(token, _) => Some(token),
                _ => None,
            }
        }) {
            let text = tokens
                .get(&token)
                .ok_or_else(|| syntax_error(keyword, "invalid syntax graph token"))?;
            if TOKENS[token] == "$raw$" {
                progress.raw_active = Some((token, String::new()));
            } else {
                progress.advance(token);
            }
            return Ok(Some(text.clone()));
        }
        let trace = progress.finish().ok_or_else(|| {
            syntax_error(keyword, format!("unexpected end of `{keyword}` syntax"))
        })?;
        drop(progress);
        *state = trace.into();
        Ok(None)
    })
}

// Evaluation must not allocate for typical syntaxes: a custom syntax may run
// in a tight loop. The handler types borrow slices, so the decoder needs
// storage that outlives the handler call but not the evaluation. Each buffer
// below lives in this call's stack frame when it fits `SYNTAX_SCRATCH_INLINE`
// entries and falls back to one heap allocation otherwise. Exact sizes come
// from a cheap counting pass over the trace, so no buffer ever grows.
const SYNTAX_SCRATCH_INLINE: usize = 8;

// A fixed-length buffer, inline when small. Unused inline slots hold copies of
// the filler value, which keeps this free of `unsafe`.
enum Scratch<T> {
    Inline([T; SYNTAX_SCRATCH_INLINE], usize),
    Heap(Vec<T>),
}

impl<T: Copy> Scratch<T> {
    fn new(len: usize, fill: T) -> Self {
        if len <= SYNTAX_SCRATCH_INLINE {
            Self::Inline([fill; SYNTAX_SCRATCH_INLINE], len)
        } else {
            let mut heap = Vec::with_capacity(len);
            heap.resize(len, fill);
            Self::Heap(heap)
        }
    }
}

impl<T> core::ops::Deref for Scratch<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        match self {
            Self::Inline(buffer, len) => &buffer[..*len],
            Self::Heap(buffer) => buffer,
        }
    }
}

impl<T> core::ops::DerefMut for Scratch<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        match self {
            Self::Inline(buffer, len) => &mut buffer[..*len],
            Self::Heap(buffer) => buffer,
        }
    }
}

// An open capture span (start index in the values buffer) or an open repeat
// (index of its reserved branch slot). The lowering nests both properly, so
// one stack tracks them and also checks that the trace is balanced.
#[derive(Clone, Copy)]
enum Frame {
    Group(usize),
    Repeat(usize),
}

// A capture before it can borrow the values buffer: name plus value range.
type Span = (&'static str, usize, usize);

// A reserved slot of a repeat that matched zero times. Real choices are never
// empty (`alt_N`), so this cannot collide with a recorded branch.
const UNSET_BRANCH: SyntaxBranch = SyntaxBranch {
    label: "",
    choice: "",
};

fn trace_node(step: char) -> Option<&'static SyntaxInstruction> {
    GRAPH.get((step as u32).checked_sub(0x10000)? as usize)
}

// Buffer sizes needed to decode one trace.
#[derive(Default)]
struct TraceSize {
    values: usize,
    spans: usize,
    branches: usize,
    frames: usize,
}

fn measure_trace(trace: &str) -> Option<TraceSize> {
    let mut size = TraceSize::default();
    let (mut groups, mut depth) = (0usize, 0usize);
    for step in trace.chars().rev() {
        match *trace_node(step)? {
            // Only segments inside a labeled span are stored as values.
            Instruction::Token(..) if groups > 0 => size.values += 1,
            Instruction::Open(_) => {
                groups += 1;
                depth += 1;
            }
            Instruction::Close(..) => {
                groups = groups.checked_sub(1)?;
                depth = depth.checked_sub(1)?;
                size.spans += 1;
            }
            Instruction::Branch(..) => size.branches += 1,
            Instruction::RepeatStart(_) => {
                size.branches += 1;
                depth += 1;
            }
            Instruction::RepeatEnd(..) => depth = depth.checked_sub(1)?,
            _ => {}
        }
        size.frames = size.frames.max(depth);
    }
    Some(size)
}

// Decode the matched trace, then call `dispatch` with the owning rule and
// captures borrowing this call's scratch buffers.
fn eval_syntax<'a>(
    context: &mut EvalContext,
    inputs: &'a [Expression<'a>],
    state: &Dynamic,
    dispatch: impl FnOnce(&mut EvalContext, usize, SyntaxCaptures<'_>) -> RhaiResult,
) -> RhaiResult {
    let invalid = || -> Box<EvalAltResult> { "invalid custom syntax capture trace".into() };
    let trace = state
        .read_lock::<ImmutableString>()
        .ok_or("invalid or unfinished custom syntax parser state")?;
    let (steps, raw) = trace.split_once('\0').unwrap_or((&trace, ""));
    let size = measure_trace(steps).ok_or_else(invalid)?;
    let mut values = Scratch::new(size.values, SyntaxCaptureValue::Literal(""));
    let mut spans = Scratch::new(size.spans, ("", 0, 0));
    let mut branches = Scratch::new(size.branches, UNSET_BRANCH);
    let mut frames = Scratch::new(size.frames, Frame::Group(0));
    let (owner, branch_count) = decode_syntax(
        inputs,
        steps,
        raw,
        &mut values,
        &mut spans,
        &mut branches,
        &mut frames,
    )
    .ok_or_else(invalid)?;

    // Captures borrow `values`, so build them only after decoding finished.
    // Nested spans are contiguous ranges of the same flat buffer.
    let values = &*values;
    let mut captures = Scratch::new(
        spans.len(),
        SyntaxNamedCapture::new("", SyntaxCaptureValue::Literal("")),
    );
    for (capture, &(name, start, end)) in captures.iter_mut().zip(spans.iter()) {
        let group = values.get(start..end).ok_or_else(invalid)?;
        // A span of one segment stays a direct capture.
        let value = match group {
            [value] => *value,
            _ => SyntaxCaptureValue::Group(group),
        };
        *capture = SyntaxNamedCapture::new(name, value);
    }

    // A match with no choices reports the conventional `main` branch.
    let main = [SyntaxBranch {
        label: RULE_NAMES.get(owner).copied().ok_or_else(invalid)?,
        choice: "main",
    }];
    let branches = match branch_count {
        0 => &main[..],
        count => &branches[..count],
    };
    dispatch(context, owner, SyntaxCaptures::new(branches, &captures))
}

// Replay the trace in match order, filling buffers sized by `measure_trace`.
// Returns the owning rule and the number of recorded branches.
fn decode_syntax<'a>(
    inputs: &'a [Expression<'a>],
    trace: &str,
    mut raw: &'a str,
    values: &mut [SyntaxCaptureValue<'a>],
    spans: &mut [Span],
    branches: &mut [SyntaxBranch],
    frames: &mut [Frame],
) -> Option<(usize, usize)> {
    let (mut value_count, mut span_count, mut branch_count) = (0, 0, 0);
    let (mut groups, mut depth) = (0usize, 0usize);
    let mut inputs = inputs.iter();
    let mut trace = trace.chars().rev();
    for step in trace.by_ref() {
        match *trace_node(step)? {
            Instruction::Token(token, _) => {
                let text = TOKENS[token];
                // Unnamed markers still consume their corresponding input.
                let value = if text == "$raw$" {
                    let (length, rest) = raw.split_once(':')?;
                    let length = length.parse::<usize>().ok()?;
                    let value = rest.get(..length)?;
                    raw = rest.get(length..)?;
                    SyntaxCaptureValue::Raw(value)
                } else if marker(text) {
                    SyntaxCaptureValue::Expression(inputs.next()?)
                } else {
                    SyntaxCaptureValue::Literal(text)
                };
                if groups > 0 {
                    *values.get_mut(value_count)? = value;
                    value_count += 1;
                }
            }
            Instruction::Open(_) => {
                *frames.get_mut(depth)? = Frame::Group(value_count);
                depth += 1;
                groups += 1;
            }
            Instruction::Close(name, _) => {
                depth = depth.checked_sub(1)?;
                groups = groups.checked_sub(1)?;
                let start = match *frames.get(depth)? {
                    Frame::Group(start) => start,
                    Frame::Repeat(_) => return None,
                };
                *spans.get_mut(span_count)? = (name, start, value_count);
                span_count += 1;
            }
            Instruction::Branch(label, choice, _) => {
                *branches.get_mut(branch_count)? = SyntaxBranch { label, choice };
                branch_count += 1;
            }
            Instruction::RepeatStart(_) => {
                // The exit determines the count. Reserve a slot at entry so
                // the repeat's choice precedes the choices within its body.
                *frames.get_mut(depth)? = Frame::Repeat(branch_count);
                depth += 1;
                *branches.get_mut(branch_count)? = UNSET_BRANCH;
                branch_count += 1;
            }
            Instruction::RepeatEnd(label, choice, _) => {
                depth = depth.checked_sub(1)?;
                let slot = match *frames.get(depth)? {
                    Frame::Repeat(slot) => slot,
                    Frame::Group(_) => return None,
                };
                if let Some(choice) = choice {
                    *branches.get_mut(slot)? = SyntaxBranch { label, choice };
                }
            }
            Instruction::Accept(owner) if depth == 0 && inputs.next().is_none() && raw.is_empty() => {
                // A complete trace balances every capture and repeat and
                // accounts for every marker input before dispatching.
                if trace.next().is_some() || span_count != spans.len() {
                    return None;
                }
                // Drop the slots of repeats that matched zero times, in place.
                let mut kept = 0;
                for index in 0..branch_count {
                    let branch = branches[index];
                    if !branch.choice.is_empty() {
                        branches[kept] = branch;
                        kept += 1;
                    }
                }
                return Some((owner, kept));
            }
            Instruction::Accept(_) | Instruction::Fork(_) => return None,
        }
    }
    None
}