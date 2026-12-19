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

### 2. Prompt on open and `requestTrust` ✅

Every root commit (`KnotWindow::replace_workspace_roots`) asks about each
undecided root through `src/app/product/trust_prompt.rs`, one prompt per
folder shared by windows and requests. `requestTrust(uri, { target? })`
resolves a boolean; a prompt dropped with its window resolves false. Escape
answers Don't Trust, which is stored. The driver's product trusts `file:///`
unless a test calls `forget_local_trust`. The native alert's third button
does not make the parent's scope clear; checkpoint 5 replaces it.

### 3. Manage Trusted Folders 🚧

Deliverables: Workspace: Manage Trusted Folders… listing every decision with
its state; choosing one opens a nested list with the opposite decision
(Trust or Don't Trust) and Forget. Each change fires the trust-change event.

Validation: product tests for listing, changing, forgetting, and the event.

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

### 5. Trust prompt on the modal surface

Deliverables: the prompt moves from the native alert to a modal: Trust
and Don't Trust buttons, and an "Also trust everything in “parent”" checkbox,
with the same deduplication, revalidation, and `requestTrust` behavior.

Validation: the checkpoint 2 product tests, driven through the modal.

Review gate: open a new folder and answer with and without the checkbox;
`just check`.

**Model:** Sonnet.
