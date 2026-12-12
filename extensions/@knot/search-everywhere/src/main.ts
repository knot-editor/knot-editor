import { start } from "./extension.js";
import { SECTION, welcomeRows, TITLE } from "./welcomeSection.js";

await start();
try {
  const { sectionContract, welcome } = await import("@knot/welcome");
  await sectionContract(SECTION).serve({ rows: ({ roots, limit }) => welcomeRows(roots, limit) });
  await (await welcome.client()).register({ id: SECTION, title: TITLE });
} catch {
  // `@knot/welcome` is not installed, disabled, or failed.
}
