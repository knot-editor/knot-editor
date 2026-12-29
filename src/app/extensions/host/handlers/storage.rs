//! Extension records and recovery captures.

use super::*;

#[derive(Debug, HostError)]
pub(crate) enum RecordError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "StorageUnavailable", message = "Storage {database}: {cause}")]
    Unavailable { database: String, cause: String },
}

impl From<AccessError> for RecordError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

impl From<StorageError> for RecordError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::Cancelled => Self::Access(AccessError::Cancelled),
            StorageError::Unavailable { database, cause } => Self::Unavailable {
                database: database.display().to_string(),
                cause,
            },
        }
    }
}

impl HostContext {
    pub(super) fn records(&self) -> Result<OwnerStorage, RecordError> {
        self.foreground(|host, _| {
            if host.storage_stopping {
                return Err(AccessError::Cancelled.into());
            }
            let key = ExtensionKey::new(self.request.extension, self.request.lifecycle);
            let owner = host
                .storage_owners
                .get(&key)
                .ok_or(AccessError::ContextUnavailable)?;
            let storage = host
                .storage
                .as_ref()
                .map_err(|cause| RecordError::Unavailable {
                    database: "local application-data directory".into(),
                    cause: cause.clone(),
                })?;
            let records = storage.for_owner(owner.clone());
            let caller = Arc::new(std::sync::atomic::AtomicBool::new(true));
            host.storage_callers
                .push((self.request, Arc::downgrade(&caller)));
            Ok(records.with_caller(caller))
        })?
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecordKey {
    key: String,
}
impl HostArguments for RecordKey {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            key: reader.text(2, "storage key must be text")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecordWrite {
    pub(super) key: String,
    pub(super) value: serde_json::Value,
}
impl HostArguments for RecordWrite {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            key: reader.text(2, "storage key must be text")?,
            value: serde_json::to_value(reader.command_arguments(3)?).expect("validated JSON"),
        })
    }
}

pub(crate) struct RecordResult(Option<serde_json::Value>);
impl HostSuccess for RecordResult {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        match self.0 {
            Some(value) => encode_json(serde_json::json!({ "found": true, "value": value })),
            None => encode_json(serde_json::json!({ "found": false })),
        }
    }
}

#[host_operation("storageRead")]
async fn storage_read(
    context: HostContext,
    arguments: RecordKey,
) -> Result<RecordResult, RecordError> {
    Ok(RecordResult(context.records()?.read(arguments.key).await?))
}

#[host_operation("storageWrite")]
pub(super) async fn storage_write(
    context: HostContext,
    arguments: RecordWrite,
) -> Result<(), RecordError> {
    Ok(context
        .records()?
        .write(arguments.key, arguments.value)
        .await?)
}

#[host_operation("storageDelete")]
async fn storage_delete(context: HostContext, arguments: RecordKey) -> Result<(), RecordError> {
    Ok(context.records()?.delete(arguments.key).await?)
}

#[host_operation("storageList")]
async fn storage_list(context: HostContext, _: ()) -> Result<Vec<String>, RecordError> {
    Ok(context.records()?.list().await?)
}

#[derive(Debug, HostError)]
pub(crate) enum RecoveryError {
    #[error(transparent)]
    Open(OpenError),
    #[error(code = "CaptureNotFound", message = "CaptureNotFound")]
    CaptureNotFound,
    #[error(code = "RecoveryUnavailable", message = "Recovery: {cause}")]
    Unavailable { cause: String },
}

impl From<AccessError> for RecoveryError {
    fn from(error: AccessError) -> Self {
        Self::Open(error.into())
    }
}

impl From<OpenError> for RecoveryError {
    fn from(error: OpenError) -> Self {
        Self::Open(error)
    }
}

impl From<String> for RecoveryError {
    fn from(cause: String) -> Self {
        Self::Unavailable { cause }
    }
}

impl From<crate::app::recovery::RestoreError> for RecoveryError {
    fn from(error: crate::app::recovery::RestoreError) -> Self {
        use crate::app::recovery::RestoreError;
        match error {
            RestoreError::Unavailable => Self::CaptureNotFound,
            RestoreError::Resource(error) => Self::Open(product::operations::resource_error(error)),
            RestoreError::Store(cause) => Self::Unavailable { cause },
        }
    }
}

impl HostContext {
    /// The calling lifecycle's canonical owner, stamped at admission. Recovery
    /// captures are never addressed by an author-supplied owner.
    pub(super) fn recovery_owner(&self) -> Result<String, RecoveryError> {
        self.foreground(|host, _| {
            let key = ExtensionKey::new(self.request.extension, self.request.lifecycle);
            host.storage_owners
                .get(&key)
                .map(|owner| owner.identity())
                .ok_or(AccessError::ContextUnavailable)
        })?
        .map_err(RecoveryError::from)
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RetainedCapture {
    pub(super) id: String,
    document: String,
    title: String,
    kind: &'static str,
    resource_uri: Option<String>,
    captured_at: i64,
}

impl From<crate::app::recovery::StoredSnapshot> for RetainedCapture {
    fn from(snapshot: crate::app::recovery::StoredSnapshot) -> Self {
        use crate::app::recovery::SnapshotState;
        Self {
            id: snapshot.capture_key,
            document: snapshot.document_id.to_string(),
            title: snapshot.title,
            kind: match snapshot.state {
                SnapshotState::Untitled => "untitled",
                SnapshotState::Destination => "destination",
                SnapshotState::Persisted => "persisted",
            },
            resource_uri: snapshot.resource_uri,
            captured_at: snapshot.captured_at_ms,
        }
    }
}

impl HostSuccess for RetainedCapture {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CaptureLookup {
    pub(super) id: String,
}

impl HostArguments for CaptureLookup {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            id: reader.text(2, "capture identity must be text")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CaptureRestore {
    id: String,
    target: Option<knot_protocol::DocumentDestination>,
}

impl HostArguments for CaptureRestore {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            id: reader.text(2, "capture identity must be text")?,
            target: reader.destination(3)?,
        })
    }
}

pub(crate) struct RecoveryRestore {
    outcome: serde_json::Value,
    presentation: knot_protocol::DocumentPresentation,
}

impl HostSuccess for RecoveryRestore {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        let mut value = self.outcome;
        value["presentation"] = serde_json::to_value(self.presentation).expect("serializable");
        encode_json(value)
    }
}

#[host_operation("recoveryList")]
pub(super) async fn recovery_list(
    context: HostContext,
    _: (),
) -> Result<Vec<RetainedCapture>, RecoveryError> {
    let owner = context.recovery_owner()?;
    let listing = context.foreground(|_, cx| crate::app::recovery::retained(owner, cx))?;
    Ok(listing.await?.into_iter().map(Into::into).collect())
}

#[host_operation("recoveryRetain")]
pub(super) async fn recovery_retain(
    context: HostContext,
    arguments: DocumentLookup,
) -> Result<RetainedCapture, RecoveryError> {
    let owner = context.recovery_owner()?;
    let document = uuid::Uuid::parse_str(&arguments.id).map_err(|_| OpenError::DocumentNotFound)?;
    let retain = context
        .foreground(|_, cx| crate::app::recovery::retain(owner, document, cx))?
        .ok_or(OpenError::DocumentNotFound)?;
    Ok(retain.await?.into())
}

#[host_operation("recoveryRelease")]
pub(super) async fn recovery_release(
    context: HostContext,
    arguments: CaptureLookup,
) -> Result<bool, RecoveryError> {
    let owner = context.recovery_owner()?;
    let release =
        context.foreground(|_, cx| crate::app::recovery::release(owner, arguments.id, cx))?;
    Ok(release.await?)
}

#[host_operation("recoveryRestore")]
async fn recovery_restore(
    context: HostContext,
    arguments: CaptureRestore,
) -> Result<RecoveryRestore, RecoveryError> {
    use crate::app::recovery::{RestoreOutcome, RestoredResource};
    let owner = context.recovery_owner()?;
    let request = context.request;
    let (destination, restore) = context.foreground(|host, cx| {
        let destination = host.document_destination(&request, arguments.target, cx)?;
        let restore = product::operations::restore_retained(owner, arguments.id, cx);
        Ok::<_, AccessError>((destination, restore))
    })??;
    let outcome = restore.await?;
    context.foreground(move |host, cx| {
        let (document, outcome) = match outcome {
            RestoreOutcome::Restored { document, resource } => (
                document,
                serde_json::json!({
                    "outcome": "restored",
                    "resource": match resource {
                        RestoredResource::Untitled => "untitled",
                        RestoredResource::Unchanged => "unchanged",
                        RestoredResource::Missing => "missing",
                        RestoredResource::Changed => "changed",
                    },
                }),
            ),
            RestoreOutcome::Preserved { owner, document } => {
                let documents = cx.global::<crate::app::documents::ApplicationDocuments>();
                let owner = documents
                    .0
                    .read(cx)
                    .get(owner)
                    .map(|owner| owner.identity());
                (
                    document,
                    serde_json::json!({
                        "outcome": "preserved",
                        "owner": owner.map(|owner| owner.to_string()),
                    }),
                )
            }
            RestoreOutcome::AlreadyOpen { .. } => {
                unreachable!("only automatic snapshots restore as already open")
            }
        };
        let identity = cx
            .global::<crate::app::documents::ApplicationDocuments>()
            .0
            .read(cx)
            .get(document)
            .map(|document| document.identity().to_string())
            .ok_or(OpenError::DocumentNotFound)?;
        let (document, target) = product::operations::present_document(identity, destination, cx)?;
        Ok(RecoveryRestore {
            outcome,
            presentation: host.document_presentation(document, target, cx)?,
        })
    })?
}
