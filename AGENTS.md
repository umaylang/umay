# UMAY Agent Guide (`AGENTS.md`)

Guide for AI coding agents writing, checking, and maintaining UMAY programs.

## 1. Core Workflow

- Check fast: `umay check <file.um>` (JSON diagnostics: `--json`, static safety/contracts: `--verify-contracts`)
- Run unit tests: `umay test [--filter <sub..>] <files...>` (discovers `#[test] fn ...()`, isolates panics per test, cleans up harness artifacts)
- Format: `umay fmt <file.um>`
- Explain any diagnostic code: `umay explain E0201`
- Run native binary: `umay run <file.um>` (optimized: `umay build -O3 <file.um>`)
- Never silence errors with unsafe casts or fake stubs; fix the root type/borrow issue.

## 2. Canonical AI-Friendly Syntax

All forms below are 100% backward compatible with v1/v2:

```umay
// Expression-bodied functions + grouped params + contracts
fn divide(a, b: i64) -> i64
    requires { b != 0i64 }
    ensures { result * b == a }
    = a / b

// Pipeline operator (passes left as first argument)
fn compute(x: i64) -> i64 =
    x + 1i64
        |> inc
        |> add(3i64)

// Raw non-interpolated strings (JSON, regex, SQL)
let body = r#"{"ok":true,"name":"umay"}"#

// Early return with let-else (bare Some/None/Ok/Err, preserves `mut`)
let Some(mut item) = Item::from_json(&bytes) else {
    return -1
}

// if let / else if let / while let
let v = if let Some(x) = opt { x } else { 0 }
while let Some(next) = next_item(&mut cursor) {
    process(next)
}

// Null-coalescing (??), chained comparisons (0 <= i < len), range membership (in)
let port = maybe_port ?? 5432
if 0 <= port < 65536 && port in 1..=65535 {
    // ...
}

// Triple-quoted multiline strings ("""...""" / r"""...""")
let query = r"""
SELECT id, name FROM users
WHERE active = true"""

// Default parameter values & named arguments (trailing defaults only, E0116/E0117)
fn connect(host: &str, port: i64 = 5432, tls: bool = true) -> i64 = if tls { port } else { 0 }
let p = connect("localhost", tls = false)

// Tuple destructuring
let (a, b) = pair()

// Bidirectional call-arg hinting (no annotation needed)
let r = handle(None)
let ok = classify(Ok(7))

// Compile-time JSON, Default, PartialEq, Clone, Hash & Debug derives
#[derive(Json, Default, PartialEq, Clone, Hash, Debug)]
struct Item {
    name: Bytes,
    count: i64,
}
```

## 3. Contracts (`requires` / `ensures` / `old()` / `invariant`) & Assertions

- `requires`, `ensures`, and `invariant` are **contextual keywords** (safe to use as variable names elsewhere).
- Multiple `requires { ... }` and `ensures { ... }` blocks may be stacked on any free function, `impl` method, or expression-bodied function.
- `ensures` binds `result` to the returned value across **both** tail expressions and early `return` paths (does not rewrite `return` inside nested closures).
- `old(expr)` inside `ensures { ... }` snapshots pre-state values right after `requires` and before the body executes (e.g. `ensures { self.val == old(self.val) + delta }`).
- `invariant { ... }` works on `while`, `while let`, `loop`, and `for` (checked on entry for `while`/`loop` and at the top of every iteration).
- Violations panic cleanly with `contract violation: ...` and integrate with `GinApp::dispatch_safe` / `Umin::dispatch_safe`.
- Built-in prelude assertions: `assert(cond)`, `assert_msg(cond, msg)`, `assert_eq_i64(a, b)`, `assert_ne_i64(a, b)`, `assert_eq_bool(a, b)`, `assert_eq_str(a, b)`, `assert_eq_bytes(&a, &b)`.
- Static contract & safety warnings: `W0104` (constant-false contract), `W0105` (compile-time constant/`const`/immutable `let` argument violates free-function or `impl` method `requires`), `W0106` (division/remainder by constant zero via `--verify-contracts`), `W0107` (out-of-bounds static array index via `--verify-contracts`).
- User-defined `Drop`: `impl MyStruct { fn drop(&mut self) { ... } }` runs deterministically in reverse declaration order on scope exit and early `return`, with move tracking preventing double-drops.
- Linux `epoll` async reactor (`stdlib/async_rt.um`): `Reactor`, `reactor_sleep_ms`, `reactor_wait_readable`, and cooperative `CancelToken` (graceful fallback on non-Linux targets).
- Full bidirectional `Option`/`Result` hinting across `let`, `return`, free calls, method calls, struct literal fields, assignment RHS, `if`/`else`, and `match` arms.

## 4. Common Diagnostics & Fast Fixes

| Code | Meaning | Fix |
| :--- | :--- | :--- |
| `E0113` | Missing parameter type | Add `: Type` after the param (or group `a, b: T`) |
| `E0201` | Use after move | Borrow (`&x`), copy (`#[derive(Copy)]` for small views), or clone |
| `E0204`/`E0205` | Conflicting borrows | Narrow mutable borrow scope before reading |
| `E0210` | Borrow of temporary | Bind temporary to a `let` variable first |
| `E1001` | Uninferred `Option::None` | Pass directly to a typed call param or annotate `let x: Option<T> = Option::None` |
| `E1018` | Private item across `mod` | Mark shared APIs `pub` |
| `W0102` | Narrowing `as` cast | Validate bounds before casting or widen destination type |

## 5. Standard & Ecosystem Libraries

- Core web/networking: `stdlib/http.um`, `stdlib/http2.um`, `stdlib/ws.um`, `stdlib/tls.um`, `stdlib/multipart.um`, `stdlib/gin.um` (plus standalone [umaylang/umin](https://github.com/umaylang/umin))
- Data & cloud: `stdlib/postgres.um` (SCRAM-SHA-256, prepared statements, pool), `stdlib/redis.um` (RESP2), `stdlib/s3.um` (SigV4), `stdlib/kafka.um`, `stdlib/grpc.um`, `stdlib/otel.um`
- Targets: `x86_64` & `AArch64` on Linux, macOS, and Windows.
