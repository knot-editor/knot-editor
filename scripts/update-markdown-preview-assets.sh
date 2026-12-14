#!/usr/bin/env bash
# Vendors the Markdown preview's page libraries, with their licenses, into
# the @knot/language-markdown package's assets. Change a version here and run
# the script to update a library.
set -euo pipefail
cd "$(dirname "$0")/.."

markdown_it=15.0.3
dompurify=3.5.1
mermaid=12.4.1

out=extensions/@knot/language-markdown/assets/vendor
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

unpack() {
    mkdir -p "$work/$1"
    (cd "$work/$1" && npm pack --silent "$1@$2" >/dev/null && tar -xzf ./*.tgz)
}

unpack markdown-it "$markdown_it"
unpack dompurify "$dompurify"
unpack mermaid "$mermaid"

rm -rf "$out"
mkdir -p "$out"
cp "$work/markdown-it/package/dist/browser/markdown-it.umd.min.js" "$out/markdown-it.min.js"
cp "$work/markdown-it/package/LICENSE" "$out/markdown-it.LICENSE"
cp "$work/dompurify/package/dist/purify.min.js" "$out/purify.min.js"
cp "$work/dompurify/package/LICENSE" "$out/dompurify.LICENSE"
cp "$work/mermaid/package/dist/mermaid.min.js" "$out/mermaid.min.js"
cp "$work/mermaid/package/LICENSE" "$out/mermaid.LICENSE"
# The bundles point at source maps the package does not ship.
for file in "$out"/*.js; do
    grep -v '^//# sourceMappingURL=' "$file" >"$file.tmp" || true
    mv "$file.tmp" "$file"
done
