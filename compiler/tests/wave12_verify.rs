//! Tests for Wave 12 static contract & safety verifier (`--verify-contracts`):
//! - `W0106`: division/modulo by constant zero (literal, `const`, `let`, `if d == 0` branch)
//! - `W0107`: out-of-bounds static array indexing (literal, repeat, immutable `let`)

use umayc::contract_verify::verify_program;
use umayc::parse_source;

#[test]
fn detects_div_and_rem_by_zero_across_const_let_and_branch() {
    let src = r#"
const ZERO: i64 = 0i64

fn f(x: i64) -> i64 {
    let a = 10i64 / 0i64
    let b = 10i64 % ZERO
    let d = 0i64
    let c = 10i64 / d
    let e = if x == 0i64 { 10i64 / x } else { 10i64 / x }
    return a + b + c + e
}
"#;
    let (parsed, _map) = parse_source("w0106.um", src);
    let diags = verify_program(&parsed.program);
    let count = diags.iter().filter(|d| d.code == "W0106").count();
    assert_eq!(count, 4, "expected 4 W0106 warnings, got: {diags:?}");
}

#[test]
fn detects_oob_static_array_index() {
    let src = r#"
fn f() -> i32 {
    let arr = [1, 2, 3]
    let x = arr[5]
    let y = arr[-1]
    let idx = 3
    let z = arr[idx]
    let rep = [0; 2]
    let w = rep[2]
    let ok = arr[1]
    return x + y + z + w + ok
}
"#;
    let (parsed, _map) = parse_source("w0107.um", src);
    let diags = verify_program(&parsed.program);
    let count = diags.iter().filter(|d| d.code == "W0107").count();
    assert_eq!(count, 4, "expected 4 W0107 warnings, got: {diags:?}");
}

#[test]
fn safe_code_produces_zero_verifier_warnings() {
    let src = r#"
fn f(x: i64) -> i64 {
    let arr = [10i64, 20i64, 30i64]
    let a = arr[0]
    let b = arr[2]
    let q = if x != 0i64 { a / x } else { b }
    return q
}
"#;
    let (parsed, _map) = parse_source("clean.um", src);
    let diags = verify_program(&parsed.program);
    assert!(diags.is_empty(), "expected no warnings, got: {diags:?}");
}

#[test]
fn verifier_never_panics_on_malformed_input() {
    let bad = "fn f( { let a = [1, 2\n let b = 10 / \n let c = a[";
    let (parsed, _map) = parse_source("bad.um", bad);
    let _ = verify_program(&parsed.program);
}
