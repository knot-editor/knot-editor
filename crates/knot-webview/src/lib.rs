//! Native web pages placed as child views of an application window.
//!
//! A [`Page`] is the system web engine's view, attached to a window through
//! its raw handle and placed in window coordinates. Its script talks to the
//! application only through the bridge: the page's global `knot` posts JSON
//! messages out and receives JSON messages in. The page tells the application
//! when its bridge is ready after each load; messages sent before then would
//! reach the previous document, so the application holds them until it is.

use std::fmt;

use raw_window_handle::HasWindowHandle;

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod native;

/// The page's side of the bridge, run at the start of every document.
///
/// Messages delivered before the page listens wait until it does.
pub const BRIDGE: &str = r#"(() => {
  const ipc = window.ipc;
  const listeners = new Set();
  const waiting = [];
  const deliver = (message) => {
    for (const listener of [...listeners]) {
      try { listener(message); } catch (error) { setTimeout(() => { throw error; }); }
    }
  };
  Object.defineProperty(window, "knot", { value: Object.freeze({
    post(message) {
      const text = JSON.stringify({ message });
      if (text !== "{}") ipc.postMessage(text);
    },
    onMessage(listener) {
      if (typeof listener !== "function") throw new TypeError("onMessage requires a listener");
      listeners.add(listener);
      for (const message of waiting.splice(0)) deliver(message);
      return () => listeners.delete(listener);
    },
  }) });
  Object.defineProperty(window, "__knotDeliver", {
    value: (message) => { if (listeners.size > 0) deliver(message); else waiting.push(message); },
  });
  ipc.postMessage(JSON.stringify({ ready: true }));
})();"#;

/// What a page's bridge reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageEvent {
    /// A new document's bridge is ready for messages.
    Ready,
    /// A message the page posted, as JSON text.
    Message(String),
    /// The user clicked in the page, which now holds the keyboard.
    Clicked,
    /// The page tried to navigate to this address; it stayed where it is.
    Link(String),
}

/// Where and how a page is served: its document comes over a custom scheme
/// with a content security policy, and it may not navigate anywhere else.
#[derive(Clone, Copy, Debug)]
pub struct Origin {
    /// The custom scheme the engine routes to the application.
    pub scheme: &'static str,
    /// The address of the page's own document.
    pub url: &'static str,
    /// The content security policy header the document carries.
    pub content_security_policy: &'static str,
    /// Whether a navigation to an address is the page's own document, which
    /// is allowed; any other becomes a [`PageEvent::Link`].
    pub is_page: fn(&str) -> bool,
}

/// What a lookup finds: bytes and a content type, or none.
pub type Found = Option<(Vec<u8>, &'static str)>;

/// Finds the file a request path names and passes it to the reply, possibly
/// later and from another thread. The path is the URL's path, still
/// percent-encoded.
pub type Assets = std::sync::Arc<dyn Fn(&str, Box<dyn FnOnce(Found) + Send>) + Send + Sync>;

/// The bridge report an IPC body carries; none for a body the bridge did not
/// write.
pub fn page_event(body: &str) -> Option<PageEvent> {
    let serde_json::Value::Object(mut fields) = serde_json::from_str(body).ok()? else {
        return None;
    };
    if let Some(message) = fields.remove("message") {
        return Some(PageEvent::Message(message.to_string()));
    }
    (fields.get("ready") == Some(&serde_json::Value::Bool(true))).then_some(PageEvent::Ready)
}

/// The script that hands `message`, JSON text, to the page's listeners; none
/// when `message` is not JSON.
pub fn deliver_script(message: &str) -> Option<String> {
    let message: serde_json::Value = serde_json::from_str(message).ok()?;
    Some(format!("window.__knotDeliver({message})"))
}

/// Let the engine's event loop run, on platforms where it needs the
/// application's loop to drive it. The application calls it regularly.
pub fn pump() {
    #[cfg(target_os = "linux")]
    native::pump();
}

/// The modifier keys held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    /// The command key on macOS, the windows key on Windows, super on Linux.
    pub platform: bool,
}

/// A key press that reaches a page, and the native event it came from, which
/// [`Page::replay`] can hand to the page again.
#[derive(Clone, Debug)]
pub struct Key {
    /// The printed key, such as `s`; named keys are lowercase, like `tab` and
    /// `enter`.
    pub key: String,
    /// The text the press types, when it types any.
    pub key_char: Option<String>,
    pub modifiers: Modifiers,
    #[cfg(target_os = "macos")]
    event: Option<objc2::rc::Retained<objc2_app_kit::NSEvent>>,
}

impl Key {
    /// A key without a native event, which cannot be replayed.
    pub fn new(key: impl Into<String>, key_char: Option<String>, modifiers: Modifiers) -> Self {
        Self {
            key: key.into(),
            key_char,
            modifiers,
            #[cfg(target_os = "macos")]
            event: None,
        }
    }
}

/// An editing command a page carries out on its own content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Cut,
    Copy,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

impl Edit {
    /// The script that does it in a page, for engines without a native
    /// command.
    fn script(self) -> &'static str {
        match self {
            Self::Cut => r#"document.execCommand("cut")"#,
            Self::Copy => r#"document.execCommand("copy")"#,
            Self::Paste => r#"document.execCommand("paste")"#,
            Self::SelectAll => r#"document.execCommand("selectAll")"#,
            Self::Undo => r#"document.execCommand("undo")"#,
            Self::Redo => r#"document.execCommand("redo")"#,
        }
    }
}

/// A rectangle in window coordinates, in logical pixels from the top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    fn right(self) -> f64 {
        self.x + self.width
    }

    fn bottom(self) -> f64 {
        self.y + self.height
    }

    fn intersect(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        (right > x && bottom > y).then_some(Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        })
    }
}

/// Which corners of a page are rounded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Corners {
    pub top_left: bool,
    pub top_right: bool,
    pub bottom_right: bool,
    pub bottom_left: bool,
}

/// Where a page shows: its rectangle, and the corners it rounds by `radius`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub rect: Rect,
    pub corners: Corners,
    pub radius: f64,
}

/// The frame of a page laid out at `bounds` and shown only within `clip`, on
/// a card whose inside is `card` with corners rounded by `radius`. The page
/// rounds the corners it shares with the card. None when nothing of it shows.
pub fn frame(bounds: Rect, clip: Rect, card: Option<Rect>, radius: f64) -> Option<Frame> {
    let rect = bounds.intersect(clip)?;
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    let corners = card.map_or_else(Corners::default, |card| {
        let left = near(rect.x, card.x);
        let right = near(rect.right(), card.right());
        let top = near(rect.y, card.y);
        let bottom = near(rect.bottom(), card.bottom());
        Corners {
            top_left: top && left,
            top_right: top && right,
            bottom_right: bottom && right,
            bottom_left: bottom && left,
        }
    });
    Some(Frame {
        rect,
        corners,
        radius: radius.max(0.),
    })
}

/// Whether a page shown in `page` is covered by any of `overlays`, elements
/// the application draws above it, which a native page would hide.
pub fn covered(page: Rect, overlays: impl IntoIterator<Item = Rect>) -> bool {
    overlays
        .into_iter()
        .any(|overlay| page.intersect(overlay).is_some())
}

/// What a page shows while overlays may cover it: the live page, or the
/// snapshot `I` of it taken as an overlay arrived. The live page shows until
/// the snapshot arrives, so the snapshot shows the page as it was.
#[derive(Debug)]
pub struct Cover<I> {
    state: CoverState<I>,
}

impl<I> Default for Cover<I> {
    fn default() -> Self {
        Self {
            state: CoverState::Live,
        }
    }
}

#[derive(Debug)]
enum CoverState<I> {
    Live,
    Waiting,
    /// None when the engine could not take one: nothing shows.
    Snapshot(Option<I>),
}

/// What a frame paints in a page's place.
#[derive(Debug, PartialEq, Eq)]
pub enum Paint<I> {
    /// The live page.
    Live,
    /// The live page, and a snapshot of it is to be taken now.
    Snapshot,
    /// The snapshot instead of the live page; none paints nothing there.
    Covered(Option<I>),
}

impl<I: Clone> Cover<I> {
    /// What the frame paints, given whether an overlay covers the page.
    /// Uncovered, the page forgets its snapshot, so the next overlay takes a
    /// fresh one.
    pub fn paint(&mut self, covered: bool) -> Paint<I> {
        if !covered {
            self.state = CoverState::Live;
            return Paint::Live;
        }
        match &self.state {
            CoverState::Live => {
                self.state = CoverState::Waiting;
                Paint::Snapshot
            }
            CoverState::Waiting => Paint::Live,
            CoverState::Snapshot(image) => Paint::Covered(image.clone()),
        }
    }

    /// A snapshot arrived; false when the page no longer waits for one.
    pub fn arrived(&mut self, image: Option<I>) -> bool {
        if !matches!(self.state, CoverState::Waiting) {
            return false;
        }
        self.state = CoverState::Snapshot(image);
        true
    }
}

/// A picture of a page, encoded as its engine takes it.
#[derive(Debug)]
pub struct Snapshot {
    pub bytes: Vec<u8>,
    pub format: SnapshotFormat,
}

/// The encoding of a [`Snapshot`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotFormat {
    Tiff,
    Png,
}

/// Why a page could not be created.
#[derive(Debug)]
pub enum Error {
    /// The parent has no native window, as in tests.
    NoWindow,
    /// The platform has no web engine Knot supports.
    Unsupported,
    /// The window runs on Wayland, where native child views cannot be placed.
    Wayland,
    /// The web engine refused to create the page.
    Engine(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWindow => f.write_str("no native window"),
            Self::Unsupported => f.write_str("web views are not supported on this platform"),
            Self::Wayland => f.write_str("web views are not supported on Wayland yet"),
            Self::Engine(message) => write!(f, "web engine error: {message}"),
        }
    }
}

impl std::error::Error for Error {}

/// A native page in a window. It starts hidden, and dropping it removes it.
pub struct Page {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    inner: native::Page,
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    never: std::convert::Infallible,
}

impl Page {
    /// Create a page showing `html` as a child of `parent`; `on_event`
    /// receives the page's reports on the main thread, from inside the
    /// engine's callback. While the page holds the keyboard, `on_key` sees
    /// each key before the page does, and a key it claims never reaches the
    /// page. Other paths of the page's address are answered from `assets`.
    /// `script` runs in every document after the bridge.
    pub fn new(
        parent: &impl HasWindowHandle,
        origin: Origin,
        script: &str,
        html: &str,
        assets: Assets,
        on_event: impl Fn(PageEvent) + 'static,
        on_key: impl Fn(&Key) -> bool + 'static,
    ) -> Result<Self, Error> {
        parent.window_handle().map_err(|_| Error::NoWindow)?;
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            Ok(Self {
                inner: native::Page::new(parent, origin, script, html, assets, on_event, on_key)?,
            })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = (origin, script, html, assets, on_event, on_key);
            Err(Error::Unsupported)
        }
    }

    /// Replace the document with `html`.
    pub fn load_html(&self, html: &str) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.inner.load_html(html);
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = html;
            match self.never {}
        }
    }

    /// Run `script` in the current document.
    pub fn evaluate(&self, script: &str) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.inner.evaluate(script);
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = script;
            match self.never {}
        }
    }

    /// Scale the page's content by `factor`.
    pub fn set_zoom(&self, factor: f64) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.inner.set_zoom(factor);
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = factor;
            match self.never {}
        }
    }

    /// Give the page the keyboard.
    pub fn focus(&self) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.inner.focus();
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        match self.never {}
    }

    /// Give the keyboard back to the window the page is in.
    pub fn blur(&self) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.inner.blur();
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        match self.never {}
    }

    /// Carry out an editing command on the page's content.
    pub fn edit(&self, edit: Edit) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.inner.edit(edit);
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = edit;
            match self.never {}
        }
    }

    /// Hand a key the page's `on_key` claimed to the page after all.
    pub fn replay(&self, key: &Key) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.inner.replay(key);
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = key;
            match self.never {}
        }
    }

    /// Take a picture of the visible page; `done` receives it on the main
    /// thread, from inside the engine's callback, or none when the engine
    /// cannot take one.
    pub fn snapshot(&self, done: impl FnOnce(Option<Snapshot>) + 'static) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.inner.snapshot(done);
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = done;
            match self.never {}
        }
    }

    /// Show the page in `frame`, or hide it. `scale` is the parent window's
    /// scale factor, which X11 children need to place themselves in pixels.
    pub fn show(&self, frame: Option<Frame>, scale: f64) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        self.inner.show(frame, scale);
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = (frame, scale);
            match self.never {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn bridge_reports_parse_into_events() {
        assert_eq!(page_event(r#"{"ready":true}"#), Some(PageEvent::Ready));
        assert_eq!(
            page_event(r#"{"message":{"a":[1,"x"]}}"#),
            Some(PageEvent::Message(r#"{"a":[1,"x"]}"#.to_owned()))
        );
        assert_eq!(
            page_event(r#"{"message":null}"#),
            Some(PageEvent::Message("null".to_owned()))
        );
        for foreign in ["", "garbage", "42", r#"{}"#, r#"{"ready":1}"#, "[1]"] {
            assert_eq!(page_event(foreign), None, "{foreign}");
        }
    }

    #[test]
    fn delivery_scripts_carry_only_json() {
        assert_eq!(
            deliver_script(r#" {"text": "a b"} "#).as_deref(),
            Some("window.__knotDeliver({\"text\":\"a\u{2028}b\"})")
        );
        assert_eq!(deliver_script("1); alert(1"), None);
    }

    #[test]
    fn bridge_posts_through_ipc_and_announces_itself() {
        assert!(BRIDGE.contains("ipc.postMessage(JSON.stringify({ ready: true }))"));
        assert!(BRIDGE.contains("JSON.stringify({ message })"));
        assert!(BRIDGE.contains("\"__knotDeliver\""));
    }

    #[test]
    fn edits_have_scripts_for_engines_without_native_commands() {
        assert_eq!(
            Edit::SelectAll.script(),
            r#"document.execCommand("selectAll")"#
        );
        assert_eq!(Edit::Redo.script(), r#"document.execCommand("redo")"#);
    }

    #[test]
    fn overlays_cover_the_pages_they_intersect() {
        let page = rect(100., 100., 200., 200.);
        assert!(covered(
            page,
            [rect(0., 0., 10., 10.), rect(250., 250., 100., 100.)]
        ));
        // Touching an edge is not covering.
        assert!(!covered(
            page,
            [rect(0., 0., 100., 100.), rect(300., 100., 50., 50.)]
        ));
        assert!(!covered(page, []));
    }

    #[test]
    fn a_covered_page_shows_its_snapshot_once_it_arrives() {
        let mut cover = Cover::default();
        assert_eq!(cover.paint(false), Paint::Live);
        assert_eq!(cover.paint(true), Paint::Snapshot);
        // The live page shows while the snapshot is taken.
        assert_eq!(cover.paint(true), Paint::Live);
        assert!(cover.arrived(Some(1)));
        assert_eq!(cover.paint(true), Paint::Covered(Some(1)));
        assert_eq!(cover.paint(true), Paint::Covered(Some(1)));
        // Uncovered, it goes live and the next overlay takes a fresh one.
        assert_eq!(cover.paint(false), Paint::Live);
        assert_eq!(cover.paint(true), Paint::Snapshot);
        assert!(cover.arrived(None));
        assert_eq!(cover.paint(true), Paint::Covered(None));
    }

    #[test]
    fn a_snapshot_arriving_after_the_overlay_left_is_dropped() {
        let mut cover = Cover::default();
        assert_eq!(cover.paint(true), Paint::Snapshot);
        assert_eq!(cover.paint(false), Paint::Live);
        assert!(!cover.arrived(Some(1)));
        assert_eq!(cover.paint(true), Paint::Snapshot);
    }

    #[test]
    fn frames_clip_to_their_area() {
        let frame = frame(
            rect(10., 10., 100., 100.),
            rect(0., 50., 200., 200.),
            None,
            8.,
        )
        .unwrap();
        assert_eq!(frame.rect, rect(10., 50., 100., 60.));
        assert_eq!(frame.corners, Corners::default());
        assert!(super::frame(rect(0., 0., 10., 10.), rect(20., 20., 5., 5.), None, 0.).is_none());
    }

    #[test]
    fn frames_round_only_the_corners_they_share_with_the_card() {
        let card = rect(0., 0., 300., 200.);
        // The right half below a tab bar: only the bottom right is the card's.
        let frame = frame(rect(150., 30., 150., 170.), card, Some(card), 8.).unwrap();
        assert_eq!(
            frame.corners,
            Corners {
                bottom_right: true,
                ..Corners::default()
            }
        );
        let whole = super::frame(card, card, Some(card), 8.).unwrap();
        assert_eq!(
            whole.corners,
            Corners {
                top_left: true,
                top_right: true,
                bottom_right: true,
                bottom_left: true,
            }
        );
    }
}
