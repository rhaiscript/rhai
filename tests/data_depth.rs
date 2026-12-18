#![cfg(not(feature = "no_index"))]

use rhai::{Engine, EvalAltResult};

#[test]
fn test_deeply_nested_array_depth_limit() {
    let engine = Engine::new();
    let res = engine.eval::<()>("let a = []; for i in 0..50000 { a = [a]; }");
    assert!(matches!(*res.unwrap_err(), EvalAltResult::ErrorDataTooLarge(..)));
}
