use std::any::Any;
#[cfg(feature = "no_std")]
use std::prelude::v1::*;

/// Move a value into a type which is known to be the same as its own.
///
/// This is a checked cast: it panics if the types differ, instead of reinterpreting the value.
#[inline(always)]
pub fn cast_same_type<T: Any, U: Any>(value: T) -> U {
    let mut value = Some(value);

    (&mut value as &mut dyn Any)
        .downcast_mut::<Option<U>>()
        .and_then(Option::take)
        .unwrap_or_else(|| unreachable!("types should be the same"))
}

/// Macro to cast an identifier or expression to another type with type checks.
///
/// Runs _code_ if _variable_ or _expression_ is of type _type_, otherwise run _fallback_.
///
/// # Syntax
///
/// * `reify! { `_variable_ or _expression_` => |`_temp-variable_`: `_type_`|` _code_`,` `||` _fallback_ `)`
/// * `reify! { `_variable_ or _expression_` => |`_temp-variable_`: `_type_`|` _code_ `)`
/// * `reify! { `_variable_ or _expression_ `=>` `Option<`_type_`>` `)`
/// * `reify! { `_variable_ or _expression_ `=>` _type_ `)`  (panics if the types differ)
macro_rules! reify {
    ($old:ident => |$new:ident : $t:ty| $code:expr, || $fallback:expr) => {{
        #[allow(clippy::redundant_else)]
        if std::any::TypeId::of::<$t>() == std::any::Any::type_id(&$old) {
            let $new: $t = $crate::reify::cast_same_type($old);
            $code
        } else {
            $fallback
        }
    }};
    ($old:expr => |$new:ident : $t:ty| $code:expr, || $fallback:expr) => {{
        let old = $old;
        reify! { old => |$new: $t| $code, || $fallback }
    }};

    ($old:ident => |$new:ident : $t:ty| $code:expr) => {
        reify! { $old => |$new: $t| $code, || () }
    };
    ($old:expr => |$new:ident : $t:ty| $code:expr) => {
        reify! { $old => |$new: $t| $code, || () }
    };

    ($old:ident => Option<$t:ty>) => {
        reify! { $old => |v: $t| Some(v), || None }
    };
    ($old:expr => Option<$t:ty>) => {
        reify! { $old => |v: $t| Some(v), || None }
    };

    ($old:expr => $t:ty) => {
        $crate::reify::cast_same_type::<_, $t>($old)
    };
}

#[cfg(test)]
mod tests {
    use super::cast_same_type;
    use crate::{Dynamic, ImmutableString, Shared};

    #[test]
    fn test_cast_same_type() {
        // The value is moved, neither dropped twice nor leaked
        let value = Shared::new(42);
        let cast: Shared<i32> = cast_same_type(value.clone());
        assert_eq!(Shared::strong_count(&value), 2);
        drop(cast);
        assert_eq!(Shared::strong_count(&value), 1);
    }

    #[test]
    #[should_panic(expected = "types should be the same")]
    fn test_cast_different_type() {
        // Same size and alignment, but not the same type
        let _: u64 = cast_same_type(42_i64);
    }

    #[test]
    fn test_reify_fallback() {
        let value: ImmutableString = "hello".into();
        assert_eq!(reify! { value.clone() => Option<char> }, None);
        assert_eq!(
            reify! { value.clone() => Option<ImmutableString> },
            Some(value.clone())
        );
        assert_eq!(
            Dynamic::from(value.clone()).cast::<ImmutableString>(),
            value
        );
    }
}
