import { errorMessage } from "./errors.js";
import { currentFrame, type Frame, withFrame } from "./frames.js";

// The callback a command passes to a native surface it opens (picker
// highlights and queries, input values, tree-edit validation). The surface
// calls it as tasks of this package while the command awaits the surface's
// result, and returns its answer as JSON text (`nativeBindings.encodeAnswer`), or
// null for none; each call runs in the command's frame, so it has the command's
// authority until the surface settles, and a call still running afterwards
// keeps only the command's root. A failing call stops further calls and
// rethrows once the surface settles, so a surface never stays open unowned.
// Calls for which `supersedes` holds overlap, and only the failure of the
// latest of them counts, since the surface drops the others' answers.
type SurfaceCallback = (event: Native) => Promise<string | null>;
type SurfaceState = {
  open: boolean;
  callback: SurfaceCallback;
  supersedes: (event: Native) => boolean;
  latest: number;
  failure: { error: unknown } | null;
  frame: Frame | null;
};
const surfaceCallbacks = new Map<number, SurfaceState>();
let nextSurfaceSession = 1;

export async function withSurfaceCallback<T>(
  callback: SurfaceCallback,
  open: (session: number) => Promise<T>,
  supersedes: (event: Native) => boolean = () => false,
): Promise<T> {
  const session = nextSurfaceSession++;
  const command = currentFrame();
  const state: SurfaceState = { open: true, callback, supersedes, latest: 0, failure: null, frame: null };
  if (command !== null) {
    const frame: Frame = { root: command.root };
    for (const key of ["invocation", "controller", "buffer", "capture", "target"] as const) {
      Object.defineProperty(frame, key, { get: () => (state.open ? command[key] : undefined) });
    }
    state.frame = frame;
  }
  surfaceCallbacks.set(session, state);
  let result: T;
  try {
    result = await open(session);
  } finally {
    state.open = false;
    surfaceCallbacks.delete(session);
  }
  if (state.failure !== null) throw state.failure.error;
  return result;
}

globalThis.__knotSurfaceCallback = async (session: number, argument: string) => {
  const state = surfaceCallbacks.get(session);
  if (state === undefined || state.failure !== null) return { error: "the surface callback stopped" };
  const event = JSON.parse(argument);
  const call = state.supersedes(event) ? ++state.latest : null;
  try {
    const result = await withFrame(state.frame, () => state.callback(event));
    return { result: result ?? "null" };
  } catch (error) {
    if (call === null || call === state.latest) state.failure ??= { error };
    return { error: errorMessage(error) };
  }
};
