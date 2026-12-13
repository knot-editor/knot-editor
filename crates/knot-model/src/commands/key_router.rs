//! Matching typed keystrokes against the keymap, one key at a time.
//!
//! A key that begins a binding resolving to a command where it was typed is
//! held as pending; a key no such binding begins is delivered natively, as
//! text or to the focused view's own key handling. A sequence that stops
//! matching runs its longest bound prefix, or delivers its first key
//! natively, then routes the rest again. Whoever owns the router flushes a
//! pending sequence after [`KeyRouter::timeout`].
//!
//! A modifier tap is never delivered natively: one that no binding continues
//! from the pending keys is ignored, and one a failed sequence leaves is
//! dropped.

use std::time::Duration;

use crate::keys::Keystroke;

use knot_protocol::Command;

/// How long a pending sequence waits for its next key.
pub const SEQUENCE_TIMEOUT: Duration = Duration::from_secs(1);

/// How long a pending sequence waits for its next key after a modifier tap,
/// so that two unrelated taps do not make a `shift shift`.
pub const TAP_SEQUENCE_TIMEOUT: Duration = Duration::from_millis(400);

/// How typed keystrokes match the bindings that resolve to a command where
/// they were typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TypedMatch {
    /// The command of a binding of exactly these keystrokes.
    pub exact: Option<Command>,
    /// Whether a longer binding begins with them.
    pub longer: bool,
}

/// What routing a key asks of the window, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyAction {
    Run(Command),
    /// Deliver the keystroke as if no binding existed.
    Native(Keystroke),
}

#[derive(Default)]
pub struct KeyRouter {
    pending: Vec<Keystroke>,
}

impl KeyRouter {
    pub fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    /// How long the pending sequence waits for its next key.
    pub fn timeout(&self) -> Duration {
        match self.pending.last() {
            Some(last) if last.is_modifier_tap() => TAP_SEQUENCE_TIMEOUT,
            _ => SEQUENCE_TIMEOUT,
        }
    }

    /// Drop a pending sequence, as when focus moves elsewhere.
    pub fn clear(&mut self) {
        self.pending.clear();
    }

    /// Route a typed key. `matches` reports how keystrokes match the
    /// keymap where the key was typed.
    pub fn key(
        &mut self,
        keystroke: Keystroke,
        matches: impl Fn(&[Keystroke]) -> TypedMatch,
    ) -> Vec<KeyAction> {
        let tap = keystroke.is_modifier_tap();
        self.pending.push(keystroke);
        if tap {
            let typed = matches(&self.pending);
            if typed.exact.is_none() && !typed.longer {
                self.pending.pop();
                return Vec::new();
            }
        }
        self.settle(&matches, false)
    }

    /// Resolve a pending sequence whose next key never came.
    pub fn flush(&mut self, matches: impl Fn(&[Keystroke]) -> TypedMatch) -> Vec<KeyAction> {
        self.settle(&matches, true)
    }

    fn settle(
        &mut self,
        matches: &impl Fn(&[Keystroke]) -> TypedMatch,
        flushing: bool,
    ) -> Vec<KeyAction> {
        let mut actions = Vec::new();
        while !self.pending.is_empty() {
            let typed = matches(&self.pending);
            if typed.longer && !flushing {
                break;
            }
            if let Some(command) = typed.exact {
                actions.push(KeyAction::Run(command));
                self.pending.clear();
                break;
            }
            // The sequence cannot complete: run its longest bound prefix,
            // or deliver its first key, and route what follows again.
            let prefix = (1..self.pending.len())
                .rev()
                .find_map(|length| Some((length, matches(&self.pending[..length]).exact?)));
            match prefix {
                Some((length, command)) => {
                    actions.push(KeyAction::Run(command));
                    self.pending.drain(..length);
                }
                None => {
                    let first = self.pending.remove(0);
                    if !first.is_modifier_tap() {
                        actions.push(KeyAction::Native(first));
                    }
                }
            }
        }
        actions
    }
}

#[cfg(test)]
mod tests;
