// The "knot" module extension code sees under test, composed of its domains.
// The pure helpers are the real host's own.
import { errorCode, isGone } from "../../../../crates/knot-host/src/js/bootstrap/errors.js";
import { utf8Length } from "../../../../crates/knot-host/src/js/bootstrap/text.js";
import { uris } from "../../../../crates/knot-host/src/js/bootstrap/uris.js";
import { iconsApi, themesApi } from "./appearance.js";
import { buffersApi, diffApi, editorApi } from "./buffers.js";
import { chromeWorkbench, decorationsApi, menusApi } from "./chrome.js";
import { commandsApi, commandsWorkbench, keymapsApi, processesApi, terminalsApi } from "./commands.js";
import { completionContractApi, pasteContractApi } from "./contracts.js";
import { documentsApi, folderConfigApi, windowsApi, workspacesApi } from "./documents.js";
import { completionApi, filesApi } from "./files.js";
import { languagesApi } from "./languages.js";
import { settingsApi } from "./settings.js";
import { homeUri, type KnotApi } from "./state.js";
import { historyApi, recoveryApi, storageApi, storageWorkbench } from "./storage.js";
import { transientWorkbench } from "./transient.js";
import { viewsWorkbench, webApi } from "./views.js";

export const api: KnotApi = {
  completionContract: completionContractApi,
  pasteContract: pasteContractApi,
  documents: documentsApi,
  languages: languagesApi,
  settings: settingsApi,
  themes: themesApi,
  icons: iconsApi,
  windows: windowsApi,
  folderConfig: folderConfigApi,
  workspaces: workspacesApi,
  completion: completionApi,
  files: filesApi,
  terminals: terminalsApi,
  processes: processesApi,
  decorations: decorationsApi,
  menus: menusApi,
  web: webApi,
  buffers: buffersApi,
  storage: storageApi,
  history: historyApi,
  recovery: recoveryApi,
  commands: commandsApi,
  editor: editorApi,
  keymaps: keymapsApi,
  diff: diffApi,
  errorCode,
  isGone,
  uris,
  utf8Length,
  workbench: {
    ...viewsWorkbench,
    ...transientWorkbench,
    ...chromeWorkbench,
    ...commandsWorkbench,
    ...storageWorkbench,
  },
  platform: "macos",
  /** The fake home directory URI; tests set it with `setHomeUri`. */
  get homeUri(): string | null {
    return homeUri;
  },
};
