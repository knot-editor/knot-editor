import { nativeBindings } from "./native.js";

function formatLogArgument(value: unknown) {
  if (typeof value === "string") return value;
  if (value instanceof Error) return value.stack ?? String(value);
  try {
    return JSON.stringify(value) ?? String(value);
  } catch {
    return String(value);
  }
}

// V8's console discards its output; this one writes to standard error.
for (const level of ["debug", "log", "info", "warn", "error"] as const) {
  console[level] = (...values: unknown[]) => {
    nativeBindings.log(level, values.map(formatLogArgument).join(" "));
  };
}
