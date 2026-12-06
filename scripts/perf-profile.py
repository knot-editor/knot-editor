#!/usr/bin/env python3
"""What Knot's main thread does after each key in a samply profile.

Usage: perf-profile.py <profile.json.gz> [window ms]

Reads a profile saved with `samply record --save-only
--unstable-presymbolicate` (its `.syms.json` sidecar next to it) of a
`scripts/perf-latency.swift knot` run, and prints for the main thread:

- a timeline of a few keys: each sample's time after the key and what it was
  in: D drawing (also when inside key handling), K other key handling,
  . idle, o other;
- how long draws take soon after a key and away from keys (caret blinks);
- CPU by function within `window` ms after each key (default 900): the top
  functions by self time, and the Knot and tree-sitter functions by
  inclusive time.

Samples are weighted by the CPU time the thread used, so idle waits count
nothing.
"""

import bisect
import collections
import gzip
import json
import sys

KEY_GAP_MS = 200


def load(path):
    profile = json.load(gzip.open(path))
    symbols = json.load(open(path.removesuffix(".gz").removesuffix(".json") + ".json.syms.json"))
    strings = symbols["string_table"]
    tables = {}
    for library in symbols["data"]:
        table = sorted(library["symbol_table"], key=lambda entry: entry["rva"])
        tables[library["code_id"].upper()] = ([entry["rva"] for entry in table], table)
    return profile, strings, tables


def main_thread_names(profile, strings, tables):
    """The main thread and a function from a stack index to its frame names,
    innermost first."""
    thread = next(t for t in profile["threads"] if t["isMainThread"])
    frames, funcs = thread["frameTable"], thread["funcTable"]
    resources, stacks = thread["resourceTable"], thread["stackTable"]
    cache = {}

    def frame_name(frame):
        if frame not in cache:
            resource = funcs["resource"][frames["func"][frame]]
            library = profile["libs"][resources["lib"][resource]] if resource is not None else None
            name = "?"
            if library:
                name = library["name"]
                table = tables.get((library.get("codeId") or "").upper())
                if table:
                    index = bisect.bisect_right(table[0], frames["address"][frame]) - 1
                    if index >= 0:
                        name = strings[table[1][index]["symbol"]]
            cache[frame] = name
        return cache[frame]

    def names(stack):
        found = []
        while stack is not None:
            found.append(frame_name(stacks["frame"][stack]))
            stack = stacks["prefix"][stack]
        return found

    return thread, names


def kind(names):
    joined = " ".join(names)
    if "Window>::draw" in joined:
        return "D"
    if "handle_key_event" in joined:
        return "K"
    if names and names[0].startswith("mach_msg"):
        return "."
    return "o"


def summary(durations):
    if not durations:
        return "none"
    durations = sorted(durations)
    return (
        f"n={len(durations)}  median {durations[len(durations) // 2]:.1f} ms"
        f"  p90 {durations[int(len(durations) * 0.9)]:.1f} ms"
    )


def main():
    if len(sys.argv) < 2:
        sys.exit("usage: perf-profile.py <profile.json.gz> [window ms]")
    window = float(sys.argv[2]) if len(sys.argv) > 2 else 900
    profile, strings, tables = load(sys.argv[1])
    thread, names = main_thread_names(profile, strings, tables)
    samples = thread["samples"]
    times, stacks, cpu = samples["time"], samples["stack"], samples["threadCPUDelta"]
    stack_names = [names(stack) if stack is not None else [] for stack in stacks]
    kinds = [kind(found) if found else "." for found in stack_names]

    keys, last = [], -1e9
    for time, found in zip(times, stack_names):
        if any("handle_key_event" in name for name in found):
            if time - last > KEY_GAP_MS:
                keys.append(time)
            last = time
    print(f"{len(keys)} keys")

    print("\n-- timeline: ms after the key, kind, CPU ms")
    for key in keys[len(keys) // 2 :][:5]:
        index = bisect.bisect_left(times, key)
        line = []
        while index < len(times) and times[index] < key + 80:
            line.append(f"{times[index] - key:.0f}{kinds[index]}{(cpu[index] or 0) // 1000}")
            index += 1
        print(" ".join(line))

    draws, index = [], 0
    while index < len(times):
        if kinds[index] == "D":
            end = index
            while end + 1 < len(times) and kinds[end + 1] in "Do" and times[end + 1] - times[end] < 3:
                end += 1
            draws.append((times[index], times[end] - times[index] + 1))
            index = end + 1
        else:
            index += 1
    near = [length for start, length in draws if any(0 <= start - key < 30 for key in keys)]
    away = [length for start, length in draws if not any(0 <= start - key < 300 for key in keys)]
    print(f"\n-- draws within 30 ms after a key: {summary(near)}")
    print(f"-- draws away from keys:           {summary(away)}")

    inclusive, self_time, total = collections.Counter(), collections.Counter(), 0
    for time, found, used in zip(times, stack_names, cpu):
        if not found or not used or not any(0 <= time - key < window for key in keys):
            continue
        total += used
        self_time[found[0]] += used
        for name in set(found):
            inclusive[name] += used
    print(f"\n-- main-thread CPU within {window:.0f} ms after the keys: {total / 1000:.0f} ms")
    print("self:")
    for name, used in self_time.most_common(15):
        print(f"{used / 1000:8.0f} ms  {name[:150]}")
    print("inclusive, Knot and tree-sitter:")
    shown = [(name, used) for name, used in inclusive.most_common() if "knot" in name or name.startswith("ts_")]
    for name, used in shown[:30]:
        print(f"{used / 1000:8.0f} ms  {name[:150]}")


main()
