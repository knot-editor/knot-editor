import { projects } from "./contract.js";
import { start } from "./extension.js";
import { ownersOf } from "./registry.js";
import { reloadedRegistry } from "./state.js";
import { SECTION, TITLE, welcomeRows } from "./welcomeSection.js";

const state = await start();
await projects.serve({
  owners: async (uris) => ownersOf(await reloadedRegistry(state), uris),
});
try {
  const { sectionContract, welcome } = await import("@knot/welcome");
  await sectionContract(SECTION).serve({
    rows: async ({ roots, limit }) => welcomeRows(await reloadedRegistry(state), roots, limit),
  });
  await (await welcome.client()).register({ id: SECTION, title: TITLE });
} catch {
  // `@knot/welcome` is not installed, disabled, or failed.
}
