/** The path with the characters a glob would read as syntax escaped. */
export const escapeGlob = (path: string) => path.replace(/[*?[\]{}]/g, "[$&]");
