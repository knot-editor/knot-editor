import { mock } from "node:test";
import * as host from "knot/testing";
import { TYPING_DELAY_MS } from "../src/options.js";
import { RESULTS_BAR } from "../src/resultsTab.js";

/** Lets released work reach the tab. */
export const settle = () => new Promise((resolve) => setImmediate(resolve));

/** Types each text into a field of the results tab's bar without a pause, then
 * pauses: the search runs to its end unless it is held. */
export async function typeInResults(field: string, ...texts: string[]) {
  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    for (const text of texts) {
      await host.typeInBar(RESULTS_BAR, field, text);
      mock.timers.tick(TYPING_DELAY_MS - 1);
    }
    mock.timers.tick(1);
  } finally {
    mock.timers.reset();
  }
  await settle();
}
