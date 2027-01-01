//! The terminal tool window that test fixtures register.

/// The Terminal container tool window, which the test fixtures register as
/// `@knot/chrome` does.
pub(crate) use knot_model::workbench::TERMINAL_CONTAINER as TERMINAL_TOOL_ID;

/// The slot the test Terminal window docks in.
pub(crate) const TERMINAL_SLOT: crate::app::workbench::Slot =
    crate::app::workbench::Slot::BottomLeft;
