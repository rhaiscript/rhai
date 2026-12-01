#![cfg(not(feature = "no_optimize"))]
use rhai::{Engine, FuncRegistration, OptimizationLevel, Scope, INT};

#[cfg(not(feature = "no_function"))]
#[test]
fn test_fold_global_constants_in_functions() {
    let mut engine = Engine::new();
    assert!(!engine.fold_global_constants());
    assert!(engine.eval::<INT>("const X = 1; fn f() { X } f()").is_err());
    engine.set_fold_global_constants(true);

    assert_eq!(engine.eval::<INT>("const X = 1; fn f() { X } const X = 2; fn g() { X } f() * 10 + g()").unwrap(), 12);
    assert_eq!(engine.eval::<INT>("const A = 40; const X = A + 2; fn f() { X } f()").unwrap(), 42);
    assert_eq!(engine.eval::<INT>("const X = 1; fn f(X) { X } fn g() { let X = 3; X } f(2) + g()").unwrap(), 5);
    assert!(engine.eval::<INT>("const X = 1; let X = 2; fn f() { X } f()").is_err());
    assert_eq!(engine.eval::<INT>("let result = f(); const X = 42; fn f() { X } result").unwrap(), 42);

    engine.set_optimization_level(OptimizationLevel::None);
    assert!(engine.eval::<INT>("const X = 1; fn f() { X } f()").is_err());
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_fold_global_constants_after_return() {
    let mut engine = Engine::new();
    engine.set_fold_global_constants(true);
    let ast = engine.compile("return; const X = 40 + 2; fn f() { X } const X = 3; fn g() { X }").unwrap();
    let mut scope = Scope::new();
    let options = rhai::CallFnOptions::new().eval_ast(false);
    assert_eq!(engine.call_fn_with_options::<INT>(options, &mut scope, &ast, "f", ()).unwrap(), 42);
    let options = rhai::CallFnOptions::new().eval_ast(false);
    assert_eq!(engine.call_fn_with_options::<INT>(options, &mut scope, &ast, "g", ()).unwrap(), 3);

    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = calls.clone();
    engine.register_fn("side_effect", move || {
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        42 as INT
    });
    engine.set_optimization_level(OptimizationLevel::Full);
    let ast = engine.compile("return; const X = side_effect(); fn f() { X }").unwrap();
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0);
    let options = rhai::CallFnOptions::new().eval_ast(false);
    assert!(engine.call_fn_with_options::<INT>(options, &mut scope, &ast, "f", ()).is_err());

    let ast = engine.compile("if true { return; } const X = 40; return; const Y = X + 2; fn f() { Y }").unwrap();
    let options = rhai::CallFnOptions::new().eval_ast(false);
    assert_eq!(engine.call_fn_with_options::<INT>(options, &mut scope, &ast, "f", ()).unwrap(), 42);
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_fold_global_constants_with_scope_and_ast_merge() {
    let mut engine = Engine::new();
    engine.set_fold_global_constants(true);
    engine.register_fn("unfoldable", || 99 as INT);
    let mut scope = Scope::new();
    scope.push_constant("X", 7 as INT);

    let ast = engine.compile_with_scope(&scope, "const X = unfoldable(); fn f() { X }").unwrap();
    let options = rhai::CallFnOptions::new().eval_ast(false);
    assert_eq!(engine.call_fn_with_options::<INT>(options, &mut Scope::new(), &ast, "f", ()).unwrap(), 7);
    let ast = engine.compile_with_scope(&scope, "let X = 2; fn f() { X } f()").unwrap();
    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 7);

    let ast = engine.compile("const X = 1; fn f() { X }").unwrap();
    let other = engine.compile("const X = 2; f()").unwrap();
    assert_eq!(engine.eval_ast::<INT>(&ast.merge(&other)).unwrap(), 1);
    assert_eq!(engine.eval_ast::<INT>(&ast.clone_functions_only().merge(&other)).unwrap(), 1);

    engine.set_optimization_level(OptimizationLevel::None);
    let first = engine.compile("const X = 1; fn f() { X }").unwrap();
    let second = engine.compile("const X = 2; fn g() { X } f() * 10 + g()").unwrap();
    let merged = first.merge(&second);
    let optimized = engine.optimize_ast(&Scope::new(), merged, OptimizationLevel::Simple);
    assert_eq!(engine.eval_ast::<INT>(&optimized).unwrap(), 12);
    let optimized = engine.optimize_ast(&Scope::new(), second, OptimizationLevel::Simple);
    assert_eq!(
        engine
            .call_fn_with_options::<INT>(rhai::CallFnOptions::new().eval_ast(false), &mut Scope::new(), &optimized, "g", ())
            .unwrap(),
        2
    );

    let first = engine.compile("const X = 1; fn f() { X }").unwrap();
    let second = engine.compile("const X = 2; fn g() { X } fn excluded() { 0 } f() * 10 + g()").unwrap();
    let mut combined = first.clone();
    combined.combine_filtered(second.clone(), |_, _, _, name, _| name != "excluded");
    let optimized = engine.optimize_ast(&Scope::new(), combined, OptimizationLevel::Simple);
    assert_eq!(engine.eval_ast::<INT>(&optimized).unwrap(), 12);
    assert!(engine
        .call_fn_with_options::<INT>(rhai::CallFnOptions::new().eval_ast(false), &mut Scope::new(), &optimized, "excluded", ())
        .is_err());
    let optimized = engine.optimize_ast(&Scope::new(), first, OptimizationLevel::Simple);
    assert_eq!(
        engine
            .call_fn_with_options::<INT>(rhai::CallFnOptions::new().eval_ast(false), &mut Scope::new(), &optimized, "f", ())
            .unwrap(),
        1
    );

    let first = engine.compile("const X = 1; fn f() { X }").unwrap();
    let later = engine.compile("const X = 2;").unwrap();
    let detached = first.clone_functions_only().merge(&later);
    let optimized = engine.optimize_ast(&Scope::new(), detached, OptimizationLevel::Simple);
    assert!(engine
        .call_fn_with_options::<INT>(rhai::CallFnOptions::new().eval_ast(false), &mut Scope::new(), &optimized, "f", ())
        .is_err());
    let mut cleared = first.clone();
    cleared.clear_statements().combine(later);
    let optimized = engine.optimize_ast(&Scope::new(), cleared, OptimizationLevel::Simple);
    assert!(engine
        .call_fn_with_options::<INT>(rhai::CallFnOptions::new().eval_ast(false), &mut Scope::new(), &optimized, "f", ())
        .is_err());
    let optimized = engine.optimize_ast(&Scope::new(), first, OptimizationLevel::Simple);
    assert_eq!(
        engine
            .call_fn_with_options::<INT>(rhai::CallFnOptions::new().eval_ast(false), &mut Scope::new(), &optimized, "f", ())
            .unwrap(),
        1
    );
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_reoptimize_global_constant_declaration_order() {
    let mut engine = Engine::new();
    engine.set_optimization_level(OptimizationLevel::None);
    let ast = engine.compile("const X = 1; fn f() { X } const X = 2; fn g() { X } f() * 10 + g()").unwrap();
    engine.set_fold_global_constants(true);
    let ast = engine.optimize_ast(&Scope::new(), ast, OptimizationLevel::Simple);
    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 12);

    let ast = engine.compile("const X = 1; let X = 2; fn f() { X }").unwrap();
    let ast = engine.optimize_ast(&Scope::new(), ast, OptimizationLevel::Simple);
    assert!(engine
        .call_fn_with_options::<INT>(rhai::CallFnOptions::new().eval_ast(false), &mut Scope::new(), &ast, "f", ())
        .is_err());

    #[cfg(not(feature = "no_closure"))]
    {
        engine.set_fold_global_constants(false);
        let ast = engine
            .compile(
                "const X = 1; fn f() { call(|| { call(|| X) }) } \
                 fn g() { let X = 2; call(|| { call(|| X) }) } f() * 10 + g()",
            )
            .unwrap();
        engine.set_fold_global_constants(true);
        let ast = engine.optimize_ast(&Scope::new(), ast, OptimizationLevel::Simple);
        assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 12);
    }
}

#[cfg(all(not(feature = "no_function"), not(feature = "no_closure")))]
#[test]
fn test_reoptimize_nested_closure_captures() {
    let mut engine = Engine::new();
    #[cfg(not(feature = "unchecked"))]
    engine.set_max_expr_depths(64, 64);
    let folded = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let calls = folded.clone();
    engine.register_fn("observe", move |x: INT| {
        calls.lock().unwrap().push(x);
        x
    });
    engine.set_optimization_level(OptimizationLevel::None);
    let ast = engine
        .compile(
            "const X = 1; \
             fn f() { call(|| { call(|| observe(X)) }) } \
             fn g() { let X = 2; call(|| { call(|| observe(X)) }) } \
             f() * 10 + g()",
        )
        .unwrap();
    engine.set_fold_global_constants(true);
    let ast = engine.optimize_ast(&Scope::new(), ast, OptimizationLevel::Full);
    assert!(folded.lock().unwrap().contains(&1));
    assert!(!folded.lock().unwrap().contains(&2));
    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 12);

    engine.set_fold_global_constants(false);
    let first = engine.compile("const X = 3;").unwrap();
    let second = engine.compile("fn f() { call(|| { call(|| observe(X)) }) } f()").unwrap();
    engine.set_fold_global_constants(true);
    folded.lock().unwrap().clear();
    let ast = engine.optimize_ast(&Scope::new(), first.merge(&second), OptimizationLevel::Full);
    assert!(folded.lock().unwrap().contains(&3));
    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 3);

    engine.set_fold_global_constants(false);
    let ast = engine.compile(r#"const X = 1; fn f() { eval("let X = 2;"); call(|| X) } f()"#).unwrap();
    engine.set_fold_global_constants(true);
    let ast = engine.optimize_ast(&Scope::new(), ast, OptimizationLevel::Simple);
    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 2);
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_closure_identity_without_global_constants() {
    let mut engine = Engine::new();
    let first = engine.eval::<rhai::FnPtr>("fn f() { || 42 } f()").unwrap();
    engine.set_fold_global_constants(true);
    let second = engine.eval::<rhai::FnPtr>("fn f() { || 42 } f()").unwrap();
    assert_eq!(first.fn_name(), second.fn_name());

    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = calls.clone();
    engine.register_fn("record", move |value: INT| {
        log.lock().unwrap().push(value);
        value
    });
    engine.set_optimization_level(OptimizationLevel::Full).set_fold_global_constants(false);
    engine.compile("fn f() { record(1) } record(2)").unwrap();
    let original = std::mem::take(&mut *calls.lock().unwrap());
    engine.set_fold_global_constants(true);
    engine.compile("fn f() { record(1) } record(2)").unwrap();
    assert_eq!(*calls.lock().unwrap(), original);
}

#[cfg(all(not(feature = "no_function"), not(feature = "no_module")))]
#[test]
fn test_fold_qualified_global_constants_in_functions() {
    let mut engine = Engine::new();
    engine.set_fold_global_constants(true);
    assert_eq!(engine.eval::<INT>("const X = 1; fn f(X) { global::X + X } const X = 2; f(10)").unwrap(), 11);
    engine.set_optimization_level(OptimizationLevel::None);
    let first = engine.compile("const X = 1; fn f() { global::X }").unwrap();
    let second = engine.compile("const X = 2;").unwrap();
    let ast = engine.optimize_ast(&Scope::new(), first.merge(&second), OptimizationLevel::Simple);
    assert_eq!(
        engine
            .call_fn_with_options::<INT>(rhai::CallFnOptions::new().eval_ast(false), &mut Scope::new(), &ast, "f", ())
            .unwrap(),
        1
    );
}

#[cfg(all(not(feature = "no_function"), not(feature = "no_module")))]
#[test]
fn test_fold_global_constants_in_anonymous_functions() {
    let mut engine = Engine::new();
    engine.set_fold_global_constants(true).set_strict_variables(true);
    assert_eq!(engine.eval::<INT>("const X = 1; fn f() { call(|| global::X) } const X = 2; f()").unwrap(), 1);
    assert_eq!(engine.eval::<INT>("const X = 42; fn f() { call(|| X) } f()").unwrap(), 42);
    let first = engine.compile("const X = 1; fn f() { call(|| global::X) }").unwrap();
    let second = engine.compile("const X = 2; fn g() { call(|| global::X) } f() * 10 + g()").unwrap();
    assert_eq!(engine.eval_ast::<INT>(&first.merge(&second)).unwrap(), 12);
}

#[cfg(all(not(feature = "no_function"), not(feature = "no_closure")))]
#[test]
fn test_fold_global_constants_in_closures() {
    let mut engine = Engine::new();
    engine.set_fold_global_constants(true);
    assert_eq!(engine.eval::<INT>("const X = 1; const f = || X; const X = 2; const g = || X; call(f) * 10 + call(g)").unwrap(), 12);
    assert_eq!(
        engine
            .eval::<INT>(
                "const X = 1; fn f() { let X = 2; call(|| { call(|| X) }) } \
                 fn g() { call(|| { call(|| X) }) } f() * 10 + g()"
            )
            .unwrap(),
        21
    );
    engine.register_fn("unfoldable", || 42 as INT);
    assert_eq!(engine.eval::<INT>("const X = unfoldable(); const f = || X; call(f)").unwrap(), 42);
    assert_eq!(engine.eval::<INT>(r#"const X = 1; fn f() { eval("let X = 2;"); call(|| X) } f()"#).unwrap(), 2);
    assert_eq!(
        engine
            .eval::<INT>(
                r#"const X = 1; fn g() { call(|| X) }
                   fn f() { eval("let X = 2;"); call(|| X) } g() * 10 + f()"#
            )
            .unwrap(),
        12
    );
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_fold_global_constants_with_strict_variables() {
    let mut engine = Engine::new();
    engine.set_strict_variables(true);
    assert!(engine.compile("const X = 1; fn f() { X }").is_err());
    engine.set_fold_global_constants(true);
    assert_eq!(engine.eval::<INT>("const X = 1; fn f() { X } f()").unwrap(), 1);
    assert!(engine.compile("fn f() { X } const X = 1;").is_err());
    assert!(engine.compile("const X = 1; let X = 2; fn f() { X }").is_err());
    engine.register_fn("unfoldable", || 42 as INT);
    assert!(engine.eval::<INT>("const X = unfoldable(); fn f() { X } f()").is_err());
    engine.set_optimization_level(OptimizationLevel::Full);
    assert_eq!(engine.eval::<INT>("const X = unfoldable(); fn f() { X } f()").unwrap(), 42);
    engine.set_optimization_level(OptimizationLevel::None);
    assert!(engine.compile("const X = 1; fn f() { X }").is_ok());
    assert!(engine.eval::<INT>("const X = 1; fn f() { X } f()").is_err());
    engine.set_optimization_level(OptimizationLevel::Simple);
    #[cfg(not(feature = "no_closure"))]
    assert_eq!(engine.eval::<INT>("const X = 42; fn f() { let g = || X; call(g) } f()").unwrap(), 42);
}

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
