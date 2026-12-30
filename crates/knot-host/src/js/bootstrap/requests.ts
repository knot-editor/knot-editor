import { errorCode } from "./errors.js";
import { currentFrame, liveFrames } from "./frames.js";
import { nativeBindings } from "./native.js";
import { Immediate } from "./timers.js";

/** The generated type of the operation's named arguments, or any positional
 * ones for an operation that doesn't name them. */
type OperationArguments<O extends string> =
  O extends keyof HostOperations ? [arguments_: HostOperations[O]] : unknown[];

export async function requestForInvocation<O extends string>(
  invocation: Native, operation: O, ...arguments_: OperationArguments<O>
) {
  try {
    return await nativeBindings.request(
      invocation,
      operation,
      ...arguments_,
    );
  } catch (error) {
    if (errorCode(error) === "Cancelled") liveFrames.get(invocation)?.controller?.abort(error);
    throw error;
  }
}

export function request<O extends string>(operation: O, ...arguments_: OperationArguments<O>) {
  return requestForInvocation(
    currentFrame()?.invocation ?? null,
    operation,
    ...arguments_,
  );
}

// A registration or subscription is live once its host reply has installed
// the handler, but the application may call or notify it the moment it has
// handled the request. A call or notification that finds no handler waits
// until a registration in flight settles, and resumes in a later task, so the
// code that registered has continued past its `await` first; it waits again
// if its handler is still missing and other registrations are in flight.
let registrationsInFlight = 0;
let registrationWaiters: (() => void)[] = [];

function wakeRegistrationWaiters() {
  const waiters = registrationWaiters;
  registrationWaiters = [];
  for (const resolve of waiters) resolve();
}

export async function registerCallable<R>(install: (registration: R) => void, send: () => Promise<R>): Promise<R> {
  registrationsInFlight++;
  try {
    const registration = await send();
    install(registration);
    return registration;
  } finally {
    registrationsInFlight--;
    if (registrationWaiters.length > 0) {
      new Immediate(wakeRegistrationWaiters, []);
    }
  }
}

export async function whenRegistered(registered: () => boolean) {
  while (!registered() && registrationsInFlight > 0) {
    await new Promise<void>((resolve) => registrationWaiters.push(resolve));
  }
}

export async function callable<V>(table: Map<number, V>, registration: number): Promise<V | undefined> {
  await whenRegistered(() => table.has(registration));
  return table.get(registration);
}

// Runs `run` once the previous run queued on `owner[key]` has settled. A
// subscription's notifications take turns this way, so a slow listener sees
// them in order and, where the application coalesces changes until a
// notification acknowledges them, the changes made meanwhile join the next one.
export function inTurn<K extends string, T>(
  owner: { [P in K]?: Promise<unknown> }, key: K, run: () => T | Promise<T>,
): Promise<T> {
  const result = (owner[key] ?? Promise.resolve()).then(run);
  owner[key] = result.catch(() => {});
  return result;
}
