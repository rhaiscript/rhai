# Rhai Language Cheat Sheet

For AI agents writing or reviewing Rhai scripts. Rhai is JavaScript-like plus certain Rust-inspired syntax. **Start from JavaScript, then apply the deltas below.**

Full reference: [_The Rhai Book_](https://rhai.rs/book/ref).

**Host dependence:** this sheet assumes the standard packages and default features. Hosts can add, remove or override functions, operators, modules and missing-map-property behavior, or disable features (`no_index`, `no_object`, `no_function`, `no_closure`, `no_module`, ...). If something documented here seems missing, check the embedding.

## JS → Rhai deltas

Format: JavaScript habit → Rhai reality.

- `{a: 1}` object literal → `#{a: 1}` (object map)
- `null` / `undefined` → unit `()`; absent map key normally reads as `()`
- truthiness (`if (x)`) → conditions must be `bool`
- `===` / JS coercion → use `==`; `1` and `1.0` are distinct types, but some mixed-type operators exist
- objects/arrays are references → values are cloned on assignment and ordinary calls; mutate via the variable path
- `function f(){}` sees globals/outer scope → `fn` cannot see outer variables: pass parameters, or a context object as `this`
- `arr.length`, `.forEach`, `.includes` → `arr.len()`, `for` loop, `.contains()`
- `console.log` → `print(x)` / `debug(x)`
- `Math.floor(x)` → `x.floor()`; `PI()`; `x.sin()` etc.
- `for (let i=0;i<n;i++)` → `for i in 0..n` (exclusive) / `0..=n` (inclusive)
- `i++` → `i += 1`
- `if (c) stmt` → `if c { ... }`: braces mandatory; parentheses optional
- `return` required → a block's last statement is its value, even with a trailing `;`
- `throw`/`try`/`catch (e)` → same; `throw` takes any value
- `class`, `async`, `await`, `new` → none; use maps + closures, or host-registered types
- `import x from` → `import "name" as x; x::f()`
- `'a'` is a string → `'a'` is a `char`; strings use `"..."` or `` `...${x}...` ``
- `s.length`, UTF-16 indexing → `s.len()` counts chars; `s[i]` is a `char` (different from Rust where strings are UTF-8 encoded bytes)
- `const [a, b = 1] = arr`, `const {x, y: b} = obj` → `const [a, b] = arr` / `const #{x, y: b} = obj`: no default values, and only in `let`/`const` (see [Destructuring](#destructuring))
- `x = a ? b : c` → `x = if a { b } else { c }`

Do not guess JS method names; see [Common built-ins](#common-built-ins).

## Values

```rhai
let count = 0;                  // mutable, dynamically typed
const LIMIT = 10;
let u;                          // ()
let items = [10, 20, 30,];      // trailing comma ok; items[-1] == 30
let opts = #{mode: "fast", "odd-key": true, timeout: ()};
opts.mode = "safe";
opts["odd-key"];                // brackets for non-identifier keys
"timeout" in opts;              // true, even though its value is ()
"missing" in opts;              // false; opts.missing is also ()
opts.timeout ?? 30;             // 30: ?? defaults when left is ()
opts?.a?.b;                     // ?. short-circuits on ()
```

- Integer literals: decimal, `0b`, `0o`, `0x`, `_` separators. Default int is `i64` (configurable).
- Out-of-range array reads are errors. Don't assume JavaScript coercion or guess operator support.
- Blocks, `if`, `switch`, `while`, `loop`, `for` are expressions; `break value` yields from a loop.
- Some mixed-type comparisons and arithmetic are supported; unsupported operations can fail. Convert explicitly with `to_int()`/`to_float()` when needed.
- `&&`/`||` short-circuit; single `&`/`|` on booleans evaluate both sides.

## Destructuring

```rhai
let [a, _, c] = [1, 2, 3];              // `_` skips one item
let [first, ...rest] = [1, 2, 3];       // rest == [2, 3]
let [head, ..., tail] = [1, 2, 3, 4];   // bare `...` skips any number
let #{name, age: years} = #{name: "Ann", age: 42};          // renames `age`
let #{email?, ...} = #{name: "Ann"};    // `?`: email == () if missing; `...`: other properties are fine
let #{home?: #{city}, ...} = #{name: "Ann"};                 // city == () if `home` is missing or ()
let #{id, ...others} = #{id: 7, x: 1};  // others == #{x: 1}
const [n, #{tags: [t, ...]}] = [1, #{tags: ["x", "y"]}];    // nested
```

- Without `...`, the shape must be exact: an array with more or fewer items than the pattern, or an object map with other properties, is an error.
- A property in the pattern must exist, unless it is followed by `?`. All the variables in the nested pattern of a missing `?` property are `()`. This differs from reading `map.prop`, which gives `()`.
- Not for assignment, `for` or function parameters: `[a, b] = [b, a]` is an error, `let [a, b] = [b, a];` works.

## IMPORTANT: value semantics

```rhai
let a = [1, 2];
let b = a;                      // clone
b[0] = 99;                      // a unchanged
fn f(x) { x[0] = 99; }
f(a);                           // a unchanged: ordinary argument is a value

a[0] = 7;                       // edits a
let user = #{s: #{theme: "light"}};
user.s.theme = "dark";          // edits nested property in place
let s = user.s;                 // clone; s.theme = "dark" won't edit user
```

- Scripts cannot hold or return ordinary references. Mutate a variable-rooted path or call a mutating method on a receiver (`this`); for indirect access, pass a key, index or ID.
- Paths into built-in arrays, maps, BLOBs and strings can update the original. Custom properties may support write-back through registered getters/setters; a getter alone is not sufficient. Function results are temporary.
- `take(x)` moves a value out (source becomes `()`); needs the standard package.
- Strings have value semantics but support indexed and slice assignment, e.g. `let s = "hello"; s[1] = 'i';` produces `"hillo"`.

## Control flow

```rhai
let items = [10, 20, 30];
for item in items { if item == 20 { continue; } if item > 30 { break; } }
for (item, i) in items { }      // with index
let ok = true;
let r = if ok { "go" } else { "wait" };   // omitted else yields ()
let n = 0; while n < 3 { n += 1; }
loop { break; }
```

`switch` exists (`switch x { 1 => ..., 2 | 3 => ..., _ => ... }`); see the reference for ranges and guards.

## Functions, closures, pointers

```rhai
fn add(a, b) { a + b }                  // global-level only, no nesting, no capture
let offset = 2;
let f = |n| n + offset;                 // closure: captures SHARED variables
offset = 4;
f.call(3);                              // 7, not 5: capture is shared
let g = add;                            // fn pointer (same as Fn("add"))
g.call(1, 2);
```

- **Avoid `global::NAME`** (reads a global constant inside `fn`): it is a hidden dependency that is hard to reason about and lets bugs slip in. Instead:
  - pass the value as a parameter, and return the result;
  - for several values or shared state, call the function on a context object map (`this`): `fn charge(n) { this.total += n * this.rate; } let ctx = #{total: 0, rate: 2}; ctx.charge(5);`
  - for a small local callback, capture with a closure.
- Call closures and function pointers with `f.call(args)` or `call(f, args)`.
- Function pointers can carry curried arguments or closure captures; ordinary named pointers cannot name functions inside modules.
- Closures created in a `for` loop share the loop variable, so all see its last value. Copy it first: `for i in 0..3 { let j = i; fs.push(|| j); }`.
- Do not use a captured variable as both capture and `this` receiver (data-race error; deadlock under `sync`).

## `this` and methods

```rhai
fn increase(amount) { this += amount; }
let score = 10;
score.increase(5);                      // score == 15; plain increase(5) errors
fn int.double() { this * 2 }            // restrict receiver type (match type_of())
let c = #{v: 0, inc: || this.v += 1};   // closures in map props get `this`
c.inc();
```

## Strings

`"escaped"`, `` `interpolated ${x}, no escapes` ``, `#"raw \ string"#`, `'c'` (char).

## Common built-ins

Not exhaustive. **Mutating methods change the receiver and mostly return `()`, so do not chain them or assign their result.**

- **Array, mutating, returns `()`:** `push(x)`, `insert(i, x)`, `append(arr)`, `sort()`, `sort(|a, b| a - b)`, `reverse()`, `dedup()`, `truncate(n)`, `clear()`.
- **Array, mutating, returns removed item(s):** `pop()`, `shift()`, `remove(i)`, `drain(|x| ...)` (removes matches), `retain(|x| ...)` (keeps matches).
- **Array, query:** `len()`, `is_empty()`, `contains(x)`, `index_of(x)` (`-1` if none), `find(|x| ...)` (`()` if none), `some(|x| ...)`, `all(|x| ...)`.
- **Array, returns new value:** `map(|x| ...)`, `filter(|x| ...)`, `reduce(|acc, x| ..., init)`, `order()` (sorted copy), `extract(1..3)` (slice), `a + b` (concat).
- There is no array `join`; use a loop.
- **Map, mutating:** `remove(key)` (returns value or `()`), `mixin(m)` (merge in place).
- **Map, non-mutating:** `len()`, `keys()`, `values()`, `contains(key)`, `a + b` (merged copy), `filter(|k, v| ...)`, `to_json()`.
- Iterate a map with `for k in m.keys() { m[k] }`.
- **String, mutating, returns `()`:** `trim()`, `replace(from, to)` (all matches), `+=`, `clear()`.
- **String, non-mutating:** `len()`, `to_upper()`, `to_lower()`, `contains(s)`, `starts_with(s)`, `ends_with(s)`, `index_of(s)` (`-1` if none), `sub_string(start, len)`, `split(",")`, `to_chars()`.
- **Numbers:** `abs()`, `floor()`, `ceiling()`, `round()`, `sqrt()`, `min(a, b)`, `max(a, b)`.
- **Conversion:** `parse_int(s)`, `parse_float(s)`, `to_int()`, `to_float()`, `to_string()`, `type_of(x)`.
- **Ranges:** `0..n`, `0..=n`, `range(start, end, step)`.

## Modules

`import "m" as m; m::f();` `export` marks items from a module script.

## Performance style

Function calls are not inlined and are relatively costly. Default to clear code; in hot loops, inline trivial wrappers and avoid repeated module lookups.
