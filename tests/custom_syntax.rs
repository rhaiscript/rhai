#![cfg(not(feature = "no_custom_syntax"))]
use rhai::{Dynamic, Engine, EvalAltResult, ImmutableString, LexError, ParseErrorType, Position, Scope, INT};

#[test]
fn test_custom_syntax() {
    let mut engine = Engine::new();

    engine.run("while false {}").unwrap();

    // Disable 'while' and make sure it still works with custom syntax
    engine.disable_symbol("while");
    assert!(matches!(engine.compile("while false {}").unwrap_err().err_type(), ParseErrorType::Reserved(err) if err == "while"));
    assert!(matches!(engine.compile("let while = 0").unwrap_err().err_type(), ParseErrorType::Reserved(err) if err == "while"));

    // Implement ternary operator
    engine
        .register_custom_syntax(["iff", "$expr$", "?", "$expr$", ":", "$expr$"], false, |context, inputs| match context.eval_expression_tree(&inputs[0]).unwrap().as_bool() {
            Ok(true) => context.eval_expression_tree(&inputs[1]),
            Ok(false) => context.eval_expression_tree(&inputs[2]),
            Err(typ) => Err(Box::new(EvalAltResult::ErrorMismatchDataType("bool".to_string(), typ.to_string(), inputs[0].position()))),
        })
        .unwrap();

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 42;
                    let y = iff x > 40 ? 0 : 123;
                    y
                "
            )
            .unwrap(),
        0
    );

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 42;
                    let y = iff x == 0 ? 0 : 123;
                    y
                "
            )
            .unwrap(),
        123
    );

    // Custom syntax
    engine
        .register_custom_syntax(["exec", "[", "$ident$", "$symbol$", "$int$", "]", "->", "$block$", "while", "$expr$"], true, |context, inputs| {
            let var_name = inputs[0].get_string_value().unwrap();
            let op = inputs[1].get_literal_value::<ImmutableString>().unwrap();
            let max = inputs[2].get_literal_value::<INT>().unwrap();
            let stmt = &inputs[3];
            let condition = &inputs[4];

            context.scope_mut().push(var_name.to_string(), 0 as INT);

            let mut count: INT = 0;

            loop {
                let done = match op.as_str() {
                    "<" => count >= max,
                    "<=" => count > max,
                    ">" => count <= max,
                    ">=" => count < max,
                    "==" => count != max,
                    "!=" => count == max,
                    _ => return Err(format!("Unsupported operator: {op}").into()),
                };

                if done {
                    break;
                }

                // Do not rewind if the variable is upper-case
                let _: Dynamic = if var_name.to_uppercase() == var_name {
                    #[allow(deprecated)] // not deprecated but unstable
                    context.eval_expression_tree_raw(stmt, false)
                } else {
                    context.eval_expression_tree(stmt)
                }?;

                count += 1;

                context.scope_mut().push(format!("{var_name}{count}"), count);

                let stop = !context
                    .eval_expression_tree(condition)
                    .unwrap()
                    .as_bool()
                    .map_err(|err| Box::new(EvalAltResult::ErrorMismatchDataType("bool".to_string(), err.to_string(), condition.position())))
                    .unwrap();

                if stop {
                    break;
                }
            }

            Ok(count.into())
        })
        .unwrap();

    assert!(matches!(*engine.run("let foo = (exec [x<<15] -> { x += 2 } while x < 42) * 10;").unwrap_err(), EvalAltResult::ErrorRuntime(..)));

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 0;
                    let foo = (exec [x<15] -> { x += 2 } while x < 42) * 10;
                    foo
                "
            )
            .unwrap(),
        150
    );
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 0;
                    exec [x<100] -> { x += 1 } while x < 42;
                    x
                "
            )
            .unwrap(),
        42
    );
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    exec [x<100] -> { x += 1 } while x < 42;
                    x
                "
            )
            .unwrap(),
        42
    );
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let foo = 123;
                    exec [x<15] -> { x += 1 } while x < 42;
                    foo + x + x1 + x2 + x3
                "
            )
            .unwrap(),
        144
    );
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let foo = 123;
                    exec [x<15] -> { let foo = x; x += 1; } while x < 42;
                    foo
                "
            )
            .unwrap(),
        123
    );
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let foo = 123;
                    exec [ABC<15] -> { let foo = ABC; ABC += 1; } while ABC < 42;
                    foo
                "
            )
            .unwrap(),
        14
    );

    // The first symbol must be an identifier
    assert_eq!(
        *engine.register_custom_syntax(["!"], false, |_, _| Ok(Dynamic::UNIT)).unwrap_err().err_type(),
        ParseErrorType::BadInput(LexError::ImproperSymbol("!".to_string(), "Improper symbol for custom syntax at position #1: '!'".to_string()))
    );

    // Check self-termination
    engine
        .register_custom_syntax(["test1", "$block$"], true, |_, _| Ok(Dynamic::UNIT))
        .unwrap()
        .register_custom_syntax(["test2", "}"], true, |_, _| Ok(Dynamic::UNIT))
        .unwrap()
        .register_custom_syntax(["test3", ";"], true, |_, _| Ok(Dynamic::UNIT))
        .unwrap();

    assert_eq!(engine.eval::<INT>("test1 { x = y + z; } 42").unwrap(), 42);
    assert_eq!(engine.eval::<INT>("test2 } 42").unwrap(), 42);
    assert_eq!(engine.eval::<INT>("test3; 42").unwrap(), 42);

    // Register the custom syntax: var x = ???
    engine
        .register_custom_syntax(["var", "$ident$", "=", "$expr$"], true, |context, inputs| {
            let var_name = inputs[0].get_string_value().unwrap();
            let expr = &inputs[1];

            // Evaluate the expression
            let value = context.eval_expression_tree(expr).unwrap();

            if !context.scope().is_constant(var_name).unwrap_or(false) {
                context.scope_mut().set_value(var_name.to_string(), value);
                Ok(Dynamic::UNIT)
            } else {
                Err(format!("variable {var_name} is constant").into())
            }
        })
        .unwrap();

    let mut scope = Scope::new();

    assert_eq!(engine.eval_with_scope::<INT>(&mut scope, "var foo = 42; foo").unwrap(), 42);
    assert_eq!(scope.get_value::<INT>("foo"), Some(42));
    assert_eq!(scope.len(), 1);
    assert_eq!(engine.eval_with_scope::<INT>(&mut scope, "var foo = 123; foo").unwrap(), 123);
    assert_eq!(scope.get_value::<INT>("foo"), Some(123));
    assert_eq!(scope.len(), 1);
}

#[test]
fn test_custom_syntax_scope() {
    let mut engine = Engine::new();

    engine
        .register_custom_syntax(["with", "offset", "(", "$expr$", ",", "$expr$", ")", "$block$"], true, |context, inputs| {
            let x = context
                .eval_expression_tree(&inputs[0])
                .unwrap()
                .as_int()
                .map_err(|typ| Box::new(EvalAltResult::ErrorMismatchDataType("integer".to_string(), typ.to_string(), inputs[0].position())))
                .unwrap();

            let y = context
                .eval_expression_tree(&inputs[1])
                .unwrap()
                .as_int()
                .map_err(|typ| Box::new(EvalAltResult::ErrorMismatchDataType("integer".to_string(), typ.to_string(), inputs[1].position())))
                .unwrap();

            let orig_len = context.scope().len();

            context.scope_mut().push_constant("x", x);
            context.scope_mut().push_constant("y", y);

            let result = context.eval_expression_tree(&inputs[2]);

            context.scope_mut().rewind(orig_len);

            result
        })
        .unwrap();

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let y = 1;
                    let x = 0;
                    with offset(44, 2) { x - y }
                "
            )
            .unwrap(),
        42
    );
}

#[cfg(not(feature = "no_function"))]
#[test]
fn test_custom_syntax_func() {
    let mut engine = Engine::new();

    engine
        .register_custom_syntax(["hello", "$func$"], false, |context, inputs| context.eval_expression_tree(&inputs[0]))
        .unwrap();

    assert_eq!(engine.eval::<INT>("call(hello |x| { x + 1 }, 41)").unwrap(), 42);
    assert_eq!(engine.eval::<INT>("call(hello { 42 })").unwrap(), 42);

    #[cfg(not(feature = "no_closure"))]
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let a = 1;
                    let f = hello |x| { x + a };
                    call(f, 41)
                "
            )
            .unwrap(),
        42
    );
}

#[test]
fn test_custom_syntax_matrix() {
    let mut engine = Engine::new();

    engine.disable_symbol("|");

    engine
        .register_custom_syntax(
            [
                "@", //
                "|", "$expr$", "$expr$", "$expr$", "|", //
                "|", "$expr$", "$expr$", "$expr$", "|", //
                "|", "$expr$", "$expr$", "$expr$", "|",
            ],
            false,
            |context, inputs| {
                let mut values = [[0; 3]; 3];

                for y in 0..3 {
                    for x in 0..3 {
                        let offset = y * 3 + x;

                        match context.eval_expression_tree(&inputs[offset]).unwrap().as_int() {
                            Ok(v) => values[y][x] = v,
                            Err(typ) => return Err(Box::new(EvalAltResult::ErrorMismatchDataType("integer".to_string(), typ.to_string(), inputs[offset].position()))),
                        }
                    }
                }

                Ok(Dynamic::from(values))
            },
        )
        .unwrap();

    let r = engine
        .eval::<[[INT; 3]; 3]>(
            "
                let a = 42;
                let b = 123;
                let c = 1;
                let d = 99;

                @|  a   b   0  |
                | -b   a   0  |
                |  0   0  c*d |
            ",
        )
        .unwrap();

    assert_eq!(r, [[42, 123, 0], [-123, 42, 0], [0, 0, 99]]);
}

#[test]
fn test_custom_syntax_raw() {
    let mut engine = Engine::new();

    engine.register_custom_syntax_with_state_raw(
        "hello",
        |stream, look_ahead, state| match stream.len() {
            0 => unreachable!(),
            1 if look_ahead == "\"world\"" => {
                *state = Dynamic::TRUE;
                Ok(Some("$string$".into()))
            }
            1 => {
                *state = Dynamic::FALSE;
                Ok(Some("$ident$".into()))
            }
            2 => match stream[1].as_str() {
                "world" if state.as_bool().unwrap_or(false) => Ok(Some("$$world".into())),
                "world" => Ok(Some("$$hello".into())),
                "kitty" => {
                    *state = (42 as INT).into();
                    Ok(None)
                }
                s => Err(LexError::ImproperSymbol(s.to_string(), String::new()).into_err(Position::NONE)),
            },
            _ => unreachable!(),
        },
        true,
        |context, inputs, state| {
            context.scope_mut().push("foo", 999 as INT);

            Ok(match inputs[0].get_string_value().unwrap() {
                "world" => match inputs.last().unwrap().get_string_value().unwrap_or("") {
                    "$$hello" => 0 as INT,
                    "$$world" => 123456 as INT,
                    _ => 123 as INT,
                },
                "kitty" if inputs.len() > 1 => 999 as INT,
                "kitty" => state.as_int().unwrap(),
                _ => unreachable!(),
            }
            .into())
        },
    );

    assert_eq!(engine.eval::<INT>(r#"hello "world""#).unwrap(), 123456);
    assert_eq!(engine.eval::<INT>("hello world").unwrap(), 0);
    assert_eq!(engine.eval::<INT>("hello kitty").unwrap(), 42);
    assert_eq!(engine.eval::<INT>("let foo = 0; (hello kitty) + foo").unwrap(), 1041);
    assert_eq!(engine.eval::<INT>("(hello kitty) + foo").unwrap(), 1041);
    assert_eq!(*engine.compile("hello hey").unwrap_err().err_type(), ParseErrorType::BadInput(LexError::ImproperSymbol("hey".to_string(), String::new())));
}

#[test]
fn test_custom_syntax_raw2() {
    let mut engine = Engine::new();

    engine.register_custom_syntax_with_state_raw(
        "#",
        |symbols, lookahead, _| match symbols.len() {
            1 if lookahead == "-" => Ok(Some("$symbol$".into())),
            1 => Ok(Some("$int$".into())),
            2 if symbols[1] == "-" => Ok(Some("$int$".into())),
            2 => Ok(None),
            3 => Ok(None),
            _ => unreachable!(),
        },
        false,
        move |_, inputs, _| {
            let id = if inputs.len() == 2 { -inputs[1].get_literal_value::<INT>().unwrap() } else { inputs[0].get_literal_value::<INT>().unwrap() };
            Ok(id.into())
        },
    );

    assert_eq!(engine.eval::<INT>("#-1").unwrap(), -1);
    assert_eq!(engine.eval::<INT>("let x = 41; x + #1").unwrap(), 42);
    #[cfg(not(feature = "no_object"))]
    assert_eq!(engine.eval::<INT>("#-42.abs()").unwrap(), 42);
    assert_eq!(engine.eval::<INT>("#42/2").unwrap(), 21);
    assert_eq!(engine.eval::<INT>("sign(#1)").unwrap(), 1);
}

#[test]
fn test_custom_syntax_raw_interpolation() {
    let mut engine = Engine::new();

    let raw_str: ImmutableString = "$raw$".into();
    let inner_str: ImmutableString = "$inner$".into();
    let ident_str: ImmutableString = "$ident$".into();

    engine.register_custom_syntax_without_look_ahead_raw(
        "SELECT",
        move |symbols, state| {
            // Build a text string as the state
            let mut text: String = if state.is_unit() { Default::default() } else { state.take().cast::<ImmutableString>().into() };

            // At every iteration, the last symbol is the new one
            let r = match symbols.last().unwrap().as_str() {
                // Terminate parsing when we see `;` or reach end-of-input
                ";" | "" => None,
                // Variable substitution -- parse the following as a block
                "{" => Some(inner_str.clone()),
                // Block parsed, replace it with `?` as parameter
                "$inner$" => {
                    text.push('?');
                    Some(raw_str.clone())
                }
                // Variable substitution -- parse the following as an identifier
                "@" => {
                    text.push('@');
                    Some(ident_str.clone())
                }
                // Variable parsed, replace it with `?` as parameter
                _ if text.ends_with('@') => {
                    let _ = text.pop().unwrap();
                    text.push('?');
                    Some(raw_str.clone())
                }
                // Otherwise simply concat the tokens
                s => {
                    text.push_str(s);
                    Some(raw_str.clone())
                }
            };

            // SQL statement done!
            *state = text.into();

            Ok(r)
        },
        false,
        |context, inputs, state| {
            // Our text
            let text = state.as_immutable_string_ref().unwrap();
            let mut output = text.to_string();

            // Inputs will be parameters
            for input in inputs {
                let value = context.eval_expression_tree(input).unwrap();
                output.push('\n');
                output.push_str(&value.to_string());
            }

            Ok(output.into())
        },
    );

    let mut scope = Scope::new();
    scope.push("id", 123 as INT);
    scope.push("max", 42 as INT);

    assert_eq!(
        engine
            .eval_with_scope::<String>(&mut scope, "SELECT  *   FROM   //table//  WHERE  id={id} AND   value <= @max")
            .unwrap(),
        "SELECT  *   FROM   //table//  WHERE  id=? AND   value <= ?\n123\n42"
    );
}

#[test]
fn test_custom_syntax_raw_eof_notification() {
    let mut engine = Engine::new();
    engine.register_custom_syntax_without_look_ahead_raw(
        "read_raw",
        |symbols, state| {
            if symbols.last().map_or(false, |symbol| symbol.is_empty()) {
                let text = symbols.iter().skip(1).map(AsRef::<str>::as_ref).collect::<String>();
                *state = text.into();
                Ok(None)
            } else {
                Ok(Some("$raw$".into()))
            }
        },
        false,
        |_, _, state| Ok(state.clone()),
    );
    assert_eq!(engine.eval::<String>("read_raw").unwrap(), "");
    assert_eq!(engine.eval::<String>("read_raw abc\nβ").unwrap(), " abc\nβ");
    assert_eq!(engine.eval::<String>("read_raw \0β").unwrap(), " \0β");

    engine.register_custom_syntax_without_look_ahead_raw(
        "require_raw",
        |symbols, _| {
            if symbols.last().map_or(false, |symbol| symbol.is_empty()) {
                Err(LexError::ImproperSymbol("raw".into(), "missing terminator".into()).into_err(Position::NONE))
            } else {
                Ok(Some("$raw$".into()))
            }
        },
        false,
        |_, _, _| Ok(Dynamic::UNIT),
    );
    let error = engine.compile("require_raw\nabc").unwrap_err();
    assert!(error.to_string().contains("missing terminator"));
    #[cfg(not(feature = "no_position"))]
    assert_eq!(error.position().line(), Some(2));
    #[cfg(feature = "no_position")]
    assert_eq!(error.position().line(), None);

    engine.register_custom_syntax_without_look_ahead_raw("more_raw", |_, _| Ok(Some("$raw$".into())), false, |_, _, _| Ok(Dynamic::UNIT));
    assert!(matches!(engine.compile("more_raw").unwrap_err().err_type(), ParseErrorType::UnexpectedEOF));
}

/// Regression test: `Engine::compact_script` must preserve the body of custom
/// syntax that uses `$raw$` character capture. Previously the raw-char path in
/// `TokenIterator::next` returned early before the compression buffer was
/// updated, silently dropping every character inside the raw capture.
#[cfg(not(feature = "no_object"))]
#[test]
fn test_compact_script_preserves_raw_custom_syntax_body() {
    use rhai::{Map, ParseError};

    let mut engine = Engine::new();

    // Register a trivial `$raw$` syntax: `grab { BODY }`. Parses by tracking
    // brace depth over raw characters, stops at the matching `}`. Execution
    // is a no-op — we only care about parsing and compaction.
    engine.register_custom_syntax_without_look_ahead_raw(
        "grab",
        |symbols, state| {
            if state.is_unit() {
                *state = Dynamic::from(Map::new());
            }
            let mut map = state.write_lock::<Map>().unwrap();

            let in_raw = map.get("in_raw").and_then(|v| v.as_bool().ok()).unwrap_or(false);

            if in_raw {
                let ch = symbols.last().and_then(|s| s.chars().next()).unwrap_or('\0');
                let mut depth = map.get("depth").and_then(|v| v.as_int().ok()).unwrap_or(0);
                match ch {
                    '{' => {
                        depth += 1;
                        map.insert("depth".into(), Dynamic::from_int(depth));
                    }
                    '}' => {
                        if depth == 0 {
                            map.insert("in_raw".into(), Dynamic::from_bool(false));
                            return Ok(None);
                        }
                        depth -= 1;
                        map.insert("depth".into(), Dynamic::from_int(depth));
                    }
                    _ => {}
                }
                return Ok(Some("$raw$".into()));
            }

            match symbols.len() {
                1 => Ok(Some("{".into())),
                2 => {
                    map.insert("in_raw".into(), Dynamic::from_bool(true));
                    map.insert("depth".into(), Dynamic::from_int(0));
                    Ok(Some("$raw$".into()))
                }
                n => Err(ParseError(Box::new(ParseErrorType::BadInput(LexError::UnexpectedInput(format!("unexpected len={}", n)))), Position::NONE)),
            }
        },
        false,
        |_ctx, _inputs, _state| Ok(Dynamic::UNIT),
    );

    let source = "grab { let x = 1; let y = 2; print(x + y); }";

    // Sanity: the script compiles as-is.
    engine.compile(source).unwrap();

    // Compact it. The output must still contain the body tokens.
    let compacted = engine.compact_script(source).unwrap();

    assert!(compacted.contains("let x"), "compacted lost `let x`: {:?}", compacted);
    assert!(compacted.contains("let y"), "compacted lost `let y`: {:?}", compacted);
    assert!(compacted.contains("print"), "compacted lost `print`: {:?}", compacted);

    // The compacted form must also compile back (round-trip).
    engine.compile(&compacted).expect("compacted script must compile");
}
