import { LanguageDescription } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { highlightCode } from "@lezer/highlight";
import { CheckIcon, CopyIcon } from "@phosphor-icons/react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import type { Element, ElementContent, Root } from "hast";
import { memo, type ReactNode, useEffect, useRef, useState } from "react";
import ReactMarkdown, { type Components, type Options } from "react-markdown";
import rehypeRaw from "rehype-raw";
import rehypeSanitize, { type Options as Schema } from "rehype-sanitize";
import remarkGfm from "remark-gfm";
import { showNotice } from "../store";
import { codeHighlighter } from "../viewer/languages";
import { ICON } from "./icons";
import { Scroller } from "./Scroller";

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

/**
 * A fenced block's code coloured by the editor's own parsers (`tok-*` classes, coloured by the
 * theme's tokens in styles.css); plain until its language loads, and plain for an unknown one
 * or one whose parser fails to load.
 */
function Code({ lang, text }: { lang: string; text: string }) {
  const [nodes, setNodes] = useState<ReactNode[] | null>(null);
  useEffect(() => {
    let live = true;
    void LanguageDescription.matchLanguageName(languages, lang, true)
      ?.load()
      .then(({ language }) => {
        const out: ReactNode[] = [];
        highlightCode(
          text,
          language.parser.parse(text),
          codeHighlighter,
          (part, cls) =>
            out.push(
              cls ? (
                <span key={out.length} className={cls}>
                  {part}
                </span>
              ) : (
                part
              ),
            ),
          () => out.push("\n"),
        );
        if (live) setNodes(out);
      })
      // A parser that fails to load leaves the block plain: the code still reads.
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [lang, text]);
  return <code className={`language-${lang}`}>{nodes ?? text}</code>;
}

/**
 * What survives of the HTML in a text (D20.2): the elements Markdown itself renders, and of raw
 * HTML only `a`, `img` / `picture` (never loaded: the alt stands in), `sup`, `sub`, `br`,
 * `details` / `summary`. Any other tag (`relative-time`, `iframe`…) keeps only its text, a
 * `script` or `style` not even that. No attribute but `href` and `alt`, and the classes, task
 * checkboxes and cell alignment Markdown sets itself: no `style`, no event handler, no `src`.
 */
const SCHEMA: Schema = {
  tagNames: [
    ...["p", "h1", "h2", "h3", "h4", "h5", "h6", "ul", "ol", "li", "blockquote", "pre", "code"],
    ...["em", "strong", "del", "hr", "table", "thead", "tbody", "tr", "th", "td", "input"],
    ...["a", "img", "picture", "sup", "sub", "br", "details", "summary"],
  ],
  attributes: {
    a: ["href"],
    img: ["alt"],
    code: [["className", /^language-./]],
    ul: [["className", "contains-task-list"]],
    ol: [["className", "contains-task-list"]],
    li: [["className", "task-list-item"]],
    input: [["type", "checkbox"], ["disabled", true], "checked"],
    // Only the values GFM sets: `align` becomes the cell's `text-align`.
    th: [["align", "left", "center", "right"]],
    td: [["align", "left", "center", "right"]],
  },
  required: { input: { type: "checkbox", disabled: true } },
  protocols: { href: ["http", "https", "mailto"] },
  strip: ["script", "style"],
};

/**
 * The text a reader sees of a node: its text, and an image's alt (the image never loads).
 * A loop, not recursion: hostile text can nest raw tables hundreds deep (a stack overflow).
 */
function shown(node: ElementContent): string {
  let text = "";
  const stack = [node];
  for (let next = stack.pop(); next; next = stack.pop()) {
    if (next.type === "text") text += next.value;
    else if (next.type === "element" && next.tagName === "img")
      text += String(next.properties.alt ?? "");
    else if (next.type === "element")
      for (const child of [...next.children].reverse()) stack.push(child);
  }
  return text;
}

/** A link left with nothing to read (an avatar with an empty alt) is dropped (D20.2). */
function pruneEmptyLinks(tree: Root) {
  const stack: (Root | Element)[] = [tree];
  for (let node = stack.pop(); node; node = stack.pop()) {
    node.children = node.children.filter(
      (child) => !(child.type === "element" && child.tagName === "a" && !shown(child).trim()),
    ) as typeof node.children;
    for (const child of node.children) if (child.type === "element") stack.push(child);
  }
}

/**
 * Names each task's checkbox after the words beside it, not those of the lists under it (38.16):
 * unnamed, a screen reader says only "checkbox". Runs after sanitising, so no such attribute
 * written in the text survives to be read.
 */
function nameTasks(tree: Root) {
  const stack: { node: Root | Element; task: string }[] = [{ node: tree, task: "" }];
  for (let next = stack.pop(); next; next = stack.pop()) {
    const { node } = next;
    const item = node.type === "element" && node.tagName === "li";
    const own = (child: ElementContent) =>
      !(child.type === "element" && (child.tagName === "ul" || child.tagName === "ol"));
    const task = item ? shown({ ...node, children: node.children.filter(own) }).trim() : next.task;
    for (const child of node.children) {
      if (child.type !== "element") continue;
      if (child.tagName === "input") child.properties.ariaLabel = task || "Task";
      stack.push({ node: child, task });
    }
  }
}

/**
 * Marks each top-level block of a whole file with its first source line (`data-line`, 21.3), so
 * the rendered view and the text can show the same place, and its last one (`data-line-end`), so
 * the block can be edited as its source (25.4). Runs after sanitising, so the schema does not
 * strip them and no such attribute written in the file survives to be read.
 */
export function markLines(tree: Root) {
  for (const child of tree.children)
    if (child.type === "element" && child.position) {
      child.properties.dataLine = child.position.start.line;
      child.properties.dataLineEnd = child.position.end.line;
    }
}

/** A document's block lines (21.3, 25.4), which go on its box, the top-level block. */
type Lines = { "data-line"?: number; "data-line-end"?: number };
const linesOf = (props: object) => {
  const { "data-line": line, "data-line-end": end } = props as Lines;
  return { "data-line": line, "data-line-end": end };
};

const PLUGINS = [remarkGfm];
const REHYPE: Options["rehypePlugins"] = [
  rehypeRaw,
  [rehypeSanitize, SCHEMA],
  () => pruneEmptyLinks,
  () => nameTasks,
];
const DOC_REHYPE: Options["rehypePlugins"] = [...REHYPE, () => markLines];
/** How long a code block's copy button shows its check once copied. */
export const COPIED_MS = 1500;

/**
 * A document's code block (23.8) in a box with a copy button at its top right (shown on hover and
 * on focus): it copies `text`, the block's own text without its last newline, as the worktree
 * menu's "Copy path" does; a refused clipboard says so in the status bar.
 */
function CodeBlock({ text, lines, children }: { text: string; lines: Lines; children: ReactNode }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = () =>
    navigator.clipboard
      .writeText(text)
      .then(() => {
        setCopied(true);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => setCopied(false), COPIED_MS);
      })
      .catch((error) => showNotice("error", "Cannot copy the code", String(error)));
  return (
    <div className="md-code" {...lines}>
      <pre>{children}</pre>
      <button
        type="button"
        className="ghost md-code-copy"
        aria-label="Copy code"
        title={copied ? "Copied" : "Copy code"}
        data-copied={copied || undefined}
        onClick={copy}
      >
        {copied ? <CheckIcon {...ICON} /> : <CopyIcon {...ICON} />}
      </button>
    </div>
  );
}

const DOC_COMPONENTS: Components = {
  pre: ({ node, children, ...props }) => (
    <CodeBlock text={(node ? shown(node) : "").replace(/\n$/, "")} lines={linesOf(props)}>
      {children}
    </CodeBlock>
  ),
  // A block's text ends with its newline, which would show as an empty last line.
  code: ({ className, children }) => {
    const lang = /language-(\S+)/.exec(className ?? "")?.[1];
    const text = typeof children === "string" ? children.replace(/\n$/, "") : children;
    return lang && typeof text === "string" ? (
      <Code lang={lang} text={text} />
    ) : (
      <code className={className}>{text}</code>
    );
  },
};
/**
 * A link that opens outside the app (`openLink`): `markdown`, also an `http` or `mailto` one; a
 * plugin's (31.2h), `https` only, as any link the app opens. A refused link ("") is its text.
 */
const link =
  (markdown: boolean): Components["a"] =>
  ({ href, children }) =>
    href ? (
      <a
        href={href}
        title={href}
        onClick={(event) => {
          event.preventDefault();
          void openLink(href, { markdown });
        }}
        // A middle-click (auxclick, not click) would open a popup webview on Windows.
        onAuxClick={(event) => {
          event.preventDefault();
          if (event.button === 1) void openLink(href, { markdown });
        }}
      >
        {children}
      </a>
    ) : (
      <span>{children}</span>
    );

const COMPONENTS: Components = {
  a: link(true),
  // Never load an image (untrusted text, no network): its alt text stands in.
  img: ({ alt }) => (alt ? <span className="md-img">{alt}</span> : null),
  // A table is never wider than the message (13.1): its cells wrap long words, and one that
  // still cannot fit scrolls sideways inside its box (20.1).
  table: ({ children, ...props }) => (
    <Scroller className="md-table" label="Table" {...linesOf(props)}>
      <table>{children}</table>
    </Scroller>
  ),
  td: ({ node, ...props }) => <td {...props} className={oneWord(node)} />,
  th: ({ node, ...props }) => <th {...props} className={oneWord(node)} />,
};

/** A cell of one word (a date, a state, a path) never breaks: `-` and `/` would (20.1). */
function oneWord(node: Element | undefined): string | undefined {
  const text = node ? shown(node).trim() : "";
  return text && !/\s/.test(text) ? "md-word" : undefined;
}

/**
 * Markdown text (8.6, spike Q5), such as a pull request's: GFM (tables, strikethrough, task
 * lists), raw HTML only through the `SCHEMA` allowlist (D20.2), links filtered by `safeUrl`. Memoized on the text, so an unchanged one is not parsed again.
 */
export const Markdown = memo(function Markdown({
  text,
  document = false,
  plugin = false,
}: {
  text: string;
  /** A whole file in its tab (14.6): the document style, with coloured code blocks. */
  document?: boolean;
  /**
   * A plugin's (31.2h): no raw HTML at all, and only `https` links, opened as the app opens any
   * (`open_url`, `https` only in the app).
   */
  plugin?: boolean;
}) {
  if (plugin)
    return (
      <div className="markdown">
        <ReactMarkdown
          remarkPlugins={PLUGINS}
          rehypePlugins={PLUGIN_REHYPE}
          urlTransform={pluginUrl}
          skipHtml
          components={PLUGIN_COMPONENTS}
        >
          {text}
        </ReactMarkdown>
      </div>
    );
  return (
    <div className={document ? "markdown markdown-doc" : "markdown"}>
      <ReactMarkdown
        remarkPlugins={PLUGINS}
        rehypePlugins={document ? DOC_REHYPE : REHYPE}
        urlTransform={safeUrl}
        components={document ? { ...COMPONENTS, ...DOC_COMPONENTS } : COMPONENTS}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
});

/** A plugin's Markdown (31.2h): sanitised as any, but with no raw HTML to read at all. */
const PLUGIN_REHYPE: Options["rehypePlugins"] = [
  [rehypeSanitize, SCHEMA],
  () => pruneEmptyLinks,
  () => nameTasks,
];
const PLUGIN_COMPONENTS: Components = { ...COMPONENTS, a: link(false) };
