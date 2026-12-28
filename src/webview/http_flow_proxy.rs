use crate::core::proxy::{build_cors_headers, HttpFlowProxyConfig};
use parking_lot::RwLock;
use std::io::Read;
use std::sync::OnceLock;
use url::Url;

static CONFIG: OnceLock<RwLock<HttpFlowProxyConfig>> = OnceLock::new();

fn state() -> &'static RwLock<HttpFlowProxyConfig> {
    CONFIG.get_or_init(|| RwLock::new(HttpFlowProxyConfig::default()))
}

pub fn set_config(cfg: HttpFlowProxyConfig) {
    *state().write() = cfg;
}

pub fn get_config() -> HttpFlowProxyConfig {
    state().read().clone()
}

pub fn is_enabled() -> bool {
    state().read().enabled
}

const SKIP_REQ_HEADERS: &[&str] = &[
    "host",
    "connection",
    "keep-alive",
    "proxy-connection",
    "upgrade",
    "content-length",
];

// Drop hop-by-hop headers, stale encoding/length headers (ureq decodes gzip/deflate automatically),
// and upstream CORS headers (replaced with clean permissive ones to avoid duplicate ACAO).
const SKIP_RESP_HEADERS: &[&str] = &[
    "transfer-encoding",
    "connection",
    "keep-alive",
    "content-encoding",
    "content-length",
    "set-cookie",
    "access-control-allow-origin",
    "access-control-allow-credentials",
    "access-control-allow-methods",
    "access-control-allow-headers",
    "access-control-expose-headers",
    "access-control-max-age",
];

#[derive(Debug, Clone)]
pub struct ForwardedResponse {
    pub status: u16,
    pub reason: String,
    pub headers: String,
    pub body: Vec<u8>,
    pub set_cookies: Vec<(String, String)>, // (target_url, raw Set-Cookie header)
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedCookie {
    pub name: String,
    pub value: String,
    pub domain: Option<String>,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: String, // "none" | "strict" | "lax"
    pub expires_unix_secs: Option<f64>,
}

pub fn parse_set_cookie(raw: &str) -> Option<ParsedCookie> {
    let mut parts = raw.split(';');
    let first = parts.next()?.trim();
    let (name, value) = first.split_once('=')?;
    let name = name.trim();
    let value = value.trim();
    if name.is_empty() {
        return None;
    }

    let mut domain = None;
    let mut path = "/".to_string();
    let mut secure = false;
    let mut http_only = false;
    let mut same_site = "lax".to_string();
    let mut max_age: Option<i64> = None;
    let mut expires_raw: Option<String> = None;

    for attr in parts {
        let attr = attr.trim();
        if attr.is_empty() {
            continue;
        }
        let (k, v) = match attr.split_once('=') {
            Some((k, v)) => (k.trim().to_ascii_lowercase(), v.trim()),
            None => (attr.to_ascii_lowercase(), ""),
        };
        match k.as_str() {
            "domain" => {
                let d = v.trim_start_matches('.');
                if !d.is_empty() {
                    // RFC 6265 / WebView2 CreateCookie: explicit Domain attribute is a domain cookie
                    // matching the domain and all subdomains (requires leading '.').
                    domain = Some(format!(".{d}"));
                }
            }
            "path" => {
                if !v.is_empty() {
                    path = v.to_string();
                }
            }
            "secure" => secure = true,
            "httponly" => http_only = true,
            "samesite" => same_site = v.to_ascii_lowercase(),
            "max-age" => {
                if let Ok(secs) = v.parse::<i64>() {
                    max_age = Some(secs);
                }
            }
            "expires" => {
                if !v.is_empty() {
                    expires_raw = Some(v.to_string());
                }
            }
            _ => {}
        }
    }

    let expires_unix_secs = if let Some(secs) = max_age {
        Some((chrono::Utc::now().timestamp() + secs) as f64)
    } else if let Some(ref exp) = expires_raw {
        parse_cookie_expires(exp)
    } else {
        None
    };

    Some(ParsedCookie {
        name: name.to_string(),
        value: value.to_string(),
        domain,
        path,
        secure,
        http_only,
        same_site,
        expires_unix_secs,
    })
}

/// Parses standard RFC 2822 and WAF dash-separated RFC 850/Netscape cookie `Expires` dates.
fn parse_cookie_expires(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(s) {
        return Some(dt.timestamp() as f64);
    }
    // Many WAFs (e.g. ArvanCloud / Cloudflare / Nginx) emit "Mon, 28-Dec-2026 10:00:00 GMT"
    // or "Monday, 28-Dec-26 10:00:00 GMT"
    let normalized = s.trim_end_matches(" GMT").trim_end_matches(" UTC").trim();
    let fmts = [
        "%a, %d-%b-%Y %H:%M:%S",
        "%A, %d-%b-%Y %H:%M:%S",
        "%a, %d-%b-%y %H:%M:%S",
        "%A, %d-%b-%y %H:%M:%S",
        "%a, %d %b %Y %H:%M:%S",
        "%d-%b-%Y %H:%M:%S",
    ];
    for fmt in fmts {
        if let Ok(ndt) = chrono::NaiveDateTime::parse_from_str(normalized, fmt) {
            return Some(ndt.and_utc().timestamp() as f64);
        }
    }
    None
}

/// Merges cookies from WebView2 CookieManager into existing request headers without dropping
/// HttpOnly clearance cookies when the request already carries non-HttpOnly cookies.
pub fn merge_cookie_headers(
    headers: &mut Vec<(String, String)>,
    manager_cookies: &[(String, String)],
) {
    if manager_cookies.is_empty() {
        return;
    }
    let mut existing_names = std::collections::HashSet::<String>::new();
    let mut existing_parts = Vec::<String>::new();
    let mut cookie_idx: Option<usize> = None;

    for (idx, (k, v)) in headers.iter().enumerate() {
        if k.eq_ignore_ascii_case("cookie") {
            if cookie_idx.is_none() {
                cookie_idx = Some(idx);
            }
            for part in v.split(';') {
                let p = part.trim();
                if p.is_empty() {
                    continue;
                }
                if let Some((n, _)) = p.split_once('=') {
                    existing_names.insert(n.trim().to_string());
                }
                existing_parts.push(p.to_string());
            }
        }
    }

    for (name, val) in manager_cookies {
        if !name.is_empty() && !existing_names.contains(name) {
            existing_names.insert(name.clone());
            existing_parts.push(format!("{name}={val}"));
        }
    }

    if existing_parts.is_empty() {
        return;
    }
    let merged = existing_parts.join("; ");
    if let Some(first_idx) = cookie_idx {
        headers[first_idx].1 = merged;
        // Drop any duplicate Cookie headers beyond the first
        let mut seen = false;
        headers.retain(|(k, _)| {
            if k.eq_ignore_ascii_case("cookie") {
                if !seen {
                    seen = true;
                    true
                } else {
                    false
                }
            } else {
                true
            }
        });
    } else {
        headers.push(("Cookie".to_string(), merged));
    }
}

fn should_skip_request_header(name: &str) -> bool {
    SKIP_REQ_HEADERS
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s))
}

pub fn should_skip_response_header(name: &str) -> bool {
    SKIP_RESP_HEADERS
        .iter()
        .any(|s| name.eq_ignore_ascii_case(s))
}

fn html_attr_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

fn js_string_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '<' => out.push_str("\\u003c"),
            '\r' | '\n' => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Forwards a single WebView2 request through the configured HttpFlowProxy endpoint.
/// Preserves request body & Content-Type, carries cookies, handles CORS preflight,
/// strips stale Content-Encoding/Content-Length after decompression, and follows up to 10 redirects.
pub fn forward_request(
    cfg: &HttpFlowProxyConfig,
    method: &str,
    uri: &str,
    req_headers: &[(String, String)],
    req_body: Option<&[u8]>,
    is_document: bool,
) -> Result<ForwardedResponse, String> {
    let origin = req_headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("origin"))
        .map(|(_, v)| v.as_str());

    // Answer CORS preflight locally with 204 + permissive CORS
    if method.eq_ignore_ascii_case("OPTIONS") {
        let req_method = req_headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("access-control-request-method"))
            .map(|(_, v)| v.as_str());
        if req_method.is_some() {
            let req_hdrs = req_headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("access-control-request-headers"))
                .map(|(_, v)| v.as_str());
            return Ok(ForwardedResponse {
                status: 204,
                reason: "No Content".to_string(),
                headers: build_cors_headers(origin, req_method, req_hdrs),
                body: Vec::new(),
                set_cookies: Vec::new(),
            });
        }
    }

    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(std::time::Duration::from_secs(100))
        .build();

    let mut current_uri = uri.to_string();
    let mut current_method = method.to_string();
    let mut current_headers: Vec<(String, String)> = req_headers.to_vec();
    let mut current_body: Option<Vec<u8>> = req_body.map(|b| b.to_vec());
    let mut collected_cookies: Vec<(String, String)> = Vec::new();

    for _hop in 0..10 {
        let mut req = agent.request(&current_method, &cfg.endpoint);
        req = req.set(
            &cfg.url_header_name,
            &HttpFlowProxyConfig::encode_target_url(&current_uri),
        );
        req = req.set(&cfg.no_redirect_header_name, "1");

        for (k, v) in &current_headers {
            if should_skip_request_header(k) {
                continue;
            }
            // Don't forward the proxy's own control headers if present
            if k.eq_ignore_ascii_case(&cfg.url_header_name)
                || k.eq_ignore_ascii_case(&cfg.no_redirect_header_name)
            {
                continue;
            }
            req = req.set(k, v);
        }

        let resp_res = if let Some(ref b) = current_body {
            req.send_bytes(b)
        } else {
            req.call()
        };

        let resp = match resp_res {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(format!("HttpFlowProxy request failed: {e}")),
        };

        let hop_set_cookies: Vec<String> = resp.all("Set-Cookie").iter().map(|s| (*s).to_string()).collect();
        for sc in &hop_set_cookies {
            collected_cookies.push((current_uri.clone(), sc.clone()));
        }

        let status = resp.status();
        if (300..400).contains(&status) {
            if let Some(loc) = resp.header("Location") {
                if let Ok(base_url) = Url::parse(&current_uri) {
                    if let Ok(next_url) = base_url.join(loc) {
                        let next_str = next_url.to_string();
                        if is_document {
                            let html = format!(
                                "<!doctype html><meta charset=\"utf-8\">                                 <meta http-equiv=\"refresh\" content=\"0;url={}\">                                 <script>location.replace({});</script>",
                                html_attr_escape(&next_str),
                                js_string_escape(&next_str),
                            );
                            return Ok(ForwardedResponse {
                                status: 200,
                                reason: "OK".to_string(),
                                headers: "Content-Type: text/html; charset=utf-8\r\n".to_string(),
                                body: html.into_bytes(),
                                set_cookies: collected_cookies,
                            });
                        } else {
                            // Sub-resource redirect: follow server-side through the proxy as GET,
                            // carrying forward any cookies set on the previous hop.
                            current_uri = next_str;
                            current_method = "GET".to_string();
                            current_body = None;
                            current_headers.retain(|(k, _)| {
                                !k.eq_ignore_ascii_case("content-type")
                            });
                            if !hop_set_cookies.is_empty() {
                                let new_pairs: Vec<String> = hop_set_cookies
                                    .iter()
                                    .filter_map(|sc| parse_set_cookie(sc))
                                    .map(|c| format!("{}={}", c.name, c.value))
                                    .collect();
                                if !new_pairs.is_empty() {
                                    if let Some((_, existing)) = current_headers
                                        .iter_mut()
                                        .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
                                    {
                                        if !existing.is_empty() {
                                            existing.push_str("; ");
                                        }
                                        existing.push_str(&new_pairs.join("; "));
                                    } else {
                                        current_headers
                                            .push(("Cookie".to_string(), new_pairs.join("; ")));
                                    }
                                }
                            }
                            continue;
                        }
                    }
                }
            }
        }

        let reason = if resp.status_text().is_empty() {
            "OK".to_string()
        } else {
            resp.status_text().to_string()
        };

        let mut header_lines = Vec::new();
        for name in resp.headers_names() {
            if should_skip_response_header(&name) {
                continue;
            }
            for val in resp.all(&name) {
                header_lines.push(format!("{name}: {val}"));
            }
        }

        // Permissive CORS echoing Origin when present
        if let Some(orig) = origin.map(str::trim).filter(|s| !s.is_empty()) {
            header_lines.push(format!("Access-Control-Allow-Origin: {orig}"));
            header_lines.push("Access-Control-Allow-Credentials: true".to_string());
        }

        let mut body = Vec::new();
        let _ = resp
            .into_reader()
            .take(64 * 1024 * 1024)
            .read_to_end(&mut body);

        // Provide exact decoded Content-Length so WebView2 never sees stale compressed lengths
        header_lines.push(format!("Content-Length: {}", body.len()));

        return Ok(ForwardedResponse {
            status,
            reason,
            headers: header_lines.join("\r\n"),
            body,
            set_cookies: collected_cookies,
        });
    }

    Err("HttpFlowProxy exceeded maximum redirect hops".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_stale_encoding_and_length_headers() {
        assert!(should_skip_response_header("Content-Encoding"));
        assert!(should_skip_response_header("content-length"));
        assert!(should_skip_response_header("Transfer-Encoding"));
        assert!(should_skip_response_header("Access-Control-Allow-Origin"));
        assert!(!should_skip_response_header("Content-Type"));
        assert!(!should_skip_response_header("Cache-Control"));
    }

    #[test]
    fn parses_set_cookie_attributes() {
        let c = parse_set_cookie(
            "session_id=abc123; Domain=.example.com; Path=/api; HttpOnly; Secure; SameSite=None; Max-Age=3600",
        )
        .unwrap();
        assert_eq!(c.name, "session_id");
        assert_eq!(c.value, "abc123");
        assert_eq!(c.domain.as_deref(), Some(".example.com"));
        assert_eq!(c.path, "/api");
        assert!(c.http_only);
        assert!(c.secure);
        assert_eq!(c.same_site, "none");
        assert!(c.expires_unix_secs.is_some());

        // Host-only cookie (no Domain attribute) keeps domain = None
        let host_only = parse_set_cookie("tok=xyz; Path=/; HttpOnly").unwrap();
        assert_eq!(host_only.domain, None);

        // Explicit Domain without leading dot still normalizes to leading '.' per RFC 6265
        let no_dot = parse_set_cookie("cf=1; Domain=torob.com; Expires=Mon, 28-Dec-2026 10:00:00 GMT").unwrap();
        assert_eq!(no_dot.domain.as_deref(), Some(".torob.com"));
        assert!(no_dot.expires_unix_secs.is_some());

        // Merge CookieManager HttpOnly cookies with existing request Cookie header
        let mut hdrs = vec![("Cookie".to_string(), "js_flag=1".to_string())];
        merge_cookie_headers(
            &mut hdrs,
            &[
                ("js_flag".to_string(), "old".to_string()),
                ("arvan_clearance".to_string(), "secret_token".to_string()),
            ],
        );
        assert_eq!(hdrs.len(), 1);
        assert_eq!(hdrs[0].1, "js_flag=1; arvan_clearance=secret_token");
    }

    #[test]
    fn preflight_returns_204_with_cors() {
        let cfg = HttpFlowProxyConfig {
            enabled: true,
            endpoint: "http://127.0.0.1:9/".to_string(),
            url_header_name: "httpflow-proxy".to_string(),
            no_redirect_header_name: "httpflow-no-redirect".to_string(),
        };
        let hdrs = vec![
            ("Origin".to_string(), "https://site.example".to_string()),
            ("Access-Control-Request-Method".to_string(), "POST".to_string()),
            (
                "Access-Control-Request-Headers".to_string(),
                "content-type".to_string(),
            ),
        ];
        let resp = forward_request(&cfg, "OPTIONS", "https://api.example/captcha", &hdrs, None, false).unwrap();
        assert_eq!(resp.status, 204);
        assert!(resp.headers.contains("Access-Control-Allow-Origin: https://site.example"));
        assert!(resp.headers.contains("Access-Control-Allow-Credentials: true"));
    }

    #[test]
    fn post_body_and_cookies_forwarded_to_local_mock_proxy() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut data = Vec::new();
            let mut buf = [0u8; 1024];
            loop {
                let n = sock.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                data.extend_from_slice(&buf[..n]);
                let s = String::from_utf8_lossy(&data);
                if s.contains("{\"captcha\":\"42\"}") {
                    break;
                }
            }
            let req_str = String::from_utf8_lossy(&data).to_string();
            let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: tok=xyz; Path=/; HttpOnly\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
            sock.write_all(resp.as_bytes()).unwrap();
            let _ = sock.flush();
            let _ = sock.shutdown(std::net::Shutdown::Write);
            req_str
        });

        let cfg = HttpFlowProxyConfig {
            enabled: true,
            endpoint: format!("http://{addr}/"),
            url_header_name: "x-flow-target".to_string(),
            no_redirect_header_name: "x-flow-noredir".to_string(),
        };
        let hdrs = vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Cookie".to_string(), "csrf=12345".to_string()),
            ("Origin".to_string(), "https://app.example".to_string()),
        ];
        let payload = br#"{"captcha":"42"}"#;
        let resp = forward_request(
            &cfg,
            "POST",
            "https://api.example/verify",
            &hdrs,
            Some(payload),
            false,
        )
        .unwrap();

        let captured = server.join().unwrap();
        assert!(captured.contains("POST / HTTP/1.1"));
        assert!(captured.to_ascii_lowercase().contains("x-flow-target:"));
        assert!(captured.to_ascii_lowercase().contains("x-flow-noredir: 1"));
        assert!(captured.to_ascii_lowercase().contains("cookie: csrf=12345"));
        assert!(captured.to_ascii_lowercase().contains("content-type: application/json"));
        assert!(captured.contains(r#"{"captcha":"42"}"#));

        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, br#"{"ok":true}"#);
        assert_eq!(resp.set_cookies.len(), 1);
        assert!(resp.headers.contains("Access-Control-Allow-Origin: https://app.example"));
    }
}
