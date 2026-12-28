// Theme and icon pack selection for the bundled color themes.
import { commands } from "knot";
import { restore as restorePack, select as selectPack } from "./icon-pack.js";
import { restore, select } from "./selection.js";

export async function start() {
  let selection = await restore();
  await commands.register("themes.select", async () => {
    selection = await select(selection);
  }, { title: "Select Theme…", keywords: ["color scheme", "dark mode"], description: "Choose the color theme." });
  let pack = await restorePack();
  await commands.register("themes.selectIconPack", async () => {
    pack = await selectPack(pack);
  }, { title: "Select Icon Pack…", description: "Choose the icon pack." });
}
