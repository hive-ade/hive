import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { followAway } from "./away";
import { connect } from "./connect";
import { followDock } from "./dock";
import {
  followAlertFor,
  followHunks,
  followMoved,
  followOpenFile,
  followOpenTable,
  followPanel,
  followTableEdits,
  followView,
} from "./follow";
import { followPerson, stopOnInput } from "./following";
import { loadParts } from "./parts";
import { followSessionFocus } from "./provenance";
import { followReturns } from "./resumeCard";
import { followUnsaved } from "./shell/CloseAppDialog";
import { setFocused, setSystemAppearance, setVisible } from "./store";
import { followTheme, showSavedLook } from "./theme";
import { transport } from "./transport";
import { followTray } from "./tray";
import { placeDialogs } from "./ui/dialogs";
import { isMac, watchColorScheme, watchFocus, watchVisible } from "./window";

// The update check answers on the channel `connect` gives, so it goes second.
void connect().then(() => void transport.checkUpdate());
followOpenFile(transport);
followHunks(transport);
followMoved(transport);
followOpenTable(transport);
followTableEdits(transport);
followPanel(transport);
watchFocus(setFocused);
watchVisible(setVisible);
followView(transport);
followAlertFor(transport);
// The resume card of an agent left for a while (36.12).
followReturns(transport);
// Follow a person on a shared Hive (29.15), until a click, a key or a scroll.
followPerson();
stopOnInput();
followDock();
export const stopAway = followAway();
followTray();
// Quitting and an update's restart ask about unsaved edits (33.18).
export const stopUnsaved = followUnsaved();
followSessionFocus();
watchColorScheme(setSystemAppearance);
placeDialogs(document.body);
// Before the first render: the last run's look (18.33, checked by `savedLook`; else the style
// sheet's Hive Dark), then the service's theme as it comes; and macOS' own scrollbars and cursor.
showSavedLook();
export const stopTheme = followTheme();
if (isMac()) document.documentElement.dataset.mac = "";

export const root = createRoot(document.getElementById("root") as HTMLElement);
root.render(
  <StrictMode>
    <App />
  </StrictMode>,
);
// The code the first screen does not show, once that screen is painted (38.26).
export const stopParts = loadParts();
