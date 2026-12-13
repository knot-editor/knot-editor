//! Policy for the pages of extension web views: the address a page is served
//! at, the content security policy it runs under, and what a navigation is.

/// The custom scheme a page and its resources are served over.
pub const SCHEME: &str = "knot";

/// The address of a page's own document. Windows engines serve custom
/// schemes as `http://<scheme>.<host>`.
pub const fn page_url() -> &'static str {
    if cfg!(target_os = "windows") {
        "http://knot.page/"
    } else {
        "knot://page/"
    }
}

/// The content security policy header of a page. A page's own `<meta>` policy
/// can only tighten it. A page loads `knot:`, `data:`, and `blob:` resources
/// and runs inline script and style; it cannot submit forms or change its
/// base address.
pub const fn content_security_policy() -> &'static str {
    "default-src knot: data: blob: 'unsafe-inline'; form-action 'none'; base-uri 'none'"
}

/// The path prefix under which a page's package assets are served.
pub const ASSETS_PREFIX: &str = "/assets/";

/// The path inside a package's `assets/` folder that a request for the URL
/// path `url_path` names; none when the path is not an asset path or could
/// leave the folder.
pub fn asset_path(url_path: &str) -> Option<String> {
    let encoded = url_path.strip_prefix(ASSETS_PREFIX)?;
    let decoded = percent_encoding::percent_decode_str(encoded)
        .decode_utf8()
        .ok()?;
    let sound = decoded
        .split('/')
        .all(|segment| !matches!(segment, "" | "." | "..") && !segment.contains(['\\', ':', '\0']));
    sound.then(|| decoded.into_owned())
}

/// The content type an asset is served with, from its file name.
pub fn content_type(path: &str) -> &'static str {
    let extension = path.rsplit_once('.').map_or("", |(_, extension)| extension);
    match extension.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "txt" | "md" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// What a navigation of a page asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Navigation {
    /// Loading the page's own document.
    Page,
    /// Leaving the page for `url`; the page stays and the package hears of it.
    Link,
}

/// Classify a navigation to `url`.
pub fn navigation(url: &str) -> Navigation {
    let own = page_url();
    let rest = url.strip_prefix(own).unwrap_or(url);
    let is_own = url.len() >= own.len()
        && url.starts_with(own)
        && (rest.is_empty() || rest.starts_with(['#', '?']));
    if is_own {
        Navigation::Page
    } else {
        Navigation::Link
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_own_document_is_not_a_link() {
        let own = page_url();
        assert_eq!(navigation(own), Navigation::Page);
        assert_eq!(navigation(&format!("{own}#top")), Navigation::Page);
        assert_eq!(navigation(&format!("{own}?x=1")), Navigation::Page);
    }

    #[test]
    fn everything_else_is_a_link() {
        let own = page_url();
        for url in [
            "https://example.com/",
            "mailto:a@b.c",
            "about:blank",
            "javascript:alert(1)",
            &format!("{own}other"),
            &format!("{own}.evil/"),
        ] {
            assert_eq!(navigation(url), Navigation::Link, "{url}");
        }
    }

    #[test]
    fn asset_paths_stay_inside_the_folder() {
        assert_eq!(asset_path("/assets/app.js").as_deref(), Some("app.js"));
        assert_eq!(
            asset_path("/assets/img/a%20b.png").as_deref(),
            Some("img/a b.png")
        );
        for path in [
            "/",
            "/assets/",
            "/other.js",
            "/assets/../knot.jsonc",
            "/assets/a/../../x",
            "/assets/%2e%2e/x",
            "/assets/a//b",
            "/assets/./a",
            "/assets/a\\b",
            "/assets/C:/x",
            "/assets/%00",
            "/assets/%ff",
        ] {
            assert_eq!(asset_path(path), None, "{path}");
        }
    }

    #[test]
    fn assets_are_typed_by_extension() {
        assert_eq!(content_type("a/b.PNG"), "image/png");
        assert_eq!(content_type("m.mjs"), "text/javascript; charset=utf-8");
        assert_eq!(content_type("noext"), "application/octet-stream");
    }

    #[test]
    fn the_policy_allows_local_content_only() {
        let policy = content_security_policy();
        assert!(policy.contains("default-src knot: data: blob: 'unsafe-inline'"));
        assert!(!policy.contains("http"));
        assert!(policy.contains("form-action 'none'"));
    }
}
