//! The transient message a window shows for a command's outcome.
//!
//! A window holds at most one message. A new one replaces the current one,
//! and each carries a generation, so a timeout that was scheduled for an
//! older message finds it gone and does nothing.

/// Where a window paints its message.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Placement {
    #[default]
    StatusBar,
    Editor,
    Off,
}

impl Placement {
    /// The placement `messages.placement` names; `StatusBar` for an unknown
    /// value.
    pub fn parse(name: &str) -> Self {
        match name {
            "editor" => Self::Editor,
            "off" => Self::Off,
            _ => Self::StatusBar,
        }
    }
}

/// A window's current message, if any.
#[derive(Debug, Default)]
pub struct MessageSlot {
    current: Option<String>,
    generation: u64,
}

impl MessageSlot {
    /// Replace the current message and return the generation its timeout
    /// must present to hide it.
    pub fn show(&mut self, text: String) -> u64 {
        self.generation += 1;
        self.current = Some(text);
        self.generation
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// Hide the message of `generation`; a later message stays. Returns
    /// whether anything changed.
    pub fn expire(&mut self, generation: u64) -> bool {
        if self.generation != generation || self.current.is_none() {
            return false;
        }
        self.current = None;
        true
    }

    /// Hide the message whatever its generation.
    pub fn clear(&mut self) {
        self.current = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_message_replaces_the_current_one() {
        let mut slot = MessageSlot::default();
        assert_eq!(slot.current(), None);
        slot.show("one".into());
        slot.show("two".into());
        assert_eq!(slot.current(), Some("two"));
    }

    #[test]
    fn expiry_hides_only_the_message_of_its_generation() {
        let mut slot = MessageSlot::default();
        let first = slot.show("one".into());
        let second = slot.show("two".into());
        assert!(!slot.expire(first));
        assert_eq!(slot.current(), Some("two"));
        assert!(slot.expire(second));
        assert_eq!(slot.current(), None);
        assert!(!slot.expire(second));
    }

    #[test]
    fn clear_hides_the_message() {
        let mut slot = MessageSlot::default();
        slot.show("one".into());
        slot.clear();
        assert_eq!(slot.current(), None);
    }

    #[test]
    fn placement_names_parse_and_unknown_is_the_status_bar() {
        assert_eq!(Placement::parse("editor"), Placement::Editor);
        assert_eq!(Placement::parse("off"), Placement::Off);
        assert_eq!(Placement::parse("statusBar"), Placement::StatusBar);
        assert_eq!(Placement::parse("nope"), Placement::StatusBar);
    }
}
