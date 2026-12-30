use __rhai_syntax_gen_rhai::{
    Dynamic, Engine, EvalAltResult, EvalContext, Expression, ImmutableString, ParseError, Shared,
};
extern crate alloc as __rhai_syntax_gen_alloc;
use __rhai_syntax_gen_alloc::{boxed::Box, vec::Vec};

type RhaiResult = Result<Dynamic, Box<EvalAltResult>>;

// A fixed grammar has no parse-time decisions. Its input offsets and capture
// spans were computed by graph::sequence, and Rhai has already consumed the
// first keyword when it invokes this callback.
fn syntax_sequence_parser(
    engine: &mut Engine,
    sequence: &'static [usize],
    records: &'static str,
) -> impl Fn(&[ImmutableString], &str, &mut Dynamic) -> Result<Option<ImmutableString>, ParseError>
{
    let tokens: Vec<_> = sequence
        .iter()
        .map(|&token| engine.get_interned_string(TOKENS[token]))
        .collect();
    let records = engine.get_interned_string(records);
    move |symbols, _, state| {
        if let Some(token) = tokens.get(symbols.len()) {
            Ok(Some(token.clone()))
        } else {
            *state = records.clone().into();
            Ok(None)
        }
    }
}

// Evaluation may run in a tight loop after a single compilation. Keep up to
// eight entries per buffer on the stack; larger matches allocate each buffer
// once at its final size. Branch choices are numbers, never formatted strings.
const SYNTAX_SCRATCH_INLINE: usize = 8;

enum Scratch<T> {
    /// Inline storage and the number of initialized, exposed entries.
    Inline {
        /// Stack buffer; unused slots contain copies of the fill value.
        buffer: [T; SYNTAX_SCRATCH_INLINE],
        /// Logical slice length, which may be smaller than the inline capacity.
        len: usize,
    },
    /// Exact-size heap storage when the requested length exceeds inline capacity.
    Heap(Vec<T>),
}

impl<T: Copy> Scratch<T> {
    fn new(len: usize, fill: T) -> Self {
        if len <= SYNTAX_SCRATCH_INLINE {
            // Fill unused slots as well: this avoids unsafe/uninitialized
            // storage while the exposed slice still has exactly len entries.
            Self::Inline {
                buffer: [fill; SYNTAX_SCRATCH_INLINE],
                len,
            }
        } else {
            Self::Heap(__rhai_syntax_gen_alloc::vec![fill; len])
        }
    }
}

impl<T> core::ops::Deref for Scratch<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        match self {
            Self::Inline { buffer, len } => &buffer[..*len],
            Self::Heap(buffer) => buffer,
        }
    }
}

impl<T> core::ops::DerefMut for Scratch<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        match self {
            Self::Inline { buffer, len } => &mut buffer[..*len],
            Self::Heap(buffer) => buffer,
        }
    }
}

fn line<'a>(text: &mut &'a str) -> Option<&'a str> {
    let (head, tail) = text.split_once('\n')?;
    *text = tail;
    Some(head)
}

fn sized_text<'a>(text: &mut &'a str) -> Option<&'a str> {
    // Records are line-oriented except these byte-length-prefixed values.
    // A literal/raw value may itself contain newlines, NULs, or multibyte text.
    // str::get checks both the range and UTF-8 boundaries for corrupted state.
    let (length, rest) = text.split_once(':')?;
    let length = length.parse::<usize>().ok()?;
    let value = rest.get(..length)?;
    *text = rest.get(length..)?.strip_prefix('\n')?;
    Some(value)
}

fn label(text: &str) -> Option<&'static str> {
    // The public capture API retains static labels. Resolve record text back
    // to the generated label table instead of changing that API's lifetime.
    LABELS.iter().copied().find(|&label| label == text)
}

fn eval_syntax<'a>(
    context: &mut EvalContext,
    inputs: &'a [Expression<'a>],
    state: &Dynamic,
    dispatch: impl FnOnce(&mut EvalContext, usize, SyntaxCaptures<'_>) -> RhaiResult,
) -> RhaiResult {
    let invalid = || -> Box<EvalAltResult> { "invalid custom syntax capture records".into() };
    // Keep this guard alive through dispatch: raw/literal values borrow its
    // string, expressions borrow inputs, and groups borrow our scratch buffer.
    // None of those borrows may escape the handler call.
    let records = state.read_lock::<ImmutableString>().ok_or_else(invalid)?;
    let mut text = records.as_str();
    let header = line(&mut text)
        .ok_or_else(invalid)?
        .strip_prefix("syntax ")
        .ok_or_else(invalid)?;
    let mut header = header.split(' ');
    let mut number = || {
        header
            .next()
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or_else(invalid)
    };
    let owner = number()?;
    let input_count = number()?;
    let value_count = number()?;
    let span_count = number()?;
    let branch_count = number()?;
    // Header sizes normally come from the generated parser. Serialized Grain
    // state can be malformed, so bound allocations by the available record
    // bytes before allocating, and verify Rhai's expression count separately.
    if header.next().is_some()
        || input_count != inputs.len()
        || value_count > text.len()
        || span_count > text.len()
        || branch_count > text.len()
    {
        return Err(invalid());
    }
    let mut values = Scratch::new(value_count, SyntaxCaptureValue::Literal(""));
    for value in values.iter_mut() {
        *value = if let Some(rest) = text.strip_prefix("input ") {
            text = rest;
            let index = line(&mut text)
                .and_then(|n| n.parse::<usize>().ok())
                .ok_or_else(invalid)?;
            SyntaxCaptureValue::Expression(inputs.get(index).ok_or_else(invalid)?)
        } else if let Some(rest) = text.strip_prefix("literal ") {
            text = rest;
            SyntaxCaptureValue::Literal(sized_text(&mut text).ok_or_else(invalid)?)
        } else if let Some(rest) = text.strip_prefix("raw ") {
            text = rest;
            SyntaxCaptureValue::Raw(sized_text(&mut text).ok_or_else(invalid)?)
        } else {
            return Err(invalid());
        };
    }
    // Values must be complete before captures borrow them. Inner and outer
    // groups are contiguous slices of the same flat array, not copied trees.
    let mut captures = Scratch::new(
        span_count,
        SyntaxNamedCapture::new("", SyntaxCaptureValue::Literal("")),
    );
    for capture in captures.iter_mut() {
        let mut fields = line(&mut text)
            .ok_or_else(invalid)?
            .strip_prefix("span ")
            .ok_or_else(invalid)?
            .split(' ');
        let name = fields.next().and_then(label).ok_or_else(invalid)?;
        let start = fields
            .next()
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or_else(invalid)?;
        let end = fields
            .next()
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or_else(invalid)?;
        let group = values.get(start..end).ok_or_else(invalid)?;
        if fields.next().is_some() {
            return Err(invalid());
        }
        let value = match group {
            [value] => *value,
            _ => SyntaxCaptureValue::Group(group),
        };
        *capture = SyntaxNamedCapture::new(name, value);
    }
    let mut branches = Scratch::new(
        branch_count,
        SyntaxBranch {
            label: "",
            choice: None,
        },
    );
    for branch in branches.iter_mut() {
        let (name, choice) = line(&mut text)
            .ok_or_else(invalid)?
            .strip_prefix("branch ")
            .ok_or_else(invalid)?
            .split_once(' ')
            .ok_or_else(invalid)?;
        let choice = Some(choice.parse::<usize>().map_err(|_| invalid())?);
        *branch = SyntaxBranch {
            label: label(name).ok_or_else(invalid)?,
            choice,
        };
    }
    if !text.is_empty() {
        return Err(invalid());
    }
    // Preserve a named fallback for matches with no choices. None is distinct
    // from Some(0), the first real alternative or positive repetition count.
    let main = [SyntaxBranch {
        label: RULE_NAMES.get(owner).copied().ok_or_else(invalid)?,
        choice: None,
    }];
    let branches = if branches.is_empty() {
        &main[..]
    } else {
        &branches[..]
    };
    dispatch(context, owner, SyntaxCaptures::new(branches, &captures))
}
