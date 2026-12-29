//! Languages, grammars, document symbols, and text objects.

use super::*;

/// Failures of a language registration.
#[derive(Debug, HostError)]
pub(crate) enum LanguageError {
    #[error(transparent)]
    Access(AccessError),
    #[error(
        code = "UnknownGrammar",
        message = "no compiled-in grammar is named {grammar}"
    )]
    UnknownGrammar { grammar: String },
    #[error(
        code = "InvalidQuery",
        message = "invalid {query} query at {row}:{column}: {message}"
    )]
    InvalidQuery {
        query: String,
        message: String,
        row: usize,
        column: usize,
    },
    #[error(
        code = "UndefinedSetting",
        message = "language settings name {key}, which no package or native code defines"
    )]
    UndefinedSetting { key: String },
    #[error(
        code = "SettingTypeMismatch",
        message = "language setting {key} requires a value of type {expected}"
    )]
    SettingTypeMismatch { key: String, expected: String },
    #[error(
        code = "LanguageRegistrationNotFound",
        message = "LanguageRegistrationNotFound"
    )]
    RegistrationNotFound,
}

impl From<AccessError> for LanguageError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

impl LanguageError {
    fn from_setting(key: String, error: SettingsError) -> Self {
        match error {
            SettingsError::TypeMismatch { expected } => Self::SettingTypeMismatch {
                key,
                expected: expected.name().into(),
            },
            SettingsError::UndefinedSetting | SettingsError::DuplicateSetting => {
                Self::UndefinedSetting { key }
            }
            SettingsError::InvalidPath(_) => unreachable!("language defaults carry no path"),
        }
    }

    fn from_syntax(error: SyntaxLanguageError, grammar: String) -> Self {
        match error {
            SyntaxLanguageError::UnknownGrammar => Self::UnknownGrammar { grammar },
            SyntaxLanguageError::InvalidQuery {
                query,
                message,
                row,
                column,
            } => Self::InvalidQuery {
                query: match query {
                    SyntaxQuery::Highlights => "highlights",
                    SyntaxQuery::Injections => "injections",
                    SyntaxQuery::Indents => "indents",
                    SyntaxQuery::Folds => "folds",
                    SyntaxQuery::Symbols => "symbols",
                    SyntaxQuery::TextObjects => "textobjects",
                }
                .into(),
                message,
                row,
                column,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct LanguageArguments(LanguageDefinition);

impl HostArguments for LanguageArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self(LanguageDefinition {
            info: LanguageInfo {
                id: reader.text(2, "language id must be text")?,
                name: reader.text(3, "language name must be text")?,
                grammar: reader.text(4, "language grammar must be text")?,
                file_extensions: reader.text_list(5)?,
                file_names: reader.text_list(6)?,
                interpreters: reader.text_list(7)?,
            },
            queries: LanguageQueries {
                highlights: reader.text(8, "highlights query must be text")?,
                injections: reader.text(9, "injections query must be text")?,
                indents: reader.text(10, "indents query must be text")?,
                folds: reader.text(11, "folds query must be text")?,
                symbols: reader.text(12, "symbols query must be text")?,
                textobjects: reader.text(13, "textobjects query must be text")?,
            },
            editing: serde_json::from_value::<EditingDefinition>(setting_value(
                reader.command_arguments(14)?,
            ))
            .map_err(|_| DecodeError::Type("invalid language editing data"))?,
            settings: match setting_value(reader.command_arguments(15)?) {
                serde_json::Value::Object(settings) => settings,
                _ => return Err(DecodeError::Type("language settings must be an object")),
            },
        }))
    }
}

#[host_operation("registerLanguage")]
async fn register_language(
    context: HostContext,
    arguments: LanguageArguments,
) -> Result<u64, LanguageError> {
    let arguments = arguments.0;
    let request = context.request;
    let settings: Vec<_> = arguments.settings.clone().into_iter().collect();
    // Large queries take tens of milliseconds to compile, and a package
    // registers many languages, so they compile in parallel off the foreground.
    let grammar = arguments.info.grammar.clone();
    let language = context
        .application
        .background_executor()
        .spawn(async move { arguments.compile() })
        .await
        .map_err(|error| LanguageError::from_syntax(error, grammar))?;
    let owner = crate::app::languages::LanguageOwner {
        extension: request.extension,
        lifecycle: request.lifecycle,
    };
    context
        .foreground(|_, cx| {
            cx.default_global::<ApplicationSettings>()
                .0
                .check_language_defaults(&settings)
                .map_err(|(key, error)| LanguageError::from_setting(key, error))?;
            Ok(crate::app::languages::register(owner, language, cx))
        })
        .map_err(LanguageError::from)?
}

#[derive(Clone, Debug, PartialEq)]
struct LanguageAssociationArguments(crate::app::languages::LanguageAssociation);

impl HostArguments for LanguageAssociationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self(crate::app::languages::LanguageAssociation {
            language: reader.text(2, "language id must be text")?,
            file_extensions: reader.text_list(3)?,
            file_names: reader.text_list(4)?,
            interpreters: reader.text_list(5)?,
        }))
    }
}

/// Claim file patterns for a language ID; `unregisterLanguage` removes the
/// claim like a registration.
#[host_operation("associateLanguage")]
async fn associate_language(
    context: HostContext,
    arguments: LanguageAssociationArguments,
) -> Result<u64, AccessError> {
    let arguments = arguments.0;
    let owner = crate::app::languages::LanguageOwner {
        extension: context.request.extension,
        lifecycle: context.request.lifecycle,
    };
    context.foreground(|_, cx| crate::app::languages::associate(owner, arguments, cx))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LanguageRegistrationArguments {
    registration: u64,
}

impl HostArguments for LanguageRegistrationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: reader.integer(2)?,
        })
    }
}

#[host_operation("unregisterLanguage")]
async fn unregister_language(
    context: HostContext,
    arguments: LanguageRegistrationArguments,
) -> Result<(), LanguageError> {
    let request = context.request;
    context.foreground(|_, cx| {
        if crate::app::languages::unregister(
            request.extension,
            request.lifecycle,
            arguments.registration,
            cx,
        ) {
            Ok(())
        } else {
            Err(LanguageError::RegistrationNotFound)
        }
    })?
}

#[host_operation("listLanguages")]
async fn list_languages(context: HostContext, _: ()) -> Result<Vec<LanguageInfo>, AccessError> {
    context.foreground(|_, cx| crate::app::languages::list(cx))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LanguageId {
    id: String,
}

impl HostArguments for LanguageId {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            id: reader.text(2, "language id must be text")?,
        })
    }
}

#[host_operation("getLanguage")]
async fn get_language(
    context: HostContext,
    arguments: LanguageId,
) -> Result<Option<LanguageDefinition>, AccessError> {
    context.foreground(|_, cx| crate::app::languages::get(&arguments.id, cx))
}

#[host_operation("languageForFile")]
async fn language_for_file(
    context: HostContext,
    arguments: FileUriArguments,
) -> Result<String, OpenError> {
    let uri = crate::app::resource::ResourceUri::parse(&arguments.uri)
        .map_err(|_| OpenError::InvalidUri)?;
    Ok(context.foreground(|_, cx| crate::app::languages::for_file(&uri, cx))?)
}

#[host_operation("listGrammars")]
async fn list_grammars(context: HostContext, _: ()) -> Result<Vec<String>, AccessError> {
    context.foreground(|_, _| {
        crate::app::syntax::grammars::grammar_ids()
            .map(str::to_owned)
            .collect()
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DocumentLanguageArguments {
    id: String,
    language: Option<String>,
}

impl HostArguments for DocumentLanguageArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            id: reader.text(2, "document identity must be text")?,
            language: reader.optional_text(3, "language must be text or null")?,
        })
    }
}

#[host_operation("setDocumentLanguage")]
async fn set_document_language(
    context: HostContext,
    arguments: DocumentLanguageArguments,
) -> Result<(), OpenError> {
    context.foreground(|_, cx| {
        let documents = cx
            .try_global::<crate::app::documents::ApplicationDocuments>()
            .ok_or(OpenError::DocumentNotFound)?
            .0
            .clone();
        let (model, uri) = uuid::Uuid::parse_str(&arguments.id)
            .ok()
            .and_then(|identity| {
                let documents = documents.read(cx);
                let document = documents.document_by_identity(identity)?;
                Some((document.model().clone(), document.resource_uri().cloned()))
            })
            .ok_or(OpenError::DocumentNotFound)?;
        crate::app::languages::set_document_language(&model, uri.as_ref(), arguments.language, cx);
        crate::app::application_observation::changed(cx);
        Ok(())
    })?
}

/// A document's open buffer, by the identity extensions know it by.
fn document_buffer(id: &str, cx: &App) -> Result<Entity<crate::app::model::Buffer>, OpenError> {
    let documents = cx
        .try_global::<crate::app::documents::ApplicationDocuments>()
        .ok_or(OpenError::DocumentNotFound)?
        .0
        .clone();
    let identity = uuid::Uuid::parse_str(id).map_err(|_| OpenError::DocumentNotFound)?;
    let documents = documents.read(cx);
    documents
        .document_by_identity(identity)
        .map(|document| document.model().clone())
        .ok_or(OpenError::DocumentNotFound)
}

/// One symbol as extensions read it: byte ranges and nested children.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SymbolInfo {
    name: String,
    kind: &'static str,
    range: ByteRange,
    name_range: ByteRange,
    children: Vec<SymbolInfo>,
}

fn byte_range(range: &std::ops::Range<usize>) -> ByteRange {
    ByteRange {
        start_byte_offset: range.start,
        end_byte_offset: range.end,
    }
}

impl SymbolInfo {
    fn from_symbols(symbols: &[knot_model::syntax::symbols::DocumentSymbol]) -> Vec<Self> {
        symbols
            .iter()
            .map(|symbol| Self {
                name: symbol.name.clone(),
                kind: symbol.kind.name(),
                range: byte_range(&symbol.range),
                name_range: byte_range(&symbol.name_range),
                children: Self::from_symbols(&symbol.children),
            })
            .collect()
    }
}

/// A document's symbols and the revision of the text they describe.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct DocumentSymbols {
    revision: u64,
    symbols: Vec<SymbolInfo>,
}

impl HostSuccess for DocumentSymbols {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// The symbols of a document, nested by containment and in document order.
#[host_operation("documentSymbols")]
async fn document_symbols(
    context: HostContext,
    arguments: DocumentIdArguments,
) -> Result<DocumentSymbols, OpenError> {
    context.foreground(|_, cx| {
        let buffer = document_buffer(&arguments.id, cx)?;
        let model = buffer.read(cx);
        Ok(DocumentSymbols {
            revision: model.revision(),
            symbols: SymbolInfo::from_symbols(&model.document_symbols()),
        })
    })?
}

/// A document's text-object read: a range or offset, and the object's name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TextObjectArguments {
    id: String,
    range: ByteRange,
    object: knot_model::syntax::textobjects::TextObject,
}

impl HostArguments for TextObjectArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let id = reader.text(2, "document identity must be text")?;
        let range = reader
            .range(3)?
            .ok_or(DecodeError::Type("range must be an object"))?;
        let name = reader.text(4, "text object must be text")?;
        let object = knot_model::syntax::textobjects::TextObject::from_name(&name)
            .ok_or(DecodeError::Range("unknown text object"))?;
        Ok(Self { id, range, object })
    }
}

/// One object as extensions read it; a match without contents has no inner
/// range.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct TextObjectInfo {
    inner: Option<ByteRange>,
    outer: ByteRange,
}

/// The objects enclosing a range, innermost first, and the text revision they
/// describe. `defined` tells a language without the object from a text
/// without a match.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct TextObjectMatches {
    revision: u64,
    defined: bool,
    matches: Vec<TextObjectInfo>,
}

impl HostSuccess for TextObjectMatches {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// The nearest starts and ends of an object's outer ranges around an offset.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TextObjectNeighborInfo {
    revision: u64,
    defined: bool,
    previous_start: Option<usize>,
    next_start: Option<usize>,
    previous_end: Option<usize>,
    next_end: Option<usize>,
}

impl HostSuccess for TextObjectNeighborInfo {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A document's text objects once its syntax tree is current with its text;
/// a document without syntax has none.
async fn current_text_objects(
    context: &HostContext,
    id: &str,
) -> Result<(u64, Arc<knot_model::syntax::textobjects::TextObjects>), OpenError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    context.foreground(|_, cx| {
        let buffer = document_buffer(id, cx)?;
        let model = buffer.read(cx);
        if model.syntax_language().is_none() || model.syntax_is_current() {
            let _ = sender.send(());
            return Ok(());
        }
        let sender = std::cell::RefCell::new(Some(sender));
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let subscription = cx.observe(&buffer, {
            let slot = slot.clone();
            move |_, buffer, cx| {
                if buffer.read(cx).syntax_is_current()
                    && let Some(sender) = sender.take()
                {
                    let _ = sender.send(());
                    slot.borrow_mut().take();
                }
            }
        });
        *slot.borrow_mut() = Some(subscription);
        Ok::<_, OpenError>(())
    })??;
    receiver.await.map_err(|_| AccessError::Cancelled)?;
    context.foreground(|_, cx| {
        let buffer = document_buffer(id, cx)?;
        let model = buffer.read(cx);
        Ok((model.revision(), model.text_objects()))
    })?
}

/// The objects of one kind that enclose a byte range, innermost first.
#[host_operation("textObjects")]
async fn text_objects(
    context: HostContext,
    arguments: TextObjectArguments,
) -> Result<TextObjectMatches, OpenError> {
    let (revision, objects) = current_text_objects(&context, &arguments.id).await?;
    let range = arguments.range.start_byte_offset..arguments.range.end_byte_offset;
    Ok(TextObjectMatches {
        revision,
        defined: objects.defines(arguments.object),
        matches: objects
            .enclosing(arguments.object, range)
            .into_iter()
            .map(|found| TextObjectInfo {
                inner: found.inner.as_ref().map(byte_range),
                outer: byte_range(&found.outer),
            })
            .collect(),
    })
}

/// The nearest object starts and ends around a byte offset.
#[host_operation("textObjectNeighbors")]
async fn text_object_neighbors(
    context: HostContext,
    arguments: TextObjectArguments,
) -> Result<TextObjectNeighborInfo, OpenError> {
    let (revision, objects) = current_text_objects(&context, &arguments.id).await?;
    let neighbors = objects.neighbors(arguments.object, arguments.range.start_byte_offset);
    Ok(TextObjectNeighborInfo {
        revision,
        defined: objects.defines(arguments.object),
        previous_start: neighbors.previous_start,
        next_start: neighbors.next_start,
        previous_end: neighbors.previous_end,
        next_end: neighbors.next_end,
    })
}

/// Start notifications for changes of a document's symbols.
#[host_operation("watchDocumentSymbols")]
async fn watch_document_symbols(
    context: HostContext,
    arguments: DocumentIdArguments,
) -> Result<knot_protocol::SymbolsSubscriptionId, OpenError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        let buffer = document_buffer(&arguments.id, cx)?;
        Ok(host.watch_document_symbols(owner, &buffer, cx))
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SymbolsSubscriptionArguments {
    subscription: knot_protocol::SymbolsSubscriptionId,
}

impl HostArguments for SymbolsSubscriptionArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            subscription: knot_protocol::SymbolsSubscriptionId::new(reader.integer(2)?),
        })
    }
}

#[host_operation("unwatchDocumentSymbols")]
async fn unwatch_document_symbols(
    context: HostContext,
    arguments: SymbolsSubscriptionArguments,
) -> Result<(), AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| {
        // A subscription the host already released is as good as disposed.
        host.unwatch_document_symbols(arguments.subscription, owner);
        Ok(())
    })?
}

/// A symbols notification's listener turn began: later changes queue the
/// next notification.
#[host_operation("acknowledgeDocumentSymbols")]
async fn acknowledge_document_symbols(
    context: HostContext,
    arguments: SymbolsSubscriptionArguments,
) -> Result<(), AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| {
        host.acknowledge_document_symbols(arguments.subscription, owner);
        Ok(())
    })?
}
