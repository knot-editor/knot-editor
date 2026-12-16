// Project settings: a `.knot/settings.json` in a folder applies its values to
// every document under that folder. For each opened document the package reads
// the files on the way from the document's folder up to the filesystem root
// and writes each one scoped by the folder's path, from the root down, so the
// nearest file wins. Each file is read once per session.
import { documents, files, settings, workbench } from "knot";
import type { DocumentInfo, JsonValue } from "knot";

const FILE = ".knot/settings.json";

type Scope = { path: string; language?: string };

/** What one file wrote, so its values can be taken back. */
type Written = { key: string; scope: Scope }[];

const isObject = (value: unknown): value is Record<string, JsonValue> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** The folder URIs from the root down to the document's folder, without trailing slashes; the root is the bare scheme and authority. */
function folders(resource: string): string[] {
  const match = /^([^:/]+:\/\/[^/]*)(\/.*)$/.exec(resource);
  if (match === null) return [];
  const result = [match[1]!];
  const path = match[2]!.split("/").slice(1, -1);
  for (let depth = 1; depth <= path.length; depth += 1) result.push(`${match[1]}/${path.slice(0, depth).join("/")}`);
  return result;
}

/** The folder's path as documents read it. */
const pathOf = (folder: string) => decodeURIComponent(/^[^:/]+:\/\/[^/]*(.*)$/.exec(folder)![1]!);

/** The glob matching every path below a folder, its own characters escaped. */
const below = (folder: string) => `${pathOf(folder).replace(/[*?[\]{}]/g, "[$&]")}/**`;

const failure = (error: unknown) => (error instanceof Error ? error.message : String(error));

export async function start() {
  const scanned = new Set<string>();
  const loaded = new Map<string, Written>();

  /** Reads and writes the file of one folder, reporting what it cannot apply. */
  async function load(folder: string) {
    const uri = `${folder}/${FILE}`;
    let text: string;
    try {
      text = await files.readText(uri);
    } catch (error) {
      if ((error as { code?: string }).code === "ResourceNotFound") return;
      await notice(uri, [failure(error)]);
      return;
    }
    const written: Written = [];
    loaded.set(uri, written);
    const problems: string[] = [];
    let data: unknown;
    try {
      data = JSON.parse(text);
    } catch (error) {
      await notice(uri, [`invalid JSON: ${failure(error)}`]);
      return;
    }
    if (!isObject(data)) {
      await notice(uri, ["the top level must be an object"]);
      return;
    }
    const path = below(folder);
    const write = async (values: Record<string, JsonValue>, scope: Scope) => {
      for (const [key, value] of Object.entries(values)) {
        try {
          await settings.set({ [key]: value } as never, scope);
          written.push({ key, scope });
        } catch (error) {
          problems.push(`${key}: ${failure(error)}`);
        }
      }
    };
    const { languages, ...own } = data;
    await write(own, { path });
    if (languages !== undefined) {
      if (!isObject(languages)) problems.push("languages: must be an object");
      else {
        for (const [language, values] of Object.entries(languages)) {
          if (isObject(values)) await write(values, { path, language });
          else problems.push(`languages.${language}: must be an object`);
        }
      }
    }
    if (problems.length > 0) await notice(uri, problems);
  }

  async function notice(uri: string, problems: string[]) {
    await workbench.showNotice({
      title: "Project settings",
      message: `${pathOf(uri)}: ${problems.join("; ")}`,
      severity: "warning",
    });
  }

  async function open(info: DocumentInfo) {
    const resource = info.resourceUri;
    if (resource === null) return;
    const missing = folders(resource).filter((folder) => !scanned.has(folder));
    for (const folder of missing) scanned.add(folder);
    for (const folder of missing) await load(folder);
  }

  await documents.track(async (info) => {
    await open(info);
  });
}
