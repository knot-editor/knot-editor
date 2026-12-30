import { request } from "./requests.js";
import { destinationAuthority, documentPresentationFromNative } from "./targets.js";
import { expectFunction, type Opts, type Rec, string, validateJsonValue } from "./values.js";

export async function storageRead(key: unknown) {
  const result = await request("storageRead", string(key, "storage key must be text"));
  return Object.freeze(result.found ? { found: true, value: validateJsonValue(result.value) } : { found: false });
}
export async function storageWrite(key: unknown, value: unknown) {
  await request("storageWrite", string(key, "storage key must be text"), validateJsonValue(value));
}
export async function storageDelete(key: unknown) {
  await request("storageDelete", string(key, "storage key must be text"));
}
export async function storageList() {
  return Object.freeze(await request("storageList"));
}

const HISTORY_LIMIT = 50;
function historyKey(name: unknown) {
  return `history/${string(name, "history name must be text")}`;
}
async function readHistory(name: unknown) {
  const stored = await storageRead(historyKey(name));
  return stored.found && Array.isArray(stored.value) ? stored.value.filter((id) => typeof id === "string") : [];
}
export async function historyRecent(name: unknown) {
  return Object.freeze(await readHistory(name));
}
export async function historyRecord(name: unknown, id: unknown) {
  const recorded = string(id, "history ID must be text");
  const ids = await readHistory(name);
  await storageWrite(historyKey(name), [recorded, ...ids.filter((other) => other !== recorded)].slice(0, HISTORY_LIMIT));
}
export async function historyForget(name: unknown, id: unknown) {
  if (id === undefined) {
    await storageDelete(historyKey(name));
    return;
  }
  const forgotten = string(id, "history ID must be text");
  const ids = await readHistory(name);
  if (ids.includes(forgotten)) await storageWrite(historyKey(name), ids.filter((other) => other !== forgotten));
}
export async function historyOrder(name: unknown, items: unknown, key: unknown = (item: Rec) => item.id) {
  if (!Array.isArray(items)) throw new TypeError("history items must be an array");
  expectFunction(key, "history key must be a function");
  const places = new Map((await readHistory(name)).map((id, place) => [id, place]));
  const recent: [number, unknown][] = [];
  const rest: unknown[] = [];
  for (const item of items) {
    const place = places.get(key(item) as string);
    if (place === undefined) rest.push(item);
    else recent.push([place, item]);
  }
  recent.sort((left, right) => left[0] - right[0]);
  return Object.freeze([...recent.map(([, item]) => item), ...rest]);
}

function captureFromNative(value: Native) {
  return Object.freeze(value);
}
export async function recoveryList() {
  return Object.freeze((await request("recoveryList")).map(captureFromNative));
}
export async function recoveryRetain(document: unknown) {
  return captureFromNative(await request("recoveryRetain", string(document, "document identity must be text")));
}
export async function recoveryRelease(id: unknown) {
  return await request("recoveryRelease", string(id, "capture identity must be text"));
}
export async function recoveryRestore(id: unknown, options?: Opts) {
  const value = await request("recoveryRestore", string(id, "capture identity must be text"), destinationAuthority(options));
  const presentation = documentPresentationFromNative(value.presentation);
  return Object.freeze(value.outcome === "restored"
    ? { outcome: "restored", resource: value.resource, ...presentation }
    : { outcome: "preserved", owner: value.owner, ...presentation });
}
