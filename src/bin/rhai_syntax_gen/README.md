# `rhai-syntax-gen`

`rhai-syntax-gen` generates Rust registration code for Rhai custom syntax
from a supported subset of [Ungrammar](https://github.com/rust-analyzer/ungrammar).
The generated parser recognizes the grammar's structure and passes named
captures and branch choices to handwritten Rust handlers. Rhai itself parses
expressions and blocks; the handler decides whether to evaluate them.

The generator is **experimental**. It is a build-time tool, not a dependency
that applications need at runtime. Generated files contain their own capture
types and use Rhai's existing raw custom-syntax API.

## Install or run

From the Rhai repository:

```sh
cargo install --path . --bin rhai-syntax-gen --features bin-features
```

Alternatively, run it without installing:

```sh
cargo run --features bin-features --bin rhai-syntax-gen -- --help
```

The `bin-features` bundle enables the optional `ungrammar` dependency; normal
engine builds do not need it.

## Complete example

This example defines `compute`, which evaluates one captured Rhai expression
and returns its value. Run the following commands from an application
directory after installing the generator. The application must depend on Rhai.

### 1. Write a grammar

Create `src/compute.ungram`:

```ungram
Compute = 'compute' value:'$expr$'
```

The first token, `compute`, is the custom-syntax keyword. `value` names the
captured expression; `$expr$` tells Rhai to parse an expression at that point.
The single quotes are Ungrammar notation, not Rhai string literals.

### 2. Generate registration and a handler stub

```sh
rhai-syntax-gen --grammar src/compute.ungram --output src/generated_syntax.generated --callbacks src/callbacks.rs --callbacks-module generated_syntax
```

The generated registration is `src/generated_syntax.generated`. The optional
`--callbacks` file is a starting point for your implementation; its functions
initially contain `todo!()` and will panic if called before you implement them.
It is **write-once**: later generator runs leave an existing callback file
untouched.

Here, the stub imports capture types from `crate::generated_syntax`, so
`--callbacks-module generated_syntax` must match the generated module in the
application.

### 3. Implement the handler

Replace the stub in `src/callbacks.rs` with:

```rust
use crate::generated_syntax::{SyntaxCaptureValue, SyntaxCaptures};
use rhai::{Dynamic, EvalAltResult, EvalContext};

pub fn handle_compute<'a>(
    context: &mut EvalContext,
    captures: SyntaxCaptures<'a>,
) -> Result<Dynamic, Box<EvalAltResult>> {
    let capture = captures
        .captures
        .iter()
        .find(|capture| capture.name == "value")
        .ok_or("missing value capture")?;

    match &capture.value {
        SyntaxCaptureValue::Expression(expression) => {
            context.eval_expression_tree(expression)
        }
        _ => Err("expected an expression capture".into()),
    }
}
```

`Expression` is an **unevaluated** Rhai expression tree, not the value of the
expression. `eval_expression_tree` evaluates it in the current evaluation
context; errors propagate through the handler's `Result`. A handler may instead
inspect an expression or leave it unevaluated. Calling
`context.engine().get_interned_string(...)` is available inside the handler
when it needs an interned string.

### 4. Register and run

In the application's `src/main.rs`:

```rust
mod generated_syntax {
    include!("generated_syntax.generated");
}
mod callbacks;

use rhai::{Engine, INT};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut engine = Engine::new();
    generated_syntax::register_compute(&mut engine, callbacks::handle_compute)?;

    let result = engine.eval::<INT>("compute (40 + 2)")?;
    assert_eq!(result, 42);
    Ok(())
}
```

`register_compute` installs the generated parser and the handler on that
engine. Compile a script once and evaluate the resulting AST repeatedly if the
application needs to reuse it; the handler runs each time the custom syntax is
evaluated.

### 5. Regenerate and check

Check the grammar, generated registration, and handwritten handler into your
project. After editing the grammar, rerun the generation command from step 2.
The registration is replaced; an existing callback file is not. Review and
update the handwritten handler when its captures or branches change.

In CI, use the same generator version and options:

```sh
rhai-syntax-gen --grammar src/compute.ungram --output src/generated_syntax.generated --callbacks src/callbacks.rs --callbacks-module generated_syntax --check
```

`--check` compares the generated registration **exactly** with the existing
file and fails if it is missing or different. Formatting the generated file,
including by an automatic formatter for a `.rs` file, can make it fail.
Callback files are checked only for existence, not for matching contents.
`--check` requires `--output` and does not update either file.

## Writing handlers

The generated registration accepts a closure or function with the same shape
as `handle_compute`. It receives an `&mut EvalContext` and a `SyntaxCaptures`
value, and returns `Result<Dynamic, Box<EvalAltResult>>`.

The capture and branch lists are **borrowed slices**, valid for the handler
call. Building these lists does not allocate a `Vec` per invocation. A handler
that needs data after the call must evaluate, copy, or otherwise convert it to
owned data. Avoid assuming that a capture exists when it comes from an optional
clause; repeated labels can produce several captures with the same name.

### Expressions and blocks

The supported markers are:

| Marker | Handler input |
| --- | --- |
| `$expr$` | `SyntaxCaptureValue::Expression`: an unevaluated expression |
| `$ident$` | `SyntaxCaptureValue::Expression`: an identifier expression |
| `$block$` | `SyntaxCaptureValue::Expression`: an unevaluated block |

For example:

```ungram
Inspect = 'inspect' name:'$ident$' '(' input:'$expr$' ')' 'then' body:'$block$'
```

For `inspect item (40 + 2) then { throw "not evaluated"; }`, the handler can
look up the captures named `name`, `input`, and `body`. Evaluating `input`
produces `42`; merely receiving `body` does **not** execute the `throw`. If
the handler wants to run the block, it must explicitly pass its expression to
`context.eval_expression_tree`.

To read an identifier's spelling without looking up a variable, inspect the
expression instead of evaluating it:

```rust
use crate::generated_syntax::SyntaxCaptureValue;

// `capture` is the named `name` capture from `captures.captures`.
let name = match &capture.value {
    SyntaxCaptureValue::Expression(expression) => expression
        .get_string_value()
        .ok_or("expected an identifier")?,
    _ => return Err("expected an identifier capture".into()),
};
```

This snippet is inside a handler returning `Result<Dynamic, Box<EvalAltResult>>`.
For an identifier, `get_string_value()` yields its spelling. By contrast,
evaluating the identifier expression asks Rhai for that variable's value and
can fail if the variable is not defined.

### Literals and groups

A named literal is available as `SyntaxCaptureValue::Literal`. A named group
is `SyntaxCaptureValue::Group`, containing a borrowed slice of capture values
in segment order:

```ungram
Inspect = 'inspect' group:('(' input:'$expr$' ')') 'then' body:'$block$'
```

For the `group` capture, the group contains the literal `"("`, the unevaluated
expression, and the literal `")"`. The nested `input` label also provides a
separate named capture. A handler can match the group:

```rust
use crate::generated_syntax::SyntaxCaptureValue::{Expression, Group, Literal};

match &capture.value {
    Group([Literal("("), Expression(expression), Literal(")")]) => {
        let value = context.eval_expression_tree(expression)?;
        // Use `value` here.
    }
    _ => return Err("expected a parenthesized expression group".into()),
}
```

This snippet is inside a handler; `capture` is the named `group` capture.

### Alternatives and branch choices

Labels around alternatives name choices rather than adding a named capture:

```ungram
Multi = 'multi' size:('small' | 'large') length:('short' | 'long')
```

For `multi large short`, `captures.branches` contains, in order,
`("size", "alt_1")` and `("length", "alt_0")`. Alternatives are numbered
starting at zero. Inspect them by label rather than relying only on their
position:

```rust
let size = captures.branches.iter().find(|branch| branch.label == "size");
match size.map(|branch| branch.choice) {
    Some("alt_0") => { /* small */ }
    Some("alt_1") => { /* large */ }
    _ => return Err("missing or unexpected size branch".into()),
}
```

`captures.branch` is the last selected branch, provided for compatibility;
use `branches` when a syntax can select multiple alternatives. If a variant
has no alternatives, the generator supplies a `main` branch named after the
rule. Bounded repetition is expanded into alternatives, so its selected
choices may also appear in `branches`.

### Optional and repeated captures

```ungram
Find = 'find' target:'$expr$' ('where' filter:'$expr$')? ('order' key:'$ident$'){1,3} mode:('ascending' | 'descending')
```

Examples accepted by this grammar include:

```rhai
find 42 order name ascending
find 42 where true order name order age descending
```

The `filter` capture is absent when `where` is absent. Each `order` clause
adds a separate `key` capture, in source order. The handler can use
`captures.captures.iter().filter(|capture| capture.name == "key")` to visit
all of them. `mode` is a branch label, with `alt_0` for `ascending` and
`alt_1` for `descending`.

## Grammar reference

Each Ungrammar node produces a `register_<node>` function with a normalized
snake_case Rust name: `UserRead` becomes `register_user_read`, and `HTTPServer`
becomes `register_http_server`. Callback stubs use the same conversion, for
example `handle_user_read`. Names that normalize to the same Rust identifier
are rejected. If upgrading generated code from the previous lowercase-only
scheme, update existing callback files and registration call sites manually;
callback files are write-once. A rule can contain:

| Construct | Example |
| --- | --- |
| Literal token | `'find'`, `'('`, `')'` |
| Marker | `'$ident$'`, `'$expr$'`, `'$block$'` |
| Named capture | `value:'$expr$'`, `group:('(' '$expr$' ')')` |
| Sequence or grouping | `'open' '(' '$expr$' ')'` |
| Alternative | `('small' \| 'large')` |
| Optional clause | `('where' filter:'$expr$')?` |
| Bounded repetition | `('step'){0,2}`, `('step'){2}` |
| Node reference | `Query = 'find' Part` followed by `Part = 'step'` |

Bounded repetition is a generator extension: `{n}` means exactly `n`, and
`{min,max}` includes both endpoints. The maximum is 64. Large combinations of
alternatives and repetitions can produce many expanded variants.

Unbounded `*`, recursive node references, unsupported markers, empty syntax
variants, and variants beginning with a marker are rejected. The first segment
must be a literal discriminator. Every named node is also treated as a rule
to validate and generate, including nodes referenced by other nodes.

## Shared keywords and ambiguity

Rhai stores one custom-syntax parser per starting keyword. The generator
combines distinguishable alternatives within a grammar and rejects duplicate
or ambiguous paths rather than guessing.

For multiple rules with the same initial keyword:

```ungram
Lookup = 'command' 'lookup' value:'$expr$'
Remove = 'command' 'remove' name:'$ident$'
```

Register them together, with handlers in grammar order:

```rust
generated_syntax::register_command(&mut engine, handle_lookup, handle_remove)?;
```

The generator also provides `register_lookup` and `register_remove` for use
individually. Calling both on the same engine replaces the earlier registration;
the same is true for registrations from different generated grammars with the
same starting keyword.

The parser uses one token of lookahead to choose a branch. For example,
`('$ident$' | '$block$')` is supported: a block begins with `{`. These examples
are rejected because a single lookahead cannot safely choose:

```ungram
Query = 'find' ('$ident$' | 'fixed')
Query = 'find' ('$expr$')?
Query = 'find' ('.' '$ident$')?
```

In the first example, `fixed` can also be an identifier. In the second, the
marker overlaps the end of the custom syntax. In the third, `.` could begin
ordinary property access on the completed result. Similar restrictions apply
to postfixes and operators at a completed syntax boundary.

Rhai parses `$expr$` and `$block$`, including their normal expression and
postfix behavior. Test your actual grammar with representative scripts,
especially expressions adjacent to clause keywords and postfix access after a
completed syntax. Do not rely on the generator to implement a second Rhai
expression parser.

The generated parser uses `Engine::register_custom_syntax_with_state_raw`.
Custom operators or disabled symbols needed by the grammar must be registered
on the engine by the embedding application, as required by that API.

## Multiple grammars and crate names

Generated files each define their own capture types. Put each generated file
in a separate Rust module to avoid duplicate names:

```rust
mod first_syntax {
    include!("first.generated");
}
mod second_syntax {
    include!("second.generated");
}
```

Their types are distinct: a handler for one module takes that module's
`SyntaxCaptures`, not the other module's type. A convenient project layout
keeps each grammar, generated registration, and handwritten handlers together.
If callback stubs are generated, place the generated module where the stub's
`crate::<module>` import resolves, or adjust the write-once stub yourself.

If the Rhai dependency is imported under a different Rust crate name, use the
same `--rhai-crate` option for generation and checking:

```sh
rhai-syntax-gen --grammar src/compute.ungram --output src/generated_syntax.generated --rhai-crate renamed_rhai
rhai-syntax-gen --grammar src/compute.ungram --output src/generated_syntax.generated --rhai-crate renamed_rhai --check
```

The option accepts a single Rust identifier, including raw identifiers such as
`r#type`; it does not accept a module path. Pass it when generating callback
stubs too.

## Command reference

| Option | Meaning |
| --- | --- |
| `--grammar <file>` | Read the grammar. Required. |
| `--output <file>` | Write generated registration; omit to print it to stdout. |
| `--callbacks <file>` | Create handler stubs if the file does not exist. |
| `--callbacks-module <name>` | Generated module name used by stubs; defaults to `generated_syntax`. |
| `--rhai-crate <name>` | Rust crate identifier for Rhai; defaults to `rhai`. |
| `--check` | Check registration freshness and, if requested, callback-file existence. Requires `--output`. |
| `--help`, `-h` | Show CLI help. |

For a larger grammar and runnable handler tests, see the
[test grammar](../../../tests/rhai_syntax_gen/rhai-syntax-gen-example.ungram)
and [integration tests](../../../tests/rhai_syntax_gen/mod.rs). Verify actual
handler behavior, expression boundaries, errors, and side effects in your own
handwritten tests as well.
