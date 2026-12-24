#[cfg(not(feature = "metadata"))]
mod without_metadata {
    #[test]
    #[cfg(not(feature = "no_function"))]
    #[cfg(not(feature = "no_index"))]
    #[cfg(not(feature = "no_object"))]
    fn test_parse_json() {
        let engine = rhai::Engine::new();
        let mut scope = rhai::Scope::new();

        let map = engine
            .eval_with_scope::<rhai::Map>(
                &mut scope,
                r#"
                parse_json("{\
                    \"name\": \"John Doe\",\
                    \"age\": 43,\
                    \"address\": {\
                        \"street\": \"10 Downing Street\",\
                        \"city\": \"London\"\
                    },\
                    \"phones\": [\
                        \"+44 1234567\",\
                        \"+44 2345678\"\
                    ]\
                }")
            "#,
            )
            .unwrap();

        assert_eq!(map.len(), 4);
        assert_eq!(map["name"].clone().into_immutable_string().expect("name should exist"), "John Doe");
        assert_eq!(map["age"].as_int().expect("age should exist"), 43);
        assert_eq!(map["phones"].clone().into_typed_array::<String>().expect("phones should exist"), ["+44 1234567", "+44 2345678"]);

        let address = map["address"].as_map_ref().expect("address should exist");
        assert_eq!(address["city"].clone().into_immutable_string().expect("address.city should exist"), "London");
        assert_eq!(address["street"].clone().into_immutable_string().expect("address.street should exist"), "10 Downing Street");
    }

    #[test]
    #[cfg(not(feature = "no_function"))]
    #[cfg(not(feature = "no_object"))]
    #[cfg(not(feature = "no_float"))]
    fn test_parse_json_scientific_notation() {
        let engine = rhai::Engine::new();
        let mut scope = rhai::Scope::new();

        let map = engine
            .eval_with_scope::<rhai::Map>(
                &mut scope,
                r#"
                parse_json("{\
                    \"positive_exp\": 1.23e4,\
                    \"negative_exp\": 1.5e-5,\
                    \"capital_e\": 2.5E+10,\
                    \"integer_exp\": 3e2,\
                    \"zero_exp\": 4.2e0\
                }")
            "#,
            )
            .unwrap();

        assert_eq!(map.len(), 5);
        assert_eq!(map["positive_exp"].as_float().expect("positive_exp should exist"), 1.23e4);
        assert_eq!(map["negative_exp"].as_float().expect("negative_exp should exist"), 1.5e-5);
        assert_eq!(map["capital_e"].as_float().expect("capital_e should exist"), 2.5E+10);
        assert_eq!(map["integer_exp"].as_float().expect("integer_exp should exist"), 3e2);
        assert_eq!(map["zero_exp"].as_float().expect("zero_exp should exist"), 4.2e0);
    }

    #[test]
    #[cfg(feature = "no_index")]
    #[cfg(not(feature = "no_object"))]
    #[cfg(not(feature = "no_function"))]
    fn test_parse_json_err_no_index() {
        let engine = rhai::Engine::new();
        let mut scope = rhai::Scope::new();

        let err = engine
            .eval_with_scope::<rhai::Dynamic>(
                &mut scope,
                r#"
                parse_json("{\
                    \"v\": [\
                        1,\
                        2\
                    ]\
                }")
            "#,
            )
            .unwrap_err();

        assert!(matches!(err.as_ref(), rhai::EvalAltResult::ErrorParsing(
            rhai::ParseErrorType::BadInput(rhai::LexError::UnexpectedInput(token)), pos)
                if token == "[" && *pos == rhai::Position::new(1, 7)));
    }

    #[test]
    #[cfg(feature = "no_object")]
    #[cfg(not(feature = "no_function"))]
    fn test_parse_json_err_no_object() {
        let engine = rhai::Engine::new();
        let mut scope = rhai::Scope::new();

        let err = engine
            .eval_with_scope::<rhai::Dynamic>(
                &mut scope,
                r#"
                parse_json("{\
                    \"v\": {\
                        \"a\": 1,\
                        \"b\": 2,\
                    }\
                }")
            "#,
            )
            .unwrap_err();

        assert!(matches!(err.as_ref(), rhai::EvalAltResult::ErrorFunctionNotFound(msg, pos)
            if msg == "parse_json (&str | ImmutableString | String)" && *pos == rhai::Position::new(2, 13)));
    }
}

#[cfg(feature = "metadata")]
mod with_metadata {
    #[test]
    #[cfg(not(feature = "no_function"))]
    #[cfg(not(feature = "no_index"))]
    #[cfg(not(feature = "no_object"))]
    fn test_parse_json() {
        let engine = rhai::Engine::new();
        let mut scope = rhai::Scope::new();

        let map = engine
            .eval_with_scope::<rhai::Map>(
                &mut scope,
                r#"
                parse_json("{\
                    \"name\": \"John Doe\",\
                    \"age\": 43,\
                    \"address\": {\
                        \"street\": \"10 Downing Street\",\
                        \"city\": \"London\"\
                    },\
                    \"phones\": [\
                        \"+44 1234567\",\
                        \"+44 2345678\"\
                    ]\
                }")
            "#,
            )
            .unwrap();

        assert_eq!(map.len(), 4);
        assert_eq!(map["name"].clone().into_immutable_string().expect("name should exist"), "John Doe");
        assert_eq!(map["age"].as_int().expect("age should exist"), 43);
        assert_eq!(map["phones"].clone().into_typed_array::<String>().expect("phones should exist"), ["+44 1234567", "+44 2345678"]);

        let address = map["address"].as_map_ref().expect("address should exist");
        assert_eq!(address["city"].clone().into_immutable_string().expect("address.city should exist"), "London");
        assert_eq!(address["street"].clone().into_immutable_string().expect("address.street should exist"), "10 Downing Street");
    }

    #[test]
    #[cfg(not(feature = "no_function"))]
    #[cfg(not(feature = "no_object"))]
    #[cfg(not(feature = "no_float"))]
    fn test_parse_json_scientific_notation() {
        let engine = rhai::Engine::new();
        let mut scope = rhai::Scope::new();

        let map = engine
            .eval_with_scope::<rhai::Map>(
                &mut scope,
                r#"
                parse_json("{\
                    \"positive_exp\": 1.23e4,\
                    \"negative_exp\": 1.5e-5,\
                    \"capital_e\": 2.5E+10,\
                    \"integer_exp\": 3e2,\
                    \"zero_exp\": 4.2e0\
                }")
            "#,
            )
            .unwrap();

        assert_eq!(map.len(), 5);
        assert_eq!(map["positive_exp"].as_float().expect("positive_exp should exist"), 1.23e4);
        assert_eq!(map["negative_exp"].as_float().expect("negative_exp should exist"), 1.5e-5);
        assert_eq!(map["capital_e"].as_float().expect("capital_e should exist"), 2.5E+10);
        assert_eq!(map["integer_exp"].as_float().expect("integer_exp should exist"), 3e2);
        assert_eq!(map["zero_exp"].as_float().expect("zero_exp should exist"), 4.2e0);
    }

    #[test]
    #[cfg(feature = "no_index")]
    #[cfg(not(feature = "no_object"))]
    #[cfg(not(feature = "no_function"))]
    fn test_parse_json_err_no_index() {
        let engine = rhai::Engine::new();
        let mut scope = rhai::Scope::new();

        let err = engine
            .eval_with_scope::<rhai::Dynamic>(
                &mut scope,
                r#"
                parse_json("{\
                    \"v\": [\
                        1,\
                        2\
                    ]\
                }")
            "#,
            )
            .unwrap_err();

        assert!(matches!(err.as_ref(), rhai::EvalAltResult::ErrorRuntime(msg, pos)
                if msg.is_string() && *pos == rhai::Position::new(2, 17)));
    }

    #[test]
    #[cfg(feature = "no_object")]
    #[cfg(not(feature = "no_function"))]
    fn test_parse_json_err_no_object() {
        let engine = rhai::Engine::new();
        let mut scope = rhai::Scope::new();

        let err = engine
            .eval_with_scope::<rhai::Dynamic>(
                &mut scope,
                r#"
                parse_json("{\
                    \"v\": {\
                        \"a\": 1,\
                        \"b\": 2,\
                    }\
                }")
            "#,
            )
            .unwrap_err();

        assert!(matches!(err.as_ref(), rhai::EvalAltResult::ErrorFunctionNotFound(msg, pos)
            if msg == "parse_json (&str | ImmutableString | String)" && *pos == rhai::Position::new(2, 17)));
    }
}

#[test]
#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "no_ast"))]
fn test_parse_json_escapes() {
    let engine = rhai::Engine::new();

    let map = engine.parse_json(r#"{"s": "\ud83d\ude00", "p": "a\/b", "c": "\b\f"}"#, true).unwrap();

    assert_eq!(map["s"].clone().into_immutable_string().expect("s should exist"), "\u{1F600}");
    assert_eq!(map["p"].clone().into_immutable_string().expect("p should exist"), "a/b");
    assert_eq!(map["c"].clone().into_immutable_string().expect("c should exist"), "\u{8}\u{c}");
}

#[test]
#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "no_ast"))]
fn test_parse_json_lone_surrogate() {
    let engine = rhai::Engine::new();

    assert!(engine.parse_json(r#"{"s": "\ud83d"}"#, true).is_err());
    assert!(engine.parse_json(r#"{"s": "\ude00"}"#, true).is_err());
    assert!(engine.parse_json(r#"{"s": "\ud83d\u0041"}"#, true).is_err());
}

#[test]
#[cfg(not(feature = "metadata"))]
#[cfg(not(feature = "no_object"))]
#[cfg(not(feature = "no_ast"))]
fn test_parse_json_script_escapes() {
    let engine = rhai::Engine::new();

    let map = engine.eval::<rhai::Map>(r#"parse_json("{\"s\": \"\\ud83d\\ude00\", \"p\": \"a\\/b\", \"c\": \"\\b\\f\"}")"#).unwrap();

    assert_eq!(map["s"].clone().into_immutable_string().expect("s should exist"), "\u{1F600}");
    assert_eq!(map["p"].clone().into_immutable_string().expect("p should exist"), "a/b");
    assert_eq!(map["c"].clone().into_immutable_string().expect("c should exist"), "\u{8}\u{c}");
}

#[test]
#[cfg(not(feature = "no_ast"))]
fn test_string_json_escapes_still_refused() {
    let engine = rhai::Engine::new();

    assert!(engine.eval::<String>(r#""\/""#).is_err());
    assert!(engine.eval::<String>(r#""\b""#).is_err());
    assert!(engine.eval::<String>(r#""\ud83d\ude00""#).is_err());
}
