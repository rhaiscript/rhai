#![cfg(all(feature = "metadata", feature = "internals"))]

use rhai::{Dynamic, Engine, EvalAltResult, Scope, INT};

#[derive(Clone)]
struct Thing;

#[test]
fn test_definitions_generic_types() {
    let mut engine = Engine::new();
    engine.register_type_with_name::<Thing>("Item");
    engine.register_fn("list", || -> Vec<Thing> { vec![] });
    engine.register_fn("nothing", || {});
    engine.register_fn("fallible", || -> Result<Thing, Box<EvalAltResult>> { Ok(Thing) });
    engine.register_fn("nested", || -> Result<Option<Thing>, Box<EvalAltResult>> { Ok(None) });
    engine.register_fn("values", |_: Option<Dynamic>| -> Vec<Vec<INT>> { vec![] });

    let mut scope = Scope::new();
    scope.push_constant("items", vec![Thing]);

    let definitions = engine.definitions_with_scope(&scope).include_standard_packages(false).single_file();

    for line in [
        "fn list() -> Vec<Thing>;",
        "fn nothing() -> ();",
        "fn fallible() -> Item;",
        "fn nested() -> Option<Thing>;",
        "fn values(_: Option<?>) -> Vec<Vec<int>>;",
        "const items: Vec<Thing>;",
    ] {
        assert!(definitions.contains(line), "missing {line:?} in:\n{definitions}");
    }
}
