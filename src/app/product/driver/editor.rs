//! One window of the product, driving one editor through its key router.
//!
//! A window shows one document's editor focused in a workbench, with or
//! without a native window, and takes keys as the native window would forward
//! them. Each input settles once the window holds no keys and the extension pool has
//! gone quiet. Keys use the [case](crate::test_support::cases) notation.

use crate::app::documents::DocumentDirty;

use gpui::{
    AppContext, Bounds, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext,
    VisualTestContext,
};
use knot_protocol::{Command, CommandArgumentValue, CommandOutcome};
use serde_json::Value;

use super::setup::{headless_window, product_window};
use super::{settle, settle_window};
use crate::app::convert::keystroke_to_gpui;
use crate::app::editor::{CaretShape, Editor, EditorView, Reveal};
use crate::app::keys::Keystroke;
use crate::app::model::{Buffer, BufferModel};
use crate::app::product::{
    ApplicationDocuments, ApplicationProductCommands, DocumentId, KnotWindow,
};
use crate::app::resource::ResourceUri;
use crate::app::settings::{ApplicationSettings, SettingsScope};
use crate::app::status_bar::ApplicationStatusBar;
use crate::app::transient::TransientSurface;
use crate::app::workbench::{SplitDirection, SplitPlacement};
use crate::test_support::cases::{CARET, parse_keys};
use crate::test_support::wait_until;

/// The size a window lays its editor out at, in rows and cells.
const ROWS: usize = 40;
const COLUMNS: usize = 100;

/// One document's editor, driven through its window.
pub struct TestEditor {
    window: Entity<KnotWindow>,
    editor: Entity<Editor>,
    model: Entity<Buffer>,
    document: DocumentId,
    native_window: Option<(gpui::AnyWindowHandle, Entity<EditorView>)>,
}

/// The draws and host requests one key caused.
#[derive(Clone, Debug)]
pub struct Work {
    pub draws: usize,
    pub requests: Vec<&'static str>,
}

impl TestEditor {
    pub(super) fn open(
        text: &str,
        language: Option<&str>,
        selection: (usize, usize),
        cx: &mut TestAppContext,
    ) -> Self {
        let (document, model) = new_document(text, language, cx);
        Self::over(document, model, selection, cx)
    }

    pub(super) fn over(
        document: DocumentId,
        model: Entity<Buffer>,
        selection: (usize, usize),
        cx: &mut TestAppContext,
    ) -> Self {
        let window = headless_window(document, model.clone(), cx);
        let editor = active_editor(&window, cx);
        let test_editor = Self {
            window,
            editor,
            model,
            document,
            native_window: None,
        };
        test_editor.show(selection, cx);
        test_editor
    }

    pub(super) fn windowed(text: &str, cx: &mut TestAppContext) -> Self {
        let (document, model) = new_document(text, None, cx);
        let (window, native_window) = product_window(document, model.clone(), cx);
        let view = active_view(&window, cx);
        let editor = cx.read(|cx| view.read(cx).editor().clone());
        cx.update_window(native_window, |_, native_window, cx| {
            native_window.activate_window();
            editor.update(cx, |editor, cx| {
                editor.set_selection(0, 0, Reveal::Nearest, cx)
            });
            window.update(cx, |window, cx| window.focus_active_editor(cx))
        })
        .unwrap();
        cx.refresh().unwrap();
        let test_editor = Self {
            window,
            editor,
            model,
            document,
            native_window: Some((native_window, view)),
        };
        test_editor.settle(cx);
        test_editor
    }

    /// Show `text` in `language`, or detected, in place of the current
    /// text, with the selection from `anchor` to `caret`, and settle. The
    /// window, document, buffer, and editor are reused, but start over as
    /// fresh ones would: no history, anchors, dirty state, document
    /// settings, scroll, folds, or completion survive.
    pub fn load(
        &mut self,
        text: &str,
        language: Option<&str>,
        selection: (usize, usize),
        cx: &mut TestAppContext,
    ) {
        let documents = cx.read(|cx| cx.global::<ApplicationDocuments>().0.clone());
        self.model.update(cx, |model, cx| {
            model.reset_to_text(text);
            cx.notify();
        });
        cx.update(|cx| {
            crate::app::languages::set_document_language(
                &self.model,
                None,
                language.map(str::to_owned),
                cx,
            );
            let identity = self.model.read(cx).document().expect("a stamped document");
            crate::app::settings::release_document(identity, cx);
        });
        documents.update(cx, |documents, cx| documents.mark_clean(self.document, cx));
        self.editor.update(cx, |editor, cx| editor.reset_state(cx));
        self.show(selection, cx);
    }

    /// Focus the editor, select from `anchor` to `caret`, lay it out, and
    /// settle.
    fn show(&self, (anchor, caret): (usize, usize), cx: &mut TestAppContext) {
        self.window
            .update(cx, |window, cx| window.focus_active_surface(cx));
        self.select(anchor, caret, cx);
        self.lay_out(ROWS, COLUMNS, cx);
        self.settle(cx);
    }

    /// Run until the window holds no keys and every package is quiet.
    pub fn settle(&self, cx: &mut TestAppContext) {
        settle_window(&self.window, cx);
    }

    /// Press `keys` without waiting between them, as fast typing arrives,
    /// then settle. A command that waits on input, such as a picker or a
    /// prompt, keeps its package busy, so keys that open one go through
    /// [`Self::press_unsettled`] instead.
    pub fn press(&self, keys: &str, cx: &mut TestAppContext) {
        self.press_unsettled(keys, cx);
        self.settle(cx);
    }

    /// Press `keys` and return at once, for keys that leave a command
    /// waiting on input. An input whose caller watches the field answers
    /// each key before the next, as a person typing leaves time for it.
    pub fn press_unsettled(&self, keys: &str, cx: &mut TestAppContext) {
        for key in parse_keys(keys) {
            super::assert_portable_key(&key);
            self.wait_for_input_feedback(cx);
            let keystroke = Keystroke::parse(&key).unwrap();
            match &self.native_window {
                Some((native_window, _)) => {
                    cx.dispatch_keystroke(*native_window, keystroke_to_gpui(&keystroke))
                }
                None => self
                    .window
                    .update(cx, |window, cx| window.press_key(keystroke, cx)),
            }
        }
    }

    /// Let the key hold's timeout pass, so keys pressed next reach the
    /// window although the command that holds them is still running.
    pub fn outlast_key_hold(&self, cx: &mut TestAppContext) {
        cx.executor()
            .advance_clock(super::super::key_hold::KEY_HOLD_TIMEOUT);
        settle(cx);
        assert!(!cx.read(|cx| self.window.read(cx).holds_keys()));
    }

    /// Wait until no command holds the keys and a watched input has
    /// answered its current text.
    fn wait_for_input_feedback(&self, cx: &mut TestAppContext) {
        wait_until(cx, |cx| {
            cx.read(|cx| {
                let window = self.window.read(cx);
                let input = match window.transient.as_ref().and_then(|t| t.surface.as_ref()) {
                    Some(TransientSurface::Input(input)) => Some(input),
                    _ => None,
                };
                match input {
                    Some(input) => !input.read(cx).awaiting_feedback(cx),
                    None => !window.holds_keys(),
                }
            })
        });
    }

    /// Type `text` into the window's focused input, such as a picker's.
    pub fn type_input(&self, text: &str, cx: &mut TestAppContext) {
        let (native_window, _) = self
            .native_window
            .as_ref()
            .expect("typed input needs a window");
        let native_window = *native_window;
        cx.simulate_input(native_window, text);
    }

    /// Run the command `name` without arguments against the focused
    /// surface, settle, and require that it completed.
    pub fn run_command(&self, name: &str, cx: &mut TestAppContext) {
        self.run_commands_at_once(&[name], cx);
    }

    /// Start the commands `names` without arguments against the focused
    /// surface, all before any runs, then settle and require that each
    /// completed.
    pub fn run_commands_at_once(&self, names: &[&str], cx: &mut TestAppContext) {
        let mut executions = names
            .iter()
            .map(|name| {
                let target = self
                    .window
                    .update(cx, |window, cx| window.capture_command_target(cx));
                cx.update(|cx| {
                    let dispatcher = cx.global::<ApplicationProductCommands>().0.clone();
                    dispatcher.update(cx, |dispatcher, cx| {
                        dispatcher.dispatch(
                            Command {
                                name: (*name).into(),
                                arguments: CommandArgumentValue::Null,
                            },
                            target,
                            cx,
                        )
                    })
                })
            })
            .collect::<Vec<_>>();
        self.settle(cx);
        for (name, execution) in names.iter().zip(&mut executions) {
            assert_eq!(
                execution.completion.try_recv(),
                Ok(CommandOutcome::Completed),
                "{name}"
            );
        }
    }

    /// Lay the editor out `rows` rows tall and `columns` cells wide, as a
    /// window would.
    pub fn lay_out(&self, rows: usize, columns: usize, cx: &mut TestAppContext) {
        self.editor.update(cx, |editor, cx| {
            editor.lay_out_for_test(rows as f32, columns, cx)
        });
    }

    /// Select from `anchor` to `caret`.
    pub fn select(&self, anchor: usize, caret: usize, cx: &mut TestAppContext) {
        self.editor.update(cx, |editor, cx| {
            editor.set_selection(anchor, caret, Reveal::Nearest, cx)
        });
    }

    /// The document's text with `‸` at the caret, or at both ends of a
    /// selection.
    pub fn marked(&self, cx: &mut TestAppContext) -> String {
        cx.read(|cx| {
            let mut text = self.model.read(cx).text();
            let (anchor, caret) = self.editor.read(cx).selection(cx);
            text.insert(anchor.max(caret), CARET);
            if anchor != caret {
                text.insert(anchor.min(caret), CARET);
            }
            text
        })
    }

    /// The caret's byte offset.
    pub fn caret(&self, cx: &mut TestAppContext) -> usize {
        cx.read(|cx| self.editor.read(cx).selection(cx).1)
    }

    /// The line holding the byte `offset`.
    pub fn line_of(&self, offset: usize, cx: &mut TestAppContext) -> usize {
        cx.read(|cx| {
            let model = self.model.read(cx);
            (0..model.line_count())
                .rev()
                .find(|line| model.line_range(*line).start <= offset)
                .unwrap()
        })
    }

    /// The key contexts packages set on the editor.
    pub fn contexts(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.read(|cx| editor_contexts(&self.editor, cx))
    }

    /// The caret's shape: `bar`, `block`, or `underline`.
    pub fn caret_shape(&self, cx: &mut TestAppContext) -> &'static str {
        match cx.read(|cx| self.editor.read(cx).caret_shape()) {
            CaretShape::Bar => "bar",
            CaretShape::Block => "block",
            CaretShape::Underline => "underline",
        }
    }

    /// The window's status bar texts, left side then right side.
    pub fn status(&self, cx: &mut TestAppContext) -> (Vec<String>, Vec<String>) {
        cx.read(|cx| {
            let key = match &self.native_window {
                Some((native_window, _)) => crate::app::product::test_window_id(*native_window),
                None => crate::app::product::window_id(self.window.entity_id()),
            };
            let roots = self.window.read(cx).workspace_roots();
            let owners = crate::app::folder_config::owner_scope(cx);
            let view = knot_model::folder_config::WindowView {
                window: &key,
                roots: &roots,
                owners: &owners,
            };
            let items = cx.global::<ApplicationStatusBar>().0.items(&view, &[]);
            let texts = |side: Vec<crate::app::status_bar::BarItem>| {
                side.into_iter().map(|bar| bar.item.text).collect()
            };
            (texts(items.left), texts(items.right))
        })
    }

    /// The message of the editor's first bar, and the text of that bar's
    /// first field; `None` without a bar.
    pub fn first_bar(&self, cx: &mut TestAppContext) -> Option<(Option<String>, String)> {
        cx.read(|cx| {
            let editor = self.editor.read(cx);
            let bar = editor.bars().bars().first()?;
            let text = editor
                .bar_field_texts(bar.owner, &bar.id, cx)?
                .into_iter()
                .next()
                .map(|(_, text)| text)
                .unwrap_or_default();
            Some((bar.spec.message.clone(), text))
        })
    }

    /// Each bar of the editor, top to bottom, as its ID, message, and the text
    /// of its first field.
    pub fn bars(&self, cx: &mut TestAppContext) -> Vec<(String, Option<String>, String)> {
        cx.read(|cx| {
            let editor = self.editor.read(cx);
            editor
                .bars()
                .bars()
                .iter()
                .map(|bar| {
                    let text = editor
                        .bar_field_texts(bar.owner, &bar.id, cx)
                        .and_then(|fields| fields.into_iter().next())
                        .map(|(_, text)| text)
                        .unwrap_or_default();
                    (bar.id.to_string(), bar.spec.message.clone(), text)
                })
                .collect()
        })
    }

    /// The IDs of the toggles shown as on in the editor's first bar.
    pub fn active_bar_toggles(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.read(|cx| {
            let editor = self.editor.read(cx);
            let toggles = editor
                .bars()
                .bars()
                .first()
                .map(|bar| bar.spec.toggles.iter());
            toggles
                .into_iter()
                .flatten()
                .filter(|toggle| toggle.active)
                .map(|toggle| toggle.id.to_string())
                .collect()
        })
    }

    /// Click the toggle or button `control` of the bar `bar`, and settle.
    pub fn click_bar_control(&self, bar: &str, control: &str, cx: &mut TestAppContext) {
        let (native_window, _) = self.native_window.as_ref().expect("a native window");
        let native_window = *native_window;
        let selector: &'static str = Box::leak(format!("bar-control-{bar}-{control}").into());
        cx.refresh().unwrap();
        let mut window_cx = VisualTestContext::from_window(native_window, cx);
        let center = window_cx
            .debug_bounds(selector)
            .expect("the control is laid out")
            .center();
        window_cx.simulate_click(center, Modifiers::default());
        self.settle(cx);
    }

    /// The ranges the editor paints with a decoration, as absolute start,
    /// end, and color key: the buffer's contributions and this view's own.
    pub fn decorations(&self, cx: &mut TestAppContext) -> Vec<(usize, usize, String)> {
        cx.read(|cx| {
            let text = self.model.read(cx).text();
            let mut line_starts = vec![0];
            line_starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
            self.editor
                .read(cx)
                .decorations()
                .iter()
                .map(|item| {
                    let base = line_starts[item.line];
                    (base + item.start, base + item.end, item.key.clone())
                })
                .collect()
        })
    }

    /// Whether a transient surface, such as a picker, is open.
    pub fn transient_open(&self, cx: &mut TestAppContext) -> bool {
        cx.read(|cx| self.window.read(cx).transient.is_some())
    }

    /// Scroll the view by `rows` rows, down when positive.
    pub fn scroll_rows(&self, rows: i64, cx: &mut TestAppContext) {
        self.editor
            .update(cx, |editor, cx| editor.scroll_by_rows(rows, cx));
    }

    /// The view's first row and its number of rows.
    pub fn viewport(&self, cx: &mut TestAppContext) -> (usize, usize) {
        cx.read(|cx| self.editor.read(cx).viewport())
    }

    /// The line the view's row `row` belongs to.
    pub fn line_of_row(&self, row: usize, cx: &mut TestAppContext) -> usize {
        cx.read(|cx| self.editor.read(cx).row_start(row, cx).0)
    }

    /// The row showing column `column` of line `line`.
    pub fn row_of(&self, line: usize, column: usize, cx: &mut TestAppContext) -> Option<usize> {
        cx.read(|cx| self.editor.read(cx).row_of_position(line, column, cx))
    }

    /// Collapse lines `first` to `last` into a fold; whether they fold.
    pub fn fold(&self, first: usize, last: usize, cx: &mut TestAppContext) -> bool {
        self.editor
            .update(cx, |editor, cx| editor.fold(first..last + 1, cx))
    }

    /// The open completion list as (label, detail) rows, or None when no
    /// list is open.
    pub fn completion_rows(
        &self,
        cx: &mut TestAppContext,
    ) -> Option<Vec<(String, Option<String>)>> {
        cx.read(|cx| {
            let editor = self.editor.read(cx);
            let surface = editor.completion_surface()?;
            Some(
                surface
                    .snapshot()
                    .items
                    .iter()
                    .map(|item| (item.label.clone(), item.detail.clone()))
                    .collect(),
            )
        })
    }

    /// The collapsed folds as line ranges, first line to one past the last.
    pub fn folds(&self, cx: &mut TestAppContext) -> Vec<std::ops::Range<usize>> {
        cx.read(|cx| self.editor.read(cx).folds())
    }

    /// Set the document's language, as detection or a user would.
    pub fn set_language(&self, language: &str, cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::app::languages::set_language(&self.model, language.into(), cx);
            crate::app::application_observation::changed(cx);
        });
        self.settle(cx);
    }

    fn scope(&self, cx: &mut TestAppContext) -> SettingsScope {
        let (identity, resource) = cx.read(|cx| {
            let documents = cx.global::<ApplicationDocuments>().0.read(cx);
            let document = documents.get(self.document).unwrap();
            (document.identity(), document.resource_uri().cloned())
        });
        SettingsScope {
            language: None,
            view: Some("editor".into()),
            document: Some(identity.to_string()),
            path: resource.as_ref().map(|uri| uri.decoded_path()),
            resource,
        }
    }

    /// The value of the setting `key` for this document's editor.
    pub fn setting(&self, key: &str, cx: &mut TestAppContext) -> Option<Value> {
        let scope = self.scope(cx);
        cx.read(|cx| {
            cx.try_global::<ApplicationSettings>()?
                .0
                .get(key, &scope)
                .cloned()
        })
    }

    /// Give this document its own value of the setting `key`.
    pub fn set_setting(&self, key: &str, value: Value, cx: &mut TestAppContext) {
        let SettingsScope { document, .. } = self.scope(cx);
        cx.update(|cx| {
            cx.default_global::<ApplicationSettings>()
                .0
                .set(
                    key,
                    value,
                    SettingsScope {
                        document,
                        ..Default::default()
                    },
                )
                .unwrap();
            crate::app::application_observation::changed(cx);
        });
        self.settle(cx);
    }

    /// Whether the document has unsaved changes.
    pub fn is_dirty(&self, cx: &mut TestAppContext) -> bool {
        cx.read(|cx| {
            let documents = cx.global::<ApplicationDocuments>().0.read(cx);
            documents.get(self.document).unwrap().is_dirty(cx)
        })
    }

    /// Whether the document is still open.
    pub fn is_open(&self, cx: &mut TestAppContext) -> bool {
        cx.read(|cx| {
            cx.global::<ApplicationDocuments>()
                .0
                .read(cx)
                .get(self.document)
                .is_some()
        })
    }

    /// Split the focused pane beside itself. The returned editor drives the
    /// new split, which shows the same buffer and has focus.
    pub fn split(&self, cx: &mut TestAppContext) -> TestEditor {
        let native_window = self
            .native_window
            .as_ref()
            .expect("a split needs a window")
            .0;
        self.window.update(cx, |window, cx| {
            let pane = window.workbench.read(cx).center_pane().unwrap();
            window.workbench.update(cx, |workbench, cx| {
                workbench.split_pane(pane, SplitDirection::Horizontal, SplitPlacement::After, cx);
            });
            window.focus_active_editor(cx);
        });
        settle(cx);
        let view = active_view(&self.window, cx);
        let editor = cx.read(|cx| view.read(cx).editor().clone());
        let split = Self {
            window: self.window.clone(),
            editor,
            model: self.model.clone(),
            document: self.document,
            native_window: Some((native_window, view)),
        };
        split.settle(cx);
        split
    }

    /// Give this editor's pane focus, and settle.
    pub fn focus(&self, cx: &mut TestAppContext) {
        let (_, view) = self.native_window.as_ref().expect("focus needs a window");
        self.window.update(cx, |window, cx| {
            let pane = {
                let workbench = window.workbench.read(cx);
                workbench
                    .panes()
                    .iter()
                    .find(|pane| workbench.editor(pane.active_tab()) == Some(view))
                    .map(|pane| pane.id())
                    .unwrap()
            };
            window.focus_pane_surface(pane, cx);
        });
        self.settle(cx);
    }

    /// Open a new untitled tab in the focused pane, and settle.
    pub fn new_tab(&self, cx: &mut TestAppContext) {
        self.window.update(cx, |window, cx| window.new_tab(cx));
        self.settle(cx);
    }

    /// The labels of the tab menu of the focused pane's tab at `index`, by
    /// group.
    pub fn tab_menu(&self, index: usize, cx: &mut TestAppContext) -> Vec<Vec<String>> {
        self.menu_titles(crate::app::menus::MenuLocation::Tab, Some(index), cx)
    }

    /// The labels of the content menu of the focused pane's active tab, by
    /// group.
    pub fn content_menu(&self, cx: &mut TestAppContext) -> Vec<Vec<String>> {
        self.menu_titles(crate::app::menus::MenuLocation::Content, None, cx)
    }

    fn menu_titles(
        &self,
        location: crate::app::menus::MenuLocation,
        index: Option<usize>,
        cx: &mut TestAppContext,
    ) -> Vec<Vec<String>> {
        self.window.update(cx, |window, cx| {
            let pane = window.workbench.read(cx).focused_pane().unwrap();
            let tab = index.map_or(pane.active_tab_id(), |index| pane.tabs()[index].id());
            let (pane, tab) = (pane.id(), tab);
            let target = window.capture_tab_target(pane, tab, cx).unwrap();
            window
                .menu_groups(location, &target, cx)
                .into_iter()
                .map(|group| group.into_iter().map(|entry| entry.title).collect())
                .collect()
        })
    }

    /// Right-click in the focused pane's editor, below its text, and settle.
    pub fn right_click_content(&self, cx: &mut TestAppContext) {
        let (native_window, _) = self.native_window.as_ref().expect("a native window");
        let native_window = *native_window;
        let id = cx.read(|cx| {
            self.window
                .read(cx)
                .workbench
                .read(cx)
                .focused_pane_id()
                .unwrap()
                .value()
        });
        let selector: &'static str = Box::leak(format!("pane-{id}").into_boxed_str());
        cx.update_window(native_window, |_, window, _| window.activate_window())
            .unwrap();
        cx.refresh().unwrap();
        let mut window_cx = VisualTestContext::from_window(native_window, cx);
        let bounds = window_cx
            .debug_bounds(selector)
            .expect("the pane is laid out");
        let at = gpui::point(bounds.center().x, bounds.bottom() - gpui::px(10.));
        window_cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        window_cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        self.settle(cx);
    }

    /// The window as a window driver.
    pub fn window(&self, cx: &mut TestAppContext) -> super::window::TestWindow {
        super::window::TestWindow::of(self.window.clone(), cx)
    }

    /// Whether the window paints its notification popups.
    pub fn popups_shown(&self, cx: &mut TestAppContext) -> bool {
        let (native_window, _) = self.native_window.as_ref().expect("a native window");
        let native_window = *native_window;
        cx.refresh().unwrap();
        let mut window_cx = VisualTestContext::from_window(native_window, cx);
        window_cx.debug_bounds("notice-stack").is_some()
    }

    /// Click the "+N more" pill of the notification stack, and settle.
    pub fn click_more_notices(&self, cx: &mut TestAppContext) {
        let (native_window, _) = self.native_window.as_ref().expect("a native window");
        let native_window = *native_window;
        cx.update_window(native_window, |_, window, _| window.activate_window())
            .unwrap();
        cx.refresh().unwrap();
        let mut window_cx = VisualTestContext::from_window(native_window, cx);
        let center = window_cx
            .debug_bounds("notice-more")
            .expect("the pill is laid out")
            .center();
        window_cx.simulate_click(center, Modifiers::default());
        self.settle(cx);
    }

    /// Right-click the focused pane's tab at `index`, and settle.
    pub fn right_click_tab(&self, index: usize, cx: &mut TestAppContext) {
        let (native_window, _) = self.native_window.as_ref().expect("a native window");
        let native_window = *native_window;
        let id = cx.read(|cx| {
            let workbench = self.window.read(cx).workbench.read(cx);
            workbench.focused_pane().unwrap().tabs()[index].id().value()
        });
        let selector: &'static str = Box::leak(format!("tab-{id}").into_boxed_str());
        // Focus events reach the window only when it is active.
        cx.update_window(native_window, |_, window, _| window.activate_window())
            .unwrap();
        cx.refresh().unwrap();
        let mut window_cx = VisualTestContext::from_window(native_window, cx);
        let center = window_cx
            .debug_bounds(selector)
            .expect("the tab is laid out")
            .center();
        window_cx.simulate_mouse_down(center, MouseButton::Right, Modifiers::default());
        window_cx.simulate_mouse_up(center, MouseButton::Right, Modifiers::default());
        self.settle(cx);
    }

    /// Press `keys` through the native window's own dispatch, as an open
    /// menu takes them, and settle.
    pub fn press_in_menu(&self, keys: &str, cx: &mut TestAppContext) {
        let (native_window, _) = self.native_window.as_ref().expect("a native window");
        cx.refresh().unwrap();
        cx.simulate_keystrokes(*native_window, keys);
        self.settle(cx);
    }

    /// The titles of the focused pane's document tabs.
    pub fn tab_titles(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.read(|cx| {
            let documents = cx.global::<ApplicationDocuments>().0.read(cx);
            let workbench = self.window.read(cx).workbench.read(cx);
            workbench
                .focused_pane()
                .unwrap()
                .tabs()
                .iter()
                .filter_map(|tab| Some(documents.get(tab.document_id()?)?.title().to_owned()))
                .collect()
        })
    }

    /// Whether the window's active tab shows this document's editor.
    pub fn is_active(&self, cx: &mut TestAppContext) -> bool {
        active_editor(&self.window, cx) == self.editor
    }

    /// The text of the window's active editor.
    pub fn active_text(&self, cx: &mut TestAppContext) -> String {
        let editor = active_editor(&self.window, cx);
        cx.read(|cx| editor.read(cx).model().read(cx).text())
    }

    /// The active editor's text with `‸` at its caret.
    pub fn active_marked(&self, cx: &mut TestAppContext) -> String {
        let editor = active_editor(&self.window, cx);
        cx.read(|cx| {
            let mut text = editor.read(cx).model().read(cx).text();
            let (_, caret) = editor.read(cx).selection(cx);
            text.insert(caret, CARET);
            text
        })
    }

    /// The title of the window's active document.
    pub fn active_title(&self, cx: &mut TestAppContext) -> String {
        cx.read(|cx| {
            let documents = cx.global::<ApplicationDocuments>().0.read(cx);
            let workbench = self.window.read(cx).workbench.read(cx);
            let id = workbench
                .focused_pane()
                .unwrap()
                .active_tab()
                .document_id()
                .unwrap();
            documents.get(id).unwrap().title().to_owned()
        })
    }

    /// Whether the window's active document has unsaved changes.
    pub fn active_is_dirty(&self, cx: &mut TestAppContext) -> bool {
        cx.read(|cx| {
            let documents = cx.global::<ApplicationDocuments>().0.read(cx);
            let workbench = self.window.read(cx).workbench.read(cx);
            let id = workbench
                .focused_pane()
                .unwrap()
                .active_tab()
                .document_id()
                .unwrap();
            documents.get(id).unwrap().is_dirty(cx)
        })
    }

    /// The key contexts of the window's active editor.
    pub fn active_contexts(&self, cx: &mut TestAppContext) -> Vec<String> {
        let editor = active_editor(&self.window, cx);
        cx.read(|cx| editor_contexts(&editor, cx))
    }

    /// Replace the window's workspace roots.
    pub fn set_roots(&self, uris: &[&str], cx: &mut TestAppContext) {
        let roots = uris
            .iter()
            .map(|uri| ResourceUri::parse(uri).unwrap())
            .collect();
        self.window
            .update(cx, |window, cx| window.replace_workspace_roots(roots, cx));
    }

    /// Show and focus a tool in the left dock, or hide it when focused, as the
    /// toggle command of a contributed view does.
    pub fn toggle_dock_tool(&self, cx: &mut TestAppContext) {
        self.window.update(cx, |window, cx| {
            window.ensure_test_tool(false, cx);
            window.toggle_tool(crate::app::product::tools::TEST_TOOL_ID, cx);
        });
        settle(cx);
    }

    /// How many panes the workbench holds.
    pub fn pane_count(&self, cx: &mut TestAppContext) -> usize {
        cx.read(|cx| self.window.read(cx).workbench.read(cx).panes().len())
    }

    /// The focused pane's index in layout order.
    pub fn focused_pane(&self, cx: &mut TestAppContext) -> usize {
        cx.read(|cx| {
            let workbench = self.window.read(cx).workbench.read(cx);
            let focused = workbench.focused_pane_id().unwrap();
            workbench
                .panes()
                .iter()
                .position(|pane| pane.id() == focused)
                .unwrap()
        })
    }

    /// The share of its split the pane at `index` in layout order takes.
    pub fn split_ratio(&self, index: usize, cx: &mut TestAppContext) -> Option<f32> {
        cx.read(|cx| {
            let workbench = self.window.read(cx).workbench.read(cx);
            workbench.split_ratio(workbench.panes()[index].id())
        })
    }

    /// The window's whole editor area and the part showing text.
    pub fn bounds(&self, cx: &mut TestAppContext) -> (Bounds<Pixels>, Bounds<Pixels>) {
        let (_, view) = self.native_window.as_ref().expect("bounds need a window");
        cx.read(|cx| {
            let view = view.read(cx);
            (view.interaction_bounds(), view.text_bounds())
        })
    }

    /// Press, move, and release the left button through the window, then
    /// settle; a click when `to` is `from`.
    pub fn drag(&self, from: Point<Pixels>, to: Point<Pixels>, cx: &mut TestAppContext) {
        let (native_window, _) = self
            .native_window
            .as_ref()
            .expect("pointer input needs a window");
        let native_window = *native_window;
        let mut window_cx = VisualTestContext::from_window(native_window, cx);
        window_cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        if to != from {
            window_cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        }
        window_cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        self.settle(cx);
    }

    /// The draws and host requests each key causes, pressed one at a time
    /// through the window and settled before the next.
    pub fn work_per_key(&self, keys: &[&str], cx: &mut TestAppContext) -> Vec<Work> {
        assert!(self.native_window.is_some(), "draws need a window");
        crate::app::work_counts::take();
        keys.iter()
            .map(|key| {
                self.press(key, cx);
                let counts = crate::app::work_counts::take();
                Work {
                    draws: counts.draws,
                    requests: counts.requests,
                }
            })
            .collect()
    }
}

/// A new untitled document holding `text`, in `language` when given.
fn new_document(
    text: &str,
    language: Option<&str>,
    cx: &mut TestAppContext,
) -> (DocumentId, Entity<Buffer>) {
    let documents = cx.read(|cx| cx.global::<ApplicationDocuments>().0.clone());
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Case", model.clone(), cx)
    });
    if let Some(language) = language {
        cx.update(|cx| crate::app::languages::set_language(&model, language.into(), cx));
    }
    (document, model)
}

fn active_view(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> Entity<EditorView> {
    cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_editor()
            .unwrap()
            .clone()
    })
}

fn active_editor(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> Entity<Editor> {
    let view = active_view(window, cx);
    cx.read(|cx| view.read(cx).editor().clone())
}

fn editor_contexts(editor: &Entity<Editor>, cx: &gpui::App) -> Vec<String> {
    editor
        .read(cx)
        .key_contexts()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use crate::app::product::driver::product::TestProduct;

    #[gpui::test]
    fn a_load_starts_the_reused_editor_over(cx: &mut TestAppContext) {
        let product = TestProduct::start(&[], cx);
        let text = (0..100)
            .map(|line| format!("line {line}\n"))
            .collect::<String>();
        let undo = "<d-z>";
        let mut test_editor = product.editor(&text, None, (0, 0), cx);
        test_editor.press(&format!("x{undo}"), cx);
        assert!(!test_editor.is_dirty(cx), "undo is bound");
        test_editor.press("x", cx);
        assert!(test_editor.fold(2, 4, cx));
        test_editor.scroll_rows(20, cx);
        assert!(test_editor.is_dirty(cx));
        assert_ne!(test_editor.viewport(cx).0, 0);

        test_editor.load("one\ntwo\nthree", None, (5, 6), cx);
        assert_eq!(test_editor.marked(cx), "one\nt‸w‸o\nthree");
        assert!(test_editor.folds(cx).is_empty(), "no folds survive");
        assert_eq!(test_editor.viewport(cx).0, 0, "no scroll survives");
        assert!(!test_editor.is_dirty(cx), "the loaded text is clean");
        test_editor.press(undo, cx);
        assert_eq!(
            test_editor.marked(cx),
            "one\nt‸w‸o\nthree",
            "undo cannot cross a load"
        );
    }
}
