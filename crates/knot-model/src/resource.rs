//! Normalized resource URIs, the identity generic resource state uses.

use std::{fmt, str::FromStr};

use knot_protocol::{
    arguments::{ArgumentValue, NamedTypes, ValueReader},
    declarations::DecodeError,
};
use url::Url;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResourceUriError {
    input: String,
    reason: String,
}

impl fmt::Display for ResourceUriError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "invalid resource URI {:?}: {}",
            self.input, self.reason
        )
    }
}

impl std::error::Error for ResourceUriError {}

/// A parsed absolute resource identity.
///
/// Scheme-specific validity and canonicalization belong to filesystem
/// providers. This type preserves the generic URI boundary and provides
/// segment-aware containment for already-normalized identities.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ResourceUri(Url);

impl ResourceUri {
    pub fn parse(input: &str) -> Result<Self, ResourceUriError> {
        let url = Url::parse(input).map_err(|error| ResourceUriError {
            input: input.to_owned(),
            reason: error.to_string(),
        })?;
        if url.cannot_be_a_base() {
            return Err(ResourceUriError {
                input: input.to_owned(),
                reason: "resource URI must be hierarchical".into(),
            });
        }
        Ok(Self(url))
    }

    pub fn scheme(&self) -> &str {
        self.0.scheme()
    }

    pub fn as_url(&self) -> &Url {
        &self.0
    }

    pub fn is_within(&self, root: &Self) -> bool {
        self.same_authority(root) && path_segments(root).is_prefix_of(&path_segments(self))
    }

    /// This URI with its `from` prefix replaced by `to`, or `None` when it is
    /// not at or under `from`.
    pub fn rebase(&self, from: &Self, to: &Self) -> Option<Self> {
        if !self.is_within(from) {
            return None;
        }
        let suffix = &self.0.path()[from.0.path().trim_end_matches('/').len()..];
        let mut url = to.0.clone();
        url.set_path(&format!("{}{suffix}", to.0.path().trim_end_matches('/')));
        Some(Self(url))
    }

    /// The containing directory, or `None` at the root.
    pub fn parent(&self) -> Option<Self> {
        let path = self.0.path().trim_end_matches('/');
        let end = path.rfind('/')?;
        let mut url = self.0.clone();
        url.set_query(None);
        url.set_fragment(None);
        url.set_path(if end == 0 { "/" } else { &path[..end] });
        Some(Self(url))
    }

    pub fn from_url(url: Url) -> Self {
        Self(url)
    }

    /// The path of the resource as a person reads it: the platform path of a
    /// local file, the decoded URI path otherwise.
    pub fn display_path(&self) -> String {
        if self.0.scheme() == "file"
            && let Ok(path) = self.0.to_file_path()
        {
            return path.display().to_string();
        }
        decode(self.0.path())
    }

    /// The decoded URI path, `/` separated on every platform: the path
    /// settings scopes match.
    pub fn decoded_path(&self) -> String {
        decode(self.0.path())
    }

    /// The decoded name of the last path segment, empty at a root.
    pub fn file_name(&self) -> String {
        decode(
            self.0
                .path()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(""),
        )
    }

    /// The decoded path below the first of `roots` that contains the
    /// resource, "." for the root itself, or the full path when none does.
    pub fn relative_path<'a>(&self, roots: impl IntoIterator<Item = &'a Self>) -> String {
        let Some(root) = roots.into_iter().find(|root| self.is_within(root)) else {
            return self.display_path();
        };
        let base = root.0.path().trim_end_matches('/').len();
        let rest = self.0.path()[base..].trim_matches('/');
        if rest.is_empty() {
            ".".to_owned()
        } else {
            decode(rest)
        }
    }

    fn same_authority(&self, other: &Self) -> bool {
        self.0.scheme() == other.0.scheme()
            && self.0.username() == other.0.username()
            && self.0.password() == other.0.password()
            && self.0.host_str() == other.0.host_str()
            && self.0.port() == other.0.port()
    }
}

impl ArgumentValue for ResourceUri {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        Self::parse(&String::decode(reader)?)
            .map_err(|_| DecodeError::invalid("must be a resource URI"))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        String::typescript(types)
    }
}

impl fmt::Display for ResourceUri {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromStr for ResourceUri {
    type Err = ResourceUriError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        Self::parse(input)
    }
}

fn decode(text: &str) -> String {
    percent_encoding::percent_decode_str(text)
        .decode_utf8_lossy()
        .into_owned()
}

fn path_segments(uri: &ResourceUri) -> UriPathSegments<'_> {
    UriPathSegments {
        segments: uri
            .0
            .path_segments()
            .expect("ResourceUri rejects non-hierarchical URIs")
            .filter(|segment| !segment.is_empty())
            .collect(),
    }
}

struct UriPathSegments<'a> {
    segments: Vec<&'a str>,
}

impl UriPathSegments<'_> {
    fn is_prefix_of(&self, target: &Self) -> bool {
        target.segments.starts_with(&self.segments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parent_is_the_containing_directory() {
        let file = ResourceUri::parse("mem://workspace/src/main.rs").unwrap();
        let parent = file.parent().unwrap();
        assert_eq!(parent, ResourceUri::parse("mem://workspace/src").unwrap());
        assert!(file.is_within(&parent));
        assert_eq!(
            ResourceUri::parse("file:///a.txt").unwrap().parent(),
            Some(ResourceUri::parse("file:///").unwrap())
        );
    }

    #[test]
    fn paths_and_names_are_decoded_and_relative_to_the_containing_root() {
        let uri = |text: &str| ResourceUri::parse(text).unwrap();
        let file = uri("file:///work/my%20app/src/a%20b.rs");
        let expected = if cfg!(windows) {
            r"C:\work\my app\src\a b.rs"
        } else {
            "/work/my app/src/a b.rs"
        };
        let local = if cfg!(windows) {
            uri("file:///C:/work/my%20app/src/a%20b.rs")
        } else {
            file.clone()
        };
        assert_eq!(local.display_path(), expected);
        assert_eq!(
            uri("mem://w/my%20app/a%20b.rs").display_path(),
            "/my app/a b.rs"
        );
        assert_eq!(file.file_name(), "a b.rs");
        let outer = uri("file:///work");
        let inner = uri("file:///work/my%20app/");
        assert_eq!(file.relative_path([&inner, &outer]), "src/a b.rs");
        assert_eq!(inner.relative_path([&inner]), ".");
        assert_eq!(
            file.relative_path([&uri("file:///other")]),
            file.display_path()
        );
        assert_eq!(uri("file:///").file_name(), "");
    }

    #[test]
    fn rebase_replaces_the_prefix_at_a_segment_boundary() {
        let from = ResourceUri::parse("mem://w/a").unwrap();
        let to = ResourceUri::parse("mem://w/x/b").unwrap();
        let rebased = |text: &str| ResourceUri::parse(text).unwrap().rebase(&from, &to);
        assert_eq!(rebased("mem://w/a"), Some(to.clone()));
        assert_eq!(
            rebased("mem://w/a/c/d.txt"),
            Some(ResourceUri::parse("mem://w/x/b/c/d.txt").unwrap())
        );
        assert_eq!(rebased("mem://w/ab/c.txt"), None);
    }

    #[test]
    fn requires_an_absolute_hierarchical_uri() {
        assert!(ResourceUri::parse("relative/path").is_err());
        assert!(ResourceUri::parse("mailto:user@example.com").is_err());
        assert_eq!(
            ResourceUri::parse("MEM://workspace/a/../b")
                .unwrap()
                .to_string(),
            "mem://workspace/b"
        );
    }

    #[test]
    fn containment_compares_authority_and_complete_segments() {
        let root = ResourceUri::parse("mem://workspace/project/").unwrap();
        assert!(
            ResourceUri::parse("mem://workspace/project")
                .unwrap()
                .is_within(&root)
        );
        assert!(
            ResourceUri::parse("mem://workspace/project/src/lib.rs")
                .unwrap()
                .is_within(&root)
        );
        assert!(
            !ResourceUri::parse("mem://workspace/projectile/file")
                .unwrap()
                .is_within(&root)
        );
        assert!(
            !ResourceUri::parse("mem://other/project/file")
                .unwrap()
                .is_within(&root)
        );
    }
}
