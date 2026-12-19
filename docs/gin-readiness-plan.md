# UMAY Full Gin-Readiness Plan

Goal: Make UMAY capable of expressing a complete, idiomatic, production-grade
Gin-style web framework with AI-friendly syntax and minimal boilerplate, without
breaking any v1/v2 backward-compatibility contract.

## Phase 1 — Compiler Correctness & Ergonomics
- [x] **Reproduce and fix boolean-local / `SwitchInt` spill bug** uncovered in
  `ws_base64_encode`: fixed `MoveKind::ZeroExtend { W32, W64 }` memory writes in
  `compiler/src/asm.rs` and width-accurate `SwitchInt` compares in
  `compiler/src/isel/term.rs`.
- [x] **Add `#[derive(Default)]`** in `compiler/src/parser/items.rs` synthesizing
  `fn default() -> Self` for structs with integer, float, `bool`, `Bytes`, and
  nested `#[derive(Default)]` fields.
- [x] **Zero-warning `stdlib/tls.um`**: eliminated all 3 `W0102` narrowing
  warnings (`umay check stdlib/tls.um`: `no diagnostics`).

## Phase 2 — Core Gin Framework Architecture (`stdlib/gin.um`)
- [x] **Onion middleware (`c.next()`)**: runs before- and after-hooks around
  downstream middlewares and route handlers while keeping legacy flat
  middlewares working automatically.
- [x] **Per-request context KV store**: `c.set_str`, `c.set_str_lit`,
  `c.get_str`, `c.set_i64`, `c.get_i64`, `c.has_key` (lazily allocated and freed
  at end of `dispatch`).
- [x] **Prefix-scoped middleware**: `app.use_mw_prefix("/api/v1", mw)`.
- [x] **Route priority**: exact static routes beat `:param` routes, which beat
  `*` catch-all routes regardless of registration order (`gin_route_score`).
- [x] **Custom `no_route` (404) & `no_method` (405) handlers**, automatic `HEAD`
  handling (reusing `GET` with empty body), and `c.full_path()`.
- [x] **Complete Context HTTP surface**: `c.data`, `c.no_content`, `c.cookie`,
  `c.set_cookie`, `c.client_ip`, `c.accepts_json`, `c.header_or`, `c.query_or`.
- [x] **Structured JSON logger middleware (`gin_mw_logger`)** using `c.next()`.

## Phase 3 — HTTP/1.1 & Database Protocol Completeness
- [x] **Chunked response encoding**: `encode_chunked_body(data, chunk_size)` in
  `stdlib/http.um`.
- [x] **PostgreSQL client upgrades (`stdlib/postgres.um`)**:
  - `AuthenticationCleartextPassword` (code 3) via `connect_with_password`.
  - `pg_row_column_count(row) -> usize`.
  - `pg_row_column(row, col_idx) -> Option<Bytes>` (handles SQL `NULL`).
- [x] **Redis client upgrades (`stdlib/redis.um`)**:
  - `set_ex(key, value, ttl_secs)`
  - `exists(key) -> bool`
  - `hset(hash, field, value) -> bool`
  - `hget(hash, field) -> Option<Bytes>`

## Phase 4 — Verification & Showcase
- [x] **`examples/gin-full.um`**: complete showcase API (`umay check`: no
  diagnostics).
- [x] **Live TCP E2E test** exercising every Phase 2 & 3 feature including
  panic recovery, `HEAD`, custom 404/405, route priority, scoped middleware,
  cookies, structured JSON logging, chunked encode/decode round-trip, Redis
  `SET EX`/`EXISTS`/`HSET`/`HGET`, and Postgres cleartext auth + column parsing.
- [x] **All regression suites green**.

## Out-of-scope (host / ecosystem)
- Live TLS handshake requires `libssl`/`libcrypto` installed on the host.
- External package ecosystem / managed cloud drivers.
