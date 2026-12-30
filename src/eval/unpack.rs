//! Module defining functions for unpacking the value of a destructuring `let` or `const`.
#![cfg(any(not(feature = "no_index"), not(feature = "no_object")))]
#![cfg(any(not(feature = "no_ast"), feature = "grain"))]

use crate::{Dynamic, Engine, Position, RhaiResultOf, StaticVec, ERR};
#[cfg(feature = "no_std")]
use std::prelude::v1::*;

impl Engine {
    /// Split an array into the items asked for by an array pattern.
    ///
    /// `count` is the number of items in the pattern, not counting any `...`.
    ///
    /// `rest` is where the `...` sits, and whether the items there are kept (as one array).
    #[cfg(not(feature = "no_index"))]
    pub(crate) fn unpack_array(
        &self,
        value: Dynamic,
        count: usize,
        rest: Option<(usize, bool)>,
        pos: Position,
    ) -> RhaiResultOf<StaticVec<Dynamic>> {
        let mut array = value
            .into_array()
            .map_err(|typ| self.make_type_mismatch_err::<crate::Array>(typ, pos))?;

        let len = array.len();

        if len < count || (rest.is_none() && len > count) {
            let items = |n| if n == 1 { "item" } else { "items" };
            let at_least = if rest.is_some() { "at least " } else { "" };

            return Err(ERR::ErrorMismatchDataType(
                format!("array with {at_least}{count} {}", items(count)),
                format!("array with {len} {}", items(len)),
                pos,
            )
            .into());
        }

        if let Some((index, keep)) = rest {
            let middle = array.drain(index..index + len - count);

            if keep {
                let middle = Dynamic::from_array(middle.collect());
                array.insert(index, middle);
            }
        }

        Ok(array.into_iter().collect())
    }
    /// Take the properties asked for by an object map pattern out of an object map.
    ///
    /// Each property comes with whether it is optional. If so, it is `()` when missing.
    ///
    /// If `keep_rest` is `true`, the properties not asked for come last, as one object map.
    /// Otherwise there cannot be any.
    #[cfg(not(feature = "no_object"))]
    pub(crate) fn unpack_map<S: AsRef<str>>(
        &self,
        value: Dynamic,
        properties: impl Iterator<Item = (S, bool)>,
        keep_rest: bool,
        pos: Position,
    ) -> RhaiResultOf<StaticVec<Dynamic>> {
        let typ = value.type_name();

        let mut map = value
            .try_cast::<crate::Map>()
            .ok_or_else(|| self.make_type_mismatch_err::<crate::Map>(typ, pos))?;

        let mut values = StaticVec::new_const();

        for (name, optional) in properties {
            let name = name.as_ref();

            match map.remove(name) {
                Some(value) => values.push(value),
                None if optional => values.push(Dynamic::UNIT),
                None => return Err(ERR::ErrorPropertyNotFound(name.to_string(), pos).into()),
            }
        }

        if keep_rest {
            values.push(Dynamic::from_map(map));
        } else if let Some(name) = map.keys().next() {
            return Err(ERR::ErrorMismatchDataType(
                "object map with no extra properties".into(),
                format!("object map with extra property '{name}'"),
                pos,
            )
            .into());
        }

        Ok(values)
    }
}
