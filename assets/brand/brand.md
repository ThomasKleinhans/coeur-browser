# Coeur brand

Two tabs cross and make a heart. The darker drop is where they overlap.

## Files

| File | Use |
| --- | --- |
| `coeur.ico` | Program, window, taskbar and shortcut. 16 to 256 px, transparent. |
| `coeur-mark.svg` | The mark in colour |
| `coeur-mark-mono.svg` | One colour, takes `currentColor` |
| `coeur-logo-on-light.svg`, `coeur-logo-on-dark.svg` | The mark with the name, as outlines |
| `settings-*.png` | The logo in Settings, made by `tools/render-logo.py` |

## Logo

- Keep half the width of a tab free on every side.
- Smallest size: 16 px for the mark, 20 px high for the logo with its name.
- Write Coeur, with a capital C and without the ligature.
- Do not recolour, turn or stretch it. On a strong colour, use the one-colour version.
- In the app: the Windows icon, and once in Settings, General, above the version and the licence. Not in the sidebar, the address bar or empty pages. No start-up animation.
- The mark is not an interface icon. The star keeps marking favourites.

## Colour

| Name | Value | Use |
| --- | --- | --- |
| Raspberry | `#E22D56` | Left tab. Large shapes only, too light for small text. |
| Pink | `#FF8DA5` | Right tab. Links on dark. |
| Wine | `#A0183F` | Overlap. Links and buttons on light. |
| Ink | `#1F1820` | Text and name on light |
| Paper | `#F4F3F5` | Background of brand pages |
| Name on dark | `#F6F1F3` | Name in the dark logo |

These belong to the logo and to pages about Coeur. Inside the browser the colour comes from the workspace, with the values in `src/controls/design.rs`. They do not change.

- Raspberry never means an error or a deletion. Errors stay `#FF9C8F` on dark and `#A3261A` on light.
- Text needs a contrast of 4.5 to 1, icons and marks 3 to 1.

## Type

- App: Segoe UI Variable, already in Windows. 30, 24, 17 and 15 px semi-bold for titles, 14 px for text and tabs, 13 px for notes.
- Name, website and README images: Bricolage Grotesque Bold (SIL Open Font License). Not shipped in the app.

## Icons

24 px grid, 1.7 px line, round ends and corners, no fill. A filled icon shows an active state. Icons take the text colour of the workspace, at 45% opacity when unavailable.
