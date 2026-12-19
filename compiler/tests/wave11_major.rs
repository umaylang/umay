//! Tests for Wave 11 major update:
//! - `W0105` propagation through top-level `const` and immutable `let` bindings
//! - `#[derive(Hash)]` deterministic FNV-1a 64-bit struct hashing
//! - `Bytes::ends_with_str`, `contains_str`, `trim_ascii`, `hash_u64`

use umayc::{analyze_source, parse_source};

fn check_clean(name: &str, src: &str) {
    let (diags, map) = analyze_source(name, src);
    let rendered = umayc::render_all(&diags, &map, false);
    assert!(
        diags.is_empty(),
        "expected clean analysis for {name}, got:\n{rendered}\n---\n{src}"
    );
}

#[test]
fn w0105_propagates_const_and_immutable_let_bindings() {
    let src = r#"
const ZERO: i64 = 0i64

fn divide(a, b: i64) -> i64
    requires { b != 0i64 }
    = a / b

fn main() -> i32 {
    let _ = divide(10i64, ZERO)
    let denom = 0i64
    let _ = divide(10i64, denom)
    let ok = 2i64
    let _ = divide(10i64, ok)
    return 0
}
"#;
    let (out, _map) = parse_source("w0105_prop.um", src);
    let count = out.diagnostics.items().iter().filter(|d| d.code == "W0105").count();
    assert_eq!(count, 2, "expected 2 W0105 warnings, got: {:?}", out.diagnostics);
}

#[test]
fn derive_hash_and_bytes_helpers_check_cleanly() {
    let src = r#"
#[derive(Default, PartialEq, Clone, Hash)]
struct Meta {
    version: u64,
    active: bool,
}

#[derive(Default, PartialEq, Clone, Hash)]
struct Item {
    name: Bytes,
    meta: Meta,
}

#[test]
fn test_hash_and_bytes() {
    let a = Item { name: Bytes::from_str("umay"), meta: Meta { version: 3u64, active: true } }
    let b = a.clone()
    assert(a.hash_u64() == b.hash_u64())

    let raw = Bytes::from_str("  hello umay\r\n")
    let trimmed = raw.trim_ascii()
    assert(trimmed.equals_str("hello umay"))
    assert(trimmed.ends_with_str("umay"))
    assert(trimmed.contains_str("lo um"))
}
"#;
    check_clean("wave11_hash_bytes.um", src);
}

#[test]
fn derive_hash_rejects_generic_struct_with_e0115() {
    let src = r#"
#[derive(Hash)]
struct Wrap<T> {
    val: T,
}
"#;
    let (out, _map) = parse_source("derive_hash_generic.um", src);
    assert!(
        out.diagnostics.items().iter().any(|d| d.code == "E0115"),
        "expected E0115, got: {:?}",
        out.diagnostics
    );
}
