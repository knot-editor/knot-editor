//! Resource loading for product entry and Open commands.

use std::sync::Arc;

use crate::{
    filesystem::{
        FileSystemProviderRegistry, ResourceEntry, ResourceError, ResourceKind, ResourceStat,
        ResourceVersion,
    },
    resource::ResourceUri,
};

#[derive(Debug, Eq, PartialEq)]
pub enum OpenResource {
    Missing(ResourceUri),
    File {
        uri: ResourceUri,
        text: String,
        version: ResourceVersion,
    },
    Directory(ResourceUri),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OpenResourceError {
    Provider(ResourceError),
    InvalidUtf8 { uri: ResourceUri },
}

impl std::fmt::Display for OpenResourceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Provider(error) => error.fmt(formatter),
            Self::InvalidUtf8 { uri } => write!(formatter, "resource is not valid UTF-8: {uri}"),
        }
    }
}

impl From<ResourceError> for OpenResourceError {
    fn from(error: ResourceError) -> Self {
        Self::Provider(error)
    }
}

pub async fn load_resource(
    providers: Arc<FileSystemProviderRegistry>,
    uri: ResourceUri,
) -> Result<OpenResource, OpenResourceError> {
    load_resource_kind(providers, uri, None).await
}

/// File-only opens admit missing destinations; directory-only opens require a root.
pub async fn load_resource_kind(
    providers: Arc<FileSystemProviderRegistry>,
    uri: ResourceUri,
    expected: Option<ResourceKind>,
) -> Result<OpenResource, OpenResourceError> {
    load(providers, uri, expected, None)
        .await
        .map(|loaded| loaded.expect("no recorded version to match"))
}

/// Load the file at `uri` like a file-only open, unless its version is still
/// `recorded`: then `None`, without reading it.
pub async fn load_file_if_changed(
    providers: Arc<FileSystemProviderRegistry>,
    uri: ResourceUri,
    recorded: Option<&ResourceVersion>,
) -> Result<Option<OpenResource>, OpenResourceError> {
    load(providers, uri, Some(ResourceKind::File), recorded).await
}

async fn load(
    providers: Arc<FileSystemProviderRegistry>,
    uri: ResourceUri,
    expected: Option<ResourceKind>,
    recorded: Option<&ResourceVersion>,
) -> Result<Option<OpenResource>, OpenResourceError> {
    let uri = providers.normalize(uri).await?;
    let provider = providers.provider(&uri)?;
    let stat = provider.stat(uri.clone()).await?;
    match (expected, &stat) {
        (Some(ResourceKind::Directory), ResourceStat::Missing) => {
            return Err(ResourceError::NotFound { uri }.into());
        }
        (Some(ResourceKind::File), ResourceStat::Directory) => {
            return Err(ResourceError::WrongKind {
                uri,
                expected: ResourceKind::File,
                actual: ResourceKind::Directory,
            }
            .into());
        }
        (Some(ResourceKind::Directory), ResourceStat::File(_)) => {
            return Err(ResourceError::WrongKind {
                uri,
                expected: ResourceKind::Directory,
                actual: ResourceKind::File,
            }
            .into());
        }
        _ => {}
    }
    match stat {
        ResourceStat::Missing => Ok(Some(OpenResource::Missing(uri))),
        ResourceStat::Directory => Ok(Some(OpenResource::Directory(uri))),
        ResourceStat::File(version) if Some(&version) == recorded => Ok(None),
        ResourceStat::File(_) => {
            let file = provider.read(uri.clone()).await?;
            let text = String::from_utf8(file.bytes)
                .map_err(|_| OpenResourceError::InvalidUtf8 { uri: uri.clone() })?;
            crate::perf::document_milestone("file read", uri.as_url().as_str());
            Ok(Some(OpenResource::File {
                uri,
                text,
                version: file.version,
            }))
        }
    }
}

pub async fn enumerate_directory(
    providers: Arc<FileSystemProviderRegistry>,
    uri: ResourceUri,
) -> Result<Vec<ResourceEntry>, ResourceError> {
    let uri = providers.normalize(uri).await?;
    let provider = providers.provider(&uri)?;
    match provider.stat(uri.clone()).await? {
        ResourceStat::Directory => provider.enumerate(uri).await,
        ResourceStat::File(_) => Err(ResourceError::WrongKind {
            uri,
            expected: ResourceKind::Directory,
            actual: ResourceKind::File,
        }),
        ResourceStat::Missing => Err(ResourceError::NotFound { uri }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filesystem::{FileSystemProviderRegistry, MemoryFileSystemProvider};

    fn fixture() -> (Arc<FileSystemProviderRegistry>, ResourceUri) {
        let root = ResourceUri::parse("mem://open/").unwrap();
        let provider = Arc::new(MemoryFileSystemProvider::new(root.clone()).unwrap());
        provider
            .seed_file(
                ResourceUri::parse("mem://open/notes.txt").unwrap(),
                b"hello",
            )
            .unwrap();
        provider
            .seed_file(
                ResourceUri::parse("mem://open/invalid.txt").unwrap(),
                [0xff],
            )
            .unwrap();
        provider
            .seed_directory(ResourceUri::parse("mem://open/src").unwrap())
            .unwrap();
        let mut providers = FileSystemProviderRegistry::default();
        providers.register("mem", provider).unwrap();
        (Arc::new(providers), root)
    }

    #[test]
    fn load_distinguishes_files_missing_destinations_and_directories() {
        let (providers, root) = fixture();
        assert_eq!(
            pollster::block_on(load_resource(
                providers.clone(),
                ResourceUri::parse("mem://open/notes.txt").unwrap(),
            ))
            .unwrap(),
            OpenResource::File {
                uri: ResourceUri::parse("mem://open/notes.txt").unwrap(),
                text: "hello".into(),
                version: match pollster::block_on(
                    providers
                        .provider(&ResourceUri::parse("mem://open/notes.txt").unwrap())
                        .unwrap()
                        .read(ResourceUri::parse("mem://open/notes.txt").unwrap()),
                ) {
                    Ok(file) => file.version,
                    Err(error) => panic!("read failed: {error}"),
                },
            }
        );
        assert_eq!(
            pollster::block_on(load_resource(
                providers.clone(),
                ResourceUri::parse("mem://open/new.txt").unwrap(),
            ))
            .unwrap(),
            OpenResource::Missing(ResourceUri::parse("mem://open/new.txt").unwrap())
        );
        assert_eq!(
            pollster::block_on(load_resource(
                providers,
                ResourceUri::parse("mem://open/src").unwrap(),
            ))
            .unwrap(),
            OpenResource::Directory(ResourceUri::parse("mem://open/src").unwrap())
        );
        assert_eq!(root.to_string(), "mem://open/");
    }

    #[test]
    fn resource_kind_is_checked_before_reading_or_admitting_missing_roots() {
        let (providers, _) = fixture();
        for (uri, kind, expected_error) in [
            ("mem://open/src", ResourceKind::File, "wrong kind"),
            (
                "mem://open/invalid.txt",
                ResourceKind::Directory,
                "wrong kind",
            ),
            ("mem://open/missing", ResourceKind::Directory, "missing"),
        ] {
            let error = pollster::block_on(load_resource_kind(
                providers.clone(),
                ResourceUri::parse(uri).unwrap(),
                Some(kind),
            ))
            .unwrap_err();
            assert!(
                matches!(
                    (&error, expected_error),
                    (
                        OpenResourceError::Provider(ResourceError::WrongKind { .. }),
                        "wrong kind"
                    ) | (
                        OpenResourceError::Provider(ResourceError::NotFound { .. }),
                        "missing"
                    )
                ),
                "{error:?}"
            );
        }
        assert!(matches!(
            pollster::block_on(load_resource_kind(
                providers,
                ResourceUri::parse("mem://open/missing").unwrap(),
                Some(ResourceKind::File)
            )),
            Ok(OpenResource::Missing(_))
        ));
    }

    #[test]
    fn a_file_still_at_its_recorded_version_is_not_read() {
        let (providers, _) = fixture();
        let uri = ResourceUri::parse("mem://open/notes.txt").unwrap();
        let Some(OpenResource::File { version, .. }) =
            pollster::block_on(load_file_if_changed(providers.clone(), uri.clone(), None)).unwrap()
        else {
            panic!("expected the file");
        };
        assert_eq!(
            pollster::block_on(load_file_if_changed(
                providers.clone(),
                uri.clone(),
                Some(&version)
            ))
            .unwrap(),
            None
        );

        let provider = providers.provider(&uri).unwrap();
        pollster::block_on(provider.replace(uri.clone(), version.clone(), b"changed".to_vec()))
            .unwrap();
        assert!(matches!(
            pollster::block_on(load_file_if_changed(providers, uri, Some(&version))).unwrap(),
            Some(OpenResource::File { text, .. }) if text == "changed"
        ));
    }

    #[test]
    fn load_reports_decode_and_provider_failures() {
        let (providers, _) = fixture();
        assert!(matches!(
            pollster::block_on(load_resource(
                providers.clone(),
                ResourceUri::parse("mem://open/invalid.txt").unwrap(),
            )),
            Err(OpenResourceError::InvalidUtf8 { .. })
        ));
        assert!(matches!(
            pollster::block_on(load_resource(
                providers,
                ResourceUri::parse("other://open/file.txt").unwrap(),
            )),
            Err(OpenResourceError::Provider(
                ResourceError::ProviderNotFound { .. }
            ))
        ));
    }
}
