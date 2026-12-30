use rhai::{Engine, EvalAltResult, INT};

#[cfg(not(feature = "no_float"))]
use rhai::FLOAT;

#[test]
fn test_math() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>("1 + 2").unwrap(), 3);
    assert_eq!(engine.eval::<INT>("1 - 2").unwrap(), -1);
    assert_eq!(engine.eval::<INT>("2 * 3").unwrap(), 6);
    assert_eq!(engine.eval::<INT>("1 / 2").unwrap(), 0);
    assert_eq!(engine.eval::<INT>("3 % 2").unwrap(), 1);

    #[cfg(not(feature = "no_float"))]
    assert!((engine.eval::<FLOAT>("sin(PI()/6.0)").unwrap() - 0.5).abs() < 0.001);

    #[cfg(not(feature = "no_float"))]
    assert!(engine.eval::<FLOAT>("cos(PI()/2.0)").unwrap().abs() < 0.001);

    #[cfg(not(feature = "only_i32"))]
    assert_eq!(engine.eval::<INT>("abs(-9223372036854775807)").unwrap(), 9_223_372_036_854_775_807);

    #[cfg(feature = "only_i32")]
    assert_eq!(engine.eval::<INT>("abs(-2147483647)").unwrap(), 2147483647);

    // Overflow/underflow/division-by-zero errors
    #[cfg(not(feature = "unchecked"))]
    {
        #[cfg(not(feature = "only_i32"))]
        {
            assert!(matches!(*engine.eval::<INT>("abs(-9223372036854775808)").expect_err("expects negation overflow"), EvalAltResult::ErrorArithmetic(..)));
            assert!(matches!(*engine.eval::<INT>("9223372036854775807 + 1").expect_err("expects overflow"), EvalAltResult::ErrorArithmetic(..)));
            assert!(matches!(*engine.eval::<INT>("-9223372036854775808 - 1").expect_err("expects underflow"), EvalAltResult::ErrorArithmetic(..)));
            assert!(matches!(*engine.eval::<INT>("9223372036854775807 * 9223372036854775807").expect_err("expects overflow"), EvalAltResult::ErrorArithmetic(..)));
            assert!(matches!(*engine.eval::<INT>("9223372036854775807 / 0").expect_err("expects division by zero"), EvalAltResult::ErrorArithmetic(..)));
            assert!(matches!(*engine.eval::<INT>("9223372036854775807 % 0").expect_err("expects division by zero"), EvalAltResult::ErrorArithmetic(..)));
        }

        #[cfg(feature = "only_i32")]
        {
            assert!(matches!(*engine.eval::<INT>("2147483647 + 1").expect_err("expects overflow"), EvalAltResult::ErrorArithmetic(..)));
            assert!(matches!(*engine.eval::<INT>("-2147483648 - 1").expect_err("expects underflow"), EvalAltResult::ErrorArithmetic(..)));
            assert!(matches!(*engine.eval::<INT>("2147483647 * 2147483647").expect_err("expects overflow"), EvalAltResult::ErrorArithmetic(..)));
            assert!(matches!(*engine.eval::<INT>("2147483647 / 0").expect_err("expects division by zero"), EvalAltResult::ErrorArithmetic(..)));
            assert!(matches!(*engine.eval::<INT>("2147483647 % 0").expect_err("expects division by zero"), EvalAltResult::ErrorArithmetic(..)));
        }
    }
}

#[cfg(not(feature = "no_float"))]
#[cfg(not(feature = "unchecked"))]
#[test]
fn test_math_float_to_int() {
    let engine = Engine::new();

    #[cfg(not(feature = "only_i32"))]
    {
        assert_eq!(engine.eval::<INT>("to_int(-9223372036854775808.0)").unwrap(), INT::MIN);
        #[cfg(not(feature = "f32_float"))]
        assert_eq!(engine.eval::<INT>("to_int(9223372036854774784.0)").unwrap(), 9223372036854774784);
        assert!(matches!(*engine.eval::<INT>("to_int(9223372036854775808.0)").expect_err("expects overflow"), EvalAltResult::ErrorArithmetic(..)));
    }
    #[cfg(feature = "only_i32")]
    {
        assert_eq!(engine.eval::<INT>("to_int(-2147483648.9)").unwrap(), INT::MIN);
        #[cfg(not(feature = "f32_float"))]
        assert_eq!(engine.eval::<INT>("to_int(2147483647.9)").unwrap(), INT::MAX);
        assert!(matches!(*engine.eval::<INT>("to_int(2147483648.0)").expect_err("expects overflow"), EvalAltResult::ErrorArithmetic(..)));
    }

    assert!(matches!(*engine.eval::<INT>("to_int(0.0 / 0.0)").expect_err("expects error"), EvalAltResult::ErrorArithmetic(..)));
}

#[cfg(not(feature = "only_i32"))]
#[cfg(not(feature = "only_i64"))]
#[cfg(not(feature = "unchecked"))]
#[test]
fn test_math_large_integer_to_int() {
    let mut engine = Engine::new();

    engine
        .register_fn("to_u64", |x: &str| x.parse::<u64>().unwrap())
        .register_fn("to_i128", |x: &str| x.parse::<i128>().unwrap())
        .register_fn("to_u128", |x: &str| x.parse::<u128>().unwrap());

    for script in [r#"to_int(to_u64("9223372036854775807"))"#, r#"to_int(to_i128("9223372036854775807"))"#, r#"to_int(to_u128("9223372036854775807"))"#] {
        assert_eq!(engine.eval::<INT>(script).unwrap(), INT::MAX, "{script}");
    }
    assert_eq!(engine.eval::<INT>(r#"to_int(to_i128("-9223372036854775808"))"#).unwrap(), INT::MIN);

    for script in [
        r#"to_int(to_u64("9223372036854775808"))"#,
        r#"to_int(to_u64("18446744073709551615"))"#,
        r#"to_int(to_i128("9223372036854775808"))"#,
        r#"to_int(to_i128("-9223372036854775809"))"#,
        r#"to_int(to_u128("18446744073709551616"))"#,
    ] {
        assert!(matches!(*engine.eval::<INT>(script).expect_err(script), EvalAltResult::ErrorArithmetic(..)), "{script}");
    }
}

#[test]
fn test_math_parse() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>(r#"parse_int("42")"#).unwrap(), 42);
    assert_eq!(engine.eval::<INT>(r#"parse_int("42", 16)"#).unwrap(), 0x42);
    assert_eq!(engine.eval::<INT>(r#"parse_int("abcdef", 16)"#).unwrap(), 0xabcdef);
}

#[cfg(feature = "decimal")]
#[test]
fn test_math_decimal_tan() {
    use rust_decimal::Decimal;

    let engine = Engine::new();

    assert_eq!(engine.eval::<Decimal>(r#"parse_decimal("0").tan()"#).unwrap(), Decimal::ZERO);

    // tan(π/2) and tan(3π/2) are infinite, which a Decimal cannot represent
    assert!(matches!(
        *engine
            .eval::<Decimal>(r#"parse_decimal("1.5707963267948966192313216916").tan()"#)
            .expect_err("expects tangent overflow"),
        EvalAltResult::ErrorArithmetic(..)
    ));
    assert!(matches!(
        *engine
            .eval::<Decimal>(r#"parse_decimal("4.7123889803846898576939650749").tan()"#)
            .expect_err("expects tangent overflow"),
        EvalAltResult::ErrorArithmetic(..)
    ));
}
