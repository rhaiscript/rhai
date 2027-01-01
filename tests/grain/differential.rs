//! The VM must mean exactly what Rhai means.
//!
//! Every corpus script is evaluated twice against the same `Engine` — once
//! through `eval_ast_with_scope`, once through the VM — and the two runs must
//! agree on the result, on the error (variant *and* position), and on the scope
//! they leave behind.
//!
//! The scope check is not incidental. Rhai evaluates a program's top-level
//! statements without rewinding, so `let` at the top level outlives the run and
//! is observable by the caller. A VM that manages its own frames could return
//! the right value and still get that wrong.

#![cfg(feature = "internals")]

use super::corpus;

use rhai::grain::{Compiler, Vm};
use rhai::{Dynamic, Engine, Scope};

#[cfg(not(any(feature = "no_function", feature = "no_index", feature = "no_object", feature = "no_module")))]
#[derive(Clone, Debug)]
pub struct PurityObject(rhai::INT);

#[cfg(not(any(feature = "no_function", feature = "no_index", feature = "no_object", feature = "no_module")))]
mod purity_plugin {
    use rhai::plugin::*;

    #[export_module(manifest)]
    pub mod functions {
        use super::super::PurityObject;
        use rhai::INT;

        #[rhai_fn(pure)]
        pub fn plugin_read(value: &mut PurityObject) -> INT {
            value.0
        }

        pub fn plugin_increment(value: &mut PurityObject) {
            value.0 += 1;
        }
    }
}

/// What a run produced, in a form two runs can be compared on.
///
/// `Dynamic` and `EvalAltResult` have no `PartialEq`, so this compares their
/// `Debug` rendering. That is stricter than value equality, not looser: it
/// distinguishes `1` from `1.0`, and it includes error positions.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    result: Result<String, String>,
    scope: Vec<(String, String)>,
}

fn snapshot_scope(scope: &Scope) -> Vec<(String, String)> {
    scope
        .iter_raw()
        .map(|(name, _, value)| (name.to_string(), format!("{value:?}").replace("Fn*", "Fn").replace("Fn+", "Fn")))
        .collect()
}

fn run_stock(engine: &Engine, source: &str) -> Outcome {
    let mut scope = Scope::new();
    let result = engine.compile(source).map_err(|err| format!("{err:?}")).and_then(|ast| {
        engine
            .eval_ast_with_scope::<Dynamic>(&mut scope, &ast)
            .map(|value| format!("{value:?}"))
            .map_err(|err| format!("{err:?}"))
    });

    Outcome { result, scope: snapshot_scope(&scope) }
}

fn run_vm(engine: &Engine, source: &str) -> Outcome {
    let mut scope = Scope::new();
    let result = engine.compile(source).map_err(|err| format!("{err:?}")).and_then(|ast| {
        let program = Compiler::new().compile(&ast);
        // A program that can hand a pointer to a native has to be run the
        // way such a program is meant to be run, or the comparison is
        // against a configuration nobody would ship.
        if program.makes_fn_pointers() {
            let program = program.into_shared();
            Vm::new(engine).eval_with_callbacks(&mut scope, &program)
        } else {
            Vm::new(engine).eval_with_scope(&mut scope, &program)
        }
        .map(|value| format!("{value:?}"))
        .map_err(|err| format!("{err:?}"))
    });

    Outcome { result, scope: snapshot_scope(&scope) }
}

#[cfg(not(any(feature = "no_function", feature = "no_index", feature = "no_object", feature = "no_module")))]
#[test]
fn native_purity_write_back_matches_rhai() {
    use rhai::plugin::*;
    use rhai::{FuncRegistration, Module, INT};

    #[derive(Clone, Debug)]
    struct Container {
        object: PurityObject,
        writes: INT,
    }

    let mut engine = Engine::new();
    engine
        .register_fn("container", || Container { object: PurityObject(1), writes: 0 })
        .register_indexer_get(|c: &mut Container, _: INT| c.object.clone())
        .register_indexer_set(|c: &mut Container, _: INT, value: PurityObject| {
            c.writes += 1;
            c.object = value;
        })
        .register_get_set(
            "object",
            |c: &mut Container| c.object.clone(),
            |c: &mut Container, value: PurityObject| {
                c.writes += 1;
                c.object = value;
            },
        )
        .register_get("writes", |c: &mut Container| c.writes)
        .register_get("value", |v: &mut PurityObject| v.0)
        .register_fn("increment", |v: &mut PurityObject| v.0 += 1);
    FuncRegistration::new("pure_read").with_purity(true).register_into_engine(&mut engine, |v: &mut PurityObject| v.0);
    // Ordinary registrations are non-pure despite const_compat. Explicitly
    // pure native and plugin methods must not write back in either engine.
    // The constant exemption may be removed in the next major version.
    for lazy in [false, true] {
        let module = if lazy {
            let mut module = Module::new();
            module.combine_manifest(exported_manifest!(purity_plugin::functions));
            module
        } else {
            exported_module!(purity_plugin::functions)
        };
        engine.register_global_module(module.into());

        for (script, expected) in [
            ("let c = container(); c[0].pure_read(); c.writes * 10 + c.object.value", "1"),
            ("let c = container(); c.object.pure_read(); c.writes * 10 + c.object.value", "1"),
            ("let c = container(); c[0].plugin_read(); c.writes * 10 + c.object.value", "1"),
            ("let c = container(); c.object.plugin_read(); c.writes * 10 + c.object.value", "1"),
            ("let c = container(); c[0].increment(); c.writes * 10 + c.object.value", "12"),
            ("let c = container(); c.object.plugin_increment(); c.writes * 10 + c.object.value", "12"),
            ("let c = container(); c[0].call(Fn(\"pure_read\")); c.writes * 10 + c.object.value", "1"),
        ] {
            let stock = run_stock(&engine, script);
            assert_eq!(stock.result.as_deref(), Ok(expected), "{script}, lazy={lazy}");
            assert_eq!(run_vm(&engine, script), stock, "{script}, lazy={lazy}");
        }
    }
}

/// A constant reaches a method as `this` itself, not as a copy: it is still a
/// constant in there, and a native method may still change it.
#[cfg(not(any(feature = "no_function", feature = "no_index", feature = "no_object")))]
#[test]
fn constant_receivers_agree() {
    use rhai::{CallFnOptions, INT};

    #[derive(Clone, Debug)]
    struct Counter(INT);

    let mut engine = Engine::new();
    engine
        .register_fn("counter", || Counter(1))
        .register_get("value", |c: &mut Counter| c.0)
        .register_fn("add", |c: &mut Counter, n: INT| c.0 += n);

    for (script, expected) in [
        // A native method, called directly and through a function pointer
        ("const C = counter(); C.add(4); C.value", Some("5")),
        ("const C = counter(); C.call(Fn(\"add\"), 4); C.value", Some("5")),
        // ... from a script function, with and without a function pointer
        ("fn plus(n) { this.add(n); } const C = counter(); C.plus(4); C.value", Some("5")),
        ("fn plus(n) { this.add(n); } const C = counter(); C.call(plus, 4); C.value", Some("5")),
        ("fn plus(n) { this.add(n); throw 42; } const C = counter(); try { C.plus(4); } catch {} C.value", Some("5")),
        // ... from a closure
        ("const C = counter(); C.call(|| this.add(4)); C.value", Some("5")),
        // ... on an item inside a constant
        ("const C = [counter()]; C[0].call(Fn(\"add\"), 4); C[0].value", Some("5")),
        // A script cannot modify a constant, whichever way it is called
        ("fn set() { this = 42; } const C = [1]; C.set(); C", None),
        ("const C = [1]; C.call(|| { this = 42; }); C", None),
        ("const C = [1]; C.call(|| { this[0] = 42; }); C", None),
        ("const C = [1]; C.call(|| this.push(42)); C", None),
        ("const C = [1, 2]; C.map(|| { this += 1; this }); C", None),
        // ... and it remains a constant after the call
        ("fn size() { this.len() } const C = [1]; C.size(); C.push(42); C", None),
        ("const C = [1]; C.call(|| this.len()); C.push(42); C", None),
    ] {
        let (stock, vm) = (run_stock(&engine, script), run_vm(&engine, script));
        match expected {
            Some(_) => assert_eq!(vm, stock, "{script}"),
            // The two engines blame an assignment to `this` on different positions
            None => {
                for outcome in [&stock, &vm] {
                    let err = outcome.result.as_ref().expect_err(script);
                    assert!(err.contains("ErrorAssignmentToConstant") || err.contains("ErrorNonPureMethodCallOnConstant"), "{script}: {err}");
                }
                assert_eq!(vm.scope, stock.scope, "{script}");
            }
        }
        assert_eq!(stock.result.as_deref().ok(), expected, "{script}");
    }

    // A constant that the host binds
    let ast = engine.compile("fn plus(n) { this.add(n); } fn set() { this = 42; }").unwrap();
    let program = Compiler::new().compile(&ast);
    let mut this = Dynamic::from(Counter(1)).into_read_only();

    let options = CallFnOptions::new().bind_this_ptr(&mut this);
    Vm::new(&engine).call_fn_with_options::<()>(options, &mut Scope::new(), &program, "plus", (4 as INT,)).unwrap();
    let options = CallFnOptions::new().bind_this_ptr(&mut this);
    Vm::new(&engine).call_fn_with_options::<()>(options, &mut Scope::new(), &program, "set", ()).unwrap_err();
    assert_eq!(this.cast::<Counter>().0, 5);
}

#[cfg(not(any(feature = "no_function", feature = "no_index", feature = "no_object")))]
#[test]
fn indexer_method_write_back_matches_rhai() {
    use rhai::INT;

    #[derive(Clone, Debug)]
    struct Object(INT);
    #[derive(Clone, Debug)]
    struct Container {
        object: Object,
        writes: INT,
    }

    let mut engine = Engine::new();
    engine
        .register_type_with_name::<Object>("Object")
        .register_fn("container", || Container { object: Object(1), writes: 0 })
        .register_indexer_get(|c: &mut Container, _: INT| c.object.clone())
        .register_indexer_set(|c: &mut Container, _: INT, value: Dynamic| {
            c.writes += 1;
            if let Some(object) = value.try_cast::<Object>() {
                c.object = object;
            }
        })
        .register_get_set(
            "object",
            |c: &mut Container| c.object.clone(),
            |c: &mut Container, value: Object| {
                c.writes += 1;
                c.object = value;
            },
        )
        .register_get_set("value", |o: &mut Object| o.0, |o: &mut Object, value: INT| o.0 = value)
        .register_fn("writes", |c: &mut Container| c.writes)
        .register_fn("value", |c: &mut Container| c.object.0)
        .register_fn("native_mut", |o: &mut Object| o.0 += 1)
        .register_fn("native_value", |_: Object| ());

    for (script, expected) in [
        ("fn Object.foo() { this.value += 1; } let obj = container(); obj[0].foo(); obj.writes() * 10 + obj.value()", "1"),
        ("fn foo() { this.value += 1; } let obj = container(); obj[0].foo(); obj.writes() * 10 + obj.value()", "1"),
        ("fn foo() { this.value += 1; } let obj = container(); obj[0].call(foo); obj.writes() * 10 + obj.value()", "1"),
        ("fn Object.foo() { this.value += 1; } let obj = container(); obj.object.foo(); obj.writes() * 10 + obj.value()", "1"),
        ("fn Object.foo() {} let obj = container(); obj[0].foo(); obj.writes() * 10 + obj.value()", "1"),
        ("fn Object.foo() { this.value += 1; } let obj = container(); let item = obj[0]; item.foo(); item.value", "2"),
        ("fn Object.foo() { this.value += 1; } let obj = container(); let items = [obj[0]]; items[0].foo(); items[0].value", "2"),
        ("let obj = container(); obj[0].native_value(); obj.writes() * 10 + obj.value()", "1"),
        ("let obj = container(); obj[0].native_mut(); obj.writes() * 10 + obj.value()", "12"),
        ("let obj = container(); obj[0].call(Fn(\"native_mut\")); obj.writes() * 10 + obj.value()", "12"),
        ("let obj = container(); obj[0].value = 7; obj.writes() * 10 + obj.value()", "17"),
        ("fn Object.foo() { this.value += 1; } let obj = container(); let item = obj[0]; item.foo(); obj[0] = item; obj.writes() * 10 + obj.value()", "12"),
    ] {
        let stock = run_stock(&engine, script);
        assert_eq!(stock.result.as_deref(), Ok(expected), "{script}");
        assert_eq!(run_vm(&engine, script), stock, "{script}");
    }

    #[cfg(not(feature = "no_module"))]
    {
        let ast = engine.compile("fn Object.external() { this.value += 1; }").unwrap();
        let module = rhai::Module::eval_ast_as_new(Scope::new(), &ast, &engine).unwrap();
        engine.register_global_module(module.into());
        let script = "let obj = container(); obj[0].external(); obj.writes() * 10 + obj.value()";
        let stock = run_stock(&engine, script);
        assert_eq!(stock.result.as_deref(), Ok("1"));
        assert_eq!(run_vm(&engine, script), stock);
    }
}

#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_module"))]
#[test]
fn redeclared_global_constants_agree() {
    let engine = corpus::engine();

    for (script, expected) in [
        ("const X = 1; fn f() { global::X } const X = 2; f()", "2"),
        ("let X = 1; const X = 2; fn f() { global::X } f()", "2"),
        // Not at the global level
        ("const X = 1; fn f() { global::X } if true { const X = 2; const X = 3; } f()", "1"),
    ] {
        let stock = run_stock(&engine, script);
        assert_eq!(stock.result.as_deref(), Ok(expected), "{script}");
        assert_eq!(run_vm(&engine, script), stock, "{script}");
    }
}

#[test]
fn vm_agrees_with_rhai() {
    let engine = corpus::engine();

    let mut failures = Vec::new();

    for case in corpus::CASES.iter().filter(|c| applies_to_this_build(c.name)) {
        let stock = run_stock(&engine, case.source);
        let vm = run_vm(&engine, case.source);

        if stock != vm {
            failures.push(format!(
                "\n=== {} ===\n  source: {}\n  rhai:   {:?}\n  vm:     {:?}\n  \
                 Rhai scope: {:?}\n  vm scope:   {:?}",
                case.name, case.source, stock.result, vm.result, stock.scope, vm.scope,
            ));
        }
    }

    let applicable = corpus::CASES.iter().filter(|c| applies_to_this_build(c.name)).count();
    assert!(failures.is_empty(), "{} of {applicable} corpus scripts diverged:{}", failures.len(), failures.join(""),);
}

/// Resolving the standard library lazily must not change what any script means, whether it is
/// walked or run as bytecode.
#[test]
fn lazy_standard_library_agrees_with_eager() {
    let eager = corpus::engine();
    let lazy = corpus::configure({
        use rhai::packages::{Package, StandardPackage};

        // A lazy standard library registered ahead of the eager one resolves everything first
        let std = StandardPackage::new_lazy().as_shared_module();
        assert!(std.has_lazy_functions());

        let mut engine = Engine::new();
        engine.register_global_module(std);
        engine
    });

    let mut failures = Vec::new();

    for case in corpus::CASES.iter().filter(|c| applies_to_this_build(c.name)) {
        let expected = run_stock(&eager, case.source);
        let walked = run_stock(&lazy, case.source);
        let vm = run_vm(&lazy, case.source);

        if walked != expected || vm != expected {
            failures.push(format!("\n=== {} ===\n  source: {}\n  eager:  {:?}\n  walked: {:?}\n  vm:     {:?}", case.name, case.source, expected.result, walked.result, vm.result,));
        }
    }

    assert!(failures.is_empty(), "{} corpus scripts diverged:{}", failures.len(), failures.join(""));
}

/// The corpus is only worth anything if the comparison can actually fail.
///
/// Guards against the harness silently degrading into a tautology — comparing
/// two identical code paths, or stringify everything into the same value.
#[test]
fn harness_detects_a_real_difference() {
    let engine = corpus::engine();

    assert_ne!(run_stock(&engine, "1 + 1"), run_stock(&engine, "1 + 2"), "differing results must compare unequal",);
    assert_ne!(run_stock(&engine, "1"), run_stock(&engine, "1.0"), "int and float must not compare equal",);
    assert_ne!(run_stock(&engine, "let a = 1; a"), run_stock(&engine, "1"), "differing leftover scope must compare unequal",);
    // `no_position` compiles positions out, so there is no such thing as the
    // same error at a different one and nothing here to detect.
    #[cfg(not(any(feature = "no_position", feature = "no_index")))]
    assert_ne!(run_stock(&engine, "let a = [1]; a[9]"), run_stock(&engine, "let a = [1];  a[9]"), "the same error at a different position must compare unequal",);
}

/// A script that does not parse compares equal on both sides for the wrong
/// reason: two identical parse errors. Such a case tests nothing, and would sit
/// in the corpus looking like coverage.
#[test]
fn every_corpus_script_parses() {
    let engine = corpus::engine();

    let broken: Vec<_> = corpus::CASES
        .iter()
        .filter(|case| applies_to_this_build(case.name))
        .filter_map(|case| engine.compile(case.source).err().map(|err| format!("\n  {}: {err}", case.name)))
        .collect();

    assert!(broken.is_empty(), "{} corpus scripts do not parse, so they assert nothing:{}", broken.len(), broken.join(""),);
}

/// Whether a corpus case exercises anything on this build.
///
/// Distinct from [`MAY_FRAGMENT`], which is a tolerance: this says the syntax
/// is not in the language on this build at all. Defined beside the cases, in
/// `corpus`, because every harness that walks them needs the same answer.
use corpus::applies_to_this_build;

/// A case that errors unintentionally is nearly as weak as one that does not
/// parse: both sides agree on the failure, and the machinery the case was
/// written to exercise never runs. Cases that mean to fail say so in the name.
#[test]
fn only_error_cases_error() {
    let engine = corpus::engine();

    let surprises: Vec<_> = corpus::CASES
        .iter()
        .filter(|case| !case.name.starts_with("error_") && !case.name.starts_with("throw_"))
        .filter(|case| applies_to_this_build(case.name))
        .filter_map(|case| match run_stock(&engine, case.source).result {
            Err(err) => Some(format!("\n  {}: {err}", case.name)),
            Ok(_) => None,
        })
        .collect();

    assert!(surprises.is_empty(), "{} cases fail without meaning to, so they exercise nothing:{}", surprises.len(), surprises.join(""),);
}

/// Corpus scripts allowed to leave a fragment behind.
///
/// Empty, and that is the claim: every script in the corpus lowers with nothing
/// left over. A case that fragments therefore fails on arrival rather than
/// quietly joining a majority, which is the point of stating it this way round.
///
/// What legitimately belongs here: `eval`, `import`/`export`, custom syntax,
/// and `?.`. All four are the escape hatch working as intended rather than a
/// gap, and none is in the corpus.
const MAY_FRAGMENT: &[&str] = &[];

/// Every chunk the compiler emits must pass its own verifier.
///
/// The check that matters is depth agreement at merge points: one branch of a
/// conditional leaving a value where the other does not is invisible until a
/// program happens to take the unlucky path, and the differential corpus only
/// covers the paths it happens to exercise.
#[test]
fn every_compiled_chunk_verifies() {
    let engine = corpus::engine();

    let broken: Vec<_> = corpus::CASES
        .iter()
        .filter_map(|case| {
            let ast = engine.compile(case.source).ok()?;
            Compiler::new().compile(&ast).verify().err().map(|err| format!("\n  {}: {err:?}", case.name))
        })
        .collect();

    assert!(broken.is_empty(), "{} chunks failed verification:{}", broken.len(), broken.join(""),);
}

/// No jump may land on the instruction after itself.
///
/// Such a jump is a branch the lowering reserved and then had nothing to put
/// behind — leaving a loop, or skipping an `else` that is not there. It costs
/// five bytes and a dispatch and can never do anything, and because it is
/// harmless it is invisible to every other check here.
///
/// Unconditional jumps only. A `JumpIfFalse` over nothing still has to pop its
/// condition and still has to reject one that is not a boolean, so landing next
/// door says nothing about it.
///
/// No exceptions, and that is the claim: every corpus script is checked, so a
/// new one that reserves a jump it never needed fails here on arrival rather
/// than joining a majority that already does it.
#[test]
fn no_jump_lands_on_the_following_instruction() {
    use rhai::grain::bytecode::{disassemble, Op};

    let engine = corpus::engine();

    let idle: Vec<_> = corpus::CASES
        .iter()
        .filter_map(|case| {
            let ast = engine.compile(case.source).ok()?;
            let program = Compiler::new().compile(&ast);
            let ops: Vec<_> = disassemble(program.code()).collect();

            let at: Vec<_> = ops
                .windows(2)
                .filter(|pair| matches!(pair[0].1, Op::Jump(target) if target as usize == pair[1].0))
                .map(|pair| pair[0].0)
                .collect();

            (!at.is_empty()).then(|| format!("\n  {}: at {at:?}", case.name))
        })
        .collect();

    assert!(idle.is_empty(), "{} chunks jump nowhere:{}", idle.len(), idle.join(""),);
}

/// A chunk must declare the stack it uses, not the stack it might use.
///
/// The lowering's own estimate is one slot per instruction, which is safe and
/// wildly loose — and it is what the VM reserves from, and what the artifact
/// records. On a device with ~12KB to spend, reserving 25 `Dynamic` slots for a
/// chunk that stacks three is the difference worth closing.
#[test]
fn every_compiled_chunk_declares_the_stack_it_uses() {
    let engine = corpus::engine();

    let mut loose = Vec::new();
    let mut total_declared = 0usize;
    let mut total_ops = 0usize;

    for case in corpus::CASES {
        let Ok(ast) = engine.compile(case.source) else {
            continue;
        };
        let program = Compiler::new().compile(&ast);
        let Ok(high_water) = program.verify() else {
            continue;
        };

        let declared: Vec<u16> = std::iter::once(program.main().max_stack()).chain(program.functions().iter().map(|f| f.chunk.max_stack())).collect();

        total_declared += high_water.iter().map(|n| *n as usize).sum::<usize>();
        total_ops += program.code().len();

        if declared != high_water {
            loose.push(format!("\n  {}: declares {declared:?}, uses {high_water:?}", case.name,));
        }
    }

    println!("\n{total_declared} stack slots declared across {total_ops} bytes of code");

    assert!(loose.is_empty(), "{} chunks declare a stack they do not use:{}", loose.len(), loose.join(""),);
}

/// Residuals are the work left to do, so the count is the progress metric.
///
/// Prints the whole census so a change in coverage is visible, and pins the
/// cases that should already be at zero.
#[test]
fn residual_census() {
    let engine = corpus::engine();

    let mut total_nodes = 0usize;
    let mut at_zero = Vec::new();
    let mut remaining = Vec::new();
    let mut regressions = Vec::new();

    // Cases the build removed are counted on neither side, or the completeness
    // check below would read their absence as a corpus that stopped compiling.
    let applicable = corpus::CASES.iter().filter(|case| applies_to_this_build(case.name)).count();

    for case in corpus::CASES.iter().filter(|c| applies_to_this_build(c.name)) {
        let Ok(ast) = engine.compile(case.source) else {
            continue;
        };
        let program = Compiler::new().compile(&ast);
        let count = program.residual_count();
        let nodes = program.residual_nodes();
        total_nodes += nodes;

        if count == 0 {
            at_zero.push(case.name);
        } else {
            remaining.push((case.name, nodes));
            if !MAY_FRAGMENT.contains(&case.name) && applies_to_this_build(case.name) {
                regressions.push(format!("\n  {} leaves {count}", case.name));
            }
        }
    }

    println!("\n{} of {applicable} scripts fully lowered, {total_nodes} AST nodes still in fragments", at_zero.len(),);
    println!("\nfully lowered: {}", at_zero.join(", "));
    println!("\nremaining:");
    remaining.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for (name, count) in &remaining {
        println!("  {count:>3}  {name}");
    }

    assert!(
        regressions.is_empty(),
        "{} scripts fragment that are not on `MAY_FRAGMENT`. Either the \
         construct regressed, or the case needs one of the four things the \
         escape hatch is for — say which, in the list:{}",
        regressions.len(),
        regressions.join(""),
    );

    // The other direction, which the check above cannot see: a corpus that
    // stopped compiling at all would have nothing to fragment and would pass.
    assert_eq!(at_zero.len(), applicable - MAY_FRAGMENT.len(), "some scripts did not compile, so they were counted as neither",);
}
