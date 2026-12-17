//! The resource a command acts on.

use knot_protocol::{CommandResource, CommandResourceKind, TreeResourceKind};

use crate::resource::ResourceUri;

/// The resource a command acts on for `uri`, a file or a folder: a folder
/// that is one of `roots` is a root. None when `uri` is not a resource URI.
pub fn command_resource(
    uri: &str,
    kind: TreeResourceKind,
    roots: &[ResourceUri],
) -> Option<CommandResource> {
    let parsed = ResourceUri::parse(uri).ok()?;
    let kind = match kind {
        TreeResourceKind::File => CommandResourceKind::File,
        TreeResourceKind::Folder
            if roots
                .iter()
                .any(|root| parsed.is_within(root) && root.is_within(&parsed)) =>
        {
            CommandResourceKind::Root
        }
        TreeResourceKind::Folder => CommandResourceKind::Folder,
    };
    Some(CommandResource {
        uri: uri.to_owned(),
        kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(uri: &str, kind: TreeResourceKind, roots: &[&str]) -> Option<CommandResourceKind> {
        let roots: Vec<_> = roots
            .iter()
            .map(|root| ResourceUri::parse(root).unwrap())
            .collect();
        command_resource(uri, kind, &roots).map(|resource| resource.kind)
    }

    #[test]
    fn a_folder_that_is_a_root_is_a_root() {
        use CommandResourceKind::*;
        let roots = ["file:///work/a", "file:///work/b/"];
        assert_eq!(
            kind("file:///work/a", TreeResourceKind::Folder, &roots),
            Some(Root)
        );
        assert_eq!(
            kind("file:///work/b", TreeResourceKind::Folder, &roots),
            Some(Root)
        );
        assert_eq!(
            kind("file:///work/a/src", TreeResourceKind::Folder, &roots),
            Some(Folder)
        );
        assert_eq!(
            kind("file:///work", TreeResourceKind::Folder, &roots),
            Some(Folder)
        );
        assert_eq!(
            kind("file:///work/a", TreeResourceKind::File, &roots),
            Some(File)
        );
        assert_eq!(kind("not a uri", TreeResourceKind::File, &roots), None);
    }
}
