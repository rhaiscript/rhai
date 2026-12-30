#![cfg(feature = "bin-features")]
#![cfg(not(feature = "no_custom_syntax"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

extern crate rhai as renamed_rhai;

#[allow(dead_code)]
mod generated {
    include!("rhai-syntax-gen-example.generated");

    pub fn register_test_records(engine: &mut rhai::Engine, records: &str) {
        let records = engine.get_interned_string(records);
        engine.register_custom_syntax_with_state_raw(
            "test_records",
            move |_, _, state| {
                *state = records.clone().into();
                Ok(None)
            },
            false,
            |context, inputs, state| eval_syntax(context, inputs, state, |_, _, _| Ok(rhai::Dynamic::UNIT)),
        );
    }
}

#[allow(dead_code)]
pub(crate) mod renamed_generated {
    use super::renamed_rhai;
    include!("rhai-syntax-gen-renamed.generated");
}

#[allow(dead_code, unused_imports)]
mod renamed_callbacks {
    use super::renamed_rhai;
    include!("rhai-syntax-gen-renamed.callbacks");
}

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_rhai-syntax-gen")
}

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("rhai-syntax-gen-{name}-{}", std::process::id()))
}

fn run(args: &[&str]) -> Output {
    Command::new(binary()).args(args).output().unwrap()
}

fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => panic!("cannot remove {}: {error}", path.display()),
    }
}

#[test]
fn cli_generates_deterministic_rust_and_accepts_check_mode() {
    let grammar = temp_path("grammar.ungram");
    let output = temp_path("generated.rs");
    std::fs::write(&grammar, "Query = 'find' target:'$expr$' ('where' filter:'$expr$')?\r\n").unwrap();

    let first = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap()]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let generated = std::fs::read_to_string(&output).unwrap();
    assert!(generated.contains("register_query"));
    assert!(generated.contains("SyntaxNamedCapture"));
    assert!(generated.contains("SyntaxCaptureValue"));

    let check = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap(), "--check"]);
    assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stderr));

    remove(&grammar);
    remove(&output);
}

#[test]
fn generated_code_omits_unused_raw_parser_and_allows_large_combined_registration() {
    let grammar = temp_path("large-combined.ungram");
    let source = (b'A'..=b'H')
        .map(|name| format!("Rule{} = '@' '{}'\n", name as char, (name as char).to_ascii_lowercase()))
        .collect::<String>();
    std::fs::write(&grammar, source).unwrap();

    let result = run(&["--grammar", grammar.to_str().unwrap()]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let generated = String::from_utf8(result.stdout).unwrap();
    assert!(generated.contains("#[allow(clippy::too_many_arguments)]\npub fn register_symbol_rule"));
    assert!(generated.contains("#[allow(clippy::too_many_arguments)]"));
    assert!(!generated.contains("#[allow(non_snake_case)]"));
    assert!(generated.contains("pub fn register_symbol_rule"));
    assert!(!generated.contains("struct RawProgress"));
    assert!(!generated.contains("fn syntax_raw_parser"));
    assert!(!generated.contains("fn advance("));

    std::fs::write(&grammar, "Raw = 'raw' '$raw$'\n").unwrap();
    let result = run(&["--grammar", grammar.to_str().unwrap()]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let generated = String::from_utf8(result.stdout).unwrap();
    assert!(generated.contains("fn syntax_raw_parser"));
    assert!(!generated.contains("fn syntax_parser"));
    assert!(!generated.contains("fn select("));

    remove(&grammar);
}

#[test]
fn cli_rejects_malformed_and_unsupported_grammars() {
    let malformed = temp_path("malformed.ungram");
    std::fs::write(&malformed, "Query = 'find' ('a'?)*").unwrap();
    let output = run(&["--grammar", malformed.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unbounded"));
    remove(&malformed);

    let unknown = temp_path("unknown.ungram");
    std::fs::write(&unknown, "Query = 'find' '$float$'").unwrap();
    let output = run(&["--grammar", unknown.to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported Rhai marker"));
    remove(&unknown);
}

#[test]
fn cli_reports_analysis_limit_without_writing_output() {
    let grammar = temp_path("expansion-limit.ungram");
    let output = temp_path("expansion-limit.generated");
    std::fs::write(&grammar, "Query = 'find' (('a'{64}){64}){64}\n").unwrap();
    remove(&output);
    let result = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap()]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("lookahead analysis limit"));
    assert!(!output.exists());
    remove(&grammar);
}

#[test]
fn callback_file_is_created_once_and_never_overwritten() {
    let grammar = temp_path("callbacks.ungram");
    let output = temp_path("callbacks-generated.rs");
    let callbacks = temp_path("callbacks.rs");
    std::fs::write(&grammar, "Find = 'find' target:'$expr$'\n").unwrap();

    let first = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap(), "--callbacks", callbacks.to_str().unwrap(), "--callbacks-module", "callbacks_generated"]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    std::fs::write(&callbacks, "// my handwritten callback\n").unwrap();

    let second = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap(), "--callbacks", callbacks.to_str().unwrap(), "--callbacks-module", "callbacks_generated"]);
    assert!(second.status.success(), "{}", String::from_utf8_lossy(&second.stderr));
    assert_eq!(std::fs::read_to_string(&callbacks).unwrap(), "// my handwritten callback\n");

    remove(&grammar);
    remove(&output);
    remove(&callbacks);
}

#[test]
fn check_mode_reports_missing_output_and_missing_callbacks() {
    let grammar = temp_path("check.ungram");
    let output = temp_path("check-generated.rs");
    let callbacks = temp_path("check-callbacks.rs");
    std::fs::write(&grammar, "Find = 'find'\n").unwrap();

    let result = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap(), "--check"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("generated syntax is stale"));

    let generated = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap()]);
    assert!(generated.status.success());

    let result = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap(), "--callbacks", callbacks.to_str().unwrap(), "--check"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("callback stubs are missing"));

    remove(&grammar);
    remove(&output);
    remove(&callbacks);
}

#[test]
fn cli_help_documents_generator_and_callback_options() {
    let result = run(&["--help"]);
    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.contains("--grammar"));
    assert!(stdout.contains("--callbacks"));
    assert!(stdout.contains("--callbacks-module"));
    assert!(stdout.contains("--rhai-crate"));
    assert!(stdout.contains("--check"));
}

#[test]
fn renamed_crate_generated_code_and_stub_compile_and_regenerate() {
    let grammar = temp_path("renamed.ungram");
    let output = temp_path("renamed.generated");
    let callbacks = temp_path("renamed.callbacks");
    std::fs::write(&grammar, "Alias = 'alias_test' value:'$expr$' 'then'\n").unwrap();
    let args = [
        "--grammar",
        grammar.to_str().unwrap(),
        "--output",
        output.to_str().unwrap(),
        "--callbacks",
        callbacks.to_str().unwrap(),
        "--callbacks-module",
        "renamed_generated",
        "--rhai-crate",
        "renamed_rhai",
    ];
    let result = run(&args);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    assert_eq!(std::fs::read_to_string(&output).unwrap(), include_str!("rhai-syntax-gen-renamed.generated"));
    assert_eq!(std::fs::read_to_string(&callbacks).unwrap(), include_str!("rhai-syntax-gen-renamed.callbacks").replace("\r\n", "\n"));
    let mut engine = renamed_rhai::Engine::new();
    renamed_generated::register_alias(&mut engine, |context, captures| {
        let renamed_generated::SyntaxCaptureValue::Expression(expr) = &captures.captures[0].value else { panic!("expected expression") };
        context.eval_expression_tree(expr)
    })
    .unwrap();
    assert_eq!(engine.eval::<renamed_rhai::INT>("alias_test 40 + 2 then").unwrap(), 42);
    let check = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap(), "--rhai-crate", "renamed_rhai", "--check"]);
    assert!(check.status.success());
    let mismatch = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap(), "--check"]);
    assert!(!mismatch.status.success());
    remove(&grammar);
    remove(&output);
    remove(&callbacks);
}

#[test]
fn cli_rejects_invalid_rhai_crate_identifier() {
    for name in ["", "not-valid", "my::rhai", "type", "self"] {
        let grammar = Path::new("tests").join("rhai_syntax_gen").join("rhai-syntax-gen-example.ungram");
        let result = run(&["--grammar", grammar.to_str().unwrap(), "--rhai-crate", name]);
        assert!(!result.status.success(), "{name:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("invalid --rhai-crate identifier"));
    }
}

#[test]
fn expanded_fixture_regenerates_without_changes() {
    let grammar = Path::new("tests").join("rhai_syntax_gen").join("rhai-syntax-gen-example.ungram");
    let output = Path::new("tests").join("rhai_syntax_gen").join("rhai-syntax-gen-example.generated");
    assert!(!include_str!("rhai-syntax-gen-example.generated").contains(".map_or("));
    let result = run(&["--grammar", grammar.to_str().unwrap(), "--output", output.to_str().unwrap(), "--check"]);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
}

#[test]
fn raw_captures_preserve_characters_and_multiple_segments() {
    use generated::SyntaxCaptureValue::Raw;
    let mut engine = rhai::Engine::new();
    generated::register_raw_pair(
        &mut engine,
        |_, captures| {
            let Raw(first) = captures.captures[0].value else { panic!("expected raw text") };
            let Raw(second) = captures.captures[1].value else { panic!("expected raw text") };
            Ok(format!("{first}|{second}").into())
        },
        generated::raw_until('}'),
    )
    .unwrap();
    assert_eq!(engine.eval::<String>("raw_pair {  hé\\llo //?}{ }").unwrap(), "  hé\\llo //?| ");
    assert_eq!(engine.eval::<String>("raw_pair {}{}").unwrap(), "|");
}

#[test]
fn raw_capture_uses_callback_and_rejects_unterminated_input() {
    use generated::SyntaxCaptureValue::Raw;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let mut engine = rhai::Engine::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let callback_calls = calls.clone();
    generated::register_raw_text(
        &mut engine,
        |_, captures| {
            let Raw(text) = captures.captures[0].value else { panic!("expected raw text") };
            Ok(text.to_owned().into())
        },
        move |text, ch| {
            callback_calls.fetch_add(1, Ordering::Relaxed);
            if ch == '}' {
                false
            } else {
                text.push(ch);
                true
            }
        },
    )
    .unwrap();
    let ast = engine.compile("raw_text {a\nβ }").unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 5);
    for _ in 0..2 {
        assert_eq!(engine.eval_ast::<String>(&ast).unwrap(), "a\nβ ");
    }
    assert_eq!(calls.load(Ordering::Relaxed), 5);
    for source in ["raw_text {", "raw_text {unfinished", "raw_text {multi\nline"] {
        let error = engine.compile(source).unwrap_err();
        assert!(error.to_string().contains("unterminated raw text"), "{error}");
    }
    let error = engine.compile("raw_text {multi\nline").unwrap_err();
    #[cfg(not(feature = "no_position"))]
    assert_eq!(error.position().line(), Some(2));
    #[cfg(feature = "no_position")]
    assert_eq!(error.position().line(), None);
}

#[test]
fn raw_direct_and_adjacent_expression_captures() {
    use generated::SyntaxCaptureValue::{Expression, Raw};
    let mut engine = rhai::Engine::new();
    let scan = |text: &mut String, ch| {
        if ch == ';' {
            false
        } else {
            text.push(ch);
            true
        }
    };
    generated::register_raw_direct(
        &mut engine,
        |_, captures| {
            let Raw(text) = captures.captures[0].value else { panic!("expected raw text") };
            Ok(text.to_owned().into())
        },
        scan,
    )
    .unwrap();
    assert_eq!(engine.eval::<String>("raw_direct hello !;").unwrap(), " hello !");

    generated::register_raw_mixed(
        &mut engine,
        |context, captures| {
            let [input, text, value] = captures.captures else { panic!("wrong captures") };
            let (Expression(input), Raw(text), Expression(value)) = (input.value, text.value, value.value) else { panic!("wrong capture types") };
            let a = context.eval_expression_tree(input)?.as_int()?;
            let b = context.eval_expression_tree(value)?.as_int()?;
            Ok(format!("{a}:{text}:{b}").into())
        },
        scan,
    )
    .unwrap();
    assert_eq!(engine.eval::<String>("raw_mixed 40 + 2 {hello; then 21 * 2").unwrap(), "42:hello:42");
}

#[test]
fn raw_captures_work_inside_groups() {
    use generated::SyntaxCaptureValue::{Group, Literal, Raw};
    let mut engine = rhai::Engine::new();
    generated::register_raw_group(
        &mut engine,
        |_, captures| {
            assert!(matches!(captures.captures[0].value, Raw("x\0🙂")));
            assert!(matches!(captures.captures[1].value, Group([Literal("{"), Raw("x\0🙂")])));
            Ok(rhai::Dynamic::UNIT)
        },
        generated::raw_until('}'),
    )
    .unwrap();
    engine.run("raw_group {x\0🙂} end").unwrap();
}

#[test]
fn raw_capture_survives_grain_serialization() {
    use generated::SyntaxCaptureValue::Raw;
    use rhai::grain::{Compiler, Program, Vm};
    let mut engine = rhai::Engine::new();
    generated::register_raw_text(
        &mut engine,
        |_, captures| {
            let Raw(text) = captures.captures[0].value else { panic!("expected raw text") };
            Ok(text.to_owned().into())
        },
        |text, ch| {
            if ch == '}' {
                false
            } else {
                text.push(ch);
                true
            }
        },
    )
    .unwrap();
    let ast = engine.compile("raw_text {hello 🌍}").unwrap();
    let program = Compiler::new().compile(&ast);
    let bytes = program.write().unwrap();
    let program = Program::read(&bytes).unwrap();
    assert_eq!(Vm::new(&engine).eval_with_scope(&mut rhai::Scope::new(), &program).unwrap().cast::<String>(), "hello 🌍");
}

#[test]
fn generated_registration_parses_captures_and_postfix_access() {
    use generated::SyntaxCaptureValue::{Expression, Group, Literal};
    use rhai::{Dynamic, Engine, Map, INT};

    let mut engine = Engine::new();
    generated::register_inspect(&mut engine, |context, captures| {
        assert_eq!(captures.captures.iter().map(|capture| capture.name).collect::<Vec<_>>(), ["name", "input", "group", "body"]);
        let Expression(name) = &captures.captures[0].value else { panic!("expected identifier") };
        assert_eq!(name.get_string_value(), Some("item"));
        let Expression(input) = &captures.captures[1].value else { panic!("expected expression") };
        let Group(group) = &captures.captures[2].value else { panic!("expected group") };
        assert!(matches!(group, [Literal("("), Expression(_), Literal(")")]));
        assert!(matches!(captures.captures[3].value, Expression(_)));

        let value = context.eval_expression_tree(input)?;
        let mut result = Map::new();
        result.insert("answer".into(), value);
        Ok(Dynamic::from(result))
    })
    .unwrap();

    assert_eq!(
        engine
            .eval::<INT>("let record = #{value: 40}; (inspect item (record.value + 2) then { throw \"not evaluated\"; }).answer")
            .unwrap(),
        42
    );
    assert_eq!(engine.eval::<INT>("inspect item (40 + 2) then { 0 }.answer").unwrap(), 42);
    assert!(engine.compile("inspect item (40 + 2 then { 0 }").is_err());
    assert!(engine.compile("inspect item (40 + 2) then").is_err());
}

#[test]
fn capture_table_preserves_mixed_values_and_input_offsets() {
    use generated::SyntaxCaptureValue::{Expression, Group, Literal};

    let mut engine = rhai::Engine::new();
    generated::register_capture_mix(&mut engine, |context, captures| {
        assert_eq!(captures.captures.iter().map(|capture| capture.name).collect::<Vec<_>>(), ["tag", "nested", "group", "value"]);
        assert!(matches!(captures.captures[0].value, Literal("tag")));
        let Expression(nested) = &captures.captures[1].value else { panic!("expected identifier") };
        assert_eq!(nested.get_string_value(), Some("item"));
        let Group(group) = &captures.captures[2].value else { panic!("expected group") };
        assert!(matches!(group, [Literal("("), Expression(_), Literal(")")]));
        let Expression(value) = &captures.captures[3].value else { panic!("expected expression") };
        context.eval_expression_tree(value)
    })
    .unwrap();
    assert_eq!(engine.eval::<rhai::INT>("capture_mix ignored tag (item) 40 + 2").unwrap(), 42);
}

#[test]
fn multiword_rule_registration_uses_snake_case() {
    let mut engine = rhai::Engine::new();
    generated::register_user_read(&mut engine, |context, captures| {
        let generated::SyntaxCaptureValue::Expression(value) = &captures.captures[0].value else {
            panic!("expected expression");
        };
        context.eval_expression_tree(value)
    })
    .unwrap();
    assert_eq!(engine.eval::<rhai::INT>("read_user 40 + 2").unwrap(), 42);
}

#[test]
fn large_repetition_preserves_each_selected_branch_and_input() {
    use generated::SyntaxCaptureValue::Expression;
    use rhai::{Dynamic, Engine, INT};

    let mut engine = Engine::new();
    generated::register_graph_stress(&mut engine, |context, captures| {
        let (repeat, branches) = captures.branches.split_first().unwrap();
        assert_eq!(repeat.choice, Some(captures.captures.len() - 1));
        assert_eq!(branches.len(), captures.captures.len());
        let mut total = 0;
        for (capture, branch) in captures.captures.iter().zip(branches) {
            let Expression(input) = &capture.value else { panic!("expected expression") };
            match (branch.choice, capture.name) {
                (Some(0), "item") => assert_eq!(input.get_string_value(), Some("name")),
                (Some(1), "value") => total += context.eval_expression_tree(input)?.as_int().unwrap(),
                choice => panic!("unexpected capture {choice:?}"),
            }
        }
        Ok(Dynamic::from_int(total))
    })
    .unwrap();

    let script = format!("graph_stress{} done", " item name item (2)".repeat(48));
    let ast = engine.compile(&script).unwrap();
    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 96);
    assert_eq!(engine.eval_ast::<INT>(&ast).unwrap(), 96);
    assert!(engine.compile(&format!("graph_stress{} item name done", " item name item (2)".repeat(48))).is_err());
    assert!(engine.compile("graph_stress done").is_err());

    let program = rhai::grain::Compiler::new().compile(&ast);
    let bytes = program.write().unwrap();
    let reloaded = rhai::grain::Program::read(&bytes).unwrap();
    let result = rhai::grain::Vm::new(&engine).eval_with_scope(&mut rhai::Scope::new(), &reloaded).unwrap();
    assert_eq!(result.as_int().unwrap(), 96);
}

#[test]
fn graph_reconstructs_nested_groups_and_keyword_captures() {
    use generated::SyntaxCaptureValue::{Expression, Group, Literal};

    let mut engine = rhai::Engine::new();
    generated::register_nested_graph(&mut engine, |_, captures| {
        let names = captures.captures.iter().map(|capture| capture.name).collect::<Vec<_>>();
        assert_eq!(names, ["name", "inner", "name", "inner", "outer", "name", "inner", "outer"]);
        let Group(group) = &captures.captures[4].value else { panic!("expected group") };
        assert!(matches!(group, [Literal("begin"), Literal("entry"), Expression(a), Literal("entry"), Expression(b), Literal("done")] if a.get_string_value() == Some("a") && b.get_string_value() == Some("b")));
        assert_eq!(captures.branches.iter().map(|branch| branch.choice).collect::<Vec<_>>(), [Some(1), Some(1), Some(0)]);
        Ok(rhai::Dynamic::UNIT)
    })
    .unwrap();
    engine.run("nested_graph begin entry a entry b done begin entry c done").unwrap();

    generated::register_graph_reference(&mut engine, |_, captures| {
        let [head, one, two] = captures.captures else { panic!("wrong capture count") };
        let Literal(keyword) = head.value else { panic!("expected keyword") };
        let (Expression(a), Expression(b)) = (&one.value, &two.value) else { panic!("expected identifiers") };
        assert_eq!((a.get_string_value(), b.get_string_value()), (Some("a"), Some("b")));
        Ok(keyword.to_string().into())
    })
    .unwrap();
    for keyword in ["graph_ref", "another_graph_ref"] {
        assert_eq!(engine.eval::<String>(&format!("{keyword} segment a segment b")).unwrap(), keyword);
    }
}

#[test]
fn repetition_counters_defer_a_shared_suffix_and_preserve_fixed_groups() {
    use generated::SyntaxCaptureValue::{Expression, Group, Literal};
    let mut engine = rhai::Engine::new();
    generated::register_counter_suffix(&mut engine, |_, captures| Ok(rhai::Dynamic::from_int(captures.branch.unwrap().choice.unwrap() as rhai::INT))).unwrap();
    for count in 1..=4 {
        let source = format!("counter_suffix{} x done", " x".repeat(count));
        assert_eq!(engine.eval::<rhai::INT>(&source).unwrap(), (count - 1) as rhai::INT);
    }
    for source in ["counter_suffix x done", "counter_suffix x x x x x x done"] {
        assert!(engine.compile(source).is_err(), "{source}");
    }
    generated::register_fixed_repeat(&mut engine, |_, captures| {
        assert_eq!(captures.captures.iter().map(|capture| capture.name).collect::<Vec<_>>(), ["item", "item", "group"]);
        let Group(group) = captures.captures[2].value else { panic!("expected group") };
        assert!(matches!(group, [Literal("x"), Expression(a), Literal("x"), Expression(b)] if a.get_string_value() == Some("a") && b.get_string_value() == Some("b")));
        Ok(rhai::Dynamic::UNIT)
    })
    .unwrap();
    engine.run("fixed_repeat x a x b").unwrap();
    assert!(engine.compile("fixed_repeat x a").is_err());
    assert!(engine.compile("fixed_repeat x a x b x c").is_err());
}

#[test]
fn unbounded_repeats_preserve_numeric_choices_and_grain_captures() {
    let mut engine = rhai::Engine::new();
    generated::register_unbounded(&mut engine, |_, captures| {
        let count = captures.captures.len();
        assert_eq!(captures.branches[0].choice, Some(count - 1));
        assert_eq!(captures.branches.len(), count + 1);
        for (index, (capture, branch)) in captures.captures.iter().zip(&captures.branches[1..]).enumerate() {
            assert_eq!(branch.choice, Some(index % 2));
            assert_eq!(capture.name, if index % 2 == 0 { "item" } else { "value" });
            assert!(matches!(capture.value, generated::SyntaxCaptureValue::Expression(_)));
        }
        Ok(rhai::Dynamic::from_int(count as rhai::INT))
    })
    .unwrap();
    assert!(engine.compile("unbounded done").is_err());
    for count in [1, 3, 129] {
        let items = (0..count).map(|index| if index % 2 == 0 { " item name" } else { " item (42)" }).collect::<String>();
        let ast = engine.compile(format!("unbounded{items} done")).unwrap();
        for _ in 0..2 {
            assert_eq!(engine.eval_ast::<rhai::INT>(&ast).unwrap(), count as rhai::INT);
        }
        let program = rhai::grain::Compiler::new().compile(&ast);
        let bytes = program.write().unwrap();
        let program = rhai::grain::Program::read(&bytes).unwrap();
        assert_eq!(rhai::grain::Vm::new(&engine).eval_with_scope(&mut rhai::Scope::new(), &program).unwrap().as_int().unwrap(), count as rhai::INT);
    }
}

#[test]
fn unbounded_counts_handle_zero_minima_suffixes_and_nesting() {
    let mut engine = rhai::Engine::new();
    let zero = |_: &mut rhai::EvalContext, captures: generated::SyntaxCaptures<'_>| Ok(rhai::Dynamic::from_int(captures.branch.unwrap().choice.map_or(0, |index| index + 1) as rhai::INT));
    generated::register_unbounded_zero(&mut engine, zero).unwrap();
    generated::register_unbounded_suffix(&mut engine, zero).unwrap();
    for count in [0, 1, 4] {
        assert_eq!(engine.eval::<rhai::INT>(&format!("unbounded_zero{} done", " step".repeat(count))).unwrap(), count as rhai::INT);
        assert_eq!(engine.eval::<rhai::INT>(&format!("unbounded_suffix{} x done", " x".repeat(count))).unwrap(), count as rhai::INT);
    }
    generated::register_unbounded_min(&mut engine, |_, captures| Ok(rhai::Dynamic::from_int(captures.branch.unwrap().choice.unwrap() as rhai::INT))).unwrap();
    assert!(engine.compile("unbounded_min step done").is_err());
    for count in [2, 4] {
        assert_eq!(engine.eval::<rhai::INT>(&format!("unbounded_min{} done", " step".repeat(count))).unwrap(), (count - 2) as rhai::INT);
    }
    generated::register_unbounded_nested(&mut engine, |_, captures| {
        assert_eq!(captures.branches.iter().map(|branch| branch.choice).collect::<Vec<_>>(), [Some(1), Some(1), Some(0)]);
        assert_eq!(captures.captures.len(), 3);
        Ok(rhai::Dynamic::UNIT)
    })
    .unwrap();
    engine.run("unbounded_nested begin entry a entry b end begin entry c end done").unwrap();
}

#[test]
fn punctuation_separators_repeat_without_trailing_separator() {
    let mut engine = rhai::Engine::new();
    generated::register_comma_separated(&mut engine, |_, captures| {
        assert!(captures
            .captures
            .iter()
            .all(|capture| capture.name == "item" && matches!(capture.value, generated::SyntaxCaptureValue::Expression(_))));
        Ok(rhai::Dynamic::from_int(captures.captures.len() as rhai::INT))
    })
    .unwrap();
    generated::register_dot_separated(&mut engine, |_, captures| {
        assert!(captures
            .captures
            .iter()
            .all(|capture| capture.name == "item" && matches!(capture.value, generated::SyntaxCaptureValue::Expression(_))));
        Ok(rhai::Dynamic::from_int(captures.captures.len() as rhai::INT))
    })
    .unwrap();

    assert_eq!(engine.eval::<rhai::INT>("comma_separated []").unwrap(), 0);
    assert_eq!(engine.eval::<rhai::INT>("comma_separated [a,b,c]").unwrap(), 3);
    assert!(engine.compile("comma_separated [a,]").is_err());
    assert!(engine.compile("dot_separated []").is_err());
    assert_eq!(engine.eval::<rhai::INT>("dot_separated [a.a.a]").unwrap(), 3);
    assert!(engine.compile("dot_separated [a.]").is_err());
}

#[test]
fn malformed_capture_records_return_errors_without_unbounded_allocation() {
    let mut engine = rhai::Engine::new();
    for records in [format!("syntax 0 0 {} 0 0\n", usize::MAX), "syntax 0 0 1 1 0\nraw 1:β\nspan text 0 1\n".into(), "syntax 0 0 0 1 0\nspan name 0 1\n".into()] {
        generated::register_test_records(&mut engine, &records);
        let error = engine.run("test_records").unwrap_err();
        assert!(error.to_string().contains("invalid custom syntax capture records"), "{error}");
    }
}

#[test]
#[ignore = "manual prefix replay timing"]
fn prefix_replay_timing() {
    let mut engine = rhai::Engine::new();
    generated::register_graph_stress(&mut engine, |_, _| Ok(rhai::Dynamic::UNIT)).unwrap();
    for count in [4, 16, 32, 64, 96] {
        let source = format!("graph_stress{} done", " item name".repeat(count));
        engine.compile(&source).unwrap();
        let start = std::time::Instant::now();
        for _ in 0..20 {
            engine.compile(&source).unwrap();
        }
        println!("{} segments: {:.0} us/compile", count * 2 + 2, start.elapsed().as_micros() as f64 / 20.0);
    }
}

#[test]
fn generated_alternatives_and_optional_clauses_parse() {
    let mut engine = rhai::Engine::new();
    generated::register_find(&mut engine, |_, captures| {
        let branch = captures.branch.unwrap();
        assert_eq!(branch.label, "mode");
        let count = captures.captures.iter().filter(|capture| capture.name == "key").count();
        let filtered = captures.captures.iter().any(|capture| capture.name == "filter");
        Ok(rhai::Dynamic::from_int((count * 10 + usize::from(filtered) * 2 + usize::from(branch.choice == Some(1))) as rhai::INT))
    })
    .unwrap();

    for (script, expected) in [
        ("find 42 order name ascending", 10),
        ("find 42 order name descending", 11),
        ("find 42 where true order name ascending", 12),
        ("find 42 order name order age ascending", 20),
        ("find 42 where true order name order age order id descending", 33),
    ] {
        assert_eq!(engine.eval::<rhai::INT>(script).unwrap(), expected, "{script}");
    }
    assert!(engine.compile("find 42 order name unknown").is_err());
    assert!(engine.compile("find 42 order name order age order id order other ascending").is_err());
}

#[test]
fn disjoint_marker_branches_use_lookahead() {
    let mut engine = rhai::Engine::new();
    generated::register_choose(&mut engine, |_, captures| {
        Ok(rhai::Dynamic::from_int(match captures.branch.unwrap().choice {
            Some(0) => 1,
            Some(1) => 2,
            _ => panic!("unexpected branch"),
        }))
    })
    .unwrap();
    assert_eq!(engine.eval::<rhai::INT>("choose item").unwrap(), 1);
    assert_eq!(engine.eval::<rhai::INT>("choose { 42 }").unwrap(), 2);
}

#[test]
fn multiple_alternative_choices_are_preserved() {
    let mut engine = rhai::Engine::new();
    generated::register_multi(&mut engine, |_, captures| {
        let choices = captures.branches.iter().map(|branch| (branch.label, branch.choice)).collect::<Vec<_>>();
        assert_eq!(choices, [("size", Some(1)), ("length", Some(0))]);
        Ok(rhai::Dynamic::UNIT)
    })
    .unwrap();
    engine.run("multi large short").unwrap();
}

#[test]
fn identifier_and_punctuation_branches_are_disjoint() {
    let mut engine = rhai::Engine::new();
    generated::register_select(&mut engine, |context, captures| {
        let generated::SyntaxCaptureValue::Expression(value) = &captures.captures[0].value else {
            panic!("expected expression");
        };
        if captures.captures[0].name == "name" {
            assert_eq!(value.get_string_value(), Some("item"));
            Ok(rhai::Dynamic::from_int(1))
        } else {
            context.eval_expression_tree(value)
        }
    })
    .unwrap();
    assert_eq!(engine.eval::<rhai::INT>("select item").unwrap(), 1);
    assert_eq!(engine.eval::<rhai::INT>("select [40 + 2]").unwrap(), 42);
}

#[test]
fn optional_literal_continuations_leave_postfix_access_to_rhai() {
    let mut engine = rhai::Engine::new();
    generated::register_repeat(&mut engine, |_, captures| {
        let steps = captures.branches.iter().find(|branch| branch.choice.is_some());
        let count = match steps.and_then(|branch| branch.choice) {
            None => 0,
            Some(0) => 1,
            Some(1) => 2,
            _ => panic!("unexpected repetition"),
        };
        let mut result = rhai::Map::new();
        result.insert("count".into(), rhai::Dynamic::from_int(count));
        Ok(result.into())
    })
    .unwrap();
    assert_eq!(engine.eval::<rhai::INT>("repeat.count").unwrap(), 0);
    assert_eq!(engine.eval::<rhai::INT>("repeat step.count").unwrap(), 1);
    assert_eq!(engine.eval::<rhai::INT>("repeat step step.count").unwrap(), 2);
}

#[test]
fn shared_keyword_rules_work_when_registered_individually() {
    let mut lookup = rhai::Engine::new();
    generated::register_lookup(&mut lookup, |context, captures| {
        let generated::SyntaxCaptureValue::Expression(value) = &captures.captures[0].value else {
            panic!("expected expression");
        };
        context.eval_expression_tree(value)
    })
    .unwrap();
    assert_eq!(lookup.eval::<rhai::INT>("command lookup 40 + 2").unwrap(), 42);

    let mut remove = rhai::Engine::new();
    generated::register_remove(&mut remove, |_, captures| {
        let generated::SyntaxCaptureValue::Expression(name) = &captures.captures[0].value else {
            panic!("expected identifier");
        };
        assert_eq!(name.get_string_value(), Some("item"));
        Ok(rhai::Dynamic::UNIT)
    })
    .unwrap();
    remove.run("command remove item").unwrap();
}

#[test]
fn raw_registration_supports_reserved_symbol_keyword() {
    let mut engine = rhai::Engine::new();
    generated::register_marker(&mut engine, |_, captures| {
        let generated::SyntaxCaptureValue::Expression(name) = &captures.captures[0].value else {
            panic!("expected identifier");
        };
        assert_eq!(name.get_string_value(), Some("item"));
        Ok(rhai::Dynamic::from_int(42))
    })
    .unwrap();
    assert_eq!(engine.eval::<rhai::INT>("@item").unwrap(), 42);
}

#[test]
fn shared_keyword_rules_work_when_registered_together() {
    let mut engine = rhai::Engine::new();
    generated::register_command(&mut engine, |_, _| Ok(rhai::Dynamic::from_int(1)), |_, _| Ok(rhai::Dynamic::from_int(2))).unwrap();

    assert_eq!(engine.eval::<rhai::INT>("command lookup 42").unwrap(), 1);
    assert_eq!(engine.eval::<rhai::INT>("command remove item").unwrap(), 2);
}
