//! Wave 15 native E2E tests: Linux `epoll` `Reactor`, `reactor_sleep_ms`,
//! `reactor_wait_readable` with real loopback TCP sockets, timeout firing,
//! and cooperative `CancelToken`.

use std::process::Command;

fn run_native(name: &str, user_src: &str) -> (i32, String, String) {
    let dir = std::env::temp_dir().join(format!("umay_wave15_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rt_path = format!("{}/../stdlib/async_rt.um", env!("CARGO_MANIFEST_DIR"));
    let rt_src = std::fs::read_to_string(&rt_path).expect("read stdlib/async_rt.um");
    let combined = format!("{rt_src}\n{user_src}\n");
    let file = dir.join(format!("{name}.um"));
    std::fs::write(&file, combined).unwrap();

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
fn reactor_sleep_and_cancel_token_work_natively() {
    let src = r#"
fn main() -> i32 {
    let mut r = Reactor::new(8usize)
    let t0 = monotonic_ms()
    reactor_sleep_ms(&r, 35)
    let elapsed = monotonic_ms() - t0
    if elapsed < 25i64 {
        r.close()
        return 1
    }

    let mut tok = CancelToken::new()
    if tok.is_cancelled() {
        r.close()
        return 2
    }
    tok.cancel()
    if !tok.is_cancelled() {
        r.close()
        return 3
    }
    let cancelled = reactor_wait_readable(&r, 0isize, 99u64, 50, &tok)
    r.close()
    if cancelled != -1 {
        return 4
    }
    println("REACTOR_SLEEP_OK")
    return 0
}
"#;
    let (code, stdout, stderr) = run_native("sleep_cancel", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    assert!(stdout.contains("REACTOR_SLEEP_OK"), "stdout: {stdout}");
}

#[test]
fn reactor_wakes_on_loopback_tcp_and_times_out_when_idle() {
    let src = r#"
fn main() -> i32 {
    let port: u16 = 19457u16
    let server = tcp_socket()
    let addr = address(port)
    if socket_is_closed(&server) || !socket_set_reuseaddr(&server) || !socket_bind(&server, &addr) || !socket_listen(&server, 8) {
        release_address(addr)
        socket_close(&server)
        return 1
    }
    release_address(addr)

    let mut r = Reactor::new(8usize)
    let tok = CancelToken::new()

    // Idle listener must time out quickly without hanging.
    let idle = reactor_wait_readable(&r, server.fd, 1u64, 30, &tok)
    if idle != 0 {
        r.close()
        socket_close(&server)
        return 3
    }

    // Connect from client and verify epoll reports the listener readable.
    let client = tcp_connect("127.0.0.1", port)
    if socket_is_closed(&client) {
        r.close()
        socket_close(&server)
        return 4
    }
    let ready = reactor_wait_readable(&r, server.fd, 7u64, 500, &tok)
    if ready != 1 {
        socket_close(&client)
        r.close()
        socket_close(&server)
        return 5
    }
    let conn = socket_accept(&server)
    if socket_is_closed(&conn) {
        socket_close(&client)
        r.close()
        socket_close(&server)
        return 6
    }

    socket_close(&conn)
    socket_close(&client)
    r.close()
    socket_close(&server)
    println("REACTOR_TCP_OK")
    return 0
}
"#;
    let (code, stdout, stderr) = run_native("tcp_epoll", src);
    assert_eq!(code, 0, "stderr: {stderr}\nstdout: {stdout}");
    assert!(stdout.contains("REACTOR_TCP_OK"), "stdout: {stdout}");
}
