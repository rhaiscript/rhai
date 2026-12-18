/// A named capture delivered to a generated custom-syntax handler.
#[derive(Debug)]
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
#[derive(Debug)]
pub enum SyntaxCaptureValue<'a> {
    /// An unevaluated Rhai expression or identifier marker.
    Expression(&'a __rhai_syntax_gen_rhai::Expression<'a>),
    /// A literal token matched by the grammar.
    Literal(&'a str),
    /// Captures contained in a labeled group.
    Group(&'a [SyntaxCaptureValue<'a>]),
}

/// The chosen branch of an alternative in a generated syntax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxBranch {
    /// The Ungrammar label surrounding the alternative.
    pub label: &'static str,
    /// The chosen alternative, named deterministically by index.
    pub choice: &'static str,
}

/// Named captures and branch choice for one parsed custom-syntax variant.
#[derive(Debug)]
pub struct SyntaxCaptures<'a> {
    /// The selected alternative, if the grammar branch contains one.
    pub branch: Option<SyntaxBranch>,
    /// All selected alternatives, in grammar order.
    pub branches: &'a [SyntaxBranch],
    /// Named captures in source/sequence order.
    pub captures: &'a [SyntaxNamedCapture<'a>],
}

impl<'a> SyntaxCaptures<'a> {
    /// Construct a capture set for a generated handler.
    pub fn new(branches: &'a [SyntaxBranch], captures: &'a [SyntaxNamedCapture<'a>]) -> Self {
        let branch = branches.last().copied();
        Self {
            branch,
            branches,
            captures,
        }
    }
}
