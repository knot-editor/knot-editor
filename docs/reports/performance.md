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

### Where Knot's typing time goes

A samply profile of 40 presses (58 ms median, the same as unprofiled):

```sh
env -u XDG_CONFIG_HOME HOME=<empty dir> samply record --save-only \
    --unstable-presymbolicate -o knot-typing.json.gz -- target/release/knot <file>
just perf-latency knot 40   # while it runs; quit Knot to save, `samply load` to view
```

On the main thread, a key is handled within 2 ms and its frame is drawn
between about 6 and 20 ms after it; after that the thread is idle. A draw
takes 4.8 ms median (10.9 ms p90), no more than a caret-blink redraw, and
about one key in two draws a second frame. So roughly 37 ms of the 57 ms
comes after Knot's draw, in presenting the frame.

gpui-pre 0.3.11 paces frames with `CAMetalDisplayLink` on macOS 14 and later
and leaves its `preferredFrameLatency` at the default, which presents each
frame some refreshes after it is drawn; Zed paces with `CVDisplayLink`. That
is the leading suspect for the gap, not yet confirmed.

## Findings

Ranked by what a user feels.

1. **Typing is about 30 ms slower than in the other editors.** Knot's median
   keystroke-to-frame latency in a small file is 56–58 ms against 25–32 ms
   for Zed, Sublime Text, and VS Code, almost two frames at 60 Hz. The model
   work is 3.4 ms (`keystroke` in [benchmarks](benchmarks.md)) and the main
   thread is done about 20 ms after the key; the rest is frame presentation
   (see above). Next: confirm by setting `preferredFrameLatency` to 1 in a
   local gpui patch and re-measuring.
2. **An empty session takes about 960 ms to its first frame**, about 670 ms
   of it in config and extension admission (`just perf-startup`, one run).
3. **Opening one file reads it twice.**
