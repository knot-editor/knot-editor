//! Keymap presets: named sets of default bindings that occupy the preset
//! slot beneath every extension and personal-config binding.
//!
//! The Knot preset is native data the registry receives, so editing works
//! before packages start and when they fail. Extensions and personal config
//! register further presets by name; the latest registration of a name
//! defines it, and removing it reveals the previous one. An unregistered
//! selection selects Knot.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::canonical_key;
use crate::editor::commands::{COPY_COMMAND, PASTE_COMMAND};
use crate::keys::{Keystroke, Modifiers};
use knot_protocol::{
    Command, CommandArgumentValue, ExtensionId, ExtensionLifecycleId,
    arguments::{
        ArgumentValue, NamedTypes, ValueReader, check_not_empty, decode_field, expect_record,
        field_type, object_type,
    },
    declarations::{DecodeError, HostArguments},
};

/// The command Go to File, which keeps its key in terminals.
const GO_TO_FILE_COMMAND: &str = "workspace.go-to-file";

/// The name of the native preset, which registrations cannot replace.
pub const KNOT_PRESET: &str = "knot";

/// One preset binding; a missing command unbinds the key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PresetBinding {
    pub key: String,
    #[serde(deserialize_with = "deserialize_preset_command")]
    pub command: Option<Command>,
    #[serde(default)]
    pub view: Option<String>,
    /// A key context the focused view must have; only with a view.
    #[serde(default)]
    pub context: Option<String>,
}

/// What a key runs: a name, a command, or null to unbind it. Leaving it out is
/// an error rather than an unbinding.
struct PresetCommand(Option<Command>);

impl ArgumentValue for PresetCommand {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        if reader.is_null() {
            return Ok(Self(None));
        }
        let command = match reader.text() {
            Some(name) => Command {
                name: name.into(),
                arguments: CommandArgumentValue::Null,
            },
            None if reader.is_record() => <Command as ArgumentValue>::decode(reader)?,
            None => {
                return Err(DecodeError::invalid(
                    "must be a name, { name, arguments } or null",
                ));
            }
        };
        check_not_empty("name", command.name.as_ref())?;
        Ok(Self(Some(command)))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!(
            "string | {} | null",
            <Command as ArgumentValue>::typescript(types)
        )
    }
}

impl ArgumentValue for PresetBinding {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        let key: String = decode_field(reader, "key")?;
        if canonical_key(&key).is_err() {
            return Err(DecodeError::invalid("must be a valid key sequence").within("key"));
        }
        let PresetCommand(command) = decode_field(reader, "command")?;
        Ok(Self {
            key,
            command,
            view: decode_field(reader, "view")?,
            context: decode_field(reader, "context")?,
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let fields = [
            field_type::<String>(types, "key", false),
            field_type::<PresetCommand>(types, "command", false),
            field_type::<Option<String>>(types, "view", false),
            field_type::<Option<String>>(types, "context", false),
        ];
        types.declare("PresetBinding", object_type(&fields))
    }
}

fn null_arguments() -> CommandArgumentValue {
    CommandArgumentValue::Null
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPresetCommand {
    name: knot_protocol::CommandName,
    #[serde(default = "null_arguments")]
    arguments: CommandArgumentValue,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PresetCommandSpec {
    Name(knot_protocol::CommandName),
    Object(RawPresetCommand),
}

fn deserialize_preset_command<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Command>, D::Error> {
    Ok(
        Option::<PresetCommandSpec>::deserialize(deserializer)?.map(|spec| match spec {
            PresetCommandSpec::Name(name) => Command {
                name,
                arguments: CommandArgumentValue::Null,
            },
            PresetCommandSpec::Object(command) => Command {
                name: command.name,
                arguments: command.arguments,
            },
        }),
    )
}

impl PresetBinding {
    pub fn new(key: String, command: Option<&str>, view: Option<&str>) -> Self {
        Self {
            key,
            command: command.map(|name| Command {
                name: name.into(),
                arguments: CommandArgumentValue::Null,
            }),
            view: view.map(ToOwned::to_owned),
            context: None,
        }
    }

    /// Apply only where the focused view has the key context `context`.
    pub fn in_context(mut self, context: &str) -> Self {
        self.context = Some(context.to_owned());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, HostArguments)]
#[serde(rename_all = "camelCase")]
#[argument(check = KeymapPreset::check)]
pub struct KeymapPreset {
    pub name: String,
    pub title: String,
    pub bindings: Vec<PresetBinding>,
}

impl KeymapPreset {
    fn check(&self) -> Result<(), DecodeError> {
        check_not_empty("name", &self.name)?;
        if self.name == KNOT_PRESET {
            return Err(
                DecodeError::invalid("must not be knot, which cannot be replaced").within("name"),
            );
        }
        Ok(())
    }
}

/// A declarative keymap preset file (`contributes.keymapPresets`), resolved
/// against the platform's native Knot preset when `base` names `"knot"`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KeymapPresetSpec {
    pub name: String,
    pub title: String,
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub bindings: Vec<PresetBinding>,
    #[serde(default)]
    pub macos: Vec<PresetBinding>,
    #[serde(default)]
    pub windows: Vec<PresetBinding>,
    #[serde(default)]
    pub linux: Vec<PresetBinding>,
}

type PresetSlot = (String, Option<String>, Option<String>);

fn preset_slot(binding: &PresetBinding) -> Option<PresetSlot> {
    Some((
        canonical_key(&binding.key).ok()?,
        binding.view.clone(),
        binding.context.clone(),
    ))
}

fn expand_secondary(key: &str, platform: Platform) -> String {
    let secondary = match platform {
        Platform::MacOs => "cmd",
        Platform::Windows | Platform::Linux => "ctrl",
    };
    key.split_whitespace()
        .map(|stroke| {
            stroke
                .split('-')
                .map(|part| {
                    if part.eq_ignore_ascii_case("secondary") {
                        secondary
                    } else {
                        part
                    }
                })
                .collect::<Vec<_>>()
                .join("-")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl KeymapPresetSpec {
    /// Why the preset specification is invalid, if it is.
    pub fn invalid_value(&self) -> Option<&'static str> {
        if self.name.is_empty() {
            return Some("keymap preset name must be nonempty");
        }
        if self.name == KNOT_PRESET {
            return Some("the knot keymap preset cannot be replaced");
        }
        if self.title.is_empty() {
            return Some("keymap preset title must be nonempty");
        }
        if self.base.as_deref().is_some_and(|base| base != KNOT_PRESET) {
            return Some("keymap preset base must be \"knot\"");
        }
        let lists: &[(&[PresetBinding], &[Platform])] = &[
            (
                &self.bindings,
                &[Platform::MacOs, Platform::Windows, Platform::Linux],
            ),
            (&self.macos, &[Platform::MacOs]),
            (&self.windows, &[Platform::Windows]),
            (&self.linux, &[Platform::Linux]),
        ];
        for (entries, platforms) in lists {
            for binding in *entries {
                if platforms.iter().any(|platform| {
                    canonical_key(&expand_secondary(&binding.key, *platform)).is_err()
                }) {
                    return Some("keymap preset binding has an invalid key sequence");
                }
                if self.base.is_none() && binding.command.is_none() {
                    return Some("keymap preset binding cannot unbind a key without base");
                }
                if binding
                    .command
                    .as_ref()
                    .is_some_and(|command| command.name.as_ref().is_empty())
                {
                    return Some("keymap preset binding command name is empty");
                }
                if binding
                    .view
                    .as_deref()
                    .is_some_and(|view| view.is_empty() || view.chars().any(char::is_whitespace))
                {
                    return Some("keymap preset binding view is invalid");
                }
                if let Some(context) = &binding.context
                    && (binding.view.is_none() || context.is_empty())
                {
                    return Some("keymap preset binding context requires a view");
                }
            }
        }
        None
    }

    /// Resolve this specification for `platform` against the native `knot`
    /// preset bindings.
    pub fn resolve(&self, knot: &[PresetBinding], platform: Platform) -> KeymapPreset {
        let mut bindings: Vec<(Option<PresetSlot>, PresetBinding)> = if self.base.is_some() {
            knot.iter()
                .cloned()
                .map(|binding| (preset_slot(&binding), binding))
                .collect()
        } else {
            Vec::new()
        };
        let platform_entries = match platform {
            Platform::MacOs => &self.macos,
            Platform::Windows => &self.windows,
            Platform::Linux => &self.linux,
        };
        for entries in [&self.bindings, platform_entries] {
            for entry in entries {
                let expanded = PresetBinding {
                    key: expand_secondary(&entry.key, platform),
                    command: entry.command.clone(),
                    view: entry.view.clone(),
                    context: entry.context.clone(),
                };
                let slot = preset_slot(&expanded);
                if slot.is_some() {
                    bindings.retain(|(existing, _)| *existing != slot);
                }
                if expanded.command.is_some() {
                    bindings.push((slot, expanded));
                }
            }
        }
        KeymapPreset {
            name: self.name.clone(),
            title: self.title.clone(),
            bindings: bindings.into_iter().map(|(_, binding)| binding).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeymapPresetInfo {
    pub name: String,
    pub title: String,
}

/// The extension lifecycle that owns a registration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PresetOwner {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
}

struct Registration {
    id: u64,
    owner: PresetOwner,
    preset: KeymapPreset,
}

pub struct PresetRegistry {
    platform: Platform,
    /// The native Knot preset's bindings.
    knot: Vec<PresetBinding>,
    /// In registration order, so a later index wins.
    registrations: Vec<Registration>,
    next_id: u64,
    /// The selection the installed preset was resolved from.
    applied: Option<String>,
}

impl PresetRegistry {
    /// A registry for `platform` whose native Knot preset binds `knot`.
    pub fn new(knot: Vec<PresetBinding>, platform: Platform) -> Self {
        Self {
            platform,
            knot,
            registrations: Vec::new(),
            next_id: 0,
            applied: None,
        }
    }

    /// Add a validated registration, returning its ID.
    pub fn register(&mut self, owner: PresetOwner, preset: KeymapPreset) -> u64 {
        self.next_id += 1;
        self.registrations.push(Registration {
            id: self.next_id,
            owner,
            preset,
        });
        self.next_id
    }

    /// Resolve `spec` against this registry's native Knot preset and platform,
    /// and register it.
    pub fn register_spec(&mut self, owner: PresetOwner, spec: &KeymapPresetSpec) -> u64 {
        let preset = spec.resolve(&self.knot, self.platform);
        self.register(owner, preset)
    }

    /// Remove an owned registration; false when it is not live.
    pub fn unregister(&mut self, owner: PresetOwner, id: u64) -> bool {
        let before = self.registrations.len();
        self.registrations
            .retain(|registration| registration.id != id || registration.owner != owner);
        self.registrations.len() != before
    }

    pub fn remove_lifecycle(&mut self, owner: PresetOwner) {
        self.registrations
            .retain(|registration| registration.owner != owner);
    }

    /// The preset `name` selects: the native Knot preset or the latest
    /// registration of the name.
    pub fn get(&self, name: &str) -> Option<KeymapPreset> {
        if name == KNOT_PRESET {
            return Some(KeymapPreset {
                name: KNOT_PRESET.into(),
                title: "Knot".into(),
                bindings: self.knot.clone(),
            });
        }
        self.registrations
            .iter()
            .rev()
            .map(|registration| &registration.preset)
            .find(|preset| preset.name == name)
            .cloned()
    }

    /// Knot and each registered name's effective preset, sorted by name.
    pub fn list(&self) -> Vec<KeymapPresetInfo> {
        let mut presets = BTreeMap::from([(KNOT_PRESET.to_owned(), "Knot".to_owned())]);
        for registration in &self.registrations {
            presets.insert(
                registration.preset.name.clone(),
                registration.preset.title.clone(),
            );
        }
        presets
            .into_iter()
            .map(|(name, title)| KeymapPresetInfo { name, title })
            .collect()
    }

    /// The title of the installed preset.
    pub fn applied_title(&self) -> String {
        self.applied
            .as_deref()
            .and_then(|name| self.get(name))
            .or_else(|| self.get(KNOT_PRESET))
            .map(|preset| preset.title)
            .unwrap_or_default()
    }

    /// Select `selection` and return the bindings it names, falling back to
    /// Knot, with the platform's terminal pass-through; nothing when it is already selected and `force` is false.
    pub fn select(&mut self, selection: String, force: bool) -> Option<Vec<PresetBinding>> {
        if !force && self.applied.as_ref() == Some(&selection) {
            return None;
        }
        let bindings = self
            .get(&selection)
            .or_else(|| self.get(KNOT_PRESET))
            .map(|preset| preset.bindings)
            .unwrap_or_default();
        let bindings = with_terminal_pass_through(bindings, self.platform);
        self.applied = Some(selection);
        Some(bindings)
    }
}

/// `bindings` with the Windows and Linux terminal pass-through: a global
/// binding whose first keystroke is ctrl with a printable character other
/// than backtick is unbound in terminals, so the shell receives readline and
/// job-control keys, and the terminal copies and pastes with ctrl-shift-c and
/// ctrl-shift-v instead. Named keys such as tab and pageup, and ctrl-`, stay
/// global because shells do not use them, and Go to File keeps its key so the
/// file finder opens from any surface, as in VS Code. macOS is unchanged.
pub fn with_terminal_pass_through(
    mut bindings: Vec<PresetBinding>,
    platform: Platform,
) -> Vec<PresetBinding> {
    if platform == Platform::MacOs {
        return bindings;
    }
    let mut pass_through = bindings
        .iter()
        .filter(|binding| {
            binding.view.is_none()
                && binding
                    .command
                    .as_ref()
                    .is_none_or(|command| command.name.as_ref() != GO_TO_FILE_COMMAND)
                && reaches_the_shell(&binding.key)
        })
        .map(|binding| binding.key.clone())
        .collect::<Vec<_>>();
    pass_through.sort();
    pass_through.dedup();
    bindings.extend(
        pass_through
            .into_iter()
            .map(|key| PresetBinding::new(key, None, Some("terminal"))),
    );
    bindings.push(PresetBinding::new(
        "ctrl-shift-c".into(),
        Some(COPY_COMMAND),
        Some("terminal"),
    ));
    bindings.push(PresetBinding::new(
        "ctrl-shift-v".into(),
        Some(PASTE_COMMAND),
        Some("terminal"),
    ));
    bindings
}

/// Whether a binding's first keystroke is one a shell reads: plain ctrl with
/// a printable character other than backtick.
fn reaches_the_shell(key: &str) -> bool {
    key.split_whitespace()
        .next()
        .and_then(|stroke| Keystroke::parse(stroke).ok())
        .is_some_and(|stroke| {
            let mut characters = stroke.key.chars();
            stroke.modifiers == Modifiers::control()
                && characters
                    .next()
                    .is_some_and(|key| key != '`' && key != '~')
                && characters.next().is_none()
        })
}

/// The operating system whose conventions a preset follows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Platform {
    MacOs,
    Windows,
    Linux,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}
