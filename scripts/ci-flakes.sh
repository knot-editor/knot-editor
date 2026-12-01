#!/usr/bin/env bash
# Counts test failures per test over the JUnit reports of recent CI runs.
# Usage: scripts/ci-flakes.sh [runs]
set -euo pipefail
runs="${1:-30}"

dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT

ids="$(gh run list --workflow ci.yml --limit "$runs" --json databaseId --jq '.[].databaseId')"
for id in $ids; do
    gh run download "$id" --name junit --dir "$dir/$id" >/dev/null 2>&1 || rm -rf "${dir:?}/$id"
done

reports=("$dir"/*/junit.xml)
if [ ! -e "${reports[0]}" ]; then
    echo "no JUnit reports in the last $runs CI runs" >&2
    exit 0
fi
echo "${#reports[@]} reports from the last $runs CI runs" >&2

# A failing testcase holds a <failure> or <error> child; print "run<TAB>test".
for report in "${reports[@]}"; do
    run="$(basename "$(dirname "$report")")"
    awk -v run="$run" '
        /<testcase / {
            name = ""; classname = ""
            if (match($0, /classname="[^"]*"/)) classname = substr($0, RSTART + 11, RLENGTH - 12)
            if (match($0, / name="[^"]*"/)) name = substr($0, RSTART + 7, RLENGTH - 8)
            current = classname "::" name
        }
        /<(failure|error)[ >]/ { print run "\t" current }
    ' "$report"
done | sort -u | awk -F'\t' '
    { count[$2]++; runs[$2] = runs[$2] " " $1 }
    END { for (t in count) printf "%d\t%s\truns:%s\n", count[t], t, runs[t] }
' | sort -rn
