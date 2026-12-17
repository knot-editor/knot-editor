# D124 — Workspace trust

Status: 🚧 approved, not started. Roadmap item [D124](../roadmap.md).

## Goal

Knot asks once whether a folder is trusted, the first time it becomes a
workspace root, and remembers the answer for the folder and everything below
it. Features that would act on behalf of a repository check trust first. The
Markdown preview of a document in an untrusted folder loads no remote images
until the user trusts the folder. Tasks (D125) and language servers (D067) are
the next consumers.

## Design

- **Consent, not a sandbox**, like
  [entitlements](../decisions/extension-host.md#extension-entitlements):
  packages read trust and honor it; nothing enforces it in the host.
- **Grants are per folder and inherited.** A decision (trusted or denied) is
  stored on a normalized folder URI and covers every folder below it. The
  nearest decided ancestor wins, so trusting `~/src` and denying
  `~/src/vendor-drop` both work. Denials are stored, so Knot never asks twice.
- **Ask on open.** When a window's roots change and a root has no decision
  (Open Folder, a project, a restored session), Knot shows a native prompt:
  Trust, Trust the parent folder (named), or Don't Trust. One prompt per
  undecided folder at a time across windows. A document opened outside every
  root asks only when a package needs trust, through `workspaces.requestTrust`.
- **Native storage and management.** One versioned record in the application
  state database, mirroring the entitlement grants. Workspace: Manage Trusted
  Folders… lists decisions and changes or forgets them. No JavaScript API
  writes grants.
- **API.** `workspaces.isTrusted(uri)`, `workspaces.requestTrust(uri)` (the
  same prompt; resolves with the decision, without prompting when one exists),
  and a trust-change event.
- **Markdown preview.** In an untrusted folder the preview creates its page
  without `remote`, so only local resources load, and the page shows a "Remote
  images blocked · Trust folder" notice that calls `requestTrust`. A trust
  change rebuilds the page.

## Exclusions

- Git keeps running in untrusted folders: a cloned repository cannot carry the
  `.git/config` that runs commands.
- Terminals run the user's shell and are not gated.
- No Restricted Mode banner or window-wide indicator.
- The per-project JavaScript settings file moves to D125, which decides
  whether project settings become JavaScript only or JavaScript beside JSON.
  When it exists, it runs as a full lifecycle with the whole API, only in
  trusted folders.

## Checkpoints

### 1. Trust model, storage, and read API ✅

Folder decisions with nearest-ancestor resolution live in
`crates/knot-model/src/workspace_trust.rs`, persisted by
`src/app/workspace_trust.rs`; `workspaces.isTrusted` and the `trustChanged`
observation are exposed to packages. Nothing creates decisions yet: `decide`
and `forget` carry a dead-code allowance until checkpoints 2 and 3 call them.

### 2. Prompt on open and `requestTrust` 🚧

Every root commit (`KnotWindow::replace_workspace_roots`, shared by Open
Folder, `replaceRoots`, root edits, and session restore) asks about each
undecided root. `requestTrust(uri, { target? })` resolves a boolean, like
`isTrusted`; a prompt dropped with its window resolves false. Escape answers
Don't Trust, which is stored.

Deliverables: the native prompt when undecided roots are committed, with
Trust / Trust parent / Don't Trust; `workspaces.requestTrust`; one outstanding
prompt per folder, shared by concurrent windows and requests.

Validation: product tests through the driver's `set_roots`: an undecided root
prompts, a decided or inherited one does not, the parent option stores the
parent, a second window waits on the same prompt, a closed window drops its
prompt without a decision; `requestTrust` resolves without prompting when
decided.

Review gate: open a new folder in the running app and answer each button;
reopen it and see no prompt; `just check`.

**Implementation context:** hook root commits in
`src/app/product/operations.rs` (`replace_roots`) and Folder Open, after the
shared commit, plus session restore in launch. Use `KnotWindow::prompt`
(`src/app/product.rs`) with revalidation of the window after the await. Keep
the pending-prompt map in the trust global.

**Model:** Opus — async prompts shared across windows and requests need
careful revalidation and deduplication.

### 3. Manage Trusted Folders

Deliverables: Workspace: Manage Trusted Folders… listing every decision with
its state; choosing one toggles trusted/denied, the alternate action forgets
it. Each change fires the trust-change event.

Validation: product tests for listing, toggle, forget, and the event.

Review gate: run the command in the app after checkpoint 2's grants;
`just check`.

**Implementation context:** mirror `src/app/product/extension_entitlements.rs`
and its `#[command]` in `src/app/product/commands.rs`; transient picker with
`PickerItem`.

**Model:** Sonnet.

### 4. Markdown preview honors trust

Deliverables: the preview passes `remote` only for trusted folders, shows the
blocked-images notice with a Trust folder action, and rebuilds on trust
change. Docs: decision entry in `docs/decisions/` and its index, the
architecture section, and user-facing docs.

Validation: package tests for the `remote` choice and rebuild on change.

Review gate: preview a Markdown file with a remote image in an untrusted and
then trusted folder; `just check`.

**Implementation context:** `extensions/@knot/language-markdown/src/preview.ts`
(`web.create({ html: PAGE, roots, remote: true })`) and its page under
`assets/`; the page message bridge carries the Trust action back.

**Model:** Sonnet.
