//! Wave 21 tests: Python-simple syntax desugarings (native E2E + fuzz):
//! - chained comparisons (`0 <= i < len`) with single evaluation of middle operand
//! - null-coalescing (`opt ?? default`) with lazy RHS
//! - triple-quoted multiline strings (`"""..."""` and `r"""..."""`)
//! - range membership (`x in lo..hi`, `x in lo..=hi`)
//! - prefix-truncation fuzz check (zero panics)

use std::process::Command;
use umayc::parse_source;

fn run_native(name: &str, src: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("umay_wave21_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.um"));
    std::fs::write(&file, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_umay"))
        .current_dir(&dir)
        .args(["run", file.to_str().unwrap()])
        .output()
        .expect("run umay");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let code = out.status.code().unwrap_or(-1);
    let _ = std::fs::remove_dir_all(&dir);
    (code, stdout, stderr)
}

#[test]
fn chained_comparisons_evaluate_middle_once() {
    let src = r#"
fn tick(calls: &mut i64, value: i64) -> i64 {
    *calls = *calls + 1
    return value
}

fn main() -> i32 {
    let mut calls = 0i64
    let ok1 = 0 <= tick(&mut calls, 5) < 10
    let ok2 = 0 <= tick(&mut calls, 10) < 10
    let ok3 = 1 < tick(&mut calls, 2) <= 2 < 5
    if ok1 && !ok2 && ok3 && calls == 3 {
        println("CHAIN_OK")
        return 0
    }
    return 1
}
"#;
    let (code, stdout, stderr) = run_native("chained", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    assert!(stdout.contains("CHAIN_OK"), "stdout: {stdout}");
}

#[test]
fn null_coalescing_is_lazy_and_chains() {
    let src = r#"
fn boom() -> i64 {
    panic("coalesce RHS must not execute for Some")
    return -1
}

fn main() -> i32 {
    let a: Option<i64> = Some(7)
    let b: Option<i64> = None
    let r1 = a ?? boom()
    let r2 = b ?? 42
    let r3 = b ?? a ?? 99
    if r1 == 7 && r2 == 42 && r3 == 7 {
        println("COALESCE_OK")
        return 0
    }
    return 1
}
"#;
    let (code, stdout, stderr) = run_native("coalesce", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    assert!(stdout.contains("COALESCE_OK"), "stdout: {stdout}");
}

#[test]
fn triple_quoted_strings_and_range_membership_work() {
    let src = r##"
fn main() -> i32 {
    let s = """
hello
world"""
    let r = r"""
{"ok":true}"""
    let bs = Bytes::from_str(s)
    let br = Bytes::from_str(r)
    if !bs.equals_str("hello\nworld") { return 1 }
    if !br.equals_str(r#"{"ok":true}"#) { return 2 }

    let x = 5i64
    let mut hits = 0i64
    if x in 0..10 { hits = hits + 1 }
    if x in 0..5 { hits = hits + 10 }
    if x in 0..=5 { hits = hits + 100 }
    if hits == 101 {
        println("TRIPLE_IN_OK")
        return 0
    }
    return 3
}
"##;
    let (code, stdout, stderr) = run_native("triple_in", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    assert!(stdout.contains("TRIPLE_IN_OK"), "stdout: {stdout}");
}

#[test]
fn pythonic_syntax_never_panics_on_truncated_prefixes() {
    let src = r##"
fn f(x: Option<i64>) -> i64 {
    let v = x ?? 0
    if 0 <= v < 10 && v in 0..=9 {
        let _ = """
hi"""
        return v
    }
    match x { Some(n) => n, None => 0 }
}
"##;
    for end in 0..=src.len() {
        if !src.is_char_boundary(end) {
            continue;
        }
        let _ = parse_source("fuzz_py.um", &src[..end]);
    }
}
