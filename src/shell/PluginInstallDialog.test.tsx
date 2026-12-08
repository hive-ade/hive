import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { PluginReview } from "../protocol";
import { initialState, NO_PLUGINS, useHive } from "../store";
import { transport } from "../transport";
import { PluginInstallDialog, reviewSource } from "./PluginInstallDialog";

// 31.2i: the install dialog shows what the service checked, by name, and answers it.

const review: PluginReview = {
  review: 7,
  id: "docker",
  name: "Docker",
  version: "1.1.0",
  description: "Containers.",
  source: { kind: "git", url: "https://x.com/docker", ref: "v1.1.0", commit: "0123456789abcdef" },
  adds: "1 command, code",
  asks: ["Run docker", "Show notifications"],
  problems: [],
  update: null,
};

const showing = (shown: PluginReview) =>
  act(() =>
    useHive.setState({ modal: "plugin-install", plugins: { ...NO_PLUGINS, review: shown } }),
  );

let confirm: ReturnType<typeof spyOn>;
let cancel: ReturnType<typeof spyOn>;
beforeEach(() => {
  useHive.setState(initialState, true);
  confirm = spyOn(transport, "confirmPlugin").mockResolvedValue();
  cancel = spyOn(transport, "cancelPlugin").mockResolvedValue();
});
afterEach(() => {
  cleanup();
  confirm.mockRestore();
  cancel.mockRestore();
  useHive.setState(initialState, true);
});

test("where it comes from, in words", () => {
  expect(reviewSource(review)).toBe("https://x.com/docker at v1.1.0 (0123456789ab)");
  expect(reviewSource({ ...review, source: { kind: "folder", path: "/p" } })).toBe("/p");
  expect(reviewSource({ ...review, source: { kind: "dev", path: "/d" } })).toBe(
    "/d, loaded in place for development",
  );
});

test("a new plugin lists every permission; Install confirms it", () => {
  const { container } = render(<PluginInstallDialog />);
  expect(container.innerHTML).toBe("");
  showing(review);
  expect(screen.getByRole("heading", { name: "Install Docker?" })).toBeDefined();
  expect(screen.getByText("Run docker")).toBeDefined();
  expect(screen.getByText("Show notifications")).toBeDefined();
  expect(screen.getByText("Adds 1 command, code.")).toBeDefined();
  expect(screen.getByText(/Install grants these/)).toBeDefined();
  fireEvent.click(screen.getByRole("button", { name: "Install" }));
  expect(confirm).toHaveBeenCalledWith(7);
  expect(useHive.getState().modal).toBe("settings");
  expect(useHive.getState().settingsSection).toBe("Plugins");
  expect(useHive.getState().plugins.review).toBeNull();
});

test("an update shows what it asks more and no longer; Cancel drops it", () => {
  render(<PluginInstallDialog />);
  showing({
    ...review,
    update: { version: "1.0.0", asks: ["Run docker"], drops: ["Show notifications"] },
  });
  expect(screen.getByRole("heading", { name: "Update Docker?" })).toBeDefined();
  expect(screen.getByText("It now also asks to:")).toBeDefined();
  expect(screen.getByText("It no longer asks to:")).toBeDefined();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(cancel).toHaveBeenCalledWith(7);
  expect(confirm).not.toHaveBeenCalled();
  // Nothing new asked, nothing asked at all.
  showing({ ...review, update: { version: "", asks: [], drops: [] } });
  expect(screen.getByText("Nothing new is asked.")).toBeDefined();
  expect(screen.queryByText("It no longer asks to:")).toBeNull();
  showing({ ...review, asks: [] });
  expect(screen.getByText("It asks for no permission.")).toBeDefined();
  expect(screen.queryByText(/grants these/)).toBeNull();
});

test("a plugin with problems can only be closed", () => {
  render(<PluginInstallDialog />);
  showing({ ...review, problems: ["grammars/a.json: there is none"] });
  expect(screen.getByRole("alert").textContent).toContain("grammars/a.json: there is none");
  expect(screen.queryByRole("button", { name: "Install" })).toBeNull();
  fireEvent.submit(
    screen.getByRole("button", { name: "Close" }).closest("form") as HTMLFormElement,
  );
  expect(confirm).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(cancel).toHaveBeenCalledWith(7);
});
