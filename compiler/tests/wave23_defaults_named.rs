//! Wave 23 tests:
//! - Default parameter values & named arguments (free fn, pub fn, impl methods)
//! - Negative compile-fail checks (`E0116`, `E0117`)
//! - Tuple destructuring (`let (a, b) = pair`)
//! - `umay fmt` idempotency over all Wave 20–23 syntax
//! - Prefix-truncation fuzz check (zero panics)

use std::process::Command;
use umayc::parse_source;

fn run_native(name: &str, src: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("umay_wave23_{name}_{}", std::process::id()));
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
fn default_params_named_args_and_tuple_destructuring_work_natively() {
    let src = r#"
fn connect(host: &str, port: i64 = 5432, tls: bool = true) -> i64 {
    let _ = host
    if tls { port + 10000 } else { port }
}

struct Server {
    base: i64,
}

impl Server {
    fn score(&self, bonus: i64 = 10, scale: i64 = 2) -> i64 = (self.base + bonus) * scale
}

fn pair() -> (i64, i64) = (12i64, 30i64)

fn main() -> i32 {
    let c1 = connect("localhost")
    let c2 = connect("localhost", 8080)
    let c3 = connect("localhost", tls = false)
    let c4 = connect(tls = false, host = "db", port = 3306)

    let s = Server { base: 5 }
    let m1 = s.score()
    let m2 = s.score(scale = 3)

    let (a, b) = pair()
    if c1 == 15432 && c2 == 18080 && c3 == 5432 && c4 == 3306 && m1 == 30 && m2 == 45 && a + b == 42 {
        println("WAVE23_OK")
        return 0
    }
    return 1
}
"#;
    let (code, stdout, stderr) = run_native("defaults_named", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    assert!(stdout.contains("WAVE23_OK"), "stdout: {stdout}");
}

#[test]
fn rejects_required_param_after_default_with_e0116() {
    let src = "fn bad(a: i64 = 1, b: i64) -> i64 = a + b\n";
    let (out, _map) = parse_source("bad_e0116.um", src);
    assert!(
        out.diagnostics.items().iter().any(|d| d.code == "E0116"),
        "expected E0116, got: {:?}",
        out.diagnostics
    );
}

#[test]
fn rejects_invalid_named_and_missing_args_with_e0117() {
    let src = r#"
fn connect(host: str, port: i64 = 5432, tls: bool = true) -> i64 = port

fn main() -> i32 {
    let _ = connect("a", bogus = 1)
    let _ = connect("a", port = 1, port = 2)
    let _ = connect(tls = false, "a")
    let _ = connect(port = 80)
    return 0
}
"#;
    let (out, _map) = parse_source("bad_e0117.um", src);
    let count = out.diagnostics.items().iter().filter(|d| d.code == "E0117").count();
    assert!(count >= 4, "expected at least 4 E0117 errors, got {count}: {:?}", out.diagnostics);
}

#[test]
fn fmt_is_idempotent_over_wave20_to_23_syntax() {
    let src = r##"fn connect(host: str, port: i64 = 5432, tls: bool = true) -> i64 {
    let _ = host
    let _ = r"""
SELECT 1"""
    let _ = """
hello
world"""
    let p = Some(port) ?? 8080
    if 0 <= p < 65536 && p in 1..=65535 && tls {
        return p
    }
    return 0
}
"##;
    let once = umayc::fmt::format(src);
    assert_eq!(once.errors, 0);
    let twice = umayc::fmt::format(&once.text);
    assert_eq!(twice.errors, 0);
    assert_eq!(once.text, twice.text, "fmt must be idempotent");
}

#[test]
fn defaults_and_named_args_never_panic_on_truncated_prefixes() {
    let src = r#"
fn connect(host: str, port: i64 = 5432, tls: bool = true) -> i64 = port
fn main() -> i32 {
    let _ = connect("localhost", tls = false)
    return 0
}
"#;
    for end in 0..=src.len() {
        if !src.is_char_boundary(end) {
            continue;
        }
        let _ = parse_source("fuzz_w23.um", &src[..end]);
    }
}
