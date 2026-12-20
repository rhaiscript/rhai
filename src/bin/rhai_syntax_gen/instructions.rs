// This instruction set is shared by the generator and the emitted parser.
// The generator owns strings and edge lists; the emitted graph borrows them
// from static tables. Successors are indices into the instruction table.

#[allow(dead_code)]
#[derive(Debug)]
enum Instruction<Text, Edges> {
    /// Ask Rhai for a token or marker from the token table, then advance.
    Token(usize, usize),
    /// Follow all successors without consuming input. No trace event needed.
    Fork(Edges),
    /// Start a capture span; the matching `Close` supplies the label.
    Open(usize),
    Close(Text, usize),
    /// Record the choice for an ordinary alternative before its body.
    Branch(Text, Text, usize),
    /// Reserve a branch position now, then fill it at the counted exit.
    RepeatStart(usize),
    /// End a repeat. An empty choice means no branch is reported for this count.
    RepeatEnd(Text, Option<Text>, usize),
    /// Finish the syntax and dispatch to the handler with this index.
    Accept(usize),
}

impl<Text, Edges: AsRef<[usize]>> Instruction<Text, Edges> {
    /// Edges that can be followed without asking Rhai to consume a segment.
    fn epsilon(&self) -> Option<&[usize]> {
        match self {
            Self::Fork(children) => Some(children.as_ref()),
            Self::Open(next)
            | Self::Close(_, next)
            | Self::Branch(_, _, next)
            | Self::RepeatStart(next)
            | Self::RepeatEnd(_, _, next) => Some(core::slice::from_ref(next)),
            Self::Token(..) | Self::Accept(_) => None,
        }
    }
}

fn marker(token: &str) -> bool {
    matches!(token, "$ident$" | "$expr$" | "$block$" | "$raw$")
}
