//! Tests for Wave 10 major update:
//! - static call-site contract verification (`W0105`)
//! - `Option::expect`, `Result::expect`, `assert_ne_i64`, `assert_eq_bytes`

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
fn static_call_site_contract_verifier_emits_w0105() {
    let src = r#"
fn divide(a, b: i64) -> i64
    requires { b != 0i64 }
    = a / b

fn positive(x: i64) -> i64
    requires { x > 0i64 }
    = x

fn main() -> i32 {
    let _ = divide(10i64, 0i64)
    let _ = positive(-3i64)
    let _ = divide(10i64, 2i64)
    let _ = positive(5i64)
    return 0
}
"#;
    let (out, _map) = parse_source("w0105.um", src);
    let count = out.diagnostics.items().iter().filter(|d| d.code == "W0105").count();
    assert_eq!(count, 2, "expected 2 W0105 warnings, got: {:?}", out.diagnostics);
}

#[test]
fn expect_and_extra_asserts_check_cleanly() {
    let src = r#"
#[test]
fn test_helpers() {
    let o = Option::Some(9i64)
    assert_eq_i64(o.expect("must have value"), 9i64)
    let r: Result<i64, i64> = Result::Ok(11i64)
    assert_eq_i64(r.expect("must be ok"), 11i64)
    assert_ne_i64(1i64, 2i64)
    let a = Bytes::from_str("umay")
    let b = Bytes::from_str("umay")
    assert_eq_bytes(&a, &b)
}
"#;
    check_clean("wave10_helpers.um", src);
}
