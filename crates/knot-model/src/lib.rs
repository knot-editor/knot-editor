//! Knot's editor state and policy that need no UI toolkit, scripting runtime,
//! or extension host. Functions take plain data and the models they change,
//! and return results as data; the application shell owns the runtime that
//! drives them, and its globals wrap this crate's plain state.
//!
//! - Text: [`buffer`], [`editor`], [`history`], [`indentation`], [`editing`],
//!   [`diff`], and [`syntax`].
//! - Resources: [`resource`], [`filesystem`], [`open`], [`workspace`], and
//!   [`recovery`].
//! - Input: [`keys`], [`commands`], [`completion`], and [`matching`].
//! - Presentation values: [`style`] and [`theme`].
//! - View state: [`picker`] and [`popup_list`].
//! - Packages: [`extensions`] and [`contracts`].
//! - Layout: [`workbench`] and [`window_layout`].

pub mod breadcrumbs;
pub mod buffer;
pub mod commands;
pub mod completion;
pub mod contracts;
pub mod diff;
pub mod documents;
pub mod editing;
pub mod editor;
pub mod entry;
pub mod extensions;
pub mod file_links;
pub mod files;
pub mod filesystem;
pub mod focus_stops;
pub mod folder_config;
pub mod history;
pub mod icons;
pub mod indentation;
pub mod input_history;
pub mod keys;
pub mod languages;
#[cfg(any(test, feature = "test-support"))]
pub mod large_documents;
pub mod launch;
pub mod launch_socket;
pub mod line_actions;
pub mod links;
pub mod matching;
pub mod menus;
pub mod messages;
pub mod notifications;
pub mod observation;
pub mod open;
pub mod perf;
pub mod picker;
pub mod picker_queries;
pub mod popup_list;
pub mod program_status;
pub mod providers;
pub mod recovery;
pub mod reload;
pub mod resource;
pub mod resource_decorations;
pub mod settings;
mod sqlite;
pub mod state_database;
pub mod status_bar;
pub mod style;
pub mod syntax;
pub mod theme;
pub mod themes;
pub mod tree;
pub mod typography;
pub mod watch;
pub mod web;
pub mod window_layout;
pub mod window_title;
pub mod workbench;
pub mod workspace;
pub mod workspace_trust;
