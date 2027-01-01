//! The extension editor handle and buffer line lookups, through registered
//! extension commands.
use super::operations::install_operation_fixture;
use super::*;
use crate::test_support::settle;

const SOURCE: &str = r#"
import { commands, diff, workbench } from "knot";
const check = (condition, message) => { if (!condition) throw new Error(message); };
const expectCode = async (operation, code) => {
  try { await operation(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
};
await commands.register("api.lines", async ({ buffer, editor }) => {
  // "a\r\n" "é😀\n" "third": CRLF and multibyte lines.
  check(await buffer.lineCount() === 3, "line count");
  const range = async (line) => { const value = await buffer.lineRange(line); return [value.startByteOffset, value.endByteOffset]; };
  check(JSON.stringify(await range(0)) === "[0,1]", "CRLF terminator excluded");
  check(JSON.stringify(await range(1)) === "[3,9]", "multibyte line");
  check(JSON.stringify(await range(2)) === "[10,15]", "last line");
  await expectCode(() => buffer.lineRange(3), "InvalidRange");
  check(await buffer.lineAt(0) === 0 && await buffer.lineAt(2) === 0, "line of a terminator");
  check(await buffer.lineAt(3) === 1 && await buffer.lineAt(15) === 2, "line of offsets");
  await expectCode(() => buffer.lineAt(4), "InvalidRange");
  await expectCode(() => buffer.lineAt(16), "InvalidRange");
  const snapshot = await buffer.snapshot(await buffer.lineRange(1));
  check(snapshot.text === "é😀" && snapshot.byteOffsetAtUtf16(1) === 2, "line snapshot");
  const shown = (items) => items.map((item) => `${item.line}@${item.startByteOffset}:${item.text}`).join("|");
  check(shown(await buffer.lines(0, 2)) === "0@0:a|1@3:é😀|2@10:third", "line span");
  check(shown(await buffer.lines(1, 1)) === "1@3:é😀", "one line");
  await expectCode(() => buffer.lines(2, 1), "InvalidRange");
  await expectCode(() => buffer.lines(0, 3), "InvalidRange");
  // The caret's line and its neighbors, clamped at both ends of the buffer.
  const around = async (caret, lines) => {
    await editor.setSelection({ anchor: caret, caret });
    const read = await editor.selection({ lines });
    return `${read.caret}/${read.line}/${shown(read.lines)}`;
  };
  check(await around(0, 0) === "0/0/0@0:a", "no neighbors");
  check(await around(0, 1) === "0/0/0@0:a|1@3:é😀", "clamped at the start");
  check(await around(5, 1) === "5/1/0@0:a|1@3:é😀|2@10:third", "both neighbors");
  check(await around(15, 1) === "15/2/1@3:é😀|2@10:third", "clamped at the end");
  check(await around(3, 9) === "3/1/0@0:a|1@3:é😀|2@10:third", "wider than the buffer");
  const bare = await editor.selection();
  check(bare.lines === undefined && bare.line === undefined, "no lines unless asked");
  let rejected = false;
  try { await editor.selection({ lines: -1 }); } catch (error) { rejected = error instanceof TypeError; }
  check(rejected, "negative window");
});
await commands.register("api.word", async ({ buffer }) => {
  // "é" is two bytes: "foo" 0..3, "." 3..4, "é" 4..6, spaces 6..8, then an empty line.
  const at = async (offset) => {
    const word = await buffer.wordAt(offset);
    return word === null ? null : [word.range.startByteOffset, word.range.endByteOffset, word.kind];
  };
  check(JSON.stringify(await at(3)) === '[0,3,"word"]', "word ending at the offset");
  check(JSON.stringify(await at(4)) === '[4,6,"word"]', "word after a separator");
  check(JSON.stringify(await at(7)) === '[6,8,"space"]', "space run");
  check((await at(9)) === null, "empty line");
  await expectCode(() => buffer.wordAt(5), "InvalidRange");
});
await commands.register("api.find", async ({ buffer }) => {
  // "é" is two bytes and "😀" four: offsets are UTF-8 bytes.
  const ranges = (result) => result.matches.map((m) => [m.startByteOffset, m.endByteOffset]);
  const { revision } = await buffer.snapshot();
  const all = await buffer.find("é");
  check(all.revision === revision && !all.more, "revision searched");
  check(JSON.stringify(ranges(all)) === "[[0,2],[3,5],[11,13]]", "case-folded matches");
  const exact = await buffer.find("é", { caseSensitive: true });
  check(JSON.stringify(ranges(exact)) === "[[0,2],[11,13]]", "case-sensitive matches");
  const words = await buffer.find("cat", { wholeWord: true });
  check(JSON.stringify(ranges(words)) === "[[19,22],[30,33]]", "whole words");
  const limited = await buffer.find("é", { limit: 2 });
  check(limited.matches.length === 2 && limited.more, "limit and more");
  const within = await buffer.find("é", { range: { startByteOffset: 3, endByteOffset: 13 } });
  check(JSON.stringify(ranges(within)) === "[[3,5],[11,13]]", "range");
  check((await buffer.find("")).matches.length === 0, "empty query");
  const pattern = await buffer.find("c(a)t", { regex: true, wholeWord: true });
  check(JSON.stringify(ranges(pattern)) === "[[19,22],[30,33]]", "regex whole words");
  const lines = await buffer.find("^", { regex: true, range: { startByteOffset: 0, endByteOffset: 0 } });
  check(JSON.stringify(ranges(lines)) === "[[0,0]]", "empty regex match");
  const invalid = await buffer.find("(", { regex: true }).catch((error) => error);
  check(invalid.code === "InvalidQuery" && invalid.details.message.includes("unclosed group"), "invalid pattern");
  check((await buffer.find("(")).matches.length === 0, "a literal paren is no pattern");
  await expectCode(() => buffer.find("é", { range: { startByteOffset: 1, endByteOffset: 5 } }), "InvalidRange");
  await expectCode(() => buffer.find("é", { range: { startByteOffset: 0, endByteOffset: 1000 } }), "InvalidRange");
  let rejected = false;
  try { await buffer.find(7); } catch (error) { rejected = error instanceof TypeError; }
  check(rejected, "query type");
});
await commands.register("api.diff", async ({ buffer }) => {
  const shown = (result) => result.hunks.map((h) => `${h.old.start}-${h.old.end}:${h.new.start}-${h.new.end}`).join("|");
  const { revision } = await buffer.snapshot();
  // The buffer holds "one\r\ntwo\nthree\n".
  const same = await diff(buffer, buffer);
  check(same.hunks.length === 0 && same.oldRevision === revision && same.newRevision === revision, "buffer against itself");
  const strings = await diff("a\nb\n", "a\nc\nb\nd\n");
  check(shown(strings) === "1-1:1-2|2-2:3-4", "insertions");
  check(strings.oldRevision === undefined && strings.newRevision === undefined, "no revisions for strings");
  check(Object.isFrozen(strings) && Object.isFrozen(strings.hunks) && Object.isFrozen(strings.hunks[0].old), "frozen");
  const fromBuffer = await diff(buffer, "one\ntwo\nthree\n");
  check(shown(fromBuffer) === "0-1:0-1" && fromBuffer.oldRevision === revision, "CRLF differs by default");
  check((await diff(buffer, "one\ntwo\nthree\n", { ignoreWhitespace: true })).hunks.length === 0, "whitespace ignored");
  const toBuffer = await diff("one\r\nthree\n", buffer);
  check(shown(toBuffer) === "1-1:1-2" && toBuffer.newRevision === revision, "buffer as the new side");
  const spans = (list) => JSON.stringify(list.map((r) => [r.startByteOffset, r.endByteOffset]));
  const plain = await diff("let foo = 1;\n", "let bar = 1;\n");
  check(plain.hunks[0].oldRanges === undefined && plain.hunks[0].newRanges === undefined, "no ranges without inline");
  const words = await diff("let foo = 1;\n", "let bär = 1;\n", { inline: true });
  check(spans(words.hunks[0].oldRanges) === "[[4,7]]" && spans(words.hunks[0].newRanges) === "[[4,8]]", "word ranges");
  check(Object.isFrozen(words.hunks[0].oldRanges) && Object.isFrozen(words.hunks[0].newRanges[0]), "ranges frozen");
  const bufferWords = await diff(buffer, "one\r\nTWO\nthree\n", { inline: true });
  check(spans(bufferWords.hunks[0].oldRanges) === "[[5,8]]" && spans(bufferWords.hunks[0].newRanges) === "[[5,8]]", "ranges from a buffer");
  const insertion = await diff("a\n", "a\nb\n", { inline: true });
  check(insertion.hunks[0].oldRanges === undefined, "no ranges for an insertion");
  check((await diff("", "")).hunks.length === 0, "empty texts");
  check(shown(await diff("", "x")) === "0-0:0-1", "insertion into empty");
  check(shown(await diff("x\n", "x")) === "0-1:0-1", "trailing newline");
  for (const bad of [[1, ""], ["", {}], [null, ""], [{ lineCount() {} }, ""]]) {
    let rejected = false;
    try { await diff(...bad); } catch (error) { rejected = error instanceof TypeError; }
    check(rejected, "side type");
  }
  let badOption = false;
  try { await diff("", "", { ignoreWhitespace: 1 }); } catch (error) { badOption = error instanceof TypeError; }
  check(badOption, "option type");
  let badInline = false;
  try { await diff("", "", { inline: 1 }); } catch (error) { badInline = error instanceof TypeError; }
  check(badInline, "inline type");
});
await commands.register("api.replace", async ({ buffer }) => {
  const text = async () => (await buffer.snapshot()).text;
  const { revision } = await buffer.snapshot();
  const none = await buffer.replace("zzz", "y");
  check(none.count === 0 && !none.more && none.revision === revision, "no match commits nothing");
  await expectCode(() => buffer.replace("foo", "x", { ifRevision: revision + 5 }), "RevisionConflict");
  const invalid = await buffer.replace("(", "x", { regex: true }).catch((error) => error);
  check(invalid.code === "InvalidQuery" && invalid.details.message.includes("unclosed group"), "invalid pattern");
  await expectCode(() => buffer.replace("foo", "x", { range: { startByteOffset: 0, endByteOffset: 1000 } }), "InvalidRange");
  const first = await buffer.replace("foo", "x", { limit: 1, ifRevision: revision });
  check(first.count === 1 && first.more && first.revision === revision + 1, "limited replacement");
  check(await text() === "x Bar foo", "limited text");
  const all = await buffer.replace("(\\w+)", "<$1>", { regex: true, wholeWord: true });
  check(all.count === 3 && !all.more && all.revision === revision + 2, "one commit for all matches");
  check(await text() === "<x> <Bar> <foo>", "expanded text");
  let rejected = false;
  try { await buffer.replace("a", 7); } catch (error) { rejected = error instanceof TypeError; }
  check(rejected, "replacement type");
});
await commands.register("api.marks", async ({ buffer }) => {
  // "a\r\n" then "é😀": offset 3 is the start of "é".
  const { revision } = await buffer.snapshot();
  const mark = await buffer.createMark(3);
  check(await mark.position() === 3, "initial mark position");
  await buffer.applyEdits([{ range: { startByteOffset: 0, endByteOffset: 0 }, text: "xx" }], { ifRevision: revision });
  check(await mark.position() === 5, "mark follows an insertion before it");
  await expectCode(() => buffer.createMark(6), "InvalidRange");
  await expectCode(() => buffer.createMark(1_000_000), "InvalidRange");
  const other = await buffer.createMark(0);
  await other[Symbol.asyncDispose]();
  check(await other.position() === null, "disposed mark");
  await mark[Symbol.asyncDispose]();
  check(await mark.position() === null, "disposed mark stays gone");
});
await commands.register("api.clipboard", async () => {
  check(await workbench.readClipboardText() === null, "empty clipboard");
  await workbench.writeClipboardText("héllo");
  check(await workbench.readClipboardText() === "héllo", "read after write");
});
let saved;
await commands.register("api.editor", async ({ editor, buffer }) => {
  const selection = await editor.selection();
  check(selection.anchor === 2 && selection.caret === 6, "initial selection");
  saved = await editor.viewState();
  const target = (await buffer.lineRange(150)).startByteOffset;
  await editor.setSelection({ anchor: target, caret: target }, { reveal: "center" });
  const moved = await editor.selection();
  check(moved.anchor === target && moved.caret === target, "moved selection");
  await expectCode(() => editor.setSelection({ anchor: 0, caret: 1_000_000 }), "InvalidRange");
  const { revision } = await buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 });
  await editor.setSelection({ anchor: target, caret: target }, { ifRevision: revision });
  await expectCode(() => editor.setSelection({ anchor: 0, caret: 0 }, { ifRevision: revision + 1 }), "RevisionConflict");
  check((await editor.selection()).caret === target, "a conflict moves nothing");
});
await commands.register("api.step", async ({ editor, buffer }) => {
  const target = (await buffer.lineRange(3)).startByteOffset;
  await editor.setSelection({ anchor: target, caret: target });
});
await commands.register("api.hop", async ({ editor, buffer }) => {
  const target = (await buffer.lineRange(3)).startByteOffset;
  await editor.setSelection({ anchor: target, caret: target }, { jump: true });
});
await commands.register("api.restore", async ({ editor }) => {
  await editor.restoreViewState(saved);
});
await commands.register("api.stale", async ({ editor }) => {
  const state = await editor.viewState();
  await workbench.writeClipboardText("waiting");
  for (const operation of [() => editor.selection(), () => editor.viewState(), () => editor.restoreViewState(state), () => editor.setSelection({ anchor: 0, caret: 0 })]) {
    await expectCode(operation, "InvalidTarget");
  }
  await workbench.writeClipboardText("InvalidTarget");
});
await commands.register("api.noeditor", async ({ editor }) => {
  if (editor === null) commands.unavailable();
});
"#;

fn load(cx: &mut TestAppContext) -> Entity<crate::app::extensions::host::ProductExtensionHost> {
    use knot_protocol::ExtensionKey;
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        let execution = host
            .load_test_source(
                ExtensionKey::new(ExtensionId::new(720), ExtensionLifecycleId::new(1)),
                SOURCE,
            )
            .unwrap();
        cx.spawn(async move |_, _| {
            execution.await.unwrap();
        })
        .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("api.noeditor")
            .is_ok()
    });
    host
}

pub(super) fn active_editor(
    window: &Entity<KnotWindow>,
    cx: &mut TestAppContext,
) -> Entity<crate::app::editor::Editor> {
    cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_editor()
            .unwrap()
            .read(cx)
            .editor()
            .clone()
    })
}

#[gpui::test]
fn buffer_line_lookups_handle_crlf_and_multibyte_text(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("a\r\né😀\nthird")));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Lines", model.clone(), cx)
    });
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    let execution = dispatch_product_command(&window, native_window, "api.lines", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn buffer_word_at_returns_the_segment_at_a_byte_offset(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("foo.é  \n\nx")));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Word", model.clone(), cx)
    });
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    let execution = dispatch_product_command(&window, native_window, "api.word", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn buffer_find_returns_byte_ranges_options_and_revision(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    // Bytes: é 0..2, É 3..5, 😀 6..10, é 11..13, then "cat" at 19, 26 (inside
    // "concat"), and 30.
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("é É 😀 é xxxx cat concat cat")));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Find", model.clone(), cx)
    });
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    let execution = dispatch_product_command(&window, native_window, "api.find", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn diff_compares_strings_and_buffers_by_line(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("one\r\ntwo\nthree\n")));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Diff", model.clone(), cx)
    });
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    let execution = dispatch_product_command(&window, native_window, "api.diff", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn buffer_replace_commits_one_undo_step_per_call(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("foo Bar foo")));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Replace", model.clone(), cx)
    });
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    let execution = dispatch_product_command(&window, native_window, "api.replace", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    let text = |cx: &mut TestAppContext| model.read_with(cx, |model, _| model.text());
    assert_eq!(text(cx), "<x> <Bar> <foo>");
    model.update(cx, |model, _| model.undo().unwrap());
    assert_eq!(text(cx), "x Bar foo");
    model.update(cx, |model, _| model.undo().unwrap());
    assert_eq!(text(cx), "foo Bar foo");
}

#[gpui::test]
fn clipboard_text_reads_back_what_was_written(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("text")));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Clipboard", model.clone(), cx)
    });
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    let execution = dispatch_product_command(&window, native_window, "api.clipboard", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn buffer_marks_follow_edits_and_validate_offsets(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("a\r\né😀\nthird")));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Marks", model.clone(), cx)
    });
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    let execution = dispatch_product_command(&window, native_window, "api.marks", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn editor_handle_reads_moves_and_restores_the_captured_view(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    let text = (0..200)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Long", model.clone(), cx)
    });
    let (window, native_window) = product_window(document, model.clone(), cx);
    settle(cx);
    let editor = active_editor(&window, cx);
    let original = crate::app::editor::EditorViewState {
        anchor: 2,
        caret: 6,
        top: 0,
        scroll_x: 0.,
        folds: Vec::new(),
    };
    editor.update(cx, |editor, cx| {
        editor.restore_view_state(original.clone(), cx)
    });

    let execution = dispatch_product_command(&window, native_window, "api.editor", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    let target = cx.read(|cx| model.read(cx).line_range(150).start);
    cx.read(|cx| {
        let state = editor.read(cx).view_state(cx);
        assert_eq!((state.anchor, state.caret), (target, target));
        // The off-screen caret's line is centered rather than at an edge.
        let top_line = model.read(cx).line_of_offset(state.top);
        assert!(top_line > 100 && top_line < 150, "top line {top_line}");
    });

    let execution = dispatch_product_command(&window, native_window, "api.restore", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    cx.read(|cx| assert_eq!(editor.read(cx).view_state(cx), original));
}

#[gpui::test]
fn a_jump_selection_records_and_a_short_plain_one_does_not(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    let text = (0..30)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let document = documents.update(cx, |documents, cx| {
        documents.create_untitled("Long", model.clone(), cx)
    });
    let (window, native_window) = product_window(document, model.clone(), cx);
    settle(cx);
    let editor = active_editor(&window, cx);
    let line = |cx: &TestAppContext| {
        cx.read(|cx| {
            let caret = editor.read(cx).selection(cx).1;
            model.read(cx).line_of_offset(caret)
        })
    };
    let back = |cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, "workbench.back", cx);
        wait_for_command(execution, cx)
    };

    let execution = dispatch_product_command(&window, native_window, "api.step", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    assert_eq!(line(cx), 3);
    assert_eq!(back(cx), CommandOutcome::Unavailable);

    editor.update(cx, |editor, cx| editor.go_to_line_column(1, None, cx));
    let execution = dispatch_product_command(&window, native_window, "api.hop", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    assert_eq!(line(cx), 3);
    assert_eq!(back(cx), CommandOutcome::Completed);
    assert_eq!(line(cx), 0);
}

#[gpui::test]
fn editor_handle_rejects_after_its_view_closes(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = load(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    host.update(cx, |host, _| host.hold_clipboard_writes());
    let execution = dispatch_product_command(&window, native_window, "api.stale", cx);
    wait_for_api_condition(cx, |cx| host.read(cx).pending_view_request_count() == 1);
    window.update(cx, |window, cx| window.end(cx));
    host.update(cx, |host, cx| host.release_view_requests(cx));
    assert_eq!(
        wait_for_command(execution, cx),
        CommandOutcome::InvalidTarget
    );
    cx.read(|cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "InvalidTarget"
        )
    });
}

#[gpui::test]
fn commands_on_other_surfaces_have_no_editor(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    load(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    native_window.run(cx, |cx| {
        window.update(cx, |window, cx| {
            let (session, view) = window.create_terminal(cx);
            let pane = window.workbench.read(cx).focused_pane_id().unwrap();
            let tab = window.workbench.update(cx, |workbench, _| {
                workbench.open_terminal_tab(pane, session, view).unwrap()
            });
            window.activate_tab(pane, tab, cx);
        })
    });
    let execution = dispatch_product_command(&window, native_window, "api.noeditor", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Unavailable);
}

const HANDLE_SOURCE: &str = r#"
import { buffers, commands, workbench } from "knot";
let handle;
let closed = 0;
await commands.register("handle.attach", async () => {
  const { snapshot } = await workbench.observe(() => {});
  handle = await workbench.editor(snapshot.windows[0].panes[0].tabs.find((tab) => tab.target === snapshot.windows[0].panes[0].selected).root.target);
  handle.onDidClose(() => { closed += 1; });
  await handle.setKeyContext("held", true);
});
await commands.register("handle.decorate", async ({ editor, buffer }) => {
  const { revision } = await buffer.snapshot();
  const word = { range: { startByteOffset: 0, endByteOffset: 3 }, decoration: { color: "word", style: "background" } };
  await editor.setDecorations([word], { ifRevision: revision });
  let code = "accepted";
  try { await editor.setDecorations([], { ifRevision: revision + 1 }); } catch (error) { code = error.code; }
  await workbench.writeClipboardText(code);
});
await commands.register("handle.blocks", async () => {
  const source = await buffers.create({ text: "old one\nold two" });
  let range = "accepted";
  try {
    await handle.setBlocks([{ line: 0, source, lines: { start: 0, end: 1 }, highlights: [{ range: { startByteOffset: 3, endByteOffset: 1 }, color: "diff.removed.inline" }] }]);
  } catch (error) { range = error.name; }
  await handle.setBlocks([{
    line: 0, source, lines: { start: 0, end: 2 }, color: "diff.removed.background",
    highlights: [{ range: { startByteOffset: 4, endByteOffset: 7 }, color: "diff.removed.inline" }, { range: { startByteOffset: 6, endByteOffset: 11 }, color: "diff.removed.inline" }],
  }]);
  await source[Symbol.asyncDispose]();
  let code = "accepted";
  try { await handle.setBlocks([{ line: 0, source, lines: { start: 0, end: 1 } }]); } catch (error) { code = error.code; }
  await workbench.writeClipboardText(`${range}:${code}`);
});
await commands.register("handle.annotate", async () => {
  const outcome = async (items) => {
    try { await handle.setAnnotations(items); return "accepted"; } catch (error) { return error.name; }
  };
  const report = [
    await outcome([{ lines: { start: 1, end: 1 }, text: "x" }]),
    await outcome([{ lines: { start: 0, end: 2 }, text: "x" }, { lines: { start: 1, end: 3 }, text: "y" }]),
    await outcome([{ lines: { start: 0, end: 1 }, text: "two\nlines" }]),
    await outcome([{ lines: { start: 0, end: 1 }, text: "x", hover: "" }]),
    await outcome([
      { lines: { start: 1, end: 3 }, text: "b", background: "vcs.blame.age1" },
      { lines: { start: 0, end: 1 }, text: "a", color: "comment", hover: "Commit a", command: { name: "show", arguments: { id: "a" } } },
    ]),
  ];
  await workbench.writeClipboardText(report.join(","));
});
await commands.register("handle.unannotate", async () => { await handle.setAnnotations([]); });
await commands.register("handle.block", async () => { await handle.setCursorStyle("block"); });
await commands.register("handle.underline", async () => { await handle.setCursorStyle("underline"); });
await commands.register("handle.plain", async () => { await handle.setCursorStyle(null); });
await commands.register("handle.scroll", async () => {
  await handle.setSelection({ anchor: 0, caret: 0 }, { reveal: "top" });
  await handle.scrollBy(4);
  await handle.scrollBy(-1);
  const { first, rows } = await handle.viewport();
  const { caret } = await handle.selection();
  await workbench.writeClipboardText(`${first}:${rows}:${caret}`);
});
await commands.register("handle.rows", async () => {
  const outcome = async (query) => {
    try { return String(await query()); } catch (error) { return error.name === "TypeError" ? "TypeError" : error.code; }
  };
  const report = [
    await outcome(async () => (await handle.rowAt(0)).line),
    await outcome(async () => (await handle.rowAt(2)).line),
    await outcome(async () => (await handle.rowAt(1000)).line),
    await outcome(() => handle.rowOf(1, 2)),
    await outcome(() => handle.rowOf(1, 9)),
    await outcome(() => handle.rowOf(7, 0)),
    await outcome(() => handle.rowAt(-1)),
    await outcome(() => handle.rowOf(0, 1.5)),
    await outcome(() => handle.scrollBy(0.5)),
  ];
  await workbench.writeClipboardText(report.join(","));
});
await commands.register("handle.fold", async () => {
  const outcome = async (query) => {
    try { return String(await query()); } catch (error) { return error.name === "TypeError" ? "TypeError" : error.code; }
  };
  const report = [
    await outcome(() => handle.fold({ start: 1, end: 5 })),
    await outcome(() => handle.fold({ start: 2, end: 3 })),
    await outcome(() => handle.fold({ start: 7, end: 99 })),
    await outcome(() => handle.fold({ start: 3, end: 3 })),
    await outcome(() => handle.fold({ start: 3.5, end: 4 })),
    JSON.stringify(await handle.folds()),
    JSON.stringify((await handle.rowAt(3))),
    await outcome(() => handle.unfold({ start: 1, end: 5 })),
    JSON.stringify(await handle.folds()),
    JSON.stringify(await handle.foldRegions()),
  ];
  await workbench.writeClipboardText(report.join("|"));
});
await commands.register("handle.center", async ({ buffer }) => {
  const line = await buffer.lineRange(50);
  await handle.setSelection({ anchor: line.startByteOffset, caret: line.startByteOffset }, { reveal: "always-center" });
});
await commands.register("handle.measure", async () => {
  const outcome = async (measure) => {
    try { return String(await measure()); } catch (error) { return error.code; }
  };
  const report = [
    await outcome(() => handle.cellsBefore(0, 1)),
    await outcome(() => handle.cellsBefore(0, 4)),
    await outcome(() => handle.cellsBefore(0, 2)),
    await outcome(() => handle.columnAtCells(0, 2)),
    await outcome(() => handle.columnAtCells(0, 3)),
    await outcome(() => handle.columnAtCells(1, 1)),
    await outcome(() => handle.cellsBefore(1, 2)),
    await outcome(() => handle.cellsBefore(5, 0)),
    await outcome(() => handle.columnAtCells(9, 0)),
  ];
  await workbench.writeClipboardText(report.join(","));
});
await commands.register("handle.captured", async (context) => {
  const { snapshot } = await workbench.observe(() => {});
  const tab = snapshot.windows[0].panes.flatMap((pane) => pane.tabs).find((tab) => tab.kind === "document");
  await workbench.writeClipboardText(
    [context.target.focusedView === tab.root.target, context.target.viewChain.length, context.editor !== null].join(","),
  );
});
await commands.register("handle.move", async () => {
  await handle.setSelection({ anchor: 1, caret: 1 });
});
await commands.register("handle.focus", async () => {
  let code = "ok";
  try { await handle.focus(); } catch (error) { code = error.code; }
  await workbench.writeClipboardText(code);
});
await commands.register("handle.report", async () => {
  let code = "ok";
  try { await handle.selection(); } catch (error) { code = error.code; }
  let other = "ok";
  try { await workbench.editor({}); } catch (error) { other = error.code; }
  await workbench.writeClipboardText(`${code}:${closed}:${other}`);
});
"#;

fn load_handle_extension(
    cx: &mut TestAppContext,
) -> (
    Entity<crate::app::extensions::host::ProductExtensionHost>,
    ExtensionKey,
) {
    use knot_protocol::ExtensionKey;
    let host = cx.update(super::super::super::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(721), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, HANDLE_SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("handle.report")
            .is_ok()
    });
    (host, key)
}

fn handle_focus(
    window: &Entity<KnotWindow>,
    native_window: impl WindowHandle,
    cx: &mut TestAppContext,
) -> String {
    let execution = dispatch_product_command(window, native_window, "handle.focus", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap())
}

fn handle_report(
    window: &Entity<KnotWindow>,
    native_window: impl WindowHandle,
    cx: &mut TestAppContext,
) -> String {
    let execution = dispatch_product_command(window, native_window, "handle.report", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap())
}

#[gpui::test]
fn editor_handle_outlives_its_command_and_rejects_once_its_view_is_gone(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (_host, _) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    // A second tab, so that moving the active one leaves its pane occupied.
    let second_model = cx.new(|_| Buffer::new(BufferModel::from_text("abc")));
    let second = documents.update(cx, |documents, cx| {
        documents.create_untitled("Second", second_model.clone(), cx)
    });
    window.update(cx, |window, cx| {
        let pane = window.workbench.read(cx).focused_pane_id().unwrap();
        window.workbench.update(cx, |workbench, cx| {
            workbench
                .open_tab_for_document(pane, second, second_model, cx)
                .unwrap();
        });
    });
    settle(cx);
    let editor = active_editor(&window, cx);

    let execution = dispatch_product_command(&window, native_window, "handle.attach", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    cx.read(|cx| assert_eq!(editor.read(cx).key_contexts(), ["held"]));

    // A later command acts through the handle; the target is not rejected
    // for lacking a capture, and a non-target is an InvalidTarget.
    let execution = dispatch_product_command(&window, native_window, "handle.move", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    cx.read(|cx| assert_eq!(editor.read(cx).selection(cx), (1, 1)));
    assert_eq!(
        handle_report(&window, native_window, cx),
        "ok:0:InvalidTarget"
    );

    // Moving the tab to another pane keeps its view, so the handle holds.
    let execution =
        dispatch_product_command(&window, native_window, "workbench.move-tab-right", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    settle(cx);
    assert_eq!(
        handle_report(&window, native_window, cx),
        "ok:0:InvalidTarget"
    );

    // Focusing the handle's editor returns to its pane after focus left it.
    window.update(cx, |window, cx| {
        let (pane, tab) = {
            let workbench = window.workbench.read(cx);
            let first = &workbench.panes()[0];
            (first.id(), first.active_tab_id())
        };
        window.activate_tab(pane, tab, cx);
    });
    settle(cx);
    assert_ne!(active_editor(&window, cx), editor);
    assert_eq!(handle_focus(&window, native_window, cx), "ok");
    assert_eq!(active_editor(&window, cx), editor);

    // Closing the tab ends the handle, once.
    let execution = dispatch_product_command(&window, native_window, "workbench.close-tab", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    settle(cx);
    assert_eq!(
        handle_report(&window, native_window, cx),
        "InvalidTarget:1:InvalidTarget"
    );
    assert_eq!(
        handle_report(&window, native_window, cx),
        "InvalidTarget:1:InvalidTarget"
    );
    assert_eq!(handle_focus(&window, native_window, cx), "InvalidTarget");
}

#[gpui::test]
fn editor_handle_rejects_after_closure_replaces_its_tab(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (_host, _) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    settle(cx);
    let execution = dispatch_product_command(&window, native_window, "handle.attach", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);

    // Closing the only tab makes the window present a fresh untitled one; the
    // handle never follows it.
    let execution = dispatch_product_command(&window, native_window, "workbench.close-tab", cx);
    wait_for_command(execution, cx);
    settle(cx);
    assert_eq!(
        handle_report(&window, native_window, cx),
        "InvalidTarget:1:InvalidTarget"
    );
}

#[gpui::test]
fn editor_handle_key_contexts_end_with_their_lifecycle(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (host, key) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    settle(cx);
    let editor = active_editor(&window, cx);
    let execution = dispatch_product_command(&window, native_window, "handle.attach", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    cx.read(|cx| assert_eq!(editor.read(cx).key_contexts(), ["held"]));
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    cx.read(|cx| assert!(editor.read(cx).key_contexts().is_empty()));
}

#[gpui::test]
fn editor_handle_cursor_style_follows_the_latest_choice_and_ends_with_its_lifecycle(
    cx: &mut TestAppContext,
) {
    use crate::app::editor::CaretShape;
    let documents = install_globals(cx);
    let (host, key) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    settle(cx);
    let editor = active_editor(&window, cx);
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    run("handle.attach", cx);
    cx.read(|cx| assert_eq!(editor.read(cx).caret_shape(), CaretShape::Bar));
    run("handle.block", cx);
    cx.read(|cx| assert_eq!(editor.read(cx).caret_shape(), CaretShape::Block));
    run("handle.underline", cx);
    cx.read(|cx| assert_eq!(editor.read(cx).caret_shape(), CaretShape::Underline));
    run("handle.plain", cx);
    cx.read(|cx| assert_eq!(editor.read(cx).caret_shape(), CaretShape::Bar));
    run("handle.block", cx);
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    cx.read(|cx| assert_eq!(editor.read(cx).caret_shape(), CaretShape::Bar));
}

#[gpui::test]
fn view_decorations_paint_only_their_view_and_end_with_its_tab_or_lifecycle(
    cx: &mut TestAppContext,
) {
    let documents = install_globals(cx);
    let (host, key) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    settle(cx);
    cx.update(|cx| {
        model.update(cx, |model, cx| {
            model.replace(0..0, "foo bar").unwrap();
            cx.notify();
        });
    });
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    let painted = |editor: &Entity<crate::app::editor::Editor>, cx: &mut TestAppContext| {
        cx.read(|cx| {
            editor
                .read(cx)
                .decorations()
                .iter()
                .map(|d| (d.start..d.end, d.key.clone()))
                .collect::<Vec<_>>()
        })
    };
    let first = active_editor(&window, cx);
    run(SPLIT_HORIZONTAL_COMMAND, cx);
    settle(cx);
    let second = active_editor(&window, cx);
    assert_ne!(first.entity_id(), second.entity_id());
    let anchors = |cx: &mut TestAppContext| cx.read(|cx| model.read(cx).anchored_range_count());
    let before = anchors(cx);

    // The focused split's editor paints the set; the other view of the
    // buffer does not, and a stale revision is rejected.
    run("handle.decorate", cx);
    let reported = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(reported, "RevisionConflict");
    assert_eq!(painted(&second, cx), [(0..3, "word".to_owned())]);
    assert!(painted(&first, cx).is_empty());

    // Closing the tab releases the view, its decoration included, and
    // leaves the other view of the buffer clean.
    let closed = second.downgrade();
    drop(second);
    run(CLOSE_TAB_COMMAND, cx);
    settle(cx);
    assert!(closed.upgrade().is_none());
    assert_eq!(anchors(cx), before - 1);
    assert_eq!(active_editor(&window, cx).entity_id(), first.entity_id());
    assert!(painted(&first, cx).is_empty());

    // Teardown clears what the lifecycle set.
    run("handle.decorate", cx);
    assert_eq!(painted(&first, cx), [(0..3, "word".to_owned())]);
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    assert!(painted(&first, cx).is_empty());
}

#[allow(clippy::single_range_in_vec_init)]
#[gpui::test]
fn block_rows_show_a_source_buffer_above_a_line_until_the_lifecycle_ends(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (host, key) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    settle(cx);
    cx.update(|cx| {
        model.update(cx, |model, cx| {
            model.replace(0..0, "foo\nbar").unwrap();
            cx.notify();
        });
    });
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    let editor = active_editor(&window, cx);
    let shown = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            let editor = editor.read(cx);
            (0..editor.wrap().row_count())
                .filter_map(|row| editor.wrap().block_row(row))
                .map(|row| {
                    let marks = row.block_line.marks.iter().map(|(range, _)| range.clone());
                    (row.line, row.block_line.text.clone(), marks.collect())
                })
                .collect::<Vec<_>>()
        })
    };
    run("handle.attach", cx);
    // The source ends after the rows are set; the second set names it and is
    // refused, so the first rows stay as they were.
    run("handle.blocks", cx);
    let reported = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(reported, "RangeError:BufferClosed");
    assert_eq!(
        shown(cx),
        [
            (0, "old one".to_owned(), vec![4..7, 6..7]),
            (0, "old two".to_owned(), vec![0..3]),
        ]
    );

    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    assert!(shown(cx).is_empty());
}

#[gpui::test]
fn annotations_fill_the_lane_until_cleared_or_the_lifecycle_ends(cx: &mut TestAppContext) {
    use knot_model::editor::Annotation;
    let documents = install_globals(cx);
    let (host, key) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    settle(cx);
    cx.update(|cx| {
        model.update(cx, |model, cx| {
            model.replace(0..0, "a\nb\nc").unwrap();
            cx.notify();
        });
    });
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    let editor = active_editor(&window, cx);
    let lane = |cx: &mut TestAppContext| cx.read(|cx| editor.read(cx).annotations().to_vec());
    run("handle.attach", cx);
    run("handle.annotate", cx);
    let reported = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(
        reported,
        "RangeError,RangeError,TypeError,TypeError,accepted"
    );
    let first = Annotation {
        lines: 0..1,
        text: "a".into(),
        color: Some("comment".into()),
        background: None,
        hover: Some("Commit a".into()),
        command: Some(knot_protocol::ContributionCommand {
            name: "show".into(),
            arguments: [("id".to_owned(), CommandArgumentValue::String("a".into()))].into(),
        }),
    };
    let second = Annotation {
        lines: 1..3,
        text: "b".into(),
        color: None,
        background: Some("vcs.blame.age1".into()),
        hover: None,
        command: None,
    };
    assert_eq!(lane(cx), [first.clone(), second]);

    run("handle.unannotate", cx);
    assert!(lane(cx).is_empty());
    run("handle.annotate", cx);
    assert_eq!(lane(cx)[0], first);
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    assert!(lane(cx).is_empty());
}

#[gpui::test]
fn editor_handle_scrolls_and_reports_the_viewport(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (_host, _) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model.clone(), cx);
    settle(cx);
    cx.update(|cx| {
        model.update(cx, |model, cx| {
            model.replace(0..0, &"line\n".repeat(100)).unwrap();
            cx.notify();
        });
    });
    settle(cx);
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    run("handle.attach", cx);
    // Scrolls three lines down; the caret stays on line 0.
    run("handle.scroll", cx);
    let reported = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    // Painting measures the viewport, so only the first line and caret are
    // exact.
    let parts = reported.split(':').collect::<Vec<_>>();
    assert_eq!((parts[0], parts[2]), ("3", "0"), "{reported}");
    assert!(parts[1].parse::<usize>().unwrap() >= 3, "{reported}");
}

#[gpui::test]
fn editor_handle_measures_display_cells_and_rejects_bad_positions(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (_host, _) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    settle(cx);
    cx.update(|cx| {
        model.update(cx, |model, cx| {
            model.replace(0..0, "a漢b\n\tc").unwrap();
            cx.notify();
        });
    });
    settle(cx);
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    run("handle.attach", cx);
    run("handle.measure", cx);
    // 漢 covers cells 1 and 2, and the tab on the second line covers cell 1.
    let reported = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(
        reported,
        "1,3,InvalidRange,1,4,0,5,InvalidRange,InvalidRange"
    );
}

#[gpui::test]
fn editor_handle_maps_rows_validates_arguments_and_always_centers(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (_host, _) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model.clone(), cx);
    settle(cx);
    cx.update(|cx| {
        model.update(cx, |model, cx| {
            model.replace(0..0, "a漢b\n\tc").unwrap();
            cx.notify();
        });
    });
    settle(cx);
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    run("handle.attach", cx);
    run("handle.rows", cx);
    // Without wrapping rows are lines; rows past the end clamp to the last.
    let reported = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(
        reported,
        "0,1,1,1,InvalidRange,InvalidRange,TypeError,TypeError,TypeError"
    );

    cx.update(|cx| {
        model.update(cx, |model, cx| {
            let end = model.len();
            model.replace(end..end, &"\nline".repeat(100)).unwrap();
            cx.notify();
        });
    });
    settle(cx);
    let editor = active_editor(&window, cx);
    run("handle.center", cx);
    settle(cx);
    let top = cx.read(|cx| editor.read(cx).view_state(cx).top);
    assert!(top > 0, "line 50 centers a viewport that began at line 0");
}

#[gpui::test]
#[allow(clippy::single_range_in_vec_init)]
fn editor_handle_folds_lines_and_counts_only_the_rows_left_visible(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (_host, _) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    settle(cx);
    cx.update(|cx| {
        model.update(cx, |model, cx| {
            model.replace(0..0, &"line\n".repeat(10)).unwrap();
            cx.notify();
        });
    });
    settle(cx);
    let editor = active_editor(&window, cx);
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    run("handle.attach", cx);
    run("handle.fold", cx);
    let reported = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(
        reported,
        concat!(
            "undefined|undefined|InvalidRange|TypeError|TypeError|",
            r#"[{"start":1,"end":5,"hidden":false},{"start":2,"end":3,"hidden":false}]|"#,
            r#"{"line":7,"column":0}|"#,
            r#"undefined|[{"start":2,"end":3,"hidden":false}]|[]"#,
        )
    );
    cx.read(|cx| assert_eq!(editor.read(cx).folds(), [2..4]));
}

const FOLDS_SOURCE: &str = r#"
import { commands, workbench } from "knot";
let handle;
await commands.register("folds.attach", async () => {
  const { snapshot } = await workbench.observe(() => {});
  handle = await workbench.editor(snapshot.windows[0].panes[0].tabs.find((tab) => tab.target === snapshot.windows[0].panes[0].selected).root.target);
  await handle.onDidChangeFolds(async (folds) => {
    await workbench.writeClipboardText(JSON.stringify(folds));
  });
});
await commands.register("folds.hide", async () => {
  await handle.fold({ start: 2, end: 5 }, { hidden: true });
});
await commands.register("folds.hide-one", async () => {
  await handle.fold({ start: 7, end: 7 }, { hidden: true });
});
await commands.register("folds.hide-bad", async () => {
  try { await handle.fold({ start: 1, end: 2 }, { hidden: "yes" }); } catch (error) {
    await workbench.writeClipboardText(error.name);
  }
});
"#;

#[gpui::test]
#[allow(clippy::single_range_in_vec_init)]
fn hidden_folds_follow_the_api_and_every_fold_change_notifies(cx: &mut TestAppContext) {
    use knot_protocol::ExtensionKey;
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(724), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, FOLDS_SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("folds.attach")
            .is_ok()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    model.update(cx, |model, _| {
        model.replace(0..0, &"line\n".repeat(10)).unwrap()
    });
    let window = headless_window(document, model, cx);
    let native_window = Headless;
    settle(cx);
    let editor = active_editor(&window, cx);
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    run("folds.attach", cx);

    run("folds.hide", cx);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).as_deref() == Some(r#"[{"start":2,"end":5,"hidden":true}]"#)
    });
    cx.read(|cx| assert_eq!(editor.read(cx).hidden_folds(), [2..6]));

    // A single line may hide, and a native reveal notifies too.
    run("folds.hide-one", cx);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).as_deref()
            == Some(r#"[{"start":2,"end":5,"hidden":true},{"start":7,"end":7,"hidden":true}]"#)
    });
    editor.update(cx, |editor, cx| {
        editor.reveal_fold(&(2..6), crate::app::editor::FoldReveal::All, cx)
    });
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).as_deref() == Some(r#"[{"start":7,"end":7,"hidden":true}]"#)
    });

    run("folds.hide-bad", cx);
    wait_for_api_condition(cx, |cx| clipboard_text(cx).as_deref() == Some("TypeError"));
}

const VIEWPORT_SOURCE: &str = r#"
import { commands, workbench } from "knot";
let handle;
let listener;
let turns = 0;
await commands.register("viewport.attach", async () => {
  const { snapshot } = await workbench.observe(() => {});
  handle = await workbench.editor(snapshot.windows[0].panes[0].tabs.find((tab) => tab.target === snapshot.windows[0].panes[0].selected).root.target);
  let code = "accepted";
  try { await handle.scrollTo(-1); } catch (error) { code = error.name; }
  await workbench.writeClipboardText(code);
  listener = await handle.onDidChangeViewport(async ({ first, rows, top, line }) => {
    turns += 1;
    await workbench.writeClipboardText(`${turns}:${first}:${rows}:${top}:${line}`);
  });
});
await commands.register("viewport.scroll-by", async () => { await handle.scrollBy(5); });
await commands.register("viewport.scroll-to", async () => { await handle.scrollTo(40); });
await commands.register("viewport.scroll-to-fraction", async () => { await handle.scrollTo(40.5); });
await commands.register("viewport.scroll-to-line", async () => { await handle.scrollToLine(30.25); });
await commands.register("viewport.fold", async () => { await handle.fold({ start: 41, end: 99 }); });
await commands.register("viewport.dispose", async () => { await listener[Symbol.asyncDispose](); });
"#;

#[gpui::test]
fn viewport_notifications_follow_layouts_until_disposed(cx: &mut TestAppContext) {
    use knot_protocol::ExtensionKey;
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(725), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, VIEWPORT_SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("viewport.attach")
            .is_ok()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    model.update(cx, |model, _| {
        model.replace(0..0, &"line\n".repeat(100)).unwrap()
    });
    let (window, native_window) = product_window(document, model, cx);
    settle(cx);
    let editor = active_editor(&window, cx);
    let run = |name: &'static str, cx: &mut TestAppContext| {
        let execution = dispatch_product_command(&window, native_window, name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    };
    let viewport = |cx: &mut TestAppContext| cx.read(|cx| editor.read(cx).viewport());
    // A negative row is a TypeError.
    run("viewport.attach", cx);
    assert_eq!(cx.read(clipboard_text).as_deref(), Some("TypeError"));

    run("viewport.scroll-by", cx);
    let (first, rows) = viewport(cx);
    assert_eq!(first, 5);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).is_some_and(|text| text.ends_with(&format!(":5:{rows}:5:5")))
    });

    // A resize changes the row count.
    let mut window_cx = VisualTestContext::from_window(native_window, cx);
    window_cx.simulate_resize(gpui::size(px(800.), px(200.)));
    window_cx.refresh().unwrap();
    settle(cx);
    let (_, resized) = viewport(cx);
    assert_ne!(resized, rows);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).is_some_and(|text| text.ends_with(&format!(":5:{resized}:5:5")))
    });

    // `scrollTo` puts the row at the top without moving the caret.
    run("viewport.scroll-to", cx);
    assert_eq!(viewport(cx).0, 40);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).is_some_and(|text| text.ends_with(&format!(":40:{resized}:40:40")))
    });
    cx.read(|cx| assert_eq!(editor.read(cx).view_state(cx).caret, 0));

    // A fractional row scrolls part of a row, and the viewport reports it.
    run("viewport.scroll-to-fraction", cx);
    let (first, rows) = viewport(cx);
    assert_eq!(first, 41);
    cx.read(|cx| assert_eq!(editor.read(cx).scroll_top(), 40.5));
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).is_some_and(|text| text.ends_with(&format!(":41:{rows}:40.5:40.5")))
    });

    // `scrollToLine` puts a fractional buffer line at the top.
    run("viewport.scroll-to-line", cx);
    let (first, rows) = viewport(cx);
    assert_eq!(first, 31);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).is_some_and(|text| text.ends_with(&format!(":31:{rows}:30.25:30.25")))
    });
    run("viewport.scroll-to-fraction", cx);
    settle(cx);

    // A fold below the top leaves fewer rows than the viewport holds.
    run("viewport.fold", cx);
    settle(cx);
    let folded = viewport(cx);
    assert!(folded.1 < resized, "{folded:?}");
    let (top, line) = cx.read(|cx| (editor.read(cx).scroll_top(), editor.read(cx).scroll_line()));
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx)
            .is_some_and(|text| text.ends_with(&format!(":{}:{}:{top}:{line}", folded.0, folded.1)))
    });

    // A disposed listener hears nothing more.
    run("viewport.dispose", cx);
    cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("quiet".into())));
    run("viewport.scroll-by", cx);
    settle(cx);
    assert_eq!(cx.read(clipboard_text).as_deref(), Some("quiet"));

    // Unloading the lifecycle drops the watch; layouts after it are harmless.
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    editor.update(cx, |editor, cx| editor.scroll_to_row(0., cx));
    settle(cx);
    assert_eq!(viewport(cx).0, 0);
}

const SELECTION_SOURCE: &str = r#"
import { commands, workbench } from "knot";
const log = [];
await commands.register("selection.attach", async () => {
  const { snapshot } = await workbench.observe(() => {});
  const handle = await workbench.editor(snapshot.windows[0].panes[0].tabs.find((tab) => tab.target === snapshot.windows[0].panes[0].selected).root.target);
  // Logs the payload's caret beside the caret read after a held request. The
  // first turn takes one more round trip, so a turn running beside it would
  // log first.
  await handle.onDidChangeSelection(async ({ caret }) => {
    await workbench.writeClipboardText("busy");
    if (caret === 1) await handle.selection();
    log.push(`${caret}:${(await handle.selection()).caret}`);
    await workbench.writeClipboardText(log.join(" "));
  });
});
"#;

fn clipboard_text(cx: &gpui::App) -> Option<String> {
    cx.read_from_clipboard()?.text()
}

#[gpui::test]
fn selection_notifications_coalesce_and_carry_the_selection_at_turn_start(cx: &mut TestAppContext) {
    use knot_protocol::ExtensionKey;
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(722), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, SELECTION_SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("selection.attach")
            .is_ok()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    model.update(cx, |model, _| model.replace(0..0, "abcdefghij").unwrap());
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    settle(cx);
    let editor = active_editor(&window, cx);
    let move_to = |caret: usize, cx: &mut TestAppContext| {
        editor.update(cx, |editor, cx| {
            editor.set_selection(caret, caret, crate::app::editor::Reveal::Nearest, cx)
        })
    };
    let execution = dispatch_product_command(&window, native_window, "selection.attach", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);

    // An unchanged selection notifies nobody.
    move_to(0, cx);
    settle(cx);
    assert_eq!(cx.read(clipboard_text), None);

    // The first change starts a listener turn that stays busy; three more
    // changes meanwhile produce exactly one further notification, which waits
    // for the busy one. Each payload is the caret when its turn started, while
    // the read after the held request sees the final one.
    host.update(cx, |host, _| host.hold_clipboard_writes());
    move_to(1, cx);
    wait_for_api_condition(cx, |cx| host.read(cx).pending_view_request_count() == 1);
    for caret in [2, 3, 4] {
        move_to(caret, cx);
    }
    settle(cx);
    host.update(cx, |host, cx| host.release_view_requests(cx));
    wait_for_api_condition(cx, |cx| clipboard_text(cx).as_deref() == Some("1:4 4:4"));
    settle(cx);
    assert_eq!(cx.read(clipboard_text).as_deref(), Some("1:4 4:4"));

    // Typing moves the caret, which is a selection change too.
    native_window.run(cx, |cx| {
        window.update(cx, |window, cx| window.focus_active_editor(cx))
    });
    type_text(&window, "x", cx);
    wait_for_api_condition(cx, |cx| {
        clipboard_text(cx).as_deref() == Some("1:4 4:4 5:5")
    });
}

const UNDO_GROUP_SOURCE: &str = r#"
import { commands, workbench } from "knot";
let handle;
let group;
let result = "";
await commands.register("group.attach", async () => {
  const { snapshot } = await workbench.observe(() => {});
  handle = await workbench.editor(snapshot.windows[0].panes[0].tabs.find((tab) => tab.target === snapshot.windows[0].panes[0].selected).root.target);
});
await commands.register("group.begin", async () => {
  group = await handle.beginUndoGroup();
});
await commands.register("group.again", async () => {
  try { await handle.beginUndoGroup(); result = "opened"; } catch (error) { result = error.code; }
  await workbench.writeClipboardText(result);
});
await commands.register("group.edit", async ({ buffer }) => {
  const { revision } = await buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 });
  await buffer.applyEdits([{ range: { startByteOffset: 0, endByteOffset: 3 }, text: "" }], { ifRevision: revision });
});
await commands.register("group.end", async () => {
  await group[Symbol.asyncDispose]();
});
"#;

fn undo_group_fixture(
    cx: &mut TestAppContext,
) -> (
    Entity<crate::app::extensions::host::ProductExtensionHost>,
    ExtensionKey,
    Entity<KnotWindow>,
    Headless,
    Entity<crate::app::editor::Editor>,
    Entity<Buffer>,
) {
    use knot_protocol::ExtensionKey;
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(722), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, UNDO_GROUP_SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("group.end")
            .is_ok()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    settle(cx);
    let editor = active_editor(&window, cx);
    let execution = dispatch_product_command(&window, native_window, "group.attach", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    (host, key, window, native_window, editor, model)
}

fn run_group_command(
    window: &Entity<KnotWindow>,
    native_window: impl WindowHandle,
    name: &'static str,
    cx: &mut TestAppContext,
) {
    let execution = dispatch_product_command(window, native_window, name, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

fn type_in(editor: &Entity<crate::app::editor::Editor>, text: &str, cx: &mut TestAppContext) {
    editor.update(cx, |editor, cx| editor.type_text(None, text, cx));
}

#[gpui::test]
fn an_undo_group_makes_edits_and_typing_across_commands_one_step(cx: &mut TestAppContext) {
    let (_host, _, window, native_window, editor, model) = undo_group_fixture(cx);
    type_in(&editor, "one two", cx);
    native_window.run(cx, |cx| {
        editor.update(cx, |view, cx| view.break_history_group(cx))
    });
    run_group_command(&window, native_window, "group.begin", cx);
    run_group_command(&window, native_window, "group.edit", cx);
    // The caret moves between commands; the group stays open.
    native_window.run(cx, |cx| {
        editor.update(cx, |view, cx| view.break_history_group(cx))
    });
    type_in(&editor, "X", cx);
    native_window.run(cx, |cx| {
        editor.update(cx, |view, cx| view.break_history_group(cx))
    });
    type_in(&editor, "Y", cx);
    run_group_command(&window, native_window, "group.end", cx);
    cx.read(|cx| assert_eq!(model.read(cx).text(), " twoXY"));

    model.update(cx, |model, _| assert!(model.undo().unwrap()));
    cx.read(|cx| assert_eq!(model.read(cx).text(), "one two"));
    model.update(cx, |model, _| assert!(model.redo().unwrap()));
    cx.read(|cx| assert_eq!(model.read(cx).text(), " twoXY"));
}

#[gpui::test]
fn a_second_undo_group_is_rejected_until_the_first_ends(cx: &mut TestAppContext) {
    let (_host, _, window, native_window, _editor, _model) = undo_group_fixture(cx);
    run_group_command(&window, native_window, "group.begin", cx);
    run_group_command(&window, native_window, "group.again", cx);
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "OperationInProgress"
    );
    run_group_command(&window, native_window, "group.end", cx);
    run_group_command(&window, native_window, "group.again", cx);
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "opened"
    );
}

#[gpui::test]
fn an_undo_group_ends_with_its_lifecycle_or_its_tab(cx: &mut TestAppContext) {
    let (host, key, window, native_window, editor, model) = undo_group_fixture(cx);
    type_in(&editor, "ab", cx);
    native_window.run(cx, |cx| {
        editor.update(cx, |view, cx| view.break_history_group(cx))
    });
    run_group_command(&window, native_window, "group.begin", cx);
    type_in(&editor, "c", cx);
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    // Typing after the lifecycle ended is a separate step.
    native_window.run(cx, |cx| {
        editor.update(cx, |view, cx| view.break_history_group(cx))
    });
    type_in(&editor, "d", cx);
    model.update(cx, |model, _| assert!(model.undo().unwrap()));
    cx.read(|cx| assert_eq!(model.read(cx).text(), "abc"));
    host.read_with(cx, |host, _| assert_eq!(host.open_undo_group_count(), 0));
}

#[gpui::test]
fn an_undo_group_ends_when_its_tab_closes(cx: &mut TestAppContext) {
    let (host, _, window, native_window, _editor, _model) = undo_group_fixture(cx);
    run_group_command(&window, native_window, "group.begin", cx);
    host.read_with(cx, |host, _| assert_eq!(host.open_undo_group_count(), 1));
    let execution = dispatch_product_command(&window, native_window, "workbench.close-tab", cx);
    wait_for_command(execution, cx);
    settle(cx);
    host.read_with(cx, |host, _| assert_eq!(host.open_undo_group_count(), 0));
}

const RECORDING_SOURCE: &str = r#"
import { commands, keymaps, workbench } from "knot";
let handle;
const recordings = {};
let last = [];
await commands.register("rec.attach", async () => {
  const { snapshot } = await workbench.observe(() => {});
  handle = await workbench.editor(snapshot.windows[0].panes[0].tabs.find((tab) => tab.target === snapshot.windows[0].panes[0].selected).root.target);
});
await commands.register("rec.start", async ({ arguments: { name } }) => {
  recordings[name] = await handle.record();
});
await commands.register("rec.stop", async ({ arguments: { name } }) => {
  last = await recordings[name].stop();
  await workbench.writeClipboardText(JSON.stringify(last));
});
await commands.register("rec.dispose", async ({ arguments: { name } }) => {
  await recordings[name][Symbol.asyncDispose]();
  const entries = await recordings[name].stop();
  await workbench.writeClipboardText(JSON.stringify(entries));
});
await commands.register("rec.replay", async () => {
  for (const entry of last) await commands.invoke(entry.command, entry.arguments);
});
await commands.register("rec.child", async () => {
  await commands.invoke("editor.type", { text: "child" });
});
await commands.register("rec.bound", () => {});
await commands.register("rec.text", () => {});
keymaps.bind("f9", "rec.bound");
"#;

fn recording_fixture(
    cx: &mut TestAppContext,
) -> (
    Entity<crate::app::extensions::host::ProductExtensionHost>,
    ExtensionKey,
    Entity<KnotWindow>,
    Entity<crate::app::editor::Editor>,
    Entity<Buffer>,
) {
    use knot_protocol::ExtensionKey;
    let documents = install_globals(cx);
    cx.update(super::super::bind_product_keys);
    let host = cx.update(super::super::super::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(723), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, RECORDING_SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("rec.replay")
            .is_ok()
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    settle(cx);
    let editor = active_editor(&window, cx);
    run_recording_command(&window, "rec.attach", None, cx);
    (host, key, window, editor, model)
}

fn run_recording_command(
    window: &Entity<KnotWindow>,
    name: &'static str,
    recording: Option<&str>,
    cx: &mut TestAppContext,
) {
    let arguments = recording.map_or(CommandArgumentValue::Null, |recording| {
        CommandArgumentValue::Object(
            [(
                "name".to_owned(),
                CommandArgumentValue::String(recording.to_owned()),
            )]
            .into(),
        )
    });
    let execution = dispatch_product_command_with(window, Headless, name, arguments, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
}

fn recorded(cx: &mut TestAppContext) -> serde_json::Value {
    let text = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    serde_json::from_str(&text).unwrap()
}

#[gpui::test]
fn recordings_collect_keys_text_and_text_bindings_in_order(cx: &mut TestAppContext) {
    let (_host, _, window, _editor, model) = recording_fixture(cx);
    run_recording_command(&window, "rec.start", Some("a"), cx);
    type_text(&window, "f(", cx);
    press_keys(&window, "enter f9", cx);
    // A command from the palette or a menu is not input.
    let execution = dispatch_product_command(&window, Headless, "editor.select-all", cx);
    wait_for_command(execution, cx);
    run_recording_command(&window, "rec.stop", Some("a"), cx);
    assert_eq!(
        recorded(cx),
        serde_json::json!([
            { "command": "editor.type", "arguments": { "text": "f(" } },
            { "command": "editor.insert-newline", "arguments": null },
            { "command": "rec.bound", "arguments": null },
        ])
    );
    cx.read(|cx| assert_eq!(model.read(cx).text(), "f(\n"));
}

#[gpui::test]
fn replaying_a_recording_reproduces_typing_without_recording_itself(cx: &mut TestAppContext) {
    let (_host, _, window, _editor, model) = recording_fixture(cx);
    run_recording_command(&window, "rec.start", Some("a"), cx);
    type_text(&window, "f(", cx);
    run_recording_command(&window, "rec.start", Some("b"), cx);
    run_recording_command(&window, "rec.stop", Some("a"), cx);
    cx.read(|cx| assert_eq!(model.read(cx).text(), "f("));
    // Clear the buffer, then replay at the start of it.
    let execution = dispatch_product_command(&window, Headless, "editor.select-all", cx);
    wait_for_command(execution, cx);
    press_keys(&window, "backspace", cx);
    cx.read(|cx| assert_eq!(model.read(cx).text(), ""));
    run_recording_command(&window, "rec.replay", None, cx);
    cx.read(|cx| assert_eq!(model.read(cx).text(), "f("));
    // The replay, a child invocation, never reached the open recording.
    run_recording_command(&window, "rec.child", None, cx);
    run_recording_command(&window, "rec.stop", Some("b"), cx);
    assert_eq!(
        recorded(cx),
        serde_json::json!([
            { "command": "editor.delete-backward", "arguments": null },
        ])
    );
}

#[gpui::test]
fn a_recording_keeps_only_its_own_editors_input(cx: &mut TestAppContext) {
    let (_host, _, window, _editor, _model) = recording_fixture(cx);
    run_recording_command(&window, "rec.start", Some("a"), cx);
    let execution = dispatch_product_command(&window, Headless, "file.new", cx);
    wait_for_command(execution, cx);
    settle(cx);
    type_text(&window, "elsewhere", cx);
    press_keys(&window, "enter", cx);
    run_recording_command(&window, "rec.stop", Some("a"), cx);
    assert_eq!(recorded(cx), serde_json::json!([]));
}

#[gpui::test]
fn disposing_a_recording_discards_it(cx: &mut TestAppContext) {
    let (host, _, window, _editor, _model) = recording_fixture(cx);
    run_recording_command(&window, "rec.start", Some("a"), cx);
    host.read_with(cx, |host, _| assert_eq!(host.open_recording_count(), 1));
    type_text(&window, "x", cx);
    run_recording_command(&window, "rec.dispose", Some("a"), cx);
    assert_eq!(recorded(cx), serde_json::json!([]));
    host.read_with(cx, |host, _| assert_eq!(host.open_recording_count(), 0));
}

#[gpui::test]
fn a_recording_ends_with_its_lifecycle_or_its_tab(cx: &mut TestAppContext) {
    let (host, key, window, editor, _model) = recording_fixture(cx);
    run_recording_command(&window, "rec.start", Some("a"), cx);
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    host.read_with(cx, |host, _| assert_eq!(host.open_recording_count(), 0));
    cx.read(|cx| assert!(!editor.read(cx).is_recording()));

    let (host, _, window, editor, _model) = recording_fixture(cx);
    run_recording_command(&window, "rec.start", Some("a"), cx);
    host.read_with(cx, |host, _| assert_eq!(host.open_recording_count(), 1));
    let execution = dispatch_product_command(&window, Headless, "workbench.close-tab", cx);
    wait_for_command(execution, cx);
    settle(cx);
    host.read_with(cx, |host, _| assert_eq!(host.open_recording_count(), 0));
    cx.read(|cx| assert!(!editor.read(cx).is_recording()));
}

#[gpui::test]
fn replaying_an_accepted_completion_inserts_its_text(cx: &mut TestAppContext) {
    use crate::app::completion::{
        CompletionProviderRegistration, CompletionResponse, CompletionTrigger,
    };
    use knot_model::completion::{CompletionResult, CompletionResultItem};
    let (_host, _, window, editor, model) = recording_fixture(cx);
    type_text(&window, "fo", cx);
    run_recording_command(&window, "rec.start", Some("a"), cx);
    let providers = vec![CompletionProviderRegistration {
        id: knot_protocol::ProviderRegistrationId::new(1),
        owner: ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1)),
        label: "fixture".into(),
        trigger_characters: Vec::new(),
    }];
    let (_, request) = editor
        .update(cx, |editor, cx| {
            editor.start_completion(
                providers,
                CompletionTrigger::Invoked,
                ("document".into(), "window".into()),
                cx,
            )
        })
        .remove(0);
    editor.update(cx, |editor, cx| {
        assert!(editor.apply_completion_response(
            CompletionResponse {
                registration: request.registration,
                revision: request.revision,
                generation: request.generation,
                sequence: request.sequence,
                result: Ok(CompletionResult {
                    items: vec![CompletionResultItem::new("foo", "foo")],
                    incomplete: false,
                }),
            },
            cx,
        ));
        assert!(editor.execute_completion_command(
            knot_model::editor::commands::COMPLETION_ACCEPT_COMMAND,
            cx
        ));
    });
    cx.read(|cx| assert_eq!(model.read(cx).text(), "foo"));
    run_recording_command(&window, "rec.stop", Some("a"), cx);
    assert_eq!(
        recorded(cx),
        serde_json::json!([
            { "command": "editor.type", "arguments": { "text": "foo", "replace": 2 } },
        ])
    );
    let execution = dispatch_product_command(&window, Headless, "editor.select-all", cx);
    wait_for_command(execution, cx);
    type_text(&window, "fo", cx);
    run_recording_command(&window, "rec.replay", None, cx);
    cx.read(|cx| assert_eq!(model.read(cx).text(), "foo"));
}

#[gpui::test]
fn window_level_key_commands_are_not_recorded(cx: &mut TestAppContext) {
    let (_host, _, window, _editor, _model) = recording_fixture(cx);
    run_recording_command(&window, "rec.start", Some("a"), cx);
    press_keys(&window, "secondary-shift-p escape", cx);
    run_recording_command(&window, "rec.stop", Some("a"), cx);
    assert_eq!(recorded(cx), serde_json::json!([]));
}

#[gpui::test]
fn a_command_on_a_document_tab_captures_its_root_editor_view(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let (_host, _) = load_handle_extension(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model, cx);
    let execution = dispatch_product_command(&window, Headless, "handle.captured", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        "true,0,true"
    );
}

#[gpui::test]
fn wrong_arguments_reject_with_the_path_of_the_bad_field(cx: &mut TestAppContext) {
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let key = install_operation_fixture(
        &host,
        r#"
import { buffers, commands, diff, workbench } from "knot";
await commands.register("api.arguments", async ({ buffer, editor, target }) => {
  const revision = { ifRevision: (await buffer.snapshot()).revision };
  const range = { startByteOffset: 0, endByteOffset: 0 };
  const anchor = { start: 0, end: 1 };
  const column = (...children) => ({ type: "column", children });
  const layout = column();
  let deep = layout;
  for (let depth = 0; depth < 200; depth++) deep = column(deep);
  let nested = "no error";
  try { await editor.openZone("x", { line: 0, layout: deep }); } catch (error) { nested = error.message; }
  if (!nested.endsWith("is nested too deeply")) throw new Error(nested);
  const content = { kind: "tree", provider: { getChildren: () => [] } };
  await using tree = await workbench.registerView({ id: "api.tree", title: "Tree", content });
  await using layoutView = await workbench.registerView({ id: "api.layout", title: "Layout", content: { kind: "layout" } });
  await using kind = await workbench.registerComposite({ id: "api.composite" });
  const text = await buffers.create();
  const shown = column({ type: "editor", key: "a", buffer: text });
  const window = target.windowTarget;
  const lines = (start, end) => ({ start, end });
  const link = (...map) => ({ first: "a", second: "b", map });
  const cases = [
    [() => kind.open({ layout: shown }), "TypeError: title is required"],
    [() => kind.open({ title: "a", layout }), "TypeError: layout needs a view"],
    [() => kind.open({ title: "a", layout: shown, toolbar: [{ icon: "i" }] }), "TypeError: toolbar[0].label is required"],
    [() => kind.open({ title: "a", layout: shown, scrollLink: { first: "a", second: "a", map: [] } }), "TypeError: scrollLink.second must differ from first"],
    [() => kind.open({ title: "a", layout: shown, scrollLink: link({ first: lines(0, 2), second: lines(0, 1) }, { first: lines(1, 3), second: lines(1, 2) }) }), "TypeError: scrollLink.map[1].first must be lines after the region before it"],
    [() => layoutView.update({ layout: column({ type: "tree", view: tree }) }), "TypeError: composite tree must be a tree view registered with embedded"],
    [() => layoutView.update({ layout }), "TypeError: layout needs a view"],
    [() => workbench.openModal(window, { layout }), "TypeError: title is required"],
    [() => workbench.openModal(window, { title: "a", id: "", layout }), "TypeError: id must not be empty"],
    [() => workbench.openModal(window, { title: "a", width: { pixels: 0 }, layout }), "TypeError: width.pixels must be positive"],
    [() => workbench.openModal(window, { title: "a", layout: { type: "tabs", children: [] } }), "TypeError: layout must be a row or column without focus"],
    [() => workbench.registerView({ id: "api.view" }), "TypeError: title is required"],
    [() => workbench.registerView({ id: "api.view", title: "View", content: { kind: "tree" } }), "TypeError: tree content requires a provider object"],
    [() => workbench.registerView({ id: "api.view", title: "View", content: { ...content, columns: [{ width: 0 }] } }), "RangeError: content.columns[0].width must be positive"],
    [() => workbench.registerView({ id: "api.view", title: "View", placement: { location: "top" } }), `TypeError: placement.location must be "leftTop", "leftBottom", "rightTop", "rightBottom", "bottomLeft", "bottomRight" or "emptyCenter"`],
    [() => tree.setBadge("red"), `TypeError: badge must be "info", "warning" or "error"`],
    [() => tree.setActions([{ label: "a" }]), "TypeError: actions[0].command is required"],
    [() => tree.reveal(["a", 1]), "TypeError: idPath[1] must be text"],
    [() => tree.focus(undefined, { member: 1 }), "TypeError: member must be text"],
    [() => tree.editLabel("a", { selection: [-1, 0] }), "TypeError: selection[0] must be a nonnegative safe integer"],
    [() => buffer.lineAt("1"), "TypeError: offset must be a number"],
    [() => buffer.lineRange(-1), "RangeError: line must be a nonnegative safe integer"],
    [() => buffer.snapshot({ startByteOffset: 2, endByteOffset: 1 }), "RangeError: range must not end before it starts"],
    [() => buffer.applyEdits([{ range, text: "" }, { range, text: 7 }], revision), "TypeError: edits[1].text must be text"],
    [() => buffer.applyEdits([], {}), "TypeError: ifRevision is required"],
    [() => buffer.find("a", { limit: -1 }), "TypeError: limit must be a nonnegative safe integer"],
    [() => buffer.find("a", { regex: 1 }), "TypeError: regex must be a boolean"],
    [() => buffer.replace("a", null), "TypeError: replacement must be text"],
    [() => diff("a", 7), "TypeError: diff new side must be a string or a buffer"],
    [() => buffers.create({ readOnly: true, persist: "key" }), "TypeError: persist requires a buffer that is not read-only"],
    [() => editor.setSelection({ anchor: 0 }), "TypeError: selection.caret is required"],
    [() => editor.setSelection({ anchor: 0, caret: 0 }, { jump: 1 }), "TypeError: jump must be a boolean"],
    [() => editor.preparePaste("a", [0]), "TypeError: range must be a pair"],
    [() => editor.rowAt(-1), "TypeError: row must be a nonnegative safe integer"],
    [() => editor.fold({ start: 1, end: 1 }), "TypeError: range must start before it ends"],
    [() => editor.fold({ start: 2, end: 1 }, { hidden: true }), "TypeError: range must start before it ends"],
    [() => editor.unfold({ start: 1, end: 1 }), "TypeError: range must start before it ends"],
    [() => editor.scrollBy(0.5), "TypeError: rows must be a safe integer"],
    [() => editor.scrollTo(-0.5), "TypeError: row must not be negative"],
    [() => editor.scrollToLine(Infinity), "TypeError: line must be a finite number"],
    [() => editor.setKeyContext("", true), "TypeError: name must not be empty"],
    [() => editor.setCursorStyle("beam"), `TypeError: style must be "bar", "block" or "underline"`],
    [() => editor.restoreViewState({ anchor: 0, caret: 0, top: 0, scrollX: NaN }), "TypeError: state.scrollX must be a finite number"],
    [() => buffer.contributions.replace([{ range, gutter: { color: "info" } }], revision), "TypeError: items[0].gutter.style is required"],
    [() => buffer.contributions.replace([]), "TypeError: revision options are required"],
    [() => editor.setDecorations([{ range }], revision), "TypeError: items[0] must have a decoration, a gutter mark or virtual text"],
    [() => editor.setBlocks([{ line: 0, source: {}, lines: { start: 0, end: 1 } }]), "TypeError: block rows source must be a buffer"],
    [() => editor.setBlocks([{ line: 0, source: buffer, lines: { start: 1, end: 0 } }]), "RangeError: blocks[0].lines must not end before they start"],
    [() => editor.setAnnotations([{ lines: { start: 0, end: 1 }, text: "a\nb" }]), "TypeError: items[0].text must be on one line"],
    [() => editor.setAnnotations([{ lines: { start: 0, end: 2 }, text: "" }, { lines: { start: 1, end: 2 }, text: "" }]), "RangeError: items must not overlap"],
    [() => editor.openBar("", {}), "TypeError: id must not be empty"],
    [() => editor.openBar("x", { fields: [{ id: "a" }, { id: "a" }] }), "RangeError: bar.fields[1].id must be unique"],
    [() => editor.openBar("x", { buttons: [{ id: "b", icon: "i", command: { name: "" } }] }), "TypeError: bar.buttons[0].command.name must not be empty"],
    [() => editor.focusBarField("x", "a", { text: 1 }), "TypeError: text must be text"],
    [() => editor.openPopover("x", { anchor: { start: 1, end: 1 }, layout }), "TypeError: popover.anchor must span at least one line"],
    [() => editor.openPopover("x", { anchor, layout, width: { pixels: 0 } }), "TypeError: popover.width.pixels must be positive"],
    [() => editor.openPopover("x", { anchor, layout, toolbar: [{ label: "a", command: "b" }] }), "TypeError: popover.toolbar[0].icon is required"],
    [() => editor.openPopover("x", { anchor, layout: { type: "tabs", children: [] } }), "TypeError: popover.layout must be a row or column without focus"],
    [() => editor.openPopover("x", { anchor, layout: column({ type: "editor", buffer: {} }) }), "TypeError: composite buffer must be a buffer of buffers.create"],
    [() => editor.openPopover("x", { anchor, layout: column({ type: "editor", document: "d", size: "wide" }) }), `TypeError: popover.layout.children[0].size must be "fit", { weight } or { pixels }`],
    [() => editor.openZone("x", { line: -1, layout }), "TypeError: zone.line must be a nonnegative safe integer"],
    [() => editor.openZone("x", { line: 0, layout, gutter: "" }), "TypeError: zone.gutter must not be empty"],
    [() => editor.openZone("x", { line: 0 }), "TypeError: zone.layout is required"],
    [() => editor.openZone("x", { line: 0, layout: column({ type: "controls", items: [] }) }), "TypeError: zone.layout.children[0] is a controls member, which has no key, size or focus and is not in tabs, popovers or zones"],
  ];
  for (const [action, expected] of cases) {
    let actual = "no error";
    try { await action(); } catch (error) { actual = `${error.name}: ${error.message}`; }
    if (actual !== expected) throw new Error(`expected ${expected}, got ${actual}`);
  }
  await editor.fold({ start: 0, end: 0 }, { hidden: true });
});
"#,
        "api.arguments",
        cx,
    );
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    cx.update(|cx| {
        model.update(cx, |model, cx| {
            model.replace(0..0, "a\nb").unwrap();
            cx.notify();
        });
    });
    settle(cx);
    let execution = dispatch_product_command(&window, Headless, "api.arguments", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
}
