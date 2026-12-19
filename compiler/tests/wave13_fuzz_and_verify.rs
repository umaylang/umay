//! Wave 13 adversarial & fuzz-style invariants across the full frontend +
//! contract verifier + MIR round-trip pipeline: zero panics guaranteed.

use umayc::contract_verify::verify_program;
use umayc::{analyze_source, lower_to_mir, mir_parse, parse_source};

#[test]
fn truncated_prefixes_of_wave_features_never_panic() {
    let programs = [
        r#"
#[derive(Default, PartialEq, Clone, Hash)]
struct Meta { version: u64, active: bool }

fn divide(a, b: i64) -> i64
    requires { b != 0i64 }
    ensures { result * b == a }
    = a / b

fn inc(x: i64) -> i64
    requires { x >= 0i64 }
    ensures { result == old(x) + 1i64 }
{
    let mut i = 0i64
    while i < 3i64 invariant { i >= 0i64 } {
        i = i + 1i64
    }
    return x + 1i64
}

fn main() -> i32 {
    let a = [1, 2, 3]
    let x = if let Option::Some(v) = Option::Some(1i64) { v } else { 0i64 }
    let mut n = 2i64
    while let Option::Some(k) = if n > 0i64 { n = n - 1i64; Option::Some(n) } else { Option::None } {
        let _ = k
    }
    assert_eq_i64(x, 1i64)
    return a[0]
}
"#,
    ];

    for src in programs {
        let mut idx = 0;
        for end in 0..=src.len() {
            if !src.is_char_boundary(end) {
                continue;
            }
            let prefix = &src[..end];
            let (parsed, _map) = parse_source("fuzz_prefix.um", prefix);
            let _ = verify_program(&parsed.program);
            if idx % 60 == 0 || end == src.len() {
                let _ = analyze_source("fuzz_prefix.um", prefix);
                let _ = lower_to_mir("fuzz_prefix.um", prefix);
            }
            idx += 1;
        }
    }
}

#[test]
fn mir_round_trip_handles_strings_with_commas_and_quotes() {
    let src = r#"
fn main() -> i32 {
    let a = "hello, world, \"quoted\""
    let b = "a,b,c"
    let _ = a
    let _ = b
    return 0
}
"#;
    let text = lower_to_mir("mir_str.um", src)
        .unwrap_or_else(|(d, _)| panic!("unexpected diagnostics: {:?}", d));
    let parsed = mir_parse::parse_program(&text)
        .unwrap_or_else(|e| panic!("mir round-trip failed line {}: {}\n{text}", e.line, e.message));
    assert!(!parsed.bodies.is_empty());
}

#[test]
fn verifier_survives_deeply_nested_expressions() {
    let mut src = String::from("fn f() -> i64 {\n    let x = ");
    for _ in 0..40 {
        src.push_str("(1i64 + ");
    }
    src.push_str("1i64");
    for _ in 0..40 {
        src.push(')');
    }
    src.push_str("\n    let arr = [1, 2, 3]\n    let _ = arr[x]\n    return x / 0i64\n}\n");
    let (parsed, _map) = parse_source("deep.um", &src);
    let diags = verify_program(&parsed.program);
    assert!(diags.iter().any(|d| d.code == "W0106"));
}
