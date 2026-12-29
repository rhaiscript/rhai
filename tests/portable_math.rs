#![cfg(feature = "portable_math")]
#![cfg(not(feature = "no_float"))]
#![cfg(not(feature = "f32_float"))]

use rhai::Engine;

/// Sum up an expression over many values of `x`, so that one different last digit shows up.
fn sum_of(expr: &str) -> u64 {
    // Read `x` from a variable, so that the operator is not calculated by the optimizer.
    let script = format!("let sum = 0.0; let x = 0.0005; while x < 1.0 {{ let y = {expr}; sum += y; x += 0.0005; }} sum");
    Engine::new().eval::<f64>(&script).unwrap().to_bits()
}

/// The recorded results hold for every platform.
#[test]
fn test_portable_math() {
    let recorded: &[(&str, u64)] = &[
        ("x ** 0.7", 0x409263e12e14fb77),
        ("7.3 ** x", 0x40b8c5944dcddc69),
        ("{ let z = x; z **= 1.7; z }", 0x408729ed2e9a3d4b),
        ("(1.0 + x) ** 5", 0x40d485e03333317a),
        ("sin(x)", 0x408cbe8761d97eea),
        ("cos(x)", 0x409a4ad92cfee5de),
        ("tan(x)", 0x4093402081f1b35a),
        ("sinh(x)", 0x4090fafeddc4cc96),
        ("cosh(x)", 0x40a25d5913750b70),
        ("tanh(x)", 0x408b1f8a1ac5aa27),
        ("asin(x)", 0x4091d989d051277a),
        ("acos(x)", 0x409f3cd5104400a7),
        ("atan(x)", 0x408b7055a8131f95),
        ("atan(x, 0.3)", 0x409c4c5393043fd0),
        ("asinh(x)", 0x408d3615f6672501),
        ("acosh(1.0 + x)", 0x409c3187113a927f),
        ("atanh(x)", 0x4095dd8117d56fe7),
        ("hypot(x, 0.3)", 0x40930469deb47cde),
        ("exp(x)", 0x40aadad8825771c1),
        ("ln(x)", 0xc09f2d1f4d5e086f),
        ("log(x)", 0xc08b145091e5f651),
        ("log(x, 3.0)", 0xc09c60bb0668eabc),
    ];

    let different: Vec<_> = recorded
        .iter()
        .map(|&(expr, bits)| (expr, sum_of(expr), bits))
        .filter(|&(_, actual, bits)| actual != bits)
        .map(|(expr, actual, _)| format!("(\"{expr}\", 0x{actual:016x}),"))
        .collect();

    assert!(different.is_empty(), "different results:\n{}", different.join("\n"));
}

/// Rhai Grain calculates the same as the AST walker.
#[cfg(feature = "grain")]
#[test]
fn test_portable_math_grain() {
    use rhai::grain::{Compiler, Vm};

    let engine = Engine::new();
    let script = "let x = 7.3; let y = x ** 0.7; y **= 1.7; y + sin(x) + ln(x)";
    let program = Compiler::new().compile(&engine.compile(script).unwrap());
    let grain = Vm::new(&engine).eval(&program).unwrap().as_float().unwrap();
    assert_eq!(grain.to_bits(), engine.eval::<f64>(script).unwrap().to_bits());
}

/// The optimizer, the operator and its assignment form all calculate the same.
#[test]
fn test_portable_math_same_everywhere() {
    let engine = Engine::new();
    let constant = engine.eval::<f64>("7.3 ** 0.7").unwrap();
    let operator = engine.eval::<f64>("let x = 7.3; let y = 0.7; x ** y").unwrap();
    let assignment = engine.eval::<f64>("let x = 7.3; x **= 0.7; x").unwrap();
    assert_eq!(constant.to_bits(), operator.to_bits());
    assert_eq!(constant.to_bits(), assignment.to_bits());
}
