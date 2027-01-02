use rhai::{Engine, INT};

#[test]
fn test_left_shift() {
    let engine = Engine::new();
    assert_eq!(engine.eval::<INT>("4 << 2").unwrap(), 16);
}

#[test]
fn test_right_shift() {
    let engine = Engine::new();
    assert_eq!(engine.eval::<INT>("9 >> 1").unwrap(), 4);
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_bit_fields() {
    let engine = Engine::new();
    assert!(!engine.eval::<bool>("let x = 10; x[0]").unwrap());
    assert!(engine.eval::<bool>("let x = 10; x[1]").unwrap());
    assert!(!engine.eval::<bool>("let x = 10; x[-1]").unwrap());
    assert_eq!(engine.eval::<INT>("let x = 10; x[0] = true; x[1] = false; x").unwrap(), 9);
    assert_eq!(engine.eval::<INT>("let x = 10; get_bits(x, 1, 3)").unwrap(), 5);
    assert_eq!(engine.eval::<INT>("let x = 10; x[1..=3]").unwrap(), 5);
    let _ = engine.eval::<INT>("let x = 10; x[1..99]").unwrap_err();
    let _ = engine.eval::<INT>("let x = 10; x[-1..3]").unwrap_err();
    assert_eq!(engine.eval::<INT>("let x = 10; set_bits(x, 1, 3, 7); x").unwrap(), 14);
    #[cfg(target_pointer_width = "64")]
    #[cfg(not(feature = "only_i32"))]
    {
        assert_eq!(engine.eval::<INT>("let x = 255; get_bits(x, -60, 2)").unwrap(), 3);
        assert_eq!(engine.eval::<INT>("let x = 0; set_bits(x, -64, 1, 15); x").unwrap(), 1);
        assert_eq!(engine.eval::<INT>("let x = 0; set_bits(x, -60, 2, 15); x").unwrap(), 0b00110000);
    }
    assert_eq!(engine.eval::<INT>("let x = 10; x[1..4] = 7; x").unwrap(), 14);
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 0b001101101010001;
                    let count = 0;

                    for b in bits(x, 2, 10) {
                        if b { count += 1; }
                    }

                    count
                "
            )
            .unwrap(),
        5
    );
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 0b001101101010001;
                    let count = 0;

                    for b in bits(x, 2..=11) {
                        if b { count += 1; }
                    }

                    count
                "
            )
            .unwrap(),
        5
    );
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_bit_fields_range_msb() {
    let engine = Engine::new();

    #[cfg(not(feature = "only_i32"))]
    let (hi_start, hi_end, msb) = (60, 64, 63);
    #[cfg(feature = "only_i32")]
    let (hi_start, hi_end, msb) = (28, 32, 31);

    for (script, expected) in [
        (format!("let x = -1; x[{hi_start}..{hi_end}]"), 15),
        (format!("let x = -1; x[{hi_start}..={msb}]"), 15),
        (format!("let x = -1; x[1..{hi_end}]"), INT::MAX),
        (format!("let x = -1; x[0..{hi_end}]"), -1),
        (format!("let x = 0; x[{hi_start}..{hi_end}] = 8; x[{hi_start}..{hi_end}]"), 8),
    ] {
        assert_eq!(engine.eval::<INT>(&script).unwrap(), expected, "{script}");
    }
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_bit_fields_nested() {
    let engine = Engine::new();

    for (script, expected) in [
        ("let x = 0; x[8..16][0] = true; x", 0x100),
        ("let x = 0; x[8..16][4..8] = 5; x", 0x5000),
        ("let x = 0; x[8..16][4..8] += 5; x", 0x5000),
        ("let x = 0xffff; x[8..16][4..8] = 0; x", 0x0fff),
        ("let x = [0]; x[0][8..16][0] = true; x[0]", 0x100),
    ] {
        assert_eq!(engine.eval::<INT>(script).unwrap(), expected, "{script}");
    }
}

#[test]
fn test_bit_fields_open_ended_inclusive_range() {
    let engine = Engine::new();

    #[cfg(not(feature = "only_i32"))]
    let past_end = 64;
    #[cfg(feature = "only_i32")]
    let past_end = 32;

    for (script, expected) in [
        ("let x = 0x1234; get_bits(x, 4..=)", 0x123),
        ("let x = 0x1234; get_bits(x, 0..=)", 0x1234),
        ("let x = -1; get_bits(x, 0..=)", -1),
        ("let x = -12345; get_bits(x, 0..=)", -12345),
        ("let x = 0x1234; set_bits(x, 4..=, 0); x", 0x4),
        ("let x = 0x1234; set_bits(x, 4..=, 0x56); x", 0x564),
        ("let x = -1; set_bits(x, 4..=, 0); x", 0xf),
        ("let x = 0x1234; set_bits(x, 0..=, 0x5678); x", 0x5678),
        ("let x = 0x1234; set_bits(x, 0..=, -42); x", -42),
        ("let x = -1; set_bits(x, 0..=, 0); x", 0),
    ] {
        assert_eq!(engine.eval::<INT>(script).unwrap(), expected, "{script}");
    }

    for script in [
        "let x = 0x1234; get_bits(x, 4..=) == get_bits(x, 4..)",
        "let x = -1; get_bits(x, 4..=) == get_bits(x, 4..)",
        "let x = -0x1234; get_bits(x, 4..=) == get_bits(x, 4..)",
        "let a = 0x1234; let b = a; set_bits(a, 4..=, 0); set_bits(b, 4.., 0); a == b",
        "let a = 0x1234; let b = a; set_bits(a, 4..=, 0x56); set_bits(b, 4.., 0x56); a == b",
        "let a = -1; let b = a; set_bits(a, 4..=, 0); set_bits(b, 4.., 0); a == b",
        "let a = 0x1234; let b = a; set_bits(a, 4..=, -1); set_bits(b, 4.., -1); a == b",
    ] {
        assert!(engine.eval::<bool>(script).unwrap(), "{script}");
    }

    for script in [
        format!("let x = 10; get_bits(x, {past_end}..=)"),
        format!("let x = 10; get_bits(x, {past_end}..)"),
        format!("let x = 10; set_bits(x, {past_end}..=, 0); x"),
        format!("let x = 10; set_bits(x, {past_end}.., 0); x"),
        "let x = 10; get_bits(x, 0..=99)".to_string(),
        "let x = 10; set_bits(x, 0..=99, 0); x".to_string(),
    ] {
        assert!(engine.eval::<INT>(&script).is_err(), "{script}");
    }
}
