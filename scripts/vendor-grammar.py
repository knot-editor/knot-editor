#!/usr/bin/env python3
"""Replaces crates/knot-grammars/grammars/<id>/ with the generated sources and
license of the release named in grammars/sources.toml. When the tag doesn't
commit src/parser.c, runs `tree-sitter generate` in the checkout (needs the
tree-sitter CLI)."""

import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

base = Path(__file__).resolve().parent.parent / "crates/knot-grammars/grammars"


def main(grammar_id: str) -> None:
    with open(base / "sources.toml", "rb") as f:
        entry = tomllib.load(f)[grammar_id]

    with tempfile.TemporaryDirectory() as work:
        repo = Path(work) / "repo"
        subprocess.run(
            ["git", "-c", "advice.detachedHead=false", "clone", "--quiet",
             "--depth", "1", "--branch", entry["tag"], entry["repo"], repo],
            check=True,
        )
        grammar = repo / entry.get("dir", ".")
        src = grammar / "src"
        if not (src / "parser.c").exists():
            subprocess.run(["tree-sitter", "generate"], cwd=grammar, check=True)

        dest = base / grammar_id
        shutil.rmtree(dest, ignore_errors=True)
        (dest / "tree_sitter").mkdir(parents=True)
        for name in ("parser.c", "scanner.c"):
            if (src / name).exists():
                shutil.copy(src / name, dest / name)
        for header in (src / "tree_sitter").glob("*.h"):
            shutil.copy(header, dest / "tree_sitter" / header.name)
        license = next(
            path for root in (grammar, repo) for path in sorted(root.glob("LICENSE*"))
        )
        shutil.copy(license, dest / "LICENSE")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: vendor-grammar.py <id>")
    main(sys.argv[1])
