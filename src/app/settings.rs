//! Application settings: the global wrapping the plain
//! [`knot_model::settings::SettingsStore`], and typed reads of the native
//! keys for views.

use gpui::{App, Global};
use serde_json::Value;

use knot_model::editor::TrimTrailingWhitespace;
use knot_protocol::{ExtensionId, ExtensionLifecycleId};

pub(crate) use knot_model::settings::*;

use super::resource::ResourceUri;

/// The application's settings store.
#[derive(Default)]
pub(crate) struct ApplicationSettings(pub(crate) SettingsStore);

/// The native definitions alone, for reads before the application installs its store.
static NATIVE_DEFAULTS: std::sync::LazyLock<SettingsStore> =
    std::sync::LazyLock::new(SettingsStore::default);

impl Global for ApplicationSettings {}

pub(crate) fn remove_lifecycle(
    extension: ExtensionId,
    lifecycle: ExtensionLifecycleId,
    cx: &mut App,
) {
    if cx.has_global::<ApplicationSettings>()
        && cx
            .global::<ApplicationSettings>()
            .0
            .has_lifecycle(extension, lifecycle)
    {
        cx.global_mut::<ApplicationSettings>()
            .0
            .remove_lifecycle(extension, lifecycle);
    }
}

/// Write a document's own `editor.insertSpaces` value, which beats language
/// and global values.
pub(crate) fn set_document_insert_spaces(document: uuid::Uuid, spaces: bool, cx: &mut App) {
    cx.default_global::<ApplicationSettings>()
        .0
        .set(
            EDITOR_INSERT_SPACES,
            Value::Bool(spaces),
            SettingsScope {
                document: Some(document.to_string()),
                ..Default::default()
            },
        )
        .expect("editor.insertSpaces is a native boolean setting");
}

/// The normalized path of a document's file, `None` for an untitled document:
/// the one path-scoped settings values match.
pub(crate) fn document_path(document: uuid::Uuid, cx: &App) -> Option<String> {
    document_resource(document, cx).map(|uri| uri.decoded_path())
}

pub(crate) fn document_resource(document: uuid::Uuid, cx: &App) -> Option<ResourceUri> {
    let documents = cx.try_global::<super::documents::ApplicationDocuments>()?;
    let documents = documents.0.read(cx);
    documents
        .document_by_identity(document)?
        .resource_uri()
        .cloned()
}

/// The values scoped to exactly this document.
pub(crate) fn document_values(document: uuid::Uuid, cx: &App) -> Vec<(String, Value)> {
    cx.try_global::<ApplicationSettings>()
        .map(|settings| settings.0.document_values(&document.to_string()))
        .unwrap_or_default()
}

/// Write recorded values at a document's own scope.
pub(crate) fn restore_document_values(
    document: uuid::Uuid,
    values: impl IntoIterator<Item = (String, Value)>,
    cx: &mut App,
) {
    let settings = &mut cx.default_global::<ApplicationSettings>().0;
    for (key, value) in values {
        // A value that no longer fits its definition is dropped.
        let _ = settings.set(
            &key,
            value,
            SettingsScope {
                document: Some(document.to_string()),
                ..Default::default()
            },
        );
    }
}

/// Write a document's own `editor.tabSize` value, which beats language and
/// global values.
#[cfg(test)]
pub(crate) fn set_document_tab_size(document: uuid::Uuid, size: usize, cx: &mut App) {
    cx.default_global::<ApplicationSettings>()
        .0
        .set(
            EDITOR_TAB_SIZE,
            Value::from(size as i64),
            SettingsScope {
                document: Some(document.to_string()),
                ..Default::default()
            },
        )
        .expect("editor.tabSize is a native number setting");
}

/// Write a document's own `editor.indentSize` value, which beats language and
/// global values.
pub(crate) fn set_document_indent_size(document: uuid::Uuid, size: usize, cx: &mut App) {
    cx.default_global::<ApplicationSettings>()
        .0
        .set(
            EDITOR_INDENT_SIZE,
            Value::from(size as i64),
            SettingsScope {
                document: Some(document.to_string()),
                ..Default::default()
            },
        )
        .expect("editor.indentSize is a native integer-or-text setting");
}

/// Write a document's own `editor.softWrap` value, which beats language and
/// global values.
pub(crate) fn set_document_soft_wrap(document: uuid::Uuid, wrap: bool, cx: &mut App) {
    cx.default_global::<ApplicationSettings>()
        .0
        .set(
            EDITOR_SOFT_WRAP,
            Value::Bool(wrap),
            SettingsScope {
                document: Some(document.to_string()),
                ..Default::default()
            },
        )
        .expect("editor.softWrap is a native boolean setting");
}

/// Write a document's own `editor.renderWhitespace` value, which beats
/// language and global values.
pub(crate) fn set_document_render_whitespace(
    document: uuid::Uuid,
    mode: knot_model::editor::RenderWhitespace,
    cx: &mut App,
) {
    cx.default_global::<ApplicationSettings>()
        .0
        .set(
            EDITOR_RENDER_WHITESPACE,
            Value::from(mode.name()),
            SettingsScope {
                document: Some(document.to_string()),
                ..Default::default()
            },
        )
        .expect("editor.renderWhitespace is a native text setting");
}

/// Drop a document's own indentation values, so its style and size follow the
/// language and global settings again.
pub(crate) fn reset_document_indentation(document: uuid::Uuid, cx: &mut App) {
    let scope = SettingsScope {
        document: Some(document.to_string()),
        ..Default::default()
    };
    let store = &mut cx.default_global::<ApplicationSettings>().0;
    store.reset(EDITOR_INSERT_SPACES, &scope);
    store.reset(EDITOR_TAB_SIZE, &scope);
    store.reset(EDITOR_INDENT_SIZE, &scope);
}

/// Drop a document's own `editor.indentSize` and `editor.tabSize`, so its
/// sizes follow the language and global settings again.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn reset_document_sizes(document: uuid::Uuid, cx: &mut App) {
    let scope = SettingsScope {
        document: Some(document.to_string()),
        ..Default::default()
    };
    let store = &mut cx.default_global::<ApplicationSettings>().0;
    store.reset(EDITOR_TAB_SIZE, &scope);
    store.reset(EDITOR_INDENT_SIZE, &scope);
}

/// Drop the settings values scoped to a document that was released.
pub(crate) fn release_document(document: uuid::Uuid, cx: &mut App) {
    if cx.has_global::<ApplicationSettings>() {
        cx.global_mut::<ApplicationSettings>()
            .0
            .release_document(&document.to_string());
    }
}

/// The text size in pixels for a view in `context`, within a legible range.
pub(crate) fn font_size(context: &SettingsScope, cx: &App) -> f32 {
    resolve(FONT_SIZE, context, cx, Value::as_f64)
        .expect("font.size is a native number setting")
        .clamp(6., 72.) as f32
}

/// The font a view in `context` draws text with.
pub(crate) fn font_settings(
    context: &SettingsScope,
    cx: &App,
) -> knot_model::typography::FontSettings {
    match cx.try_global::<ApplicationSettings>() {
        Some(settings) => knot_model::typography::FontSettings::resolve(&settings.0, context),
        None => knot_model::typography::FontSettings::resolve(&NATIVE_DEFAULTS, context),
    }
}

/// Columns per tab stop for an editor in `context`, within a sane range.
pub(crate) fn editor_tab_size(context: &SettingsScope, cx: &App) -> usize {
    resolve(EDITOR_TAB_SIZE, context, cx, Value::as_i64)
        .expect("editor.tabSize is a native integer setting")
        .clamp(1, 32) as usize
}

/// The columns per indentation level of an editor in `context`: its
/// `editor.indentSize`, or its tab size when that is `"tabSize"` or any other
/// text.
pub(crate) fn editor_indent_size(context: &SettingsScope, cx: &App) -> usize {
    resolve(EDITOR_INDENT_SIZE, context, cx, Value::as_i64).map_or_else(
        || editor_tab_size(context, cx),
        |size| size.clamp(1, 32) as usize,
    )
}

/// Whether an editor in `context` indents with spaces by default.
pub(crate) fn editor_insert_spaces(context: &SettingsScope, cx: &App) -> bool {
    resolve(EDITOR_INSERT_SPACES, context, cx, Value::as_bool)
        .expect("editor.insertSpaces is a native boolean setting")
}

/// Whether a document in `context` has its indentation detected on load.
pub(crate) fn editor_detect_indentation(context: &SettingsScope, cx: &App) -> bool {
    resolve(EDITOR_DETECT_INDENTATION, context, cx, Value::as_bool)
        .expect("editor.detectIndentation is a native boolean setting")
}

/// Whether an editor in `context` auto-closes brackets and quotes.
pub(crate) fn editor_auto_closing_brackets(context: &SettingsScope, cx: &App) -> bool {
    resolve(EDITOR_AUTO_CLOSING_BRACKETS, context, cx, Value::as_bool)
        .expect("editor.autoClosingBrackets is a native boolean setting")
}

/// Whether an editor in `context` wraps a selection in a typed pair.
pub(crate) fn editor_auto_surround(context: &SettingsScope, cx: &App) -> bool {
    resolve(EDITOR_AUTO_SURROUND, context, cx, Value::as_bool)
        .expect("editor.autoSurround is a native boolean setting")
}

/// Whether an editor in `context` wraps long lines.
pub(crate) fn editor_soft_wrap(context: &SettingsScope, cx: &App) -> bool {
    resolve(EDITOR_SOFT_WRAP, context, cx, Value::as_bool)
        .expect("editor.softWrap is a native boolean setting")
}

/// Which whitespace an editor in `context` marks.
pub(crate) fn editor_render_whitespace(
    context: &SettingsScope,
    cx: &App,
) -> knot_model::editor::RenderWhitespace {
    resolve(EDITOR_RENDER_WHITESPACE, context, cx, |value| {
        value
            .as_str()
            .map(knot_model::editor::RenderWhitespace::parse)
    })
    .unwrap_or_default()
}

/// The columns an editor in `context` draws a vertical guide at.
pub(crate) fn editor_rulers(context: &SettingsScope, cx: &App) -> Vec<usize> {
    resolve(EDITOR_RULERS, context, cx, |value| {
        value.as_array().map(|items| {
            items
                .iter()
                .filter_map(Value::as_u64)
                .map(|c| c as usize)
                .collect()
        })
    })
    .expect("editor.rulers is a native integer-list setting")
}

/// Whether an editor a package embeds in the view of `context` shows its gutter.
pub(crate) fn editor_gutter(context: &SettingsScope, cx: &App) -> bool {
    resolve(EDITOR_GUTTER, context, cx, Value::as_bool)
        .expect("editor.gutter is a native boolean setting")
}

/// Whether an editor in `context` scrolls past its last line.
pub(crate) fn editor_scroll_beyond_last_line(context: &SettingsScope, cx: &App) -> bool {
    resolve(EDITOR_SCROLL_BEYOND_LAST_LINE, context, cx, Value::as_bool)
        .expect("editor.scrollBeyondLastLine is a native boolean setting")
}

/// How an editor in `context` numbers its lines.
pub(crate) fn editor_line_numbers(context: &SettingsScope, cx: &App) -> LineNumbers {
    match resolve(EDITOR_LINE_NUMBERS, context, cx, |value| {
        value.as_str().map(str::to_owned)
    })
    .as_deref()
    {
        Some("off") => LineNumbers::Off,
        Some("relative") => LineNumbers::Relative,
        _ => LineNumbers::On,
    }
}

/// Whether saving a document in `context` trims trailing whitespace.
pub(crate) fn files_trim_trailing_whitespace(
    context: &SettingsScope,
    cx: &App,
) -> TrimTrailingWhitespace {
    match resolve(FILES_TRIM_TRAILING_WHITESPACE, context, cx, |value| {
        value.as_str().map(str::to_owned)
    })
    .as_deref()
    {
        Some("off") => TrimTrailingWhitespace::Off,
        Some("all") => TrimTrailingWhitespace::All,
        _ => TrimTrailingWhitespace::Modified,
    }
}

/// Whether saving a document in `context` ends it with a line terminator.
pub(crate) fn files_insert_final_newline(context: &SettingsScope, cx: &App) -> bool {
    resolve(FILES_INSERT_FINAL_NEWLINE, context, cx, Value::as_bool)
        .expect("files.insertFinalNewline is a native boolean setting")
}

/// Whether a document in `context` saves itself when its editor loses focus.
pub(crate) fn files_auto_save_on_focus_change(context: &SettingsScope, cx: &App) -> bool {
    resolve(FILES_AUTO_SAVE_ON_FOCUS_CHANGE, context, cx, Value::as_bool)
        .expect("files.autoSave.onFocusChange is a native boolean setting")
}

/// Whether a document in `context` saves itself when a window stops being
/// active.
pub(crate) fn files_auto_save_on_window_change(context: &SettingsScope, cx: &App) -> bool {
    resolve(
        FILES_AUTO_SAVE_ON_WINDOW_CHANGE,
        context,
        cx,
        Value::as_bool,
    )
    .expect("files.autoSave.onWindowChange is a native boolean setting")
}

/// Milliseconds a document in `context` waits without an edit before it saves
/// itself; zero disables the delay.
pub(crate) fn files_auto_save_after_delay(context: &SettingsScope, cx: &App) -> i64 {
    resolve(FILES_AUTO_SAVE_AFTER_DELAY, context, cx, Value::as_i64)
        .expect("files.autoSave.afterDelay is a native integer setting")
        .max(0)
}

/// How many lines revealing above or below a hidden fold shows in an editor
/// in `context`.
pub(crate) fn editor_fold_reveal_lines(context: &SettingsScope, cx: &App) -> usize {
    resolve(EDITOR_FOLD_REVEAL_LINES, context, cx, Value::as_i64)
        .expect("editor.foldRevealLines is a native integer setting")
        .max(1) as usize
}

/// The fold lane of an editor in `context`.
pub(crate) fn editor_folding(context: &SettingsScope, cx: &App) -> Folding {
    if !resolve(EDITOR_FOLDING, context, cx, Value::as_bool)
        .expect("editor.folding is a native boolean setting")
    {
        return Folding::Off;
    }
    match resolve(EDITOR_SHOW_FOLDING_CONTROLS, context, cx, |value| {
        value.as_str().map(str::to_owned)
    })
    .as_deref()
    {
        Some("always") => Folding::Always,
        _ => Folding::Mouseover,
    }
}

/// Whether a document in `context` remembers and restores its view state.
pub(crate) fn workbench_restore_view_state(context: &SettingsScope, cx: &App) -> bool {
    resolve(WORKBENCH_RESTORE_VIEW_STATE, context, cx, Value::as_bool)
        .expect("workbench.restoreViewState is a native boolean setting")
}

/// What the editor gutter's fold lane shows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Folding {
    Off,
    /// Chevrons on foldable lines while the pointer is over the gutter.
    #[default]
    Mouseover,
    Always,
}

/// What the editor gutter's line-number lane shows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum LineNumbers {
    #[default]
    On,
    Off,
    /// Each line's distance from the cursor's line, which shows its own number.
    Relative,
}

fn resolve<T>(
    key: &str,
    context: &SettingsScope,
    cx: &App,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<T> {
    match cx.try_global::<ApplicationSettings>() {
        Some(settings) => settings.0.get(key, context).and_then(read),
        None => NATIVE_DEFAULTS.get(key, context).and_then(read),
    }
}

/// The value of a native boolean setting, unscoped.
pub(crate) fn boolean(key: &str, cx: &App) -> bool {
    resolve(key, &SettingsScope::default(), cx, Value::as_bool).expect("a native boolean setting")
}

/// The value of a native integer setting, unscoped.
pub(crate) fn integer(key: &str, cx: &App) -> i64 {
    resolve(key, &SettingsScope::default(), cx, Value::as_i64).expect("a native integer setting")
}

/// The value of a native number setting, unscoped.
pub(crate) fn number(key: &str, cx: &App) -> Option<f32> {
    resolve(key, &SettingsScope::default(), cx, Value::as_f64).map(|value| value as f32)
}

/// The value of a native text setting, unscoped.
pub(crate) fn text(key: &str, cx: &App) -> String {
    resolve(key, &SettingsScope::default(), cx, |value| {
        value.as_str().map(str::to_owned)
    })
    .expect("a native text setting")
}

/// Where windows place the bottom dock.
pub(crate) fn bottom_dock_layout(cx: &App) -> knot_model::workbench::BottomDockLayout {
    knot_model::workbench::BottomDockLayout::parse(&text(WORKBENCH_BOTTOM_DOCK_LAYOUT, cx))
}

/// The cursor shape a new terminal starts with; unknown text means `block`.
pub(crate) fn terminal_cursor_style(cx: &App) -> knot_terminal::CursorStyle {
    use knot_terminal::CursorStyle;
    match resolve(
        TERMINAL_CURSOR_STYLE,
        &SettingsScope::default(),
        cx,
        |value| value.as_str().map(str::to_owned),
    )
    .as_deref()
    {
        Some("bar") => CursorStyle::Bar,
        Some("underline") => CursorStyle::Underline,
        Some("hollow") => CursorStyle::BlockHollow,
        _ => CursorStyle::Block,
    }
}

/// Whether new terminals report mouse input to the running program.
pub(crate) fn terminal_mouse_reporting(cx: &App) -> bool {
    resolve(
        TERMINAL_MOUSE_REPORTING_ENABLED,
        &SettingsScope::default(),
        cx,
        Value::as_bool,
    )
    .expect("terminal.mouseReportingEnabled is a native boolean setting")
}

/// Write a native boolean setting for every context.
pub(crate) fn set_boolean(key: &str, value: bool, cx: &mut App) {
    cx.default_global::<ApplicationSettings>()
        .0
        .set(key, Value::Bool(value), SettingsScope::default())
        .expect("a native boolean setting");
}

/// The ignore policy the `files.*` settings select.
pub(crate) fn files_ignore_policy(cx: &App) -> knot_model::files::IgnorePolicy {
    knot_model::files::IgnorePolicy {
        hidden: strings(FILES_HIDDEN, cx),
        ignored: strings(FILES_IGNORED, cx),
        respect_gitignore: resolve(
            FILES_RESPECT_GITIGNORE,
            &SettingsScope::default(),
            cx,
            Value::as_bool,
        )
        .expect("files.respectGitignore is a native boolean setting"),
    }
}

/// The value of a native text-list setting, unscoped.
pub(crate) fn strings(key: &str, cx: &App) -> Vec<String> {
    resolve(key, &SettingsScope::default(), cx, |value| {
        value.as_array().map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
    })
    .expect("a native text-list setting")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn trim_trailing_whitespace_reads_its_three_values(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.set_global(ApplicationSettings::default()));
        for (value, expected) in [
            ("off", TrimTrailingWhitespace::Off),
            ("modified", TrimTrailingWhitespace::Modified),
            ("all", TrimTrailingWhitespace::All),
        ] {
            cx.update(|cx| {
                cx.global_mut::<ApplicationSettings>()
                    .0
                    .set(
                        FILES_TRIM_TRAILING_WHITESPACE,
                        value.into(),
                        SettingsScope::default(),
                    )
                    .unwrap();
                assert_eq!(
                    files_trim_trailing_whitespace(&SettingsScope::default(), cx),
                    expected
                );
            });
        }
    }
}
