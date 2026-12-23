#![cfg(not(feature = "no_float"))]
use rhai::{Dynamic, Engine, Scope, FLOAT, INT};

const EPSILON: FLOAT = 0.000_000_000_1;

#[test]
fn test_float() {
    let engine = Engine::new();

    assert!(engine.eval::<bool>("let x = 0.0; let y = 1.0; x < y").unwrap());
    assert!(!engine.eval::<bool>("let x = 0.0; let y = 1.0; x > y").unwrap());
    assert!(!engine.eval::<bool>("let x = 0.; let y = 1.; x > y").unwrap());
    assert!((engine.eval::<FLOAT>("let x = 9.9999; x").unwrap() - 9.9999 as FLOAT).abs() < EPSILON);
}

#[test]
fn test_float_scientific() {
    let engine = Engine::new();

    assert!(engine.eval::<bool>("123.456 == 1.23456e2").unwrap());
    assert!(engine.eval::<bool>("123.456 == 1.23456e+2").unwrap());
    assert!(engine.eval::<bool>("123.456 == 123456e-3").unwrap());

    // Test uppercase 'E' as well
    assert!(engine.eval::<bool>("123.456 == 1.23456E2").unwrap());
    assert!(engine.eval::<bool>("123.456 == 1.23456E+2").unwrap());
    assert!(engine.eval::<bool>("123.456 == 123456E-3").unwrap());

    let _ = engine.compile("123.456e1.23").unwrap_err();
}

#[cfg(not(feature = "unchecked"))]
#[cfg(not(feature = "f32_float"))]
#[test]
fn test_float_epsilon() {
    let engine = Engine::new();

    assert!(engine.eval::<bool>("1e-19 < 1e-18").unwrap());
    assert!(!engine.eval::<bool>("0 < 1e-16").unwrap());
    assert!(engine.eval::<bool>("0 < 1e-15").unwrap());
    assert!(engine.eval::<bool>("0.00000000000000000001 < 0.00000000000000000001000000000000001").unwrap());
    assert!(!engine.eval::<bool>("0.00000000000000000001 < 0.000000000000000000010000000000000001").unwrap());

    // Neither number is zero, but their product underflows to zero
    assert!(engine.eval::<bool>("1e-200 != 2e-200").unwrap());
    assert!(engine.eval::<bool>("1e-200 < 1e-190").unwrap());
}

/// Check all comparison operators on `x` and `y`, which have the values `a` and `b`.
fn check_comparisons(engine: &Engine, x: Dynamic, y: Dynamic, a: f64, b: f64) {
    let mut scope = Scope::new();
    scope.push_dynamic("x", x).push_dynamic("y", y);

    for (op, expected) in [("==", a == b), ("!=", a != b), (">", a > b), (">=", a >= b), ("<", a < b), ("<=", a <= b)] {
        assert_eq!(engine.eval_with_scope::<bool>(&mut scope, &format!("x {op} y")).unwrap(), expected, "{a} {op} {b}");
    }
}

#[test]
fn test_float_non_finite() {
    let engine = Engine::new();

    assert!(engine.eval::<bool>("let i = 1.0/0.0; i == i && i > 1.0 && 1 < i && -i < 0.0").unwrap());

    #[cfg(not(feature = "no_index"))]
    assert_eq!(engine.eval::<FLOAT>("let m = 1.0/0.0; for x in [3.0, 1.0, 2.0] { if x < m { m = x } } m").unwrap(), 1.0);

    #[cfg(not(feature = "no_index"))]
    assert_eq!(engine.eval::<INT>("let i = 1.0/0.0; index_of([1.0, i], i)").unwrap(), 1);

    // The floating-point type that is not `FLOAT`
    #[cfg(not(feature = "f32_float"))]
    type OtherFloat = f32;
    #[cfg(feature = "f32_float")]
    type OtherFloat = f64;

    for x in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        for y in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN, 0.0, 1.0] {
            check_comparisons(&engine, (x as FLOAT).into(), (y as FLOAT).into(), x, y);
            check_comparisons(&engine, (y as FLOAT).into(), (x as FLOAT).into(), y, x);
        }
        for y in [-1.0, 0.0, 1.0] {
            check_comparisons(&engine, (x as FLOAT).into(), (y as INT).into(), x, y);
            check_comparisons(&engine, (y as INT).into(), (x as FLOAT).into(), y, x);
            check_comparisons(&engine, Dynamic::from(x as OtherFloat), (y as INT).into(), x, y);
            check_comparisons(&engine, (y as INT).into(), Dynamic::from(x as OtherFloat), y, x);
        }
    }
}

#[test]
fn test_float_parse() {
    let engine = Engine::new();

    assert!((engine.eval::<FLOAT>(r#"parse_float("9.9999")"#).unwrap() - 9.9999 as FLOAT).abs() < EPSILON);
}

#[test]
#[cfg(not(feature = "no_object"))]
fn test_struct_with_float() {
    #[derive(Clone)]
    struct TestStruct {
        x: FLOAT,
    }

    impl TestStruct {
        fn update(&mut self) {
            self.x += 5.789;
        }

        fn get_x(&mut self) -> FLOAT {
            self.x
        }

        fn set_x(&mut self, new_x: FLOAT) {
            self.x = new_x;
        }

        fn new() -> Self {
            Self { x: 1.0 }
        }
    }

    let mut engine = Engine::new();

    engine.register_type::<TestStruct>();

    engine.register_get_set("x", TestStruct::get_x, TestStruct::set_x);
    engine.register_fn("update", TestStruct::update);
    engine.register_fn("new_ts", TestStruct::new);

    assert!((engine.eval::<FLOAT>("let ts = new_ts(); ts.update(); ts.x").unwrap() - 6.789).abs() < EPSILON);
    assert!((engine.eval::<FLOAT>("let ts = new_ts(); ts.x = 10.1001; ts.x").unwrap() - 10.1001).abs() < EPSILON);
}

#[test]
fn test_float_func() {
    let mut engine = Engine::new();

    engine.register_fn("sum", |x: FLOAT, y: FLOAT, z: FLOAT, w: FLOAT| x + y + z + w);

    assert_eq!(engine.eval::<FLOAT>("sum(1.0, 2.0, 3.0, 4.0)").unwrap(), 10.0);
}
