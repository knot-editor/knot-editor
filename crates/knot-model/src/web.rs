//! Policy for the pages of extension web views: the address a page is served
//! at, the content security policy it runs under, and what a navigation is.

use crate::filesystem::FileSystemProviderRegistry;
use crate::resource::ResourceUri;
use crate::theme::{Appearance, Theme};

/// The custom scheme a page and its resources are served over.
pub const SCHEME: &str = "knot";

/// The script that gives a page the theme: each color key as the CSS
/// variable `--knot-<key>` (dots become dashes) on the root element, and the
/// page's `color-scheme`, as inline style of the root element. WebView2 runs
/// start-of-document scripts before the root element exists, so the script
/// then waits for it.
pub fn theme_script(theme: &Theme) -> String {
    let mut script = String::from("(() => {\n  const apply = (style) => {\n");
    for (key, color) in theme.colors() {
        let name = key.replace('.', "-");
        script.push_str(&format!(
            "  style.setProperty(\"--knot-{name}\", \"#{:02x}{:02x}{:02x}{:02x}\");\n",
            color.red, color.green, color.blue, color.alpha
        ));
    }
    let scheme = match theme.appearance {
        Appearance::Dark => "dark",
        Appearance::Light => "light",
    };
    script.push_str(&format!("  style.colorScheme = \"{scheme}\";\n  }};\n"));
    script.push_str(
        r#"  if (document.documentElement) {
    apply(document.documentElement.style);
  } else {
    new MutationObserver((_, observer) => {
      if (document.documentElement) {
        observer.disconnect();
        apply(document.documentElement.style);
      }
    }).observe(document, { childList: true });
  }
})();"#,
    );
    script
}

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
/// can only tighten it. A page loads its own resources (`knot:`, or the page
/// host where the scheme is served over `http:`), `data:`, and `blob:`, and
/// runs inline script and style, and `https:` resources when `remote`; it
/// cannot submit forms or change its base address.
pub const fn content_security_policy(remote: bool) -> &'static str {
    match (cfg!(target_os = "windows"), remote) {
        (false, false) => {
            "default-src knot: data: blob: 'unsafe-inline'; form-action 'none'; base-uri 'none'"
        }
        (false, true) => {
            "default-src knot: data: blob: https: 'unsafe-inline'; form-action 'none'; base-uri 'none'"
        }
        (true, false) => {
            "default-src http://knot.page data: blob: 'unsafe-inline'; form-action 'none'; base-uri 'none'"
        }
        (true, true) => {
            "default-src http://knot.page data: blob: https: 'unsafe-inline'; form-action 'none'; base-uri 'none'"
        }
    }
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

/// The path prefix under which a page's granted resources are served. The rest
/// of the path is one resource URI, percent-encoded.
pub const RESOURCE_PREFIX: &str = "/resource/";

/// The resource URI a request for the URL path `url_path` names; none when the
/// path is not a resource path or holds no resource URI.
pub fn resource_uri(url_path: &str) -> Option<ResourceUri> {
    let encoded = url_path.strip_prefix(RESOURCE_PREFIX)?;
    let decoded = percent_encoding::percent_decode_str(encoded)
        .decode_utf8()
        .ok()?;
    ResourceUri::parse(&decoded).ok()
}

/// Read the resource a request for `url_path` names, when it lies within one
/// of `roots`: its bytes and content type. Anything else is refused with
/// none, as is a resource that cannot be read.
pub async fn read_resource(
    providers: &FileSystemProviderRegistry,
    roots: &[ResourceUri],
    url_path: &str,
) -> Option<(Vec<u8>, &'static str)> {
    let uri = providers.normalize(resource_uri(url_path)?).await.ok()?;
    let mut granted = false;
    for root in roots {
        if let Ok(root) = providers.normalize(root.clone()).await
            && uri.is_within(&root)
        {
            granted = true;
            break;
        }
    }
    if !granted {
        return None;
    }
    let file = providers
        .provider(&uri)
        .ok()?
        .read(uri.clone())
        .await
        .ok()?;
    Some((file.bytes, content_type(uri.as_url().path())))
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
    fn the_theme_script_sets_every_color_and_the_scheme() {
        let dark = theme_script(&Theme::default());
        assert!(dark.contains("style.setProperty(\"--knot-editor-background\", \"#"));
        assert!(dark.contains("style.colorScheme = \"dark\";"));
        assert!(dark.contains("}).observe(document, { childList: true });"));
        assert!(!dark.contains("--knot-editor.background"));
        let light = theme_script(&Theme::defaults(
            Appearance::Light,
            &crate::theme::native_color_definitions(),
        ));
        assert!(light.contains("style.colorScheme = \"light\";"));
        assert_ne!(dark, light);
    }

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

    fn resources() -> FileSystemProviderRegistry {
        use crate::filesystem::MemoryFileSystemProvider;
        let provider = std::sync::Arc::new(
            MemoryFileSystemProvider::new(ResourceUri::parse("mem://f/").unwrap()).unwrap(),
        );
        for directory in ["mem://f/in", "mem://f/out"] {
            provider
                .seed_directory(ResourceUri::parse(directory).unwrap())
                .unwrap();
        }
        for file in ["mem://f/in/a.png", "mem://f/out/b.png", "mem://f/in2.png"] {
            provider
                .seed_file(ResourceUri::parse(file).unwrap(), b"x")
                .unwrap();
        }
        let mut providers = FileSystemProviderRegistry::default();
        providers.register("mem", provider).unwrap();
        providers
    }

    fn resource_path(uri: &str) -> String {
        let encoded =
            percent_encoding::utf8_percent_encode(uri, percent_encoding::NON_ALPHANUMERIC);
        format!("{RESOURCE_PREFIX}{encoded}")
    }

    #[test]
    fn resources_are_read_within_the_roots_only() {
        let providers = resources();
        let roots = [ResourceUri::parse("mem://f/in").unwrap()];
        let read =
            |uri: &str| pollster::block_on(read_resource(&providers, &roots, &resource_path(uri)));
        assert_eq!(read("mem://f/in/a.png"), Some((b"x".to_vec(), "image/png")));
        for uri in [
            "mem://f/out/b.png",
            "mem://f/in2.png",
            "mem://f/in/../out/b.png",
            "mem://f/in/missing.png",
            "mem://f/in",
            "other://f/in/a.png",
        ] {
            assert_eq!(read(uri), None, "{uri}");
        }
        assert_eq!(
            pollster::block_on(read_resource(
                &providers,
                &[],
                &resource_path("mem://f/in/a.png")
            )),
            None
        );
    }

    #[test]
    fn resource_paths_hold_one_resource_uri() {
        assert!(resource_uri(&resource_path("mem://f/in/a.png")).is_some());
        for path in [
            "/",
            "/resource/",
            "/resource/not%20a%20uri",
            "/resource/%ff",
            "/assets/x",
        ] {
            assert_eq!(resource_uri(path), None, "{path}");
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
        let own = if cfg!(target_os = "windows") {
            "http://knot.page"
        } else {
            "knot:"
        };
        let policy = content_security_policy(false);
        assert!(policy.contains(&format!("default-src {own} data: blob: 'unsafe-inline'")));
        assert!(!policy.contains("https:"));
        assert!(policy.contains("form-action 'none'"));
    }

    #[test]
    fn a_remote_page_also_loads_https() {
        let policy = content_security_policy(true);
        assert!(policy.contains("blob: https: 'unsafe-inline'"));
        assert!(!policy.contains(" http: "));
        assert!(policy.contains("form-action 'none'"));
    }
}
