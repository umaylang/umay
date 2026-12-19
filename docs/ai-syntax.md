# AI-Friendly Ergonomic Syntax (`feat/ai-syntax`)

All additions on this branch are **100% additive** and **100% backward compatible** with UMAY v1.0 and v2. Every construct desugars directly into existing AST nodes in the parser — zero backend, MIR, borrowck, or ABI changes.

## Design Goals

1. **One canonical form** — minimal punctuation choices so LLMs generate idiomatic code on the first pass.
2. **Linear reading order** — left-to-right data flow instead of deeply nested calls.
3. **Low token overhead** — fewer repeated type tokens and braces without losing static typing.
4. **Zero hidden magic** — no cross-function type inference; every function signature remains explicitly typed.

## 1. Expression-bodied functions

Use `=` for single-expression functions, matching `let x = expr`, `const C = expr`, and `type T = U`:

```umay
fn double(x: i64) -> i64 = x * 2
fn is_positive(x: i64) -> bool = x > 0
pub fn answer() -> i64 = 42
```

Works for free functions, `pub fn`, `impl` methods, and `async fn`.

Desugars to `Block { stmts: [], tail: Some(expr) }`.

## 2. Grouped parameter types

Share a single type annotation across consecutive parameters:

```umay
fn add(a, b: i64) -> i64 = a + b
fn clamp(x, lo, hi: i64) -> i64 = if x < lo { lo } else if x > hi { hi } else { x }
fn mixed(a, b: i64, flag: bool) -> i64 = if flag { add(a, b) } else { a }
```

Desugars directly into individual typed `Param` entries. Missing a trailing `: Type` still emits `E0113`.

## 3. Pipeline operator (`|>`)

Pass the left-hand expression as the **first argument** to the right-hand call or method call:

```umay
fn compute(x: i64) -> i64 =
    x + 1
        |> inc
        |> add(3)
        |> mul(2)
```

Desugaring rules (left-associative, precedence below `||`, above `=`):

- `a |> f` → `f(a)`
- `a |> f(b, c)` → `f(a, b, c)`
- `a |> obj.m(b)` → `obj.m(a, b)`

Newline-aware continuation supports multi-line pipelines without semicolons or backslashes.

## 4. `match` scrutinee disambiguation

`match` now parses its scrutinee with `parse_condition()` (`no_struct_literal = true`), matching `if` and `while`. This prevents `match x { ... }` from misparsing `{ ... }` as a struct literal.
