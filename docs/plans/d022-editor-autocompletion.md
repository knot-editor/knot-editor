# D022 — Editor autocompletion

Source: [roadmap D022](../roadmap.md). Related:
[semantic UI: completion](../architecture/semantic-ui.md#completion-ownership-and-aggregation),
[extension host: providers](../architecture/extension-host.md#providers),
[decisions: capability aggregation](../decisions/semantic-ui.md),
[launch plan](launch.md).

## Outcome

Typing a word opens a completion list after a short pause, and so does typing
a provider's trigger character. The list keeps up as you type, filtered and
ranked with the same matcher as pickers, with matched characters highlighted.
Each row shows a kind icon, the label, and a muted detail. Enter inserts the
selected candidate in place of the typed prefix; Tab also replaces the rest of
the word after the caret. Ctrl-Space or Alt-Escape opens the list by hand. A bundled
`@knot/words` package offers the words of the current document and of other
open documents of the same language, comments included.

## Design

### Session while typing

A completion session survives edits that stay inside the word it opened on:
typing or deleting word characters at the caret updates the prefix, and the
controller refilters the items it already has natively, through
`knot_model::matching` with the user's `completion.styles`, so a keystroke calls
no JavaScript. Providers are asked once when the session opens; a provider
whose answer is marked `incomplete` is asked again on each prefix change, and
its new answer replaces its old items. The session closes when the caret
leaves the word, on Escape, on an edit elsewhere, or when no item matches.

The prefix and the suffix (the word characters right after the caret) come
from the editor's word segmentation (`word_segments`), not ASCII bytes. An item
whose insertion text equals the typed prefix is not listed, so Enter after
fully typing a word inserts a newline instead of accepting it.

### Keys

List keys are native editor commands, bound in the Knot preset under a native
editor key context `completion` that is live while the list shows, so presets,
packages, and personal config can rebind them: next and previous (Up, Down,
Ctrl-N, Ctrl-P), accept (Enter: replaces the prefix), accept-and-replace (Tab:
replaces the prefix and the suffix), and dismiss (Escape).
`editor.show-completions` gets Ctrl-Space and Alt-Escape. The currently declared but unbound
gpui actions (`CompletionNext`, `CompletionAccept`, …) are removed. The list
commands are not recorded; an accepted item records the text it typed, after
one `editor.delete-forward` per suffix character Tab replaced.

### Triggers

With `completion.auto` (default on), typing a word character opens a session
after `completion.delay` milliseconds (default 30) of no further typing;
deleting never opens one. Typing a trigger character opens one at once, asking
only the providers that declared it. Providers declare trigger characters when
they serve: `completionContract.serve(provider, { triggerCharacters })`; the
Knot-defined contracts' `serve` accepts options that generic contracts' does
not.

### Provider contract

Request: `{ document, revision, cursorByteOffset, prefix, languageId, trigger }`,
where `trigger` is `{ kind: "invoked" | "typed" | "character", character? }`.

Result: `{ items, incomplete? }`, each item
`{ label, insertText, kind?, detail?, filterText? }`. `kind` is a fixed set
modelled on LSP's `CompletionItemKind` (text, word, keyword, function, method,
variable, field, class, module, snippet, …); each kind paints the icon name
`completion.<kind>` from the native icon table, which packs can restyle.
`filterText`, when present, is what the matcher matches instead of the label.

`ProviderCallContext` gains a `signal` (a `CancellationSignal`) that fires when
the session that asked moves on: it closes, the prefix changes and the provider
is asked again, or a new session opens. Native code already drops a superseded
call's result; the signal lets a provider stop its own work.

Merge stays as today: registration order ranks providers whose items match
equally, items deduplicate by insertion text, and a failed provider fails only
its own part. The provider call's latency is logged while typing; the current
line's text joins the request only if that log shows reading the buffer is too
slow.

### Bundled words provider

`@knot/words` in `knot-ext-workbench` keeps a word index per open document,
built when the document opens and updated from `buffer.onDidChange` by
rescanning the changed lines only. A request answers with words of at least 3
characters matching the prefix's first character, from the current document
first, then other open documents (`words.scope`: `current`, `language`
(default: open documents of the same language), `all`). It leaves out the word
being typed, marks every item `kind: "word"` with the source document's name as
`detail` when it comes from another document, and answers `incomplete: false`.
`words.enabled` turns it off.

### Later, outside this plan

- **Inline suggestions** (AI, Copilot-style) are a separate Knot-defined
  contract with streamed results, shown as virtual text over D145 and accepted
  with their own keys; the list contract does not stream.
- **D067** decides whether word candidates become a fallback group used only
  when language providers return nothing, as VS Code and Zed do; maps LSP's
  `InsertReplaceEdit` onto the Enter and Tab ranges; and adds commit
  characters, documentation panels, snippets, and richer edits.

## Exclusions

Streaming, documentation panels, commit characters, snippets, edits beyond the
prefix and suffix, per-provider priorities, and suppressing completion in
comments or strings.

## Checkpoints

### 1. The list follows typing, with keys as commands

✅ Deliverables and validation landed; the review gate is pending.

Deliverables: sessions survive edits inside their word and refilter natively
with `completion.styles`; prefix and suffix from word segmentation; items equal
to the prefix are hidden; the list paints with `picker_row` and highlights
matches; the five list commands and the `completion` key context with Knot
preset bindings, and Ctrl-Space and Alt-Escape for `editor.show-completions`; Tab replaces the
suffix. Docs: the semantic-UI completion section and the commands reference
(completion keys).

Validation: `knot-model` tests for refiltering across revisions, closing when
the caret leaves the word, hidden exact matches, prefix and suffix ranges with
non-ASCII words, Enter and Tab replacement; keymap preset tests for the
bindings; a product test that types into an editor with a fixture provider and
accepts with each key.

Review gate: manual `try.*` commands registering a fixture provider; the user
types and accepts in the real app.

Implementation context:
- `crates/knot-model/src/completion.rs`: `CompletionController` keeps
  `revision` and `prefix` per edit instead of rejecting a new revision; replace
  the prefix match in `rebuild_snapshot` with `matching::Matcher::rank`
  (`crates/knot-model/src/matching.rs`), keeping match ranges on
  `CompletionItem`.
- `crates/knot-model/src/editor/completion.rs` and `EditorState::follow_buffer`
  (`crates/knot-model/src/editor.rs`, the revision check near line 383):
  update the session on edits at the caret instead of dropping it; prefix and
  suffix from `editor/text.rs` `word_segments`/`word_at`.
- `EditorState::key_contexts` adds `completion` while a surface is open.
- Commands: mirror the native editor commands in
  `crates/knot-model/src/editor/commands.rs`; bindings in
  `crates/knot-model/src/commands/keymaps/presets.rs` with `in_context`.
- Remove the gpui actions in `src/app/mod.rs` and the handlers in
  `src/app/editor/completion.rs`; render rows through `picker_row`
  (`src/app/picker.rs`) in `src/app/completion.rs`.
- Product tests next to `src/app/product/tests/editor_api.rs` (existing
  completion tests) and `providers.rs`.

### 2. The provider contract: request, result, cancellation

Deliverables: the new request (`languageId`, `trigger`) and result
(`{ items, incomplete }`, `kind`, `detail`, `filterText`) shapes; incomplete
providers asked again on prefix changes, replacing their items; `signal` on
`ProviderCallContext` for completion calls, fired when the session moves on;
kind icons in the native table; detail painted muted on the right in place of
the package label; provider call latency logged. Docs: `knot.d.ts`, the
semantic-UI completion section, and the extension-host providers section.

Validation: `knot-model` parse and merge tests for the new shapes and for
incomplete re-requests replacing items; host tests that the signal aborts on
supersession; `scripts/extensions` contract tests; a product test with a slow
incomplete fixture provider.

Review gate: user review of the contract in `knot.d.ts` before the words
package builds on it.

Implementation context:
- Contract schema: `completionContract` in `crates/knot-host/src/js/bootstrap.ts`
  (around line 2171) and types in `crates/knot-host/src/js/knot.d.ts` (around
  line 3123); the testing shim in `scripts/extensions/testing/host.ts`.
- Request and parse: `CompletionRequest::argument` and `response` in
  `crates/knot-model/src/completion.rs`.
- Fan-out and cancellation: `start_completion` in `src/app/extensions/host.rs`
  (around line 3437) and the retained tasks in `src/app/editor.rs`
  (`completion_tasks`); the provider-call `cancelled` flag in
  `crates/knot-host/src/engine/pool.rs` `call_provider`, surfaced to JavaScript
  like the command `CancellationSignal`.
- Icons: the native table in `crates/knot-model/src/icons.rs`.
- Latency: the application log (`src/app/product/application_log.rs`).

### 3. Automatic and trigger-character opening

Deliverables: `completion.auto` and `completion.delay` settings; sessions open
after the delay on typed word characters; trigger characters declared through
`completionContract.serve(provider, { triggerCharacters })`, stored with the
registration, opening a session immediately for the providers that declared
them. Docs: semantic-UI completion section and `knot.d.ts`.

Validation: model tests for when typing opens a session (word characters,
deletion, trigger characters, setting off); product tests with gpui's test
clock for the delay and for a trigger character reaching only its declaring
provider.

Review gate: manual `try.*` commands; the user types with a fixture provider
that declares `.`.

Implementation context:
- Settings: register next to `COMPLETION_STYLES` in
  `crates/knot-model/src/settings.rs`.
- Serve options: `serveContract` in `bootstrap.ts` (around line 2217) and the
  `serveContract` host operation in `src/app/extensions/host/handlers.rs`
  (around line 3295) into `semantics.serve_contract`
  (`src/app/extensions/semantics.rs`), stored on `ProviderRegistration`
  (`crates/knot-model/src/providers.rs`) and copied into
  `CompletionProviderRegistration`.
- Typing hook: where the editor records typed text
  (`RecordedCommand::typed` path in `crates/knot-model/src/editor`), returning
  a "schedule completion" effect the view runs with a gpui timer, revalidated
  by generation when it fires.

### 4. The bundled words provider

Deliverables: `extensions/@knot/words` with incremental per-document indexes,
the scopes and settings above, registered in `knot-ext-workbench`. Docs:
semantic-UI completion section names the bundled provider.

Validation: package unit tests (`extensions/@knot/words/test`) for indexing,
incremental updates, scope and ranking; a `knot-ext-workbench` integration test
typing in two open documents of one language and one of another.

Review gate: the user uses word completion in real editing for a while; the
latency log decides whether the request needs the line text.

Implementation context:
- Mirror `extensions/@knot/word-highlight` (`knot.jsonc`, `src/main.ts`,
  `src/settings.ts`, document tracking through `workbench` observation).
- Add `"words"` to `crates/knot-ext-workbench/build.rs` and an integration test
  under `crates/knot-ext-workbench/tests/`.
- Index updates from `Buffer.onDidChange` edits (`BufferChange.edits` in
  `beforeRevision` coordinates).

### 5. Wrap-up

Deliverables: the completion design moves into
`docs/architecture/semantic-ui.md` and `docs/decisions/semantic-ui.md` (native
refiltering over one-shot requests, Enter and Tab ranges, the list contract not
streaming, inline suggestions as a separate contract); D067's roadmap
description gains the follow-ups listed above; D022 and this plan are removed
from the roadmap and Next up, and the launch plan marks D022 done.

Validation: `just check`.

Review gate: user review of the docs.
