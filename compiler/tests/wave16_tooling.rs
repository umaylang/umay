//! Wave 16 tests: `#[derive(Debug)]` composing with `Default/PartialEq/Clone/Hash/Json`,
//! `--json` machine-applicable diagnostic suggestions, and LSP hover contract display.

use std::process::Command;

#[test]
fn derive_debug_composes_with_all_derives_and_runs_natively() {
    let src = r##"
#[derive(Default, PartialEq, Clone, Hash, Json, Debug)]
struct Meta {
    version: u64,
    active: bool,
}

#[derive(Default, PartialEq, Clone, Hash, Json, Debug)]
struct Item {
    name: Bytes,
    meta: Meta,
}

fn main() -> i32 {
    let a = Item { name: Bytes::from_str("umay"), meta: Meta { version: 3u64, active: true } }
    let dbg = a.debug_bytes()
    if dbg.equals_str(r#"{"name":"umay","meta":{"version":3,"active":true}}"#) {
        println("DEBUG_OK")
        return 0
    }
    return 1
}
"##;
    let dir = std::env::temp_dir().join(format!("umay_wave16_dbg_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("dbg.um");
    std::fs::write(&file, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_umay"))
        .current_dir(&dir)
        .args(["run", file.to_str().unwrap()])
        .output()
        .expect("run umay");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}\nstdout: {stdout}");
    assert!(stdout.contains("DEBUG_OK"), "stdout: {stdout}");
}

#[test]
fn check_json_emits_structured_suggestions_and_verifier_warnings() {
    let src = "fn main() -> i32 {\n    let arr = [1, 2, 3]\n    let _ = arr[5]\n    return 0\n}\n";
    let dir = std::env::temp_dir().join(format!("umay_wave16_json_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("oob.um");
    std::fs::write(&file, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_umay"))
        .args(["check", "--verify-contracts", "--format", "json", file.to_str().unwrap()])
        .output()
        .expect("run umay check --format json");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(out.status.code(), Some(0), "stdout: {stdout}");
    assert!(stdout.contains("\"code\":\"W0107\""), "stdout: {stdout}");
    assert!(stdout.contains("\"suggestions\":["), "stdout: {stdout}");
}
