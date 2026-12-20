/// A named capture delivered to a generated custom-syntax handler.
#[derive(Debug, Clone, Copy)]
pub struct SyntaxNamedCapture<'a> {
    /// The name from the Ungrammar label.
    pub name: &'static str,
    /// The captured value.
    pub value: SyntaxCaptureValue<'a>,
}

impl<'a> SyntaxNamedCapture<'a> {
    /// Construct a named capture.
    pub fn new(name: &'static str, value: SyntaxCaptureValue<'a>) -> Self {
        Self { name, value }
    }
}

/// A captured Rhai expression, literal, or grouped capture.
#[derive(Debug, Clone, Copy)]
pub enum SyntaxCaptureValue<'a> {
    /// A borrowed, unevaluated Rhai expression, identifier, or block.
    Expression(&'a __rhai_syntax_gen_rhai::Expression<'a>),
    /// A literal token matched by the grammar.
    Literal(&'a str),
    /// Text accumulated by the raw character callback.
    Raw(&'a str),
    /// Segment values for a labeled group, in match order.
    ///
    /// Nested labels are also delivered as separate named captures. The slice
    /// borrows per-call scratch storage and cannot outlive the handler call.
    Group(&'a [SyntaxCaptureValue<'a>]),
}

/// Capture characters until `delimiter`, consuming but excluding it.
pub fn raw_until(
    delimiter: char,
) -> impl Fn(&mut __rhai_syntax_gen_alloc::string::String, char) -> bool + Copy {
    move |text, ch| {
        if ch == delimiter {
            false
        } else {
            text.push(ch);
            true
        }
    }
}

/// A choice made by an alternative or bounded repetition in a generated syntax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxBranch {
    /// The Ungrammar label for the choice, or the rule name if it is unlabeled.
    pub label: &'static str,
    /// `alt_N` for a choice by index, or `main` for a match with no choices.
    pub choice: &'static str,
}

/// Named captures and branch choices reconstructed for one matched syntax.
///
/// The slices borrow per-call scratch storage (on the stack for typical
/// matches), and expressions borrow from Rhai. None of them can outlive the
/// handler call.
#[derive(Debug, Clone, Copy)]
pub struct SyntaxCaptures<'a> {
    /// The last entry in `branches`, or `None` if constructed with no branches.
    pub branch: Option<SyntaxBranch>,
    /// Choices in grammar order, or a single `main` entry for a match with no choices.
    pub branches: &'a [SyntaxBranch],
    /// Named captures in match order, with inner captures before enclosing ones.
    pub captures: &'a [SyntaxNamedCapture<'a>],
}

impl<'a> SyntaxCaptures<'a> {
    /// Construct a capture set from borrowed slices.
    pub fn new(branches: &'a [SyntaxBranch], captures: &'a [SyntaxNamedCapture<'a>]) -> Self {
        Self {
            branch: branches.last().copied(),
            branches,
            captures,
        }
    }
}
