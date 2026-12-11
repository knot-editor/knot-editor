// The project registry record: one application-global storage record holding
// every project's stable ID, optional name, and roots, plus the recent selection.
import type { JsonValue } from "knot";
import { object } from "./json.js";

export const RECORD_KEY = "projects";
export const SCHEMA = 2;

export const COLOR_COUNT = 10;

export type Project = {
  id: string;
  /** An explicit name, or null to display one inferred from the roots. */
  name: string | null;
  roots: string[];
  /** An explicit color, an index from 0 to 9, or null for the automatic one. */
  color: number | null;
  createdAt: number | null;
  lastOpenedAt: number | null;
};

export type Registry = {
  schema: number;
  projects: Project[];
  recentProjectId: string | null;
};

export function emptyRegistry(): Registry {
  return { schema: SCHEMA, projects: [], recentProjectId: null };
}

function projectFromJson(value: JsonValue): Project | null {
  const record = object(value);
  if (record === null) return null;
  if (typeof record.id !== "string" || record.id.length === 0) return null;
  if (record.name !== null && (typeof record.name !== "string" || record.name.length === 0)) return null;
  if (!Array.isArray(record.roots)) return null;
  const roots = record.roots.filter((root) => typeof root === "string");
  return {
    id: record.id,
    name: record.name,
    roots,
    color: Number.isInteger(record.color) && (record.color as number) >= 0 && (record.color as number) < COLOR_COUNT
      ? (record.color as number)
      : null,
    createdAt: typeof record.createdAt === "number" ? record.createdAt : null,
    lastOpenedAt: typeof record.lastOpenedAt === "number" ? record.lastOpenedAt : null,
  };
}

/** Parses a stored registry record, throwing on any unsupported shape. */
export function registryFromJson(value: JsonValue): Registry {
  const record = object(value);
  if (record === null) throw new Error("stored projects record is not an object");
  if (record.schema !== SCHEMA || !Array.isArray(record.projects)) {
    throw new Error(`unsupported projects record schema: ${String(record.schema)}`);
  }
  const projects = [];
  for (const entry of record.projects) {
    const project = projectFromJson(entry);
    if (project === null) throw new Error("stored projects record contains an invalid entry");
    projects.push(project);
  }
  return {
    schema: SCHEMA,
    projects,
    recentProjectId: typeof record.recentProjectId === "string" ? record.recentProjectId : null,
  };
}

export function newProjectId() {
  return `p-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

/** The decoded last path segment of a URI. */
export function suggestedName(uri: string): string {
  const segment = uri.split("/").filter((part) => part.length > 0).pop() ?? "project";
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

export function projectById(registry: Registry, id: string): Project | null {
  return registry.projects.find((project) => project.id === id) ?? null;
}

/** Order-insensitive equality of two deduplicated root lists. */
export function sameRoots(left: readonly string[], right: readonly string[]) {
  return left.length === right.length && left.every((root) => right.includes(root));
}

export function projectWithRoots(registry: Registry, roots: readonly string[]): Project | null {
  if (roots.length === 0) return null;
  return registry.projects.find((project) => sameRoots(project.roots, roots)) ?? null;
}

/** The first root's folder name, plus the number of further roots. */
export function rootsLabel(project: Project): string | null {
  const [first, ...rest] = project.roots;
  if (first === undefined) return null;
  return rest.length === 0 ? suggestedName(first) : `${suggestedName(first)} +${rest.length}`;
}

/** The explicit name, else the one inferred from the roots. */
export function displayName(project: Project): string {
  return project.name ?? rootsLabel(project) ?? "Empty project";
}

/**
 * The roots as readable paths, which tell apart folders with one name. A home
 * directory under /Users or /home shows as `~`.
 */
export function rootsPath(project: Project): string {
  return project.roots.map(readablePath).join(", ");
}

function readablePath(uri: string) {
  const path = uri.replace(/^file:\/\//, "").replace(/(.)\/$/, "$1");
  let decoded = path;
  try {
    decoded = decodeURIComponent(path);
  } catch {
    // A malformed escape keeps the raw text.
  }
  return decoded.replace(/^\/(?:Users|home)\/[^/]+(?=\/|$)/, "~");
}

function updated(registry: Registry, id: string, change: (project: Project) => Project): Registry {
  return {
    ...registry,
    projects: registry.projects.map((project) => (project.id === id ? change(project) : project)),
  };
}

/** Adds a project and makes it the recent selection. */
export function withProject(registry: Registry, project: Project): Registry {
  return { ...registry, projects: [...registry.projects, project], recentProjectId: project.id };
}

export function withoutProject(registry: Registry, id: string): Registry {
  return {
    ...registry,
    projects: registry.projects.filter((project) => project.id !== id),
    recentProjectId: registry.recentProjectId === id ? null : registry.recentProjectId,
  };
}

/** Sets an explicit name, or restores the inferred one with null. */
export function renamed(registry: Registry, id: string, name: string | null): Registry {
  return updated(registry, id, (project) => ({ ...project, name }));
}

export function withRoots(registry: Registry, id: string, roots: string[]): Registry {
  return updated(registry, id, (project) => ({ ...project, roots }));
}

/** Records a project as the recent selection, opened at `now`. */
export function selected(registry: Registry, id: string, now: number): Registry {
  return { ...updated(registry, id, (project) => ({ ...project, lastOpenedAt: now })), recentProjectId: id };
}

/** Sets an explicit color, an index from 0 to 9. */
export function recolored(registry: Registry, id: string, color: number): Registry {
  return updated(registry, id, (project) => ({ ...project, color }));
}

/** A stable color for a project that has none: a hash of its ID. */
export function defaultColor(id: string): number {
  let hash = 2166136261;
  for (const char of id) hash = Math.imul(hash ^ char.codePointAt(0)!, 16777619) >>> 0;
  return hash % COLOR_COUNT;
}

/** The project's color index, explicit or automatic. */
export function colorOf(project: Project): number {
  return project.color ?? defaultColor(project.id);
}

/** The theme color key for a color index. */
export function colorKey(index: number): string {
  return `project.color${index}`;
}

/**
 * One or two uppercase letters naming a project: the first letter of each of
 * the first two words (split on spaces, `-`, `_`, `.`), or the first two
 * letters of a single word.
 */
export function initials(name: string): string {
  const words = name.split(/[\s\-_.]+/).filter((word) => word.length > 0);
  const letters = words.length >= 2
    ? [...words[0]!].slice(0, 1).concat([...words[1]!].slice(0, 1))
    : [...(words[0] ?? "?")].slice(0, 2);
  return letters.join("").toUpperCase();
}

/** A project's badge: its initials on its color. */
export function badgeOf(project: Project, color = colorOf(project)) {
  return { text: initials(displayName(project)), color: colorKey(color) };
}

function contains(root: string, uri: string) {
  const base = root.replace(/\/+$/, "");
  return uri === base || uri.startsWith(`${base}/`);
}

/**
 * The project owning each file: the one with the deepest root containing it,
 * the most recently opened among equal roots, or null under no root.
 */
export function ownersOf(registry: Registry, uris: readonly string[]) {
  return uris.map((uri) => {
    let best: Project | null = null;
    let bestDepth = -1;
    for (const project of registry.projects) {
      for (const root of project.roots) {
        if (!contains(root, uri)) continue;
        const depth = root.replace(/\/+$/, "").length;
        if (
          depth > bestDepth ||
          (depth === bestDepth && (project.lastOpenedAt ?? -1) > (best?.lastOpenedAt ?? -1))
        ) {
          best = project;
          bestDepth = depth;
        }
      }
    }
    return best === null ? null : { id: best.id, name: displayName(best), badge: badgeOf(best) };
  });
}
