#![cfg(not(all(feature = "no_index", feature = "no_object")))]
use rhai::{Engine, EvalAltResult, ParseErrorType, Scope, INT};

#[cfg(not(feature = "no_index"))]
use rhai::Array;

#[cfg(not(feature = "no_index"))]
#[test]
fn test_destructuring_array() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>("let [a, b, c] = [1, 20, 300]; a + b + c").unwrap(), 321);
    assert_eq!(engine.eval::<INT>("const [a, b] = [1, 20]; a + b").unwrap(), 21);
    assert_eq!(engine.eval::<INT>("let [a, _, c,] = [1, 20, 300]; a + c").unwrap(), 301);
    assert_eq!(engine.eval::<INT>("let [] = []; 42").unwrap(), 42);

    // The value is evaluated once, before any of the variables is defined
    assert_eq!(engine.eval::<INT>("let a = 1; let b = 20; let [a, b] = [b, a]; a * 100 + b").unwrap(), 2001);
    assert_eq!(engine.eval::<INT>("let n = 0; let f = [1, 2]; let [a, b] = { n += 1; f }; n * 100 + a + b").unwrap(), 103);
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_destructuring_array_rest() {
    let engine = Engine::new();

    for (script, expected) in [
        ("let [a, ...] = [1, 2, 3, 4]; a", 1),
        ("let [..., z] = [1, 2, 3, 4]; z", 4),
        ("let [a, ..., z] = [1, 2, 3, 4]; a * 10 + z", 14),
        ("let [a, ..., z] = [1, 2]; a * 10 + z", 12),
        ("let [a, ...r] = [1, 2, 3, 4]; a * 100 + len(r) * 10 + r[2]", 134),
        ("let [a, ...r, z] = [1, 2, 3, 4]; a * 1000 + z * 100 + r[0] * 10 + r[1]", 1423),
        ("let [a, ...r] = [1]; len(r)", 0),
        ("let [...r] = [1, 2]; len(r)", 2),
        ("let [...] = [1, 2]; 42", 42),
    ] {
        assert_eq!(engine.eval::<INT>(script).unwrap(), expected, "{script}");
    }

    // The original is not changed
    let r = engine.eval::<Array>("let x = [1, 2, 3]; let [a, ...r] = x; a = 42; r[0] = 42; x").unwrap();
    assert_eq!(r.into_iter().map(|v| v.cast::<INT>()).collect::<Vec<_>>(), [1, 2, 3]);
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_destructuring_mismatch() {
    let engine = Engine::new();
    let mut scope = Scope::new();

    for (script, msg) in [
        ("let [a, b] = [1];", "Data type incorrect: array with 1 item (expecting array with 2 items) (line 1, position 5)"),
        ("let [a, b] = [1, 2, 3];", "Data type incorrect: array with 3 items (expecting array with 2 items) (line 1, position 5)"),
        ("let [a, ..., b] = [1];", "Data type incorrect: array with 1 item (expecting array with at least 2 items) (line 1, position 5)"),
        ("let [a, [b]] = [1, []];", "Data type incorrect: array with 0 items (expecting array with 1 item) (line 1, position 9)"),
        ("let [a, b] = 42;", "Data type incorrect: i64 (expecting array) (line 1, position 5)"),
    ] {
        let err = engine.run_with_scope(&mut scope, script).unwrap_err();
        assert!(matches!(*err, EvalAltResult::ErrorMismatchDataType(..)), "{script}");
        #[cfg(not(feature = "only_i32"))]
        #[cfg(not(feature = "no_position"))]
        assert_eq!(err.to_string(), msg, "{script}");
        // No variable is defined
        assert!(scope.is_empty(), "{script}");
        let _ = msg;
    }
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_destructuring_syntax_errors() {
    let engine = Engine::new();

    let err = |script: &str| engine.compile(script).unwrap_err().err_type().clone();

    assert_eq!(err("let [a, a] = [1, 2];"), ParseErrorType::DuplicatedVariable("a".into()));
    assert_eq!(err("let [a, [b, ...a]] = [1, 2];"), ParseErrorType::DuplicatedVariable("a".into()));
    assert!(matches!(err("let [a, b];"), ParseErrorType::MissingToken(t, ..) if t == "="));
    assert!(matches!(err("let [a b] = [1, 2];"), ParseErrorType::MissingToken(t, ..) if t == ","));
    assert!(matches!(err("let [a, b"), ParseErrorType::MissingToken(t, ..) if t == "]"));
    assert!(matches!(err("let [..., b, ...] = [1];"), ParseErrorType::BadInput(..)));
    assert_eq!(err("let [a, 1] = [1, 2];"), ParseErrorType::VariableExpected);
    assert_eq!(err("let [a, ...[b]] = [1, 2];"), ParseErrorType::VariableExpected);
    assert_eq!(err("let [a, if] = [1, 2];"), ParseErrorType::VariableExpected);

    // Only `let` and `const`
    assert!(engine.compile("let a = 1; let b = 2; [a, b] = [b, a];").is_err());
    assert!(engine.compile("for [a, b] in [[1, 2]] {}").is_err());
    #[cfg(not(feature = "no_function"))]
    assert!(engine.compile("fn foo([a, b]) {}").is_err());
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_destructuring_scope() {
    let mut engine = Engine::new();
    let mut scope = Scope::new();

    engine.run_with_scope(&mut scope, "let [a, _, b] = [1, 2, 3]; const [c] = [4];").unwrap();

    let vars: Vec<_> = scope.iter().map(|(n, c, v)| (n.to_string(), c, v.cast::<INT>())).collect();
    assert_eq!(vars, [("a".into(), false, 1), ("b".into(), false, 3), ("c".into(), true, 4)]);

    assert!(matches!(*engine.run("const [a, b] = [1, 2]; a = 42;").unwrap_err(), EvalAltResult::ErrorParsing(ParseErrorType::AssignmentToConstant(..), ..)));
    // A constant array gives normal variables
    assert_eq!(engine.eval::<INT>("const X = [1, [2]]; let [a, [b]] = X; a = 40; b = 2; a + b").unwrap(), 42);

    // Reusing variables of the same block
    assert_eq!(
        engine
            .eval::<INT>("let x = 0; let y = 0; let z = 7; let sum = 0; for i in 0..3 { let [x, y] = [i, 10]; let [y, x] = [x, y]; sum += x * 100 + y; } let [y, x, w] = [5, 6, 8]; sum * 10000 + x * 1000 + y * 100 + z * 10 + w")
            .unwrap(),
        30036578
    );

    // Blocks
    assert_eq!(engine.eval::<INT>("let a = 1; { let [a, b] = [2, 3]; } a").unwrap(), 1);

    // Strict variables
    engine.set_strict_variables(true);
    assert_eq!(engine.eval::<INT>("let [a, b] = [40, 2]; a + b").unwrap(), 42);
    assert!(engine.compile("let [a, b] = [1, a];").is_err());

    // Shadowing
    engine.set_allow_shadowing(false);
    assert_eq!(*engine.compile("let a = 1; let [b, a] = [1, 2];").unwrap_err().err_type(), ParseErrorType::VariableExists("a".into()));

    // Filter
    let mut engine = Engine::new();
    #[allow(deprecated)]
    engine.on_def_var(|_, info, _| Ok(info.name() != "secret"));
    assert!(engine.run("let [a, b] = [1, 2];").is_ok());
    assert!(engine.run("let [a, [secret]] = [1, [2]];").is_err());
}

#[cfg(not(feature = "unchecked"))]
#[cfg(not(feature = "no_index"))]
#[test]
fn test_destructuring_max_variables() {
    let mut engine = Engine::new();
    engine.set_max_variables(3);

    assert_eq!(engine.eval::<INT>("let [a, _, b, c] = [1, 2, 3, 4]; a + b + c").unwrap(), 8);
    assert!(matches!(*engine.run("let x = 0; let [a, b, c] = [1, 2, 3];").unwrap_err(), EvalAltResult::ErrorTooManyVariables(..)));
}

#[cfg(not(feature = "no_closure"))]
#[cfg(not(feature = "no_index"))]
#[cfg(not(feature = "no_object"))]
#[test]
fn test_destructuring_closures() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>("let [a, b] = [1, 2]; let f = || { a += 40; }; f.call(); a + b").unwrap(), 43);
    assert_eq!(engine.eval::<INT>("let x = [1, 2]; let f = || x.push(3); f.call(); let [a, b, c] = x; a = 9; x[0] + c").unwrap(), 4);
}

#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_index"))]
#[test]
fn test_destructuring_functions() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>("fn div(a, b) { [a / b, a % b] } let [q, r] = div(17, 5); q * 10 + r").unwrap(), 32);
    #[cfg(not(feature = "no_module"))]
    assert_eq!(engine.eval::<INT>("const [X, Y] = [40, 2]; fn f() { global::X + global::Y } f()").unwrap(), 42);
    assert_eq!(engine.eval::<INT>("fn f(p) { let [x, y] = p; return x - y; } f([44, 2])").unwrap(), 42);
}

#[cfg(not(feature = "no_object"))]
#[test]
fn test_destructuring_map() {
    let engine = Engine::new();

    for (script, expected) in [
        ("let #{x, y} = #{x: 1, y: 2}; x * 10 + y", 12),
        ("let #{x: a, y: b,} = #{y: 2, x: 1}; a * 10 + b", 12),
        ("let #{\"hello, world!\": a} = #{\"hello, world!\": 42}; a", 42),
        ("let #{} = #{}; 42", 42),
        ("let #{p: #{q: _, r}} = #{p: #{q: 1, r: 42}}; r", 42),
        // Extra properties
        ("let #{x, ...} = #{x: 42, y: 2, z: 3}; x", 42),
        ("let #{x, ...,} = #{x: 42}; x", 42),
        ("let #{...} = #{x: 1}; 42", 42),
        ("let #{x, ...r} = #{x: 1, y: 2, z: 3}; if \"x\" in r { 0 } else { r.len() * 100 + r.y * 10 + r.z }", 223),
        ("let #{x, ...r} = #{x: 1}; r.len()", 0),
        // Optional properties
        ("let #{x?, y} = #{x: 1, y: 2}; x * 10 + y", 12),
        ("let #{x, nope?} = #{x: 1}; if nope == () { 42 } else { 0 }", 42),
        ("let #{x, nope?: a, \"no pe\"?: b, z?: _} = #{x: 1}; if a == () && b == () { 42 } else { 0 }", 42),
        ("let #{x?, ...r} = #{y: 42}; if x == () { r.y } else { 0 }", 42),
        #[cfg(not(feature = "no_index"))]
        ("const [id, #{tags: [t, ...], ...m}] = [7, #{tags: [5, 6], n: 3}]; id * 100 + t * 10 + m.n", 753),
        #[cfg(not(feature = "no_index"))]
        ("let #{p: #{q: [_, r]}} = #{p: #{q: [1, 42]}}; r", 42),
    ] {
        assert_eq!(engine.eval::<INT>(script).unwrap(), expected, "{script}");
    }

    let err = |script: &str| engine.compile(script).unwrap_err().err_type().clone();

    assert_eq!(err("let #{x: a, x: b} = m;"), ParseErrorType::DuplicatedProperty("x".into()));
    assert_eq!(err("let #{x: a, y: a} = m;"), ParseErrorType::DuplicatedVariable("a".into()));
    assert_eq!(err("let #{1: a} = m;"), ParseErrorType::PropertyExpected);
    assert!(matches!(err("let #{\"x\"} = m;"), ParseErrorType::MissingToken(t, ..) if t == ":"));
    assert!(matches!(err("let #{\"x\"?} = m;"), ParseErrorType::MissingToken(t, ..) if t == ":"));
    assert!(matches!(err("let #{...r, x} = m;"), ParseErrorType::MissingToken(t, ..) if t == "}"));
    assert!(matches!(err("let #{..., x} = m;"), ParseErrorType::MissingToken(t, ..) if t == "}"));
    assert!(matches!(err("let #{x = m;"), ParseErrorType::MissingToken(..)));
    assert_eq!(err("let #{x?: #{y: a}, z: a} = m;"), ParseErrorType::DuplicatedVariable("a".into()));
    assert_eq!(err("let #{x?: 1} = m;"), ParseErrorType::VariableExpected);
    assert_eq!(err("let #{x: y?} = m;"), ParseErrorType::MissingToken(",".into(), "to separate the items of this pattern".into()));
}

#[cfg(not(feature = "no_object"))]
#[test]
fn test_destructuring_map_optional_nested() {
    let mut engine = Engine::new();

    let units = |script: &str, vars: &str| {
        let test = vars.split(' ').map(|v| format!("{v} == ()")).collect::<Vec<_>>().join(" && ");
        assert!(engine.eval::<bool>(&format!("{script} {test}")).unwrap(), "{script}");
    };

    // The property is there
    assert_eq!(engine.eval::<INT>("let #{p?: #{q, r}} = #{p: #{q: 1, r: 2}}; q * 10 + r").unwrap(), 12);
    assert_eq!(engine.eval::<INT>("let #{p?: #{q?: #{r}}, x} = #{p: #{q: #{r: 1}}, x: 2}; r * 10 + x").unwrap(), 12);

    // It is missing: all the variables are `()`, whatever they are for
    units("let #{p?: #{q, r}} = #{};", "q r");
    units("let #{p?: #{q, r?, ...s}} = #{};", "q r s");
    units("let #{p?: #{q: #{r: #{s}}, t: _}} = #{};", "s");
    units("let #{x, p?: #{q, r}, y, ...z} = #{x: (), y: ()};", "x q r y");
    assert_eq!(engine.eval::<INT>("let #{x, p?: #{q, r}, y} = #{x: 1, y: 2}; if q == () && r == () { x * 10 + y } else { 0 }").unwrap(), 12);
    assert_eq!(engine.eval::<INT>("let #{x, p?: #{}, o?: #{...}, y} = #{x: 1, y: 2}; x * 10 + y").unwrap(), 12);
    #[cfg(not(feature = "no_index"))]
    {
        units("let #{p?: [a, _, [b], ...c]} = #{};", "a b c");
        units("let #{p?: [a, #{q: [b, ...c]}]} = #{};", "a b c");
        assert_eq!(engine.eval::<INT>("let [x, #{p?: [a, b]}, y] = [1, #{}, 2]; if a == () && b == () { x * 10 + y } else { 0 }").unwrap(), 12);
    }

    // The same if it is `()`, like `?.`
    units("let #{p?: #{q, r}} = #{p: ()};", "q r");
    #[cfg(not(feature = "no_closure"))]
    units("let p = (); let f = || p; let #{p?: #{q, r}} = #{p: p};", "q r");
    #[cfg(not(feature = "no_closure"))]
    #[cfg(not(feature = "no_function"))]
    units("let p = (); let f = || p = 1; let #{p?: #{q, r}} = #{p: p};", "q r");

    // Variables of the same block are reused
    units("let q = 1; let r = 2; let #{p?: #{q, r}} = #{};", "q r");

    // If there is something, it must match
    let mut scope = Scope::new();

    for script in [
        "let #{p?: #{q}} = #{p: #{}};",
        "let #{p?: #{q}} = #{p: 1};",
        "let #{p?: #{q}} = #{p: #{q: 1, r: 2}};",
        // Only what is within the missing property is optional
        "let #{p?: #{q}, r} = #{};",
        "let #{p?: #{q: #{r}}} = #{p: #{q: ()}};",
        "let #{p: #{q}} = #{p: ()};",
        "let #{p: #{q}} = #{};",
    ] {
        assert!(engine.run_with_scope(&mut scope, script).is_err(), "{script}");
        assert!(scope.is_empty(), "{script}");
    }

    engine.set_fail_on_invalid_map_property(true);
    assert!(engine.eval::<bool>("let #{p?: #{q}} = #{}; q == ()").unwrap());
}

#[cfg(not(feature = "no_object"))]
#[test]
fn test_destructuring_map_mismatch() {
    let mut engine = Engine::new();
    let mut scope = Scope::new();

    // Without `...`, there can be no other properties
    for (script, msg) in [
        ("let #{x} = #{x: 1, y: 2, z: 3};", "Data type incorrect: object map with extra property 'y' (expecting object map with no extra properties) (line 1, position 5)"),
        ("let #{x, y?} = #{x: 1, z: 3};", "Data type incorrect: object map with extra property 'z' (expecting object map with no extra properties) (line 1, position 5)"),
        ("let #{} = #{x: 1};", "Data type incorrect: object map with extra property 'x' (expecting object map with no extra properties) (line 1, position 5)"),
        ("let #{x, p: #{}} = #{x: 1, p: #{q: 1}};", "Data type incorrect: object map with extra property 'q' (expecting object map with no extra properties) (line 1, position 13)"),
        ("let #{x} = 1;", "Data type incorrect: i64 (expecting map) (line 1, position 5)"),
    ] {
        let err = engine.run_with_scope(&mut scope, script).unwrap_err();
        assert!(matches!(*err, EvalAltResult::ErrorMismatchDataType(..)), "{script}");
        #[cfg(not(feature = "only_i32"))]
        #[cfg(not(feature = "no_position"))]
        assert_eq!(err.to_string(), msg, "{script}");
        // No variable is defined
        assert!(scope.is_empty(), "{script}");
        let _ = msg;
    }

    // With or without `...`, the properties in the pattern must exist, no matter how the engine
    // treats reading a missing one
    #[cfg(feature = "internals")]
    engine.on_map_missing_property(|_, _, _| Ok(rhai::Dynamic::from(42 as INT).into()));

    for fail in [false, true] {
        engine.set_fail_on_invalid_map_property(fail);

        for script in ["let #{x, nope} = #{x: 1};", "let #{x, nope, ...} = #{x: 1, y: 2};", "let #{x, nope, ...r} = #{x: 1, y: 2};"] {
            let err = engine.run_with_scope(&mut scope, script).unwrap_err();
            assert!(matches!(*err, EvalAltResult::ErrorPropertyNotFound(ref p, ..) if p == "nope"), "{script}");
            assert!(scope.is_empty(), "{script}");
        }

        assert!(engine.eval::<bool>("let #{x, nope?} = #{x: 1}; nope == ()").unwrap());
    }
}

#[cfg(not(feature = "no_module"))]
#[cfg(not(feature = "no_index"))]
#[test]
fn test_destructuring_export() {
    let engine = Engine::new();
    let ast = engine.compile("let x = 0; let y = 9; export const [x, [y, ...r]] = [1, [2, 3]];").unwrap();
    let module = rhai::Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();

    assert_eq!(module.get_var_value::<INT>("x"), Some(1));
    assert_eq!(module.get_var_value::<INT>("y"), Some(2));
    assert_eq!(module.get_var_value::<Array>("r").unwrap().len(), 1);

    assert!(engine.compile("{ export let [a] = [1]; }").is_err());
}
