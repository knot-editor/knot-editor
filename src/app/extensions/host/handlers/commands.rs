//! Commands, key contexts, keybindings, keymap presets, and providers.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProviderRegistrationArguments {
    pub registration: knot_protocol::ProviderRegistrationId,
}
impl HostArguments for ProviderRegistrationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: knot_protocol::ProviderRegistrationId::new(reader.integer(2)?),
        })
    }
    fn provider_mutation(&self) -> Option<ProviderIdentity> {
        Some(ProviderIdentity::Named(self.registration))
    }
}

#[host_operation("unregisterProvider")]
pub(crate) async fn unregister_provider(
    context: HostContext,
    arguments: ProviderRegistrationArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| {
        host.semantics
            .unregister_provider(&request, arguments.registration)?;
        host.cancel_completion_provider(arguments.registration, cx);
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RegisterCommandArguments {
    pub name: CommandName,
    pub metadata: CommandMetadata,
}
impl HostArguments for RegisterCommandArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            name: reader.text(2, "UnsupportedOperation")?.into(),
            metadata: CommandMetadata {
                title: reader.text(3, "UnsupportedOperation")?,
                description: reader.optional_text(4, "UnsupportedOperation")?,
                palette: reader.integer(5)? != 0,
                keywords: reader.text_list(6)?,
                icon: reader.optional_text(8, "UnsupportedOperation")?,
                when: Condition::parse(&reader.text_list(7)?)
                    .map_err(|_| DecodeError::Range("command condition has an invalid term"))?,
                opens: reader.integer(9)? != 0,
            },
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RegisterViewArguments {
    pub view_kind: String,
    pub name: CommandName,
}
impl HostArguments for RegisterViewArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            view_kind: reader.text(2, "UnsupportedOperation")?,
            name: reader.text(3, "UnsupportedOperation")?.into(),
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CommandRegistrationArguments {
    pub registration: CommandRegistrationId,
}
impl HostArguments for CommandRegistrationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: CommandRegistrationId::new(reader.integer(2)?),
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct InlineArguments {
    pub invocation: CommandInvocationId,
    pub outcome: CommandOutcome,
}
impl HostArguments for InlineArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            invocation: CommandInvocationId::new(reader.integer(2)?),
            outcome: reader.outcome(3)?,
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct InvokeArguments {
    pub command: Command,
}
impl HostArguments for InvokeArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            command: Command {
                name: reader.text(2, "UnsupportedOperation")?.into(),
                arguments: reader.command_arguments(3)?,
            },
        })
    }
}

#[host_operation("registerCommand")]
pub(crate) async fn register_command(
    context: HostContext,
    arguments: RegisterCommandArguments,
) -> Result<CommandRegistrationId, CommandError> {
    let request = context.request;
    context.foreground(|host, _| {
        host.commands
            .register_command(&request, arguments.name, arguments.metadata)
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorkbenchKeyContextArguments {
    name: String,
    active: bool,
    window: Option<knot_protocol::WindowTarget>,
}
impl HostArguments for WorkbenchKeyContextArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let name = reader.text(2, "key context must be text")?;
        if name.is_empty() {
            return Err(DecodeError::Range("key context must not be empty"));
        }
        let active = reader
            .optional_boolean(3, "key context active must be a boolean")?
            .ok_or(DecodeError::Type("key context active must be a boolean"))?;
        let window = reader
            .optional_text(4, "window target must be text")?
            .map(|window| knot_protocol::WindowTarget { window });
        Ok(Self {
            name,
            active,
            window,
        })
    }
}

/// Set or clear the caller's key context in a window, or in the whole
/// application when no window is given; teardown clears it.
#[host_operation("workbenchSetKeyContext")]
pub(crate) async fn workbench_set_key_context(
    context: HostContext,
    arguments: WorkbenchKeyContextArguments,
) -> Result<(), AccessError> {
    let request = context.request;
    context.foreground(|_, cx| {
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        product::operations::set_key_context(
            owner,
            &arguments.name,
            arguments.active,
            arguments.window.as_ref(),
            cx,
        )
    })?
}
#[host_operation("registerViewCommand")]
pub(crate) async fn register_view_command(
    context: HostContext,
    arguments: RegisterViewArguments,
) -> Result<CommandRegistrationId, CommandError> {
    let request = context.request;
    context.foreground(|host, _| {
        host.commands
            .register_view_command(&request, arguments.view_kind, arguments.name)
    })?
}
#[host_operation("unregisterCommand")]
pub(crate) async fn unregister_command(
    context: HostContext,
    arguments: CommandRegistrationArguments,
) -> Result<(), CommandError> {
    let request = context.request;
    context.foreground(|host, _| {
        host.commands
            .unregister_command(&request, arguments.registration)
    })?
}
#[host_operation("completeInlineCommand")]
pub(crate) async fn complete_inline_command(
    context: HostContext,
    arguments: InlineArguments,
) -> Result<(), AccessError> {
    // A cancelled child still reports its outcome, which its parent waits
    // for, so this skips the liveness check that rejects cancelled callers.
    let request = context.request;
    context
        .host
        .update(&mut context.application.clone(), |host, cx| {
            let result =
                host.commands
                    .complete_inline(&request, arguments.invocation, arguments.outcome);
            host.drain_command_events(cx);
            result
        })
        .map_err(|_| AccessError::Cancelled)?
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ListCommandsArguments {
    view: Option<knot_protocol::PresentationTarget>,
}
impl HostArguments for ListCommandsArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        match reader.destination(2)? {
            None => Ok(Self { view: None }),
            Some(knot_protocol::DocumentDestination::View(view)) => Ok(Self { view: Some(view) }),
            Some(_) => Err(DecodeError::Type("commands.list requires a view target")),
        }
    }
}

#[host_operation("listCommands")]
async fn list_commands(
    context: HostContext,
    arguments: ListCommandsArguments,
) -> Result<Vec<knot_protocol::CommandInfo>, AccessError> {
    context.foreground(|_, cx| {
        let kind = match &arguments.view {
            Some(view) => Some(product::operations::view_kind(view, cx)?),
            None => None,
        };
        let bindings = cx
            .try_global::<crate::app::commands::keymaps::ApplicationKeymaps>()
            .map(|keymaps| keymaps.0.shown_bindings(kind.as_deref()))
            .unwrap_or_default();
        let scope = product::operations::command_scope(arguments.view.as_ref(), cx)?;
        let dispatcher = cx.global::<ApplicationProductCommands>();
        let mut commands = dispatcher
            .0
            .read(cx)
            .definitions()
            .filter(|definition| definition.palette && definition.available(&scope))
            .map(|definition| knot_protocol::CommandInfo {
                key: bindings
                    .get(&definition.name)
                    .map(|key| crate::app::commands::keymaps::display_key(key)),
                name: definition.name.to_string(),
                title: definition.title,
                description: definition.description,
                keywords: definition.keywords,
                icon: definition.icon,
                opens: definition.opens,
            })
            .collect::<Vec<_>>();
        commands.sort_by(|left, right| left.title.cmp(&right.title));
        Ok(commands)
    })?
}
#[host_operation("invokeCommand")]
pub(crate) async fn invoke_command(
    context: HostContext,
    arguments: InvokeArguments,
) -> Result<CommandInvokeDispatch, AccessError> {
    let request = context.request;
    context.foreground(|_, _| ())?;
    if request.invocation.is_none() {
        return Err(AccessError::ContextUnavailable);
    }
    let (sender, receiver) = tokio::sync::oneshot::channel();
    context.foreground(|_, cx| {
        cx.defer(move |cx| route_nested_command(request, arguments.command, sender, cx))
    })?;
    receiver.await.map_err(|_| AccessError::Cancelled)?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ContextArguments {
    pub target: Option<CommandInvocationId>,
}
impl HostArguments for ContextArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            target: reader.optional_integer(2)?.map(CommandInvocationId::new),
        })
    }
}
#[derive(Debug, HostError)]
pub(crate) enum ContextError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "UnsupportedOperation", message = "UnsupportedOperation")]
    UnsupportedOperation,
}
impl From<AccessError> for ContextError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

#[host_operation("activeBuffer")]
pub(crate) async fn active_buffer(
    context: HostContext,
    arguments: ContextArguments,
) -> Result<Option<BufferHandle>, AccessError> {
    let request = context.request;
    context.foreground(|host, cx| host.contextual_buffer(&request, arguments.target, cx))?
}
#[host_operation("selectedTreeItem")]
pub(crate) async fn selected_tree_item(
    context: HostContext,
    arguments: ContextArguments,
) -> Result<Option<String>, ContextError> {
    let request = context.request;
    context
        .foreground(|host, cx| host.contextual_selected_tree_item(&request, arguments.target, cx))?
}

#[derive(Debug, HostError)]
pub(crate) enum KeymapError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "UnsupportedOperation", message = "{message}")]
    Invalid { message: String },
}
impl KeymapError {
    pub(crate) fn invalid(message: String) -> Self {
        Self::Invalid { message }
    }
}
impl From<AccessError> for KeymapError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

#[host_operation("mutateKeybindings")]
pub(crate) async fn mutate_keybindings(
    context: HostContext,
    arguments: KeybindingArguments,
) -> Result<(), KeymapError> {
    let owner = crate::app::commands::keymaps::BindingOwner::Extension(
        context.request.extension,
        context.request.lifecycle,
    );
    context.foreground(|_, cx| {
        if !cx.has_global::<crate::app::commands::keymaps::ApplicationKeymaps>() {
            return Err(KeymapError::invalid(
                "application keymap is unavailable".into(),
            ));
        }
        let result = cx
            .global_mut::<crate::app::commands::keymaps::ApplicationKeymaps>()
            .0
            .apply_batch(owner, &arguments.mutations);
        if matches!(result, Ok(true)) {
            crate::app::commands::keymaps::rebuild(cx);
        }
        result.map(|_| ()).map_err(KeymapError::invalid)
    })?
}

/// Failures of a keymap preset operation.
#[derive(Debug, HostError)]
pub(crate) enum KeymapPresetError {
    #[error(transparent)]
    Access(AccessError),
    #[error(
        code = "KeymapPresetRegistrationNotFound",
        message = "KeymapPresetRegistrationNotFound"
    )]
    RegistrationNotFound,
}

impl From<AccessError> for KeymapPresetError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

fn preset_owner(context: &HostContext) -> PresetOwner {
    PresetOwner {
        extension: context.request.extension,
        lifecycle: context.request.lifecycle,
    }
}

/// The keymap preset a package registers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RegisteredPreset(KeymapPreset);

impl HostArguments for RegisteredPreset {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let preset: KeymapPreset =
            serde_json::from_value(setting_value(reader.command_arguments(2)?))
                .map_err(|_| DecodeError::Type("invalid keymap preset"))?;
        match preset.invalid_value() {
            Some(message) => Err(DecodeError::Type(message)),
            None => Ok(Self(preset)),
        }
    }
}

#[host_operation("registerKeymapPreset")]
async fn register_keymap_preset(
    context: HostContext,
    arguments: RegisteredPreset,
) -> Result<u64, AccessError> {
    let owner = preset_owner(&context);
    context.foreground(|_, cx| {
        cx.default_global::<ApplicationKeymapPresets>()
            .0
            .register(owner, arguments.0)
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeymapPresetRegistrationArguments {
    registration: u64,
}

impl HostArguments for KeymapPresetRegistrationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: reader.integer(2)?,
        })
    }
}

#[host_operation("unregisterKeymapPreset")]
async fn unregister_keymap_preset(
    context: HostContext,
    arguments: KeymapPresetRegistrationArguments,
) -> Result<(), KeymapPresetError> {
    let owner = preset_owner(&context);
    context.foreground(|_, cx| {
        if cx
            .default_global::<ApplicationKeymapPresets>()
            .0
            .unregister(owner, arguments.registration)
        {
            Ok(())
        } else {
            Err(KeymapPresetError::RegistrationNotFound)
        }
    })?
}

#[host_operation("listKeymapPresets")]
async fn list_keymap_presets(
    context: HostContext,
    _: (),
) -> Result<Vec<KeymapPresetInfo>, AccessError> {
    context.foreground(|_, cx| cx.default_global::<ApplicationKeymapPresets>().0.list())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeymapPresetName {
    name: String,
}

impl HostArguments for KeymapPresetName {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            name: reader.text(2, "keymap preset name must be text")?,
        })
    }
}

#[host_operation("getKeymapPreset")]
async fn get_keymap_preset(
    context: HostContext,
    arguments: KeymapPresetName,
) -> Result<Option<KeymapPreset>, AccessError> {
    context.foreground(|_, cx| {
        cx.default_global::<ApplicationKeymapPresets>()
            .0
            .get(&arguments.name)
    })
}
