use rhai::{Engine, INT};

#[cfg(not(feature = "no_float"))]
use rhai::FLOAT;

#[cfg(not(feature = "no_float"))]
const EPSILON: FLOAT = FLOAT::EPSILON;

#[test]
fn test_power_of() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>("2 ** 3").unwrap(), 8);
    assert_eq!(engine.eval::<INT>("(-2 ** 3)").unwrap(), -8);
    assert_eq!(engine.eval::<INT>("2 ** 3 ** 2").unwrap(), 512);

    #[cfg(not(feature = "no_float"))]
    {
        assert!((engine.eval::<FLOAT>("2.2 ** 3.3").unwrap() - (2.2 as FLOAT).powf(3.3)).abs() <= EPSILON);
        assert!((engine.eval::<FLOAT>("2.0**-2.0").unwrap() - 0.25 as FLOAT).abs() < EPSILON);
        assert!((engine.eval::<FLOAT>("(-2.0**-2.0)").unwrap() - 0.25 as FLOAT).abs() < EPSILON);
        assert!((engine.eval::<FLOAT>("(-2.0**-2)").unwrap() - 0.25 as FLOAT).abs() < EPSILON);
        assert_eq!(engine.eval::<INT>("4**3").unwrap(), 64);
    }
}

#[test]
fn test_power_of_equals() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>("let x = 2; x **= 3; x").unwrap(), 8);
    assert_eq!(engine.eval::<INT>("let x = -2; x **= 3; x").unwrap(), -8);

    #[cfg(not(feature = "no_float"))]
    {
        assert!((engine.eval::<FLOAT>("let x = 2.2; x **= 3.3; x").unwrap() - (2.2 as FLOAT).powf(3.3)).abs() <= EPSILON);
        assert!((engine.eval::<FLOAT>("let x = 2.0; x **= -2.0; x").unwrap() - 0.25 as FLOAT).abs() < EPSILON);
        assert!((engine.eval::<FLOAT>("let x = -2.0; x **= -2.0; x").unwrap() - 0.25 as FLOAT).abs() < EPSILON);
        assert!((engine.eval::<FLOAT>("let x = -2.0; x **= -2; x").unwrap() - 0.25 as FLOAT).abs() < EPSILON);
        assert_eq!(engine.eval::<INT>("let x =4; x **= 3; x").unwrap(), 64);
    }
}

#[cfg(feature = "decimal")]
#[test]
fn test_power_of_decimal_negative_exponent() {
    use rust_decimal::Decimal;

    let engine = Engine::new();

    for script in [
        r#"parse_decimal("2") ** parse_decimal("-2")"#,
        r#"parse_decimal("2") ** -2"#,
        r#"2 ** parse_decimal("-2")"#,
        r#"let x = parse_decimal("2"); x **= parse_decimal("-2"); x"#,
        r#"let x = parse_decimal("-2"); x **= -2; x"#,
    ] {
        assert_eq!(engine.eval::<Decimal>(script).unwrap(), Decimal::new(25, 2), "{script}");
    }

    let value = engine.eval::<Decimal>(r#"parse_decimal("4") ** parse_decimal("-1.5")"#).unwrap();
    assert!((value - Decimal::new(125, 3)).abs() < Decimal::new(1, 6));

    // These took very long with `rust_decimal` before 1.34.0
    for script in [r#"parse_decimal("0.99999999999999") ** 14772894"#, r#"parse_decimal("0.99999999999999") ** -14772894"#] {
        let value = engine.eval::<Decimal>(script).unwrap();
        assert!((value - Decimal::ONE).abs() < Decimal::new(1, 6), "{script}");
    }

    // The result is too large
    #[cfg(not(feature = "unchecked"))]
    assert!(matches!(*engine.eval::<Decimal>(r#"parse_decimal("0.1") ** -100"#).unwrap_err(), rhai::EvalAltResult::ErrorArithmetic(..)));
}
