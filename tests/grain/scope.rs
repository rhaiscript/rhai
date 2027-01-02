//! Variables the caller already had, which no slot can name.
//!
//! Slots are indices into the caller's `Scope` counted from a base taken when
//! the program starts, so everything the host put there beforehand sits below
//! every slot. Those reads and writes go by name instead, and this is where
//! that is held to Rhai's behaviour — including the three places Rhai looks
//! and the order it looks in.
//!
//! It matters more than the node count suggests: a script that reads anything
//! its host supplied used to be a fragment, and a program with a fragment in
//! it cannot be written to an artifact at all.

// Only the engine is wanted here; the corpus scripts belong to the harnesses
// that run all of them.
use super::corpus;

use rhai::grain::{Compiler, Program, Vm};
use rhai::{Dynamic, Engine, EvalAltResult, Module, Scope, INT};

/// What a run produced, in a form two runs can be compared on.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    result: Result<String, String>,
    scope: Vec<(String, String)>,
}

fn capture(scope: &Scope, result: Result<Dynamic, Box<rhai::EvalAltResult>>) -> Outcome {
    Outcome {
        result: result.map(|value| format!("{value:?}")).map_err(|err| format!("{err:?}")),
        scope: scope.iter_raw().map(|(name, _, value)| (name.to_string(), format!("{value:?}"))).collect(),
    }
}

/// Run `source` under Rhai and under the VM, from the same starting scope, and
/// require they agree on the value, the error and what the scope holds after.
///
/// `writable` is the point of the exercise rather than a detail: a program
/// that still fragments cannot cross a wire, so a case that passes while
/// fragmenting has proved nothing about the feature.
#[track_caller]
fn agree(source: &str, build: impl Fn(&mut Scope), writable: bool) {
    agree_with(&corpus::engine(), source, build, writable);
}

/// The same, against an engine the caller has set up — a variable resolver, a
/// published module. Both change what a name resolves to, which is most of what
/// this file is about.
#[track_caller]
fn agree_with(engine: &Engine, source: &str, build: impl Fn(&mut Scope), writable: bool) {
    let ast = engine.compile(source).expect("must compile");
    let program = Compiler::new().compile(&ast);

    assert_eq!(program.residual_count() == 0, writable, "{source:?} fragments: {:?}", program.first_unsupported(),);

    let mut walked = Scope::new();
    build(&mut walked);
    let expected = capture(&walked.clone(), engine.eval_ast_with_scope::<Dynamic>(&mut walked, &ast));
    let expected = Outcome {
        scope: capture(&walked, Ok(Dynamic::UNIT)).scope,
        ..expected
    };

    let mut run = Scope::new();
    build(&mut run);
    let actual = {
        let result = Vm::new(engine).eval_with_scope(&mut run, &program);
        capture(&run, result)
    };

    assert_eq!(actual, expected, "{source:?}");
}

#[test]
#[cfg(not(feature = "no_closure"))]
#[cfg(not(feature = "no_index"))]
#[cfg(not(feature = "no_object"))]
fn is_shared_method_calls_lower_for_chain_receivers() {
    let engine = corpus::engine();
    for source in ["let a = 41; let f = || a; a.is_shared()", "let a = [41]; a[0].is_shared()", r#"fn "i64".check() { this.is_shared() } 41.check()"#] {
        let ast = engine.compile(source).expect("must compile");
        let program = Compiler::new().compile(&ast);
        assert_eq!(program.residual_count(), 0, "{source:?} must lower, got {:?}", program.first_unsupported());
    }

    agree("let a = 41; let f = || a; a.is_shared()", |_| {}, true);
}

/// The counter's slot counts from the base, like every other slot.
#[test]
fn a_for_loop_counter_leaves_caller_variables_alone() {
    let host = |s: &mut Scope| {
        s.push("host", lit(42));
        s.push("name", "caller".to_string());
    };

    agree("let sum = 0; for (x, i) in 10..13 { sum += x * i; } sum", host, true);
    agree("let sum = 0; for (x, i) in 0..2 { for (y, j) in 0..3 { sum += i * 10 + j; } } sum + host", host, true);
}

/// A script integer. Spelled through `INT` because `only_i32` narrows it, and
/// a caller variable holding the wider type is a host value no operator takes.
fn lit(value: INT) -> Dynamic {
    Dynamic::from(value)
}

#[test]
fn a_caller_variable_can_be_read() {
    agree(
        "brightness * 2",
        |s| {
            s.push("brightness", 21 as INT);
        },
        true,
    );
    agree(
        "mode + \"!\"",
        |s| {
            s.push("mode", "chase".to_string());
        },
        true,
    );
}

#[test]
fn a_caller_variable_can_be_written() {
    agree(
        "brightness = 7; brightness",
        |s| {
            s.push("brightness", 1 as INT);
        },
        true,
    );
    agree(
        "brightness += 5; brightness",
        |s| {
            s.push("brightness", 1 as INT);
        },
        true,
    );
    // The op-assignment expansion path: no `-=` for strings, so Rhai falls
    // back to `x = x - y` and fails there rather than reporting no `-=`.
    agree(
        "mode += \"!\"; mode",
        |s| {
            s.push("mode", "go".to_string());
        },
        true,
    );
}

/// Rhai's method-call rewrite reaches a caller's variable too.
///
/// `f(x, ..)` means `x.f(..)`, so a `&mut` first parameter mutates the
/// variable. A local is addressed by slot and one the caller supplied is not,
/// but the rule is the same for both — which is the point, since whether a
/// script's variable is a local is not something the script says.
#[test]
fn a_caller_variable_in_first_argument_position_is_taken_by_reference() {
    agree(
        "push(log, 2); log",
        |s| {
            s.push("log", vec![lit(1)]);
        },
        true,
    );
    #[cfg(not(feature = "no_object"))]
    agree(
        "bump(w); w.level",
        |s| {
            s.push("w", corpus::Widget::default());
        },
        true,
    );
    // A constant is not a place Rhai will hand out, so the mutation is
    // discarded — and the caller's entry has to come back untouched.
    agree(
        "push(log, 2); log",
        |s| {
            s.push_constant("log", vec![lit(1)]);
        },
        true,
    );
    // Read after the other arguments, so it is the second name reported
    // missing rather than the first.
    agree("no_such(gone, missing)", |_| {}, true);
    agree(
        "no_such(gone, brightness)",
        |s| {
            s.push("brightness", 1 as INT);
        },
        true,
    );
}

/// A chain rooted at a caller's variable, which is the last root shape that
/// did not lower.
///
/// Whether such a root can be written through is not known until it is looked
/// up, and Rhai decides at the same moment and the same way: `search_namespace`
/// hands back a `Target`, and a scope entry becomes a reference where anything
/// else becomes a read-only value (`eval/expr.rs:120-155`). One case per arm of
/// that, because each fails differently.
#[test]
#[cfg(not(any(feature = "no_index", feature = "no_object")))]
fn a_chain_can_be_rooted_at_a_caller_variable() {
    let array = || vec![lit(1)];

    // A writable entry: read, mutate through a method, and assign through.
    agree(
        "host[0]",
        |s| {
            s.push("host", array());
        },
        true,
    );
    agree(
        "host.push(2); host",
        |s| {
            s.push("host", array());
        },
        true,
    );
    agree(
        "host[0] = 9; host",
        |s| {
            s.push("host", array());
        },
        true,
    );
    agree(
        "host.level",
        |s| {
            s.push("host", corpus::Widget::default());
        },
        true,
    );
    agree(
        "host.level = 3; host.level",
        |s| {
            s.push("host", corpus::Widget::default());
        },
        true,
    );

    // A constant is not a place. Rhai refuses the assignment outright and
    // refuses a mutating method too, because it never hands out a reference to
    // one and a non-pure native will not take a read-only first argument
    // (`func/call.rs:405`).
    agree(
        "host[0] = 9; host",
        |s| {
            s.push_constant("host", array());
        },
        true,
    );
    agree(
        "host.push(2); host",
        |s| {
            s.push_constant("host", array());
        },
        true,
    );
    agree(
        "host[0]",
        |s| {
            s.push_constant("host", array());
        },
        true,
    );

    // A shared entry walks through its cell's guard, so the mutation lands
    // where every holder of the cell can see it. The closure is made in a
    // block so the compared scope does not end up holding a pointer, which the
    // two sides render differently on purpose.
    #[cfg(not(feature = "no_function"))]
    agree(
        "{ let keep = || host.len(); } host.push(2); host",
        |s| {
            s.push("host", array());
        },
        true,
    );

    // No entry at all, reported against the variable rather than the chain.
    agree("nowhere[0]", |_| {}, true);
    agree("nowhere.push(1)", |_| {}, true);
}

/// The other two things a name can resolve to, neither of which is a place.
#[test]
#[cfg(not(any(feature = "no_index", feature = "no_object")))]
fn a_chain_rooted_at_a_resolved_name_cannot_be_written_through() {
    let mut engine = corpus::engine();
    engine.on_var(|name, _, _| {
        Ok(match name {
            "injected" => Some(Dynamic::from(vec![lit(7)])),
            _ => None,
        })
    });

    let mut module = rhai::Module::new();
    module.set_var("published", vec![lit(5)]);
    engine.register_global_module(module.into());

    for source in [
        // A resolver's answer is read-only, so both the write and the mutating
        // method are refused.
        "injected[0]",
        "injected[0] = 9; injected",
        "injected.push(2); injected",
        // A module's constant is not, so both go into a copy and are discarded.
        // The two constants are not the same constant, which is the thing worth
        // pinning here (`eval/expr.rs:151` against `:122`).
        "published[0]",
        "published[0] = 9",
        "published.push(2)",
    ] {
        agree_with(&engine, source, |_| {}, true);
    }
}

/// A closure can capture a variable the caller supplied, and capturing it means
/// binding the cell rather than a copy of what is in it.
///
/// Both halves of that were wrong. Sharing found the entry by walking
/// `Scope::iter_raw`, which runs from the top down, and used the position as if
/// it counted from the bottom — so with more than one caller entry it shared
/// the wrong variable outright. And the read that binds the capture went
/// through the flattening one, so even the right variable was captured by
/// value: a write afterwards was invisible to the closure.
#[test]
#[cfg(not(any(feature = "no_function", feature = "no_object", feature = "no_closure")))]
fn a_closure_can_capture_a_caller_variable() {
    let seed = |scope: &mut Scope| {
        // Two of them, and the interesting one is not last: the index bug is
        // invisible with a single entry.
        scope.push("first", vec![lit(7)]);
        scope.push("second", vec![lit(1)]);
    };

    // The write happens after the closure is made, so a captured copy answers
    // with the old length.
    agree("let n = 0; { let f = || first.len(); first.push(9); n = f.call(); } n", seed, true);
    agree("let n = 0; { let f = || second.len(); second.push(9); n = f.call(); } n", seed, true);
    // And the capture is what shares it, which `is_shared` can see.
    agree("{ let f = || first.len(); } is_shared(first)", seed, true);
    agree("{ let f = || first.len(); } is_shared(second)", seed, true);
}

/// A local of the same name hides the caller's and must not write through to
/// it — the caller's entry has to come back untouched.
#[test]
fn a_local_shadows_the_caller_without_disturbing_it() {
    agree(
        "let brightness = 1; brightness += 1; brightness",
        |s| {
            s.push("brightness", 100 as INT);
        },
        true,
    );
    // And the other order: read before the local exists, so the same name is
    // two different variables in one script.
    #[cfg(not(feature = "no_index"))]
    agree(
        "let first = brightness; let brightness = 1; [first, brightness]",
        |s| {
            s.push("brightness", 100 as INT);
        },
        true,
    );
}

/// A `return` leaves every block it is inside, so what they declared must not
/// stay behind in the caller's scope. What the script declared before it does.
#[test]
fn a_return_inside_a_block_drops_what_the_block_declared() {
    for source in [
        "let a = 1; if a == 1 { let b = 2; return b; } a",
        "let a = 1; { let b = 2; { let c = 3; if c == 3 { return a + b + c; } } }",
        "let a = 1; for i in 0..3 { let b = i; if i == 1 { return b; } }",
        "let a = 1; for (i, n) in 5..8 { if n == 1 { return i; } }",
        "let a = 1; while a < 9 { let b = a; a += 1; if b == 3 { return; } }",
        "let a = 1; try { throw 42; } catch (err) { return err; }",
        "let a = 1; let b = { let c = 2; return c; };",
        "let a = 1; const X = { let a = 2; return a; }; a",
        "let a = 1; switch a { 1 => { let b = 2; return b; } _ => 0 }",
        "let a = 1; let b = 2; return a + b; let c = 3;",
    ] {
        agree(source, |_| {}, true);
        agree(
            source,
            |s| {
                s.push("a", 100 as INT).push("c", 200 as INT);
            },
            true,
        );
    }
}

#[test]
fn a_caller_constant_cannot_be_assigned_to() {
    let constant = |s: &mut Scope| {
        s.push_constant("mode", lit(1));
    };

    agree("mode = 2; mode", constant, true);
    agree("mode += 1; mode", constant, true);
    // Reading one is fine, which is the half that must keep working.
    agree("mode + 1", constant, true);
}

#[test]
fn a_name_that_is_nowhere_is_reported_the_same_way() {
    agree("nope + 1", |_| {}, true);
    agree("nope = 1", |_| {}, true);
    agree("nope += 1", |_| {}, true);
}

/// The last of the three places Rhai looks: a constant a host published on a
/// module rather than in the scope.
#[test]
fn a_global_module_constant_resolves() {
    let mut engine = corpus::engine();
    let mut module = Module::new();
    module.set_var("CHANNELS", 512 as INT);
    engine.register_global_module(module.into());

    let ast = engine.compile("CHANNELS / 2").expect("must compile");
    let program = Compiler::new().compile(&ast);
    assert_eq!(program.residual_count(), 0);

    let value = Vm::new(&engine).eval_with_scope(&mut Scope::new(), &program).expect("a module constant must resolve");
    assert_eq!(value.as_int().unwrap(), 256);

    // And writing to one is refused, because it is a value and not a place.
    let ast = engine.compile("CHANNELS = 1").expect("must compile");
    let program = Compiler::new().compile(&ast);
    let err = Vm::new(&engine).eval_with_scope(&mut Scope::new(), &program).expect_err("a module constant is not assignable");
    assert!(matches!(*err, rhai::EvalAltResult::ErrorAssignmentToConstant(..)), "got {err:?}",);
}

/// A top-level `const` is available to a locally-defined function only through
/// the `global` module; a block-local constant is not.
#[test]
#[cfg(not(any(feature = "no_function", feature = "no_module")))]
fn a_script_function_reads_global_constants() {
    agree("const ANSWER = 42; fn answer() { global::ANSWER } answer()", |_| {}, true);
    agree("fn answer() { global::ANSWER } { const ANSWER = 42; answer() }", |_| {}, true);
}

#[test]
#[cfg(not(feature = "no_module"))]
fn qualified_variable_assignments_match_the_walker() {
    let mut engine = corpus::engine();
    let mut module = Module::new();
    module.set_var("VALUE", 42 as INT);
    engine.register_static_module("m", module.into());

    for source in [
        "m::VALUE = 1",
        "m::VALUE += 1",
        "m::MISSING = 1",
        "missing::VALUE = 1",
        "m::VALUE = missing_rhs",
        "m::MISSING = missing_rhs",
        "m::missing::VALUE = 1",
        "m :: VALUE = 1",
        "m::VALUE = { side += 1; 42 }",
    ] {
        let ast = engine.compile(source).expect("must compile");
        let program = Compiler::new().compile(&ast);
        assert_eq!(program.residual_count(), 0, "{source}");

        let mut walked = Scope::new();
        walked.push("side", 0 as INT);
        let mut global = Vm::new(&engine).into_global_state();
        let expected = Module::eval_ast_as_new_raw(&engine, &mut walked, &mut global, &ast).unwrap_err();
        let mut run = Scope::new();
        run.push("side", 0 as INT);
        let actual = Vm::new(&engine).eval_with_scope(&mut run, &program).unwrap_err();
        assert_eq!(format!("{actual:?}"), format!("{expected:?}"), "{source}");
        assert_eq!(run.get_value::<INT>("side"), walked.get_value::<INT>("side"), "{source}");

        let artifact = program.write().expect("must serialize");
        let loaded = Program::read(&artifact).expect("must deserialize");
        let mut run = Scope::new();
        run.push("side", 0 as INT);
        let actual = Vm::new(&engine).eval_with_scope(&mut run, &loaded).unwrap_err();
        assert_eq!(format!("{actual:?}"), format!("{expected:?}"), "{source} after round-trip");
        assert_eq!(run.get_value::<INT>("side"), walked.get_value::<INT>("side"), "{source} after round-trip");
    }
}

#[test]
#[cfg(not(any(feature = "no_module", feature = "no_function")))]
fn assigning_to_global_constants_in_functions_matches_the_walker() {
    let engine = corpus::engine();
    for source in ["const LOCK = 60; fn tick() { global::LOCK = 0; } tick()", "const LOCK = 60; fn tick() { global::LOCK += 1; } tick()", "fn tick() { global::MISSING = 0; } tick()"] {
        let ast = engine.compile(source).expect("must compile");
        let program = Compiler::new().compile(&ast);
        assert_eq!(program.residual_count(), 0, "{source}");
        let expected = Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap_err();
        let actual = Vm::new(&engine).eval_with_scope(&mut Scope::new(), &program).unwrap_err();
        assert_eq!(format!("{actual:?}"), format!("{expected:?}"), "{source}");
    }
}

#[test]
#[cfg(not(any(feature = "no_module", feature = "no_closure")))]
fn qualified_shared_variable_assignments_match_the_walker() {
    for (source, read_only) in [("m::VALUE = 7", false), ("m::VALUE += 7", false), ("m::VALUE += \"bad\"", false), ("m::VALUE = 7", true)] {
        let setup = || {
            let mut engine = corpus::engine();
            let value = Dynamic::from_int(42);
            let value = if read_only { value.into_read_only() } else { value }.into_shared();
            let mut module = Module::new();
            module.set_var("VALUE", value.clone());
            engine.register_static_module("m", module.into());
            (engine, value)
        };
        let (engine, walked_value) = setup();
        let ast = engine.compile(source).expect("must compile");
        let expected = Module::eval_ast_as_new(Scope::new(), &ast, &engine).map(|_| ()).map_err(|err| format!("{err:?}"));
        let (engine, run_value) = setup();
        let program = Compiler::new().compile(&ast);
        assert_eq!(program.residual_count(), 0, "{source}");
        let actual = Vm::new(&engine).eval_with_scope(&mut Scope::new(), &program).map(|_| ()).map_err(|err| format!("{err:?}"));
        assert_eq!(actual, expected, "{source}, read-only: {read_only}");
        assert_eq!(run_value.as_int(), walked_value.as_int(), "{source}, read-only: {read_only}");

        let artifact = program.write().expect("must serialize");
        let loaded = Program::read(&artifact).expect("must deserialize");
        let (engine, loaded_value) = setup();
        let actual = Vm::new(&engine).eval_with_scope(&mut Scope::new(), &loaded).map(|_| ()).map_err(|err| format!("{err:?}"));
        assert_eq!(actual, expected, "{source} after round-trip, read-only: {read_only}");
        assert_eq!(loaded_value.as_int(), walked_value.as_int(), "{source} after round-trip, read-only: {read_only}");
    }
}

#[test]
#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_module"))]
#[cfg(not(feature = "no_object"))]
fn qualified_constants_stored_in_map_properties_become_writable() {
    for source in [
        "const LOCK = 60; fn tick(state) { state.lock = global::LOCK; state.lock -= 1; state.lock } tick(#{})",
        "const LOCK = 60; fn tick() { this.a = #{ x: global::LOCK }; this.a.x -= 1; this.a.x } let m = #{}; m.tick()",
        "const LOCK = 60; fn tick() { this.a = #{ fixed: 1, x: global::LOCK }; this.a.x -= 1; this.a.x } let m = #{}; m.tick()",
        "const LOCK = 60; fn tick() { this.a = #{ outer: #{ x: global::LOCK }, empty: #{} }; this.a.outer.x -= 1; this.a.outer.x } let m = #{}; m.tick()",
        "const LOCK = 60; fn tick(state) { state.lock = global::LOCK; state.lock = 0; state.lock } tick(#{})",
    ] {
        agree(source, |_| {}, true);
    }
}

#[test]
#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_module"))]
#[cfg(not(feature = "no_index"))]
fn qualified_constants_stored_in_array_slots_become_writable() {
    agree("const LOCK = 60; fn tick(state) { state[0] = global::LOCK; state[0] -= 1; state[0] } tick([0])", |_| {}, true);
}

#[test]
#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_module"))]
#[cfg(not(feature = "no_object"))]
fn imported_constants_stored_in_map_properties_become_writable() {
    let mut engine = corpus::engine();
    let mut module = Module::new();
    module.set_var("LOCK", 60 as INT);
    engine.register_static_module("config", module.into());

    agree_with(&engine, "fn tick(state) { state.lock = config::LOCK; state.lock -= 1; state.lock } tick(#{})", |_| {}, true);
}

// The module the `import` resolves to is itself a script function.
#[test]
#[cfg(not(feature = "no_module"))]
#[cfg(not(feature = "no_function"))]
fn an_import_keeps_the_walkers_answer() {
    let mut engine = corpus::engine();

    let mut resolver = rhai::module_resolvers::StaticModuleResolver::new();
    let module_ast = engine.compile("fn double(x) { x * 2 } export const LIMIT = 99;").expect("the module source must parse");
    let module = Module::eval_ast_as_new(Scope::new(), &module_ast, &engine).expect("the module must build");
    resolver.insert("kit", module);
    engine.set_module_resolver(resolver);

    // An `import` in the body with namespaced calls is natively lowered into
    // Grain VM bytecode, so agree_with verifies it produces the same answer
    // as the walker and is fully writable.
    for source in [
        r#"import "kit" as k; k::double(21)"#,
        r#"import "kit" as k; k::LIMIT"#,
        r#"let r = 0; { import "kit" as k; r = k::double(4); } r"#,
        r#"import "kit" as k; let t = 0; for i in 0..3 { t += k::double(i); } t"#,
    ] {
        agree_with(&engine, source, |_| {}, true);
    }

    // In a function body `import` with namespaced call is also natively lowered
    // into Grain VM bytecode.
    agree_with(&engine, r#"fn via_kit() { import "kit" as k; k::double(3) } via_kit()"#, |_| {}, true);
}

/// `eval` costs the body its lowering, and must.
///
/// It runs against the caller's scope and can declare into it, and the AST
/// does not say so. The slot model resolves indices against the scope shape it
/// can see, so a read after one looks in the wrong place —
/// `eval("let x = 40"); x + 2` found no `x` where the walker found 40.
///
/// Written as a divergence rather than a missing feature, which is what makes
/// it worth a test: it used to become an ordinary fragment and answer wrongly.
#[test]
fn eval_keeps_the_walkers_answer() {
    let engine = corpus::engine();

    for source in [
        // The case that diverged: what `eval` declares outlives it.
        r#"eval("let x = 40"); x + 2"#,
        r#"let x = 1; eval("x = 99"); x"#,
        r#"eval("1 + 1")"#,
        r#"eval("let y = 7; y * 3")"#,
        // What was declared before an error stays in the scope.
        r#"let x = 1; eval("nope()")"#,
    ] {
        agree_with(&engine, source, |_| {}, false);
    }
}

/// Destructuring is not lowered yet, so the walker runs whatever holds one: a
/// function, or else the whole top level.
#[test]
#[cfg(not(feature = "no_index"))]
fn destructuring_keeps_the_walkers_answer() {
    let engine = corpus::engine();

    for source in [
        "let x = 1; let [a, _, c] = [x, 2, 3]; a = 40; a + c",
        "const [a, ...r] = [1, 2, 3]; r[0] * 10 + a",
        "let a = 1; { let [a, b] = [2, 3]; a += b; } a",
        "let s = 0; for p in [[1, 2], [3, 4]] { let [x, y] = p; s += x * y; } s",
        "let x = if true { let [a, b] = [40, 2]; a + b } else { 0 }; x",
        #[cfg(not(feature = "no_object"))]
        "let #{x, p?: #{q}, ...r} = #{x: 1, y: 2}; [x, q, r.y]",
        #[cfg(all(not(feature = "no_closure"), not(feature = "no_object")))]
        "let [a, b] = [1, 2]; let f = || { a += b; }; f.call(); f.call(); a",
        #[cfg(all(not(feature = "no_module"), not(feature = "no_function")))]
        "const [K, L] = [40, 2]; fn f() { global::K + global::L } f()",
        #[cfg(not(feature = "no_module"))]
        "let a = 0; export let [a, [b]] = [1, [2]]; a * 10 + b",
        // A mismatch declares nothing, and leaves `x` in the scope.
        "let x = 1; let [a, [b]] = [1, [2, 3]];",
        "let r = 0; try { let [a, b] = [1]; r = a; } catch { r = 42; } r",
    ] {
        agree_with(&engine, source, |_| {}, false);
    }

    // Only the function that destructures is left to the walker.
    #[cfg(not(feature = "no_function"))]
    {
        let source = "fn sub(p) { let [x, y] = p; x - y } fn add(x, y) { x + y } add(sub([44, 4]), 2)";
        let ast = engine.compile(source).expect("must compile");
        assert_eq!(Compiler::new().compile(&ast).num_functions(), 1);
        agree_with(&engine, source, |_| {}, true);
    }
}

/// The first of the three, and the one a VM would most plausibly skip: a
/// resolver the host registered through `Engine::on_var` sees the name before
/// the scope does.
#[test]
fn a_variable_resolver_is_consulted_first() {
    let mut engine = corpus::engine();
    engine.on_var(|name, _, _| {
        Ok(match name {
            "injected" => Some(lit(99)),
            // Declining must fall through to the scope rather than fail.
            _ => None,
        })
    });

    let compile = |engine: &Engine, source: &str| {
        let ast = engine.compile(source).expect("must compile");
        let program = Compiler::new().compile(&ast);
        assert_eq!(program.residual_count(), 0, "{source:?} must not fragment");
        program
    };

    let mut scope = Scope::new();
    scope.push("ordinary", 5 as INT);

    let program = compile(&engine, "injected + ordinary");
    let value = Vm::new(&engine).eval_with_scope(&mut scope.clone(), &program).expect("both must resolve");
    assert_eq!(value.as_int().unwrap(), 104);

    // A resolver hands back a value rather than a place, so it is read-only.
    let program = compile(&engine, "injected = 1");
    let err = Vm::new(&engine).eval_with_scope(&mut scope.clone(), &program).expect_err("a resolved variable is not assignable");
    assert!(matches!(*err, rhai::EvalAltResult::ErrorAssignmentToConstant(..)), "got {err:?}",);

    // And the walker agrees about all of it.
    let ast = engine.compile("injected + ordinary").expect("must compile");
    let expected = engine.eval_ast_with_scope::<Dynamic>(&mut scope.clone(), &ast).expect("the walker must agree");
    assert_eq!(expected.as_int().unwrap(), 104);
}

/// A resolver that pushes onto the scope invalidates every parse-time index,
/// and Rhai stops trusting them from that point. Nothing this compiler emits
/// depends on those, but a fragment's does — so the flag still has to be set.
#[test]
fn a_resolver_that_grows_the_scope_forces_a_search() {
    let mut engine = corpus::engine();
    engine.on_var(|name, _, mut context| {
        if name == "grow" {
            context.scope_mut().push("added", 1 as INT);
            return Ok(Some(lit(1)));
        }
        Ok(None)
    });

    let ast = engine.compile("let a = 10; grow + a").expect("must compile");
    let program = Compiler::new().compile(&ast);
    assert_eq!(program.residual_count(), 0);

    let mut scope = Scope::new();
    let value = Vm::new(&engine).eval_with_scope(&mut scope, &program).expect("must run");

    let mut walked = Scope::new();
    let expected = engine.eval_ast_with_scope::<Dynamic>(&mut walked, &ast).expect("the walker must run it too");

    assert_eq!(format!("{value:?}"), format!("{expected:?}"));
}

/// The receiver a resolver answered is not the scope entry of the same name.
///
/// This is the case the by-reference rewrite is most easily got wrong on: the
/// resolver is consulted first and hands back a *value*, so `push(shadowed, 2)`
/// mutates a temporary and the caller's entry is left alone — even though there
/// is an entry of that name sitting right there to take a reference to.
///
/// The VM tells them apart by the value already on the stack being read-only,
/// which is how `load_named` marks a resolver's answer. The alternative would
/// be running the resolver a second time, and a host can see that.
#[test]
#[cfg(not(feature = "no_index"))]
fn a_resolved_receiver_is_not_the_scope_entry_it_shadows() {
    let mut engine = corpus::engine();
    engine.on_var(|name, _, _| {
        Ok(match name {
            "shadowed" => Some(Dynamic::from(vec![lit(9)])),
            _ => None,
        })
    });

    let source = "push(shadowed, 2); shadowed";
    let ast = engine.compile(source).expect("must compile");
    let program = Compiler::new().compile(&ast);
    assert_eq!(program.residual_count(), 0, "the call must lower");

    let start = |scope: &mut Scope| {
        scope.push("shadowed", vec![lit(1)]);
    };

    let mut walked = Scope::new();
    start(&mut walked);
    let walker = engine.eval_ast_with_scope::<Dynamic>(&mut walked, &ast);

    let mut run = Scope::new();
    start(&mut run);
    let ours = Vm::new(&engine).eval_with_scope(&mut run, &program);

    // Read-only all the way through, so Rhai refuses the call outright rather
    // than mutating a copy — which is a sharper thing to agree on.
    assert!(matches!(walker.as_ref().unwrap_err().as_ref(), rhai::EvalAltResult::ErrorNonPureMethodCallOnConstant(..),), "got {walker:?}",);
    assert_eq!(capture(&run, ours), capture(&walked, walker));
    assert_eq!(format!("{:?}", run.get_value::<Dynamic>("shadowed").unwrap()), "[1]", "the entry the resolver shadowed must come back untouched",);
}

#[test]
#[cfg(not(feature = "no_function"))]
fn a_closure_pointer_is_the_same_from_the_vm() {
    let engine = corpus::engine();
    let source = "let n = 1; let f = |x| x + n; f";

    let ast = engine.compile(source).expect("must compile");
    let program = Compiler::new().compile(&ast);
    assert_eq!(program.residual_count(), 0, "the closure must lower");

    let ours = Vm::new(&engine).eval_with_scope(&mut Scope::new(), &program).expect("must run");
    let walker = engine.eval_ast_with_scope::<Dynamic>(&mut Scope::new(), &ast).expect("must run under Rhai too");

    let (ours, walker) = (format!("{ours:?}"), format!("{walker:?}"));
    assert_eq!(ours, walker);
}

/// Calling a compiled function from outside, which is what a native wrapper
/// will do once compiled chunks are registered for callbacks.
#[test]
#[cfg(not(feature = "no_function"))]
#[cfg(feature = "internals")]
fn a_compiled_function_can_be_called_by_name() {
    use smallvec::smallvec;

    let engine = corpus::engine();
    let ast = engine.compile("fn add(a, b) { a + b } fn boom() { throw 7; } 0").expect("must compile");
    let program = Compiler::new().compile(&ast);

    let mut vm = Vm::new(&engine);
    let value = vm.call_function(&program, "add", smallvec![lit(2), lit(3)], 0, rhai::Position::NONE).expect("must call");
    assert_eq!(value.as_int().unwrap(), 5);

    // Wrong arity is a miss, not a crash — the table is keyed on both.
    let err = vm
        .call_function(&program, "add", smallvec![lit(1)], 0, rhai::Position::NONE)
        .expect_err("one argument is a different function");
    assert!(matches!(*err, rhai::EvalAltResult::ErrorFunctionNotFound(..)));

    // And what the function raises comes back, wrapped as Rhai wraps it.
    let err = vm.call_function(&program, "boom", smallvec![], 0, rhai::Position::NONE).expect_err("must propagate");
    assert!(matches!(*err, rhai::EvalAltResult::ErrorInFunctionCall(..)), "got {err:?}",);

    // The operand stack is where it started, so a caller can keep using it.
    let value = vm.call_function(&program, "add", smallvec![lit(10), lit(1)], 0, rhai::Position::NONE).expect("must call again");
    assert_eq!(value.as_int().unwrap(), 11);
}

/// The same call through the API a host actually reaches for, which mirrors
/// [`Engine::call_fn`].
///
/// The differences from `call_function` are the ones Rhai's own `call_fn` has:
/// arguments as a tuple rather than a `Vec<Dynamic>`, a typed result, and the
/// program's body run first — which is what sets up anything the call needs.
#[test]
#[cfg(not(feature = "no_function"))]
fn call_fn_mirrors_the_engines() {
    let engine = corpus::engine();
    let ast = engine.compile("fn add(a, b) { a + b } let marker = 10; 0").expect("must compile");
    let program = Compiler::new().compile(&ast);

    let mut vm = Vm::new(&engine);
    let mut scope = Scope::new();

    let sum: INT = vm.call_fn(&mut scope, &program, "add", (2 as INT, 3 as INT)).expect("must call");
    assert_eq!(sum, 5);
    // `eval_ast` ran the body, and `rewind_scope` took back what it declared.
    // Both default to on, as they do in Rhai.
    assert_eq!(scope.len(), 0, "the default rewinds what the body declared");

    let keep = rhai::CallFnOptions::new().rewind_scope(false);
    let sum: INT = vm.call_fn_with_options(keep, &mut scope, &program, "add", (4 as INT, 5 as INT)).expect("must call");
    assert_eq!(sum, 9);
    assert_eq!(scope.len(), 1, "`marker` outlives the call now");
    assert_eq!(scope.get_value::<INT>("marker").unwrap(), 10);

    // Skipping the body is what a caller does when the function needs nothing
    // from it — the common case, and the one that costs nothing.
    let mut fresh = Scope::new();
    let skip = rhai::CallFnOptions::new().eval_ast(false);
    let sum: INT = vm.call_fn_with_options(skip, &mut fresh, &program, "add", (1 as INT, 1 as INT)).expect("must call");
    assert_eq!(sum, 2);
    assert_eq!(fresh.len(), 0, "the body never ran, so it declared nothing");

    // A result that is not the type asked for is an error, not a panic.
    let err = vm.call_fn::<String>(&mut scope, &program, "add", (1 as INT, 2 as INT)).expect_err("an INT is not a String");
    assert!(matches!(*err, rhai::EvalAltResult::ErrorMismatchOutputType(..)), "got {err:?}",);

    // And a missing name still misses.
    let err = vm.call_fn::<INT>(&mut scope, &program, "nope", (1 as INT,)).expect_err("no such function");
    assert!(matches!(*err, rhai::EvalAltResult::ErrorFunctionNotFound(..)), "got {err:?}",);
}

/// The flag a host uses to decide whether a program has to be owned.
///
/// Registering compiled functions so a native can call one back requires a
/// `'static` wrapper, which means owning the program and giving up the
/// borrowed-from-the-artifact loading. Nobody should have to read a script to
/// find out whether that is needed — and the answer must be the same for a
/// compiled program and for the same program read back, or one of the two
/// paths quietly loses its callbacks.
#[test]
#[cfg(not(any(feature = "no_function", feature = "no_object")))]
fn the_compiler_says_whether_a_program_makes_function_pointers() {
    let engine = corpus::engine();

    for (source, expected) in [
        ("let a = 1; a + 2", false),
        ("fn f(x) { x } f(1)", false),
        ("let s = 0; for i in 0..3 { s += i; } s", false),
        // Every shape that produces one.
        ("let n = \"ab\" + \"s\"; Fn(n)", true),
        ("let n = 1; let f = |x| x + n; f.call(2)", true),
        ("fn t(x) { x } let f = Fn(\"t\"); f.call(1)", true),
        ("fn a(x, y) { x } let n = \"a\"; Fn(n).curry(1)", true),
    ] {
        let ast = engine.compile(source).expect("must compile");
        let program = Compiler::new().compile(&ast);
        assert_eq!(program.makes_fn_pointers(), expected, "for {source:?}",);

        // Read off the code, so an artifact answers the same.
        if let Ok(bytes) = program.write() {
            let reloaded = rhai::grain::Program::read(&bytes).expect("must load");
            assert_eq!(reloaded.makes_fn_pointers(), expected, "after a round trip, for {source:?}",);
        }
    }
}

/// The whole reason for the opcode: these now cross a wire.
#[test]
fn a_program_reading_caller_state_can_be_written() {
    let engine = corpus::engine();
    let source = "let out = brightness; if mode == \"chase\" { out += 10 } out";

    let ast = engine.compile(source).expect("must compile");
    let program = Compiler::new().compile(&ast);
    let bytes = program.write().expect("must be writable");

    let reloaded = rhai::grain::Program::read(&bytes).expect("must load");

    let mut scope = Scope::new();
    scope.push("brightness", 5 as INT);
    scope.push("mode", "chase".to_string());
    let value = Vm::new(&engine).eval_with_scope(&mut scope, &reloaded).expect("must run");

    assert_eq!(value.as_int().unwrap(), 15);
}

#[test]
fn declarations_honour_the_runtime_definition_filter() {
    let mut engine = corpus::engine();
    let source = "let accepted = 1; const blocked = accepted + 1";
    let ast = engine.compile(source).expect("must compile before filtering");
    let program = Compiler::new().compile(&ast);

    assert_eq!(program.residual_count(), 0, "{source:?} must be fully lowered");

    let definitions = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = definitions.clone();
    engine.on_def_var(move |is_runtime, info, _| {
        seen.lock().unwrap().push((is_runtime, info.name().to_string(), info.is_const(), info.will_shadow_other_variables()));
        Ok(info.name() != "blocked")
    });

    let mut scope = Scope::new();
    let err = Vm::new(&engine).eval_with_scope(&mut scope, &program).expect_err("the filter must reject the compiled declaration");

    assert!(matches!(*err, EvalAltResult::ErrorForbiddenVariable(ref name, _) if name == "blocked"), "got {err:?}");
    assert_eq!(*definitions.lock().unwrap(), vec![(true, "accepted".to_string(), false, false), (true, "blocked".to_string(), true, false),],);
    assert_eq!(scope.get_value::<INT>("accepted"), Some(1));
    assert!(!scope.contains("blocked"), "a denied declaration must not alter the scope");
}

#[test]
fn definition_filter_sees_shadowing_in_compiled_declarations() {
    let mut engine = corpus::engine();
    let source = "let value = 1";
    let ast = engine.compile(source).expect("must compile before filtering");
    let program = Compiler::new().compile(&ast);

    assert_eq!(program.residual_count(), 0, "{source:?} must be fully lowered");

    engine.on_def_var(|is_runtime, info, _| {
        assert!(is_runtime, "the VM must invoke the runtime filter");
        Ok(!info.will_shadow_other_variables())
    });

    let mut scope = Scope::new();
    scope.push("value", 0 as INT);
    let err = Vm::new(&engine).eval_with_scope(&mut scope, &program).expect_err("the filter must reject the shadowing declaration");

    assert!(matches!(*err, EvalAltResult::ErrorForbiddenVariable(ref name, _) if name == "value"), "got {err:?}");
    assert_eq!(scope.get_value::<INT>("value"), Some(0));
}
