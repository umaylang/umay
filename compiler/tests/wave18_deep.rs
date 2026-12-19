//! Wave 18 tests:
//! - Integer interval lattice in `contract_verify.rs` (branch refinement,
//!   interval arithmetic, `for` range bounds, false-positive checks)
//! - Macro span remapping in `analyze_source`

use umayc::contract_verify::verify_program;
use umayc::{analyze_source, parse_source};

#[test]
fn interval_lattice_catches_oob_for_range_and_stays_quiet_when_safe() {
    let bad = r#"
fn f() -> i32 {
    let arr = [10, 20, 30]
    let mut s = 0
    for i in 0..5 {
        s = s + arr[i]
    }
    return s
}
"#;
    let (parsed, _map) = parse_source("oob_for.um", bad);
    let diags = verify_program(&parsed.program);
    assert!(
        diags.iter().any(|d| d.code == "W0107"),
        "expected W0107 for 0..5 indexing len 3 array, got: {diags:?}"
    );

    let good = r#"
fn f() -> i32 {
    let arr = [10, 20, 30]
    let mut s = 0
    for i in 0..3 {
        s = s + arr[i]
    }
    return s
}
"#;
    let (parsed_ok, _map) = parse_source("ok_for.um", good);
    let diags_ok = verify_program(&parsed_ok.program);
    assert!(diags_ok.is_empty(), "expected zero warnings for safe 0..3 loop, got: {diags_ok:?}");
}

#[test]
fn interval_lattice_refines_div_by_zero_in_branches() {
    let src = r#"
fn f(x: i64) -> i64 {
    let a = if x >= 0i64 { 10i64 / x } else { 1i64 }
    let b = if x > 0i64 { 10i64 / x } else { 1i64 }
    return a + b
}
"#;
    let (parsed, _map) = parse_source("iv_div.um", src);
    let diags = verify_program(&parsed.program);
    let count = diags.iter().filter(|d| d.code == "W0106").count();
    assert_eq!(count, 1, "expected W0106 only on x >= 0 branch (not x > 0), got: {diags:?}");
}

#[test]
fn macro_sema_error_remaps_to_invocation_file() {
    let src = r#"
macro_rules! bad_add {
    ($x:expr) => { $x + "nope" };
}

fn main() -> i32 {
    let _ = bad_add!(1i64)
    return 0
}
"#;
    let (diags, map) = analyze_source("caller.um", src);
    assert!(diags.has_errors(), "expected type error inside macro expansion");
    let err = diags.items().iter().find(|d| d.severity == umayc::diagnostics::Severity::Error).unwrap();
    let file_name = err.span.and_then(|s| map.get(s.file)).map(|f| f.name()).unwrap_or("");
    assert_eq!(file_name, "caller.um", "expected span remapped to caller.um, got {file_name:?} ({err:?})");
}
