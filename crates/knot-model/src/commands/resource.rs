//! The resources a command acts on.

use knot_protocol::{CommandResource, CommandResourceKind, TreeResource, TreeResourceKind};

use crate::resource::ResourceUri;

/// The resources a command acts on, those of its tree rows or its document.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommandResources {
    /// The resource of a lone row or document. None for several rows, even
    /// when only one has a resource, so a command that knows one resource
    /// does not act on part of them.
    pub lone: Option<CommandResource>,
    /// Every resource, in display order.
    pub all: Vec<CommandResource>,
}

impl CommandResources {
    /// The resources of `rows`, some of which may have none, in a window of
    /// `roots`.
    pub fn of_rows(rows: &[Option<TreeResource>], roots: &[ResourceUri]) -> Self {
        let all: Vec<_> = rows
            .iter()
            .flatten()
            .filter_map(|resource| command_resource(&resource.uri, resource.kind, roots))
            .collect();
        Self {
            lone: all.first().filter(|_| rows.len() == 1).cloned(),
            all,
        }
    }

    /// The kind every resource has; None when they differ or there are none.
    pub fn kind(&self) -> Option<CommandResourceKind> {
        let (first, rest) = self.all.split_first()?;
        rest.iter()
            .all(|resource| resource.kind == first.kind)
            .then_some(first.kind)
    }
}

/// The resource a command acts on for `uri`, a file or a folder: a folder
/// that is one of `roots` is a root. None when `uri` is not a resource URI.
fn command_resource(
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

    fn rows(rows: &[Option<(&str, TreeResourceKind)>]) -> CommandResources {
        let rows: Vec<_> = rows
            .iter()
            .map(|row| {
                row.map(|(uri, kind)| TreeResource {
                    uri: uri.to_owned(),
                    kind,
                })
            })
            .collect();
        CommandResources::of_rows(&rows, &[ResourceUri::parse("file:///work").unwrap()])
    }

    #[test]
    fn only_a_lone_row_has_a_lone_resource() {
        let file = Some(("file:///work/a", TreeResourceKind::File));
        let other = Some(("file:///work/b", TreeResourceKind::File));
        let one = rows(&[file]);
        assert_eq!(one.lone.as_ref(), one.all.first());
        assert_eq!(one.all.len(), 1);

        let two = rows(&[file, other]);
        assert_eq!(two.lone, None);
        let uris: Vec<_> = two.all.iter().map(|resource| &resource.uri).collect();
        assert_eq!(uris, ["file:///work/a", "file:///work/b"]);

        let partial = rows(&[file, None]);
        assert_eq!(partial.lone, None);
        assert_eq!(partial.all.len(), 1);
        assert_eq!(rows(&[None]), CommandResources::default());
    }

    #[test]
    fn resources_have_a_kind_when_all_share_it() {
        let file = Some(("file:///work/a", TreeResourceKind::File));
        let folder = Some(("file:///work/src", TreeResourceKind::Folder));
        let root = Some(("file:///work", TreeResourceKind::Folder));
        for (resources, expected) in [
            (&[][..], None),
            (&[file, file], Some(CommandResourceKind::File)),
            (&[folder, folder], Some(CommandResourceKind::Folder)),
            (&[file, folder], None),
            (&[folder, root], None),
        ] {
            assert_eq!(rows(resources).kind(), expected);
        }
    }
}
