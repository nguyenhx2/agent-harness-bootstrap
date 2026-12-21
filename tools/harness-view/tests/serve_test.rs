//! The request gate, driven over a real socket against a real server.
//!
//! Every route is in one table, and every refusal is asserted for every route:
//! a check that is only exercised on the endpoint it was written for is a check
//! one new route away from being bypassed. The server here is started with a
//! known token through `serve_gated`, so a request can be built with the right
//! token, the wrong one, or none.

use harness_view::serve;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// Every route the server answers, plus one it does not. The 404 is in the
/// table on purpose: the gate runs before routing, so even "not found" is not
/// something a foreign Host is allowed to learn.
const ROUTES: [(&str, &str); 15] = [
    ("GET", "/"),
    ("GET", "/roots"),
    ("GET", "/graph.json"),
    ("GET", "/assess"),
    ("GET", "/rubric"),
    ("GET", "/paths"),
    ("GET", "/file?path=.claude/agents/app.md"),
    ("GET", "/browse"),
    ("GET", "/reference"),
    ("POST", "/toggle"),
    ("POST", "/command"),
    ("POST", "/instruction"),
    ("POST", "/agent"),
    ("POST", "/reference"),
    ("GET", "/no-such-route"),
];

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hv-serve-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join(".claude/agents")).unwrap();
    std::fs::create_dir_all(d.join(".claude/commands")).unwrap();
    std::fs::write(d.join(".claude/agents/app.md"), "---\nname: app\nmodel: sonnet\n---\n# app\n").unwrap();
    std::fs::write(d.join(".claude/commands/go.md"), "# go\n1. do it\n").unwrap();
    d
}

struct Live {
    port: u16,
}

impl Live {
    fn start(root: &Path) -> Live {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let gate = serve::Gate::new(port, TOKEN.to_string());
        let r = root.to_path_buf();
        std::thread::spawn(move || {
            let _ = serve::serve_gated(server, gate, r);
        });
        Live { port }
    }

    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// One raw request: `headers` is the complete header block (no Host is
    /// added for you, because the Host is one of the things under test).
    fn send(&self, method: &str, path: &str, headers: &str, body: &[u8]) -> (u16, String, String) {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let head = format!(
            "{method} {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        s.write_all(head.as_bytes()).unwrap();
        s.write_all(body).unwrap();
        s.flush().unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let out = String::from_utf8_lossy(&out).into_owned();
        let status = out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let (head, body) = out.split_once("\r\n\r\n").unwrap_or((&out, ""));
        (status, head.to_string(), body.to_string())
    }

    /// A request the gate accepts, with `extra` header lines appended.
    fn ok_headers(&self, extra: &str) -> String {
        format!("Host: {}\r\nX-Harness-Token: {TOKEN}\r\nContent-Type: application/json\r\n{extra}", self.host())
    }
}

fn body_for(root: &Path, path: &str) -> Vec<u8> {
    let r = root.display().to_string();
    let v = match path {
        "/toggle" => serde_json::json!({"root": r, "kind": "command", "name": "nope", "enable": true}),
        "/command" => serde_json::json!({"root": r, "name": "go", "content": "# go\n1. do it\n"}),
        "/instruction" => serde_json::json!({"root": r, "key": "agents", "name": "", "content": "x"}),
        "/agent" => serde_json::json!({"root": r, "name": "app", "model": "sonnet"}),
        _ => serde_json::json!({"root": r, "op": "nope", "kind": "nope"}),
    };
    v.to_string().into_bytes()
}

#[test]
fn every_route_refuses_a_foreign_or_missing_host() {
    let d = tmp("host");
    let live = Live::start(&d);
    let port = live.port;
    for (method, path) in ROUTES {
        let body = if method == "POST" { body_for(&d, path) } else { Vec::new() };
        for host in [
            format!("Host: evil.example:{port}\r\n"),      // DNS rebinding
            format!("Host: 127.0.0.1:{}\r\n", port + 1),   // right name, wrong port
            "Host: 127.0.0.1\r\n".to_string(),             // no port at all
            format!("Host: 127.0.0.1.evil.example:{port}\r\n"),
            String::new(),                                 // no Host header
        ] {
            let headers = format!(
                "{host}X-Harness-Token: {TOKEN}\r\nContent-Type: application/json\r\n"
            );
            let (code, _, text) = live.send(method, path, &headers, &body);
            assert_eq!(code, 403, "{method} {path} with {host:?} must be 403, got {code}: {text}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// A second Host (or Origin, Sec-Fetch-Site, token) header is refused, in
/// either order: a gate that reads only the first lets a foreign value ride
/// along behind a good one.
#[test]
fn every_route_refuses_a_repeated_gate_header() {
    let d = tmp("dup");
    let live = Live::start(&d);
    let own = live.host();
    let origin = format!("Origin: http://{own}\r\n");
    for (method, path) in ROUTES {
        let body = if method == "POST" { body_for(&d, path) } else { Vec::new() };
        let mut cases = vec![
            format!("Host: {own}\r\nHost: evil.example\r\nX-Harness-Token: {TOKEN}\r\n"),
            format!("Host: evil.example\r\nHost: {own}\r\nX-Harness-Token: {TOKEN}\r\n"),
            format!("Host: {own}\r\nHost: {own}\r\nX-Harness-Token: {TOKEN}\r\n"),
        ];
        if path != "/" {
            cases.push(format!("Host: {own}\r\n{origin}Origin: http://evil.example\r\nX-Harness-Token: {TOKEN}\r\n"));
            cases.push(format!("Host: {own}\r\nSec-Fetch-Site: same-origin\r\nSec-Fetch-Site: cross-site\r\nX-Harness-Token: {TOKEN}\r\n"));
            cases.push(format!("Host: {own}\r\nX-Harness-Token: {TOKEN}\r\nX-Harness-Token: {TOKEN}\r\n"));
        }
        for h in cases {
            let headers = format!("{h}Content-Type: application/json\r\n");
            let (code, _, text) = live.send(method, path, &headers, &body);
            assert_eq!(code, 403, "{method} {path} with {h:?} must be 403, got {code}: {text}");
        }
        // and the same request with each header once still goes through the gate
        let (code, _, text) = live.send(method, path, &live.ok_headers(&origin), &body);
        assert_ne!(code, 403, "{method} {path}: the single-header control was refused: {text}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn every_route_but_the_page_needs_the_token() {
    let d = tmp("token");
    let live = Live::start(&d);
    for (method, path) in ROUTES {
        let body = if method == "POST" { body_for(&d, path) } else { Vec::new() };
        let base = format!("Host: {}\r\nContent-Type: application/json\r\n", live.host());
        let wrong = format!("{base}X-Harness-Token: {}\r\n", "f".repeat(TOKEN.len()));
        let short = format!("{base}X-Harness-Token: {}\r\n", &TOKEN[..10]);
        for headers in [base.clone(), wrong, short] {
            let (code, _, text) = live.send(method, path, &headers, &body);
            if path == "/" {
                assert_eq!(code, 200, "GET / is the bootstrap and needs no token: {text}");
            } else {
                assert_eq!(code, 403, "{method} {path} without the right token must be 403: {text}");
            }
        }
        // and with it, the gate lets the request through to the route
        let (code, _, text) = live.send(method, path, &live.ok_headers(""), &body);
        assert_ne!(code, 403, "{method} {path} with the token must pass the gate: {text}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn every_api_route_refuses_a_cross_origin_browser_request() {
    let d = tmp("origin");
    let live = Live::start(&d);
    for (method, path) in ROUTES.iter().filter(|(_, p)| *p != "/") {
        let body = if *method == "POST" { body_for(&d, path) } else { Vec::new() };
        for extra in [
            "Origin: http://evil.example\r\n",
            "Origin: http://127.0.0.1:1\r\n",
            "Sec-Fetch-Site: cross-site\r\n",
            "Sec-Fetch-Site: same-site\r\n",
        ] {
            let (code, _, text) = live.send(method, path, &live.ok_headers(extra), &body);
            assert_eq!(code, 403, "{method} {path} with {extra:?} must be 403: {text}");
        }
    }
    // this origin, both spellings, is fine
    let own = format!("Origin: http://localhost:{}\r\nSec-Fetch-Site: same-origin\r\n", live.port);
    let (code, _, text) = live.send("GET", "/roots", &live.ok_headers(&own), b"");
    assert_eq!(code, 200, "{text}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_page_carries_the_token_and_locks_itself_down() {
    let d = tmp("page");
    let live = Live::start(&d);
    let (code, head, body) = live.send("GET", "/", &format!("Host: {}\r\n", live.host()), b"");
    assert_eq!(code, 200);
    assert!(
        body.contains(&format!(r#"<meta name="harness-view-token" content="{TOKEN}">"#)),
        "the page does not carry the token"
    );
    let h = head.to_ascii_lowercase();
    for want in [
        "content-security-policy: default-src 'none'",
        "frame-ancestors 'none'",
        "connect-src 'self'",
        "x-content-type-options: nosniff",
    ] {
        assert!(h.contains(want), "GET / lacks `{want}`:\n{head}");
    }
    // nosniff on an API response too
    let (_, head, _) = live.send("GET", "/roots", &live.ok_headers(""), b"");
    assert!(head.to_ascii_lowercase().contains("x-content-type-options: nosniff"), "{head}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn bodies_are_limited_and_validated_before_they_are_parsed() {
    let d = tmp("body");
    let live = Live::start(&d);
    let before = std::fs::read(d.join(".claude/commands/go.md")).unwrap();

    // A declared length past the cap is refused from the header alone: the
    // server answers before the client has sent a byte of the body. Only the
    // status line is read; the socket is then dropped, which is what lets the
    // server stop waiting for a body that is never coming.
    let mut s = TcpStream::connect(("127.0.0.1", live.port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let head = format!(
        "POST /command HTTP/1.1\r\n{}Content-Length: 64000000\r\nConnection: close\r\n\r\n",
        live.ok_headers("")
    );
    s.write_all(head.as_bytes()).unwrap();
    let mut first = [0u8; 12];
    s.read_exact(&mut first).unwrap();
    assert_eq!(&first, b"HTTP/1.1 413", "a 64 MB declared body must be 413 at once");
    drop(s);
    // ...and the server is not stuck behind it: the next request is answered.
    let (code, _, text) = live.send("GET", "/roots", &live.ok_headers(""), b"");
    assert_eq!(code, 200, "a refused body stalled the request loop: {text}");

    // A real body one byte past the cap: refused, nothing written.
    let r = d.display().to_string().replace('\\', "\\\\");
    let mut big = format!(r#"{{"root":"{r}","name":"go","content":""#).into_bytes();
    big.resize(2 * 1024 * 1024 + 1 - 2, b'a');
    big.extend_from_slice(b"\"}");
    let (code, _, text) = live.send("POST", "/command", &live.ok_headers(""), &big);
    assert_eq!(code, 413, "{text}");

    for (what, ct, body) in [
        ("malformed JSON", "application/json", b"{\"root\": ".to_vec()),
        ("JSON that is not an object", "application/json", b"[1,2,3]".to_vec()),
        ("bytes that are not UTF-8", "application/json", vec![b'{', 0xff, 0xfe, b'}']),
    ] {
        let headers = format!("Host: {}\r\nX-Harness-Token: {TOKEN}\r\nContent-Type: {ct}\r\n", live.host());
        let (code, _, text) = live.send("POST", "/command", &headers, &body);
        assert_eq!(code, 400, "{what} must be 400: {text}");
    }
    // A media type that only CONTAINS application/json is not it.
    for ct in ["text/plain; x=application/json", "application/jsonx", "text/plain"] {
        let headers = format!("Host: {}\r\nX-Harness-Token: {TOKEN}\r\nContent-Type: {ct}\r\n", live.host());
        let (code, _, text) = live.send("POST", "/command", &headers, &body_for(&d, "/command"));
        assert_eq!(code, 415, "Content-Type {ct:?} must be 415: {text}");
    }
    // ...while the exact type with a charset parameter is accepted.
    let headers = format!(
        "Host: {}\r\nX-Harness-Token: {TOKEN}\r\nContent-Type: Application/JSON; charset=utf-8\r\n",
        live.host()
    );
    let (code, _, text) = live.send("POST", "/command", &headers, &body_for(&d, "/command"));
    assert_eq!(code, 200, "{text}");

    assert_eq!(std::fs::read(d.join(".claude/commands/go.md")).unwrap(), before);
    let _ = std::fs::remove_dir_all(&d);
}

/// A symlinked `.claude/commands` (or `.claude/agents`) pointing outside the
/// repository turns a perfectly valid NAME into a write somewhere else. Both
/// editors must refuse it and leave the outside file alone. Skipped, with a
/// note, where the OS will not let this process make a directory link.
#[test]
fn a_symlinked_write_target_outside_the_root_is_refused() {
    let base = std::env::temp_dir().join(format!("hv-serve-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("repo");
    let outside = base.join("outside");
    std::fs::create_dir_all(root.join(".claude")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("go.md"), "# outside\n").unwrap();
    std::fs::write(outside.join("app.md"), "---\nname: app\nmodel: opus\n---\n").unwrap();
    let mut made = true;
    for sub in ["commands", "agents"] {
        #[cfg(unix)]
        let ok = std::os::unix::fs::symlink(&outside, root.join(".claude").join(sub)).is_ok();
        #[cfg(windows)]
        let ok = std::os::windows::fs::symlink_dir(&outside, root.join(".claude").join(sub)).is_ok();
        made &= ok;
    }
    if !made {
        eprintln!("SKIP: this machine refused to create a directory symlink");
        let _ = std::fs::remove_dir_all(&base);
        return;
    }
    let live = Live::start(&root);
    let r = root.display().to_string();
    let cmd = serde_json::json!({"root": r, "name": "go", "content": "# owned\n"}).to_string();
    let (code, _, text) = live.send("POST", "/command", &live.ok_headers(""), cmd.as_bytes());
    assert_eq!(code, 400, "{text}");
    assert!(text.contains("outside the repository"), "{text}");
    let agent = serde_json::json!({"root": r, "name": "app", "model": "haiku"}).to_string();
    let (code, _, text) = live.send("POST", "/agent", &live.ok_headers(""), agent.as_bytes());
    assert_eq!(code, 400, "{text}");
    assert!(text.contains("outside the repository"), "{text}");
    assert_eq!(std::fs::read_to_string(outside.join("go.md")).unwrap(), "# outside\n");
    assert!(std::fs::read_to_string(outside.join("app.md")).unwrap().contains("opus"));
    let _ = std::fs::remove_dir_all(&base);
}

/// A command file that is itself a link is not written through: the file it
/// points to stays as it was, and the link stays a link.
#[test]
fn a_linked_command_file_is_not_written_through() {
    let d = tmp("cmdlink");
    let target = d.join("notes/go.md");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, "# shared\n").unwrap();
    let link = d.join(".claude/commands/go.md");
    std::fs::remove_file(&link).unwrap();
    #[cfg(unix)]
    let ok = std::os::unix::fs::symlink(&target, &link).is_ok();
    #[cfg(windows)]
    let ok = std::os::windows::fs::symlink_file(&target, &link).is_ok();
    if !ok {
        eprintln!("SKIP: this machine refused to create a file symlink");
        return;
    }
    let live = Live::start(&d);
    let (code, _, text) = live.send("POST", "/command", &live.ok_headers(""), &body_for(&d, "/command"));
    assert_ne!(code, 200, "a write through a linked command file was accepted: {text}");
    assert!(text.contains("symbolic link"), "{text}");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "# shared\n");
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    let _ = std::fs::remove_dir_all(&d);
}
