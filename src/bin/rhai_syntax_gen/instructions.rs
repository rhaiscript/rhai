// This instruction set is shared by the generator and the emitted parser.
// The generator owns strings and edge lists; the emitted graph borrows them
// from static tables. `token` indexes TOKENS; all other instruction indices
// index GRAPH. An instruction describes grammar structure, not a Rhai
// expression: marker inputs are still parsed entirely by Rhai.

#[allow(dead_code)]
#[derive(Debug)]
enum Instruction<Text, Edges> {
    /// Ask Rhai for a token or marker from the token table, then advance.
    Token {
        /// Index into the generated token table.
        token: usize,
        /// Instruction to visit after Rhai consumes the requested token.
        next: usize,
    },
    /// Explore each successor without consuming input.
    Fork {
        /// Alternative instruction indices; all viable paths remain active.
        children: Edges,
    },
    /// Start a capture span; the matching `Close` supplies the label.
    Open {
        /// Instruction to visit after recording the current value offset.
        next: usize,
    },
    /// Finish the named span at the current value offset.
    Close {
        /// Ungrammar capture label.
        name: Text,
        /// Instruction to visit after recording the span.
        next: usize,
    },
    /// Record the choice for an ordinary alternative before its body.
    Branch {
        /// Alternative label, or enclosing rule name when unlabeled.
        label: Text,
        /// Zero-based index of the selected alternative.
        choice: usize,
        /// First instruction in this alternative's body.
        next: usize,
    },
    /// Enter a shared repeat body and initialize its per-path counter.
    RepeatStart {
        /// Label used for this repeat's count choice.
        label: Text,
        /// Minimum number of body matches required before exit is allowed.
        min: usize,
        /// `None` is unbounded; it is not an implicit implementation limit.
        max: Option<usize>,
        /// First instruction in the repeated body.
        body: usize,
        /// Instruction to visit after the repeat exits.
        next: usize,
    },
    /// Complete an occurrence of the repeat at this index.
    RepeatEnd {
        /// Matching `RepeatStart` instruction that owns this counter.
        start: usize,
        /// Next occurrence entry; may begin a sequence of separator tokens.
        next_iteration: usize,
    },
    /// Finish the syntax and dispatch to the handler with this index.
    Accept {
        /// Index into the generated rule/handler table.
        owner: usize,
    },
}

impl<Text, Edges: AsRef<[usize]>> Instruction<Text, Edges> {
    /// State-independent, non-consuming edges. Repeat edges also consume no
    /// segment, but require a counter stack and are handled by each interpreter.
    fn epsilon(&self) -> Option<&[usize]> {
        match self {
            Self::Fork { children } => Some(children.as_ref()),
            Self::Open { next } | Self::Close { next, .. } | Self::Branch { next, .. } => {
                Some(core::slice::from_ref(next))
            }
            Self::Token { .. }
            | Self::Accept { .. }
            | Self::RepeatStart { .. }
            | Self::RepeatEnd { .. } => None,
        }
    }
}

fn marker(token: &str) -> bool {
    matches!(token, "$ident$" | "$expr$" | "$block$" | "$raw$")
}
