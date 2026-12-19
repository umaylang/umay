//! Tests for Wave 9 major update:
//! - static constant-contract warning `W0104` on `requires/ensures/invariant { false }`
//! - `#[derive(Clone)]` for primitives, `Bytes`, and nested structs
//! - `#[test]` attribute recognized without `W0010`
//! - `Option::unwrap`, `Result::unwrap`, and `Result::err`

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
fn const_false_contracts_emit_w0104() {
    let src = r#"
fn bad_req(x: i64) -> i64 requires { false } { x }
fn bad_ens(x: i64) -> i64 ensures { !true } { x }
fn bad_inv() {
    while false invariant { false } {}
}
"#;
    let (out, _map) = parse_source("w0104.um", src);
    let count = out.diagnostics.items().iter().filter(|d| d.code == "W0104").count();
    assert_eq!(count, 3, "expected 3 W0104 warnings, got: {:?}", out.diagnostics);
}

#[test]
fn derive_clone_and_partial_eq_combined() {
    let src = r#"
#[derive(Default, PartialEq, Clone)]
struct Meta {
    version: i64,
}

#[derive(Default, PartialEq, Clone)]
struct Item {
    name: Bytes,
    meta: Meta,
}

fn main() -> i32 {
    let a = Item { name: Bytes::from_str("umay"), meta: Meta { version: 2i64 } }
    let b = a.clone()
    assert_eq_bool(a.eq(&b), true)
    return 0
}
"#;
    check_clean("derive_clone.um", src);
}

#[test]
fn derive_clone_rejects_generic_struct_with_e0115() {
    let src = r#"
#[derive(Clone)]
struct Boxed<T> {
    val: T,
}
"#;
    let (out, _map) = parse_source("derive_clone_generic.um", src);
    assert!(
        out.diagnostics.items().iter().any(|d| d.code == "E0115"),
        "expected E0115, got: {:?}",
        out.diagnostics
    );
}

#[test]
fn test_attribute_and_option_result_unwraps_check_cleanly() {
    let src = r#"
#[test]
fn test_unwraps() {
    let o = Option::Some(10i64)
    assert_eq_i64(o.unwrap(), 10i64)
    let r: Result<i64, i64> = Result::Ok(20i64)
    assert_eq_i64(r.unwrap(), 20i64)
    let e: Result<i64, i64> = Result::Err(7i64)
    assert_eq_i64(e.err().unwrap(), 7i64)
}
"#;
    check_clean("test_attr_and_unwraps.um", src);
}
