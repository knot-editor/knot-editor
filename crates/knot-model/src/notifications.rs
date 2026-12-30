//! Notices the application tells the user without interrupting them, and the
//! history that records them.
//!
//! The store keeps the last [`HISTORY_LIMIT`] notices, each read or unread.
//! A notice is also a popup in each window that should show it; popups are
//! not the history, so hiding one leaves its notice unread.

use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};

use knot_protocol::{NoticeActionInfo, NoticeInfo, WindowTarget, declarations::HostArguments};

use crate::status_bar::StatusCommand;

/// How many notices the history keeps.
pub const HISTORY_LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, HostArguments)]
pub enum Severity {
    #[default]
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

/// Where a window stacks its popups.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Position {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
    TopCenter,
}

impl Position {
    /// The position `notifications.position` names; `BottomRight` for an
    /// unknown value.
    pub fn parse(name: &str) -> Self {
        match name {
            "bottomLeft" => Self::BottomLeft,
            "topRight" => Self::TopRight,
            "topLeft" => Self::TopLeft,
            "topCenter" => Self::TopCenter,
            _ => Self::BottomRight,
        }
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopRight | Self::TopLeft | Self::TopCenter)
    }
}

/// A button on a notice that runs a command.
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub struct NoticeAction {
    pub title: String,
    pub command: StatusCommand,
}

/// A notice's request to also reach the system's notification center while no
/// Knot window is active.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SystemDelivery {
    /// What a click runs in the notice's window, besides showing the window.
    pub command: Option<StatusCommand>,
}

/// The text of a system notification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemText {
    pub title: String,
    pub body: String,
}

/// What a click on a notice's system notification opens.
#[derive(Clone, Debug, PartialEq)]
pub struct SystemClick {
    /// The window to show; the most recently active one when none.
    pub window: Option<String>,
    pub command: Option<StatusCommand>,
}

/// What a caller says when it raises a notice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoticeSpec {
    pub message: String,
    pub title: Option<String>,
    pub severity: Severity,
    /// Whether the popup hides on its own; `info` notices do by default.
    pub auto_dismiss: Option<bool>,
    pub actions: Vec<NoticeAction>,
    /// The window that shows the popup; every window when none.
    pub target: Option<String>,
    /// The package that raised the notice, or Knot for native ones.
    pub source: String,
    /// Whether the notice may reach the system's notification center.
    pub system: Option<SystemDelivery>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub message: String,
    pub title: Option<String>,
    pub severity: Severity,
    pub auto_dismiss: bool,
    pub actions: Vec<NoticeAction>,
    pub target: Option<String>,
    pub source: String,
    pub system: Option<SystemDelivery>,
    pub time: SystemTime,
    pub read: bool,
    /// Whether the popup was closed, or the notice marked read, everywhere.
    closed: bool,
    /// Windows whose popup for this notice timed out.
    hidden_in: HashSet<String>,
}

impl Notice {
    /// The system notification to post for the notice, if it asked for one,
    /// the `notifications.system` setting is `enabled`, and no Knot window is
    /// active.
    pub fn system_text(&self, enabled: bool, knot_active: bool) -> Option<SystemText> {
        (self.system.is_some() && enabled && !knot_active).then(|| SystemText {
            title: self.title.clone().unwrap_or_else(|| self.source.clone()),
            body: self.message.clone(),
        })
    }

    /// What extensions observe of the notice.
    pub fn info(&self) -> NoticeInfo {
        NoticeInfo {
            id: self.id,
            message: self.message.clone(),
            title: self.title.clone(),
            severity: self.severity.name(),
            auto_dismiss: self.auto_dismiss,
            actions: self
                .actions
                .iter()
                .map(|action| NoticeActionInfo {
                    title: action.title.clone(),
                    command: action.command.name.clone(),
                    arguments: action.command.arguments.clone(),
                })
                .collect(),
            target: self.target.clone().map(|window| WindowTarget { window }),
            source: self.source.clone(),
            time: self
                .time
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_millis() as u64),
            read: self.read,
        }
    }
}

/// The popups one window shows.
#[derive(Debug, Default, PartialEq)]
pub struct Popups {
    /// The cards to show, newest first.
    pub shown: Vec<Notice>,
    /// How many more would show but for the limit.
    pub more: usize,
}

#[derive(Default)]
pub struct NotificationStore {
    /// Oldest first.
    notices: Vec<Notice>,
    next_id: u64,
}

impl NotificationStore {
    /// Record a notice, evicting the oldest past the limit, and return its ID.
    pub fn raise(&mut self, spec: NoticeSpec, time: SystemTime) -> u64 {
        self.next_id += 1;
        let auto_dismiss = spec.auto_dismiss.unwrap_or(spec.severity == Severity::Info);
        self.notices.push(Notice {
            id: self.next_id,
            message: spec.message,
            title: spec.title,
            severity: spec.severity,
            auto_dismiss,
            actions: spec.actions,
            target: spec.target,
            source: spec.source,
            system: spec.system,
            time,
            read: false,
            closed: false,
            hidden_in: HashSet::new(),
        });
        if self.notices.len() > HISTORY_LIMIT {
            self.notices.remove(0);
        }
        self.next_id
    }

    /// The history, oldest first.
    pub fn notices(&self) -> &[Notice] {
        &self.notices
    }

    pub fn get(&self, id: u64) -> Option<&Notice> {
        self.notices.iter().find(|notice| notice.id == id)
    }

    pub fn unread(&self) -> usize {
        self.notices.iter().filter(|notice| !notice.read).count()
    }

    /// The unread notices whose system notification runs one of `commands`
    /// when clicked.
    pub fn unread_opening(&self, commands: &[StatusCommand]) -> Vec<u64> {
        self.notices
            .iter()
            .filter(|notice| {
                !notice.read
                    && notice
                        .system
                        .as_ref()
                        .and_then(|system| system.command.as_ref())
                        .is_some_and(|command| commands.contains(command))
            })
            .map(|notice| notice.id)
            .collect()
    }

    /// Mark notices read, which closes their popups; whether any changed.
    pub fn mark_read(&mut self, ids: &[u64]) -> bool {
        let mut changed = false;
        for notice in &mut self.notices {
            if ids.contains(&notice.id) && !(notice.read && notice.closed) {
                notice.read = true;
                notice.closed = true;
                changed = true;
            }
        }
        changed
    }

    /// Mark the notice of a clicked system notification read and return what
    /// the click opens; none when the notice left the history.
    pub fn click_system(&mut self, id: u64) -> Option<SystemClick> {
        let notice = self.get(id)?;
        let click = SystemClick {
            window: notice.target.clone(),
            command: notice
                .system
                .as_ref()
                .and_then(|system| system.command.clone()),
        };
        self.mark_read(&[id]);
        Some(click)
    }

    pub fn mark_all_read(&mut self) -> bool {
        let ids = self
            .notices
            .iter()
            .map(|notice| notice.id)
            .collect::<Vec<_>>();
        self.mark_read(&ids)
    }

    /// Remove a notice from the history; whether it was there.
    pub fn dismiss(&mut self, id: u64) -> bool {
        let before = self.notices.len();
        self.notices.retain(|notice| notice.id != id);
        self.notices.len() != before
    }

    /// Empty the history; whether it had notices.
    pub fn clear(&mut self) -> bool {
        let had = !self.notices.is_empty();
        self.notices.clear();
        had
    }

    /// Hide a notice's popup in one window, as its timeout does, leaving the
    /// notice unread. False when the notice is gone or already hidden there.
    pub fn hide_popup(&mut self, id: u64, window: &str) -> bool {
        self.notices
            .iter_mut()
            .find(|notice| notice.id == id)
            .is_some_and(|notice| notice.hidden_in.insert(window.to_owned()))
    }

    /// The popups `window` shows: notices not yet read or closed, aimed at it
    /// or at every window, not hidden there, newest first, at most `limit` of them.
    pub fn popups(&self, window: &str, limit: usize) -> Popups {
        let mut eligible = self
            .notices
            .iter()
            .rev()
            .filter(|notice| {
                !notice.closed
                    && !notice.hidden_in.contains(window)
                    && notice
                        .target
                        .as_deref()
                        .is_none_or(|target| target == window)
            })
            .cloned()
            .collect::<Vec<_>>();
        let more = eligible.len().saturating_sub(limit);
        eligible.truncate(limit);
        Popups {
            shown: eligible,
            more,
        }
    }
}

#[cfg(test)]
mod tests;
