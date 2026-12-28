use crate::core::models::{
    IpProxyType, ProxyMode, ProxySettings, DEFAULT_HTTP_FLOW_NO_REDIRECT_HEADER,
    DEFAULT_HTTP_FLOW_URL_HEADER,
};
use base64::Engine;

/// Builds the Chromium `--proxy-server` switch for WebView2 from ProxySettings.
/// Returns empty string when IP proxy is disabled or invalid.
pub fn build_proxy_argument(p: &ProxySettings) -> String {
    if p.resolved_mode() != ProxyMode::IpProxy || !p.enabled {
        return String::new();
    }
    let host = p.host.trim();
    if host.is_empty() || p.port == 0 {
        return String::new();
    }
    let scheme = IpProxyType::from_str_lossy(&p.r#type).as_str();
    format!("--proxy-server={scheme}://{host}:{}", p.port)
}

/// Runtime configuration for HttpFlowProxy (URL-forwarding proxy mode).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpFlowProxyConfig {
    pub enabled: bool,
    pub endpoint: String,
    pub url_header_name: String,
    pub no_redirect_header_name: String,
}

impl Default for HttpFlowProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            endpoint: String::new(),
            url_header_name: DEFAULT_HTTP_FLOW_URL_HEADER.to_string(),
            no_redirect_header_name: DEFAULT_HTTP_FLOW_NO_REDIRECT_HEADER.to_string(),
        }
    }
}

impl HttpFlowProxyConfig {
    pub fn from_settings(p: &ProxySettings) -> Self {
        let endpoint = p.url.trim().to_string();
        let enabled = p.resolved_mode() == ProxyMode::HttpFlowProxy && !endpoint.is_empty();
        Self {
            enabled,
            endpoint,
            url_header_name: p.effective_url_header_name(),
            no_redirect_header_name: p.effective_no_redirect_header_name(),
        }
    }

    pub fn encode_target_url(target_url: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(target_url.as_bytes())
    }

    /// Converts the HTTP(S) proxy endpoint into a ws:// or wss:// origin for the WebSocket shim.
    pub fn ws_endpoint(&self) -> String {
        let e = self.endpoint.trim();
        let lower = e.to_ascii_lowercase();
        let converted = if lower.starts_with("https://") {
            format!("wss://{}", &e[8..])
        } else if lower.starts_with("http://") {
            format!("ws://{}", &e[7..])
        } else {
            e.to_string()
        };
        format!("{}/", converted.trim_end_matches('/'))
    }

    /// JS injected into every document while HttpFlowProxy is active so page WebSockets route through
    /// the proxy endpoint with the percent-encoded target URL in the query string.
    pub fn websocket_shim_script(&self) -> String {
        let ws = self.ws_endpoint();
        let ws_json = serde_json::to_string(&ws).unwrap_or_else(|_| r#""""#.to_string());
        format!(
            "(function(){{var P={ws_json};var N=window.WebSocket;if(!N)return;function W(u,p){{try{{var a=new URL(u,location.href).href;var w=P+'?'+encodeURIComponent(a);return arguments.length>1?new N(w,p):new N(w);}}catch(e){{return arguments.length>1?new N(u,p):new N(u);}}}}W.prototype=N.prototype;W.CONNECTING=N.CONNECTING;W.OPEN=N.OPEN;W.CLOSING=N.CLOSING;W.CLOSED=N.CLOSED;try{{window.WebSocket=W;}}catch(e){{}}}})();"
        )
    }
}

/// Builds permissive CORS headers for HttpFlowProxy responses / preflights.
pub fn build_cors_headers(
    origin: Option<&str>,
    req_method: Option<&str>,
    req_headers: Option<&str>,
) -> String {
    let allow_origin = origin
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("*");
    let mut lines = vec![format!("Access-Control-Allow-Origin: {allow_origin}")];
    if allow_origin != "*" {
        lines.push("Access-Control-Allow-Credentials: true".to_string());
        lines.push("Vary: Origin".to_string());
    }
    if let Some(m) = req_method.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(format!("Access-Control-Allow-Methods: {m}, GET, POST, PUT, DELETE, PATCH, OPTIONS"));
    }
    if let Some(h) = req_headers.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(format!("Access-Control-Allow-Headers: {h}"));
    }
    lines.push("Access-Control-Max-Age: 86400".to_string());
    lines.join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_proxy_builds_empty() {
        let p = ProxySettings::default();
        assert_eq!(build_proxy_argument(&p), "");
    }

    #[test]
    fn ip_proxy_builds_switch() {
        let mut p = ProxySettings::default();
        p.set_mode(ProxyMode::IpProxy);
        p.r#type = "socks5".to_string();
        p.host = "127.0.0.1".to_string();
        p.port = 1080;
        assert_eq!(build_proxy_argument(&p), "--proxy-server=socks5://127.0.0.1:1080");
    }

    #[test]
    fn http_flow_proxy_config_uses_custom_headers() {
        let mut p = ProxySettings::default();
        p.set_mode(ProxyMode::HttpFlowProxy);
        p.url = "https://proxy.example.com".to_string();
        p.url_header_name = "x-custom-target".to_string();
        p.no_redirect_header_name = "x-custom-noredir".to_string();

        let cfg = HttpFlowProxyConfig::from_settings(&p);
        assert!(cfg.enabled);
        assert_eq!(cfg.url_header_name, "x-custom-target");
        assert_eq!(cfg.no_redirect_header_name, "x-custom-noredir");
        assert_eq!(cfg.ws_endpoint(), "wss://proxy.example.com/");
        assert!(cfg.websocket_shim_script().contains("wss://proxy.example.com/"));
    }

    #[test]
    fn http_flow_proxy_defaults_header_names() {
        let mut p = ProxySettings::default();
        p.set_mode(ProxyMode::HttpFlowProxy);
        p.url = "http://localhost:8080/".to_string();
        p.url_header_name = "   ".to_string();
        p.no_redirect_header_name = "".to_string();

        let cfg = HttpFlowProxyConfig::from_settings(&p);
        assert_eq!(cfg.url_header_name, "httpflow-proxy");
        assert_eq!(cfg.no_redirect_header_name, "httpflow-no-redirect");
        assert_eq!(cfg.ws_endpoint(), "ws://localhost:8080/");
    }
}
