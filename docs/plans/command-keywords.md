# Command keywords

Source: a design discussion; no roadmap item. Related:
[commands](../architecture/commands.md),
[commands and keys API](../extension-api/commands-and-keys.md),
[bundled packages](../decisions/bundled-packages.md) (Search Everywhere owns
the palette).

## Outcome

A command can carry search keywords, so the palette finds "Discard everywhere"
by typing `revert`, `delete`, or `undo changes` without the title containing
those words. Every command has been reviewed for the words a person would
reach for.

## Design

- A command's metadata gains `keywords`, a list of text. They are search hints,
  not names: they never invoke anything, appear nowhere in the UI, and a keyword
  match highlights nothing.
- Extensions pass `keywords?: readonly string[]` in the options of
  `commands.register`; native commands declare `keywords = ["a", "b"]` in
  `#[command(...)]`. Both become one `Vec<String>` on `CommandMetadata` and
  `CommandDefinition`, and `commands.list` returns it with each command.
- The Search Everywhere actions tab matches each keyword as its own candidate
  in `completion.match`, ranked below the title and the name, and folds the
  hits into the command's row the way name hits already are.
- Prior art: JetBrains' action synonyms. VS Code and Sublime have no field and
  authors stuff synonyms into titles.

## Exclusions and deferred

- A user alias setting: a two-line JS command calling an existing one already
  does it.
- Searching descriptions in the actions tab: prose adds noise, and keywords are
  the deliberate form of the same hint.
- The native fallback palette stays titles only.

## Checkpoints

### 1. Keywords in the command model and API ✅

`keywords` flows from both declaration routes to `commands.list`.

**Implementation context:**
- `crates/knot-model/src/commands/catalog.rs`: add `keywords: Vec<String>` to
  `CommandMetadata` (default empty in `From<&str>`) and `CommandDefinition`.
- `crates/knot-handler-macros/src/lib.rs` (option parsing near line 93, and the
  generated metadata near line 229) and `NativeCommandMetadata` in
  `src/app/commands/declarations.rs` (a `&'static [&'static str]`; update
  `titled`, and the assembly check that rejects conflicting metadata).
- Extensions: `registerCommand` in `crates/knot-host/src/js/bootstrap.ts`
  validates `keywords` (array of text) and passes it to the `registerCommand`
  request; decode it in `RegisterCommandArguments`
  (`src/app/extensions/host/handlers.rs` near line 3420); add it to
  `CommandOptions` in `crates/knot-host/src/js/knot.d.ts`.
- `knot_protocol::CommandInfo` (`crates/knot-protocol/src/lib.rs:905`) and the
  `commands.list` handler (`handlers.rs` near line 3570) return `keywords`.
- Docs: `docs/extension-api/commands-and-keys.md` and
  `docs/architecture/commands.md`.

**Validation:** catalog test that keywords survive registration; macro test for
the new option and its rejection of non-list values; host test for `register`
validation and `commands.list` output.

**Review gate:** API shape and names.

### 2. The actions tab matches keywords ✅ (pending review gate)

**Implementation context:** `extensions/@knot/search-everywhere/src/lists.ts`
(the actions list near line 85): add the keywords as a third candidate group
after titles and names, with the same index folding, so title and name hits
rank above keyword hits; keyword rows carry no `labelMatches`. Mirror the
tests in `extensions/@knot/search-everywhere/test/extension.test.ts` and
`crates/knot-ext-workbench/tests/workbench/search_everywhere.rs`. Update the
palette paragraph in `docs/architecture/commands.md`.

**Validation:** extension test that a keyword finds its command, ranks below a
title match, adds no highlight, and does not duplicate a row already found by
title.

**Review gate:** try it in the real app with a `post-init.js` registering
`Try:` commands that carry keywords.

### 3. Review every command for keywords

Go through every command, native (`#[command(...)]`, about 100) and extension
(`commands.register` and `registerForView`, about 85, across `extensions/@knot/*`
and the bundled language packages), and decide for each whether a person would
search for it by words its title lacks: verbs (remove, delete, trash, revert),
other editors' names (Find in Files, Quick Open, Goto Line), and synonyms
(terminal, shell, console). Add keywords only where they earn their place;
skip titles that already say it. Check that no two commands claim a keyword
for different intents.

**Implementation context:** enumerate with `grep` over `#[command("` in `src`
and `crates`, and `commands.register` in `extensions`; the full list is the
checklist. Work by package so each commit stays reviewable.

**Validation:** `just check`, and a product test beside
`bundled_packages_load_with_product_discovery` in
`crates/knot-app/tests/bundled_packages.rs`: it starts every bundled package
through `TestProduct`, lists the commands (native and extension), and asserts
each command's keywords are non-empty, trimmed, free of duplicates, and not
already contained in its title, so a bad keyword in any package fails it.
Registration also rejects blank keywords (checkpoint 1).

**Review gate:** the user reviews the proposed keyword list per package before
it lands.
