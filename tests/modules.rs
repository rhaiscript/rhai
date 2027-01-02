#![cfg(not(feature = "no_module"))]
use rhai::{
    module_resolvers::{DummyModuleResolver, StaticModuleResolver},
    Dynamic, Engine, EvalAltResult, FuncRegistration, ImmutableString, Module, ParseError, ParseErrorType, Position, Scope, AST, INT,
};
//
#[cfg(all(not(feature = "no_function"), feature = "internals"))]
use rhai::{FnPtr, NativeCallContext};

#[test]
fn test_module() {
    let mut module = Module::new();
    module.set_var("answer", 42 as INT);

    assert!(module.contains_var("answer"));
    assert_eq!(module.get_var_value::<INT>("answer").unwrap(), 42);
}

#[test]
fn test_module_syntax() {
    let engine = Engine::new();
    let _ = engine.compile("abc.def::xyz").unwrap_err();
    let _ = engine.compile("abc.def::xyz()").unwrap_err();
}

#[test]
fn test_module_sub_module() {
    let mut module = Module::new();

    let mut sub_module = Module::new();

    let mut sub_module2 = Module::new();
    sub_module2.set_var("answer", 41 as INT);

    let hash_inc = sub_module2.set_native_fn("inc", |x: &mut INT| Ok(*x + 1));
    sub_module2.build_index();
    assert!(!sub_module2.contains_indexed_global_functions());

    let f = |x: &mut INT| *x + 1;
    FuncRegistration::new("super_inc").in_global_namespace().set_into_module(&mut sub_module2, f);

    sub_module2.build_index();
    assert!(sub_module2.contains_indexed_global_functions());

    #[cfg(not(feature = "no_object"))]
    sub_module2.set_getter_fn("doubled", |x: &mut INT| Ok(*x * 2));

    sub_module.set_sub_module("universe", sub_module2);
    module.set_sub_module("life", sub_module);
    module.set_var("MYSTIC_NUMBER", Dynamic::from(42 as INT));
    module.build_index();

    assert!(module.contains_indexed_global_functions());

    assert!(module.contains_sub_module("life"));
    let m = module.get_sub_module("life").unwrap();

    assert!(m.contains_sub_module("universe"));
    let m2 = m.get_sub_module("universe").unwrap();

    assert!(m2.contains_var("answer"));
    assert!(m2.contains_fn(hash_inc));

    assert_eq!(m2.get_var_value::<INT>("answer").unwrap(), 41);

    module.set_custom_type::<()>("Don't Panic");

    let mut engine = Engine::new();
    engine.register_static_module("question", module.into());

    assert_eq!(engine.eval::<String>("type_of(())").unwrap(), "Don't Panic");

    assert_eq!(engine.eval::<INT>("question::MYSTIC_NUMBER").unwrap(), 42);
    let _ = engine.eval::<INT>("MYSTIC_NUMBER").unwrap_err();
    assert_eq!(engine.eval::<INT>("question::life::universe::answer").unwrap(), 41);
    assert_eq!(engine.eval::<INT>("question::life::universe::answer + 1").unwrap(), 42);
    assert_eq!(engine.eval::<INT>("question::life::universe::inc(question::life::universe::answer)").unwrap(), 42);
    let _ = engine.eval::<INT>("inc(question::life::universe::answer)").unwrap_err();
    #[cfg(not(feature = "no_object"))]
    assert_eq!(engine.eval::<INT>("question::MYSTIC_NUMBER.doubled").unwrap(), 84);
    #[cfg(not(feature = "no_object"))]
    assert_eq!(engine.eval::<INT>("question::life::universe::answer.doubled").unwrap(), 82);
    assert_eq!(engine.eval::<INT>("super_inc(question::life::universe::answer)").unwrap(), 42);
}

#[test]
fn test_module_resolver() {
    let mut resolver = StaticModuleResolver::new();

    let mut module = Module::new();

    module.set_var("answer", 42 as INT);
    module.set_native_fn("sum", |x: INT, y: INT, z: INT, w: INT| Ok(x + y + z + w));

    let f = |x: &mut INT| *x *= 2;
    FuncRegistration::new("double").in_global_namespace().set_into_module(&mut module, f);

    #[cfg(not(feature = "no_float"))]
    module.set_native_fn("sum_of_three_args", |target: &mut INT, a: INT, b: INT, c: rhai::FLOAT| {
        *target = a + b + c as INT;
        Ok(())
    });

    resolver.insert("hello", module);

    let mut engine = Engine::new();
    engine.set_module_resolver(resolver);

    assert_eq!(
        engine
            .eval::<INT>(
                r#"
                    import "hello" as h1;
                    import "hello" as h2;
                    h1::sum(h2::answer, -10, 3, 7)
                "#
            )
            .unwrap(),
        42
    );

    let _ = engine
        .eval::<INT>(
            r#"
                import "hello" as h;
                sum(h::answer, -10, 3, 7)
            "#,
        )
        .unwrap_err();

    assert_eq!(
        engine
            .eval::<INT>(
                r#"
                    import "hello" as h1;
                    import "hello" as h2;
                    let x = 42;
                    h1::sum(x, -10, 3, 7)
                "#
            )
            .unwrap(),
        42
    );

    assert_eq!(
        engine
            .eval::<INT>(
                r#"
                    import "hello" as h1;
                    import "hello" as h2;
                    let x = 42;
                    h1::sum(x, 0, 0, 0);
                    x
                "#
            )
            .unwrap(),
        42
    );

    assert_eq!(
        engine
            .eval::<INT>(
                r#"
                    import "hello" as h;
                    let x = 21;
                    h::double(x);
                    x
                "#
            )
            .unwrap(),
        42
    );
    assert_eq!(
        engine
            .eval::<INT>(
                r#"
                    import "hello" as h;
                    let x = 21;
                    double(x);
                    x
                "#
            )
            .unwrap(),
        42
    );
    #[cfg(not(feature = "no_float"))]
    {
        assert_eq!(
            engine
                .eval::<INT>(
                    r#"
                        import "hello" as h;
                        let x = 21;
                        h::sum_of_three_args(x, 14, 26, 2.0);
                        x
                    "#
                )
                .unwrap(),
            42
        );
    }

    #[cfg(not(feature = "unchecked"))]
    {
        engine.set_max_modules(5);

        assert!(matches!(
            *engine
                .eval::<INT>(
                    r#"
                        let sum = 0;

                        for x in 0..10 {
                            import "hello" as h;
                            sum += h::answer;
                        }

                        sum
                    "#
                )
                .unwrap_err(),
            EvalAltResult::ErrorTooManyModules(..)
        ));

        #[cfg(not(feature = "no_function"))]
        assert!(matches!(
            *engine
                .eval::<INT>(
                    r#"
                        let sum = 0;

                        fn foo() {
                            import "hello" as h;
                            sum += h::answer;
                        }

                        for x in 0..10 {
                            foo();
                        }

                        sum
                    "#
                )
                .unwrap_err(),
            EvalAltResult::ErrorInFunctionCall(fn_name, ..) if fn_name == "foo"
        ));

        engine.set_max_modules(1000);

        #[cfg(not(feature = "no_function"))]
        engine
            .run(
                r#"
                    fn foo() {
                        import "hello" as h;
                    }

                    for x in 0..10 {
                        foo();
                    }
                "#,
            )
            .unwrap();
    }

    #[cfg(not(feature = "no_function"))]
    {
        let script = r#"
            fn foo(x) {
                import "hello" as h;
                h::answer * x
            }
            foo(1) + { import "hello" as h; h::answer }
        "#;
        let scope = Scope::new();

        let ast = engine.compile_into_self_contained(&scope, script).unwrap();

        engine.set_module_resolver(DummyModuleResolver::new());

        assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 84);

        let _ = engine.eval::<INT>(script).unwrap_err();

        let result = engine.call_fn::<INT>(&mut Scope::new(), &ast, "foo", (2 as INT,)).unwrap();

        assert_eq!(result, 84);

        let mut ast2 = engine.compile("fn foo(x) { 42 }").unwrap();

        #[cfg(feature = "internals")]
        let len = ast.resolver().unwrap().len();

        ast2 += ast;

        #[cfg(feature = "internals")]
        {
            assert!(ast2.resolver().is_some());
            assert_eq!(ast2.resolver().unwrap().len(), len);
        }

        let result = engine.call_fn::<INT>(&mut Scope::new(), &ast2, "foo", (2 as INT,)).unwrap();

        assert_eq!(result, 84);
    }
}

#[test]
#[cfg(not(feature = "no_function"))]
fn test_module_from_ast() {
    let mut engine = Engine::new();

    let mut resolver1 = StaticModuleResolver::new();
    let mut sub_module = Module::new();
    sub_module.set_var("foo", true);
    resolver1.insert("another module", sub_module);

    let ast = engine
        .compile(
            r#"
                // Functions become module functions
                fn calc(x) {
                    x + 1
                }
                fn add_len(x, y) {
                    x + len(y)
                }
                fn cross_call(x) {
                    calc(x)
                }
                private fn hidden() {
                    throw "you shouldn't see me!";
                }

                // Imported modules become sub-modules
                import "another module" as extra;

                // Variables defined at global level become module variables
                export const x = 123;
                let foo = 41;
                let hello;

                // Final variable values become constant module variable values
                foo = calc(foo);
                hello = `hello, ${foo} worlds!`;

                export x as abc;
                export x as xxx;
                export foo;
                export hello;
            "#,
        )
        .unwrap();

    engine.set_module_resolver(resolver1);

    let module = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();

    let mut resolver2 = StaticModuleResolver::new();
    resolver2.insert("testing", module);
    engine.set_module_resolver(resolver2);

    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::abc"#).unwrap(), 123);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::x"#).unwrap(), 123);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::xxx"#).unwrap(), 123);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::foo"#).unwrap(), 42);
    assert!(engine.eval::<bool>(r#"import "testing" as ttt; ttt::extra::foo"#).unwrap());
    assert_eq!(engine.eval::<String>(r#"import "testing" as ttt; ttt::hello"#).unwrap(), "hello, 42 worlds!");
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::calc(999)"#).unwrap(), 1000);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::cross_call(999)"#).unwrap(), 1000);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::add_len(ttt::foo, ttt::hello)"#).unwrap(), 59);
    assert!(matches!(
        *engine
            .run(r#"import "testing" as ttt; ttt::hidden()"#)
            .unwrap_err(),
        EvalAltResult::ErrorFunctionNotFound(fn_name, ..) if fn_name == "ttt::hidden ()"
    ));

    // Create AST from module
    let module = engine.module_resolver().resolve(&engine, None, "testing", Position::NONE).unwrap();
    let ast = AST::new_from_module(module);
    assert_eq!(engine.call_fn::<INT>(&mut Scope::new(), &ast, "calc", (1 as INT,)).unwrap(), 2);
}

#[test]
fn test_module_export() {
    let engine = Engine::new();

    assert!(matches!(
        engine.compile("let x = 10; { export x; }").unwrap_err(),
        ParseError(x, ..) if *x == ParseErrorType::WrongExport
    ));

    #[cfg(not(feature = "no_function"))]
    assert!(matches!(
        engine.compile("fn abc(x) { export x; }").unwrap_err(),
        ParseError(x, ..) if *x == ParseErrorType::WrongExport
    ));
}

#[test]
fn test_module_export_reused_variable() {
    let engine = Engine::new();

    // `export let x` replaces the first `x`, which is not the last variable in the scope.
    for script in ["let x = 1; let y = 2; export let x = 42;", "let x = 1; let y = 2; export const x = 42;"] {
        let ast = engine.compile(script).unwrap();
        let module = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();

        assert_eq!(module.get_var_value::<INT>("x"), Some(42), "{script}");
        assert!(!module.contains_var("y"), "{script}");
    }
}

#[test]
fn test_module_str() {
    fn test_fn(input: ImmutableString) -> Result<INT, Box<EvalAltResult>> {
        Ok(input.len() as INT)
    }
    fn test_fn2(input: &str) -> Result<INT, Box<EvalAltResult>> {
        Ok(input.len() as INT)
    }
    fn test_fn3(input: String) -> Result<INT, Box<EvalAltResult>> {
        Ok(input.len() as INT)
    }

    let mut engine = rhai::Engine::new();
    let mut module = Module::new();
    module.set_native_fn("test", test_fn);
    module.set_native_fn("test2", test_fn2);
    module.set_native_fn("test3", test_fn3);

    let mut static_modules = rhai::module_resolvers::StaticModuleResolver::new();
    static_modules.insert("test", module);
    engine.set_module_resolver(static_modules);

    assert_eq!(engine.eval::<INT>(r#"import "test" as test; test::test("test");"#).unwrap(), 4);
    assert_eq!(engine.eval::<INT>(r#"import "test" as test; test::test2("test");"#).unwrap(), 4);
    assert_eq!(engine.eval::<INT>(r#"import "test" as test; test::test3("test");"#).unwrap(), 4);
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_module_ast_namespace() {
    let script = "
        fn foo(x) { x + 1 }
        fn bar(x) { foo(x) }
    ";

    let mut engine = Engine::new();

    let ast = engine.compile(script).unwrap();

    let module = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();

    let mut resolver = StaticModuleResolver::new();
    resolver.insert("testing", module);
    engine.set_module_resolver(resolver);

    assert_eq!(engine.eval::<INT>(r#"import "testing" as t; t::foo(41)"#).unwrap(), 42);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as t; t::bar(41)"#).unwrap(), 42);
    assert_eq!(engine.eval::<INT>(r#"fn foo(x) { x - 1 } import "testing" as t; t::foo(41)"#).unwrap(), 42);
    assert_eq!(engine.eval::<INT>(r#"fn foo(x) { x - 1 } import "testing" as t; t::bar(41)"#).unwrap(), 42);
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_module_ast_namespace2() {
    use rhai::{Engine, Module, Scope};

    const MODULE_TEXT: &str = "
        fn run_function(function) {
            call(function)
        }
    ";

    const SCRIPT: &str = r#"
        import "test_module" as test;

        fn foo() {
            print("foo");
        }

        test::run_function(Fn("foo"));
    "#;

    let mut engine = Engine::new();
    let module_ast = engine.compile(MODULE_TEXT).unwrap();
    let module = Module::eval_ast_as_new(Scope::new(), &module_ast, &engine).unwrap();
    let mut static_modules = rhai::module_resolvers::StaticModuleResolver::new();
    static_modules.insert("test_module", module);
    engine.set_module_resolver(static_modules);

    engine.run(SCRIPT).unwrap();
}

#[cfg(all(not(feature = "no_function"), feature = "internals"))]
#[test]
fn test_module_context() {
    let script = "fn bar() { calc(|x| x + 1) }";

    let mut engine = Engine::new();

    let ast = engine.compile(script).unwrap();

    let module = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();

    let mut resolver = StaticModuleResolver::new();
    resolver.insert("testing", module);
    engine.set_module_resolver(resolver);

    engine.register_fn("calc", |context: NativeCallContext, fp: FnPtr| -> Result<INT, Box<EvalAltResult>> {
        let engine = context.engine();

        // Store context for later use - requires the 'internals' feature
        let context_data = context.store_data();

        // Recreate the 'NativeCallContext'
        let new_context = context_data.create_context(engine);

        fp.call_within_context(&new_context, (41 as INT,))
    });

    assert_eq!(engine.eval::<INT>(r#"import "testing" as t; t::bar()"#).unwrap(), 42);
}

#[test]
fn test_module_file() {
    let engine = Engine::new();
    let ast = engine
        .compile(
            r#"
                import "scripts/module";
                print("top");
            "#,
        )
        .unwrap();
    Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();
}

#[cfg(not(feature = "unchecked"))]
#[test]
fn test_module_import_cycle() {
    use rhai::module_resolvers::FileModuleResolver;

    let temp_dir = std::env::temp_dir().join(format!("rhai_import_cycle_test_{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    for (name, script) in [
        ("itself", r#"import "itself" as x;"#),
        ("hello", r#"import "world" as x;"#),
        ("world", r#"import "hello" as x;"#),
        ("outer", r#"import "inner" as x;"#),
        ("inner", "export const ANSWER = 42;"),
        ("broken", "throw 1;"),
        ("retry", r#"try { import "retry" as x; throw 1; } catch {} try { import "retry" as x; throw 1; } catch {} throw 2;"#),
    ] {
        std::fs::write(temp_dir.join(name).with_extension("rhai"), script).unwrap();
    }

    let mut engine = Engine::new();
    engine.set_module_resolver(FileModuleResolver::new_with_path(&temp_dir));

    let is_too_many = |engine: &Engine, script: &str| matches!(engine.run(script).unwrap_err().unwrap_inner(), EvalAltResult::ErrorTooManyModules(..));

    // Modules importing themselves or each other
    engine.set_max_modules(5);
    assert!(is_too_many(&engine, r#"import "itself" as x;"#));
    assert!(is_too_many(&engine, r#"import "hello" as x;"#));

    // Once the limit is reached, catching the error does not make room for another attempt
    engine.set_max_modules(20);
    assert!(is_too_many(&engine, r#"import "retry" as x;"#));

    // A module imported by another module counts as well
    engine.set_max_modules(1);
    engine.run(r#"import "inner" as x;"#).unwrap();
    assert!(is_too_many(&engine, r#"import "outer" as x;"#));

    // A module that fails to load does not count
    for name in ["missing", "broken"] {
        engine.run(&format!(r#"try {{ import "{name}" as x; throw 2; }} catch {{}} import "inner" as y;"#)).unwrap();
    }

    engine.set_max_modules(2);
    engine.run(r#"import "outer" as x;"#).unwrap();

    let _ = std::fs::remove_dir_all(temp_dir);
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_module_environ() {
    let mut engine = Engine::new();

    let ast = engine
        .compile(
            r#"
                const SECRET = 42;

                fn foo(x) {
                    print(global::SECRET);
                    global::SECRET + x
                }
            "#,
        )
        .unwrap();

    let mut m = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();

    m.set_id("test");
    m.build_index();

    engine.register_static_module("test", m.into());

    assert_eq!(
        engine
            .eval::<String>(
                r#"
                    const SECRET = "hello";

                    fn foo(x) {
                        print(global::SECRET);
                        global::SECRET + x
                    }

                    let t = test::foo(0);

                    foo(t)
                "#
            )
            .unwrap(),
        "hello42"
    );
}

#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_object"))]
#[test]
fn test_module_callback_keeps_environment() {
    let mut engine = Engine::new();

    let mut resolver = StaticModuleResolver::new();
    for (name, script) in [("one", "fn num() { 1 } fn base() { 700 } fn run(f) { f.call() }"), ("two", "fn num() { 2 }")] {
        let ast = engine.compile(script).unwrap();
        resolver.insert(name, Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap());
    }
    engine.set_module_resolver(resolver.clone());

    // The module has its own `VAR`, `helper` and `x`
    let ast = engine
        .compile(
            r#"
                import "one" as x;
                const VAR = 0;
                fn helper() { x::num() }
                fn own() { global::VAR + 5 }
                fn run(f) { f.call() }
                fn run_own(f) { f.call(own) }
                fn base() { global::VAR + 100 }
                fn run_base() { x::run(base) }
            "#,
        )
        .unwrap();
    resolver.insert("m", Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap());
    engine.set_module_resolver(resolver);

    for (script, expected) in [
        ("m::run(get)", 42),
        ("m::run(add.curry(1))", 43),
        ("m::run(helper)", 12),
        ("m::run(call_helper)", 12),
        // Functions of the module keep its environment
        ("m::run_own(apply)", 5),
        ("m::run_base()", 100),
    ] {
        let script = format!(
            r#"
                import "m" as m;
                import "two" as x;

                const VAR = 42;

                fn get() {{ global::VAR }}
                fn add(n) {{ global::VAR + n }}
                fn helper() {{ x::num() + 10 }}
                fn call_helper() {{ helper() }}
                fn apply(f) {{ f.call() }}
                fn base(n) {{ n }}

                {script}
            "#
        );
        assert_eq!(engine.eval::<INT>(&script).unwrap(), expected, "{script}");
    }

    // Constant defined after the function pointer
    assert_eq!(engine.eval::<INT>("fn foo() { global::K } let f = foo; const K = 5; f.call()").unwrap(), 5);
    // The last import wins
    assert_eq!(engine.eval::<INT>(r#"import "one" as x; import "two" as x; fn num() { x::num() } let f = num; f.call()"#).unwrap(), 2);

    // A function merged from a module keeps its own environment
    let ast = engine.compile("const VAR = 5; fn foo() { global::VAR }").unwrap();
    let module = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();
    let ast = AST::new_from_module(module).merge(&engine.compile("let f = foo; f.call()").unwrap());
    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 5);
}

#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_object"))]
#[test]
fn test_module_callback_recursion() {
    let mut engine = Engine::new();
    #[cfg(not(feature = "unchecked"))]
    engine.set_max_call_levels(32);
    engine.register_fn("num_modules", |ctx: rhai::NativeCallContext| ctx.iter_namespaces().count() as INT);

    let ast = engine.compile("fn run(f, n) { f.call(n) }").unwrap();
    let mut resolver = StaticModuleResolver::new();
    resolver.insert("m", Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap());
    engine.set_module_resolver(resolver);

    // The environment must not double with each level
    for script in [
        "fn foo(n) { if n == 0 { num_modules() } else { let f = foo; f.call(n - 1) } } foo(7)",
        "fn foo(n) { if n == 0 { num_modules() } else { let f = |x| foo(x); f.call(n - 1) } } foo(7)",
        r#"import "m" as m; fn foo(n) { if n == 0 { num_modules() } else { m::run(foo, n - 1) } } foo(7)"#,
    ] {
        let num = engine.eval::<INT>(script).unwrap();
        assert!(num < 32, "{num} modules: {script}");
    }
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_module_closure_keeps_imports() {
    let mut engine = Engine::new();

    let ast = engine.compile(r#"fn who() { "from m" }"#).unwrap();
    let mut resolver = StaticModuleResolver::new();
    resolver.insert("m", Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap());
    engine.set_module_resolver(resolver);

    // The closure outlives the script that imported `m`, as a callback kept by the host does.
    let ast = engine.compile(r#"import "m" as m; || m::who()"#).unwrap();
    let f = engine.eval_ast::<rhai::FnPtr>(&ast).unwrap();

    assert_eq!(f.call::<String>(&engine, &ast, ()).unwrap(), "from m");
}

#[test]
fn test_module_repeated_import_alias() {
    let mut engine = Engine::new();

    let mut resolver = StaticModuleResolver::new();
    for (name, num) in [("one", 1 as INT), ("two", 2), ("three", 3)] {
        let mut module = Module::new();
        module.set_var("NUM", num);
        module.set_native_fn("num", move || Ok(num));
        module.set_native_fn("add", move |x: INT| Ok(x + num));
        resolver.insert(name, module);
    }
    engine.set_module_resolver(resolver);

    #[cfg(not(feature = "no_optimize"))]
    let levels = [rhai::OptimizationLevel::None, rhai::OptimizationLevel::Simple, rhai::OptimizationLevel::Full];
    #[cfg(feature = "no_optimize")]
    let levels = [()];

    for level in levels {
        #[cfg(not(feature = "no_optimize"))]
        engine.set_optimization_level(level);
        #[cfg(feature = "no_optimize")]
        let _ = level;

        // The last import of `m` in scope wins
        for (script, expected) in [
            // Same level
            (r#"import "two" as m; m::num()"#, 2),
            (r#"import "two" as m; m::add(40)"#, 42),
            (r#"import "two" as m; m::NUM"#, 2),
            (r#"import "two" as m; import "three" as m; m::num()"#, 3),
            (r#"import "three" as n; import "two" as m; m::num() * 10 + n::num()"#, 23),
            // Nested block
            (r#"{ import "two" as m; m::num() }"#, 2),
            (r#"{ import "two" as m; import "three" as n; m::NUM * 10 + n::NUM }"#, 23),
            (r#"if m::num() == 1 { import "two" as m; m::num() } else { 0 }"#, 2),
            (r#"let x = 0; for i in 0..2 { x = x * 100 + m::num() * 10; import "two" as m; x += m::num(); } x"#, 1212),
            // The outer `m` is back after the block
            (r#"let x = { import "two" as m; m::num() }; x * 10 + m::num()"#, 21),
            // A `switch` case without braces
            (r#"let x = 1; switch x { 1 => import "two" as m, _ => () } m::num()"#, 1),
            (r#"let x = 1; import "two" as n; switch x { 1 => import "three" as p, _ => () } m::num() * 10 + n::num()"#, 12),
            #[cfg(not(feature = "no_function"))]
            (r#"let f = || { import "two" as m; import "three" as m; m::num() }; call(f) * 10 + m::num()"#, 31),
            #[cfg(not(feature = "no_function"))]
            (r#"fn foo() { import "two" as m; import "three" as m; m::num() } foo() * 10 + m::num()"#, 31),
        ] {
            let script = format!(r#"import "one" as m; {script}"#);
            assert_eq!(engine.eval::<INT>(&script).unwrap(), expected, "{script}");
        }
    }
}

#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_closure"))]
#[cfg(not(feature = "no_object"))]
#[test]
fn test_module_map_closure_method() {
    let mut engine = Engine::new();
    let ast = engine
        .compile(
            "
                fn resource() { #{ get: |n| n } }
                fn captured_resource() {
                    let offset = 40;
                    #{ value: 1, get: |n| offset + this.value + n }
                }
            ",
        )
        .unwrap();
    let module = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();

    engine.register_static_module("m", module.clone().into());
    let mut resolver = StaticModuleResolver::new();
    resolver.insert("m", module);
    engine.set_module_resolver(resolver);

    for prefix in ["", r#"import "m" as m;"#] {
        for (script, expected) in [
            ("m::resource().get(1)", 1),
            ("let obj = m::resource(); obj.get(1)", 1),
            ("m::resource().get.call(1)", 1),
            ("call(m::resource().get, 1)", 1),
            ("m::captured_resource().get(1)", 42),
            ("let obj = m::captured_resource(); obj.get(1)", 42),
            ("let obj = m::captured_resource(); obj.call(obj.get, 1)", 42),
        ] {
            assert_eq!(engine.eval::<INT>(&format!("{prefix} {script}")).unwrap(), expected, "{prefix} {script}");
        }
    }
}

#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_object"))]
#[test]
fn test_module_closures_in_constant_containers() {
    let mut engine = Engine::new();
    #[cfg(not(feature = "unchecked"))]
    engine.set_max_expr_depths(64, 64);
    #[cfg(not(feature = "no_optimize"))]
    let levels = [rhai::OptimizationLevel::None, rhai::OptimizationLevel::Simple, rhai::OptimizationLevel::Full];
    #[cfg(feature = "no_optimize")]
    let levels = [()];

    for level in levels {
        #[cfg(not(feature = "no_optimize"))]
        engine.set_optimization_level(level);
        #[cfg(feature = "no_optimize")]
        let _ = level;

        let ast = engine
            .compile(
                "
                    fn helper(n) { n + 40 }
                    fn identity(x) { x }
                    fn direct() { #{ get: |n| helper(n) } }
                    fn nested() { #{ inner: #{ get: |n| helper(n) }, value: 1 } }
                    fn constant() { const obj = #{ get: |n| helper(n) }; obj }
                    fn constant_fn() { const f = |n| helper(n); #{ get: f } }
                    fn argument() { identity(#{ get: |n| helper(n) }) }
                    fn curried() { (|obj, n| obj.get(n)).curry(#{ get: |n| helper(n) }) }
                ",
            )
            .unwrap();
        let module = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();
        engine.register_static_module("closure_test", module.into());

        for script in [
            "closure_test::direct().get(2)",
            "closure_test::nested().inner.get(2)",
            "closure_test::constant().get(2)",
            "closure_test::constant_fn().get(2)",
            "closure_test::argument().get(2)",
            "closure_test::curried().call(2)",
        ] {
            assert_eq!(engine.eval::<INT>(script).unwrap(), 42, "{script}");
        }

        #[cfg(not(feature = "no_index"))]
        {
            let ast = engine
                .compile(
                    "
                        fn helper(n) { n + 40 }
                        fn nested() { #{ items: [#{ get: |n| helper(n) }] } }
                        fn array() { [|n| helper(n)] }
                    ",
                )
                .unwrap();
            let module = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();
            engine.register_static_module("array_test", module.into());
            for script in ["array_test::nested().items[0].get(2)", "array_test::array()[0].call(2)"] {
                assert_eq!(engine.eval::<INT>(script).unwrap(), 42, "{script}");
            }
        }
    }
}

#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "no_closure"))]
#[test]
fn test_module_closure_environment_isolation() {
    let mut engine = Engine::new();
    #[cfg(not(feature = "unchecked"))]
    engine.set_max_expr_depths(64, 64);
    engine.register_fn("invoke", |context: rhai::NativeCallContext, f: rhai::FnPtr, n: INT| f.call_within_context::<INT>(&context, (n,)));

    #[cfg(not(feature = "no_optimize"))]
    let levels = [rhai::OptimizationLevel::None, rhai::OptimizationLevel::Simple, rhai::OptimizationLevel::Full];
    #[cfg(feature = "no_optimize")]
    let levels = [()];

    for level in levels {
        #[cfg(not(feature = "no_optimize"))]
        engine.set_optimization_level(level);
        #[cfg(feature = "no_optimize")]
        let _ = level;

        let mut resolver = StaticModuleResolver::new();
        let mut module_a = Module::new();
        module_a.set_var("VALUE", 10 as INT);
        resolver.insert("dep_a", module_a);
        let mut module_b = Module::new();
        module_b.set_var("VALUE", 20 as INT);
        resolver.insert("dep_b", module_b);
        engine.set_module_resolver(resolver);

        let make_module = |name| {
            let ast = engine
                .compile(format!(
                    r#"
                        import "{name}" as dep;
                        fn helper(n) {{ n + dep::VALUE }}
                        fn resource(offset) {{
                            #{{ value: 1, get: |n| helper(n) + offset + this.value }}
                        }}
                        fn callback(offset) {{ #{{ get: |n| helper(n) + offset }} }}
                        fn mutable() {{ #{{ value: 40, inc: |n| this.value += n }} }}
                    "#
                ))
                .unwrap();
            Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap()
        };
        let a = make_module("dep_a");
        let b = make_module("dep_b");
        engine.register_static_module("first", a.clone().into());
        engine.register_static_module("second", b.clone().into());
        let mut resolver = StaticModuleResolver::new();
        resolver.insert("a", a);
        resolver.insert("b", b);
        engine.set_module_resolver(resolver);

        for imports in ["", r#"import "a" as first; import "b" as second;"#] {
            for (expr, expected) in [
                ("first::resource(30).get(1)", 42),
                ("second::resource(30).get(1)", 52),
                ("let a = first::resource(30); let b = second::resource(30); a.get(1) + b.get(1)", 94),
                ("let a = first::resource(30); a.call(a.get, 1)", 42),
                ("first::callback(30).get.call(1)", 41),
                ("call(second::callback(30).get, 1)", 51),
                ("invoke(first::callback(30).get, 1)", 41),
                ("let a = first::mutable(); a.inc(2); a.value", 42),
            ] {
                let script = format!("fn helper(n) {{ n + 90 }} {imports} {expr}");
                assert_eq!(engine.eval::<INT>(&script).unwrap(), expected, "{script}");
            }
        }
    }
}

#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "no_closure"))]
#[test]
fn test_prebound_fn_ptr_keeps_its_environment() {
    let mut engine = Engine::new();
    let inner_ast = engine.compile("fn helper(n) { n + 10 } fn make() { |offset, n| helper(n) + offset }").unwrap();
    let module = Module::eval_ast_as_new(Scope::new(), &inner_ast, &engine).unwrap();
    engine.register_static_module("inner", module.into());

    let callback = engine.eval::<rhai::FnPtr>("inner::make().curry(0)").unwrap();
    let mut scope = Scope::new();
    scope.push_constant("callback", callback);

    let ast = engine
        .compile_with_scope(
            &scope,
            "
                fn helper(n) { n + 100 }
                let obj = #{ get: callback };
                obj.get(1)
            ",
        )
        .unwrap();
    assert_eq!(engine.eval_ast_with_scope::<INT>(&mut scope, &ast).unwrap(), 11);
}

#[cfg(not(feature = "no_function"))]
#[test]
fn text_module_constant_store() {
    let mut engine = Engine::new();

    assert_eq!(
        engine
            .eval::<INT>("const LOCK = 60; fn tick() { let value = 0; value = global::LOCK; value -= 1; value } tick()")
            .unwrap(),
        59
    );

    let error = engine.eval::<INT>("const LOCK = 60; fn tick() { global::LOCK = 0; } tick()").unwrap_err();
    assert!(matches!(
        &*error,
        EvalAltResult::ErrorInFunctionCall(_, _, inner, ..)
            if matches!(inner.as_ref(), EvalAltResult::ErrorAssignmentToConstant(..))
    ));

    #[cfg(not(feature = "no_object"))]
    {
        for script in [
            "const LOCK = 60; fn tick(state) { state.lock = global::LOCK; state.lock -= 1; state.lock } tick(#{})",
            "const LOCK = 60; fn tick() { this.a = #{ x: global::LOCK }; this.a.x -= 1; this.a.x } let m = #{}; m.tick()",
        ] {
            assert_eq!(engine.eval::<INT>(script).unwrap(), 59, "{script}");
        }

        assert_eq!(
            engine
                .eval::<INT>("const LOCK = 60; fn tick(state) { state.lock = global::LOCK; state.lock -= 1; global::LOCK } tick(#{})")
                .unwrap(),
            60
        );

        assert_eq!(
            engine
                .eval::<INT>("const LOCK = 60; fn tick(state) { state.lock = global::LOCK; state.lock = 0; state.lock } tick(#{})")
                .unwrap(),
            0
        );
    }

    #[cfg(not(feature = "no_index"))]
    assert_eq!(
        engine
            .eval::<INT>("const LOCK = 60; fn tick(state) { state[0] = global::LOCK; state[0] -= 1; state[0] } tick([0])")
            .unwrap(),
        59
    );

    #[cfg(not(feature = "no_object"))]
    {
        let mut module = Module::new();
        module.set_var("LOCK", 60 as INT);

        engine.register_static_module("config", module.into());

        assert_eq!(engine.eval::<INT>("fn tick(state) { state.lock = config::LOCK; state.lock -= 1; state.lock } tick(#{})").unwrap(), 59);
    }
}

#[test]
fn test_module_dynamic() {
    fn test_fn(input: Dynamic, x: INT) -> Result<INT, Box<EvalAltResult>> {
        let s = input.into_string().unwrap();
        Ok(s.len() as INT + x)
    }

    let mut engine = rhai::Engine::new();
    let mut module = Module::new();
    module.set_native_fn("test", test_fn);

    let mut static_modules = rhai::module_resolvers::StaticModuleResolver::new();
    static_modules.insert("test", module);
    engine.set_module_resolver(static_modules);
    engine.register_fn("test2", test_fn);

    assert_eq!(engine.eval::<INT>(r#"test2("test", 38);"#).unwrap(), 42);

    assert_eq!(engine.eval::<INT>(r#"import "test" as test; test::test("test", 38);"#).unwrap(), 42);
}

#[test]
#[cfg(feature = "grain")]
#[cfg(not(feature = "no_function"))]
fn test_module_from_grain() {
    use rhai::grain::Compiler;

    let mut engine = Engine::new();

    let mut resolver1 = StaticModuleResolver::new();
    let mut sub_module = Module::new();
    sub_module.set_var("foo", true);
    resolver1.insert("another module", sub_module);

    let ast = engine
        .compile(
            r#"
                // Functions become module functions
                fn calc(x) {
                    x + 1
                }
                fn add_len(x, y) {
                    x + len(y)
                }
                fn cross_call(x) {
                    calc(x)
                }
                private fn hidden() {
                    throw "you shouldn't see me!";
                }

                // Imported modules become sub-modules
                import "another module" as extra;

                // Variables defined at global level become module variables
                export const x = 123;
                let foo = 41;
                let hello;

                // Final variable values become constant module variable values
                foo = calc(foo);
                hello = `hello, ${foo} worlds!`;

                export x as abc;
                export x as xxx;
                export foo;
                export hello;
            "#,
        )
        .unwrap();

    engine.set_module_resolver(resolver1);

    let program = Compiler::new().compile(&ast);
    let module = Module::eval_grain_as_new(Scope::new(), program, &engine).unwrap();

    let mut resolver2 = StaticModuleResolver::new();
    resolver2.insert("testing", module);
    engine.set_module_resolver(resolver2);

    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::abc"#).unwrap(), 123);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::x"#).unwrap(), 123);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::xxx"#).unwrap(), 123);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::foo"#).unwrap(), 42);
    assert!(engine.eval::<bool>(r#"import "testing" as ttt; ttt::extra::foo"#).unwrap());
    assert_eq!(engine.eval::<String>(r#"import "testing" as ttt; ttt::hello"#).unwrap(), "hello, 42 worlds!");
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::calc(999)"#).unwrap(), 1000);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::cross_call(999)"#).unwrap(), 1000);
    assert_eq!(engine.eval::<INT>(r#"import "testing" as ttt; ttt::add_len(ttt::foo, ttt::hello)"#).unwrap(), 59);
    assert!(matches!(
        *engine
            .run(r#"import "testing" as ttt; ttt::hidden()"#)
            .unwrap_err(),
        EvalAltResult::ErrorFunctionNotFound(fn_name, ..) if fn_name == "ttt::hidden ()"
    ));
}

#[test]
#[cfg(feature = "grain")]
#[cfg(not(feature = "no_std"))]
#[cfg(any(not(target_family = "wasm"), not(target_os = "unknown")))]
#[cfg(not(feature = "no_function"))]
fn test_module_grain() {
    use rhai::grain::Compiler;
    use rhai::module_resolvers::FileModuleResolver;

    let engine = Engine::new();

    // Compile a Grain artifact
    let module_ast = engine
        .compile(
            r#"
                export const ANSWER = 42;
                fn get_answer(x) { x + 1 }
                private fn secret() { 99 }
                fn reveal() { secret() }
            "#,
        )
        .unwrap();

    let program = Compiler::new().compile(&module_ast);
    let bytes = program.write().expect("must serialize grain program");

    let temp_dir = std::env::temp_dir().join(format!("rhai_grain_test_{}", std::process::id()));
    std::fs::create_dir_all(&temp_dir).unwrap();

    let artifact_path = temp_dir.join("my_grain_mod.rgrn");
    std::fs::write(&artifact_path, bytes).unwrap();

    let mut resolver = FileModuleResolver::new_with_path(&temp_dir);
    resolver.enable_cache(true);

    let mut engine_with_resolver = Engine::new();
    engine_with_resolver.set_module_resolver(resolver);

    // Test resolving with extension omitted
    let res1 = engine_with_resolver
        .eval::<INT>(
            r#"
                import "my_grain_mod" as gm;
                gm::ANSWER + gm::get_answer(41) + gm::reveal()
            "#,
        )
        .unwrap();
    assert_eq!(res1, 42 + 42 + 99);

    // Test resolving with explicit .rgrn extension
    let res2 = engine_with_resolver
        .eval::<INT>(
            r#"
                import "my_grain_mod.rgrn" as gm;
                gm::get_answer(41)
            "#,
        )
        .unwrap();
    assert_eq!(res2, 42);

    // Clean up
    let _ = std::fs::remove_file(artifact_path);
    let _ = std::fs::remove_dir(temp_dir);
}

#[test]
#[cfg(feature = "grain")]
#[cfg(not(feature = "no_function"))]
fn test_module_grain_vm_export_and_import() {
    use rhai::grain::{Compiler, Vm};

    let mut engine = Engine::new();

    let mut sub_module = Module::new();
    sub_module.set_var("sub_val", 100 as INT);
    sub_module.set_native_fn("double", |x: INT| Ok(x * 2));

    let mut resolver = StaticModuleResolver::new();
    resolver.insert("sub_mod", sub_module);
    engine.set_module_resolver(resolver);

    let script = r#"
        import "sub_mod" as s;
        export let a = s::sub_val;
        export const b = s::double(a);
        fn calc_total() {
            a + b
        }
        export a as exported_a;
    "#;

    let ast = engine.compile(script).unwrap();
    let program = Compiler::new().compile(&ast);

    let mut scope = Scope::new();
    let mut vm = Vm::new(&engine);
    let _ = vm.eval_with_scope(&mut scope, &program).unwrap();

    let module = Module::eval_grain_as_new(Scope::new(), program, &engine).unwrap();
    assert_eq!(module.get_var_value::<INT>("a").unwrap(), 100);
    assert_eq!(module.get_var_value::<INT>("b").unwrap(), 200);
    assert_eq!(module.get_var_value::<INT>("exported_a").unwrap(), 100);
}

/// A bare call inside a module function resolves against that module's functions, however many
/// modules define the same name and whatever the evaluation has resolved before it.
///
/// The function resolution cache is keyed by name and arguments, with nothing naming the module
/// the look-up came from. Calling into a module therefore needs a cache of its own, or a name
/// resolved in one module answers the same bare call in another, silently.
///
/// Each row is one evaluation, because a stale entry only shows on a look-up that follows the one
/// that made it. Digits read left to right as the order of the calls.
#[cfg(not(feature = "no_function"))]
#[test]
fn test_module_bare_call_resolves_in_own_module() {
    fn module(engine: &Engine, script: &str) -> Module {
        let ast = engine.compile(script).unwrap();
        Module::eval_ast_as_new(Scope::new(), &ast, engine).unwrap()
    }

    let mut engine = Engine::new();

    let a = module(
        &engine,
        r#"
            fn who() { 1 }
            fn bare() { who() }
            fn who_who_b() { who() * 100 + who() * 10 + B::bare() }
            fn who_b_who() { who() * 100 + B::bare() * 10 + who() }
            fn who_who_b_qualified() { who() * 100 + who() * 10 + B::qualified() }
            fn abs(x) { 5 }
            fn call_abs() { abs(1) }
            fn has_who() { if is_def_fn("who", 0) { 1 } else { 0 } }
            fn with_closure() {
                let f = |x| who();
                call(f, 0) * 1000 + call(f, 0) * 100 + B::bare() * 10 + call(f, 0)
            }
            fn rec(n) { if n == 0 { who() } else { who() * 10 * pow10(n - 1) + B::rec(n - 1) } }
            fn pow10(n) { if n == 0 { 1 } else { 10 * pow10(n - 1) } }
            fn boom() { who(); throw 7; }
        "#,
    );
    let b = module(
        &engine,
        r#"
            fn who() { 2 }
            fn bare() { who() }
            fn qualified() { B::who() }
            fn call_abs() { abs(1) }
            fn rec(n) { if n == 0 { who() } else { who() * 10 * A::pow10(n - 1) + A::rec(n - 1) } }
            fn safe() { try { A::boom() } catch { } who() * 100 + who() * 10 + who() }
            fn helper() { 2 }
            fn through_d() { D::f() }
        "#,
    );
    // Has `helper` too, to call `D` from.
    let c = module(
        &engine,
        r#"
            fn helper() { 3 }
            fn through_d() { D::f() }
        "#,
    );
    // Has no `helper`, so a bare call to it finds the one of whichever module called `D`.
    let d = module(&engine, "fn f() { helper() }");
    // Has no `who`.
    let n = module(&engine, r#"fn has_who() { if is_def_fn("who", 0) { 1 } else { 0 } }"#);

    engine.register_static_module("A", a.into());
    engine.register_static_module("B", b.into());
    engine.register_static_module("C", c.into());
    engine.register_static_module("D", d.into());
    engine.register_static_module("N", n.into());

    let rows: &[(&str, &str, INT)] = &[
        ("across modules", "A::bare() * 1000 + A::bare() * 100 + B::bare() * 10 + A::bare()", 1121),
        ("inside a module", "A::who_who_b()", 112),
        ("inside a module, coming back", "A::who_b_who()", 121),
        ("then a qualified call", "A::who_who_b_qualified()", 112),
        ("after a native call", "let x = 1; let p = abs(x); let q = abs(x); A::bare() * 1000 + A::bare() * 100 + B::bare() * 10 + A::bare()", 1121),
        ("against the script's own function", "fn who() { 7 } who() * 10000 + who() * 1000 + B::bare() * 100 + who() * 10 + A::bare()", 77271),
        ("a function found in the caller", "B::through_d() * 10000 + B::through_d() * 1000 + C::through_d() * 100 + C::through_d() * 10 + B::through_d()", 22332),
        ("a function shadowing a native", "B::call_abs() * 100000 + B::call_abs() * 10000 + B::call_abs() * 1000 + A::call_abs() * 100 + A::call_abs() * 10 + B::call_abs()", 111551),
        ("is_def_fn", "N::has_who() * 100000 + N::has_who() * 10000 + N::has_who() * 1000 + A::has_who() * 100 + A::has_who() * 10 + N::has_who()", 110),
        ("a closure", "A::with_closure()", 1121),
        ("recursion across modules", "A::rec(3) * 10000 + B::rec(3)", 12122121),
        ("after a thrown error", "B::safe() * 10 + A::bare()", 2221),
    ];

    for (name, script, expected) in rows {
        assert_eq!(engine.eval::<INT>(script).unwrap(), *expected, "{}", name);
    }
}

/// The method-call forms of `test_module_bare_call_resolves_in_own_module`.
#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_object"))]
#[test]
fn test_module_method_call_resolves_in_own_module() {
    fn module(engine: &Engine, script: &str) -> Module {
        let ast = engine.compile(script).unwrap();
        Module::eval_ast_as_new(Scope::new(), &ast, engine).unwrap()
    }

    let mut engine = Engine::new();

    let a = module(&engine, "fn who() { 1 } fn call_who() { let x = 0; x.who() }");
    let b = module(&engine, "fn who() { 2 } fn call_who() { let x = 0; x.who() }");

    engine.register_static_module("A", a.into());
    engine.register_static_module("B", b.into());

    let script = "A::call_who() * 1000 + A::call_who() * 100 + B::call_who() * 10 + A::call_who()";

    assert_eq!(engine.eval::<INT>(script).unwrap(), 1121);
}
