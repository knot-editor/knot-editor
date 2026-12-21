//! Menu items that extensions add to the context menus and the application
//! menu bar, and the menu a surface shows from them.
//!
//! An item names a command, so the registry holds no menu contents of its
//! own. Items belong to the lifecycle that added them. A context menu item
//! may be scoped to a view kind and a key context by the keymap's rule: a
//! scoped item shows only where the surface has that kind and, when it names
//! one, that live context. It may also carry a command condition, and shows
//! only where that holds.

use knot_protocol::{CommandArgumentValue, ExtensionId, ExtensionLifecycleId};
use serde::Deserialize;

use crate::commands::condition::{Condition, ContextScope};

/// Where an item can be added.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuLocation {
    /// The right-click menu of a tab header.
    Tab,
    /// The right-click menu inside a surface.
    Content,
    /// Appended to the menu of a tab or tree row that stands for a resource.
    Resource,
    MenubarFile,
    MenubarEdit,
    MenubarView,
    MenubarGo,
}

impl MenuLocation {
    /// The location a name selects.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "tab" => Self::Tab,
            "content" => Self::Content,
            "resource" => Self::Resource,
            "menubar.file" => Self::MenubarFile,
            "menubar.edit" => Self::MenubarEdit,
            "menubar.view" => Self::MenubarView,
            "menubar.go" => Self::MenubarGo,
            _ => return None,
        })
    }

    /// Whether the location is in the application menu bar, which is global
    /// and so takes no scope.
    pub fn is_menubar(self) -> bool {
        !matches!(self, Self::Tab | Self::Content | Self::Resource)
    }
}

/// A command a menu runs, with what it shows and where it sits.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MenuItem {
    pub command: String,
    #[serde(default = "no_arguments")]
    pub arguments: CommandArgumentValue,
    /// Items of one group sit together, groups in alphabetical order and
    /// ungrouped items last, with a separator between groups.
    #[serde(default)]
    pub group: Option<String>,
    /// Within a group, lower values come first.
    #[serde(default)]
    pub order: i64,
    /// The view kind a surface must have.
    #[serde(default)]
    pub view: Option<String>,
    /// A key context the surface must have; only with a view.
    #[serde(default)]
    pub context: Option<String>,
    /// Condition terms, as a command's `when`, that must hold for the
    /// surface.
    #[serde(default, deserialize_with = "condition")]
    pub when: Condition,
}

fn no_arguments() -> CommandArgumentValue {
    CommandArgumentValue::Null
}

fn condition<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Condition, D::Error> {
    let terms = Vec::<String>::deserialize(deserializer)?;
    Condition::parse(&terms).map_err(serde::de::Error::custom)
}

impl MenuItem {
    /// Whether the item may be added at `location`.
    pub fn validate(&self, location: MenuLocation) -> Result<(), MenuError> {
        if self.command.is_empty() {
            return Err(MenuError::Command);
        }
        if location.is_menubar()
            && (self.view.is_some() || self.context.is_some() || !self.when.is_empty())
        {
            return Err(MenuError::MenubarScope);
        }
        if self.context.as_deref().is_some_and(str::is_empty)
            || (self.context.is_some() && self.view.is_none())
        {
            return Err(MenuError::Context);
        }
        Ok(())
    }
}

/// Why an item cannot be added.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuError {
    /// The command name is empty.
    Command,
    /// A menu bar item names a view, a context, or a condition.
    MenubarScope,
    /// A context without a view.
    Context,
}

/// The lifecycle that owns an item.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MenuOwner {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
}

/// A surface a menu opens on: its view kind and live key contexts, and what
/// items' conditions are evaluated against, without which an item with a
/// condition does not show. When given, it also decides whose items show.
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuScope<'a> {
    pub view: Option<&'a str>,
    pub contexts: &'a [&'a str],
    pub condition: Option<&'a ContextScope>,
}

struct Registration {
    id: u64,
    owner: MenuOwner,
    location: MenuLocation,
    item: MenuItem,
}

/// What a menu shows for a command: its title and optional icon.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandLabel {
    pub title: String,
    pub icon: Option<String>,
}

/// An item a menu shows, with its label resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuEntry {
    pub title: String,
    pub icon: Option<String>,
    pub command: String,
    pub arguments: CommandArgumentValue,
}

#[derive(Default)]
pub struct MenuRegistry {
    registrations: Vec<Registration>,
    next_id: u64,
}

impl MenuRegistry {
    /// Add `item` at `location`, returning the registration's ID.
    pub fn add(
        &mut self,
        owner: MenuOwner,
        location: MenuLocation,
        item: MenuItem,
    ) -> Result<u64, MenuError> {
        item.validate(location)?;
        self.next_id += 1;
        self.registrations.push(Registration {
            id: self.next_id,
            owner,
            location,
            item,
        });
        Ok(self.next_id)
    }

    /// Remove an owned item; false when it is not live.
    pub fn remove(&mut self, owner: MenuOwner, id: u64) -> bool {
        let before = self.registrations.len();
        self.registrations
            .retain(|registration| registration.id != id || registration.owner != owner);
        self.registrations.len() != before
    }

    pub fn remove_lifecycle(&mut self, extension: ExtensionId, lifecycle: ExtensionLifecycleId) {
        let owner = MenuOwner {
            extension,
            lifecycle,
        };
        self.registrations
            .retain(|registration| registration.owner != owner);
    }

    /// The groups of a menu at `location` for a surface in `scope`, in
    /// display order; a separator sits between groups. `label` gives an
    /// item's label from its command.
    pub fn groups(
        &self,
        location: MenuLocation,
        scope: MenuScope<'_>,
        label: impl Fn(&str) -> CommandLabel,
    ) -> Vec<Vec<MenuEntry>> {
        let mut groups: Vec<(Option<String>, Vec<MenuEntry>)> = Vec::new();
        for (group, entry) in self.entries(location, scope, label) {
            match groups.last_mut() {
                Some((last, entries)) if *last == group => entries.push(entry),
                _ => groups.push((group, vec![entry])),
            }
        }
        groups.into_iter().map(|(_, entries)| entries).collect()
    }

    /// The items of a menu at `location` for a surface in `scope`, each with
    /// its group, in display order.
    pub fn entries(
        &self,
        location: MenuLocation,
        scope: MenuScope<'_>,
        label: impl Fn(&str) -> CommandLabel,
    ) -> Vec<(Option<String>, MenuEntry)> {
        let mut items = self
            .registrations
            .iter()
            .filter(|registration| {
                registration.location == location
                    && applies(&registration.item, scope)
                    && scope.condition.is_none_or(|context| {
                        context.admits(Some(knot_protocol::ExtensionKey::new(
                            registration.owner.extension,
                            registration.owner.lifecycle,
                        )))
                    })
            })
            .map(|registration| {
                let item = &registration.item;
                (item, label(&item.command))
            })
            .collect::<Vec<_>>();
        items.sort_by(|(a, a_label), (b, b_label)| {
            (a.group.is_none(), &a.group, a.order, &a_label.title).cmp(&(
                b.group.is_none(),
                &b.group,
                b.order,
                &b_label.title,
            ))
        });
        items
            .into_iter()
            .map(|(item, label)| {
                let entry = MenuEntry {
                    title: label.title,
                    icon: label.icon,
                    command: item.command.clone(),
                    arguments: item.arguments.clone(),
                };
                (item.group.clone(), entry)
            })
            .collect()
    }
}

/// The keymap's scope rule: an item names the view kind it needs, and a key
/// context that the surface must hold; and its condition holds.
fn applies(item: &MenuItem, scope: MenuScope<'_>) -> bool {
    (item.when.is_empty()
        || scope
            .condition
            .is_some_and(|context| item.when.holds(context)))
        && item
            .view
            .as_deref()
            .is_none_or(|view| scope.view == Some(view))
        && item
            .context
            .as_deref()
            .is_none_or(|context| scope.contexts.contains(&context))
}

#[cfg(test)]
mod tests;
