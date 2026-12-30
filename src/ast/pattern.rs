//! Module defining destructuring patterns.
#![cfg(any(not(feature = "no_index"), not(feature = "no_object")))]

use crate::types::Ident;
#[cfg(not(feature = "no_object"))]
use crate::ImmutableString;
use crate::{Position, StaticVec, ThinVec};
use std::num::NonZeroUsize;
#[cfg(feature = "no_std")]
use std::prelude::v1::*;

/// _(internals)_ Where the `...` sits in an array pattern.
/// Exported under the `internals` feature only.
#[cfg(not(feature = "no_index"))]
#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub struct ArrayRest {
    /// Number of items before the `...`.
    pub index: usize,
    /// Is it followed by a variable name that keeps the remaining items?
    ///
    /// If so, that variable is also in the list of items, at [`index`][ArrayRest::index].
    pub keep: bool,
}

/// _(internals)_ A property in an object map pattern.
/// Exported under the `internals` feature only.
#[cfg(not(feature = "no_object"))]
#[derive(Debug, Clone, Hash)]
pub struct MapProperty {
    /// Name of the property.
    pub name: ImmutableString,
    /// Is it followed by a `?`, so that a missing property gives `()`?
    ///
    /// If so, and the property is missing or `()`, all the variables within a nested pattern are `()`.
    pub optional: bool,
    /// What the value of the property goes to.
    pub pattern: Pattern,
}

/// _(internals)_ The left-hand side of a destructuring `let` or `const` statement.
/// Exported under the `internals` feature only.
#[derive(Debug, Clone, Hash)]
#[non_exhaustive]
pub enum Pattern {
    /// `_`
    Skip(Position),
    /// variable name
    ///
    /// The index is the same as in [`Stmt::Var`][super::Stmt::Var]: when it exists, the variable
    /// reuses the entry of a same-named variable in the same block.
    Variable(Ident, Option<NonZeroUsize>),
    /// `[` pattern `,` ... `]`
    #[cfg(not(feature = "no_index"))]
    Array(ThinVec<Pattern>, Option<ArrayRest>, Position),
    /// `#{` property \[`?`\] `:` pattern `,` ... `}`
    ///
    /// The second field is what the remaining properties go to: a variable, or
    /// [`Skip`][Pattern::Skip] for a `...` alone. Without it, there can be no other properties.
    #[cfg(not(feature = "no_object"))]
    Map(ThinVec<MapProperty>, Option<Box<Pattern>>, Position),
}

impl Pattern {
    /// Get the [position][Position] of this pattern.
    #[must_use]
    pub const fn position(&self) -> Position {
        match self {
            Self::Skip(pos) => *pos,
            Self::Variable(ident, ..) => ident.pos,
            #[cfg(not(feature = "no_index"))]
            Self::Array(.., pos) => *pos,
            #[cfg(not(feature = "no_object"))]
            Self::Map(.., pos) => *pos,
        }
    }
    /// Is this a nested pattern, instead of a variable or `_`?
    #[must_use]
    pub const fn is_nested(&self) -> bool {
        !matches!(self, Self::Skip(..) | Self::Variable(..))
    }
    /// Get all the variables and `_`'s within this pattern, in source order.
    #[must_use]
    pub fn leaves(&self) -> StaticVec<&Self> {
        let mut leaves = StaticVec::new_const();
        self.collect_leaves(&mut leaves);
        leaves
    }
    fn collect_leaves<'a>(&'a self, leaves: &mut StaticVec<&'a Self>) {
        match self {
            Self::Skip(..) | Self::Variable(..) => leaves.push(self),
            #[cfg(not(feature = "no_index"))]
            Self::Array(items, ..) => items.iter().for_each(|p| p.collect_leaves(leaves)),
            #[cfg(not(feature = "no_object"))]
            Self::Map(items, rest, ..) => items
                .iter()
                .map(|p| &p.pattern)
                .chain(rest.as_deref())
                .for_each(|p| p.collect_leaves(leaves)),
        }
    }
    /// Get all the variables within this pattern, in source order.
    #[must_use]
    pub fn variables(&self) -> StaticVec<(&Ident, Option<NonZeroUsize>)> {
        self.leaves()
            .into_iter()
            .filter_map(|p| match p {
                Self::Variable(ident, index) => Some((ident, *index)),
                _ => None,
            })
            .collect()
    }
    /// Set the index of each variable within this pattern, in source order.
    pub(crate) fn set_indices(&mut self, f: &mut impl FnMut(&Ident) -> Option<NonZeroUsize>) {
        match self {
            Self::Skip(..) => (),
            Self::Variable(ident, index) => *index = f(ident),
            #[cfg(not(feature = "no_index"))]
            Self::Array(items, ..) => items.iter_mut().for_each(|p| p.set_indices(f)),
            #[cfg(not(feature = "no_object"))]
            Self::Map(items, rest, ..) => items
                .iter_mut()
                .map(|p| &mut p.pattern)
                .chain(rest.as_deref_mut())
                .for_each(|p| p.set_indices(f)),
        }
    }
}
