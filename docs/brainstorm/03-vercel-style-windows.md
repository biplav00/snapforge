# 03 Vercel style for the other screens

**Goal:** History, Preferences and the messages on the overlay look like the new [toolbar](02-simple-toolbar.md). Content, settings and wording stay as approved in the [first mock](../design/01-gpui-migration.html).

## Rules, the same as the bar

- Controls are 32 px high, corners are 4 px, borders are hairlines.
- A selected tab or choice fills its whole cell. Choices sit in one joined block.
- One solid button for each window, filling its corner: Save settings, or the main action of a message.
- Geist font in our own windows. This replaces the earlier choice of the system font.
- Blue only for keyboard focus and switches that are on. Red, amber and green only for status.

## Not changed

- The menu bar menu and notifications. macOS and Windows draw them, so they can't take this style without being rebuilt as our own windows.
- Annotations, including the Measure label and the text box, because they are saved in the picture.

## Impact

Look only. Built with steps 3 to 5 of the [GPUI migration](01-gpui-migration.md).

Approved on 29 December 2026.

Mock: [docs/design/03-vercel-style-windows.html](../design/03-vercel-style-windows.html)
