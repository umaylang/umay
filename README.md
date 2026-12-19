<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/logo-light.png" />
    <img src="assets/logo.png" alt="UMAY logo" width="260" />
  </picture>
  <h1>UMAY</h1>
  <p><strong>A native systems language with Rust-style ownership, direct x86_64 &amp; AArch64 backends, a compiler you can read, and diagnostics built for humans and agents.</strong></p>

  <p>
    <a href="https://github.com/umaylang/umay/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/umaylang/umay/ci.yml?style=flat-square&label=CI" alt="CI" /></a>
    <a href="#license"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square" alt="License: MIT OR Apache-2.0" /></a>
    <a href="#installing-from-source"><img src="https://img.shields.io/badge/rustc-1.75%2B-orange?style=flat-square" alt="Rust 1.75+" /></a>
    <img src="https://img.shields.io/badge/backends-x86__64%20%7C%20AArch64-38BDF8?style=flat-square" alt="Backends" />
  </p>
</div>

```umay
fn connect(host: &str, port: i64 = 5432, tls: bool = true) -> i64
    requires { 0 < port < 65536 }
    = port

fn main() {
    let port = connect("localhost", tls = false)
    let maybe_name: Option<&str> = Some("Umay")
    let name = maybe_name ?? "world"

    if port in 1..=65535 {
        print("Hello, {name} on :{port}")
    }
}
```

> Safety without unnecessary complexity. Performance without unnecessary
> overhead. Diagnostics that explain, not merely complain.

- [Why UMAY](#why-umay)
- [Real-world performance](#real-world-performance)
- [Status](#status)
- [Installing](#installing)
- [Quick start](#quick-start)
- [Targets](#targets)
- [Tooling](#tooling)
- [Examples](#examples)
- [Documentation](#documentation)
- [Building and testing](#building-and-testing)
- [Not yet](#not-yet)
- [Contributing](#contributing)
- [License](#license)

## Why UMAY

- **Ownership without a second language.** Move and borrow checks run on MIR,
  the same intermediate representation the backends see. A borrow conflict names
  both origins; a limitation is reported under its own code rather than hidden.
- **A compiler without a large dependency tree.** The frontend, MIR, ownership
  checker, both native backends and the CLI are written in Rust with no
  crates.io dependencies. There is no LLVM or Cranelift in the production path.
- **Diagnostics as data.** Every code has a stable meaning, a human renderer, a
  versioned JSON renderer and an `umay explain` entry. Editors and agents can
  consume the same diagnostics a person reads.
- **The runtime is UMAY.** Allocation, strings, integer formatting and file
  access are UMAY source compiled into every program, supplemented on x86_64
  Linux by native AVX2 SIMD primitives (`umay_simd_find_lit`,
  `umay_simd_find_multi3`), so the language can be studied end to end in one
  repository.

## Real-world performance

UMAY's `-O3` pipeline (MIR simplification, copy propagation, dead-code
elimination, single-block leaf inlining) and native x86_64 AVX2 runtime power
[**`umgrep`**](https://github.com/umaylang/umgrep) — a parallel grep tool written
in UMAY that outperforms both `bgrep 0.1.7` and `ripgrep 15.2.0` across all 8
benchmark workloads on the UMAY repository:

| Workload | `umgrep` (UMAY) | `bgrep 0.1.7` | `ripgrep 15.2.0` |
| :--- | :---: | :---: | :---: |
| `--files` | **2.0 ms** | 3.2 ms | 8.3 ms |
| `-l "fn "` | **4.0 ms** | 5.4 ms | 10.7 ms |
| `-c "fn "` | **4.3 ms** | 5.3 ms | 10.5 ms |
| `"fn "` | **4.7 ms** | 5.2 ms | 10.5 ms |
| `"fn \|struct \|enum "` | **5.6 ms** | 5.8 ms | 10.9 ms |
| `"fn [a-z_]+\("` | **5.4 ms** | 6.4 ms | 11.0 ms |
| `-P "(?<=fn )\w+"` | **4.7 ms** | 6.3 ms | 13.5 ms |
| `-P "(\w+) == \1"` | **4.4 ms** | 5.9 ms | 20.1 ms |
| Cold startup (`--version`) | **0.90 ms** | 1.82 ms | 2.28 ms |
| Peak RSS | **4.2 MiB** | 5.4–6.4 MiB | 6.3–8.3 MiB |

## Status

| Area | State |
| --- | --- |
| v1 language and compiler | Stable. Lexer, parser, sema, HIR/MIR, ownership/borrowck, two backends, runtime, build system and LSP. |
| v2 specification | Separate, frozen-v1-compatible track. Feature-gated additions are opt-in with `#![feature(...)]`; enforcement is enabled with `--features v2-gates`. |
| v2 first slices | Closures, traits/`dyn Trait` with vtable dispatch, C FFI + `umay bindgen`, `async fn`/`.await`, SDL3 GUI and 2D game, compile-only mobile targets, token macros and `#[derive(Copy)]`. |
| AI-native syntax & contracts (Waves 1–23) | Bare `Some`/`None`/`Ok`/`Err`, suffix-free literals in hinted returns, `??`, chained comparisons (`0 <= i < len`), `x in 0..=9`, `"""..."""` / `r"""..."""`, default params & named args (`E0116`/`E0117`), `let (a, b)`, `fn =`, `a, b: T`, `|>`, `let..else`, `if let`, `while let`, explicit `{}` rationale ([ADR 0024](docs/adr/0024-indentation-syntax.md)). |
| Verification, runtime & derives | `requires` / `ensures` / `old()` / `invariant`, `umay check --verify-contracts` bounded interval verifier (`W0104`–`W0107`), `impl` method `W0105`, user-defined `Drop`, Linux `epoll` async `Reactor` & `CancelToken`, `#[derive(Copy, Json, Default, PartialEq, Clone, Hash, Debug)]`, LSP contract hover, macro span remapping, `umay test`. |
| Verification | `cargo test --workspace --no-fail-fast -- --skip backend_differential_ci`: **1,097 passed, 0 failed, 1 ignored**. `cargo clippy --all-targets -- -D warnings`: clean (0 errors, 0 warnings). UI snapshots (7 fixtures) and `v2-gates` (12 tests) pass. Zero crate deps & `#![deny(unsafe_code)]`. |
| Active caveats | v2 additions are deliberately narrow; see [Not yet](#not-yet) and [ROADMAP.md](ROADMAP.md). |

v1 programs compile unchanged. Nothing in v2 changes an existing program's
source or observable behaviour unless it opts into a feature gate.

## Installing

### Prebuilt binaries

Linux x86_64, Linux ARM64, Intel macOS and Apple Silicon:

```sh
curl -fsSL https://raw.githubusercontent.com/umaylang/umay/main/install.sh | sh
```

The installer reads the latest release, verifies its SHA-256, and puts `umay`
in `~/.local/bin`. Pin a version with `UMAY_VERSION`, or change the destination
with `UMAY_INSTALL_DIR`. On Windows, download the `x86_64-windows` or
`aarch64-windows` zip from the [releases page](https://github.com/umaylang/umay/releases)
and add `umay.exe` to `PATH`. Every archive has a `.sha256` sibling.

### From source

Requires Rust 1.75 or newer and a C compiler/linker for generated programs.

```sh
git clone https://github.com/umaylang/umay.git
cd umay
cargo build --release
./target/release/umay version
```

## Quick start

```sh
umay new hello
cd hello
umay build src/main.um
./dist/main
```

`umay new` writes a `umay.toml` and `src/main.um`. UMAY projects never contain
a `target/` directory: compiler caches live in the OS user cache, and only final
artifacts appear in `dist/`.

```text
project/
├── umay.toml
├── src/
│   └── main.um
└── dist/
    └── application
```

## Targets

`--target` selects the system; without it the compiler builds for the host. All
ten triples below are recognised. Desktop objects can be linked on a host with
the matching SDK/CRT; mobile triples are **compile-only** here and require Xcode
or the Android NDK to produce an app.

| Triple | Arch | ABI | Object | Linking today |
| --- | --- | --- | --- | --- |
| `x86_64-unknown-linux-gnu` | x86_64 | SysV | ELF | Native |
| `x86_64-apple-darwin` | x86_64 | SysV | Mach-O | macOS runner |
| `x86_64-pc-windows-gnu` | x86_64 | Win64 | COFF | MinGW-w64 |
| `aarch64-unknown-linux-gnu` | AArch64 | AAPCS64 | ELF | Native / qemu |
| `aarch64-apple-darwin` | AArch64 | AAPCS64 | Mach-O | Cross-built on Intel macOS |
| `aarch64-w64-mingw32` | AArch64 | Win64 | COFF | llvm-mingw |
| `aarch64-apple-ios` | AArch64 | AAPCS64 | Mach-O | Objects only (Xcode required) |
| `aarch64-apple-ios-sim` | AArch64 | AAPCS64 | Mach-O | Objects only (Xcode required) |
| `aarch64-linux-android` | AArch64 | AAPCS64 | ELF | Objects only (NDK required) |
| `x86_64-linux-android` | x86_64 | SysV | ELF | Objects only (NDK required) |

```sh
umay build --target aarch64-unknown-linux-gnu main.um
umay asm --target aarch64-apple-darwin main.um      # print, don't link
umay asm --emit-object-only --target aarch64-apple-ios main.um
```

Backend differences are confined to `compiler/src/target.rs`, `codegen.rs`,
`isel/` and `aarch64.rs`: symbol prefixing, object directives, calling
convention and the runtime's system layer. `runtime/runtime.um` is the portable
body; `runtime/platform/*.um` supplies per-system C symbols and constants.

## Tooling

```text
check <files...>        Parse and validate source (--format json, --explain)
build <file>            Compile to an executable in dist/
run <file>              Compile and run
asm <file>              Print generated assembly
ast <file>              Print the syntax tree as JSON
expand <file>           Print macro-expanded source (--format json for spans)
mir <file>              Print lowered MIR
fmt <files...>          Format source (--check to report only)
lint <files...>         Style findings (--rules lists them)
explain <CODE>          Explain a diagnostic code
doctor                  Toolchain and cache information
bindgen --header H --out O    C header -> UMAY extern declarations
new <name>              Scaffold a project
clean                   Remove build artifacts
version                 Print the compiler version
```

Common options: `-O0`..`-O3`, `--target <triple>`, `--emit-object-only`.
Exit codes: `0` success, `1` compile error, `2` usage error, `3` I/O error,
`4` retired, `5` code generation failed.

## Examples

| Example | What it shows |
| --- | --- |
| [`examples/http-router.um`](examples/http-router.um) | Routed HTTP server with process-per-connection concurrency |
| [`examples/web-app/`](examples/web-app/) | Full web backend: routes, JSON, SQLite, sessions, templates |
| [`examples/v2/sqlite_spike/`](examples/v2/sqlite_spike/) | Real SQLite bound from `umay bindgen` output, no hand wrapper |
| [`examples/v2/gui_app/`](examples/v2/gui_app/) | Real WebKitGTK window with an HTML todo app |
| [`examples/v2/p5_todo_sdl.um`](examples/v2/p5_todo_sdl.um) | SDL3 headless GUI smoke test (`GUI_OK 2`) |
| [`examples/v2/p7_sprite.um`](examples/v2/p7_sprite.um) | 2D sprite demo with input and a fixed-timestep loop |
| [`examples/v2/p7_3d.um`](examples/v2/p7_3d.um) | Integer 3D software renderer |
| [`examples/v2/audio_tone.um`](examples/v2/audio_tone.um) | Deterministic PCM WAV generation |
| [`examples/v2/mobile_core.um`](examples/v2/mobile_core.um) | Shared note core and JSON IPC envelope |
| [`examples/v2/p8_derive.um`](examples/v2/p8_derive.um) | `#[derive(Copy)]` plus a declarative macro |

Run an example from a scratch directory so `dist/` lands there:

```sh
cd /tmp && mkdir umay-example && cd umay-example
umay build /path/to/umay/examples/v2/p5_todo_sdl.um
SDL_VIDEODRIVER=dummy ./dist/main
```

## Documentation

| Document | Contents |
| --- | --- |
| [docs/language-specification.md](docs/language-specification.md) | Normative v1 syntax and semantics |
| [docs/v2/README.md](docs/v2/README.md) | v2 track index and dependency order |
| [docs/v2/specification.md](docs/v2/specification.md) | Versioned v2 grammar |
| [docs/v2/feature-flags.md](docs/v2/feature-flags.md) | Feature names, lifecycle and diagnostics |
| [docs/v2/backward-compatibility.md](docs/v2/backward-compatibility.md) | The v1-freeze contract |
| [docs/type-system.md](docs/type-system.md) | Types, inference, generics, traits |
| [docs/memory-model.md](docs/memory-model.md) | Ownership, borrowing, destruction |
| [docs/compiler-architecture.md](docs/compiler-architecture.md) | Pipeline, modules, interfaces |
| [docs/diagnostics.md](docs/diagnostics.md) | Codes, schema, JSON contract |
| [docs/build-system.md](docs/build-system.md) | Manifest, caching, native dependencies |
| [docs/ai-syntax.md](docs/ai-syntax.md) | Python-simple, AI-native syntax (Waves 1–23) |
| [AGENTS.md](AGENTS.md) | Concise guide for AI coding agents writing UMAY |
| [docs/measurements.md](docs/measurements.md) | Recorded timings, sizes and baselines |
| [ROADMAP.md](ROADMAP.md) | Milestones and explicit exit criteria |
| [CHANGELOG.md](CHANGELOG.md) | Release history |
| [docs/adr/](docs/adr/) | Architecture Decision Records (0001–0024) |

Repository overview:

```text
compiler/   Rust implementation: frontend, MIR, ownership, backends, CLI, LSP
runtime/    UMAY runtime and per-system platform layers
stdlib/     UMAY standard library (fn, future, ipc, audio_wav, ...)
examples/   v1 applications and v2 feature spikes
docs/       specifications, v2 design, ADRs
scripts/    benchmark, packaging and release tooling
tests/      integration and cross-target tests (under compiler/tests/)
out/        release archives
```

## Building and testing

```sh
cargo build --release
cargo test --locked --manifest-path compiler/Cargo.toml
cargo clippy --all-targets --locked --manifest-path compiler/Cargo.toml -- -D warnings
cargo test --locked --test ui                    # compile-fail snapshots; BLESS=1 to update
cargo test --locked --features v2-gates          # opt-in feature-gate checks
cargo build --release --features v2-gates        # enforce gates in builds
```

The suite covers parser recovery, diagnostics and JSON, MIR lowering, ownership,
both backends, FFI ABI conformance, snapshots, reproducibility, and the v2
first slices. Two invariants are tested directly: the parser never panics on
truncated or mutated input, and generated archives are byte-reproducible.

## Not yet

These are real limits, not hidden bugs. Each is tracked in `ROADMAP.md`.

- **Async:** Linux `epoll` `Reactor`, `CancelToken`, `reactor_sleep_ms`, and
  `reactor_wait_readable` are available in `stdlib/async_rt.um`, but `async fn`
  `block_on` still uses a bounded busy-poll loop; no `Pin`, `spawn`, `select`,
  or static `Send`/`Sync` enforcement (`E0212`–`E0213`).
- **GUI:** no `umay-gui` `dyn Backend` facade, fonts, menus, dialogs, asset
  packaging, accessibility or webview JS↔UMAY callbacks.
- **Mobile:** compile-only objects; no iOS codesign/SPM/WKWebView shell, no
  Android NDK/JNI/Gradle AAR/APK/AAB. Store packages need macOS and accounts.
- **Game:** no GPU/Vulkan/Metal renderer, 3D z-buffer, textures, image decoder,
  gamepad or device audio playback (WAV generation works).
- **Macros:** no proc-macro/plugin ABI; library rules (`no dependencies`,
  `unsafe_code = "deny"`) are unchanged. See ADR 0022.
- **Traits:** no associated-type declarations, blanket-impl coherence,
  supertrait slot ordering, `Vec<Box<dyn T>>` or `impl Trait` returns.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). A phase may not claim a feature without
tests, and memory safety is never weakened to simplify an implementation.
Diagnostic codes must have `umay explain` entries; UI snapshots are regenerated
with `BLESS=1` and reviewed in the same diff.

## License

MIT OR Apache-2.0.
