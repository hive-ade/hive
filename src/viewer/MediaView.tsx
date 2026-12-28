import { useState } from "react";
import type { FileMedia, FileText } from "../protocol";
import { isSvg } from "../store";
import { hasText } from "./buffer";

/** The service's type of an HTML page (`hive_protocol::HTML_TYPE`, 24.4). */
const HTML = "text/html; charset=utf-8";
const SVG = "image/svg+xml";

/** An HTML page (24.4): shown as its text, with a Preview, not as media. */
export const isPage = (media: FileMedia | null | undefined) => media?.mime === HTML;

/**
 * What the file shows as in place of its text or its diff: an image or a PDF, but not a page nor
 * an SVG with a text (38.22), which have a preview button. Null: its text.
 */
export const asMedia = (file: FileText): FileMedia | null =>
  file.media && !isPage(file.media) && !(isSvg(file.path) && hasText(file)) ? file.media : null;

/**
 * An image or a PDF of a worktree (24.2, 24.3), from the URL the service's `media` gives: an
 * image (an SVG too, so its scripts never run) as an `<img>` fitted to the view, a PDF in a
 * plain iframe, drawn by the WebView's own viewer (it draws none in a sandboxed one, 24.1).
 */
export function MediaView({ media, path }: { media: FileMedia; path: string }) {
  if (media.mime === "application/pdf") {
    return <iframe className="media-view" title={path} src={media.url} />;
  }
  return (
    <div className="media-view hive-scroll">
      <img className={media.mime === SVG ? "svg-image" : undefined} alt={path} src={media.url} />
    </div>
  );
}

/** The longest text drawn: the service sends no longer one, but unsaved edits may be. */
export const SVG_LIMIT = 1024 * 1024;

/**
 * An SVG's text as an image's URL: `data:`, which the app's CSP admits in `img-src` (not `blob:`).
 * Its charset wins over the one the text declares, and a lone surrogate, which cannot be encoded,
 * is replaced.
 */
export const svgUrl = (text: string) =>
  `data:${SVG};charset=utf-8,${encodeURIComponent(new TextDecoder().decode(new TextEncoder().encode(text)))}`;

/**
 * An SVG's text as its image (38.22), only ever in an `<img>`, where no script of it runs and
 * nothing outside it loads. The engine says whether it is a valid one.
 */
export function SvgPreview({ text, path }: { text: string; path: string }) {
  const [invalid, setInvalid] = useState<string | null>(null);
  if (text.trim() === "") {
    return <div className="hint file-why">The file is empty: there is no image to show.</div>;
  }
  if (text.length > SVG_LIMIT) {
    return <div className="hint file-why">Too large to show as an image: over 1 MiB of text.</div>;
  }
  if (invalid === text) {
    return (
      <div className="hint file-why" role="alert">
        Not a valid SVG: there is no image to show.
      </div>
    );
  }
  return (
    <div className="media-view hive-scroll">
      <img className="svg-image" alt={path} src={svgUrl(text)} onError={() => setInvalid(text)} />
    </div>
  );
}

/**
 * An HTML page's Preview (24.4): the file on disk with its relative files, through the scheme,
 * in an iframe sandboxed without `allow-same-origin` (origin `null`): its scripts run but never
 * reach the app, and the scheme's CSP keeps them off the network (no `fetch`, even of the
 * worktree's files).
 */
export function PagePreview({ media, path }: { media: FileMedia; path: string }) {
  return (
    <iframe
      className="media-view page-frame"
      sandbox="allow-scripts"
      title={path}
      src={media.url}
    />
  );
}
