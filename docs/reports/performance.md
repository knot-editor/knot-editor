# Performance

What someone feels while working in Knot, next to Zed, Sublime Text, and
VS Code. Measured on an Apple M1 Pro (32 GB), macOS 27.2.1, 2026-12-03, Knot
release build at `8e0f01b4`. Other machines differ; compare runs on one
machine.

## Typing latency

`scripts/perf-latency.swift <app> [presses]` places the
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

The generated 10 MB Rust file (`large-10mb.rs` from `cargo run --release -p knot-model --example perf_fixtures -- <dir>`, a
repeated seven-line function), caret at the start, a separate copy per
editor. Knot and Zed only.

| Editor | Version | Key | Median | p95 | Min | Max |
|---|---|---|---|---|---|---|
| Knot | `1ed649f8` | `a` | 631.6 ms | 663.4 ms | 55.3 ms | 681.7 ms |
| Knot | `1ed649f8` | Backspace | 636.8 ms | 693.5 ms | 51.4 ms | 871.0 ms |
| Zed | 1.31.0 | `a` | 25.1 ms | 28.8 ms | 16.4 ms | 32.3 ms |
| Zed | 1.31.0 | Backspace | 24.0 ms | 26.2 ms | 18.4 ms | 37.3 ms |
| Knot | `eb2db899` | `a` | 68.7 ms | 84.4 ms | 48.6 ms | 92.2 ms |
| Knot | `eb2db899` | Backspace | 48.0 ms | 58.2 ms | 43.1 ms | 60.5 ms |

At `1ed649f8`, Knot's first presses after opening took 51–69 ms, as in the
small file; from about the twelfth press on (counting warmup), every press
took 595–871 ms. The `eb2db899` rows are 40 presses started 10 s after
opening, with highlighting intact throughout.

A samply profile at `1ed649f8` (recorded and read as in the next section)
had nearly all main-thread CPU in the editor's paint running tree-sitter
queries: the highlight query (`Layer::paint_highlights`, 6.7 s over 26 keys)
and the fold query (`fold::collect`, 2.3 s). The cause was the probe's own
edit: an `a` before the first `fn` makes tree-sitter-rust's error recovery
nest the rest of the file one level per function, 140,000 levels deep. Every
query near the top walked that chain, and past about 65,000 levels the query
cursor returned no captures, which dropped highlighting. Each such reparse
also took about 10 s in the background. Knot now rejects a parse that nests
an error that deeply and keeps the previous tree, and a new edit cancels a
running reparse (see
[core and buffers](../architecture/core-and-buffers.md)); the
`*_after_top_level_error` benches in [benchmarks](benchmarks.md) guard it.

### Where Knot's typing time goes

A samply profile of 40 presses (58 ms median, the same as unprofiled):

```sh
env -u XDG_CONFIG_HOME HOME=<empty dir> samply record --save-only \
    --unstable-presymbolicate -o knot-typing.json.gz -- target/release/knot <file>
scripts/perf-latency.swift knot 40   # while it runs; quit Knot to save
python3 scripts/perf-profile.py knot-typing.json.gz 100   # or `samply load` to view
```

On the main thread, a key's first draw starts within about 2 ms of it, and
most keys draw again about 14–20 ms after it; from about 25 ms the thread is
idle. A draw takes 5.5 ms median (11.1 ms p90), close to a caret-blink
redraw (4.9 ms).

The `knot::perf` frame trace, lined up with `perf-latency -v`, and a local
gpui-pre patch logging each display-link update and Metal commit split a
press at the commit of the first frame holding the edit. These runs used the
built-in display (120 Hz) at `3c90d0f4`, 20 presses after 6 warmup each, so
their totals are not comparable with the table above; Zed 1.31.0 measured
45.4 ms on it. The minimal app is gpui-pre's own `input` example, with the
same input path as Knot's editor, at 1200×800.

| App | Frame pacing | Median | Key to commit | Commit to frame |
|---|---|---|---|---|
| Knot | `CAMetalDisplayLink` (shipped) | 53.3 ms | 26.5 ms | 29.5 ms |
| Knot | `CVDisplayLink` | 34.0 ms | 18.1 ms | 12.5 ms |
| Minimal app | `CAMetalDisplayLink`, idle between keys | 27.0 ms | 16.5 ms | 12.4 ms |
| Minimal app | `CAMetalDisplayLink`, redrawing every 150 ms | 46.0 ms | 15.0 ms | 30.1 ms |
| Minimal app | `CVDisplayLink`, redrawing every 50 ms | 22.2 ms | 11.6 ms | 9.5 ms |

Most of the gap is in gpui-pre's presentation. On macOS 14 and later it
draws only inside `CAMetalDisplayLink` updates, whose
`targetPresentationTimestamp` is 33.3 ms after the update. A drawable is
shown about 12 ms after its commit when the link has been paused for a
while, but about 30 ms after it when the window drew in the last ~150 ms,
which is always the case while someone types. Knot is always in that case
under the probe too: an extension's window title update refreshes the whole
window about 1.3 s after each edit, so 55–120 ms before the next press. With
the pre-macOS 14 `CVDisplayLink` path (`nextDrawable`, then
`presentDrawable`), commit to frame is 10–13 ms whatever the recent frames.
The link's `preferredFrameLatency` (default 2) does not change the 33.3 ms:
at 1 Knot measured 49.9 ms.

The first frame drawn after the key holds the edit. Knot's remaining
10 ms over the minimal app, before the commit, comes from:

- A synchronous draw outside the link: gpui draws a dirty window before
  dispatching a key event, here the key-up, so the update that presents
  waits for that draw to end, often missing a refresh.
- Redraws of the same revision: the word-highlight package clears its
  decorations after every edit even when none are shown, and the editor
  repaints for it 10–15 ms after the key. When that lands before the update,
  the update draws the frame again before committing it. The status bar also
  refreshes the whole window about 30 ms after the key.
- Render to paint takes 3–13 ms for the editor, against under 1 ms for the
  minimal app.

Later redraws of the same revision come from breadcrumbs (~180 ms), the
Outline (~240 ms), and the window title (~1.3 s).

On the official `gpui` 0.3.0 (release build, built-in 120 Hz display,
20 presses after 6 warmup), the macOS platform paces frames with a
`CADisplayLink` and Knot's typing median is 23.5 ms (p95 35.7 ms): the
`CAMetalDisplayLink` delay above is gone.

## Large files

The fixtures from `cargo run --release -p knot-model --example perf_fixtures -- <dir>`: the 10 MB and 100 MB generated Rust
files and `minified-5mb.js`, a single 5 MB line. Knot at `8c5eb057`, launched
in a throwaway profile with `KNOT_LOG=knot::perf=info`; "Highlighted" is the
`first parse done` milestone, and memory is `footprint`'s `phys_footprint`
2 s after it. The small file is the 37 KB one above.

| File | Document shown | Highlighted | Memory |
|---|---|---|---|
| small | 0.99 s | 0.96 s | 178 MB |
| 10 MB | 0.97 s | 2.5 s | 736 MB |
| 100 MB | 1.10 s | 16.9 s | 5.4 GB |
| minified 5 MB | 1.02 s | 31 s | 1.9 GB |

With windowed parsing (`f2bf7e38`, the same method), a large file parses
only around what its editors show:

| File | Document shown | Highlighted | Memory |
|---|---|---|---|
| 10 MB | 0.98 s | 0.98 s | 251 MB |
| 100 MB | 1.06 s | 1.04 s | 625 MB |

Typing in the 100 MB file before windowing (40 presses, 25 s after opening): 90.2 ms median
for `a` and 82.5 ms for Backspace, at 5.6 GB. In the minified file Knot does
not respond: the main thread spends all its time painting the editor, the
window does not answer accessibility queries, and the probe cannot run. A
5 s sample has the time under `editor::layout::x_for_index_dir`, which
collects every glyph of the line on each call; turning a click into a
position calls it once per character. Other editors were not measured.

With the line cut at 10,000 bytes unwrapped and the syntax window inside the
line (`1c20071c`, `ae6c17bb`), the minified file is highlighted 0.77–0.84 s
after launch at 256 MB, and an idle window draws nothing. These runs had the
display asleep, so time to the document's first frame and typing latency
were not measured. `keystroke_long_line` in [benchmarks](benchmarks.md)
times the model's share of a key in a 5 MB line.

### Next to the other editors

`scripts/perf-open.swift [-s seconds] <app> [file] [-- app arguments]`
(compiled with `swiftc -O`) launches
an editor, times it to its first window, then captures that window with
ScreenCaptureKit until no frame has visibly changed more than a caret,
outside the title and status bars, for the settle time. "Readable" is the
first window, "Settled" the last such change, and memory the
`phys_footprint` of the editor's processes at that point. Each editor ran
in a throwaway profile: Knot in an empty `HOME`, Zed with `--user-data-dir`
(the fixtures folder trusted beforehand), Sublime Text with `--safe-mode`,
and VS Code with `--user-data-dir` and `--extensions-dir`. One run after a
warmup, a 5 s settle (15 s for Zed, which highlights the 100 MB file late),
saved frames checked by eye. Knot at `070818fc`, Zed 1.31.0, Sublime Text
Build 4215, VS Code 1.149.0; window sizes differ (Knot and Sublime about
800×620 to 980×710 points, Zed 1510×1010, VS Code 1180×790).

| File | Editor | Readable | Settled | Highlighted | Memory |
|---|---|---|---|---|---|
| small | Knot | 0.85 s | 0.85 s | yes | 192 MB |
| small | Zed | 0.42 s | 0.42 s | yes | 229 MB |
| 10 MB | Knot | 0.84 s | 1.18 s | yes | 261 MB |
| 10 MB | Zed | 0.45 s | 1.96 s | yes | 958 MB |
| 10 MB | Sublime Text | 0.66 s | 2.28 s | yes | 222 MB |
| 10 MB | VS Code | 0.56 s | 2.03 s | no | 1.38 GB |
| 100 MB | Knot | 0.86 s | 1.31 s | yes | 632 MB |
| 100 MB | Zed | 0.57 s | 14.8 s | yes | 7.3 GB |
| 100 MB | Sublime Text | 0.71 s | 4.26 s | no | 629 MB |
| 100 MB | VS Code | 0.59 s | 2.21 s | no | 1.23 GB |
| minified 5 MB | Knot | 0.87 s | 3.30 s | yes | 780 MB |
| minified 5 MB | Zed | 0.71 s | 2.17 s | yes | 1.50 GB |
| minified 5 MB | Sublime Text | 0.67 s | 1.16 s | no | 176 MB |
| minified 5 MB | VS Code | 0.60 s | 4.01 s | no | 1.18 GB |

VS Code turns highlighting off for all three large files and says so;
Sublime Text opens the 100 MB file as plain text. Zed shows the 100 MB file
unhighlighted at once and highlights it at 14.8 s, growing to 7.3 GB. Knot's
small file shows its text in the first frame; its Outline fills at 1.1 s.

Knot's minified file is worse than with the display asleep above: the
highlighted line reaches the screen at 3.3 s, about 1.45 s after the
`first parse done` milestone (1.8 s), at 630–790 MB over five runs.

### Where large-file memory goes

`cargo run --release -p knot-model --example syntax_memory -- <file>` opens a file in a `BufferModel` without the app
and prints malloc's live bytes after each step, which include tree-sitter's
C allocations. For the 10 MB file:

| Step | Live memory added |
|---|---|
| Text | 10 MB |
| Buffer | 16 MB |
| Parse | 483 MB |
| Folds and highlights | 4 MB |

The parse is tree-sitter's tree alone: 4.3M visible nodes in 5.1M malloc
blocks of about 95 bytes, one parse and no second tree. That is 47 bytes per
source byte for this dense fixture and 22–35 for Knot's own Rust and
TypeScript files, linear in size, which matches the 100 MB file. Node size is
tree-sitter's, so the fix is not to hold a whole-file tree for large files.
The remaining ~40 MB of the 560 MB the app adds over a small file is
app-side, by difference.

With windowed parsing the parse adds 3 MB for both the 10 MB and the 100 MB
file. What the 100 MB file still costs is text and buffer (228 MB live), and
indentation folds read the whole text when a fold command asks for every
region (32 MB live, 270 MB of footprint at the peak).

## Startup

A release launch with `KNOT_PERF_QUIT=1` in a throwaway `HOME`, 10 runs after 2 warmups, Knot at `8c5eb057`:
0.99 s ± 0.08 s for an empty session, 0.94 s into the small file, 0.96 s into
the 10 MB file, and 1.06–1.09 s into the 100 MB and minified files. Config
and extension admission takes 580–710 ms of each. Opening a file still reads
it twice, the second read 7–28 ms after the first; the 10 MB file was read a
third time at 4.1 s.

Timed from outside with `scripts/perf-open.swift` (as [above](#next-to-the-other-editors),
five runs): an empty session shows its window at 0.86 s in Knot (162 MB)
and 0.44 s in Zed (199 MB). About 1 s after its first frame, Knot's title
bar contents shift a few pixels. Sublime Text and VS Code were not
measured here.

At `ba3d95f7` (2026-12-28, the same machine, under other load), with code-free
language packages and an empty profile for every run, an empty session takes
1.59 s ± 0.03 s with `KNOT_PERF_QUIT=1`, and `perf-open` shows its window at
1.55 s with 178 MB (medians of five runs). These are not a before and after:
the bundled languages and packages have grown since `8c5eb057`, and the build
just before the change was not measured. Most of the time is query
compilation, which startup waits for before it registers any package.
Compiling every bundled language takes 1.92 s one after another and 0.95 s in
parallel, bounded by the slowest: Swift 899 ms, C++ 294 ms, SQL 122 ms, TSX
102 ms, and under 90 ms for each other one. Registering all 44 packages after
that takes about 0.3 s.

## Large repository

The Linux kernel at `d06ce6f1e` (97,390 tracked files), warm cache.
`cargo run --release -p knot-model --example walk_bench -- ~/src/linux` indexes 97,364 files in 0.23 s.
`grep_bench ~/src/linux <pattern>` (a `knot-model` example) takes 1.29 s for `EXPORT_SYMBOL_GPL`
and 1.33 s for `spin_lock\w*\(&`, against 0.87 s and 0.88 s for rg.
Launched on the checkout, Knot logs `file index scanned` at 1.22 s, 0.38 s
after its first frame, at 213 MB. File picker queries and Git were not
measured.

## Findings

Ranked by what a user feels.

1. **Fixed: typing in a 10 MB file took about 640 ms per key** and dropped
   highlighting, against 25 ms in Zed; it is now 48–69 ms median, as in the
   small file.
2. **Typing is about 30 ms slower than in the other editors.** Knot's median
   keystroke-to-frame latency in a small file is 56–58 ms against 25–32 ms
   for Zed, Sublime Text, and VS Code, almost two frames at 60 Hz. The model
   work is 3.4 ms (`keystroke` in [benchmarks](benchmarks.md)). About
   17 ms of it is gpui-pre presenting through a `CAMetalDisplayLink` that
   frequent frames keep warm, and about 10 ms is Knot drawing frames twice
   before the commit (see above).
3. **Fixed: a file with one multi-megabyte line made Knot unresponsive**;
   unwrapped lines now show their first 10,000 bytes. But with the display
   on, the 5 MB minified file highlights at 3.3 s and 630–790 MB, against
   2.2 s in Zed; Sublime Text and VS Code don't highlight it.
4. **Fixed: large files used far too much memory**, 736 MB with the 10 MB
   file open and 5.4 GB with the 100 MB one, almost all of it the syntax
   tree; windowed parsing brings them to 261 MB and 632 MB, below every
   other editor but Sublime Text (222 MB and 629 MB).
5. **Fixed: highlighting a large file took long**, 2.5 s for 10 MB and 17 s
   for 100 MB; they now highlight at 1.2 s and 1.3 s, sooner than any other
   editor (Zed: 2.0 s and 14.8 s; VS Code and Sublime Text drop
   highlighting).
6. **Startup is over three times Zed's**: 1.55 s to an empty window against
   0.44 s, about 0.9 s of it waiting for Swift's queries to compile. The title
   bar shifts about 1 s after the first frame.
7. **Workspace text search is 1.5× slower than rg** on the kernel.
8. **Opening one file reads it twice.**
