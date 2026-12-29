import { afterEach, expect, test } from "bun:test";
import { cleanup, fireEvent, render } from "@testing-library/react";
import type { FileText } from "../protocol";
import {
  asMedia,
  isPage,
  MediaView,
  PagePreview,
  SVG_LIMIT,
  SvgPreview,
  svgUrl,
} from "./MediaView";

afterEach(cleanup);

const media = (mime: string) => ({
  mime,
  token: "t",
  version: "1-2",
  url: "hive-file://localhost/t/a?v=1-2",
});

test("an image shows as an img, an SVG too, so no script of it runs", () => {
  for (const mime of ["image/png", "image/svg+xml"]) {
    const { container, unmount } = render(<MediaView media={media(mime)} path="art/a" />);
    const img = container.querySelector(".media-view img");
    expect(img?.getAttribute("src")).toBe("hive-file://localhost/t/a?v=1-2");
    expect(img?.getAttribute("alt")).toBe("art/a");
    expect(container.querySelector("iframe")).toBeNull();
    unmount();
  }
});

test("a PDF shows in a plain iframe, which the WebView draws it in", () => {
  const { container } = render(<MediaView media={media("application/pdf")} path="doc.pdf" />);
  const frame = container.querySelector("iframe.media-view");
  expect(frame?.getAttribute("src")).toBe("hive-file://localhost/t/a?v=1-2");
  expect(frame?.getAttribute("title")).toBe("doc.pdf");
  expect(frame?.hasAttribute("sandbox")).toBe(false);
  expect(container.querySelector("img")).toBeNull();
});

test("an HTML page previews in an iframe sandboxed to scripts alone, from its scheme URL", () => {
  const page = media("text/html; charset=utf-8");
  const { container } = render(<PagePreview media={page} path="site/index.html" />);
  const frame = container.querySelector("iframe.media-view");
  expect(frame?.getAttribute("src")).toBe("hive-file://localhost/t/a?v=1-2");
  expect(frame?.getAttribute("title")).toBe("site/index.html");
  expect(frame?.getAttribute("sandbox")).toBe("allow-scripts");
});

test("only the service's HTML type is a page", () => {
  expect(isPage(media("text/html; charset=utf-8"))).toBe(true);
  for (const m of [media("text/html"), media("image/png"), null, undefined]) {
    expect(isPage(m)).toBe(false);
  }
});

// 38.22: an SVG's text as an image.
const SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"/>';

test("an SVG's text shows as an img alone, from a data: URL, on the background of an SVG", () => {
  const { container } = render(<SvgPreview text={SVG} path="art/a.svg" />);
  expect(container.querySelectorAll("*")).toHaveLength(2);
  const img = container.querySelector(".media-view > img.svg-image");
  expect(img?.getAttribute("src")).toBe(svgUrl(SVG));
  expect(img?.getAttribute("alt")).toBe("art/a.svg");
  // As the one served from the disk, and no other image.
  const disk = render(<MediaView media={media("image/svg+xml")} path="a" />).container;
  expect(disk.querySelector("img")?.className).toBe("svg-image");
  const png = render(<MediaView media={media("image/png")} path="a" />).container;
  expect(png.querySelector("img")?.className).toBe("");
});

test("the URL holds the whole text as UTF-8, a character that is none as its replacement", () => {
  // The byte order mark: WebKit would read the text in the encoding it declares, if any.
  const head = "data:image/svg+xml;charset=utf-8,%EF%BB%BF";
  const read = (text: string) => {
    const url = svgUrl(text);
    expect(url).toStartWith(head);
    expect(url).toMatch(/^[\x21-\x7e]+$/);
    expect(url).not.toContain("#");
    return decodeURIComponent(url.slice(head.length));
  };
  expect(read('<a b="#f00">é 😀 % &amp;\r\n</a>')).toBe('<a b="#f00">é 😀 % &amp;\r\n</a>');
  expect(read("a\ud800b")).toBe("a\ufffdb");
  // Its own mark is not repeated: a second one would be a character before the declaration.
  expect(read("\ufeff<a/>")).toBe("<a/>");
});

test("a text that is no SVG says so, until it changes", () => {
  const { container, rerender } = render(<SvgPreview text="<svg" path="a.svg" />);
  fireEvent.error(container.querySelector("img") as HTMLElement);
  expect(container.querySelector("img")).toBeNull();
  const said = container.querySelector(".hint.file-why");
  expect(said?.textContent).toBe("Not a valid SVG: there is no image to show.");
  expect(said?.getAttribute("role")).toBe("alert");
  rerender(<SvgPreview text={SVG} path="a.svg" />);
  expect(container.querySelector("img")?.getAttribute("src")).toBe(svgUrl(SVG));
  expect(container.querySelector(".file-why")).toBeNull();
});

test("an empty text and one over the limit are never drawn", () => {
  const said = (text: string) => {
    const { container, unmount } = render(<SvgPreview text={text} path="a.svg" />);
    const words = container.querySelector("img") ? null : container.textContent;
    unmount();
    return words;
  };
  for (const text of ["", " \n\t"]) {
    expect(said(text)).toBe("The file is empty: there is no image to show.");
  }
  expect(SVG_LIMIT).toBe(1024 * 1024);
  expect(said("x".repeat(SVG_LIMIT))).toBeNull();
  // Bytes of UTF-8, as the service counts them.
  expect(said("é".repeat(SVG_LIMIT / 2))).toBeNull();
  expect(said(`${"é".repeat(SVG_LIMIT / 2)}x`)).toBe(
    "Too large to show as an image: over 1 MiB of text.",
  );
  expect(said("x".repeat(SVG_LIMIT + 1))).toBe(
    "Too large to show as an image: over 1 MiB of text.",
  );
});

test("an image or a PDF is its media; a page, or an SVG with a text, its text", () => {
  const file = (path: string, mime: string | null, patch: Partial<FileText> = {}): FileText => ({
    worktree: "w",
    path,
    content: "text",
    base: null,
    version: "v",
    binary: false,
    too_large: false,
    error: null,
    media: mime === null ? null : media(mime),
    ...patch,
  });
  const svg = "image/svg+xml";
  for (const shown of [
    file("a.png", "image/png", { content: null, binary: true }),
    file("a.pdf", "application/pdf"),
    file("a.svg", svg, { content: null, too_large: true }),
    file("a.svg", svg, { content: null, binary: true }),
    // One by its bytes alone has no preview button: as before.
    file("logo", svg),
  ]) {
    expect(asMedia(shown)).toBe(shown.media as never);
  }
  for (const text of [
    file("a.svg", svg),
    file("a.svg", null),
    file("a.html", "text/html; charset=utf-8"),
    file("a.ts", null),
  ]) {
    expect(asMedia(text)).toBeNull();
  }
});
