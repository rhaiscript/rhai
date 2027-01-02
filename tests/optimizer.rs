#![cfg(not(feature = "no_optimize"))]
#[cfg(not(feature = "no_module"))]
#[cfg(not(feature = "no_object"))]
use rhai::{module_resolvers::StaticModuleResolver, Map, Module, Shared};
use rhai::{Dynamic, Engine, EvalAltResult, FuncRegistration, OptimizationLevel, Scope, INT};

#[test]
fn test_optimizer() {
    let mut engine = Engine::new();
    engine.set_optimization_level(OptimizationLevel::Simple);

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    const X = 0;
                    const X = 40 + 2 - 1 + 1;
                    X
                "
            )
            .unwrap(),
        42
    );
}

#[test]
fn test_optimizer_run() {
    fn run_test(engine: &mut Engine) {
        assert_eq!(engine.eval::<INT>("if true { 42 } else { 123 }").unwrap(), 42);
        assert_eq!(engine.eval::<INT>("if 1 == 1 || 2 > 3 { 42 } else { 123 }").unwrap(), 42);
        assert_eq!(engine.eval::<INT>(r#"const abc = "hello"; if abc < "foo" { 42 } else { 123 }"#).unwrap(), 123);
    }

    let mut engine = Engine::new();

    engine.set_optimization_level(OptimizationLevel::None);
    run_test(&mut engine);

    engine.set_optimization_level(OptimizationLevel::Simple);
    run_test(&mut engine);

    engine.set_optimization_level(OptimizationLevel::Full);
    run_test(&mut engine);

    // Override == operator
    engine.register_fn("==", |_x: INT, _y: INT| false);

    engine.set_optimization_level(OptimizationLevel::Simple);

    assert_eq!(engine.eval::<INT>("if 1 == 1 || 2 > 3 { 42 } else { 123 }").unwrap(), 42);

    engine.set_fast_operators(false);

    assert_eq!(engine.eval::<INT>("if 1 == 1 || 2 > 3 { 42 } else { 123 }").unwrap(), 123);

    engine.set_optimization_level(OptimizationLevel::Full);

    assert_eq!(engine.eval::<INT>("if 1 == 1 || 2 > 3 { 42 } else { 123 }").unwrap(), 123);
}

#[cfg(feature = "metadata")]
#[cfg(not(feature = "no_module"))]
#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_position"))]
#[test]
fn test_optimizer_parse() {
    let mut engine = Engine::new();

    engine.set_optimization_level(OptimizationLevel::Simple);

    let ast = engine.compile("{ const DECISION = false; if DECISION { 42 } else { 123 } }").unwrap();

    assert_eq!(format!("{ast:?}"), r#"AST { source: None, doc: "", resolver: None, body: [Expr(123 @ 1:53)] }"#);

    let ast = engine.compile("const DECISION = false; if DECISION { 42 } else { 123 }").unwrap();

    assert_eq!(format!("{ast:?}"), r#"AST { source: None, doc: "", resolver: None, body: [Var(("DECISION" @ 1:7, false @ 1:18, None), CONSTANT, 1:1), Expr(123 @ 1:51)] }"#);

    let ast = engine.compile("if 1 == 2 { 42 }").unwrap();

    assert_eq!(format!("{ast:?}"), r#"AST { source: None, doc: "", resolver: None, body: [] }"#);

    engine.set_optimization_level(OptimizationLevel::Full);

    let ast = engine.compile(r#"sub_string("", 7)"#).unwrap();

    assert_eq!(format!("{ast:?}"), r#"AST { source: None, doc: "", resolver: None, body: [Expr("" @ 1:1)] }"#);

    let ast = engine.compile("abs(-42)").unwrap();

    assert_eq!(format!("{ast:?}"), r#"AST { source: None, doc: "", resolver: None, body: [Expr(42 @ 1:1)] }"#);

    let ast = engine.compile("NUMBER").unwrap();

    assert_eq!(format!("{ast:?}"), r#"AST { source: None, doc: "", resolver: None, body: [Expr(Variable(NUMBER) @ 1:1)] }"#);

    let mut module = rhai::Module::new();
    module.set_var("NUMBER", 42 as INT);

    engine.register_global_module(module.into());

    let ast = engine.compile("NUMBER").unwrap();

    assert_eq!(format!("{ast:?}"), r#"AST { source: None, doc: "", resolver: None, body: [Expr(42 @ 1:1)] }"#);
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_optimizer_scope() {
    const SCRIPT: &str = "
        fn foo() { FOO }
        foo()
    ";

    let engine = Engine::new();
    let mut scope = Scope::new();

    scope.push_constant("FOO", 42 as INT);

    let ast = engine.compile_with_scope(&scope, SCRIPT).unwrap();

    scope.push("FOO", 123 as INT);

    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 42);
    assert_eq!(engine.eval_ast_with_scope::<INT>(&mut scope, &ast).unwrap(), 42);

    let ast = engine.compile_with_scope(&scope, SCRIPT).unwrap();

    let _ = engine.eval_ast_with_scope::<INT>(&mut scope, &ast).unwrap_err();
}

#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_closure"))]
#[test]
fn test_optimizer_re_optimize() {
    let engine = Engine::new();
    let ast = engine
        .compile(
            "
                const FOO = 42;
                fn foo() {
                    let f = || FOO * 2;
                    call(f)
                }
                foo()
            ",
        )
        .unwrap();
    let scope: Scope = ast.iter_literal_variables(true, false).collect();
    let ast = engine.optimize_ast(&scope, ast, OptimizationLevel::Simple);

    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 84);
}

#[test]
fn test_optimizer_full() {
    #[derive(Debug, Clone)]
    struct TestStruct(INT);

    let mut engine = Engine::new();
    let mut scope = Scope::new();

    engine.set_optimization_level(OptimizationLevel::Full);

    #[cfg(not(feature = "no_function"))]
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    fn foo(x) { print(x); return; }
                    fn foo2(x) { if x > 0 {} return; }
                    42
                "
            )
            .unwrap(),
        42
    );

    engine
        .register_type_with_name::<TestStruct>("TestStruct")
        .register_fn("ts", |n: INT| TestStruct(n))
        .register_fn("value", |ts: &mut TestStruct| ts.0)
        .register_fn("+", |ts1: &mut TestStruct, ts2: TestStruct| TestStruct(ts1.0 + ts2.0));

    let ast = engine
        .compile(
            "
                const FOO = ts(40) + ts(2);
                value(FOO)
            ",
        )
        .unwrap();

    #[cfg(feature = "internals")]
    assert_eq!(ast.statements().len(), 2);

    assert_eq!(engine.eval_ast_with_scope::<INT>(&mut scope, &ast).unwrap(), 42);

    assert_eq!(scope.len(), 1);

    assert_eq!(scope.get_value::<TestStruct>("FOO").unwrap().0, 42);
}

#[test]
fn test_optimizer_volatile() {
    let mut engine = Engine::new();

    engine.set_optimization_level(OptimizationLevel::Full);

    FuncRegistration::new("foo").with_volatility(true).register_into_engine(&mut engine, |x: INT| x + 1);

    let ast = engine.compile("foo(42)").unwrap();

    let text_ast = format!("{ast:?}");

    // Make sure the call is not optimized away
    assert!(text_ast.contains(r#"name: "foo""#));

    FuncRegistration::new("foo").with_volatility(false).register_into_engine(&mut engine, |x: INT| x + 1);

    let ast = engine.compile("foo(42)").unwrap();

    let text_ast = format!("{ast:?}");
    println!("{text_ast:#?}");

    // Make sure the call is optimized away
    assert!(!text_ast.contains(r#"name: "foo""#));
}

#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "no_index"))]
#[test]
fn test_optimizer_const_map() {
    let mut engine = Engine::new();
    engine.set_optimization_level(OptimizationLevel::Simple);

    let mut scope = Scope::new();
    let mut map = rhai::Map::new();
    map.insert("a".into(), 42.into());
    scope.push_constant_dynamic("my_map", map.into());
    scope.push_constant_dynamic("x", "a".into());

    let exprs = [r#"my_map["a"] == 42"#, r#"my_map.a == 42"#, r#"my_map[x] == 42"#, r#"#{a: 42}[x] == 42"#, r#"#{a: 42}["a"] == 42"#, r#"#{a: 42}.a == 42"#];
    for expr in exprs {
        let ast = engine.compile_expression_with_scope(&scope, expr).expect(&format!("Failed to compile expression: {expr}").as_str());

        let ast_text = format!("{ast:?}");
        assert!(["Index", "Dot", "FnCall"].iter().all(|p| !ast_text.contains(p)), "Expression was not optimized: {} => {}", expr, ast_text);

        let res = engine.eval_ast::<bool>(&ast).expect(&format!("Failed to evaluate expression: {expr}"));
        assert!(res, "Constant map optimization failed for expression: {} => {:?}", expr, ast);
    }
}

#[cfg(not(feature = "no_module"))]
#[cfg(not(feature = "no_object"))]
#[test]
fn test_optimizer_module_constant_map() {
    let mut inner = Module::new();
    inner.set_var("K", Engine::new().eval::<Map>("#{x: 42, only: 7}").unwrap());

    let mut resolver = StaticModuleResolver::new();
    resolver.insert("inner", inner.clone());
    let inner = Shared::new(inner);

    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);
        engine.set_module_resolver(resolver.clone());
        engine.register_static_module("fixed", inner.clone());

        // The module's constant is read, not the constant of the same name in the script
        for script in [
            r#"const K = #{x: 1}; import "inner" as m; m::K.x"#,
            r#"const K = #{x: 1}; import "inner" as m; m::K.only * 6"#,
            "const K = #{x: 1}; fixed::K.x",
            #[cfg(not(feature = "no_index"))]
            r#"const K = #{x: 1}; import "inner" as m; m::K["x"]"#,
            #[cfg(not(feature = "no_index"))]
            r#"const K = #{x: 1}; fixed::K["x"]"#,
        ] {
            assert_eq!(engine.eval::<INT>(script).unwrap(), 42, "{script} ({level:?})");
        }

        // The script's own constant is not affected
        assert_eq!(engine.eval::<INT>(r#"const K = #{x: 1}; import "inner" as m; K.x + m::K.x"#).unwrap(), 43, "{level:?}");

        #[cfg(not(feature = "no_function"))]
        assert_eq!(engine.eval::<INT>("const K = #{x: 42}; fn get() { global::K.x } get()").unwrap(), 42, "{level:?}");

        // `global` can also be a module
        engine.register_static_module("global", inner.clone());
        for script in [
            "const K = #{x: 1}; global::K.x",
            #[cfg(not(feature = "no_index"))]
            r#"const K = #{x: 1}; global::K["x"]"#,
        ] {
            assert_eq!(engine.eval::<INT>(script).unwrap(), 42, "{script} ({level:?})");
        }
    }
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_optimizer_preserve_result() {
    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        // The value of a `try` statement is the value of the `try` block
        for script in ["let x = 42; try { x } catch { 0 }", "let x = 42; try { foo(); x } catch { 0 } fn foo() {}", "fn foo(x) { try { x } catch { 0 } } foo(42)"] {
            assert_eq!(engine.eval::<INT>(script).unwrap(), 42, "{script} ({level:?})");
        }

        // These end with a statement that has no value
        for script in [
            "let x = 42; x; {}",
            "let x = 42; x; { {} }",
            "loop { break 42; } {}",
            "fn foo(x) { x; {} } foo(42)",
            "fn foo() { loop { break 42; } return; } foo()",
            "fn foo() { for x in 0..3 { break 42; } return; } foo()",
            "fn foo(x) { try { bar(); x } catch { 0 } return; } fn bar() {} foo(42)",
        ] {
            assert!(engine.eval::<rhai::Dynamic>(script).unwrap().is_unit(), "{script} ({level:?})");
        }
    }
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_optimizer_fn_params_shadow_scope_constants() {
    let mut engine = Engine::new();
    engine.set_optimization_level(OptimizationLevel::Full);

    let mut scope = Scope::new();
    scope.push_constant("x", 42 as INT);

    let ast = engine.compile_with_scope(&scope, "fn f(x) { x + 1 } f(1)").unwrap();
    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 2);
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_optimizer_switch_conditions() {
    let script = r#"
        switch [1, 2] {
            [1, 2] if x > 50 => 1,
            [1, 2] if x > 40 => 2,
            [1, 2] if x > 30 => 3,
            _ => 4
        }
    "#;
    let script2 = "switch [1, 2] { [1, 2] if x > 40 => 1, [1, 2] => 2, _ => 3 }";

    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        for (x, r1, r2) in [(60, 1, 1), (42, 2, 1), (35, 3, 2), (1, 4, 2)] {
            let mut scope = Scope::new();
            scope.push("x", x as INT);
            assert_eq!(engine.eval_with_scope::<INT>(&mut scope, script).unwrap(), r1, "x = {x} ({level:?})");
            assert_eq!(engine.eval_with_scope::<INT>(&mut scope, script2).unwrap(), r2, "x = {x} ({level:?})");
        }
    }
}

#[test]
fn test_optimizer_interpolated_string() {
    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        // Values other than strings are printed with `to_string`, also when they are constants
        #[cfg(not(feature = "no_index"))]
        {
            assert_eq!(engine.eval::<String>("`${[1, 'c']}`").unwrap(), "[1, c]", "{level:?}");
            assert_eq!(engine.eval::<String>("const x = [1, 'c']; `${x}`").unwrap(), "[1, c]", "{level:?}");
        }
        #[cfg(not(feature = "no_object"))]
        assert_eq!(engine.eval::<String>("`${#{a: 'c'}}`").unwrap(), r#"#{"a": c}"#, "{level:?}");

        // Strings, characters and integers are joined into one string
        let ast = engine.compile(r#"const KEY = "Hello"; const SEP = '_'; const NUM = -42; let x = `${KEY}${SEP}${NUM}`; x"#).unwrap();
        assert_eq!(engine.eval_ast::<String>(&ast).unwrap(), "Hello_-42", "{level:?}");
        if level != OptimizationLevel::None {
            assert!(!format!("{ast:?}").contains("InterpolatedString"), "{level:?}: {ast:?}");
        }

        // `to_string` can be overridden
        engine.register_fn("to_string", |x: INT| format!("<{x}>"));
        engine.register_fn("to_string", |x: char| format!("'{x}'"));
        engine.register_fn("to_string", |_: ()| "unit".to_string());

        assert_eq!(engine.eval::<String>("`${42}`").unwrap(), "<42>", "{level:?}");
        assert_eq!(engine.eval::<String>("`${'x'}`").unwrap(), "'x'", "{level:?}");
        assert_eq!(engine.eval::<String>("const x = 42; const s = `${x}`; s").unwrap(), "<42>", "{level:?}");
        assert_eq!(engine.eval::<String>("`a${()}b`").unwrap(), "aunitb", "{level:?}");
        #[cfg(not(feature = "no_object"))]
        assert_eq!(engine.eval::<String>("let m = #{a: `${42}`}; m.a").unwrap(), "<42>", "{level:?}");

        // ... also for all types at once
        let mut engine = Engine::new();
        engine.set_optimization_level(level);
        engine.register_fn("to_string", |x: rhai::Dynamic| format!("<{x}>"));

        assert_eq!(engine.eval::<String>("`${42}`").unwrap(), "<42>", "{level:?}");
    }
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_optimizer_const_fn_ptr() {
    #[allow(deprecated)]
    let triple = rhai::FnPtr::from_fn("triple", |_, args| Ok((args[0].as_int().unwrap() * 3).into())).unwrap();

    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        assert_eq!(engine.eval::<INT>("const F = |x| x + 1; call(F, 41)").unwrap(), 42, "{level:?}");
        #[cfg(not(feature = "no_object"))]
        assert_eq!(engine.eval::<INT>("const M = #{ f: |x| x + 1 }; let f = M.f; f.call(41)").unwrap(), 42, "{level:?}");

        let mut scope = Scope::new();
        scope.push_constant("T", triple.clone());
        let ast = engine.compile_with_scope(&scope, "call(T, 14)").unwrap();
        assert_eq!(engine.eval_ast_with_scope::<INT>(&mut scope, &ast).unwrap(), 42, "{level:?}");
    }
}

#[test]
fn test_optimizer_for_loop_var_shadows_constant() {
    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        assert_eq!(engine.eval::<INT>("const x = 10; let s = 0; for x in 0..3 { s += x } s").unwrap(), 3, "{level:?}");
        assert_eq!(engine.eval::<INT>("const x = 10; let s = 0; for x in 0..3 { s += x } s + x").unwrap(), 13, "{level:?}");
        assert_eq!(engine.eval::<INT>("const x = 1; let s = 0; for x in x..x+2 { s += x } s").unwrap(), 3, "{level:?}");
        #[cfg(not(feature = "no_function"))]
        #[cfg(not(feature = "no_closure"))]
        assert_eq!(engine.eval::<INT>("const x = 10; let s = 0; for x in 0..3 { let f = || x; s += call(f) } s").unwrap(), 3, "{level:?}");
    }

    // The constant is still propagated after the loop, so the script does not need the scope to run
    for level in [OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        let mut scope = Scope::new();
        scope.push_constant("x", 10 as INT);

        let ast = engine.compile_with_scope(&scope, "let s = 0; for x in 0..3 { s += x } s + x").unwrap();
        assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 13, "{level:?}");
    }
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_optimizer_for_loop_counter_shadows_constant() {
    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        assert_eq!(engine.eval::<INT>("const x = 10; let s = 0; for (v, x) in [7, 8] { s += x } s").unwrap(), 1, "{level:?}");
        assert_eq!(engine.eval::<INT>("const x = 10; let s = 0; for (v, x) in [7, 8] { s += x } s + x").unwrap(), 11, "{level:?}");
    }

    for level in [OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        let mut scope = Scope::new();
        scope.push_constant("x", 10 as INT);

        let ast = engine.compile_with_scope(&scope, "let s = 0; for (v, x) in [7, 8] { s += x } s + x").unwrap();
        assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 11, "{level:?}");
    }
}

#[test]
fn test_optimizer_catch_var_shadows_constant() {
    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        assert_eq!(engine.eval::<INT>("const x = 10; let r = 0; try { throw 1 } catch (x) { r = x } r").unwrap(), 1, "{level:?}");
        assert_eq!(engine.eval::<INT>("const x = 10; let r = 0; try { throw 1 } catch (x) { r = x } r + x").unwrap(), 11, "{level:?}");
    }

    for level in [OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        let mut scope = Scope::new();
        scope.push_constant("x", 10 as INT);

        let ast = engine.compile_with_scope(&scope, "let r = 0; try { throw 1 } catch (x) { r = x } r + x").unwrap();
        assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 11, "{level:?}");
    }
}

#[test]
fn test_optimizer_logical_operand_type_check() {
    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        let mut engine = Engine::new();
        engine.set_optimization_level(level);

        for script in [
            "let x = 42; x && true",
            "let x = 42; true && x",
            "let x = 42; x || false",
            "let x = 42; false || x",
            "let x = 42; true && (false || x)",
            "const ON = true; let x = 42; let y = ON && x; y",
            "const X = 42; X && false",
            "const X = 42; X || true",
            #[cfg(not(feature = "no_function"))]
            "fn f() { 42 } true && f()",
        ] {
            assert!(matches!(*engine.eval::<Dynamic>(script).unwrap_err(), EvalAltResult::ErrorMismatchDataType(..)), "{level:?}: {script}");

            #[cfg(feature = "grain")]
            {
                let ast = engine.compile(script).unwrap();
                let program = rhai::grain::Compiler::new().compile(&ast);
                let err = rhai::grain::Vm::new(&engine).eval_with_scope(&mut Scope::new(), &program).unwrap_err();
                assert!(matches!(*err, EvalAltResult::ErrorMismatchDataType(..)), "Grain, {level:?}: {script}");
            }
        }

        for script in ["let x = true; x && true", "let x = true; false || x", "let x = 42; true && x == 42", "let x = true; true && (false || (true && x))"] {
            assert!(engine.eval::<bool>(script).unwrap(), "{level:?}: {script}");
        }
        assert!(!engine.eval::<bool>("let x = false; true && x").unwrap(), "{level:?}");
    }
}

#[test]
fn test_optimizer_stops_constants_propagation_after_eval() {
    let mut engine = Engine::new();

    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        engine.set_optimization_level(level);

        for (script, expected) in [
            (r#"const X = 1; eval("let X = 5;"); X"#, 5),
            (r#"const X = 1; let y = { eval("let X = 5;"); X }; y * 10 + X"#, 51),
            // Variables declared by an `eval` stay inside its block
            (r#"const X = 1; let y = { eval("let X = 5; 3") }; X * 10 + y"#, 13),
            (r#"const X = 1; let y = 7; switch y { 7 => eval("let X = 5;"), _ => () } X"#, 1),
            (r#"let x = 1; if true { type_of(eval("let x = 5;")); } x"#, 1),
        ] {
            assert_eq!(engine.eval::<INT>(script).unwrap(), expected, "{level:?}: {script}");
        }
    }
}

#[cfg(not(feature = "no_object"))]
#[test]
fn test_optimizer_missing_map_property() {
    let mut engine = Engine::new();
    engine.set_fail_on_invalid_map_property(true);

    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        engine.set_optimization_level(level);

        for script in [
            "#{a: 1}.b",
            "const M = #{a: 1}; M.b",
            #[cfg(not(feature = "no_index"))]
            r#"#{a: 1}["b"]"#,
            #[cfg(not(feature = "no_index"))]
            r#"const M = #{a: 1}; M["b"]"#,
        ] {
            assert!(matches!(*engine.eval::<INT>(script).unwrap_err(), EvalAltResult::ErrorPropertyNotFound(..)), "{level:?}: {script}");
        }

        assert_eq!(engine.eval::<INT>("const M = #{a: 1}; M.a").unwrap(), 1);
    }
}

// `x = x + expr` can only turn into `x += expr` when `expr` leaves `x` alone
#[test]
fn test_optimizer_op_assignment_order() {
    let mut engine = Engine::new();

    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        engine.set_optimization_level(level);

        for (script, expected) in [
            ("let x = 40; x = x + 2; x", 42),
            ("let x = 1; x = x + { x = 3; 2 }; x", 3),
            (r#"let x = 1; x = x + eval("x = 3; 2"); x"#, 3),
            (r#"let x = 1; x = x + { eval("x = 3"); 2 }; x"#, 3),
            #[cfg(not(feature = "no_index"))]
            ("let x = [1, 2]; x = x + [pop(x)]; len(x)", 3),
            #[cfg(not(feature = "no_index"))]
            #[cfg(not(feature = "no_object"))]
            ("let x = [1, 2]; x = x + [x.pop()]; x.len", 3),
            #[cfg(not(feature = "no_object"))]
            (r#"let x = "abc"; x = x + x.pop(); x.len"#, 4),
            #[cfg(not(feature = "no_function"))]
            ("fn foo() { x = 3; 2 } let x = 1; x = x + foo!(); x", 3),
            #[cfg(not(feature = "no_closure"))]
            #[cfg(not(feature = "no_object"))]
            ("let x = 1; let f = || { x += 10; 2 }; x = x + f.call(); x", 3),
            #[cfg(not(feature = "no_closure"))]
            ("let x = 1; let f = || { x += 10; 2 }; x = x + call(f); x", 3),
        ] {
            assert_eq!(engine.eval::<INT>(script).unwrap(), expected, "{level:?}: {script}");
        }
    }
}

// A block or `??` returns a copy of a variable, so changing that copy must leave the variable alone
#[test]
fn test_optimizer_keep_copy_of_variable() {
    let mut engine = Engine::new();

    for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
        engine.set_optimization_level(level);

        for (script, expected) in [
            #[cfg(not(feature = "no_index"))]
            ("let x = [1, 2]; push({ x }, 3); len(x)", 2),
            #[cfg(not(feature = "no_index"))]
            ("let x = [1, 2]; push(() ?? x, 3); len(x)", 2),
            #[cfg(not(feature = "no_index"))]
            ("let x = [1, 2]; push(if true { x } else { [] }, 3); len(x)", 2),
            #[cfg(not(feature = "no_object"))]
            (r#"let x = "abc"; ({ x }).pop(); len(x)"#, 3),
            #[cfg(not(feature = "no_object"))]
            (r#"let x = "abc"; ({ x; }).pop(); len(x)"#, 3),
            #[cfg(not(feature = "no_object"))]
            (r#"let x = "abc"; ({ ({ x }) }).pop(); len(x)"#, 3),
            #[cfg(not(feature = "no_object"))]
            (r#"let x = "abc"; (() ?? x).pop(); len(x)"#, 3),
            #[cfg(not(feature = "no_object"))]
            (r#"let x = "abc"; (if true { x } else { "" }).pop(); len(x)"#, 3),
            #[cfg(not(feature = "no_index"))]
            #[cfg(not(feature = "no_object"))]
            ("let x = [[1, 2]]; ({ x })[0].pop(); len(x[0])", 2),
            #[cfg(not(feature = "no_index"))]
            #[cfg(not(feature = "no_object"))]
            ("let x = #{a: [1, 2]}; (() ?? x).a.pop(); len(x.a)", 2),
            #[cfg(not(feature = "no_function"))]
            #[cfg(not(feature = "no_object"))]
            (r#"fn foo() { ({ this }).pop(); (() ?? this).pop(); len(this) } let x = "abc"; x.foo()"#, 3),
            #[cfg(not(feature = "no_function"))]
            #[cfg(not(feature = "no_object"))]
            ("fn foo() { this += 1; } let x = 42; ({ x }).foo(); x", 42),
            // A `switch` on a constant is replaced by the case, which also returns a copy
            #[cfg(not(feature = "no_index"))]
            ("let x = [1, 2]; push(switch 1 { 1 => x, _ => [] }, 3); len(x)", 2),
            #[cfg(not(feature = "no_object"))]
            (r#"let x = "abc"; (switch 1 { 1 => x, _ => "" }).pop(); len(x)"#, 3),
            // So does a block that returns part of a variable
            #[cfg(not(feature = "no_index"))]
            #[cfg(not(feature = "no_object"))]
            ("let x = [[1, 2]]; ({ x[0] }).pop(); (() ?? x[0]).pop(); len(x[0])", 2),
            #[cfg(not(feature = "no_index"))]
            #[cfg(not(feature = "no_object"))]
            ("let x = #{a: [1, 2]}; ({ x.a }).pop(); (if true { x.a } else { [] }).pop(); len(x.a)", 2),
            #[cfg(not(feature = "no_index"))]
            #[cfg(not(feature = "no_object"))]
            ("let x = #{a: [1, 2]}; push({ x.a }, 3); push(() ?? x.a, 3); len(x.a)", 2),
            // The variable itself is still changed
            #[cfg(not(feature = "no_object"))]
            (r#"let x = "abc"; (x).pop(); len(x)"#, 2),
            ("let x = 42; let y = { x }; y += 1; x", 42),
        ] {
            assert_eq!(engine.eval::<INT>(script).unwrap(), expected, "{level:?}: {script}");

            #[cfg(feature = "grain")]
            {
                let ast = engine.compile(script).unwrap();
                let program = rhai::grain::Compiler::new().compile(&ast);
                let value = rhai::grain::Vm::new(&engine).eval_with_scope(&mut Scope::new(), &program).unwrap();
                assert_eq!(value.as_int().unwrap(), expected, "Grain, {level:?}: {script}");
            }
        }
    }
}

// Keeping the copy must not stop dead branches from being removed where nothing can change it
#[test]
fn test_optimizer_promote_variable() {
    let mut engine = Engine::new();
    engine.set_optimization_level(OptimizationLevel::Simple);

    for script in [
        "let x = 42; let y = if true { x } else { 0 }; y",
        "let x = 42; let y = () ?? x; y",
        "let x = 42; let y = { x } + 1; y",
        "let x = 42; let y = max(1, if true { x } else { 0 }); y",
        "let x = 42; let y = switch 1 { 1 => x, _ => 0 }; y",
    ] {
        let ast = format!("{:?}", engine.compile(script).unwrap());
        let plain = script
            .replace("switch 1 { 1 => x, _ => 0 }", "x")
            .replace("if true { x } else { 0 }", "x")
            .replace("() ?? x", "x")
            .replace("{ x }", "x");
        let expected = format!("{:?}", engine.compile(&plain).unwrap());

        // Remove the positions
        let strip = |s: String| s.split(" @ ").map(|s| s.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':' || c == '-')).collect::<String>();
        assert_eq!(strip(ast), strip(expected), "{script}");
    }
}

// A `switch` on a literal is replaced by the case that it selects
#[test]
fn test_optimizer_switch_literal() {
    let mut engine = Engine::new();

    for (script, expected) in [
        ("switch 1 { 1 => 42, _ => 0 }", 42),
        ("switch 2 { 1 => 0, _ => 42 }", 42),
        ("switch 5 { 1..10 => 42, _ => 0 }", 42),
        ("switch 'x' { 'x' => 42, _ => 0 }", 42),
        (r#"switch "hello" { "hello" => 42, _ => 0 }"#, 42),
        ("switch true { true => 42, _ => 0 }", 42),
        ("switch () { () => 42, _ => 0 }", 42),
        ("const X = 1; switch X { 1 => 42, _ => 0 }", 42),
        ("let x = 42; let y = switch 1 { 1 => x, _ => 0 }; y", 42),
        ("let x = 42; switch 1 { 1 if x < 0 => 0, _ => x }", 42),
    ] {
        for level in [OptimizationLevel::None, OptimizationLevel::Simple, OptimizationLevel::Full] {
            engine.set_optimization_level(level);
            let ast = engine.compile(script).unwrap();

            assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), expected, "{level:?}: {script}");
            assert_eq!(format!("{ast:?}").contains("Switch"), level == OptimizationLevel::None, "{level:?}: {script}");
        }
    }
}
