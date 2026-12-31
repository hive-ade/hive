import { expect, spyOn, test } from "bun:test";
import { act } from "@testing-library/react";
import { version } from "../package.json";
import { detachAfterAll } from "../test/transport";
import { initialState, useHive } from "./store";
import { LOOK_STORAGE, lookOf } from "./theme";
import { ONE_LIGHT } from "./transport/mockThemes";

// The app connects the shared mock transport to the store: its last answers (the pull requests
// its sidebar asks for once connected) would land in the next file's tests, after the reset.
detachAfterAll();

test("mounts the app into #root", async () => {
  document.body.innerHTML = '<div id="root"></div>';
  // The last run's look, light: the page starts light before the service answers (18.33).
  localStorage.setItem(LOOK_STORAGE, JSON.stringify(lookOf(ONE_LIGHT, false)));
  const media = spyOn(window, "matchMedia");
  const { root, stopAway, stopParts, stopTheme, stopUnsaved } = await act(() => import("./main"));
  expect(media).toHaveBeenCalledWith("(prefers-color-scheme: dark)");
  media.mockRestore();
  expect(document.documentElement.dataset.appearance).toBe("light");
  expect(document.getElementById("theme")?.textContent).toContain("--bg:#f0f0ee;");
  // Off macOS the custom scrollbars and pointer stay (18.36).
  expect(document.documentElement.dataset.mac).toBeUndefined();
  expect(document.querySelector("#root header")?.textContent).toBe("Hive");
  // Outside Tauri the mock transport connects.
  await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
  const footer = document.querySelector("#root footer")?.textContent;
  expect(footer).toStartWith("WSL: UbuntuconnectedSession 42% · resets ");
  expect(footer).toEndWith(`v${version}`);
  // The service's theme replaced the launch's: the mock's settings show One Dark.
  expect(document.documentElement.dataset.appearance).toBe("dark");
  // Unmounted, so this app does not keep reacting to the store in later tests.
  stopTheme();
  stopAway();
  stopParts();
  // Nor tell the app side of later tests' edit buffers, partly built ones among them.
  stopUnsaved();
  document.getElementById("theme")?.remove();
  act(() => root.unmount());
  document.body.innerHTML = "";
  useHive.setState(initialState, true);
});
