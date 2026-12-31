import { LanguageDescription } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { highlightCode } from "@lezer/highlight";
import { codeHighlighter } from "./languages";

/** A code's pieces in order, each with its token's classes ("" for plain text). */
export type Coloured = { text: string; cls: string }[];

/**
 * `text` coloured as the editor colours the language named `lang` (a fenced block's); null for an
 * unknown one, or one whose parser fails to load: the code still reads.
 */
export async function coloured(lang: string, text: string): Promise<Coloured | null> {
  try {
    const found = await LanguageDescription.matchLanguageName(languages, lang, true)?.load();
    if (!found) return null;
    const out: Coloured = [];
    highlightCode(
      text,
      found.language.parser.parse(text),
      codeHighlighter,
      (text, cls) => out.push({ text, cls }),
      () => out.push({ text: "\n", cls: "" }),
    );
    return out;
  } catch {
    return null;
  }
}
