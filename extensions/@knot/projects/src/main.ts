import { sectionContract, welcome as welcomeSurface } from "@knot/welcome";
import { start } from "./extension.js";
import { reloadedRegistry } from "./state.js";
import { SECTION, TITLE, welcomeRows } from "./welcomeSection.js";

const state = await start();
await sectionContract(SECTION).serve({
  rows: async ({ roots, limit }) => welcomeRows(await reloadedRegistry(state), roots, limit),
});
try {
  await (await welcomeSurface.client()).register({ id: SECTION, title: TITLE });
} catch {
  // `@knot/welcome` is disabled or failed.
}
