//! Commands, key contexts, keybindings, keymap presets, and providers.

use super::*;

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ProviderRegistrationArguments {
    #[argument(mutates = Named)]
    pub registration: knot_protocol::ProviderRegistrationId,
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = RegisterCommandArguments::check)]
pub(crate) struct RegisterCommandArguments {
    pub name: CommandName,
    /// The name when omitted.
    pub title: Option<String>,
    pub description: Option<String>,
    #[argument(default = true)]
    pub palette: bool,
    #[argument(default)]
    pub keywords: Vec<String>,
    pub icon: Option<String>,
    #[argument(default)]
    pub when: Condition,
    #[argument(default)]
    pub opens: bool,
}

impl RegisterCommandArguments {
    fn check(&self) -> Result<(), DecodeError> {
        match self
            .keywords
            .iter()
            .position(|keyword| keyword.trim().is_empty())
        {
            Some(index) => {
                Err(DecodeError::invalid("must not be blank").within(&format!("keywords[{index}]")))
            }
            None => Ok(()),
        }
    }

    fn metadata(self) -> CommandMetadata {
        CommandMetadata {
            title: self.title.unwrap_or_else(|| self.name.to_string()),
            description: self.description,
            palette: self.palette,
            keywords: self.keywords,
            icon: self.icon,
            when: self.when,
            opens: self.opens,
        }
    }
}

/// The registration of a command by its name alone.
#[cfg(test)]
impl From<&str> for RegisterCommandArguments {
    fn from(name: &str) -> Self {
        Self {
            name: name.into(),
            title: None,
            description: None,
            palette: true,
            keywords: Vec::new(),
            icon: None,
            when: Condition::default(),
            opens: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct RegisterViewArguments {
    pub view_kind: String,
    pub name: CommandName,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct CommandRegistrationArguments {
    pub registration: CommandRegistrationId,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct InlineArguments {
    pub invocation: CommandInvocationId,
    pub outcome: CommandOutcome,
}

#[host_operation("registerCommand")]
pub(crate) async fn register_command(
    context: HostContext,
    arguments: RegisterCommandArguments,
) -> Result<CommandRegistrationId, CommandError> {
    let request = context.request;
    context.foreground(|host, _| {
        host.commands
            .register_command(&request, arguments.name.clone(), arguments.metadata())
    })?
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = WorkbenchKeyContextArguments::check)]
pub(crate) struct WorkbenchKeyContextArguments {
    name: String,
    active: bool,
    window: Option<knot_protocol::WindowTarget>,
}

impl WorkbenchKeyContextArguments {
    fn check(&self) -> Result<(), DecodeError> {
        check_not_empty("name", &self.name)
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
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ListCommandsArguments {
    view: Option<knot_protocol::PresentationTarget>,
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
    command: Command,
) -> Result<CommandInvokeDispatch, AccessError> {
    let request = context.request;
    context.foreground(|_, _| ())?;
    if request.invocation.is_none() {
        return Err(AccessError::ContextUnavailable);
    }
    let (sender, receiver) = tokio::sync::oneshot::channel();
    context.foreground(|_, cx| {
        cx.defer(move |cx| route_nested_command(request, command, sender, cx))
    })?;
    receiver.await.map_err(|_| AccessError::Cancelled)?
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ContextArguments {
    pub target: Option<CommandInvocationId>,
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

#[host_operation("registerKeymapPreset")]
async fn register_keymap_preset(
    context: HostContext,
    preset: KeymapPreset,
) -> Result<u64, AccessError> {
    let owner = preset_owner(&context);
    context.foreground(|_, cx| {
        cx.default_global::<ApplicationKeymapPresets>()
            .0
            .register(owner, preset)
    })
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct KeymapPresetRegistrationArguments {
    registration: u64,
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct KeymapPresetName {
    name: String,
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
