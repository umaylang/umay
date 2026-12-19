//! Tests for Wave 3 AI-friendly compiler features:
//! - raw non-interpolated strings: `r"..."` and `r#"..."#`
//! - `let PAT = EXPR else { ... }` desugaring
//! - `#[derive(Json)]` compile-time `to_json` / `from_json` / `from_json_object`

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
fn raw_strings_skip_escapes_and_interpolation() {
    let src = r##"
fn main() -> i32 {
    let a = r#"{"ok":true,"msg":"hi"}"#
    let b = r"\d+\.\d+"
    let ba = Bytes::from_str(a)
    let bb = Bytes::from_str(b)
    if ba.len() == 24usize && bb.len() == 8usize { 0 } else { 1 }
}
"##;
    check_clean("raw_strings.um", src);
}

#[test]
fn let_else_desugars_and_checks_cleanly() {
    let src = r#"
fn unwrap_or_neg(v: Option<i64>) -> i64 {
    let Option::Some(x) = v else {
        return -1i64
    }
    return x
}

fn main() -> i32 {
    let a = unwrap_or_neg(Option::Some(42i64))
    if a == 42i64 { 0 } else { 1 }
}
"#;
    check_clean("let_else.um", src);
}

#[test]
fn derive_json_nested_struct_checks_cleanly() {
    let src = r##"
#[derive(Json)]
struct Meta {
    version: i64,
}

#[derive(Json)]
struct User {
    name: Bytes,
    age: i64,
    active: bool,
    meta: Meta,
}

fn main() -> i32 {
    let doc = Bytes::from_str(r#"{"name":"umay","age":2,"active":true,"meta":{"version":3}}"#)
    let Option::Some(user) = User::from_json(&doc) else {
        return 1
    }
    let out = user.to_json()
    if out.equals_str(r#"{"name":"umay","age":2,"active":true,"meta":{"version":3}}"#) { 0 } else { 2 }
}
"##;
    check_clean("derive_json.um", src);
}

#[test]
fn derive_default_and_json_combined_check_cleanly() {
    let src = r#"
#[derive(Json, Default)]
struct Profile {
    name: Bytes,
    visits: i64,
    active: bool,
}

fn main() -> i32 {
    let mut p = Profile::default()
    p.name = Bytes::from_str("umay")
    p.visits = 3i64
    let _ = p.to_json()
    return 0
}
"#;
    check_clean("derive_default.um", src);
}

#[test]
fn derive_json_rejects_generic_struct_with_e0115() {
    let src = r#"
#[derive(Json)]
struct Boxed<T> {
    value: T,
}
"#;
    let (out, _map) = parse_source("derive_generic.um", src);
    assert!(
        out.diagnostics.items().iter().any(|d| d.code == "E0115"),
        "expected E0115, got: {:?}",
        out.diagnostics
    );
}
