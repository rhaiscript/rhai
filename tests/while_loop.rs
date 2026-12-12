use rhai::{Engine, EvalAltResult, INT};

#[test]
fn test_while() {
    let engine = Engine::new();

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 0;

                    while x < 10 {
                        x += 1;
                        if x > 5 { break; }
                        if x > 3 { continue; }
                        x += 3;
                    }
                    
                    x
                ",
            )
            .unwrap(),
        6
    );

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 0;

                    while x < 10 {
                        x += 1;
                        if x > 5 { break x * 2; }
                        if x > 3 { continue; }
                        x += 3;
                    }
                ",
            )
            .unwrap(),
        12
    );

    // A condition that folds to `()` is a type error, not an endless `loop`
    assert!(matches!(*engine.run("let x = 0; while () ?? () { x += 1; if x > 5 { break; } }").unwrap_err(), EvalAltResult::ErrorMismatchDataType(..)));
}

#[test]
fn test_do() {
    let engine = Engine::new();

    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 0;

                    do {
                        x += 1;
                        if x > 5 { break; }
                        if x > 3 { continue; }
                        x += 3;
                    } while x < 10;
                    
                    x
                ",
            )
            .unwrap(),
        6
    );
    assert_eq!(
        engine
            .eval::<INT>(
                "
                    let x = 0;

                    do {
                        x += 1;
                        if x > 5 { break x * 2; }
                        if x > 3 { continue; }
                        x += 3;
                    } while x < 10;
                ",
            )
            .unwrap(),
        12
    );

    engine.run("do {} while false").unwrap();

    assert_eq!(engine.eval::<INT>("do { break 42; } while false").unwrap(), 42);
}

#[cfg(not(feature = "unchecked"))]
#[test]
fn test_infinite_loops() {
    let mut engine = Engine::new();

    engine.set_max_operations(1024);

    let _ = engine.run("loop {}").unwrap_err();
    let _ = engine.run("while true {}").unwrap_err();
    let _ = engine.run("do {} while true").unwrap_err();
}
