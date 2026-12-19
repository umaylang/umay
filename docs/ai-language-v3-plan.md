# UMAY v3 AI-Native Language Plan

Goal: make UMAY the most ergonomic, predictable, contract-capable systems language for both humans and AI coding agents — beating Anthropic's Rattle in real-world usability, portability, and production readiness.

## UMAY vs Rattle vs Rust/Go

| Dimension | Rattle (Anthropic) | Rust | Go | UMAY (Waves 1–8) |
| :--- | :--- | :--- | :--- | :--- |
| Targets | x86-64 Linux (no-glibc) | Tier-1 multi | Tier-1 multi | x86_64 & AArch64 (Linux/macOS/Windows) |
| Contracts | AnTT dependent-type proofs | Crates/macros | None | Built-in `requires` / `ensures` / `old()` / `invariant` |
| Proof language | Separate (AnTT) | N/A | N/A | Plain UMAY expressions (zero extra syntax) |
| Bidirectional `Option`/`Result` hinting | Yes | Yes | N/A | Full (`let`, `return`, calls, methods, structs, assign, `if`, `match`) |
| AI ergonomics | `AGENTS.md` | Verbose lifetimes | Verbose `if err != nil` | `fn =`, `a, b: T`, `|>`, `r#"..."#`, `let..else`, `if let`, `while let` |
| Derives | Custom | Proc-macro | Codegen | Built-in `#[derive(Json, Default, PartialEq, Copy)]` |
| Built-in web/cloud stdlib | None | Ecosystem | Strong | HTTP/1.1, HTTP/2, WS, TLS 1.3, Postgres SCRAM/pool, Redis, S3, Kafka, OTel, `umin` |

## Delivered in Wave 8

1. **`old(expr)` in `ensures { ... }`** (`compiler/src/parser/items.rs`)
   - Captures pre-state expressions into `__umay_old_N` after `requires` and before body execution.
   - Works on methods (`&mut self`), free functions, expression bodies, and early `return`s.
2. **`#[derive(PartialEq)]`** (`compiler/src/parser/items.rs`)
   - Synthesizes `pub fn eq(&self, other: &Self) -> bool` comparing fields with `==` (with `Bytes::eq_bytes`? No, check field types cleanly: primitives/bool via `==`, `Bytes` via `.eq_bytes` or `self.f.eq(&other.f)` for nested structs!).
3. **Full Bidirectional Expected-Type Hinting**
   - `check_assign` (`compiler/src/sema/check_expr_ops.rs`): `x = Option::None`
   - `check_if` (`compiler/src/sema/check_expr_flow.rs`): `let x: Option<i64> = if c { Option::None } else { Option::Some(1i64) }`
   - `check_match` (`compiler/src/sema/check_expr_flow.rs`): `let x: Option<i64> = match k { 0 => Option::None, _ => Option::Some(1i64) }`
   - Completes hinting across all 8 expression contexts: `let`, `return`, free-call args, method-call args, struct literal fields, assignment RHS, `if`/`else`, `match` arms.
4. **Standard Assertion Helpers in Prelude** (`stdlib/prelude.um`)
   - `assert(cond: bool)`
   - `assert_msg(cond: bool, msg: *const u8)`
   - `assert_eq_i64(actual: i64, expected: i64)`
   - `assert_eq_bool(actual: bool, expected: bool)`
   - `assert_eq_str(actual: *const u8, expected: *const u8)`
5. **Tests & Docs**
   - `compiler/tests/wave8_major.rs`
   - Live native E2E proving `old()` catches violated postconditions, `PartialEq` compares structs, `assert*` panics on failure, and assign/`if`/`match` hinting compiles cleanly.

## Next Milestones (Wave 9+)

- Static constant-contract folding (`W0104` warning on `requires { false }` / `ensures { false }`).
- Bounded SMT/interval contract verifier mode (`umay check --verify-contracts`) for pure integer arithmetic (`!= 0`, bounds checks) — optional, zero-proof-language overhead.
- `#[derive(Clone, Debug)]` and trait default-method inheritance ergonomics.
- `umay test` built-in test runner discovering `#[test]` functions across a project.
- Incremental build & LSP hover for inferred contracts and `Option`/`Result` types.
