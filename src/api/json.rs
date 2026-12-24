//! Module that defines JSON manipulation functions for [`Engine`].
#![cfg(not(feature = "no_object"))]

#[cfg(not(feature = "no_ast"))]
use crate::parser::{ParseSettingFlags, ParseState};
use crate::types::dynamic::Union;
#[cfg(not(feature = "no_ast"))]
use crate::types::Token;
use crate::{Dynamic, Engine, Map};
#[cfg(not(feature = "no_ast"))]
use crate::{LexError, RhaiResultOf};
use std::fmt::Write;
#[cfg(feature = "no_std")]
use std::prelude::v1::*;

impl Engine {
    /// Parse a JSON string into an [object map][Map].
    ///
    /// This is a light-weight alternative to using, say, [`serde_json`](https://crates.io/crates/serde_json)
    /// to deserialize the JSON.
    ///
    /// Not available under `no_object`.
    ///
    /// The JSON string must be an object hash.  It cannot be a simple primitive value.
    ///
    /// The text is not evaluated as a script: only JSON literals, objects, arrays and comments
    /// are accepted. Expressions, identifiers and function calls are syntax errors.
    ///
    /// Set `has_null` to `true` in order to map `null` values to `()`.
    /// Setting it to `false` causes a syntax error for any `null` value.
    ///
    /// JSON sub-objects are handled transparently.
    ///
    /// This function can be used together with [`format_map_as_json`] to work with JSON texts
    /// without using the [`serde_json`](https://crates.io/crates/serde_json) crate (which is heavy).
    ///
    /// # Example
    ///
    /// ```
    /// # fn main() -> Result<(), Box<rhai::EvalAltResult>> {
    /// use rhai::{Engine, Map};
    ///
    /// let engine = Engine::new();
    ///
    /// let map = engine.parse_json(r#"
    /// {
    ///     "a": 123,
    ///     "b": 42,
    ///     "c": {
    ///         "x": false,
    ///         "y": true,
    ///         "z": '$'
    ///     },
    ///     "d": null
    /// }"#, true)?;
    ///
    /// assert_eq!(map.len(), 4);
    /// assert_eq!(map["a"].as_int().expect("a should exist"), 123);
    /// assert_eq!(map["b"].as_int().expect("b should exist"), 42);
    /// assert_eq!(map["d"].as_unit().expect("d should exist"), ());
    ///
    /// let c = map["c"].as_map_ref().expect("c should exist");
    /// assert_eq!(c["x"].as_bool().expect("x should be bool"), false);
    /// assert_eq!(c["y"].as_bool().expect("y should be bool"), true);
    /// assert_eq!(c["z"].as_char().expect("z should be char"), '$');
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(not(feature = "no_ast"))]
    #[inline]
    pub fn parse_json(&self, json: impl AsRef<str>, has_null: bool) -> RhaiResultOf<Map> {
        let scripts = [json.as_ref()];

        let (mut stream, tokenizer_control) = self.lex_raw(
            &scripts,
            Some(if has_null {
                &|token, _, _| map_json_token(token, true)
            } else {
                &|token, _, _| map_json_token(token, false)
            }),
        );
        stream.state.is_json = true;

        let ast = {
            let input = &mut stream.peekable();
            let lib = &mut <_>::default();
            let state = ParseState::new(None, input, tokenizer_control, lib);

            self.parse_global_expr(
                state,
                |s| s.flags |= ParseSettingFlags::DISALLOW_UNQUOTED_MAP_PROPERTIES,
                #[cfg(not(feature = "no_optimize"))]
                crate::OptimizationLevel::None,
            )?
        };

        self.eval_ast(&ast)
    }
}

/// Map a token for [`Engine::parse_json`].
///
/// Only the literals and punctuation that make up JSON are allowed through.
/// Everything else (identifiers, keywords, operators etc.) becomes a lex error,
/// so the text cannot evaluate expressions or call functions.
#[cfg(not(feature = "no_ast"))]
fn map_json_token(token: Token, has_null: bool) -> Token {
    match token {
        // `null` => `()`
        Token::Reserved(ref s) if has_null && &**s == "null" => Token::Unit,
        // `{` => `#{`
        Token::LeftBrace => Token::MapStart,
        // Allowed JSON syntax
        Token::IntegerConstant(..)
        | Token::StringConstant(..)
        | Token::CharConstant(..)
        | Token::True
        | Token::False
        | Token::RightBrace
        | Token::LeftBracket
        | Token::RightBracket
        | Token::Colon
        | Token::Comma
        | Token::LexError(..)
        | Token::EOF => token,
        #[cfg(not(feature = "no_float"))]
        Token::FloatConstant(..) => token,
        #[cfg(feature = "decimal")]
        Token::DecimalConstant(..) => token,
        // Disallowed syntax
        Token::InterpolatedString(..) => Token::LexError(
            LexError::ImproperSymbol("interpolated string".to_string(), String::new()).into(),
        ),
        _ => Token::LexError(LexError::ImproperSymbol(token.to_string(), String::new()).into()),
    }
}

/// Return the JSON representation of an [object map][Map].
///
/// Not available under `no_std`.
///
/// This function can be used together with [`Engine::parse_json`] to work with JSON texts
/// without using the [`serde_json`](https://crates.io/crates/serde_json) crate (which is heavy).
///
/// # Data types
///
/// Only the following data types should be kept inside the object map: [`INT`][crate::INT],
/// [`FLOAT`][crate::FLOAT], [`ImmutableString`][crate::ImmutableString], `char`, `bool`, `()`,
/// [`Array`][crate::Array], [`Map`].
///
/// # Errors
///
/// Data types not supported by JSON serialize into formats that may invalidate the result.
#[inline]
#[must_use]
pub fn format_map_as_json(map: &Map) -> String {
    let mut result = String::new();
    format_map_into_json(&mut result, map, &mut Vec::new());
    result
}

/// Format an [object map][Map] as JSON.
///
/// `shared` holds the shared values currently being formatted, to stop at reference loops.
fn format_map_into_json(
    result: &mut String,
    map: &Map,
    shared: &mut Vec<*const crate::Locked<Dynamic>>,
) {
    *result += "{";

    for (i, (key, value)) in map.iter().enumerate() {
        if i > 0 {
            *result += ",";
        }

        format_str_as_json(result, key);
        *result += ":";

        format_dynamic_as_json(result, value, shared);
    }

    *result += "}";
}

/// Format a string as JSON.
///
/// Rust's debug format has escapes that are not valid in JSON (e.g. `\u{200d}`).
fn format_str_as_json(result: &mut String, text: &str) {
    result.push('"');

    for ch in text.chars() {
        match ch {
            '"' => *result += "\\\"",
            '\\' => *result += "\\\\",
            '\n' => *result += "\\n",
            '\r' => *result += "\\r",
            '\t' => *result += "\\t",
            '\0'..='\x1f' => write!(result, "\\u{:04x}", ch as u32).unwrap(),
            _ => result.push(ch),
        }
    }

    result.push('"');
}

/// Format a [`Dynamic`] value as JSON.
fn format_dynamic_as_json(
    result: &mut String,
    value: &Dynamic,
    shared: &mut Vec<*const crate::Locked<Dynamic>>,
) {
    match value.0 {
        Union::Unit(..) => *result += "null",
        Union::Str(ref s, _, _) => format_str_as_json(result, s),
        // JSON has no character type
        Union::Char(ch, _, _) => format_str_as_json(result, ch.encode_utf8(&mut [0; 4])),
        Union::FnPtr(ref f, _, _) if f.is_curried() => {
            *result += "[";
            format_str_as_json(result, f.fn_name());
            f.iter_curry().for_each(|value| {
                *result += ",";
                format_dynamic_as_json(result, value, shared);
            });
            *result += "]";
        }
        Union::FnPtr(ref f, _, _) => format_str_as_json(result, f.fn_name()),
        Union::Map(ref m, ..) => format_map_into_json(result, m, shared),
        #[cfg(not(feature = "no_index"))]
        Union::Array(ref a, _, _) => {
            *result += "[";
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    *result += ",";
                }
                format_dynamic_as_json(result, x, shared);
            }
            *result += "]";
        }
        #[cfg(not(feature = "no_index"))]
        Union::Blob(ref b, _, _) => {
            *result += "[";
            for (i, x) in b.iter().enumerate() {
                if i > 0 {
                    *result += ",";
                }
                write!(result, "{x}").unwrap();
            }
            *result += "]";
        }
        #[cfg(not(feature = "no_closure"))]
        Union::Shared(ref v, _, _) => {
            let ptr: *const crate::Locked<Dynamic> = &**v;

            // A shared value that is already being formatted (or is locked for write
            // by the caller) is part of a reference loop, e.g. a closure capturing the
            // object map it is stored in.
            match crate::func::locked_read(v) {
                Some(value) if !shared.contains(&ptr) => {
                    shared.push(ptr);
                    format_dynamic_as_json(result, &value, shared);
                    shared.pop();
                }
                _ => *result += "null",
            }
        }
        #[cfg(not(feature = "no_float"))]
        Union::Float(ref f, _, _) if !f.is_finite() => *result += "null",
        _ => write!(result, "{value:?}").unwrap(),
    }
}
