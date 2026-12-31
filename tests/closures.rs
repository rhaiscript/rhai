#![cfg(not(feature = "no_function"))]
use rhai::{Dynamic, Engine, EvalAltResult, FnPtr, ParseErrorType, Scope, INT};
use std::any::TypeId;
use std::cell::RefCell;
use std::mem::take;
use std::rc::Rc;

#[cfg(not(feature = "no_object"))]
use rhai::Map;

#[test]
fn test_fn_ptr_curry_call() {
    let mut engine = Engine::new();

    engine.register_raw_fn("call_with_arg", [TypeId::of::<FnPtr>(), TypeId::of::<INT>()], |context, args| {
        let fn_ptr = args[0].take().cast::<FnPtr>();
        fn_ptr.call_raw(&context, None, [args[1].take()])
    });

    #[cfg(not(feature = "no_object"))]
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let addition = |x, y| { x + y };
                    let curried = addition.curry(2);

                    call_with_arg(curried, 40)
                "
            )
            .unwrap(),
        42
    );
}

#[test]
#[cfg(not(feature = "no_closure"))]
#[cfg(not(feature = "no_object"))]
fn test_closures() {
    let mut engine = Engine::new();
    let mut scope = Scope::new();

    scope.push("x", 42 as INT);

    assert!(matches!(engine.compile_expression("|x| {}").unwrap_err().err_type(), ParseErrorType::BadInput(..)));

    assert_eq!(
        engine
            .eval_with_scope::<INT>(
                &mut scope,
                "
                    let f = || { x };
                    f.call()
                ",
            )
            .unwrap(),
        42
    );

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let foo = #{ x: 42 };
                    let f = || { this.x };
                    foo.call(f)
                ",
            )
            .unwrap(),
        42
    );

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 8;

                    let res = |y, z| {
                        let w = 12;

                        return (|| x + y + z + w).call();
                    }.curry(15).call(2);

                    res + (|| x - 3).call()
                "
            )
            .unwrap(),
        42
    );

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let a = 41;
                    let foo = |x| { a += x };
                    foo.call(1);
                    a
                "
            )
            .unwrap(),
        42
    );

    assert!(engine
        .eval::<bool>(
            "
                let a = 41;
                let foo = |x| { a += x };
                a.is_shared()
            "
        )
        .unwrap());

    assert!(engine
        .eval::<bool>(
            "
                let a = 41;
                let foo = |x| { a += x };
                is_shared(a)
            "
        )
        .unwrap());

    engine.register_fn("plus_one", |x: INT| x + 1);

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let a = 41;
                    let f = || plus_one(a);
                    f.call()
                "
            )
            .unwrap(),
        42
    );

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let a = 40;
                    let f = |x| {
                        let f = |x| {
                            let f = |x| plus_one(a) + x;
                            f.call(x)
                        };
                        f.call(x)
                    };
                    f.call(1)
                "
            )
            .unwrap(),
        42
    );

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let a = 21;
                    let f = |x| a += x;
                    f.call(a);
                    a
                "
            )
            .unwrap(),
        42
    );

    engine.register_raw_fn("custom_call", [TypeId::of::<INT>(), TypeId::of::<FnPtr>()], |context, args| {
        let func = take(args[1]).cast::<FnPtr>();

        func.call_raw(&context, None, [])
    });

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let a = 41;
                    let b = 0;
                    let f = || b.custom_call(|| a + 1);
                    
                    f.call()
                "
            )
            .unwrap(),
        42
    );

    #[cfg(not(feature = "unchecked"))]
    {
        let x = engine.eval::<Dynamic>("let x = #{}; x.a = || x; x").unwrap();
        println!("{x:?}");
    }
}

#[test]
#[cfg(not(feature = "no_closure"))]
fn test_closures_is_shared_registration() {
    let mut engine = Engine::new();

    engine.register_fn("is_shared", |name: &str| name.to_string());

    assert!(engine
        .eval::<bool>(
            "
                let a = 41;
                let foo = |x| { a += x };
                is_shared(a)
            "
        )
        .unwrap());

    engine.register_fn("is_shared", |name: &str, _: bool| name.to_string());

    assert!(engine
        .eval::<String>(
            r#"
                let a = 41;
                let foo = |x| { a += x };
                is_shared(a, true)
            "#
        )
        .is_err());
}

#[test]
#[cfg(not(feature = "no_closure"))]
fn test_closures_sharing() {
    let mut engine = Engine::new();

    engine.register_fn("foo", |x: INT, s: &str| s.len() as INT + x);
    engine.register_fn("bar", |x: INT, s: String| s.len() as INT + x);

    assert_eq!(
        engine
            .eval::<INT>(
                r#"
                    let s = "hello";
                    let f = || s;
                    foo(1, s)
                "#
            )
            .unwrap(),
        6
    );

    assert_eq!(
        engine
            .eval::<String>(
                r#"
                    let s = "hello";
                    let f = || s;
                    let n = foo(1, s);
                    s
                "#
            )
            .unwrap(),
        "hello"
    );

    assert_eq!(
        engine
            .eval::<INT>(
                r#"
                    let s = "hello";
                    let f = || s;
                    bar(1, s)
                "#
            )
            .unwrap(),
        6
    );

    #[cfg(not(feature = "no_object"))]
    {
        let mut m = Map::new();
        m.insert("hello".into(), "world".into());
        let m = Dynamic::from(m).into_shared();

        engine.register_fn("baz", move || m.clone());

        assert!(!engine
            .eval::<bool>(
                "
                    let m = baz();
                    m.is_shared()
                "
            )
            .unwrap());

        assert_eq!(
            engine
                .eval::<String>(
                    "
                        let m = baz();
                        m.hello
                    "
                )
                .unwrap(),
            "world"
        );

        assert_eq!(engine.eval::<String>("baz().hello").unwrap(), "world");
    }
}

#[test]
#[cfg(not(feature = "no_closure"))]
#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "sync"))]
fn test_closures_data_race() {
    let engine = Engine::new();

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let a = 1;
                    let b = 40;
                    let foo = |x| { this += a + x };
                    b.call(foo, 1);
                    b
                "
            )
            .unwrap(),
        42
    );

    #[cfg(not(feature = "unchecked"))]
    assert!(matches!(
        *engine
            .eval::<INT>(
                "
                    let a = 20;
                    let foo = |x| { this += a + x };
                    a.call(foo, 1);
                    a
                "
            )
            .unwrap_err(),
        EvalAltResult::ErrorDataRace(..)
    ));
}

/// A method call on a shared variable locks it for write for the whole call. A closure argument
/// that captures the same variable must then be reported as a data race before the native
/// function is resolved, under `sync` as well as without it. Under `sync` the check used to treat
/// every shared value as unlocked, so resolving the function read the locked value's type and
/// panicked.
#[test]
#[cfg(not(feature = "no_closure"))] // the closure must capture `t` to share it
#[cfg(not(feature = "no_object"))] // the method-call syntax `t.with_arg(…)` needs the dot
#[cfg(not(feature = "unchecked"))] // under `sync` + `unchecked` access blocks rather than gives up
fn test_closures_capturing_locked_method_receiver() {
    let mut engine = Engine::new();
    engine.register_fn("with_arg", |ctx: rhai::NativeCallContext, t: INT, f: FnPtr| -> Result<Dynamic, Box<EvalAltResult>> { f.call_within_context(&ctx, (t,)) });

    // The closure takes no argument but `with_arg` passes one, so the call goes on to resolve
    // another function, which reads the type of every argument, the locked `t` among them.
    let err = engine.eval::<Dynamic>("let t = 7; t.with_arg(|| t + 1)").unwrap_err();
    assert!(matches!(*err, EvalAltResult::ErrorDataRace(..)), "{err}");
}

type TestStruct = Rc<RefCell<INT>>;

#[test]
#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "sync"))]
fn test_closures_shared_obj() {
    let mut engine = Engine::new();

    // Register API on TestStruct
    engine
        .register_type_with_name::<TestStruct>("TestStruct")
        .register_get_set("data", |p: &mut TestStruct| *p.borrow(), |p: &mut TestStruct, value: INT| *p.borrow_mut() = value)
        .register_fn("+=", |p1: &mut TestStruct, p2: TestStruct| *p1.borrow_mut() += *p2.borrow())
        .register_fn("-=", |p1: &mut TestStruct, p2: TestStruct| *p1.borrow_mut() -= *p2.borrow());

    let engine = engine; // Make engine immutable

    let code = r#"
        #{
            name: "A",
            description: "B",
            cost: 1,
            health_added: 0,
            action: |p1, p2| { p1 += p2 }
        }
    "#;

    let ast = engine.compile(code).unwrap();
    let res = engine.eval_ast::<Map>(&ast).unwrap();

    // Make closure
    let f = move |p1: TestStruct, p2: TestStruct| -> Result<(), _> {
        let action_ptr = res["action"].clone_cast::<FnPtr>();
        let name = action_ptr.fn_name();
        engine.call_fn(&mut Scope::new(), &ast, name, (p1, p2))
    };

    // Test closure
    let p1 = Rc::new(RefCell::new(41));
    let p2 = Rc::new(RefCell::new(1));

    f(p1.clone(), p2).unwrap();

    assert_eq!(*p1.borrow(), 42);
}

#[test]
#[cfg(not(feature = "no_closure"))]
#[cfg(not(feature = "no_index"))]
#[cfg(not(feature = "no_object"))]
fn test_closures_switch_break_value_not_shared() {
    // The returned value must be a copy, not a link to the captured variable
    let scripts = [
        "let d = 2; let a = [1, 2].map(|x| { switch x { 1 => 0, _ => d } }); d = 5; a[1]",
        "let d = 2; let a = [1, 2].map(|x| { switch x { 1 => 0, _ => d } }); a[1] = 7; d",
        "let d = 2; let a = [1, 2].map(|x| { switch x { 1 => 0, 2..5 => d } }); d = 5; a[1]",
        "let d = 2; let a = [1, 2].map(|x| { switch x { 1 => 0, 2 => d } }); d = 5; a[1]",
        "let d = 2; let a = [1, 2].map(|x| { loop { break d; } }); d = 5; a[1]",
        "let d = 2; let a = [1, 2].map(|x| { for i in 0..3 { break d; } }); a[1] = 7; d",
    ];

    let engine = Engine::new();

    for script in scripts {
        assert_eq!(engine.eval::<INT>(script).unwrap(), 2, "{script}");
    }

    // Checking data sizes panics if there is a shared value inside an array
    #[cfg(not(feature = "unchecked"))]
    {
        let mut engine = Engine::new();
        engine.set_max_array_size(10);

        for script in scripts {
            assert_eq!(engine.eval::<INT>(script).unwrap(), 2, "{script}");
        }
    }
}

#[test]
#[cfg(not(feature = "no_closure"))]
fn test_closures_shared_type_name_in_errors() {
    let engine = Engine::new();
    let int_type = std::any::type_name::<INT>();

    let mismatch = |script: &str| match *engine.run(script).unwrap_err() {
        EvalAltResult::ErrorMismatchDataType(_, actual, _) => actual,
        err => panic!("{script}: {err}"),
    };

    // `x` is turned into a shared value by the closure
    for script in [
        "let x = 1; let f = || x; if x { 2 }",
        "let x = 1; let f = || x; while x { 2 }",
        "let x = 1; let f = || x; let y = true; y && x",
        "let x = 1; let f = || x; eval(x)",
        "let x = 1; let f = || x; Fn(x)",
    ] {
        assert_eq!(mismatch(script), int_type, "{script}");
    }

    // Conversions called from Rust
    let value = Dynamic::from("hello").into_shared();
    assert_eq!(value.as_unit(), Err("string"));
    assert_eq!(value.as_bool(), Err("string"));
    assert_eq!(value.as_char(), Err("string"));
    assert_eq!(value.as_int(), Err("string"));
    #[cfg(not(feature = "no_float"))]
    assert_eq!(value.as_float(), Err("string"));
    #[cfg(not(feature = "no_index"))]
    {
        assert_eq!(value.clone().into_array().unwrap_err(), "string");
        assert_eq!(value.clone().into_typed_array::<INT>().unwrap_err(), "string");
        assert_eq!(value.into_blob().unwrap_err(), "string");
    }
    assert_eq!(Dynamic::TRUE.into_shared().into_string().unwrap_err(), "bool");
}

#[test]
#[cfg(not(feature = "no_closure"))]
fn test_closures_external() {
    let engine = Engine::new();

    let ast = engine
        .compile(
            r#"
                let test = "hello";
                |x| test + x
            "#,
        )
        .unwrap();

    let fn_ptr = engine.eval_ast::<FnPtr>(&ast).unwrap();

    let f = move |x: INT| fn_ptr.call::<String>(&engine, &ast, (x,));

    assert_eq!(f(42).unwrap(), "hello42");
}

#[test]
#[cfg(not(feature = "no_closure"))]
#[cfg(not(feature = "sync"))]
fn test_closures_callback() {
    type SingleNode = Rc<dyn Node>;

    trait Node {
        fn run(&self, x: INT) -> Result<INT, Box<EvalAltResult>>;
    }

    struct PhaserNode {
        func: Box<dyn Fn(INT) -> Result<INT, Box<EvalAltResult>>>,
    }

    impl Node for PhaserNode {
        fn run(&self, x: INT) -> Result<INT, Box<EvalAltResult>> {
            (self.func)(x)
        }
    }

    fn phaser(callback: impl Fn(INT) -> Result<INT, Box<EvalAltResult>> + 'static) -> impl Node {
        PhaserNode { func: Box::new(callback) }
    }

    let mut engine = Engine::new();

    let ast = Rc::new(
        engine
            .compile(
                "
                    const FACTOR = 2;
                    phaser(|x| x * FACTOR)
                ",
            )
            .unwrap(),
    );

    let shared_engine = Rc::new(RefCell::new(Engine::new_raw()));
    let engine2 = shared_engine.clone();
    let ast2 = ast.clone();

    engine.register_fn("phaser", move |fp: FnPtr| {
        let engine = engine2.clone();
        let ast = ast2.clone();

        let callback = Box::new(move |x: INT| fp.call(&engine.borrow(), &ast, (x,)));

        Rc::new(phaser(callback)) as SingleNode
    });

    *shared_engine.borrow_mut() = engine;

    let cb = shared_engine.borrow().eval_ast::<SingleNode>(&ast).unwrap();

    assert_eq!(cb.run(21).unwrap(), 42);
}

#[test]
#[cfg(not(feature = "no_closure"))]
fn test_closures_capturing_constants() {
    let mut engine = Engine::new();

    #[cfg(not(feature = "no_optimize"))]
    let levels = [rhai::OptimizationLevel::None, rhai::OptimizationLevel::Simple, rhai::OptimizationLevel::Full];
    #[cfg(feature = "no_optimize")]
    let levels = [()];

    for level in levels {
        #[cfg(not(feature = "no_optimize"))]
        engine.set_optimization_level(level);
        #[cfg(feature = "no_optimize")]
        let _ = level;

        assert_eq!(engine.eval::<INT>("const X = 40; let f = |x| X + x; call(f, 2)").unwrap(), 42);

        // A captured constant is still a constant
        for script in ["const X = 40; let f = |x| { X = x; X }; call(f, 42)", "const X = 40; let f = |x| { X += x; X }; call(f, 2)"] {
            assert!(matches!(
                *engine.eval::<INT>(script).unwrap_err(),
                EvalAltResult::ErrorInFunctionCall(.., err, _) if matches!(&*err, EvalAltResult::ErrorAssignmentToConstant(name, ..) if name == "X")
            ));
        }
    }

    // A constant that is only available when compiling must have its value captured
    #[cfg(not(feature = "no_optimize"))]
    {
        let mut scope = Scope::new();
        scope.push_constant("X", 40 as INT);

        engine.set_optimization_level(rhai::OptimizationLevel::Simple);
        let ast = engine.compile_with_scope(&scope, "let f = |x| X + x; call(f, 2)").unwrap();

        assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 42);
    }
}
