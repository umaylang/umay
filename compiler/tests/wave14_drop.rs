//! Wave 14 tests: user-defined `Drop` (`fn drop(&mut self)`) wired into
//! `drop_elab.rs` + `dyn_drop.rs` with native execution checks for:
//! - deterministic reverse declaration drop order
//! - early `return` dropping live locals
//! - move preventing double-drop

use std::process::Command;

fn run_native(name: &str, src: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("umay_wave14_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.um"));
    std::fs::write(&file, src).unwrap();

    let bin = env!("CARGO_BIN_EXE_umay");
    let out = Command::new(bin)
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
fn user_drop_runs_in_reverse_order() {
    let src = r#"
struct Guard {
    id: i64,
}

impl Guard {
    fn drop(&mut self) {
        println_i64(self.id)
    }
}

fn work() {
    let g1 = Guard { id: 1i64 }
    let g2 = Guard { id: 2i64 }
    let _ = g1.id + g2.id
}

fn main() -> i32 {
    work()
    return 0
}
"#;
    let (code, stdout, stderr) = run_native("order", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("built dist/"))
        .collect();
    assert_eq!(lines, vec!["2", "1"], "expected reverse drop order, got stdout={stdout:?} stderr={stderr:?}");
}

#[test]
fn user_drop_runs_on_early_return() {
    let src = r#"
struct Guard {
    id: i64,
}

impl Guard {
    fn drop(&mut self) {
        println_i64(self.id)
    }
}

fn work(early: bool) -> i64 {
    let g1 = Guard { id: 10i64 }
    if early {
        return g1.id
    }
    return 0i64
}

fn main() -> i32 {
    let r = work(true)
    if r == 10i64 { 0 } else { 1 }
}
"#;
    let (code, stdout, stderr) = run_native("early_return", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("built dist/"))
        .collect();
    assert_eq!(lines, vec!["10"], "expected drop on early return, got stdout={stdout:?}");
}

#[test]
fn moved_value_is_not_double_dropped() {
    let src = r#"
struct Guard {
    id: i64,
}

impl Guard {
    fn drop(&mut self) {
        println_i64(self.id)
    }
}

fn consume(g: Guard) -> i64 {
    return g.id
}

fn work() {
    let g = Guard { id: 77i64 }
    let _ = consume(g)
}

fn main() -> i32 {
    work()
    return 0
}
"#;
    let (code, stdout, stderr) = run_native("no_double_drop", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("built dist/"))
        .collect();
    assert_eq!(lines, vec!["77"], "expected single drop (inside callee), got stdout={stdout:?}");
}
