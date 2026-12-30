//! Module defining functions for unpacking the value of a destructuring `let` or `const`.
#![cfg(any(not(feature = "no_index"), not(feature = "no_object")))]
#![cfg(any(not(feature = "no_ast"), feature = "grain"))]

#[cfg(not(feature = "no_object"))]
use super::{Caches, GlobalRuntimeState};
#[cfg(not(feature = "no_object"))]
use crate::Scope;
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
    /// A missing property is treated in the same way as when reading it.
    ///
    /// If `keep_rest` is `true`, the properties not asked for come last, as one object map.
    #[cfg(not(feature = "no_object"))]
    pub(crate) fn unpack_map<S: AsRef<str>>(
        &self,
        global: &mut GlobalRuntimeState,
        caches: &mut Caches,
        scope: &mut Scope,
        mut this_ptr: Option<&mut Dynamic>,
        value: Dynamic,
        properties: impl Iterator<Item = S> + Clone,
        keep_rest: bool,
        pos: Position,
    ) -> RhaiResultOf<StaticVec<Dynamic>> {
        #[cfg(not(feature = "internals"))]
        let _ = (global, caches, scope, &mut this_ptr);

        let typ = value.type_name();

        let mut map = value
            .try_cast::<crate::Map>()
            .ok_or_else(|| self.make_type_mismatch_err::<crate::Map>(typ, pos))?;

        // Handle missing properties first, so a callback sees the entire object map.
        let mut missing = StaticVec::<Option<Dynamic>>::new_const();

        for name in properties.clone() {
            let name = name.as_ref();

            if map.contains_key(name) {
                missing.push(None);
                continue;
            }

            #[cfg(feature = "internals")]
            if let Some(ref cb) = self.missing_map_property {
                let this_ptr = this_ptr.as_deref_mut();
                let context = super::EvalContext::new(self, global, caches, scope, this_ptr);
                let value = cb(&mut map, name, context).map_err(|err| err.fill_position(pos))?;
                missing.push(Some(value.take_or_clone()));
                continue;
            }

            if self.fail_on_invalid_map_property() {
                return Err(ERR::ErrorPropertyNotFound(name.to_string(), pos).into());
            }

            missing.push(Some(Dynamic::UNIT));
        }

        let mut values: StaticVec<Dynamic> = properties
            .zip(missing)
            .map(|(name, missing)| {
                let value = map.remove(name.as_ref());
                missing.or(value).unwrap_or(Dynamic::UNIT)
            })
            .collect();

        if keep_rest {
            values.push(Dynamic::from_map(map));
        }

        Ok(values)
    }
}
