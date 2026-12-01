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

Done: `keywords` flows from `#[command(...)]` and `commands.register` to
`commands.list`; registration rejects blank or non-text keywords. See
[commands](../architecture/commands.md) and
[commands and keys API](../extension-api/commands-and-keys.md).

### 2. The actions tab matches keywords ✅

Done: the Search Everywhere actions tab matches keywords below title and name
hits, with no highlight and no duplicate row; checked in the real app. See
[commands](../architecture/commands.md).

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
