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
    fn the_policy_allows_local_content_only() {
        let policy = content_security_policy();
        assert!(policy.contains("default-src knot: data: blob: 'unsafe-inline'"));
        assert!(!policy.contains("http"));
        assert!(policy.contains("form-action 'none'"));
    }
}
