//! Wave 20 tests: bare `Some`/`None`/`Ok`/`Err` in expressions & patterns,
//! plus suffix-free integer literals in everyday functions and contracts.

use std::process::Command;

fn run_native(name: &str, src: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("umay_wave20_{name}_{}", std::process::id()));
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
fn bare_option_and_result_variants_work_everywhere() {
    let src = r#"
fn double_opt(v: Option<i64>) -> i64 {
    if let Some(x) = v {
        x * 2
    } else {
        0
    }
}

fn unwrap_res(r: Result<i64, i64>) -> i64 {
    let Ok(v) = r else {
        return -1
    }
    return v
}

fn classify(r: Result<i64, i64>) -> i64 = match r {
    Ok(v) => v,
    Err(e) => -e,
}

fn pick_none(flag: bool) -> Option<i64> {
    if flag { Some(21) } else { None }
}

fn main() -> i32 {
    let a = double_opt(pick_none(true))
    let b = double_opt(None)
    let c = unwrap_res(Ok(10))
    let d = unwrap_res(Err(9))
    let e = classify(Err(5))
    let mut m: Option<i64> = Some(1)
    m = None

    if a == 42 && b == 0 && c == 10 && d == -1 && e == -5 && m.is_none() {
        println("WAVE20_OK")
        return 0
    }
    return 1
}
"#;
    let (code, stdout, stderr) = run_native("bare_variants", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    assert!(stdout.contains("WAVE20_OK"), "stdout: {stdout}");
}

#[test]
fn suffix_free_literals_work_in_contracts_and_loops() {
    let src = r#"
fn divide(a, b: i64) -> i64
    requires { b != 0 }
    ensures { result * b == a }
    = a / b

struct Counter { val: i64 }
impl Counter {
    fn inc(&mut self, delta: i64) -> i64
        requires { delta > 0 }
        ensures { self.val == old(self.val) + delta }
    {
        self.val = self.val + delta
        return self.val
    }
}

fn main() -> i32 {
    let mut c = Counter { val: 0 }
    let r = c.inc(5)
    let q = divide(20, 4)
    let mut i = 0i64
    while i < 3 invariant { i >= 0 } {
        i = i + 1
    }
    if r == 5 && q == 5 && i == 3 {
        println("WAVE20_LIT_OK")
        return 0
    }
    return 1
}
"#;
    let (code, stdout, stderr) = run_native("suffix_free", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    assert!(stdout.contains("WAVE20_LIT_OK"), "stdout: {stdout}");
}
