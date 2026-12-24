//! Knot editor. On Windows it is a GUI-subsystem program with no console; the
//! `knot-cli` launcher serves the command line.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // WebKit's DMA-BUF renderer cannot allocate buffers for a child window
        // under XWayland and leaves it unpainted.
        // SAFETY: `main` has not spawned any threads yet.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    knot::run(gpui_platform::application, knot_app::packages());
}
