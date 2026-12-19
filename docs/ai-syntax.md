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

## 5. Raw non-interpolated strings (`r"..."` / `r#"..."#`)

Skip all escape sequences and `{...}` interpolation — ideal for JSON, regexes, and SQL written by humans or AI models:

```umay
let body = r#"{"ok":true,"name":"umay"}"#
let re = r"\d+\.\d+"
```

## 6. `let ... else` early returns

Desugars directly into `match` with wildcard fallback, eliminating nested `match` pyramids:

```umay
let Option::Some(item) = Item::from_json(&body) else {
    return c.json_error(400, "invalid item json")
}
```

## 7. `#[derive(Json)]` compile-time serialization

Synthesizes `to_json(&self) -> Bytes`, `from_json_object(body: &Bytes) -> Option<T>`, and `from_json(doc: &Bytes) -> Option<T>` for structs containing `Bytes`, `bool`, integer primitives, and nested `#[derive(Json)]` structs:

```umay
#[derive(Json)]
struct Item {
    name: Bytes,
    count: i64,
}
```

## 8. `if let` and `while let`

Desugar directly into `match` and `loop { match ... }` with zero backend changes. Works both as statements and value-returning expressions, and chains with `else if let`:

```umay
let label = if let Option::Some(x) = opt {
    x * 2
} else if let Option::Some(y) = fallback {
    y
} else {
    0
}

while let Option::Some(item) = next_item(&mut cursor) {
    process(item)
}
```

`let ... else` also preserves per-binding `mut` flags, so both `let Option::Some(mut x) = v else { ... }` and `let mut Option::Some(x) = v else { ... }` allow mutating `x`.

## 9. Function Contracts (`requires` / `ensures`)

Inspired by Design-by-Contract and Anthropic's Rattle, without requiring a separate proof assistant language. Contextual `requires { ... }` and `ensures { ... }` blocks accept plain UMAY boolean expressions:

```umay
fn divide(a, b: i64) -> i64
    requires { b != 0i64 }
    ensures { result * b == a }
    = a / b
```

- Works on free functions, `impl` methods, and expression-bodied (`= expr`) functions.
- `ensures` binds `result` on both tail expressions and early `return` paths (does not intercept `return` inside nested closures).
- Violations panic with `contract violation: requires/ensures failed in \`<fn>\`` and are caught by `GinApp::dispatch_safe`.
- Zero overhead when omitted; 100% v1/v2 backward compatible.

Loop `invariant { ... }` clauses work on `while`, `while let`, `loop`, and `for` (contextual keyword, checked on entry for `while`/`loop` and at the start of every iteration for all loops):

```umay
while i < 5i64
    invariant { i >= 0i64 }
{
    i = i + 1i64
}
```

Bidirectional expected-type hinting applies to free-function calls (`f(Option::None)`), method calls (`store.set_opt(Option::None)`), `return Option::None`, struct literal fields (`User { nickname: Option::None }`), assignment RHS (`x = Option::None`), `if`/`else` branches, and `match` arms.

`ensures { ... }` also supports `old(expr)` snapshots captured right after `requires` and before body execution:

```umay
fn inc(&mut self, delta: i64) -> i64
    requires { delta > 0i64 }
    ensures { self.val == old(self.val) + delta }
{
    self.val = self.val + delta
    return self.val
}
```

`#[derive(PartialEq)]` synthesizes `pub fn eq(&self, other: &Self) -> bool` for structs containing primitives, `Bytes`, and nested `PartialEq` structs.

Built-in prelude assertions: `assert(cond)`, `assert_msg(cond, msg)`, `assert_eq_i64(a, b)`, `assert_eq_bool(a, b)`, `assert_eq_str(a, b)`.

## 10. Python-Simple Syntax (Waves 20–22)

All desugar in the lexer/parser — zero backend changes, 100% backward compatible.

| Before (verbose) | After (canonical) |
| :--- | :--- |
| `Option::Some(x)` / `Option::None` | `Some(x)` / `None` |
| `Result::Ok(x)` / `Result::Err(e)` | `Ok(x)` / `Err(e)` |
| `match opt { Option::Some(v) => v, Option::None => 5432 }` | `opt ?? 5432` |
| `0 <= i && i < len` | `0 <= i < len` (middle evaluated once) |
| `0 <= x && x <= 9` | `x in 0..=9` (`in lo..hi` or `in lo..=hi`) |
| `"line1\nline2"` | `"""\nline1\nline2"""` / `r"""..."""` |
| Separate wrapper fns | `fn connect(host: &str, port: i64 = 5432, tls: bool = true)` + `connect("localhost", tls = false)` |

Default parameter values must be trailing (`E0116`); invalid named/duplicate/missing/positional-after-named call arguments report `E0117`. Defaults are evaluated per call at the call site (zero ABI changes). Scope: single-module declarations.

See [ADR 0024](adr/0024-indentation-syntax.md) for why explicit `{ ... }` blocks remain the single canonical block delimiter instead of lexer-level indentation.

## 11. Non-blocking Gin Web Framework (`stdlib/gin.um`) & WebSocket (`stdlib/ws.um`)

- `GinApp::serve_poll(port, max_conns)` / `serve_poll_default(port)`: single-process, zero-`fork()`, `poll()`-multiplexed HTTP/1.1 keep-alive server with graceful `SIGTERM`/`SIGINT` shutdown and idle connection eviction.
- `GinApp::serve_epoll(port, max_conns)` / `serve_epoll_default(port)`: Linux O(1) `epoll` event loop (automatically falls back to `serve_poll` on macOS/Windows).
- `GinApp::dispatch_safe(req)`: in-process panic recovery (`_setjmp`/`_longjmp` via `UMAY_PANIC_ENV` on POSIX) that catches `panic(...)` and returns HTTP `500 {"error":"internal server error"}` without terminating the server.
- Built-in middleware: `gin_mw_cors`, `gin_mw_security_headers`, `gin_mw_no_cache`, `gin_mw_request_id`, `gin_mw_body_limit_64k`.
- `stdlib/ws.um`: pure UMAY RFC 6455 SHA-1 + Base64 handshake (`ws_accept_key`, `ws_upgrade_response`) and masked/unmasked frame encode/decode (`ws_decode_frame`, `ws_encode_text`).
- `stdlib/redis.um`: pure UMAY RESP2 TCP client (`RedisClient::connect`, `ping`, `get`, `set`, `set_bytes`, `del`, `incr`, `close`).
- `stdlib/postgres.um`: pure UMAY PostgreSQL v3 wire-protocol client (`PgClient::connect`, `exec`, `query_first_row`, `close`).
- `stdlib/tls.um`: opt-in OpenSSL TLS 1.2/1.3 wrapper (`TlsServer`, `TlsConn`; link with `-lssl -lcrypto`).

