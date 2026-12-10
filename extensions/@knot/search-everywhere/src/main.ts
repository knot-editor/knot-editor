import { sectionContract, welcome as welcomeSurface } from "@knot/welcome";
import { start } from "./extension.js";
import { SECTION, welcomeRows, TITLE } from "./welcomeSection.js";

await start();
await sectionContract(SECTION).serve({ rows: ({ roots, limit }) => welcomeRows(roots, limit) });
try {
  await (await welcomeSurface.client()).register({ id: SECTION, title: TITLE });
} catch {
  // `@knot/welcome` is disabled or failed.
}
