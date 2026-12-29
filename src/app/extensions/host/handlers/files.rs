//! Files, the file index, watches, and folder trust.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FileUriArguments {
    pub(super) uri: String,
}

impl HostArguments for FileUriArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            uri: reader.text(2, "resource URI must be text")?,
        })
    }
}

fn file_kind(kind: knot_model::filesystem::ResourceKind) -> knot_protocol::FileKind {
    match kind {
        knot_model::filesystem::ResourceKind::File => knot_protocol::FileKind::File,
        knot_model::filesystem::ResourceKind::Directory => knot_protocol::FileKind::Directory,
    }
}

#[host_operation("readFileText")]
async fn read_file_text(
    context: HostContext,
    arguments: FileUriArguments,
) -> Result<String, OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    knot_model::files::read_text(providers, &arguments.uri)
        .await
        .map_err(product::operations::resource_error)
}

#[host_operation("listFiles")]
async fn list_files(
    context: HostContext,
    arguments: FileUriArguments,
) -> Result<Vec<knot_protocol::FileEntry>, OpenError> {
    let (providers, policy) = context.foreground(|_, cx| {
        (
            KnotWindow::filesystems(cx),
            crate::app::settings::files_ignore_policy(cx),
        )
    })?;
    let indexed = match indexed_uri(&context, &providers, &arguments.uri).await {
        Some((index, uri)) => index.list(&uri, &policy).await,
        None => None,
    };
    let entries = match indexed {
        Some(entries) => entries,
        None => knot_model::files::list(providers, &arguments.uri, &policy)
            .await
            .map_err(|error| product::operations::resource_error(error.into()))?,
    };
    Ok(entries
        .into_iter()
        .map(|listed| knot_protocol::FileEntry {
            uri: listed.entry.uri.to_string(),
            name: listed.entry.name,
            kind: file_kind(listed.entry.kind),
            ignored: listed.ignored,
        })
        .collect())
}

/// The most results a `files.search` returns when its caller names no limit.
const DEFAULT_SEARCH_LIMIT: u64 = 100;
/// The most results a `files.search` returns.
const MAXIMUM_SEARCH_LIMIT: u64 = 1000;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SearchFilesArguments {
    directories: Vec<String>,
    query: String,
    limit: Option<u64>,
}

impl HostArguments for SearchFilesArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            directories: reader.text_list(2)?,
            query: reader.text(3, "search query must be text")?,
            limit: reader.optional_integer(4)?,
        })
    }
}

#[host_operation("searchFiles")]
async fn search_files(
    context: HostContext,
    arguments: SearchFilesArguments,
) -> Result<knot_protocol::FileSearchResult, OpenError> {
    use knot_model::matching::{Query, styles_from_names, utf16_ranges};

    let (providers, policy, styles) = context.foreground(|_, cx| {
        (
            KnotWindow::filesystems(cx),
            crate::app::settings::files_ignore_policy(cx),
            crate::app::settings::strings(crate::app::settings::COMPLETION_STYLES, cx),
        )
    })?;
    let query = Query::new(&arguments.query, &styles_from_names(&styles));
    let limit = arguments
        .limit
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .clamp(1, MAXIMUM_SEARCH_LIMIT) as usize;
    let mut search = knot_model::files::Search::new(&query, limit);
    for directory in &arguments.directories {
        let indexed = match indexed_uri(&context, &providers, directory).await {
            Some((index, uri)) => index.offer(&uri, &policy, &mut search).await,
            None => false,
        };
        if !indexed {
            knot_model::files::offer(providers.clone(), directory, &policy, &mut search)
                .await
                .map_err(|error| product::operations::resource_error(error.into()))?;
        }
    }
    let found = search.finish();
    Ok(knot_protocol::FileSearchResult {
        results: found
            .hits
            .into_iter()
            .map(|hit| knot_protocol::FileSearchHit {
                ranges: utf16_ranges(&hit.path, &hit.ranges),
                uri: hit.uri.to_string(),
                directory: hit.directory.to_string(),
                path: hit.path,
                name: hit.name,
            })
            .collect(),
        more: found.more,
    })
}

/// The workspace root of the calling folder configuration, none for any other
/// lifecycle.
#[host_operation("folderConfigRoot")]
async fn folder_config_root(context: HostContext, _: ()) -> Result<Option<String>, AccessError> {
    let key = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| {
        host.folder_config_root(key)
            .map(|root| root.as_url().to_string())
    })
}

#[host_operation("isFolderTrusted")]
async fn is_folder_trusted(
    context: HostContext,
    arguments: FileUriArguments,
) -> Result<bool, OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let folder = knot_model::files::normalize(&providers, &arguments.uri)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    Ok(context.foreground(|_, cx| crate::app::workspace_trust::is_trusted(&folder, cx))?)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TrustRequestArguments {
    uri: String,
    target: Option<String>,
}

impl HostArguments for TrustRequestArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            uri: reader.text(2, "resource URI must be text")?,
            target: reader.optional_text(3, "window target must be text")?,
        })
    }
}

/// Failures of `workspaces.requestTrust`.
#[derive(Debug, HostError)]
pub(crate) enum TrustRequestError {
    #[error(transparent)]
    Transient(TransientError),
    #[error(transparent)]
    Open(OpenError),
}

impl From<AccessError> for TrustRequestError {
    fn from(error: AccessError) -> Self {
        Self::Transient(error.into())
    }
}

impl From<TransientError> for TrustRequestError {
    fn from(error: TransientError) -> Self {
        Self::Transient(error)
    }
}

impl From<OpenError> for TrustRequestError {
    fn from(error: OpenError) -> Self {
        Self::Open(error)
    }
}

#[host_operation("requestFolderTrust")]
async fn request_folder_trust(
    context: HostContext,
    arguments: TrustRequestArguments,
) -> Result<bool, TrustRequestError> {
    use futures::FutureExt as _;

    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let folder = knot_model::files::normalize(&providers, &arguments.uri)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    let request = context.request;
    let decision =
        context.foreground(|host, cx| {
            match crate::app::workspace_trust::decision_for(&folder, cx) {
                Some(decision) => Ok(futures::future::ready(Some(decision))
                    .boxed_local()
                    .shared()),
                None => host.with_transient_window(
                    &request,
                    arguments.target.as_deref(),
                    |window, cx| Ok(window.request_folder_trust(folder, cx)),
                    cx,
                ),
            }
        })??;
    Ok(decision.await == Some(knot_model::workspace_trust::TrustDecision::Trusted))
}

#[host_operation("isFileIgnored")]
async fn is_file_ignored(
    context: HostContext,
    arguments: FileUriArguments,
) -> Result<bool, OpenError> {
    let (providers, policy) = context.foreground(|_, cx| {
        (
            KnotWindow::filesystems(cx),
            crate::app::settings::files_ignore_policy(cx),
        )
    })?;
    let indexed = match indexed_uri(&context, &providers, &arguments.uri).await {
        Some((index, uri)) => index.is_ignored(&uri, &policy).await,
        None => None,
    };
    match indexed {
        Some(ignored) => Ok(ignored),
        None => knot_model::files::is_ignored(providers, &arguments.uri, &policy)
            .await
            .map_err(|error| product::operations::resource_error(error.into())),
    }
}

/// The index that answers for `uri` and the normalized URI, or `None` when no
/// leased root contains it and the disk must answer.
pub(super) async fn indexed_uri(
    context: &HostContext,
    providers: &knot_model::filesystem::FileSystemProviderRegistry,
    uri: &str,
) -> Option<(
    Arc<knot_model::files::FileIndex>,
    knot_model::resource::ResourceUri,
)> {
    let uri = knot_model::files::normalize(providers, uri).await.ok()?;
    let index = context
        .foreground(|_, cx| crate::app::file_index::ApplicationFileIndex::covering(cx, &uri))
        .ok()??;
    Some((index, uri))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WatchFilesArguments {
    uri: String,
    recursive: bool,
    include_hidden: bool,
}

impl HostArguments for WatchFilesArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            uri: reader.text(2, "resource URI must be text")?,
            recursive: reader
                .optional_boolean(3, "watch recursive must be a boolean")?
                .unwrap_or(false),
            include_hidden: reader
                .optional_boolean(4, "watch includeHidden must be a boolean")?
                .unwrap_or(false),
        })
    }
}

#[host_operation("watchFiles")]
async fn watch_files(
    context: HostContext,
    arguments: WatchFilesArguments,
) -> Result<knot_protocol::WatchSubscriptionId, OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let uri = knot_model::files::normalize(&providers, &arguments.uri)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    let key = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    let (subscription, live) = context
        .foreground(|host, cx| {
            host.watch_files(
                uri,
                arguments.recursive,
                arguments.include_hidden,
                key,
                &providers,
                cx,
            )
        })?
        .map_err(|error| product::operations::resource_error(error.into()))?;
    // Resolving once live lets the caller read the disk without missing a
    // change.
    live.await;
    Ok(subscription)
}

#[host_operation("watchFileIndex")]
async fn watch_file_index(
    context: HostContext,
    arguments: FileUriArguments,
) -> Result<knot_protocol::WatchSubscriptionId, OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let root = knot_model::files::normalize(&providers, &arguments.uri)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    let key = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context
        .foreground(|host, cx| {
            let index = crate::app::file_index::ApplicationFileIndex::of_root(cx, &root)?;
            Some(host.watch_file_index(&index, key, cx))
        })?
        .ok_or_else(|| {
            product::operations::resource_error(
                knot_model::filesystem::ResourceError::Io {
                    operation: "index watch",
                    message: format!("{root} is not an indexed workspace root"),
                }
                .into(),
            )
        })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WatchSubscription {
    subscription: knot_protocol::WatchSubscriptionId,
}

impl HostArguments for WatchSubscription {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            subscription: knot_protocol::WatchSubscriptionId::new(reader.integer(2)?),
        })
    }
}

#[host_operation("unwatchFiles")]
async fn unwatch_files(
    context: HostContext,
    arguments: WatchSubscription,
) -> Result<(), AccessError> {
    let key = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| {
        // A subscription the host already released is as good as disposed.
        host.unwatch_files(arguments.subscription, key);
        Ok(())
    })?
}

#[host_operation("statFile")]
async fn stat_file(
    context: HostContext,
    arguments: FileUriArguments,
) -> Result<Option<knot_protocol::FileStat>, OpenError> {
    use knot_model::filesystem::ResourceStat;
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let stat = knot_model::files::stat(providers, &arguments.uri)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    Ok(match stat {
        ResourceStat::Missing => None,
        ResourceStat::File(version) => Some(knot_protocol::FileStat {
            kind: knot_protocol::FileKind::File,
            version: Some(version.to_string()),
        }),
        ResourceStat::Directory => Some(knot_protocol::FileStat {
            kind: knot_protocol::FileKind::Directory,
            version: None,
        }),
    })
}

#[host_operation("createFile")]
async fn create_file(
    context: HostContext,
    arguments: FileUriArguments,
) -> Result<String, OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let uri = knot_model::files::create_file(providers, &arguments.uri)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    refresh_file_index(&context, std::slice::from_ref(&uri)).await;
    Ok(uri.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WriteFileArguments {
    uri: String,
    text: String,
}

impl HostArguments for WriteFileArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            uri: reader.text(2, "resource URI must be text")?,
            text: reader.text(3, "file text must be text")?,
        })
    }
}

#[host_operation("writeFileText")]
async fn write_file_text(
    context: HostContext,
    arguments: WriteFileArguments,
) -> Result<String, OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let uri = knot_model::files::write_text(providers, &arguments.uri, &arguments.text)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    refresh_file_index(&context, std::slice::from_ref(&uri)).await;
    Ok(uri.to_string())
}

/// Bring the workspace file indexes up to date with a change the application
/// made, so a listing right afterwards sees it without waiting for the watch.
async fn refresh_file_index(context: &HostContext, changed: &[crate::app::resource::ResourceUri]) {
    let indexes = context
        .foreground(|_, cx| {
            changed
                .iter()
                .filter_map(|uri| crate::app::file_index::ApplicationFileIndex::covering(cx, uri))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for index in indexes {
        index.apply_changes(changed).await;
    }
}

#[host_operation("createDirectory")]
async fn create_directory(
    context: HostContext,
    arguments: FileUriArguments,
) -> Result<String, OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let uri = knot_model::files::create_directory(providers, &arguments.uri)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    refresh_file_index(&context, std::slice::from_ref(&uri)).await;
    Ok(uri.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RenameFileArguments {
    from: String,
    to: String,
}

impl HostArguments for RenameFileArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            from: reader.text(2, "resource URI must be text")?,
            to: reader.text(3, "resource URI must be text")?,
        })
    }
}

#[host_operation("renameFile")]
async fn rename_file(
    context: HostContext,
    arguments: RenameFileArguments,
) -> Result<String, OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let (from, to) = knot_model::files::rename(providers, &arguments.from, &arguments.to)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    context.foreground(|_, cx| product::operations::follow_rename(&from, &to, cx))?;
    refresh_file_index(&context, &[from.clone(), to.clone()]).await;
    Ok(to.to_string())
}

#[host_operation("copyFile")]
async fn copy_file(
    context: HostContext,
    arguments: RenameFileArguments,
) -> Result<String, OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let to = knot_model::files::copy(providers, &arguments.from, &arguments.to)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    refresh_file_index(&context, std::slice::from_ref(&to)).await;
    Ok(to.to_string())
}

#[host_operation("revealFile")]
async fn reveal_file(context: HostContext, arguments: FileUriArguments) -> Result<(), OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let uri = providers
        .normalize(
            crate::app::resource::ResourceUri::parse(&arguments.uri)
                .map_err(|_| OpenError::InvalidUri)?,
        )
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    let path = uri
        .as_url()
        .to_file_path()
        .map_err(|_| OpenError::ProviderFailure)?;
    context.foreground(|_, cx| cx.reveal_path(&path))?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DeleteFileArguments {
    uri: String,
    permanent: bool,
}

impl HostArguments for DeleteFileArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            uri: reader.text(2, "resource URI must be text")?,
            permanent: reader
                .optional_boolean(3, "delete permanent must be a boolean")?
                .unwrap_or(false),
        })
    }
}

#[host_operation("deleteFile")]
async fn delete_file(
    context: HostContext,
    arguments: DeleteFileArguments,
) -> Result<(), OpenError> {
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let uri = knot_model::files::delete(providers, &arguments.uri, arguments.permanent)
        .await
        .map_err(|error| product::operations::resource_error(error.into()))?;
    context.foreground(|_, cx| product::operations::follow_delete(&uri, cx))?;
    refresh_file_index(&context, &[uri]).await;
    Ok(())
}
