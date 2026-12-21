#!/usr/bin/env python3
"""Hive Dark / Hive Light: direction A's theme pair (neutral tonality, the values of dir/a-tinta) -> theme.json"""
import json
FONTS = {"--font-sans": '"Atkinson Hyperlegible Next", system-ui, sans-serif', "--font-mono": '"Atkinson Hyperlegible Mono", monospace'}
SHAPE = {"--radius-sm": "4px", "--radius": "6px", "--radius-md": "8px", "--radius-lg": "8px", "--focus-w": "2px"}
dark = {
 "--bg": "#191817", "--panel": "#201f1d", "--bar": "#282826", "--hover": "#272725", "--selected": "#302f2e", "--selected-hover": "#393836",
 "--border": "#383736", "--border-subtle": "#282826", "--tree-line": "#42413f",
 "--focus": "#eeebe3", "--accent": "#eeebe3", "--accent-hover": "#f9f7f0", "--accent-disabled": "#393836", "--on-accent": "#191817", "--on-accent-border": "#19181759",
 "--amber": "#f4b93c", "--amber-hover": "#f8c95f", "--amber-ink": "#1a1606", "--amber-edge": "#f4b93c",
 "--text": "#eeebe3", "--text-2": "#cac7bf", "--text-3": "#a7a49d", "--text-4": "#72716e",
 "--close-hover": "#c42b1c", "--on-close-hover": "#ffffff", "--danger-hover": "#ff9d96",
 "--warning-surface": "#e079371a", "--warning-border": "#e0793752", "--match": "#67bff04d",
 "--backdrop": "#0d0d0c99", "--shadow": "#00000080", "--shadow-picker": "#00000073", "--shadow-toast": "#00000059",
 "--active-line": "#ffffff0a", "--editor-selection": "#3a3835",
 "--state-permission": "#f4b93c", "--state-error": "#ff8598", "--state-you": "#e07937", "--state-working": "#75caf2", "--state-subagents": "#bd81e1", "--state-idle": "#98df9a", "--state-ended": "#8d8c8a",
 "--presence-0": "#f09da3", "--presence-1": "#f2a98c", "--presence-2": "#dcce9a", "--presence-3": "#8bd28d", "--presence-4": "#61d5c0", "--presence-5": "#67bff0", "--presence-6": "#c3a5f9", "--presence-7": "#eea6d8", "--presence-ink": "#191817",
 "--git-added": "#8bd28d", "--git-modified": "#75caf2", "--git-deleted": "#ff8598", "--git-renamed": "#bd81e1",
 "--diff-added": "#8bd28d", "--diff-modified": "#75caf2", "--diff-removed": "#ff8f9f", "--diff-renamed": "#c9a0ee",
 "--diff-added-line": "#8bd28d1f", "--diff-added-text": "#8bd28d40", "--diff-removed-line": "#fb788d1f", "--diff-removed-text": "#fb788d40", "--diff-hunk": "#75caf214", "--diff-hunk-text": "#75caf2",
 "--syn-plain": "#e0ded8", "--syn-keyword": "#c3a5f9", "--syn-name": "#f09da3", "--syn-function": "#67bff0", "--syn-constant": "#dcce9a", "--syn-type": "#61d5c0", "--syn-operator": "#90cacd", "--syn-string": "#8bd28d", "--syn-comment": "#969592", "--syn-invalid": "#ff8d85",
}
dark_term = {
 "background": "#191817", "foreground": "#eeebe3", "cursor": "#eeebe3", "cursorAccent": "#191817", "selectionBackground": "#3d3c39",
 "black": "#282826", "red": "#ff7e76", "green": "#86d489", "yellow": "#e3d18c", "blue": "#6bbaf0", "magenta": "#c6a0f2", "cyan": "#69d3c6", "white": "#cac7bf",
 "brightBlack": "#969592", "brightRed": "#ff9d96", "brightGreen": "#9ceb9f", "brightYellow": "#f7e59f", "brightBlue": "#91d0fc", "brightMagenta": "#dabaff", "brightCyan": "#8ce8dc", "brightWhite": "#f9f7f0",
 "matchBackground": "#234155", "activeMatchBackground": "#356584", "activeMatchBorder": "#67bff0", "matchOverviewRuler": "#67bff0", "activeMatchColorOverviewRuler": "#91d0fc",
 "scrollbarSliderBackground": "#302f2e", "scrollbarSliderHoverBackground": "#393836", "scrollbarSliderActiveBackground": "#393836",
}
light = {
 "--bg": "#f8f6f1", "--panel": "#f1efe9", "--bar": "#e8e6e0", "--hover": "#e9e7e1", "--selected": "#dfdcd6", "--selected-hover": "#d5d3cc",
 "--border": "#cdcbc4", "--border-subtle": "#e2e0da", "--tree-line": "#c0beb7",
 "--focus": "#23221f", "--accent": "#23221f", "--accent-hover": "#373532", "--accent-disabled": "#d5d3cc", "--on-accent": "#fefdf9", "--on-accent-border": "#fefdf959",
 "--amber": "#f4b93c", "--amber-hover": "#f8c95f", "--amber-ink": "#1a1606", "--amber-edge": "#9c5e00",
 "--text": "#23221f", "--text-2": "#494744", "--text-3": "#5c5b57", "--text-4": "#81807d",
 "--close-hover": "#c42b1c", "--on-close-hover": "#ffffff", "--danger-hover": "#a21a1b",
 "--warning-surface": "#bd52001a", "--warning-border": "#bd520066", "--match": "#0068a733",
 "--backdrop": "#1d1f2452", "--shadow": "#23221f40", "--shadow-picker": "#23221f38", "--shadow-toast": "#23221f2e",
 "--active-line": "#23221f0a", "--editor-selection": "#dcdad7",
 "--state-permission": "#844c00", "--state-error": "#a30038", "--state-you": "#bd5200", "--state-working": "#0573aa", "--state-subagents": "#6e228b", "--state-idle": "#2d8949", "--state-ended": "#767472",
 "--presence-0": "#a12a44", "--presence-1": "#a14a16", "--presence-2": "#6b5a10", "--presence-3": "#137738", "--presence-4": "#00655c", "--presence-5": "#005c9b", "--presence-6": "#683297", "--presence-7": "#8a2c7c", "--presence-ink": "#fefdf9",
 "--git-added": "#137738", "--git-modified": "#0573aa", "--git-deleted": "#a30038", "--git-renamed": "#6e228b",
 "--diff-added": "#09672e", "--diff-modified": "#005c9b", "--diff-removed": "#a1063c", "--diff-renamed": "#6e228b",
 "--diff-added-line": "#1377381f", "--diff-added-text": "#13773840", "--diff-removed-line": "#ae04401a", "--diff-removed-text": "#ae044038", "--diff-hunk": "#0068a714", "--diff-hunk-text": "#005c9b",
 "--syn-plain": "#2a2926", "--syn-keyword": "#683297", "--syn-name": "#891f34", "--syn-function": "#005c9b", "--syn-constant": "#6b5a10", "--syn-type": "#00655c", "--syn-operator": "#3c5a52", "--syn-string": "#09672e", "--syn-comment": "#646360", "--syn-invalid": "#b7191c",
}
light_term = {
 "background": "#f8f6f1", "foreground": "#23221f", "cursor": "#23221f", "cursorAccent": "#f8f6f1", "selectionBackground": "#dcdad7",
 "black": "#23221f", "red": "#a21a1b", "green": "#09672e", "yellow": "#6b5a10", "blue": "#005c9b", "magenta": "#683297", "cyan": "#00655c", "white": "#5c5b57",
 "brightBlack": "#646360", "brightRed": "#b7191c", "brightGreen": "#137738", "brightYellow": "#7a6400", "brightBlue": "#0068a7", "brightMagenta": "#733ea4", "brightCyan": "#007565", "brightWhite": "#23221f",
 "matchBackground": "#cfe3f0", "activeMatchBackground": "#9cc9e6", "activeMatchBorder": "#0068a7", "matchOverviewRuler": "#0068a7", "activeMatchColorOverviewRuler": "#005c9b",
 "scrollbarSliderBackground": "#23221f33", "scrollbarSliderHoverBackground": "#23221f55", "scrollbarSliderActiveBackground": "#23221f55",
}
json.dump({"name": "Hive Dark / Hive Light", "dark": {"vars": {**dark, **FONTS, **SHAPE}, "terminal": dark_term}, "light": {"vars": {**light, **FONTS, **SHAPE}, "terminal": light_term}}, open(__file__.replace("gen_theme.py", "theme.json"), "w"), indent=1)
print("theme.json written")
