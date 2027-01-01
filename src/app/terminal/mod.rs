//! Native terminal sessions and their views over `knot-terminal`.

pub(super) mod colors;
pub(super) mod input;
pub(super) mod layout;
pub(super) mod links;
pub(super) mod mouse;
mod process;
pub(super) mod session;
#[cfg(all(test, unix))]
mod session_tests;
#[cfg(test)]
mod testing;
pub(super) mod view;
#[cfg(test)]
pub(crate) use testing::{TERMINAL_SLOT, TERMINAL_TOOL_ID};
