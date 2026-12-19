# UMAY Agent Guide (`AGENTS.md`)

Guide for AI coding agents writing, checking, and maintaining UMAY programs.

## 1. Core Workflow

- Check fast: `umay check <file.um>` (JSON diagnostics: `--json`)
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

// Compile-time JSON & Default derives
#[derive(Json, Default)]
struct Item {
    name: Bytes,
    count: i64,
}
```

## 3. Contracts (`requires` / `ensures`)

- `requires` and `ensures` are **contextual keywords** (safe to use as variable names elsewhere).
- Multiple `requires { ... }` and `ensures { ... }` blocks may be stacked on any free function, `impl` method, or expression-bodied function.
- `ensures` binds `result` to the returned value across **both** tail expressions and early `return` paths (does not rewrite `return` inside nested closures).
- Violations panic cleanly with `contract violation: requires/ensures failed in \`<fn>\`` and integrate with `GinApp::dispatch_safe` / `Umin::dispatch_safe`.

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
