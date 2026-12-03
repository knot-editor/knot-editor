# Performance

What someone feels while working in Knot, next to Zed, Sublime Text, and
VS Code. Measured on an Apple M1 Pro (32 GB), macOS 27.2.1, 2026-12-03, Knot
release build at `8e0f01b4`. Other machines differ; compare runs on one
machine.

## Typing latency

`just perf-latency <app> [presses]` (`scripts/perf-latency.swift`) places the
editor's window at 1200×800 points on the main display (LG UltraFine 5K,
60 Hz), then alternately types `a` and Backspace as system key events. A
press's latency is from posting the key to the display time of the first
captured frame whose pixels differ from the frame before it, so it includes
the system's capture and display pipeline but not keyboard hardware.
Presses wait for late repaints of the previous one and avoid caret blink
toggles. Knot runs in a throwaway profile (`HOME` set to an empty directory).

Small file: a 37 KB Rust file (a copy of `crates/knot-core/src/buffer.rs`),
caret at the start of the first line.

| Editor | Version | Key | Median | p95 | Min | Max |
|---|---|---|---|---|---|---|
| Knot | `8e0f01b4` | `a` | 57.9 ms | 63.0 ms | 47.6 ms | 76.0 ms |
| Knot | `8e0f01b4` | Backspace | 56.4 ms | 66.0 ms | 52.2 ms | 67.8 ms |
| Zed | 1.31.0 | `a` | 31.1 ms | 41.0 ms | 14.1 ms | 42.1 ms |
| Zed | 1.31.0 | Backspace | 30.6 ms | 39.5 ms | 20.6 ms | 41.2 ms |
| Sublime Text | Build 4215 | `a` | 32.4 ms | 48.7 ms | 11.8 ms | 49.2 ms |
| Sublime Text | Build 4215 | Backspace | 26.0 ms | 33.9 ms | 14.9 ms | 37.6 ms |
| VS Code | 1.105.1 | `a` | 26.7 ms | 29.2 ms | 22.9 ms | 33.0 ms |
| VS Code | 1.105.1 | Backspace | 25.4 ms | 29.4 ms | 23.6 ms | 30.1 ms |

Each row is 10 presses after 6 warmup presses, all with Rust highlighting.
The setups differed in these ways, all too small to explain Knot's gap:

- Zed and VS Code had Vim mode on. Zed's first warmup `a` switched it to
  insert mode; VS Code was put in insert mode by hand.
- Sublime Text's unsaved buffer had lost the first `/` of line 1, so it typed
  before `/!` rather than `//!`.
- VS Code's caret was at the end of `//! ` on line 15, and rust-analyzer had
  failed to start, so no language server ran.

### Large file

The generated 10 MB Rust file (`large-10mb.rs` from `just perf-fixtures`, a
repeated seven-line function), caret at the start, a separate copy per
editor. Knot and Zed only.

| Editor | Version | Key | Median | p95 | Min | Max |
|---|---|---|---|---|---|---|
| Knot | `1ed649f8` | `a` | 631.6 ms | 663.4 ms | 55.3 ms | 681.7 ms |
| Knot | `1ed649f8` | Backspace | 636.8 ms | 693.5 ms | 51.4 ms | 871.0 ms |
| Zed | 1.31.0 | `a` | 25.1 ms | 28.8 ms | 16.4 ms | 32.3 ms |
| Zed | 1.31.0 | Backspace | 24.0 ms | 26.2 ms | 18.4 ms | 37.3 ms |

Knot's first presses after opening took 51–69 ms, as in the small file; from
about the twelfth press on (counting warmup), every press took 595–871 ms.

A samply profile (recorded and read as in the next section, on this file)
has 10 s of main-thread CPU in the 900 ms after 26 keys, nearly all of it in
the editor's paint running tree-sitter queries. Both are limited to the
visible lines, yet cost what the file size makes them cost:

| Path | CPU |
|---|---|
| `EditorView::cache_syntax` → `SyntaxState::highlights` → `Layer::paint_highlights` (highlight query) | 6.7 s |
| `EditorState::fold_marks` → `SyntaxState::fold_regions_starting_in` → `fold::collect` (injection query) | 2.3 s |

`ts_query_cursor__advance` alone is 7.2 s of self time. Both paths need the
syntax tree, which is why typing is fast until the background parse lands.
The `syntax_50k_rust` benchmarks for the same work stay small (82 µs for
visible highlights) on a 50,000-line file, so the cost grows with the file,
not with the visible window.

While typing in this file, highlighting disappeared for a while and came
back (seen during the profiled run). Presses painted without highlights are
the likely source of the fast presses mixed into that run (12–63 ms against
600–730 ms), not yet checked.

### Where Knot's typing time goes

A samply profile of 40 presses (58 ms median, the same as unprofiled):

```sh
env -u XDG_CONFIG_HOME HOME=<empty dir> samply record --save-only \
    --unstable-presymbolicate -o knot-typing.json.gz -- target/release/knot <file>
just perf-latency knot 40   # while it runs; quit Knot to save
python3 scripts/perf-profile.py knot-typing.json.gz 100   # or `samply load` to view
```

On the main thread, a key's first draw starts within about 2 ms of it, and
most keys draw again about 14–20 ms after it; from about 25 ms the thread is
idle. A draw takes 5.5 ms median (11.1 ms p90), close to a caret-blink
redraw (4.9 ms). So roughly 30 ms of the 57 ms comes after Knot's last draw,
in presenting the frame.

gpui-pre 0.3.11 paces frames with `CAMetalDisplayLink` on macOS 14 and later
and leaves its `preferredFrameLatency` at the default, 2. Setting it to 1 in
a local patch left typing unchanged (56.5 ms median), so it is not the cause.

## Findings

Ranked by what a user feels.

1. **Typing in a 10 MB file takes about 640 ms per key**, against 25 ms in
   Zed. It starts at small-file speed and degrades once the syntax tree
   lands: each paint runs highlight (about 260 ms a key) and fold (about
   90 ms) tree-sitter queries whose cost grows with the file.
   Highlighting also disappears for a while during typing and comes back.
2. **Typing is about 30 ms slower than in the other editors.** Knot's median
   keystroke-to-frame latency in a small file is 56–58 ms against 25–32 ms
   for Zed, Sublime Text, and VS Code, almost two frames at 60 Hz. The model
   work is 3.4 ms (`keystroke` in [benchmarks](benchmarks.md)) and the main
   thread is done about 25 ms after the key; the rest is frame presentation
   (see above), cause not yet found.
3. **An empty session takes about 960 ms to its first frame**, about 670 ms
   of it in config and extension admission (`just perf-startup`, one run).
4. **Opening one file reads it twice.**
