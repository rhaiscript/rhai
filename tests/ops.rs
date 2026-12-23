use rhai::{Dynamic, Engine, EvalAltResult, Scope, INT};
use std::ops::{Range, RangeInclusive};

#[test]
fn test_ops() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>("60 + 5").unwrap(), 65);
    assert_eq!(engine.eval::<INT>("(1 + 2) * (6 - 4) / 2").unwrap(), 3);
    assert_eq!(engine.eval::<INT>("let x = 41; x = x + 1; x").unwrap(), 42);
    assert_eq!(engine.eval::<String>(r#"let s = "hello"; s = s + 42; s"#).unwrap(), "hello42");
}

#[cfg(not(feature = "only_i32"))]
#[cfg(not(feature = "only_i64"))]
#[test]
fn test_ops_other_number_types() {
    let engine = Engine::new();

    let mut scope = Scope::new();

    scope.push("x", 42_u16);

    assert!(matches!(
        *engine.eval_with_scope::<bool>(&mut scope, "x == 42").unwrap_err(),
        EvalAltResult::ErrorFunctionNotFound(f, ..) if f.starts_with("== (u16,")
    ));
    #[cfg(not(feature = "no_float"))]
    assert!(matches!(
        *engine.eval_with_scope::<bool>(&mut scope, "x == 42.0").unwrap_err(),
        EvalAltResult::ErrorFunctionNotFound(f, ..) if f.starts_with("== (u16,")
    ));

    assert!(!engine.eval_with_scope::<bool>(&mut scope, r#"x == "hello""#).unwrap());
}

#[test]
fn test_ops_strings() {
    let engine = Engine::new();

    assert!(engine.eval::<bool>(r#""hello" > 'c'"#).unwrap());
    assert!(engine.eval::<bool>(r#""" < 'c'"#).unwrap());
    assert!(engine.eval::<bool>(r#"'x' > "hello""#).unwrap());
    assert!(engine.eval::<bool>(r#""hello" > "foo""#).unwrap());
}

#[test]
fn test_ops_ranges() {
    let engine = Engine::new();

    // An exclusive range never equals an inclusive one
    assert!(!engine.eval::<bool>("(0..3) == (0..=3)").unwrap());
    assert!(!engine.eval::<bool>("(0..=3) == (0..3)").unwrap());
    assert!(!engine.eval::<bool>("let a = 0..4; let b = 0..=3; a == b").unwrap());
    assert!(engine.eval::<bool>("(0..3) != (0..=3)").unwrap());
    assert!(engine.eval::<bool>("let a = 0..=3; let b = 0..4; a != b").unwrap());

    assert!(engine.eval::<bool>("(0..3) == (0..3)").unwrap());
    assert!(engine.eval::<bool>("(0..=3) == (0..=3)").unwrap());
}

#[test]
fn test_ops_ranges_override() {
    let mut engine = Engine::new();

    engine.register_fn("==", |a: Range<INT>, b: RangeInclusive<INT>| a.start == *b.start() && a.end == *b.end() + 1);
    engine.register_fn("==", |a: Range<INT>, n: INT| a.end - a.start == n);
    engine.register_fn("!=", |a: Range<INT>, _: Dynamic| a.is_empty());

    // Constant ranges use the registered operator, the same as variables
    assert!(engine.eval::<bool>("(0..4) == (0..=3)").unwrap());
    assert!(engine.eval::<bool>("let a = 0..4; let b = 0..=3; a == b").unwrap());
    assert!(engine.eval::<bool>("(0..3) == 3").unwrap());
    assert!(engine.eval::<bool>("let a = 0..3; a == 3").unwrap());
    assert!(!engine.eval::<bool>("(0..3) != 'x'").unwrap());
    assert!(!engine.eval::<bool>("let a = 0..3; a != 'x'").unwrap());
}

#[test]
fn test_ops_precedence() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>("let x = 0; if x == 10 || true { x = 1} x").unwrap(), 1);
}

#[test]
fn test_ops_custom_types() {
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Test1;
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Test2;

    let mut engine = Engine::new();

    engine
        .register_type_with_name::<Test1>("Test1")
        .register_type_with_name::<Test2>("Test2")
        .register_fn("new_ts1", || Test1)
        .register_fn("new_ts2", || Test2)
        .register_fn("==", |_: Test1, _: Test2| true)
        .register_fn(">", |_: Test1, _: INT| true)
        .register_fn("<=", |_: INT, _: Test2| true);

    assert!(engine.eval::<bool>("let x = new_ts1(); let y = new_ts2(); x == y").unwrap());
    assert!(engine.eval::<bool>("let x = new_ts1(); let y = new_ts2(); x != y").unwrap());
    assert!(!engine.eval::<bool>("let x = new_ts1(); x == ()").unwrap());
    assert!(engine.eval::<bool>("let x = new_ts1(); x != ()").unwrap());
    assert!(engine.eval::<bool>("let x = new_ts1(); x > 123").unwrap());
    assert!(!engine.eval::<bool>("let x = new_ts1(); x >= 'x'").unwrap());
    assert!(!engine.eval::<bool>("let x = new_ts1(); 123 < x").unwrap());
    assert!(engine.eval::<bool>("let y = new_ts2(); 0 <= y").unwrap());
    assert!(!engine.eval::<bool>(r#"let y = new_ts2(); "y" <= y"#).unwrap());
    assert!(!engine.eval::<bool>("let y = new_ts2(); 0 > y").unwrap());
    assert!(!engine.eval::<bool>("let y = new_ts2(); y > 0").unwrap());
}
