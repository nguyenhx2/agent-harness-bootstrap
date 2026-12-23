# Interface icons

The icons in this folder are Heroicons v2.2.0 (24 px outline, stroke 1.5), MIT licence,
Copyright (c) Tailwind Labs, Inc. (https://github.com/tailwindlabs/heroicons/blob/master/LICENSE).
Each copy has `stroke="currentColor"` replaced by `#000000`: Slint tints them through `colorize`.
Each file keeps its Heroicons name. Most were copied from ccsk's `ui/icons/` (MIT, the same
Heroicons files); the ones marked "Heroicons" below were taken from
`https://cdn.jsdelivr.net/npm/heroicons@2.2.0/24/outline/<name>.svg`, and the ones marked "Heroicons
tag" from the official repository at its tag v2.2.0:
`https://raw.githubusercontent.com/tailwindlabs/heroicons/v2.2.0/optimized/24/outline/<name>.svg`.

The kinds of the harness graph (`Theme.kind-icon`) also use document-text (instruction),
command-line (command), cpu-chip (agent), puzzle-piece (skill), bolt (hook), cog-6-tooth (settings)
and question-mark-circle (a kind the app does not know) from this table.

Only the icons the app uses are here.

| File | Used for | From |
|---|---|---|
| share.svg | Navigation: Harness | ccsk |
| clipboard-document-check.svg | Navigation: Assess | Heroicons |
| squares-plus.svg | Navigation: Tools | Heroicons tag |
| list-bullet.svg | Navigation: Plan | Heroicons |
| map.svg | Navigation: Maps | Heroicons |
| bolt.svg | Navigation: Activity | ccsk |
| command-line.svg | Navigation: Operations | ccsk |
| puzzle-piece.svg | Navigation: Skills | ccsk |
| cog-6-tooth.svg | Navigation: Settings | ccsk |
| information-circle.svg | Navigation: About; InfoBar "info"; StatusPill neutral | ccsk |
| folder-open.svg | Open a folder | ccsk |
| arrow-path.svg | Refresh, rescan; StatusPill "attention" | ccsk |
| arrow-down-tray.svg | An update to download; install a skill | ccsk |
| x-mark.svg | Close (dialogs, InfoBar) | ccsk |
| trash.svg | Delete a step | Heroicons tag |
| document-duplicate.svg | Duplicate a step | Heroicons tag |
| arrow-uturn-right.svg | Redo | Heroicons tag |
| ellipsis-horizontal.svg | The menu of a step | Heroicons tag |
| check.svg | Done | ccsk |
| check-circle.svg | InfoBar "success"; StatusPill "success" | ccsk |
| x-circle.svg | StatusPill "critical" | ccsk |
| exclamation-triangle.svg | InfoBar and Toast "caution"; StatusPill "caution"; errors | ccsk |
| exclamation-circle.svg | InfoBar and Toast "critical" | Heroicons |
| chevron-down.svg | Drop-downs; a column sorted descending; Snooze | ccsk |
| chevron-up.svg | A column sorted ascending; Snooze open | ccsk |
| chevron-right.svg | Expand; next | ccsk |
| chevron-left.svg | Back; previous | ccsk |
| document-text.svg | Toast: Open the log | ccsk |
| clock.svg | Toast: Snooze for 1 hour | ccsk |
| no-symbol.svg | Toast: Never for this kind | ccsk |
| language.svg | Settings: language | ccsk |
| sun.svg | Settings: light theme | Heroicons |
| moon.svg | Settings: dark theme | Heroicons |
| magnifying-glass.svg | Search | ccsk |
| question-mark-circle.svg | Graph toolbar: Key | Heroicons |
| magnifying-glass-minus.svg | Graph toolbar: zoom out | Heroicons |
| magnifying-glass-plus.svg | Graph toolbar: zoom in | Heroicons |
| arrows-pointing-out.svg | Graph toolbar: fit | Heroicons |
| layout.svg | Graph toolbar: arrangement | ccsk |
| lines.svg | Graph toolbar: line style | ccsk |
| arrange.svg | Graph toolbar: arrange again | ccsk |
| chevron-double-down.svg | Graph toolbar: expand all | Heroicons |
| chevron-double-up.svg | Graph toolbar: collapse all | Heroicons |
| bars-3.svg | The menu of a narrow window | Heroicons |
| plus.svg | Open another folder | Heroicons |
| arrow-uturn-left.svg | Reopen the folder closed last | Heroicons |
| folder.svg | Show a folder; a folder of the harness list, a folded card | Heroicons |
| pencil-square.svg | Edit; a folder with something not saved | Heroicons |
| eye-slash.svg | Hide a type | Heroicons |
| clipboard-document.svg | Copy | Heroicons |
| eye.svg | Preview; graph toolbar: all lines | Heroicons |
| cpu-chip.svg | A vendor without an icon of its own | Heroicons |
| view-columns.svg | Navigation: Compare; a folder tab: compare with another | Heroicons |
| arrows-right-left.svg | Compare: swap A and B | Heroicons |
| scale.svg | Graph kind: rule | Heroicons tag |
| clipboard-document-list.svg | Graph kind: review checklist | Heroicons tag |
| shield-check.svg | Graph kind: gate | Heroicons tag |
| user.svg | Graph kind: human | Heroicons tag |
| code-bracket.svg | Graph kind: script | Heroicons tag |
| cube.svg | Graph kind: module | Heroicons tag |
| flag.svg | Graph kind: task | Heroicons tag |
| book-open.svg | Graph kind: doc | Heroicons tag |
| circle-stack.svg | Graph kind: state | Heroicons tag |

## Provider icons

These four show which company a model comes from (`ui/common/provider.slint`). They are from
[lobe-icons](https://github.com/lobehub/lobe-icons), package `@lobehub/icons-static-svg` 1.107.0, MIT
licence, Copyright (c) 2023 LobeHub, taken from
`https://cdn.jsdelivr.net/npm/@lobehub/icons-static-svg@1.107.0/icons/<name>.svg`. The paths are
unchanged; `currentColor`, the `em` sizes and the `<title>` were removed, so Slint can tint them.

| File | Provider | Name there |
|---|---|---|
| provider-claude.svg | Claude (Anthropic) | claude.svg |
| provider-openai.svg | OpenAI | openai.svg |
| provider-gemini.svg | Gemini (Google) | gemini.svg |
| provider-glm.svg | GLM (Z.AI) | zai.svg |

The licence covers the drawings, not the marks. The names and logos are trademarks of their owners;
the app shows them only to name the provider of a model, and no owner endorses or sponsors it. A
vendor that is not in this table gets the neutral chip, never a drawing that resembles its logo.
