//! Knot editor. On Windows it is a GUI-subsystem program with no console; the
//! `knot-cli` launcher serves the command line.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    knot::run(gpui_platform::application, knot_app::packages());
}
