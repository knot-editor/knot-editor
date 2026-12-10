import { sectionContract, start as startSurface } from "@knot/start";
import { start } from "./extension.js";
import { SECTION, startRows, TITLE } from "./startSection.js";

await start();
await sectionContract(SECTION).serve({ rows: ({ roots }) => startRows(roots) });
try {
  await (await startSurface.client()).register({ id: SECTION, title: TITLE });
} catch {
  // `@knot/start` is disabled or failed.
}
