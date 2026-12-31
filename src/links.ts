import { invoke, isTauri } from "@tauri-apps/api/core";
import { showNotice } from "./store";

// The links Hive opens, wherever they are: in Markdown, a terminal, a menu.

/**
 * Only these links open (8.6): anything else (`javascript:`, `file:`, relative) is plain text.
 * A `mailto:` keeps its address only: no prefilled body or `attach=` for the mail app.
 */
export function safeUrl(url: string): string {
  const trimmed = url.trim();
  if (/^mailto:/i.test(trimmed)) return trimmed.split("?")[0] as string;
  return /^https?:/i.test(trimmed) ? trimmed : "";
}

/**
 * A plugin's links (31.2h): only an `https` one opens (the service refused every other scheme
 * already); anything else is its text.
 */
export function pluginUrl(url: string): string {
  const trimmed = url.trim();
  return /^https:\/\//i.test(trimmed) ? trimmed : "";
}

/**
 * A link opens outside the app, in the default browser or mail app; the webview never navigates.
 * The app opens only an `https://` URL (26.19), or also an `http://` or `mailto:` one when it is
 * a link in Markdown or a terminal (`markdown`, 8.6). Outside Tauri (browser, mock transport)
 * nothing opens and the status bar says so.
 */
export async function openLink(
  url: string,
  { markdown = false, tauri = isTauri() }: { markdown?: boolean; tauri?: boolean } = {},
): Promise<void> {
  if (!tauri) return showNotice("error", "Only the Hive app opens links", url);
  try {
    await invoke("open_url", { url, markdown });
  } catch (error) {
    showNotice("error", String(error));
  }
}
