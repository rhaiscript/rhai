use rhai::{Engine, EvalAltResult, ImmutableString, LexError, ParseErrorType, Position, Scope, INT};

#[test]
fn test_string() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<String>(r#""Test string: \u2764""#).unwrap(), "Test string: ❤");
    assert_eq!(engine.eval::<String>(r#""Test string: ""\u2764""""#).unwrap(), r#"Test string: "❤""#);
    assert_eq!(engine.eval::<String>("\"Test\rstring: \\u2764\"").unwrap(), "Test\rstring: ❤");
    assert_eq!(
        engine.eval::<String>("   \"Test string: \\u2764\\\n     hello, world!\"").unwrap(),
        if cfg!(not(feature = "no_position")) { "Test string: ❤ hello, world!" } else { "Test string: ❤     hello, world!" }
    );
    assert_eq!(engine.eval::<String>("     `Test string: \\u2764\nhello,\\nworld!`").unwrap(), "Test string: \\u2764\nhello,\\nworld!");
    assert_eq!(engine.eval::<String>(r#"     `Test string: \\u2764\n``hello``,\\n"world"!`"#).unwrap(), r#"Test string: \\u2764\n`hello`,\\n"world"!"#);
    assert_eq!(engine.eval::<String>("     `\nTest string: \\u2764\nhello,\\nworld!`").unwrap(), "Test string: \\u2764\nhello,\\nworld!");
    assert_eq!(engine.eval::<String>("     `\r\nTest string: \\u2764\nhello,\\nworld!`").unwrap(), "Test string: \\u2764\nhello,\\nworld!");
    assert_eq!(engine.eval::<String>(r#""Test string: \x58""#).unwrap(), "Test string: X");
    assert_eq!(engine.eval::<String>(r#""\"hello\"""#).unwrap(), r#""hello""#);
    assert_eq!(engine.eval::<String>(r##"#"Test"#"##).unwrap(), "Test");
    assert_eq!(engine.eval::<String>(r##"#"Test string: \\u2764\nhello,\nworld!"#"##).unwrap(), r#"Test string: \\u2764\nhello,\nworld!"#);
    assert_eq!(engine.eval::<String>(r###"##"Test string: #"\\u2764\nhello,\\nworld!"#"##"###).unwrap(), r##"Test string: #"\\u2764\nhello,\\nworld!"#"##);
    assert_eq!(
        engine
            .eval::<String>(
                r###"##"Test
string: "## + "\u2764""###
            )
            .unwrap(),
        "Test\nstring: ❤"
    );
    assert_eq!(
        engine
            .eval::<String>(
                r###"##"Test"
string: "## + "\u2764""###
            )
            .unwrap(),
        "Test\"\nstring: ❤"
    );
    let bad_result = *engine.eval::<String>(r###"#"Test string: \"##"###).unwrap_err();
    if let EvalAltResult::ErrorParsing(parse_error, pos) = bad_result {
        assert_eq!(parse_error, ParseErrorType::UnknownOperator("#".to_string()));
        assert_eq!(pos, Position::new(1, 19));
    } else {
        panic!("Wrong error type: {}", bad_result);
    }
    let bad_result = *engine
        .eval::<String>(
            r###"##"Test string:
    \"#"###,
        )
        .unwrap_err();
    if let EvalAltResult::ErrorParsing(parse_error, pos) = bad_result {
        assert_eq!(parse_error, ParseErrorType::BadInput(LexError::UnterminatedString));
        assert_eq!(pos, Position::new(1, 1));
    } else {
        panic!("Wrong error type: {}", bad_result);
    }

    assert_eq!(engine.eval::<String>(r#""foo" + "bar""#).unwrap(), "foobar");

    assert!(engine.eval::<bool>(r#"let y = "hello, world!"; "world" in y"#).unwrap());
    assert!(engine.eval::<bool>(r#"let y = "hello, world!"; 'w' in y"#).unwrap());
    assert!(!engine.eval::<bool>(r#"let y = "hello, world!"; "hey" in y"#).unwrap());

    assert_eq!(engine.eval::<String>(r#""foo" + 123"#).unwrap(), "foo123");

    #[cfg(not(feature = "no_object"))]
    assert_eq!(engine.eval::<String>("to_string(42)").unwrap(), "42");

    #[cfg(not(feature = "no_index"))]
    assert_eq!(engine.eval::<char>(r#"let y = "hello"; y[1]"#).unwrap(), 'e');

    #[cfg(not(feature = "no_index"))]
    assert_eq!(engine.eval::<char>(r#"let y = "hello"; y[-1]"#).unwrap(), 'o');

    #[cfg(not(feature = "no_index"))]
    assert_eq!(engine.eval::<char>(r#"let y = "hello"; y[-4]"#).unwrap(), 'e');

    #[cfg(not(feature = "no_object"))]
    assert_eq!(engine.eval::<INT>(r#"let y = "hello"; y.len"#).unwrap(), 5);

    #[cfg(not(feature = "no_object"))]
    assert_eq!(engine.eval::<INT>(r#"let y = "hello"; y.clear(); y.len"#).unwrap(), 0);

    assert_eq!(engine.eval::<INT>(r#"let y = "hello"; len(y)"#).unwrap(), 5);

    #[cfg(not(feature = "no_object"))]
    #[cfg(not(feature = "no_index"))]
    assert_eq!(engine.eval::<char>(r#"let y = "hello"; y[y.len-1]"#).unwrap(), 'o');

    #[cfg(not(feature = "no_float"))]
    assert_eq!(engine.eval::<String>(r#""foo" + 123.4556"#).unwrap(), "foo123.4556");
}
#[cfg(not(feature = "no_index"))]
#[test]
fn test_string_index() {
    let engine = Engine::new();
    // char index
    assert_eq!(engine.eval::<char>(r#"let y = "hello"; y[-4]"#).unwrap(), 'e');

    // range index

    // range index returns a string
    assert_eq!(engine.eval::<char>(r#"let y = "hello"; y[1..2]"#).unwrap_err().to_string(), "Output type incorrect: string (expecting char)");

    // 1..3
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..3]"#).unwrap(), "el");
    // 0..5
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[..]"#).unwrap(), "hello");
    // 0..2
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[..2]"#).unwrap(), "he");
    // 1..4
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..-1]"#).unwrap(), "ell");
    // 1..1
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..-4]"#).unwrap(), "");
    // 2..1
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[2..-4]"#).unwrap(), "");
    // overflow index
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[0..18]"#).unwrap(), "hello");
    // overflow negative index
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[2..-18]"#).unwrap(), "");

    // inclusive range
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..=3]"#).unwrap(), "ell");
    // 0..=5
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[..=]"#).unwrap(), "hello");
    // 0..=2
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[..=2]"#).unwrap(), "hel");
    // 1..=4
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..=-1]"#).unwrap(), "ello");
    // 1..=1
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..=-4]"#).unwrap(), "e");
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..=1]"#).unwrap(), "e");
    // 4..=4
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[-1..=-1]"#).unwrap(), "o");
    // 2..=1
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[2..=1]"#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[2..-4]"#).unwrap(), "");
    // overflow index
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[0..18]"#).unwrap(), "hello");
    // overflow negative index
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[2..-18]"#).unwrap(), "");
    // overflow
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[..=] = "x"; y"#).unwrap(), "x");
    // overflow
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[..] = "x"; y"#).unwrap(), "x");
    // overflow
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; crop(y, ..); y"#).unwrap(), "hello");
    // overflow
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; crop(y, ..=); y"#).unwrap(), "hello");

    // mut slice index
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1] = 'i'; y"#).unwrap(), "hillo");
    // mut slice index
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..2] = "i"; y"#).unwrap(), "hillo");
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..3] = "i"; y"#).unwrap(), "hilo");
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..3] = "iii"; y"#).unwrap(), "hiiilo");
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..=2] = "iii"; y"#).unwrap(), "hiiilo");
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..=2] = y[2..]; y"#).unwrap(), "hllolo");

    // new string will not be affected by mut slice index on old string.
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[1..=2] = y[2..]; let s2 = y[1..]; s2[1..20] = "abc"; y"#).unwrap(), "hllolo");

    assert_eq!(
        engine
            .eval::<String>(
                r#"
                    let y = "hello";
                    let s2 = y[1..];
                    s2[1..20] = "abc";
                    if (s2 == "eabc") {
                        y[2] = 'd';
                    }
                    y[3..] = "xyz";
                    y[4] = '\u2764';
                    y[6..] = "\u2764\u2764";
                    
                    y
                "#
            )
            .unwrap(),
        "hedx❤z❤❤"
    );
}
#[cfg(not(feature = "no_index"))]
#[test]
fn test_string_slice_empty_assignment() {
    let engine = Engine::new();

    // A range with end < start is empty, so the text is inserted at the start of the range
    assert_eq!(engine.eval::<String>(r#"let y = "a"; y[1..-1] = "***"; y"#).unwrap(), "a***");
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[3..=1] = "X"; y"#).unwrap(), "helXlo");
}
#[cfg(not(feature = "no_index"))]
#[test]
fn test_string_index_negative_set() {
    let engine = Engine::new();

    // A negative index counts from the end, as when reading
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[-1] = 'x'; y"#).unwrap(), "hellx");
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[-2] = 'x'; y"#).unwrap(), "helxo");
    assert_eq!(engine.eval::<String>(r#"let y = "hello"; y[-5] = 'x'; y"#).unwrap(), "xello");
    assert_eq!(engine.eval::<String>(r#"let y = "\u2764\u2764 hi"; y[-4] = 'x'; y"#).unwrap(), "❤x hi");
    assert!(matches!(*engine.eval::<String>(r#"let y = "hello"; y[-6] = 'x'; y"#).unwrap_err(), EvalAltResult::ErrorStringBounds(5, -6, ..)));
}
#[test]
fn test_string_dynamic() {
    let engine = Engine::new();
    let mut scope = Scope::new();
    scope.push("x", "foo");
    scope.push("y", "foo");
    scope.push("z", "foo");

    assert!(engine.eval_with_scope::<bool>(&mut scope, r#"x == "foo""#).unwrap());
    assert!(engine.eval_with_scope::<bool>(&mut scope, r#"y == "foo""#).unwrap());
    assert!(engine.eval_with_scope::<bool>(&mut scope, r#"z == "foo""#).unwrap());
}

#[test]
fn test_string_mut() {
    let mut engine = Engine::new();

    engine.register_fn("foo", |s: &str| s.len() as INT);
    engine.register_fn("bar", |s: String| s.len() as INT);
    engine.register_fn("baz", |s: &mut String| s.len());

    assert_eq!(engine.eval::<char>(r#"pop("hello")"#).unwrap(), 'o');
    assert_eq!(engine.eval::<String>(r#"pop("hello", 3)"#).unwrap(), "llo");
    assert_eq!(engine.eval::<String>(r#"pop("hello", 10)"#).unwrap(), "hello");
    assert_eq!(engine.eval::<String>(r#"pop("hello", -42)"#).unwrap(), "");

    assert_eq!(engine.eval::<INT>(r#"foo("hello")"#).unwrap(), 5);
    assert_eq!(engine.eval::<INT>(r#"bar("hello")"#).unwrap(), 5);
    assert!(matches!(
        *engine.eval::<INT>(r#"baz("hello")"#).unwrap_err(),
        EvalAltResult::ErrorFunctionNotFound(f, ..) if f == "baz (&str | ImmutableString | String)"
    ));
}

#[cfg(not(feature = "no_object"))]
#[test]
fn test_string_substring() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<String>(r#"let x = "hello! \u2764\u2764\u2764"; x.sub_string(-2, 2)"#).unwrap(), "❤❤");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.sub_string(1, 5)"#).unwrap(), "❤❤ he");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.sub_string(1)"#).unwrap(), "❤❤ hello! ❤❤❤");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.sub_string(99)"#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.sub_string(1, -1)"#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.sub_string(1, 999)"#).unwrap(), "❤❤ hello! ❤❤❤");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.crop(1, -1); x"#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.crop(4, 6); x"#).unwrap(), "hello!");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.crop(1, 999); x"#).unwrap(), "❤❤ hello! ❤❤❤");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x -= 'l'; x"#).unwrap(), "❤❤❤ heo! ❤❤❤");
    assert_eq!(engine.eval::<String>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x -= "\u2764\u2764"; x"#).unwrap(), "❤ hello! ❤");
    assert_eq!(engine.eval::<INT>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.index_of('\u2764')"#).unwrap(), 0);
    assert_eq!(engine.eval::<INT>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.index_of('\u2764', 5)"#).unwrap(), 11);
    assert_eq!(engine.eval::<INT>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.index_of('\u2764', -6)"#).unwrap(), 11);
    assert_eq!(engine.eval::<INT>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.index_of('\u2764', 999)"#).unwrap(), -1);
    assert_eq!(engine.eval::<INT>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.index_of('x')"#).unwrap(), -1);
}

#[test]
fn test_string_subtract_from_empty() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<String>(r#""" - "abc""#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = ""; x - "abc""#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = ""; x -= "abc"; x"#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = "abc"; x -= "abc"; x -= "abc"; x"#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = ""; x -= 'a'; x"#).unwrap(), "");

    let empty = ImmutableString::new();
    let abc: ImmutableString = "abc".into();

    assert_eq!(empty.clone() - abc.clone(), "");
    assert_eq!(&empty - &abc, "");
    assert_eq!(empty.clone() - "abc", "");
    assert_eq!(&empty - "abc", "");
    assert_eq!(empty.clone() - "abc".to_string(), "");
    assert_eq!(&empty - "abc".to_string(), "");

    let mut x = empty.clone();
    x -= &abc;
    assert_eq!(x, "");
    x -= abc;
    assert_eq!(x, "");
}

#[test]
fn test_string_empty_inclusive_range() {
    let engine = Engine::new();

    // An inclusive range with end < start is empty, same as `3..3`
    assert_eq!(engine.eval::<String>(r#"let x = "hello"; sub_string(x, 3..=2)"#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = "hello"; sub_string(x, 0..=-1)"#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = "hello"; sub_string(x, 3..=3)"#).unwrap(), "l");
    assert_eq!(engine.eval::<String>(r#"let x = "hello"; crop(x, 3..=2); x"#).unwrap(), "");
    assert_eq!(engine.eval::<String>(r#"let x = "hello"; crop(x, 3..=3); x"#).unwrap(), "l");
}

#[test]
fn test_string_pad() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<String>(r#"let x = "hello"; pad(x, 8, '!'); x"#).unwrap(), "hello!!!");
    assert_eq!(engine.eval::<String>(r#"let x = "hello"; pad(x, 11, "(!)"); x"#).unwrap(), "hello(!)(!)");
    // An empty padding string cannot lengthen the string, so nothing is done
    assert_eq!(engine.eval::<String>(r#"let x = "hello"; pad(x, 10, ""); x"#).unwrap(), "hello");
}

#[cfg(not(feature = "no_object"))]
#[test]
fn test_string_format() {
    #[derive(Debug, Clone)]
    struct TestStruct {
        field: i64,
    }

    let mut engine = Engine::new();

    engine
        .register_type_with_name::<TestStruct>("TestStruct")
        .register_fn("new_ts", || TestStruct { field: 42 })
        .register_fn("to_string", |ts: TestStruct| format!("TS={}", ts.field))
        .register_fn("to_debug", |ts: TestStruct| format!("!!!TS={}!!!", ts.field));

    assert_eq!(engine.eval::<String>(r#"let x = new_ts(); "foo" + x"#).unwrap(), "fooTS=42");
    assert_eq!(engine.eval::<String>(r#"let x = new_ts(); x + "foo""#).unwrap(), "TS=42foo");
    #[cfg(not(feature = "no_index"))]
    assert_eq!(engine.eval::<String>(r#"let x = [new_ts()]; "foo" + x"#).unwrap(), "foo[!!!TS=42!!!]");
    assert_eq!(engine.eval::<String>(r#"let x = new_ts(); `foo${x}`"#).unwrap(), "fooTS=42");
    assert_eq!(engine.eval::<String>(r#"let s = ""; for i in 0..3 { s += `${new_ts()},`; } s"#).unwrap(), "TS=42,TS=42,TS=42,");
    #[cfg(not(feature = "no_function"))]
    assert_eq!(engine.eval::<String>(r#"fn f() { `<${new_ts()}>` } f() + f()"#).unwrap(), "<TS=42><TS=42>");
}

#[test]
fn test_string_fn() {
    let mut engine = Engine::new();

    engine.register_fn("set_to_x", |ch: &mut char| *ch = 'X');

    #[cfg(not(feature = "no_index"))]
    #[cfg(not(feature = "no_object"))]
    assert_eq!(engine.eval::<String>(r#"let x="foo"; x[0].set_to_x(); x"#).unwrap(), "Xoo");
    #[cfg(not(feature = "no_index"))]
    assert_eq!(engine.eval::<String>(r#"let x="foo"; set_to_x(x[0]); x"#).unwrap(), "foo");

    engine
        .register_fn("foo1", |s: &str| s.len() as INT)
        .register_fn("foo2", |s: ImmutableString| s.len() as INT)
        .register_fn("foo3", |s: String| s.len() as INT)
        .register_fn("foo4", |s: &mut ImmutableString| s.len() as INT);

    assert_eq!(engine.eval::<INT>(r#"foo1("hello")"#).unwrap(), 5);
    assert_eq!(engine.eval::<INT>(r#"foo2("hello")"#).unwrap(), 5);
    assert_eq!(engine.eval::<INT>(r#"foo3("hello")"#).unwrap(), 5);
    assert_eq!(engine.eval::<INT>(r#"foo4("hello")"#).unwrap(), 5);
}

#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "no_index"))]
#[test]
fn test_string_split() {
    let engine = Engine::new();

    assert_eq!(engine.eval::<INT>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.split(' ').len"#).unwrap(), 3);
    assert_eq!(engine.eval::<INT>(r#"let x = "\u2764\u2764\u2764 hello! \u2764\u2764\u2764"; x.split("hello").len"#).unwrap(), 2);

    // Verify that split/split_rev work on const strings (regression test for issue #1081).
    assert_eq!(engine.eval::<INT>(r#"const x = "a,b,c"; x.split(",").len"#).unwrap(), 3);
    assert_eq!(engine.eval::<INT>(r#"const x = "a,b,c"; x.split(",", 2).len"#).unwrap(), 2);
    assert_eq!(engine.eval::<INT>(r#"const x = "a,b,c"; x.split(',').len"#).unwrap(), 3);
    assert_eq!(engine.eval::<INT>(r#"const x = "a,b,c"; x.split(',', 2).len"#).unwrap(), 2);
    assert_eq!(engine.eval::<INT>(r#"const x = "a b c"; x.split().len"#).unwrap(), 3);
    assert_eq!(engine.eval::<INT>(r#"const x = "a,b,c"; x.split(3).len"#).unwrap(), 2);
    assert_eq!(engine.eval::<INT>(r#"const x = "a,b,c"; x.split_rev(",").len"#).unwrap(), 3);
    assert_eq!(engine.eval::<INT>(r#"const x = "a,b,c"; x.split_rev(",", 2).len"#).unwrap(), 2);
    assert_eq!(engine.eval::<INT>(r#"const x = "a,b,c"; x.split_rev(',').len"#).unwrap(), 3);
    assert_eq!(engine.eval::<INT>(r#"const x = "a,b,c"; x.split_rev(',', 2).len"#).unwrap(), 2);
}

#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "no_index"))]
#[test]
fn test_string_split_at() {
    let engine = Engine::new();

    // Index 0 cuts at the start, so the whole string goes into the second part
    assert_eq!(engine.eval::<String>(r#"let r = "hello".split(0); r[0] + "|" + r[1]"#).unwrap(), "|hello");
    assert_eq!(engine.eval::<String>(r#"let r = "hello".split(2); r[0] + "|" + r[1]"#).unwrap(), "he|llo");
    assert_eq!(engine.eval::<String>(r#"let r = "hello".split(-5); r[0] + "|" + r[1]"#).unwrap(), "|hello");
    assert_eq!(engine.eval::<String>(r#"let r = "hello".split(-1); r[0] + "|" + r[1]"#).unwrap(), "hell|o");
    assert_eq!(engine.eval::<String>(r#"let r = "hello".split(5); r[0] + "|" + r[1]"#).unwrap(), "hello|");
}

#[test]
fn test_string_interpolated() {
    // Make sure strings interpolation works even under raw
    let engine = Engine::new_raw();

    assert_eq!(engine.eval::<String>("`${}`").unwrap(), "");

    assert_eq!(
        engine
            .eval::<String>(
                "
                    let x = 40;
                    `hello ${x+2} worlds!`
                "
            )
            .unwrap(),
        "hello 42 worlds!"
    );

    assert_eq!(
        engine
            .eval::<String>(
                r#"
                    let x = 40;
                    "hello ${x+2} worlds!"
                "#
            )
            .unwrap(),
        "hello ${x+2} worlds!"
    );

    assert_eq!(
        engine
            .eval::<String>(
                "
                    const x = 42;
                    `hello ${x} worlds!`
                "
            )
            .unwrap(),
        "hello 42 worlds!"
    );

    assert_eq!(engine.eval::<String>("`hello ${}world!`").unwrap(), "hello world!");

    assert_eq!(engine.eval::<String>(r"`hello \${world}`").unwrap(), "hello ${world}");

    assert_eq!(engine.eval::<String>(r"`price: \$5`").unwrap(), r"price: \$5");

    assert_eq!(
        engine
            .eval::<String>(
                r"
                  let x = 7;
                  `literal \${a} value ${x}`
                "
            )
            .unwrap(),
        "literal ${a} value 7"
    );

    assert_eq!(engine.eval::<String>(r"`\\$x`").unwrap(), r"\\$x");
    assert_eq!(engine.eval::<String>(r"`trailing$`").unwrap(), "trailing$");

    assert_eq!(engine.eval::<String>(r"`trailing\$`").unwrap(), r"trailing\$");

    assert_eq!(
        engine
            .eval::<String>(
                "
                    const x = 42;
                    `${x} worlds!`
                "
            )
            .unwrap(),
        "42 worlds!"
    );

    assert_eq!(
        engine
            .eval::<String>(
                "
                    const x = 42;
                    `hello ${x}`
                "
            )
            .unwrap(),
        "hello 42"
    );

    assert_eq!(
        engine
            .eval::<String>(
                "
                    const x = 20;
                    `hello ${let y = x + 1; `${y * 2}`} worlds!`
                "
            )
            .unwrap(),
        "hello 42 worlds!"
    );

    assert_eq!(
        engine
            .eval::<String>(
                r#"
                    let x = 42;
                    let y = 123;
                
                `
Undeniable logic:
1) Hello, ${let w = `${x} world`; if x > 1 { w += "s" } w}!
2) If ${y} > ${x} then it is ${y > x}!
`
                "#
            )
            .unwrap(),
        "Undeniable logic:\n1) Hello, 42 worlds!\n2) If 123 > 42 then it is true!\n",
    );
}

#[test]
fn test_immutable_string() {
    let x: ImmutableString = "hello".into();
    assert_eq!(x, "hello");
    assert!(x == "hello");
    assert!(&x == "hello");
    assert!("hello" == x);
    assert!("hello" == &x);

    let s2 = String::from("hello");
    let s3: ImmutableString = s2.clone().into();
    assert_eq!(s2, s3);
    let s3: ImmutableString = (&s2).into();
    assert_eq!(s2, s3);

    assert!(x == s2);
    assert!(&x == s2);
    assert!(x == &s2);
    assert!(&x == &s2);

    assert!(s2 == x);
    assert!(&s2 == x);
    assert!(s2 == &x);
    assert!(&s2 == &x);

    assert!(x >= s2);
    assert!(&x >= s2);
    assert!(x >= &s2);
    assert!(&x >= &s2);

    assert!(s2 >= x);
    assert!(&s2 >= x);
    assert!(s2 >= &x);
    assert!(&s2 >= &x);

    let _sx: String = x.clone().into();
    let _sx: String = (&x).into();
    let _ssx: Box<str> = x.clone().into();
    let _ssx: Box<str> = (&x).into();
}

#[cfg(feature = "internals")]
#[test]
fn test_string_interner_eviction() {
    let mut interner = rhai::StringsInterner::new(8);
    let mut in_use = Vec::new();

    // A string is only interned the second time it is seen.
    for len in 1..=9 {
        let text = "x".repeat(len);
        let _ = interner.get(text.as_str());
        let s = interner.get(text.as_str());

        if len == 6 {
            in_use.push(s);
        }
    }

    // The ninth string removes the longest ones that are not in use, except itself.
    let mut lengths: Vec<_> = (1..=9).filter(|&len| format!("{interner:?}").contains(&format!("\"{}\"", "x".repeat(len)))).collect();
    lengths.sort();

    assert_eq!(lengths, [1, 2, 3, 6, 9]);
}

#[cfg(not(feature = "no_index"))]
#[test]
fn test_string_slice_update() {
    let engine = Engine::new();

    for (script, expected) in [
        (r#"let s = "hello world"; s[6..11][0] = 'W'; s"#, "hello World"),
        (r#"let s = "hello world"; s[6..11][0..2] = "WWW"; s"#, "hello WWWrld"),
        #[cfg(not(feature = "no_object"))]
        (r#"let s = "hello world"; s[6..11].make_upper(); s"#, "hello WORLD"),
        #[cfg(not(feature = "no_object"))]
        (r#"let s = "hello world"; s[6..11].replace("w", "www"); s"#, "hello wwworld"),
        #[cfg(not(feature = "no_object"))]
        (r#"let s = "hello world"; s[6..11][0].make_upper(); s"#, "hello World"),
        #[cfg(not(feature = "no_object"))]
        (r#"let s = "hello world"; s[6..11].to_upper(); s"#, "hello world"),
    ] {
        assert_eq!(engine.eval::<String>(script).unwrap(), expected, "{script}");
    }
}
