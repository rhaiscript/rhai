//! Natives that call a compiled function back.
//!
//! `[1, 2, 3].map(|x| x * 2)` is the shape: `map` is Rhai's, and the pointer it
//! is handed is resolved by Rhai's dispatch rather than by ours. This is where
//! the wrappers that make that resolve are held to the walker's behaviour, and
//! where the places it still diverges are pinned rather than left to be
//! discovered.

// Only the engine is wanted here; the corpus scripts belong to the harnesses
// that run all of them.
use super::corpus;

use rhai::grain::{Compiler, Vm};
use rhai::{Dynamic, Engine, Scope};

/// Run a source through the VM with the callback wrappers installed.
fn run(engine: &Engine, source: &str) -> Result<String, String> {
    run_with(engine, source, false)
}

/// Run a source through the VM with the callback wrappers installed, looked
/// up only when called if `lazy`.
fn run_with(engine: &Engine, source: &str, lazy: bool) -> Result<String, String> {
    let ast = engine.compile(source).map_err(|err| format!("{err:?}"))?;
    let program = Compiler::new().compile(&ast).into_shared();
    let mut vm = Vm::new(engine);
    let result = if lazy { vm.eval_with_lazy_callbacks(&mut Scope::new(), &program) } else { vm.eval_with_callbacks(&mut Scope::new(), &program) };
    result.map(|value| format!("{value:?}")).map_err(|err| format!("{err:?}"))
}

/// The same source through the walker, which is what the answer has to be.
fn walk(engine: &Engine, source: &str) -> Result<String, String> {
    let ast = engine.compile(source).map_err(|err| format!("{err:?}"))?;
    engine.eval_ast::<Dynamic>(&ast).map(|value| format!("{value:?}")).map_err(|err| format!("{err:?}"))
}

fn agree(source: &str) {
    let engine = corpus::engine();
    let expected = walk(&engine, source);
    assert_eq!(expected, run_with(&engine, source, false), "{source}");
    assert_eq!(expected, run_with(&engine, source, true), "lazy: {source}");
}

/// The array is bound to a variable in every case here, and that is not
/// incidental: a chain rooted at a literal is still a fragment, and a fragment
/// hands the whole expression back to the walker — which would make every one
/// of these pass without the wrappers existing at all.
fn lowered(source: &str) {
    let engine = corpus::engine();
    let ast = engine.compile(source).unwrap();
    let program = Compiler::new().compile(&ast);
    assert!(program.residual_count() == 0, "{source} still fragments, so it does not test the callback path",);
    assert!(program.makes_fn_pointers(), "{source}");
}

#[test]
fn a_native_can_call_a_closure_back() {
    lowered("let a = [1, 2, 3]; a.map(|x| x * 2)");
    agree("let a = [1, 2, 3]; a.map(|x| x * 2)");
    agree("let a = [1, 2, 3, 4]; a.filter(|x| x % 2 == 0)");
}

#[test]
fn a_native_can_call_a_named_function_back() {
    agree("fn double(x) { x * 2 } let a = [1, 2, 3]; a.map(Fn(\"double\"))");
}

/// A bare function name is a function pointer, not a variable read.
///
/// The compiler leaves it to Rhai — it is a fragment — and Rhai used to refuse
/// it, because a program holding any fragment sets `always_search_scope` and
/// the check for a function of that name sat behind the flag. Every spelling
/// below reported `double` as an unknown variable.
#[test]
fn a_bare_function_name_is_a_pointer() {
    agree("fn double(x) { x * 2 } let a = [1, 2, 3]; a.map(double)");
    agree("fn double(x) { x * 2 } let r = 0; { let f = double; r = f.call(4); } r");
    agree("fn double(x) { x * 2 } fn apply(f, v) { f.call(v) } apply(double, 4)");
    // A variable of the same name still wins over the function.
    agree("fn double(x) { x * 2 } let double = 7; double");
}

#[test]
#[cfg(not(any(feature = "no_function", feature = "no_object")))]
fn function_pointer_methods_lower_at_every_chain_depth() {
    let nested_call = r#"
        fn add(x, y) { x + y }
        let a = #{ callback: Fn("add") };
        a.callback.call(1, 2)
    "#;
    lowered(nested_call);
    agree(nested_call);

    let intermediate_call = r#"
        fn add(x, y) { x + y }
        let a = #{ callback: Fn("add") };
        a.callback.call(1, 2).to_string()
    "#;
    lowered(intermediate_call);
    agree(intermediate_call);

    let intermediate_curry = r#"
        fn add(x, y) { x + y }
        let a = #{ callback: Fn("add") };
        a.callback.curry(1).call(2)
    "#;
    lowered(intermediate_curry);
    agree(intermediate_curry);

    let bound_receiver = r#"
        fn add_to_this(value) { this += value; this }
        let a = #{ value: 1 };
        a.value.call(Fn("add_to_this"), 2);
        a.value
    "#;
    lowered(bound_receiver);
    agree(bound_receiver);
}

/// A capture arrives, and has the right value.
///
/// Multiplication commutes, so this says nothing about which *position* it
/// arrives in — see `a_capturing_closure_reaches_a_native_with_its_arguments_rotated`
/// for that, which is where the answer is unwelcome.
#[test]
#[cfg(not(feature = "no_closure"))]
fn a_capturing_closure_resolves_and_sees_its_capture() {
    lowered("let n = 10; let a = [1, 2, 3]; a.map(|x| x * n)");
    agree("let n = 10; let a = [1, 2, 3]; a.map(|x| x * n)");
}

/// A capturing closure handed to a native keeps its captured values ahead of
/// the bound `this` value.
#[test]
#[cfg(not(feature = "no_closure"))]
fn a_capturing_closure_reaches_a_native_with_its_arguments_in_order() {
    let engine = corpus::engine();
    let source = "let n = 10; let a = [1, 2, 3]; a.map(|x| n - x)";

    assert_eq!(walk(&engine, source), Ok("[9, 8, 7]".to_string()));
    assert_eq!(run(&engine, source), Ok("[9, 8, 7]".to_string()));
}

#[test]
#[cfg(not(feature = "unchecked"))]
fn a_callback_reaching_a_second_one_still_resolves() {
    // The limit is raised because reaching a chunk through Rhai's dispatch
    // costs more call levels than reaching a script function does, and the
    // default in a debug build is 8. `a_callback_costs_more_call_levels`
    // measures the difference; this is about resolution, not depth.
    let mut engine = corpus::engine();
    engine.set_max_call_levels(64);
    let source = "let a = [[1, 2], [3, 4]]; a.map(|row| row.map(|x| x + 1))";
    assert_eq!(walk(&engine, source), run(&engine, source));
}

#[test]
#[cfg(not(feature = "no_closure"))]
fn a_closure_called_back_sees_a_write_made_after_it_was_made() {
    agree("let n = 1; let f = |x| x * n; n = 10; let a = [1, 2, 3]; a.map(f)");
}

#[test]
fn an_error_inside_a_callback_still_arrives() {
    let engine = corpus::engine();
    let err = run(&engine, "let a = [1, 2, 3]; a.map(|x| throw x)").unwrap_err();
    assert!(err.contains("ErrorInFunctionCall"), "{err}");
}

/// Reaching a chunk through Rhai's dispatch spends more of the call budget
/// than reaching a script function does, so a callback nests less deeply before
/// `max_call_levels` stops it.
///
/// Measured rather than asserted at a number, because the number is a property
/// of Rhai's dispatch and would drift. What has to hold is the direction: we
/// are stricter, never laxer. A program that would have run out of budget on
/// the walker must not somehow keep going here.
#[test]
#[cfg(not(feature = "unchecked"))]
fn a_callback_costs_more_call_levels() {
    let deepest = |depth: usize, run: &dyn Fn(&Engine, &str) -> Result<String, String>| {
        // `depth` closures nested through `map`, each one a boundary, over an
        // array nested to match.
        let mut source = format!("let a = {}1{}; a", "[".repeat(depth), "]".repeat(depth));
        for level in 0..depth {
            source.push_str(&format!(".map(|v{level}| v{level}"));
        }
        source.push_str(" + 1");
        source.push_str(&")".repeat(depth));
        (1..=64)
            .find(|levels| {
                let mut engine = corpus::engine();
                engine.set_max_call_levels(*levels);
                run(&engine, &source).is_ok()
            })
            .unwrap_or(usize::MAX)
    };

    for depth in 1..=3 {
        let walker = deepest(depth, &walk);
        let vm = deepest(depth, &run);
        println!("{depth} nested callback(s): walker needs {walker}, we need {vm}");
        assert!(
            vm >= walker,
            "depth {depth}: we ran at {vm} levels where the walker needed {walker}, \
             so a budget the walker respects is not being enforced",
        );
    }
}

#[test]
fn without_the_wrappers_the_pointer_does_not_resolve() {
    let engine = corpus::engine();

    const SCRIPTS: &[&str] = &[
        "let a = [1, 2, 3]; a.map(|x| x * 2)",
        "let a = [1, 2, 3]; a.map(|| this * 2)",
        "let a = [1, 2, 3]; a.filter(|x| x % 2 == 0).map(|| this * 2)",
        "let a = [1, 2, 3]; a.reduce(|a, v| if a == () { v } else { a + v })",
        "let a = [1, 2, 3]; a.reduce(|a| if a == () { this } else { a + this })",
        "let s = 0; let a = [10, 20, 30]; a.for_each(|i| s += i); s",
        "let s = 0; let a = [10, 20, 30]; a.for_each(|| s += this); s",
    ];

    for source in SCRIPTS {
        // The AST walker and VM must agree.
        agree(source);

        // Now check that the program is a callback that requires wrappers.
        let ast = engine.compile(source).unwrap();
        let program = Compiler::new().compile(&ast);

        assert!(program.makes_fn_pointers(), "{source} must be a program a host is told to run with callbacks",);

        let err = Vm::new(&engine).eval_with_scope(&mut Scope::new(), &program).unwrap_err();
        assert!(format!("{err:?}").contains("ErrorFunctionNotFound"), "{source}: {err}");
    }
}

#[test]
#[cfg(not(any(feature = "no_function", feature = "no_module", feature = "no_closure")))]
fn a_kept_closure_keeps_the_imports_of_its_script() {
    use rhai::module_resolvers::StaticModuleResolver;
    use rhai::{FnPtr, Locked, Module, Shared};

    let mut engine = corpus::engine();

    let ast = engine.compile(r#"fn who() { "from m" }"#).unwrap();
    let mut resolver = StaticModuleResolver::new();
    resolver.insert("m", Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap());
    engine.set_module_resolver(resolver);

    let saved = Shared::new(Locked::new(None::<FnPtr>));
    let s = saved.clone();

    #[cfg(not(feature = "sync"))]
    engine.register_fn("keep", move |f: FnPtr| *s.borrow_mut() = Some(f));
    #[cfg(feature = "sync")]
    engine.register_fn("keep", move |f: FnPtr| *s.write().unwrap() = Some(f));

    let ast = engine.compile(r#"import "m" as m; keep(|| m::who());"#).unwrap();

    let program = Compiler::new().compile(&ast).into_shared();
    Vm::new(&engine).run_with_scope(&mut Scope::new(), &program).unwrap();

    #[cfg(not(feature = "sync"))]
    let f = saved.borrow().clone().unwrap();
    #[cfg(feature = "sync")]
    let f = saved.read().unwrap().clone().unwrap();

    assert_eq!(f.call::<String>(&engine, &ast, ()).unwrap(), "from m");

    // The walker, for reference.

    #[cfg(not(feature = "sync"))]
    {
        *saved.borrow_mut() = None;
    }
    #[cfg(feature = "sync")]
    {
        *saved.write().unwrap() = None;
    }

    engine.run_ast(&ast).unwrap();

    #[cfg(not(feature = "sync"))]
    let f = saved.borrow().clone().unwrap();
    #[cfg(feature = "sync")]
    let f = saved.read().unwrap().clone().unwrap();

    assert_eq!(f.call::<String>(&engine, &ast, ()).unwrap(), "from m");
}

/// A method call holds its receiver for write, so a closure that reads the same
/// variable meanwhile is a data race, whatever it does with the value.
#[test]
#[cfg(not(feature = "no_closure"))]
#[cfg(not(feature = "unchecked"))] // Rhai does not check for data races
fn reading_a_variable_held_by_a_method_call() {
    let engine = corpus::engine();

    for body in [
        "a",
        "let b = a; b",
        "for y in a { }",
        "`${a}`",
        "a + 1",
        "1 + a",
        "a == a",
        "a && true",
        "if a { 1 }",
        "switch a { 1 => 1, _ => 3 }",
        "0..a",
        "[a]",
        "len(a)",
        "#{ p: 1 }[a]",
        "() ?? a",
        "let g = || a; g.call()",
    ] {
        // One closure further in, and in the callback itself.
        for source in [format!("let a = [1, 2]; let f = || {{ {body} }}; a.map(|x| f.call()); 1"), format!("let a = [1, 2]; a.map(|x| {{ {body} }}); 1")] {
            let ast = engine.compile(&source).unwrap();
            let program = Compiler::new().compile(&ast).into_shared();
            let walked = engine.eval_ast::<Dynamic>(&ast).unwrap_err();
            let ran = Vm::new(&engine).eval_with_callbacks(&mut Scope::new(), &program).unwrap_err();

            for err in [walked, ran] {
                assert!(matches!(err.unwrap_inner(), rhai::EvalAltResult::ErrorDataRace(..)), "{source}: {err:?}");
            }
        }
    }
}
