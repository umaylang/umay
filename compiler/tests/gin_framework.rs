//! Integration tests for `stdlib/gin.um` and `decode_chunked_body` in
//! `stdlib/http.um`.

use umayc::analyze_source;

fn check_clean(name: &str, src: &str) {
    let (diags, map) = analyze_source(name, src);
    let rendered = umayc::render_all(&diags, &map, false);
    assert!(
        diags.is_empty(),
        "expected clean analysis for {name}, got:\n{rendered}\n---\n{src}"
    );
}

#[test]
fn gin_api_example_checks_cleanly() {
    let src = include_str!("../../examples/gin-api.um");
    check_clean("examples/gin-api.um", src);
}

#[test]
fn gin_handle_raw_middleware_and_groups_check_cleanly() {
    let src = r#"
fn ping(c: &mut GinContext) = c.text(200, "pong")

fn user(c: &mut GinContext) {
    let id = c.param("id")
    let j = JsonOut::new().begin_object().key("id").string(id).end_object()
    c.json(200, j.bytes())
}

fn guard(c: &mut GinContext) {
    if c.header("x-block").is_some() {
        c.abort_with_json(403, "blocked")
    }
}

fn main() -> i32 {
    let mut app = GinApp::new()
    app.use_mw(gin_mw_cors)
    app.use_mw(gin_mw_security_headers)
    app.use_mw(guard)
    app.get("/ping", ping)
    app.group_route("/api/v1", "GET", "/users/:id", user)
    let r1 = app.handle_raw(Bytes::from_str("GET /ping HTTP/1.1\r\nHost: localhost\r\n\r\n"))
    let r2 = app.handle_raw(Bytes::from_str("GET /api/v1/users/7 HTTP/1.1\r\nHost: localhost\r\n\r\n"))
    let r3 = app.handle_raw(Bytes::from_str("GET /ping HTTP/1.1\r\nX-Block: 1\r\n\r\n"))
    let r4 = app.handle_raw(Bytes::from_str("POST /ping HTTP/1.1\r\nHost: localhost\r\n\r\n"))
    let r5 = app.handle_raw(Bytes::from_str("GET /missing HTTP/1.1\r\nHost: localhost\r\n\r\n"))
    app.release()
    if r1.status() != 200 || r2.status() != 200 || r3.status() != 403 || r4.status() != 405 || r5.status() != 404 {
        return 1
    }
    return 0
}
"#;
    check_clean("gin_handle_raw.um", src);
}

#[test]
fn chunked_body_decoder_checks_cleanly() {
    let src = r#"
fn main() -> i32 {
    let raw = Bytes::from_str("5\r\nhello\r\n6;ext=1\r\n world\r\n0\r\n\r\n")
    let decoded = decode_chunked_body(raw)
    let expected = Bytes::from_str("hello world")
    match decoded {
        Option::Some(b) => if b.equals(&expected) { 0 } else { 1 },
        Option::None => 2,
    }
}
"#;
    check_clean("chunked.um", src);
}
