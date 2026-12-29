# 02 Simple toolbar

**Goal:** a calm, simple bar in the Vercel style (their Geist design system). Today's bar shows 28 controls at once: 12 tools, 8 colours, 3 sizes, undo, redo, Copy, Save and Cancel.

## Layouts

| | Visible controls | Good | Bad |
|---|---|---|---|
| **A. Simple** (recommended) | 18 | Every tool is still one click. Colour and size share one button | Changing colour takes two clicks |
| **B. Compact** | 13 | Smallest | Six tools move into a "More tools" menu |
| **C. Everything visible** | 28 | No extra clicks | Same amount to look at as today |

## The same in every layout

- Geist black, white and grey, hairline borders, soft shadow and dark tooltips. One solid button: Save.
- The selected tool fills the whole height of the bar, with no gap around it. The bar and its buttons are 32 px high (28 px buttons in a 40 px bar today), dividers run top to bottom, and corners are 4 px.
- Geist font (OFL licence, shipped inside the app) for the few words on the bar.
- Lucide icons (ISC licence), drawn thinner to match. Guess: the licence of Vercel's own icons was not checked, so they are not used.
- Colours come from vercel.com/geist/colors, read on 29 December 2026.
- The bar follows the Theme setting. Today it is always dark.
- Shortcuts and actions don't change. The bar can still be dragged, and sits 8 px below the selection, or above when there is no room.
- The bar for recording gets the same look.

## Impact

Look only. No settings, saved files or permissions change. It is built with step 2 of the [GPUI migration](01-gpui-migration.md).

## Decided (29 December 2026)

Layout A, following the light or dark theme, 32 px high.

Mock: [docs/design/02-simple-toolbar.html](../design/02-simple-toolbar.html)
