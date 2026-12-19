# UMAY Agent Guide (`AGENTS.md`)

Guide for AI coding agents writing, checking, and maintaining UMAY programs.

## 1. Core Workflow

- Check fast: `umay check <file.um>` (JSON diagnostics: `--json`)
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

// Early return with let-else (preserves `mut`)
let Option::Some(mut item) = Item::from_json(&bytes) else {
    return -1i64
}

// if let / else if let / while let
let v = if let Option::Some(x) = opt { x } else { 0i64 }
while let Option::Some(next) = next_item(&mut cursor) {
    process(next)
}

// Bidirectional call-arg hinting (no annotation needed)
let r = handle(Option::None)
let ok = classify(Result::Ok(7i64))

// Compile-time JSON, Default, PartialEq, Clone & Hash derives
#[derive(Json, Default, PartialEq, Clone, Hash)]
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
- Static contract warnings: `W0104` (constant-false contract) and `W0105` (compile-time constant/`const`/immutable `let` argument violates callee `requires`).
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
