// What `editorPart` (`src/parts.ts`) loads: CodeMirror and all that is built on it. Nothing the
// first screen shows may import these modules, or CodeMirror's view, other than through that part:
// `scripts/startup-size.ts` limits what loads at start.

export { EditorView } from "@codemirror/view";
export { CodeView } from "./CodeView";
export { coloured } from "./coloured";
export { completeHere, completionAnswered } from "./completion";
export { goToDiagnostic } from "./diagnostics";
export { EditView } from "./EditView";
export { hoverAnswered } from "./hover";
export { cursorAsk } from "./lineAuthor";
export { OutputText } from "./OutputText";
export { goToOccurrence } from "./occurrences";
export { PromptEditor } from "./PromptEditor";
export { atCursor, definitionAnswered, referencesAnswered } from "./references";
export { TableView } from "./TableView";
