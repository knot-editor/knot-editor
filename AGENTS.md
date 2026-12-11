# Knot


Knot is a programmable text editor inspired by Emacs, with a modern native
interface. A Rust core on gpui owns the inseparable mechanics: text, input,
rendering, persistence, the workbench, and syntax parsing with tree-sitter.
packages), running in V8 isolates off the UI thread: configuration,

keybindings, commands, and extensions. Bundled packages use the same public
API as third-party ones, with no privileged access. Native code never calls
JavaScript synchronously, so the editor stays responsive whatever extensions
do.

Knot is building the real product: correctness comes first, and when a
feature needs a new core component we build it rather than bend a cheaper,
ill-fitting surface. Every completed
slice needs automated tests that cover its model, lifecycle, command, and
persistence paths, so later changes can't silently break it. Prefer focused
tests, and add UI or integration tests only when a lower boundary can't check
the behavior.

No one uses Knot yet: change stored formats, settings, the extension API, and
command names freely, with no migrations or compatibility shims.

## Documentation

- @docs/architecture.md holds the current boundaries. Route a change through
  its subsystem references in `docs/architecture/`; each names its canonical
  source. Read `docs/decisions.md` and its topic files when revisiting or
  adding a design choice, `docs/design.md` for product vision, and
  `docs/roadmap.md` for sequencing.
- Active plans live in `docs/plans/`. Keep a plan updated while implementing
  it, marking finished steps with ✅. Once a plan is complete, move what lasts
  into the current docs and delete the plan.
- When a change alters boundaries, runtime flows, or rationale, update the
  matching doc. [docs/README.md](docs/README.md) says which doc owns what;
  link to it rather than repeating it.

## Rules

<IMPORTANT>KEEP YOUR ANSWERS **SHORT**</IMPORTANT>

- SHORT AND SYNTHETIC is the most important requirement! The user knows how to
  ask follow-up questions.
- Don't overwhelm the user with a ton of useless details. A pre-existing
  flapper test is worth mentioning, the fact that you had to run tests twice due
  to an initial mistake is noise. Telling stuff that's already in the rules, like
  "I updated the plan" is noise, but stating "I made this assumption" is
  important information.
- Assume the user knows the rules, and don't restate them or the user's
  instructions.

- If a feature needs something the API, native layer, or a package lacks (a
  layout property, a tree option, a hook), never work around it with a hack
  such as a blank label, a magic constant, or abusing another feature. Stop and
  ask "should we build X?" with a proposed design, then wait. This applies even
  when the gap looks tiny.
- Never create a git worktree (directly or through options like
  `isolation: "worktree"`) without explicit approval.
- When executing multiple steps or tasks, commit each logical step as soon as
  it is done and verified, before starting the next one. Never accumulate
  several steps of work and try to split them into commits at the end.
- Don't use conventional commits.
- Commit only files you have modified. NEVER use `git add -A` or similar.
- Code comments and module documentation must describe the current design and
  behavior only. Do not record migrations, previous locations, roadmap phases,
  or implementation history in code; Git history is the source for that.
- A commit that changes what a user sees (a feature, a fix, a behavior change)
  ends with one `Release-note: <sentence>` trailer per change: plain language
  for a user, one sentence, no item IDs or internal names. The nightly release
  notes are built from these trailers; commits with no user-visible change
  carry none. See [development](docs/development.md#nightly-releases).

- When the user pushes back on an approach or a result, discuss it first and
  agree on the way forward before editing any code or documentation.
- When brainstorming, compare options (including what other editors do)
  before recommending, and don't open with a full design. Don't treat roadmap
  wording as settled unless `docs/decisions.md` validates it.
- Plan a task, including any roadmap `D###` item, with the `brainstorm-plan`
  skill, and execute a plan with `implement-plan`.
- For a manual review gate, name the existing commands to run. If no existing
  command can exercise the checkpoint's change, write the Try: commands to
  post-init.js yourself before stopping. Don't describe them for the user to
  write.
- At the end of every plan checkpoint, and before reporting Rust work as
  done, run `just check` and fix everything it reports, warnings included. It
  covers what CI covers.
- Run `cargo fmt` once at the end of Rust work, before committing. Do not use
  `cargo fmt --check` or manually format individual files.
- Deferring work means either add a new checkpoint in the current plan, or
  create a new task in the roadmap. If unclear which, ask, don't guess.

- Every icon name a package uses (tree actions, tool windows as
  `tool.<view id>`, gutter, tabs) must be native (`NATIVE_ICONS` in
  `crates/knot-model/src/icons.rs`) or defined with `icons.define`; otherwise it
  paints a question mark. Check it in the running app.
- Don't write doc tests (code blocks in doc comments); write unit tests.
- Keep the design simple: no abstractions "just in case", and no handling of
  extremely unlikely edge cases. This is a text editor used by humans.

