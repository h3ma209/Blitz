//! Local mock HTTP server matching method + path to saved examples.
//! Matching inspired by mock-server-runtime literals (reports/11).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use uuid::Uuid;

use super::collection::Collection;
use super::request::{HttpMethod, SavedExample};

#[derive(Debug, Clone)]
pub struct MockRoute {
    pub method: HttpMethod,
    pub path: String,
    pub example: SavedExample,
    /// Optional: require request header `name: value` substring match.
    pub match_header: Option<(String, String)>,
}

/// Optional fault-injection settings for the local mock server.
#[derive(Debug, Clone, Default)]
pub struct MockFaultConfig {
    /// Artificial latency in milliseconds added to every response.
    pub delay_ms: u64,
    /// Probability (0.0..=1.0) of injecting an error response instead of the matched example.
    pub error_rate: f64,
    /// HTTP status code returned on injected faults (defaults to 503).
    pub error_status: u16,
    /// Optional body returned on injected faults.
    pub error_body: Option<String>,
}

/// Build routes from all requests that have examples.
/// When `mock_match_name` / examples named, each example becomes a scenario route.
pub fn routes_from_collections(collections: &[Collection]) -> Vec<MockRoute> {
    let mut out = Vec::new();
    for col in collections {
        walk_items(&col.items, &mut out);
    }
    out
}

fn walk_items(items: &[super::collection::CollectionItem], out: &mut Vec<MockRoute>) {
    use super::collection::CollectionItem;
    for item in items {
        match item {
            CollectionItem::Request(r) => {
                let header_match = if !r.mock_match_header.is_empty() {
                    let (name, val) = r
                        .mock_match_header
                        .split_once(':')
                        .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
                        .unwrap_or((r.mock_match_header.clone(), String::new()));
                    Some((name, val))
                } else {
                    None
                };
                let name_filter = if r.mock_match_name.is_empty() {
                    None
                } else {
                    Some(r.mock_match_name.clone())
                };
                for ex in &r.examples {
                    if let Some(ref nf) = name_filter {
                        if !ex.name.to_ascii_lowercase().contains(&nf.to_ascii_lowercase()) {
                            continue;
                        }
                    }
                    out.push(MockRoute {
                        method: r.method,
                        path: path_only(&r.url),
                        example: ex.clone(),
                        match_header: header_match.clone(),
                    });
                }
            }
            CollectionItem::Folder(f) => walk_items(&f.items, out),
        }
    }
}

pub fn path_only(url: &str) -> String {
    // Strip scheme/host (or leading {{var}} base URL) and query; keep path.
    let (has_scheme, rest) = match url.split_once("://") {
        Some((_, r)) => (true, r),
        None => (false, url),
    };
    let path = if rest.contains('/') {
        rest.split_once('/')
            .map(|(_, p)| format!("/{p}"))
            .unwrap_or_else(|| "/".into())
    } else if has_scheme {
        "/".into()
    } else if url.starts_with('/') {
        url.to_string()
    } else {
        format!("/{url}")
    };
    path.split('?').next().unwrap_or(&path).to_string()
}

pub struct MockHandle {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    pub port: u16,
}

impl MockHandle {
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake listener
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Start mock on `127.0.0.1:port` (port 0 = ephemeral). Returns bound port.
pub fn start_mock(routes: Vec<MockRoute>, port: u16) -> Result<MockHandle, String> {
    start_mock_with_options(routes, port, MockFaultConfig::default())
}

/// Start mock on `127.0.0.1:port` with optional fault injection (latency / error rate).
pub fn start_mock_with_options(
    routes: Vec<MockRoute>,
    port: u16,
    faults: MockFaultConfig,
) -> Result<MockHandle, String> {
    let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let addr: SocketAddr = listener.local_addr().map_err(|e| e.to_string())?;
    let bound = addr.port();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_t = stop.clone();
    let routes = Arc::new(Mutex::new(routes));
    let counter = Arc::new(AtomicU64::new(0));

    let join = thread::spawn(move || {
        while !stop_t.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    // macOS/BSD accept() inherits O_NONBLOCK from listener; ensure blocking read/write.
                    let _ = stream.set_nonblocking(false);
                    let seq = counter.fetch_add(1, Ordering::Relaxed);
                    let _ = handle_conn(&mut stream, &routes, &faults, seq);
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(_) => break,
            }
        }
    });

    Ok(MockHandle {
        stop,
        join: Some(join),
        port: bound,
    })
}

fn should_inject_fault(error_rate: f64, seq: u64) -> bool {
    let rate = error_rate.clamp(0.0, 1.0);
    if rate <= 0.0 {
        return false;
    }
    if rate >= 1.0 {
        return true;
    }
    // SplitMix64 mixing on request sequence for deterministic, dependency-free sampling.
    let mut x = seq.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    let unit = (x as f64) / (u64::MAX as f64);
    unit < rate
}

fn handle_conn(
    stream: &mut TcpStream,
    routes: &Arc<Mutex<Vec<MockRoute>>>,
    faults: &MockFaultConfig,
    seq: u64,
) -> std::io::Result<()> {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf)?;
    let req = String::from_utf8_lossy(&buf[..n]);
    let first = req.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/").split('?').next().unwrap_or("/");
    let req_headers: Vec<(String, String)> = req
        .lines()
        .skip(1)
        .take_while(|l| !l.is_empty())
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect();

    if faults.delay_ms > 0 {
        thread::sleep(std::time::Duration::from_millis(faults.delay_ms));
    }

    if should_inject_fault(faults.error_rate, seq) {
        let status = if faults.error_status == 0 {
            503
        } else {
            faults.error_status
        };
        let body = faults
            .error_body
            .as_deref()
            .unwrap_or("{\"error\":\"injected fault\"}");
        let response = format!(
            "HTTP/1.1 {status} Injected Fault\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(response.as_bytes())?;
        let _ = stream.flush();
        let _ = stream.shutdown(std::net::Shutdown::Write);
        return Ok(());
    }

    let routes = routes.lock().unwrap_or_else(|e| e.into_inner());
    let found = routes.iter().find(|r| {
        if !r.method.as_str().eq_ignore_ascii_case(method) || !paths_match(&r.path, path) {
            return false;
        }
        if let Some((ref name, ref val)) = r.match_header {
            let ok = req_headers.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case(name)
                    && (val.is_empty() || v.to_ascii_lowercase().contains(&val.to_ascii_lowercase()))
            });
            if !ok {
                return false;
            }
        }
        true
    });

    let response = match found {
        Some(r) => {
            let mut headers = String::new();
            for (k, v) in &r.example.headers {
                if k.eq_ignore_ascii_case("content-length") || k.eq_ignore_ascii_case("transfer-encoding") {
                    continue;
                }
                headers.push_str(&format!("{k}: {v}\r\n"));
            }
            format!(
                "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n{headers}\r\n{}",
                r.example.status,
                if r.example.status_text.is_empty() {
                    "OK"
                } else {
                    &r.example.status_text
                },
                r.example.body.len(),
                r.example.body
            )
        }
        None => {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found"
                .to_string()
        }
    };
    stream.write_all(response.as_bytes())?;
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
    Ok(())
}

fn paths_match(template: &str, actual: &str) -> bool {
    // Exact or ignore trailing slash; simple `:id` segment or `{{var}}` template wildcard.
    if template == actual {
        return true;
    }
    let t: Vec<_> = template.trim_matches('/').split('/').collect();
    let a: Vec<_> = actual.trim_matches('/').split('/').collect();
    if t.len() != a.len() {
        return false;
    }
    t.iter().zip(a.iter()).all(|(tp, ap)| {
        tp.starts_with(':')
            || (tp.starts_with("{{") && tp.ends_with("}}"))
            || *tp == "*"
            || tp == ap
    })
}

/// Attach example to a request by id across collections.
pub fn save_example_to_request(
    collections: &mut [Collection],
    request_id: Uuid,
    example: SavedExample,
) -> bool {
    for col in collections.iter_mut() {
        if let Some(req) = col.find_request_mut(request_id) {
            req.examples.push(example);
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_only_strips_host() {
        assert_eq!(path_only("https://api.example.com/v1/users"), "/v1/users");
        assert_eq!(path_only("/local"), "/local");
    }

    #[test]
    fn wildcard_match() {
        assert!(paths_match("/users/:id", "/users/42"));
        assert!(!paths_match("/users/:id", "/users/42/extra"));
    }

    #[test]
    fn fault_injection_returns_error_status() {
        let route = MockRoute {
            method: HttpMethod::Get,
            path: "/ping".to_string(),
            example: SavedExample {
                id: Uuid::new_v4(),
                name: "ok".to_string(),
                status: 200,
                status_text: "OK".to_string(),
                headers: vec![],
                body: "{\"ok\":true}".to_string(),
            },
            match_header: None,
        };
        let handle = start_mock_with_options(
            vec![route],
            0,
            MockFaultConfig {
                delay_ms: 10,
                error_rate: 1.0,
                error_status: 503,
                error_body: Some("{\"fault\":true}".to_string()),
            },
        )
        .expect("start mock");

        let mut stream = TcpStream::connect(("127.0.0.1", handle.port)).expect("connect");
        stream
            .write_all(b"GET /ping HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .expect("write");
        let mut resp = String::new();
        stream.read_to_string(&mut resp).expect("read");
        handle.stop();

        assert!(resp.starts_with("HTTP/1.1 503"));
        assert!(resp.contains("{\"fault\":true}"));
    }
}
