use crate::core::models::WebFontRule;

pub const BUNDLED_FONTS: &[(&str, &str)] = &[
    ("Vazirmatn", "Vazirmatn.woff2"),
    ("Sahel", "Sahel.woff2"),
    ("Samim", "Samim.woff2"),
    ("Estedad", "Estedad.woff2"),
];

const PERSIAN_RANGE: &str =
    "U+0600-06FF,U+0750-077F,U+08A0-08FF,U+FB50-FDFF,U+FE70-FEFF,U+200C-200D";

const ICON_PROTECT: &str = concat!(
    r#".fa,.fas,.far,.fal,.fab,.fad,[class*="fa-"]{font-family:"Font Awesome 6 Free","Font Awesome 6 Brands","Font Awesome 5 Free","Font Awesome 5 Brands",FontAwesome!important}"#,
    r#".material-icons,.material-icons-outlined,.material-icons-round,.material-icons-sharp,.material-icons-two-tone{font-family:'Material Icons'!important}"#,
    r#".material-symbols-outlined,.material-symbols-rounded,.material-symbols-sharp{font-family:'Material Symbols Outlined'!important}"#,
    r#".glyphicon{font-family:'Glyphicons Halflings'!important}"#,
);

const CODE_PROTECT: &str =
    r#"pre,pre *,code,code *,kbd,samp,tt{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,"Courier New",monospace!important}"#;

const SVG_PROTECT: &str = "svg,svg *{font-family:revert!important}";

pub fn normalize_host(host: &str) -> String {
    let lower = host.trim().to_ascii_lowercase();
    lower.strip_prefix("www.").unwrap_or(&lower).to_string()
}

fn is_none(font: &str) -> bool {
    let t = font.trim();
    t.is_empty() || t.eq_ignore_ascii_case("off")
}

/// Resolves the effective font family for a hostname (per-site rule wins over global default).
pub fn resolve_font(
    host: &str,
    enabled: bool,
    default_font: &str,
    per_site: &[WebFontRule],
) -> Option<String> {
    let h = normalize_host(host);
    for rule in per_site {
        if normalize_host(&rule.host) == h {
            return if is_none(&rule.font) {
                None
            } else {
                Some(rule.font.clone())
            };
        }
    }
    if enabled && !default_font.trim().is_empty() {
        Some(default_font.trim().to_string())
    } else {
        None
    }
}

pub fn font_faces() -> String {
    let mut sb = String::new();
    for (name, file) in BUNDLED_FONTS {
        sb.push_str(&format!(
            "@font-face{{font-family:'{name}';src:url('https://fontara.local/{file}') format('woff2');font-display:swap;unicode-range:{PERSIAN_RANGE};}}"
        ));
    }
    sb
}

pub fn build_css(font_family: Option<&str>) -> String {
    let Some(family) = font_family.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    format!(
        "{}*{{font-family:'{family}',sans-serif!important}}{ICON_PROTECT}{CODE_PROTECT}{SVG_PROTECT}",
        font_faces()
    )
}

/// JS snippet that installs or updates the injected web-font <style> tag in a document.
pub fn apply_css_script(css: &str) -> String {
    let escaped = serde_json::to_string(css).unwrap_or_else(|_| r#""""#.to_string());
    format!(
        "(function(){{var id='__rn_webfont_style';var el=document.getElementById(id);         var css={escaped};if(!css){{if(el)el.remove();return;}}         if(!el){{el=document.createElement('style');el.id=id;(document.head||document.documentElement).appendChild(el);}}         el.textContent=css;}})();"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_per_site_over_default() {
        let rules = vec![
            WebFontRule {
                host: "www.digikala.com".into(),
                font: "Sahel".into(),
            },
            WebFontRule {
                host: "github.com".into(),
                font: "Off".into(),
            },
        ];
        assert_eq!(
            resolve_font("digikala.com", true, "Vazirmatn", &rules),
            Some("Sahel".to_string())
        );
        assert_eq!(resolve_font("github.com", true, "Vazirmatn", &rules), None);
        assert_eq!(
            resolve_font("example.com", true, "Vazirmatn", &rules),
            Some("Vazirmatn".to_string())
        );
        assert_eq!(resolve_font("example.com", false, "Vazirmatn", &rules), None);
    }

    #[test]
    fn css_contains_fontara_and_protections() {
        let css = build_css(Some("Vazirmatn"));
        assert!(css.contains("https://fontara.local/Vazirmatn.woff2"));
        assert!(css.contains("unicode-range:U+0600-06FF"));
        assert!(css.contains("Font Awesome 6 Free"));
        assert!(css.contains("ui-monospace"));
        assert!(css.contains("svg,svg *"));
    }
}
