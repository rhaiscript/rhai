use rhai::{Engine, ParseErrorType, INT};

#[test]
fn test_tokens_disabled() {
    let mut engine = Engine::new();

    engine.disable_symbol("if"); // disable the 'if' keyword

    assert!(matches!(
        engine
            .compile("let x = if true { 42 } else { 0 };")
            .unwrap_err()
            .err_type(),
        ParseErrorType::Reserved(err) if err == "if"
    ));

    engine.disable_symbol("+="); // disable the '+=' operator

    assert_eq!(*engine.compile("let x = 40 + 2; x += 1;").unwrap_err().err_type(), ParseErrorType::UnknownOperator("+=".to_string()));

    assert!(matches!(engine.compile("let x = += 0;").unwrap_err().err_type(), ParseErrorType::Reserved(err) if err == "+="));
}

#[cfg(not(feature = "no_custom_syntax"))]
#[test]
fn test_tokens_custom_operator_identifiers() {
    let mut engine = Engine::new();

    // Register a custom operator called `foo` and give it
    // a precedence of 160 (i.e. between +|- and *|/).
    engine.register_custom_operator("foo", 160).unwrap();

    // Register a binary function named `foo`
    engine.register_fn("foo", |x: INT, y: INT| (x * y) - (x + y));

    assert_eq!(engine.eval_expression::<INT>("1 + 2 * 3 foo 4 - 5 / 6").unwrap(), 15);

    #[cfg(not(feature = "no_function"))]
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    fn foo(x, y) { y - x }
                    1 + 2 * 3 foo 4 - 5 / 6
                "
            )
            .unwrap(),
        -1
    );
}

#[cfg(not(feature = "no_custom_syntax"))]
#[test]
fn test_tokens_custom_operator_symbol() {
    let mut engine = Engine::new();

    // Register a custom operator `#` and give it
    // a precedence of 160 (i.e. between +|- and *|/).
    engine.register_custom_operator("#", 160).unwrap();

    // Register a binary function named `#`
    engine.register_fn("#", |x: INT, y: INT| (x * y) - (x + y));

    assert_eq!(engine.eval_expression::<INT>("1 + 2 * 3 # 4 - 5 / 6").unwrap(), 15);

    // Register a custom operator named `=>`
    let _ = engine.register_custom_operator("=>", 160).unwrap_err();
    engine.disable_symbol("=>");
    engine.register_custom_operator("=>", 160).unwrap();
    engine.register_fn("=>", |x: INT, y: INT| (x * y) - (x + y));
    assert_eq!(engine.eval_expression::<INT>("1 + 2 * 3 => 4 - 5 / 6").unwrap(), 15);
}

#[test]
fn test_tokens_unicode_xid_ident() {
    let engine = Engine::new();
    let result = engine.eval::<INT>(
        "
            fn すべての答え() { 42 }
            すべての答え()
        ",
    );
    #[cfg(feature = "unicode-xid-ident")]
    assert_eq!(result.unwrap(), 42);

    #[cfg(not(feature = "unicode-xid-ident"))]
    let _ = result.unwrap_err();

    let result = engine.eval::<INT>(
        "
            fn _1() { 1 }
            _1()
        ",
    );
    let _ = result.unwrap_err();
}

/// Regression: `Engine::compact_script` must not fuse an operator with a
/// following character into a different token. In particular `x < -1` must not
/// compact to `x<-1`, which the lexer rejects as the invalid operator `<-`
/// ("This is not Go!"). The compacted output must always compile back.
///
/// Uses only core integer expressions so it holds under every feature set
/// (e.g. `no_function`, `no_float`, `only_i32`).
#[test]
fn test_compact_script_operator_adjacency() {
    let engine = Engine::new();

    for source in [
        "let a = 1 < -1;",  // `< -` would fuse into the invalid `<-`
        "let b = 5 - -2;",  // `- -` would fuse into the reserved `--`
        "let c = 2 * -1;",  // must stay valid
        "let d = 10 % -4;", // must stay valid
        "let e = 3 <= -2;", // `<=` must not be broken by the fix
    ] {
        // Sanity: the source itself compiles.
        engine.compile(source).unwrap();

        let compacted = engine.compact_script(source).unwrap();

        // No operator must have fused with the following `-`.
        assert!(!compacted.contains("<-") && !compacted.contains("--"), "compacted form fused an operator with `-`: {:?}", compacted);

        // The compacted form must compile back to the same program.
        engine.compile(&compacted).unwrap_or_else(|e| panic!("compacted {:?} failed to recompile: {}", compacted, e));
    }
}

/// Regression: `Engine::compact_script` must keep the text of string literals.
#[test]
fn test_compact_script_string_literals() {
    let engine = Engine::new();

    for source in [
        // Raw strings
        "#\"say \"hi\" \\n\"#",
        "##\"a\"#b\"##",
        "#\"\"#",
        "#\"a\n  b\"#",
        "`${#\"}\"`\"#}`",
        // Escaped `${`
        r"`cost \${price} $x \$ \\`",
        // The first new-line after a back-tick is skipped, the next one is not
        "`\na`",
        "`\n\na`",
        "`\r\n\r\na`",
        "`\n\na${1}\n\nb${2}`",
        // Line continuation skips spaces up to the column of the opening quote
        "\"hello \\\n                          world\"",
        "\"hello \\\r\n                          world\"",
        "\"hello \\\nworld \\\n  again\"",
        "\"a\\\n\"",
        "\"\\\n\"\"x\"",
        "`a${ \"in\\\n                             ner\" }b`",
    ] {
        let script = format!("let long_name  =  {source};  long_name");
        let compacted = engine.compact_script(&script).unwrap();

        let expected = engine.eval::<String>(&script).unwrap();
        let result = engine.eval::<String>(&compacted).unwrap_or_else(|e| panic!("compacted {compacted:?} failed to run: {e}"));

        assert_eq!(result, expected, "{compacted:?}");
    }
}

/// Regression: `Engine::compact_script` must end a `///` doc-comment with a new-line, otherwise it
/// runs into the code that follows.
#[cfg(not(feature = "no_function"))]
#[test]
fn test_compact_script_doc_comments() {
    let engine = Engine::new();

    let script = "
        /// Line 1
        /// Line 2
        fn foo() { 40 }

        /** Block */
        fn bar() { 2 }

        foo() + bar()
    ";
    let compacted = engine.compact_script(script).unwrap();

    #[cfg(feature = "metadata")]
    assert_eq!(compacted, "/// Line 1\n/// Line 2\nfn foo(){40}/** Block */fn bar(){2}foo()+bar()");
    #[cfg(not(feature = "metadata"))]
    assert_eq!(compacted, "fn foo(){40}fn bar(){2}foo()+bar()");

    assert_eq!(engine.eval::<INT>(&compacted).unwrap(), 42);
}
