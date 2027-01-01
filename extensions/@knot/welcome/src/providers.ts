// The sections other packages announce through the `welcome` contract. Their
// rows are pulled per window; a section whose call fails is left out, and
// one whose provider is gone is forgotten.
import { errorCode } from "knot";
import { sectionContract } from "./contract.js";
import type { Section } from "./sections.js";

/** Whether a rejected call means the provider is no longer served. */
function isContractNotFound(error: unknown): boolean {
  return errorCode(error) === "ContractNotFound";
}

export function createProviders() {
  const titles = new Map<string, string>();
  return {
    register(id: string, title: string) {
      titles.set(id, title);
    },
    /** The announced sections for a window with these root URIs, in announcement order. */
    async pull(roots: readonly string[], limit: number): Promise<Section[]> {
      const sections = await Promise.all(
        [...titles].map(async ([id, title]): Promise<Section | null> => {
          try {
            const rows = await (await sectionContract(id).client()).rows({ roots, limit });
            return {
              id,
              title,
              rows: rows.map((row) => ({
                label: row.label,
                description: row.detail ?? null,
                key: null,
                ...(row.icon === undefined ? {} : { icon: row.icon }),
                ...(row.pills === undefined ? {} : { pills: row.pills }),
                command: row.command,
                ...(row.arguments === undefined ? {} : { arguments: row.arguments }),
              })),
            };
          } catch (error) {
            if (isContractNotFound(error)) titles.delete(id);
            return null;
          }
        }),
      );
      return sections.filter((section) => section !== null);
    },
  };
}
