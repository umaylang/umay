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
    match decoded {
        Option::Some(b) => if b.equals_str("hello world") { 0 } else { 1 },
        Option::None => 2,
    }
}
"#;
    check_clean("chunked.um", src);
}

#[test]
fn websocket_rfc6455_helpers_check_cleanly() {
    let src = r#"
fn main() -> i32 {
    let key = Bytes::from_str("dGhlIHNhbXBsZSBub25jZQ==")
    let accept = ws_accept_key(key)
    if !accept.equals_str("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=") {
        return 1
    }
    let raw = Bytes::from_str("GET /ws HTTP/1.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n")
    let req = parse_request(raw)
    let Option::Some(res) = ws_upgrade_response(&req) else {
        return 2
    }
    if res.status() != 101 {
        return 3
    }
    let encoded = ws_encode_text("ping")
    let Option::Some(frame) = ws_decode_frame(encoded) else {
        return 4
    }
    if frame.opcode != WS_OP_TEXT || !frame.payload.equals_str("ping") {
        return 5
    }
    return 0
}
"#;
    check_clean("websocket.um", src);
}

#[test]
fn gin_poll_and_middlewares_check_cleanly() {
    let src = r##"
fn ok(c: &mut GinContext) = c.json_ok(r#"{"ok":true}"#)

fn main() -> i32 {
    let mut app = GinApp::new()
    app.use_mw(gin_mw_request_id)
    app.use_mw(gin_mw_body_limit_64k)
    app.get("/health", ok)
    let _ = app.handle_raw(Bytes::from_str("GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n"))
    let rc = app.serve_poll(0u16, 16usize)
    app.release()
    return rc
}
"##;
    check_clean("gin_poll.um", src);
}

#[test]
fn gin_epoll_and_panic_recovery_check_cleanly() {
    let src = r##"
fn ok(c: &mut GinContext) = c.json_ok(r#"{"ok":true}"#)
fn boom(_c: &mut GinContext) {
    panic("kaboom" as *const u8)
}

fn main() -> i32 {
    let mut app = GinApp::new()
    app.get("/health", ok)
    app.get("/boom", boom)
    let req = parse_request(Bytes::from_str("GET /boom HTTP/1.1\r\nHost: localhost\r\n\r\n"))
    let _ = app.dispatch_safe(req)
    let rc = app.serve_epoll(0u16, 16usize)
    app.release()
    return rc
}
"##;
    check_clean("gin_epoll.um", src);
}

#[test]
fn gin_full_example_checks_cleanly() {
    let src = include_str!("../../examples/gin-full.um");
    check_clean("examples/gin-full.um", src);
}

#[test]
fn chunked_encode_and_extended_db_clients_check_cleanly() {
    let src = r#"
fn main() -> i32 {
    let raw = Bytes::from_str("hello chunked")
    let enc = encode_chunked_body(raw, 4usize)
    let Option::Some(dec) = decode_chunked_body(enc) else {
        return 1
    }
    if !dec.equals_str("hello chunked") {
        return 2
    }
    let Option::Some(r) = RedisClient::connect("127.0.0.1", 6379u16) else {
        return 3
    }
    let _ = r.set_ex("k", "v", 60i64)
    let _ = r.exists("k")
    let _ = r.hset("h", "f", "v")
    let _ = r.hget("h", "f")
    r.close()
    let Option::Some(pg) = PgClient::connect_with_password("127.0.0.1", 5432u16, "u", "p", "db") else {
        return 4
    }
    let Option::Some(row) = pg.query_first_row("SELECT 1") else {
        pg.close()
        return 5
    }
    let _ = pg_row_column_count(&row)
    let _ = pg_row_column(&row, 0usize)
    pg.close()
    return 0
}
"#;
    check_clean("phase3_extended.um", src);
}

#[test]
fn ecosystem_modules_check_cleanly() {
    let src = r#"
fn traced(c: &mut GinContext) {
    let _ = c.get_str("trace_id")
    c.json_ok("ok")
}

fn main() -> i32 {
    let mut app = GinApp::new()
    app.use_mw(gin_mw_trace)
    app.get("/t", traced)
    let _ = app.handle_raw(Bytes::from_str("GET /t HTTP/1.1\r\nHost: localhost\r\n\r\n"))
    app.release()

    let req = parse_request(Bytes::from_str("POST /up HTTP/1.1\r\nContent-Type: multipart/form-data; boundary=b\r\n\r\n"))
    let _ = multipart_count(&req)
    let _ = multipart_file(&req, "f")

    let _ = h2_is_preface(h2_preface())
    let _ = h2_decode_frame(h2_encode_data(1u32, Bytes::from_str("hi"), true))
    let _ = h2_encode_settings_empty()
    let _ = h2_encode_settings_ack()
    let _ = h2_encode_ping_ack(Bytes::from_str("12345678"))
    let _ = h2_encode_window_update(0u32, 65535u32)
    let _ = h2_encode_goaway(1u32, 0u32)

    let empty = Bytes::from_str("")
    let _ = s3_sha256_hex(&empty)
    let sk = s3_sigv4_signing_key("secret", "20261219", "us-east-1", "s3")
    let _ = s3_sigv4_signature(&sk, &empty)
    let _ = s3_authorization_header("AKIA", "scope", "host", "sig")

    let k1 = kafka_encode_api_versions_req(1u32, "umay")
    let _ = kafka_read_correlation_id(&k1)
    let _ = kafka_encode_produce_req(2u32, "umay", "t", 0u32, empty)

    let gm = grpc_encode_message(false, Bytes::from_str("p"))
    let _ = grpc_decode_message(gm)
    let _ = grpc_is_request(&req)

    let mut pool = PgPool::new("127.0.0.1", 5432u16, "u", "p", "db", 2usize)
    let Option::Some(pg) = pool.acquire() else {
        pool.close()
        return 0
    }
    let _ = pg.prepare("s", "SELECT 1")
    let params: [Bytes; 1] = [Bytes::from_str("1")]
    let _ = pg.query_prepared_first_row("s", params as *const Bytes, 1usize)
    pool.release_conn(pg)
    pool.close()
    return 0
}
"#;
    check_clean("ecosystem.um", src);
}

#[test]
fn h2_hpack_s3_kafka_otel_clients_check_cleanly() {
    let src = r##"
fn ok(c: &mut GinContext) = c.json_ok(r#"{"ok":true}"#)

fn main() -> i32 {
    let mut app = GinApp::new()
    app.get("/health", ok)
    let sock = closed_socket()
    let _ = h2_serve_connection(&sock, &app)
    let _ = h2_encode_response_headers(1u32, 200, Bytes::from_str("application/json"), 11usize, false)
    let _ = hpack_decode_headers(Bytes::from_str(""))
    app.release()

    let s3 = S3Client::new("127.0.0.1", 9000u16, "AKIA", "SECRET", "us-east-1", "b")
    let _ = s3.put_object("a", Bytes::from_str("x"), "text/plain", "20261219T000000Z", "20261219")
    let _ = s3.delete_object("a", "20261219T000000Z", "20261219")

    let Option::Some(k0) = KafkaClient::connect("127.0.0.1", 9092u16) else {
        return 0
    }
    let mut k = k0
    let _ = k.api_versions("umay")
    let _ = k.produce("umay", "t", 0u32, Bytes::from_str("m"))
    k.close()

    let mut ot = OtelExporter::new("127.0.0.1", 4318u16)
    ot.record_span(Bytes::from_str("op"), Bytes::from_str("0123456789abcdef0123456789abcdef"), Bytes::from_str("0123456789abcdef"), 200i64, 1i64)
    let _ = ot.flush_http()
    ot.close()
    return 0
}
"##;
    check_clean("h2_s3_kafka_otel.um", src);
}

#[test]
fn redis_and_postgres_clients_check_cleanly() {
    let src = r#"
fn main() -> i32 {
    let Option::Some(r) = RedisClient::connect("127.0.0.1", 6379u16) else {
        return 1
    }
    let _ = r.ping()
    let _ = r.set("k", "v")
    let _ = r.get("k")
    let _ = r.incr("n")
    let _ = r.del("k")
    r.close()

    let Option::Some(pg) = PgClient::connect("127.0.0.1", 5432u16, "postgres", "postgres") else {
        return 2
    }
    let _ = pg.exec("SELECT 1")
    let _ = pg.query_first_row("SELECT 1")
    pg.close()
    return 0
}
"#;
    check_clean("db_clients.um", src);
}
