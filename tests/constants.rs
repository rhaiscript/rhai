use rhai::{Engine, EvalAltResult, ParseErrorType, Scope, INT};

#[test]
fn test_constant() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>("const x = 123; x").unwrap(), 123);

    assert!(matches!(
        *engine.eval::<INT>("const x = 123; x = 42;").expect_err("expects error"),
        EvalAltResult::ErrorParsing(ParseErrorType::AssignmentToConstant(x), ..) if x == "x"
    ));

    #[cfg(not(feature = "no_index"))]
    assert!(matches!(
        *engine.run("const x = [1, 2, 3, 4, 5]; x[2] = 42;").expect_err("expects error"),
        EvalAltResult::ErrorAssignmentToConstant(x, ..) if x == "x"
    ));

    #[cfg(not(feature = "no_object"))]
    for script in [
        "const x = #{}; x.p = 42;",
        "const x = #{p: 1}; x.p += 42;",
        #[cfg(not(feature = "no_index"))]
        "const x = #{p: 1}; x[\"p\"] = 42;",
        "const x = #{p: #{q: 1}}; x.p.q = 42;",
    ] {
        assert!(
            matches!(
                *engine.run(script).expect_err("expects error"),
                EvalAltResult::ErrorAssignmentToConstant(x, ..) if x == "x"
            ),
            "{script}"
        );
    }
}

#[test]
fn test_constant_scope() {
    let engine = Engine::new();

    let mut scope = Scope::new();
    scope.push_constant("x", 42 as INT);

    assert!(matches!(
        *engine.eval_with_scope::<()>(&mut scope, "x = 1").expect_err("expects error"),
        EvalAltResult::ErrorAssignmentToConstant(x, ..) if x == "x"
    ));
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_constant_scope_index() {
    let engine = Engine::new();

    let mut scope = Scope::new();
    scope.push_constant("s", "hello");
    scope.push_constant("n", 42 as INT);
    scope.push_constant("b", vec![1_u8, 2, 3]);

    for script in ["s[0] = 'j'", "s[1..3] = \"xy\"", "n[0] = true", "n[0..4] = 15", "b[0] = 9", "b[0] += 1"] {
        assert!(matches!(*engine.run_with_scope(&mut scope, script).expect_err("expects error"), EvalAltResult::ErrorAssignmentToConstant(..)), "{script}");
    }

    #[cfg(not(feature = "no_object"))]
    {
        let mut map = rhai::Map::new();
        map.insert("s".into(), "abc".into());
        scope.push_constant("m", map);

        for script in ["m.s[0] = 'z'", "m.t = 1", "m[\"t\"] = 1"] {
            assert!(matches!(*engine.run_with_scope(&mut scope, script).expect_err("expects error"), EvalAltResult::ErrorAssignmentToConstant(..)), "{script}");
        }

        for script in ["s[0].make_upper()", "s[0..2].clear()", "n[0..4].set_bit(0, true)", "b[0].set_bit(7, true)"] {
            assert!(matches!(*engine.run_with_scope(&mut scope, script).expect_err("expects error"), EvalAltResult::ErrorNonPureMethodCallOnConstant(..)), "{script}");
        }

        assert_eq!(format!("{:?}", scope.get_value::<rhai::Map>("m").unwrap()), r#"{"s": "abc"}"#);
    }

    assert_eq!(scope.get_value::<rhai::ImmutableString>("s").unwrap(), "hello");
    assert_eq!(scope.get_value::<INT>("n").unwrap(), 42);
    assert_eq!(scope.get_value::<rhai::Blob>("b").unwrap(), vec![1, 2, 3]);
}

#[cfg(not(feature = "no_object"))]
#[test]
fn test_constant_pure_methods() {
    let engine = Engine::new();

    // Methods that do not change their object can be called on a constant
    assert!(engine.eval::<bool>("const r = 1..3; r.contains(2)").unwrap());
    assert!(engine.eval::<bool>("const r = 1..=3; r.contains(3)").unwrap());

    #[cfg(not(feature = "no_index"))]
    {
        assert_eq!(engine.eval::<INT>("const a = [1, 2, 3]; a.get(1)").unwrap(), 2);
        assert_eq!(engine.eval::<INT>("const a = [1, 2, 3]; a.extract(1).len()").unwrap(), 2);
        assert_eq!(engine.eval::<INT>("const a = [1, 2, 3]; a.extract(0, 2).len()").unwrap(), 2);
        assert_eq!(engine.eval::<INT>("const a = [1, 2, 3]; a.extract(1..3).len()").unwrap(), 2);
        assert_eq!(engine.eval::<INT>("const a = [1, 2, 3]; a.extract(1..=2).len()").unwrap(), 2);
        assert_eq!(engine.eval::<INT>("const a = [3, 1, 2]; a.order()[0]").unwrap(), 1);
        assert_eq!(engine.eval::<INT>("const a = [3, 1, 2]; a.order_desc()[0]").unwrap(), 3);
        #[cfg(not(feature = "no_function"))]
        assert_eq!(engine.eval::<INT>("const a = [3, 1, 2]; a.order(|x, y| y - x)[0]").unwrap(), 3);
        assert_eq!(engine.eval::<INT>("const a = [3, 1, 2]; a.order(); a[0]").unwrap(), 3);

        assert_eq!(engine.eval::<INT>("const b = blob(3, 7); b.extract(1).len()").unwrap(), 2);
        assert_eq!(engine.eval::<INT>("const b = blob(3, 7); b.extract(0, 2).len()").unwrap(), 2);
        assert_eq!(engine.eval::<INT>("const b = blob(3, 7); b.extract(1..3).len()").unwrap(), 2);
        assert_eq!(engine.eval::<INT>("const b = blob(3, 7); b.extract(1..=2).len()").unwrap(), 2);
    }
}

#[cfg(not(feature = "no_object"))]
#[test]
fn test_native_method_constant_compatibility() {
    use rhai::FuncRegistration;

    #[derive(Clone)]
    struct Value(INT);

    let mut engine = Engine::new();
    // Keep scope constants in the AST so both method and qualified-call paths
    // exercise constant-access checks instead of optimized copies.
    #[cfg(not(feature = "no_optimize"))]
    engine.set_optimization_level(rhai::OptimizationLevel::None);
    engine.register_get("value", |v: &mut Value| v.0);
    engine.register_fn("legacy", |v: &mut Value| v.0 += 1);
    engine.register_raw_fn("raw_legacy", [std::any::TypeId::of::<Value>()], |_, args| {
        args[0].write_lock::<Value>().unwrap().0 += 1;
        Ok(())
    });
    FuncRegistration::new("explicit_pure").with_purity(true).register_into_engine(&mut engine, |v: &mut Value| v.0);
    FuncRegistration::new("explicit_impure").with_purity(false).register_into_engine(&mut engine, |v: &mut Value| v.0 += 1);
    FuncRegistration::new("default_registration").register_into_engine(&mut engine, |v: &mut Value| v.0 += 1);

    // These non-pure registrations carry the internal const_compat flag:
    // legacy method calls may still mutate a constant. This is compatibility
    // behavior, not a purity guarantee, and may be removed in the next major version.
    for method in ["legacy", "raw_legacy", "default_registration"] {
        // Explicit purity bypasses const_compat: pure methods are allowed on
        // constants, while explicitly non-pure methods must reject them.
        let mut scope = Scope::new();
        scope.push_constant("v", Value(1));
        engine.run_with_scope(&mut scope, &format!("v.{method}()")).unwrap();
        assert_eq!(scope.get_value::<Value>("v").unwrap().0, 2, "{method}");
        assert_eq!(engine.eval_with_scope::<INT>(&mut scope, "v.value").unwrap(), 2);
    }
    let mut scope = Scope::new();
    scope.push_constant("v", Value(1));
    assert_eq!(engine.eval_with_scope::<INT>(&mut scope, "v.explicit_pure()").unwrap(), 1);
    assert!(matches!(*engine.run_with_scope(&mut scope, "v.explicit_impure()").unwrap_err(), EvalAltResult::ErrorNonPureMethodCallOnConstant(..)));

    #[cfg(not(feature = "no_module"))]
    {
        // Module::set_native_fn also has const_compat; an explicit
        // non-pure registration must not inherit that exemption.
        let mut module = rhai::Module::new();
        module.set_native_fn("legacy_module", |v: &mut Value| {
            v.0 += 1;
            Ok(())
        });
        FuncRegistration::new("impure_module").with_purity(false).set_into_module(&mut module, |v: &mut Value| v.0 += 1);
        engine.register_static_module("m", module.into());
        assert!(matches!(*engine.run_with_scope(&mut scope, "m::impure_module(v)").unwrap_err(), EvalAltResult::ErrorNonPureMethodCallOnConstant(..)));
        engine.run_with_scope(&mut scope, "m::legacy_module(v)").unwrap();
        assert_eq!(scope.get_value::<Value>("v").unwrap().0, 2);
    }
}

#[cfg(not(feature = "no_object"))]
#[test]
fn test_constant_mut() {
    #[derive(Debug, Clone)]
    struct TestStruct(INT); // custom type

    let mut engine = Engine::new();

    fn set_value(obj: &mut TestStruct, value: INT) {
        obj.0 = value;
    }

    engine
        .register_type_with_name::<TestStruct>("TestStruct")
        .register_fn("new_ts", || TestStruct(123))
        .register_get("value", |obj: &mut TestStruct| obj.0)
        .register_set("value", set_value)
        .register_fn("update_value", set_value);

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    const MY_NUMBER = new_ts();
                    MY_NUMBER.update_value(42);
                    MY_NUMBER.value
                ",
            )
            .unwrap(),
        42
    );

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    const MY_NUMBER = new_ts();
                    update_value(MY_NUMBER, 42);
                    MY_NUMBER.value
                ",
            )
            .unwrap(),
        123
    );

    assert!(matches!(
        *engine
            .run(
                "
                    const MY_NUMBER = new_ts();
                    MY_NUMBER.value = 42;
                "
            )
            .unwrap_err(),
        EvalAltResult::ErrorNonPureMethodCallOnConstant(..)
    ));

    let mut scope = Scope::new();

    scope.push_constant("MY_NUMBER", TestStruct(123));

    assert_eq!(
        engine
            .eval_with_scope::<INT>(
                &mut scope,
                "
                    update_value(MY_NUMBER, 42);
                    MY_NUMBER.value
                ",
            )
            .unwrap(),
        123
    );

    assert_eq!(
        engine
            .eval_with_scope::<INT>(
                &mut scope,
                "
                    MY_NUMBER.update_value(42);
                    MY_NUMBER.value
                ",
            )
            .unwrap(),
        42
    );

    assert!(matches!(*engine.eval_with_scope::<()>(&mut scope, "MY_NUMBER.value = 42;").unwrap_err(), EvalAltResult::ErrorNonPureMethodCallOnConstant(..)));
}
