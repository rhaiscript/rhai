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

/// `Engine::compact_script_keep_lines` must leave every token on the line it has in the source, so
/// that an error in the compacted script has the right line number.
#[cfg(not(feature = "no_position"))]
#[test]
fn test_compact_script_keep_lines() {
    let engine = Engine::new();

    let source = "
        // a comment
        let a = 1;   /* a block
        comment */ let b = -2;

        let c = `
            first ${ a +

                b } second
            third`;
        let d = #\"raw
            text\"#;
        let e = \"joined \\
                 up\"; let f = 1 <
            -1;
        //
        if a == 1 {
            a += 1;
        }
        missing";

    let compacted = engine.compact_script_keep_lines(source).unwrap();

    assert!(compacted.len() < source.len());
    assert!(!compacted.contains("//") && !compacted.contains("/*"), "{:?}", compacted);

    let lines: Vec<_> = compacted.split('\n').collect();
    assert_eq!(lines.len(), source.split('\n').count(), "{:?}", compacted);

    for (text, line) in [("let a=1;", 3), ("let b=-2;", 4), ("let c=", 6), ("b}", 9), ("let d=", 11), ("let e=", 13), ("let f=1<", 14), ("-1;", 15), ("a+=1;", 18), ("missing", 20)] {
        assert!(lines[line - 1].contains(text), "line {} has no {:?}: {:?}", line, text, compacted);
    }

    // Compacting again changes nothing
    assert_eq!(engine.compact_script_keep_lines(&compacted).unwrap(), compacted);

    // An error has the line number of the source
    for script in [source, &compacted] {
        assert_eq!(engine.run(script).unwrap_err().position().line(), Some(20), "{:?}", script);
    }

    // `compact_script` still removes the line breaks
    assert_eq!(engine.compact_script("let a = 1;\n\nlet b = 2;").unwrap(), "let a=1;let b=2;");
}

/// `Engine::compact_script_keep_lines` must not change the value of a string.
#[test]
fn test_compact_script_keep_lines_strings() {
    let engine = Engine::new();

    for (source, expected) in [
        ("let x = `\na`;\n\nx", "a"),
        ("let x = `\n\na`;\nx", "\na"),
        ("let x = `\na ${\n\n1 } b\n${ 2\n}\n`;\nx", "a 1 b\n2\n"),
        ("let x = #\"a\n  b\"#;\nx", "a\n  b"),
        ("let x =\n\"a \\\nb\";\nx", "a b"),
    ] {
        assert_eq!(engine.eval::<String>(source).unwrap(), expected, "source {:?}", source);

        let compacted = engine.compact_script_keep_lines(source).unwrap();
        assert_eq!(engine.eval::<String>(&compacted).unwrap(), expected, "compacted {:?}", compacted);
    }
}

/// Doc-comments are kept under `metadata`, and the function after them stays on its line.
#[cfg(not(feature = "no_function"))]
#[cfg(not(feature = "no_position"))]
#[test]
fn test_compact_script_keep_lines_doc_comments() {
    let engine = Engine::new();

    let source = "
        /// Line 1
        /// Line 2
        fn foo() { 40 }

        /** Block
            comment */
        fn bar() { 2 }

        foo() + bar() + missing";

    let compacted = engine.compact_script_keep_lines(source).unwrap();
    let lines: Vec<_> = compacted.split('\n').collect();

    assert!(lines[3].contains("fn foo()"), "{:?}", compacted);
    assert!(lines[7].contains("fn bar()"), "{:?}", compacted);
    assert_eq!(engine.run(&compacted).unwrap_err().position().line(), Some(10), "{:?}", compacted);
}
