//! Data size checks for native functions that call back into a script for every item.
#![cfg(any(not(feature = "no_index"), not(feature = "no_object")))]

use crate::{Dynamic, FnPtr, NativeCallContext, RhaiResult, RhaiResultOf};
#[cfg(feature = "no_std")]
use std::prelude::v1::*;

/// Running total of the data added by the callbacks of a native function.
///
/// The [`Engine`][crate::Engine] checks the result of a native function, and the container that it
/// is called on, only after the function returns. By then, each callback may have added as much
/// data as the limits allow. Keeping a total stops the function as soon as a limit is exceeded.
///
/// This does nothing when there is no data size limit, or under `unchecked`.
#[derive(Debug, Default)]
pub struct DataGrowth {
    #[cfg(not(feature = "unchecked"))]
    sizes: (isize, isize, isize),
}

impl DataGrowth {
    /// Add the size of a new value.
    #[inline]
    pub fn add(&mut self, _ctx: &NativeCallContext, _value: &Dynamic) -> RhaiResultOf<()> {
        #[cfg(not(feature = "unchecked"))]
        if _ctx.engine().has_data_size_limit() {
            self.grow(_ctx, (0, 0, 0), crate::eval::calc_data_sizes(_value, true))?;
        }
        Ok(())
    }
    /// Call a function with `item` bound to `this`, adding whatever the function adds to `item`.
    #[inline]
    pub fn call<const N: usize, const E: usize>(
        &mut self,
        ctx: &NativeCallContext,
        func: &FnPtr,
        fn_name: &str,
        item: &mut Dynamic,
        args: [Dynamic; N],
        extras: [Dynamic; E],
        move_this_ptr_to_args: Option<usize>,
    ) -> RhaiResult {
        #[cfg(not(feature = "unchecked"))]
        if ctx.engine().has_data_size_limit() {
            let before = crate::eval::calc_data_sizes(item, true);
            let result = func.call_raw_with_extra_args(
                fn_name,
                ctx,
                Some(&mut *item),
                args,
                extras,
                move_this_ptr_to_args,
            )?;
            self.grow(ctx, before, crate::eval::calc_data_sizes(item, true))?;
            return Ok(result);
        }

        func.call_raw_with_extra_args(
            fn_name,
            ctx,
            Some(item),
            args,
            extras,
            move_this_ptr_to_args,
        )
    }
    /// Add the difference between two sizes, and raise an error if the total exceeds a limit.
    ///
    /// The total goes down when data is removed, so moving data between items is not an error.
    #[cfg(not(feature = "unchecked"))]
    fn grow(
        &mut self,
        ctx: &NativeCallContext,
        before: (usize, usize, usize),
        after: (usize, usize, usize),
    ) -> RhaiResultOf<()> {
        fn add(total: &mut isize, before: usize, after: usize) -> usize {
            // Sizes of data in memory always fit in an `isize`
            *total = total.saturating_add(after as isize - before as isize);
            usize::try_from(*total).unwrap_or(0)
        }

        let (a, m, s) = &mut self.sizes;

        ctx.engine().throw_on_size((
            add(a, before.0, after.0),
            add(m, before.1, after.1),
            add(s, before.2, after.2),
        ))
    }
}
