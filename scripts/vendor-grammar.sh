#!/usr/bin/env bash
# Replaces crates/knot-grammars/grammars/<id>/ with the generated sources and
# license of the release named in grammars/sources.toml. When the tag doesn't
# commit src/parser.c, runs `tree-sitter generate` in the checkout (needs the
# tree-sitter CLI).
set -euo pipefail
cd "$(dirname "$0")/.."

id="${1:?usage: vendor-grammar.sh <id>}"
base=crates/knot-grammars/grammars

entry="$(python3 -I - "$base/sources.toml" "$id" <<'PY'
import sys, tomllib
with open(sys.argv[1], "rb") as f:
    entry = tomllib.load(f)[sys.argv[2]]
print(entry["repo"], entry["tag"], entry.get("dir", "."))
PY
)"
read -r repo tag dir <<<"$entry"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$tag" "$repo" "$work/repo"

grammar="$work/repo/$dir"
if [ ! -f "$grammar/src/parser.c" ]; then
    (cd "$grammar" && tree-sitter generate)
fi

dest="$base/$id"
rm -rf "$dest"
mkdir -p "$dest/tree_sitter"
cp "$grammar/src/parser.c" "$dest/"
if [ -f "$grammar/src/scanner.c" ]; then
    cp "$grammar/src/scanner.c" "$dest/"
fi
cp "$grammar"/src/tree_sitter/*.h "$dest/tree_sitter/"
license="$(ls "$grammar"/LICENSE* "$work"/repo/LICENSE* 2>/dev/null | head -n 1)"
cp "$license" "$dest/LICENSE"
