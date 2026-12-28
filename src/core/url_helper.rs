use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedNav {
    pub url: String,
    pub http_fallback: Option<String>,
}

/// Resolves address-bar text into a navigable URL (defaulting bare hosts to `https://` with a
/// one-shot `http://` fallback) and handles `Ctrl+Enter` expansion (`foo` -> `https://www.foo.com/`).
pub fn resolve_input(input: &str, search_template: &str, ctrl_enter: bool) -> ResolvedNav {
    let text = input.trim();
    if text.is_empty() {
        return ResolvedNav {
            url: "about:blank".to_string(),
            http_fallback: None,
        };
    }

    // Already has a known scheme? Respect it with no automatic fallback.
    if let Ok(abs) = Url::parse(text) {
        let scheme = abs.scheme();
        if matches!(scheme, "http" | "https" | "about" | "file" | "ftp") {
            let url = if scheme == "about" {
                text.to_string()
            } else {
                abs.to_string()
            };
            return ResolvedNav {
                url,
                http_fallback: None,
            };
        }
    }

    // Ctrl+Enter expansion for bare words or domains (no whitespace, no scheme).
    if ctrl_enter && !text.chars().any(|c| c.is_whitespace()) {
        let candidate = if !text.contains('.') {
            format!("www.{text}.com")
        } else {
            text.to_string()
        };
        if is_host_like(&candidate) {
            if let Ok(https_u) = Url::parse(&format!("https://{candidate}")) {
                let http_fb = Url::parse(&format!("http://{candidate}"))
                    .ok()
                    .map(|u| u.to_string());
                return ResolvedNav {
                    url: https_u.to_string(),
                    http_fallback: http_fb,
                };
            }
        }
    }

    // Bare host: no spaces, starts with localhost or contains '.', and matches host-like pattern.
    let lower = text.to_ascii_lowercase();
    let looks_host = !text.contains(' ')
        && (lower.starts_with("localhost") || text.contains('.'))
        && is_host_like(text);

    if looks_host {
        if let Ok(https_u) = Url::parse(&format!("https://{text}")) {
            let http_fb = Url::parse(&format!("http://{text}"))
                .ok()
                .map(|u| u.to_string());
            return ResolvedNav {
                url: https_u.to_string(),
                http_fallback: http_fb,
            };
        }
    }

    let q = percent_encode_query(text);
    let url = if search_template.contains("{0}") {
        search_template.replace("{0}", &q)
    } else {
        format!("https://www.google.com/search?q={q}")
    };
    ResolvedNav {
        url,
        http_fallback: None,
    }
}

/// Turns address-bar text into a navigable URL, or a search URL when it is not URL-like.
pub fn to_navigation_uri(input: &str, search_template: &str) -> String {
    resolve_input(input, search_template, false).url
}

fn is_host_like(text: &str) -> bool {
    let host_port = text.split(&['/', '?', '#'][..]).next().unwrap_or("");
    if host_port.is_empty() {
        return false;
    }
    let (host, port_opt) = match host_port.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h, Some(p)),
        _ => (host_port, None),
    };
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    if let Some(p) = port_opt {
        if p.parse::<u16>().is_err() {
            return false;
        }
    }
    !host.chars().any(|c| c.is_whitespace())
}

pub fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn extract_host(raw_url: &str) -> String {
    Url::parse(raw_url)
        .ok()
        .and_then(|u| u.host_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOGLE: &str = "https://www.google.com/search?q={0}";

    #[test]
    fn empty_returns_about_blank() {
        let r = resolve_input("   ", GOOGLE, false);
        assert_eq!(r.url, "about:blank");
        assert_eq!(r.http_fallback, None);
    }

    #[test]
    fn explicit_schemes_have_no_fallback() {
        let r1 = resolve_input("https://example.com/a?b=1", GOOGLE, false);
        assert_eq!(r1.url, "https://example.com/a?b=1");
        assert_eq!(r1.http_fallback, None);

        let r2 = resolve_input("http://example.com/", GOOGLE, true);
        assert_eq!(r2.url, "http://example.com/");
        assert_eq!(r2.http_fallback, None);
    }

    #[test]
    fn bare_host_defaults_to_https_with_http_fallback() {
        let r1 = resolve_input("example.com", GOOGLE, false);
        assert_eq!(r1.url, "https://example.com/");
        assert_eq!(r1.http_fallback.as_deref(), Some("http://example.com/"));

        let r2 = resolve_input("localhost:3000/test", GOOGLE, false);
        assert_eq!(r2.url, "https://localhost:3000/test");
        assert_eq!(
            r2.http_fallback.as_deref(),
            Some("http://localhost:3000/test")
        );
    }

    #[test]
    fn ctrl_enter_expands_bare_word_and_domain_to_https_with_http_fallback() {
        let r1 = resolve_input("google", GOOGLE, true);
        assert_eq!(r1.url, "https://www.google.com/");
        assert_eq!(r1.http_fallback.as_deref(), Some("http://www.google.com/"));

        let r2 = resolve_input("torob.ir", GOOGLE, true);
        assert_eq!(r2.url, "https://torob.ir/");
        assert_eq!(r2.http_fallback.as_deref(), Some("http://torob.ir/"));
    }

    #[test]
    fn search_terms_use_template_without_fallback() {
        let r = resolve_input("rust gpui browser", GOOGLE, false);
        assert_eq!(r.url, "https://www.google.com/search?q=rust%20gpui%20browser");
        assert_eq!(r.http_fallback, None);
    }
}
