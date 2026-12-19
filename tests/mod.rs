mod grain {
    // Declared once here rather than in each harness: they are modules of this
    // binary, not crate roots, so a `mod corpus;` of their own would look for
    // `<harness>/corpus.rs`.
    mod corpus;

    // `allocation` is deliberately absent: it owns a counting global allocator
    // and is its own binary, declared in Cargo.toml.
    // Every one of these calls a script function by name against a map
    // receiver, which is the whole subject; `no_function` leaves nothing to
    // call and `no_object` nothing to bind it to.
    #[cfg(not(any(feature = "no_function", feature = "no_object")))]
    mod call_fn;
    // Every case here hands a function pointer or a closure to a native, which
    // takes a script function to make, an array for the native to walk, and
    // method-call syntax to reach the native by.
    #[cfg(not(any(feature = "no_function", feature = "no_index", feature = "no_object")))]
    mod callback;
    // `back_trace` is registered by the `debugging` package, hands back an array,
    // and has nothing to report unless a script function was called.
    #[cfg(feature = "debugging")]
    #[cfg(not(any(feature = "no_function", feature = "no_index")))]
    mod debugger;
    // Custom syntax reaches the caller's scope the same way `eval` does, and
    // a `$block$` input's `return`/`break`/`continue` needs its own coverage
    // of what escapes a chunk versus what a loop inside it catches; neither
    // exists without custom syntax at all.
    #[cfg(not(feature = "no_custom_syntax"))]
    mod custom_syntax;
    mod differential;
    mod format;
    #[cfg(not(feature = "no_function"))]
    mod functions;
    mod lazy;
    // Both are about execution staying inside a bound, which `unchecked`
    // removes outright — and the artifact fuzzer needs `max_operations` to stop
    // a corrupted chunk looping forever rather than failing.
    #[cfg(not(feature = "unchecked"))]
    mod fuzz;
    #[cfg(not(feature = "unchecked"))]
    mod limits;
    #[cfg(not(feature = "no_module"))]
    mod module;
    // Prices Rhai's own AST nodes, which are exported under `internals` only,
    // against `follow.rhai` — a checked-in fixture, so a build without the
    // syntax it is written in has nothing to price.
    #[cfg(feature = "internals")]
    #[cfg(not(any(feature = "no_float", feature = "no_function", feature = "no_index", feature = "no_object")))]
    mod projection;
    mod scope;
}

#[cfg(not(feature = "no_custom_syntax"))]
mod rhai_syntax_gen;

#[cfg(all(feature = "bin-features", not(feature = "no_custom_syntax")))]
use rhai_syntax_gen::renamed_generated;
