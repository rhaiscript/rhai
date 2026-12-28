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
    // A variable is only consumed if the types match, so that it can be tried with another type.
    ($old:ident => |$new:ident : $t:ty| $code:expr, || $fallback:expr) => {{
        #[allow(clippy::redundant_else)]
        if std::any::TypeId::of::<$t>() == std::any::Any::type_id(&$old) {
            reify! { { $old } => |$new: $t| $code, || unreachable!() }
        } else {
            $fallback
        }
    }};
    ($old:expr => |$new:ident : $t:ty| $code:expr, || $fallback:expr) => {{
        let mut old = Some($old);
        #[allow(clippy::redundant_else)]
        if let Some($new) = (&mut old as &mut dyn std::any::Any)
            .downcast_mut::<Option<$t>>()
            .and_then(Option::take)
        {
            $code
        } else {
            $fallback
        }
    }};

    ($old:ident => |$new:ident : $t:ty| $code:expr) => {
        reify! { $old => |$new: $t| $code, || () }
    };
    ($old:expr => |$new:ident : $t:ty| $code:expr) => {
        reify! { $old => |$new: $t| $code, || () }
    };

    ($old:expr => Option<$t:ty>) => {
        reify! { $old => |v: $t| Some(v), || None }
    };

    ($old:expr => $t:ty) => {
        reify! { $old => |v: $t| v, || unreachable!("types should be the same") }
    };
}

#[cfg(test)]
mod tests {
    use crate::{Dynamic, ImmutableString, Shared};

    #[test]
    fn test_reify_same_type() {
        // The value is moved, neither dropped twice nor leaked
        let value = Shared::new(42);
        let cast = reify! { value.clone() => Shared<i32> };
        assert_eq!(Shared::strong_count(&value), 2);
        drop(cast);
        assert_eq!(Shared::strong_count(&value), 1);
    }

    #[test]
    #[should_panic(expected = "types should be the same")]
    fn test_reify_different_type() {
        // Same size and alignment, but not the same type
        let _ = reify! { 42_i64 => u64 };
    }

    #[test]
    fn test_reify_variable() {
        // A variable is still available after a mismatch
        let value = Shared::new(42);
        reify! { value => |_v: Shared<u32>| panic!("types should be different") };
        let cast = reify! { value => |v: Shared<i32>| Some(v), || None };
        assert_eq!(cast.as_ref().map(Shared::strong_count), Some(1));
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
