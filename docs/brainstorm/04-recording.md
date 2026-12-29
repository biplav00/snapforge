# 04: Recording in the new app

## Goal

Someone wants to show a colleague a bug. They press the Record shortcut, drag over the part of the screen that matters, record, and stop without hunting for a button. The file has nothing of Snapforge in it.

## What the old app did

- Drag an area, then "Record Region", "Record Fullscreen" or "Cancel" under it.
- While recording: a thin red border around the area, and one red stop button in the menu bar. Pause was only in that button's right-click menu.
- Paused itself when the Mac slept.

## Approaches

**A. Menu bar only, as before.** Least to build. But Pause is hidden, and Windows often tucks tray icons away, so Stop can be hard to find.

**B. A small bar next to the area (recommended).** Time, Pause and Stop stay in view. It can be dragged away, and it is left out of the recording. The menu bar keeps the same actions.

**C. A countdown before recording.** Useful for some, but nobody asked for it. Left out.

## Needs

- A window that lets clicks through for the border, and windows that are left out of the recording. Both need a small native call: `ignoresMouseEvents` and `sharingType` on macOS, `WS_EX_TRANSPARENT` and `SetWindowDisplayAffinity` on Windows.
- Screen Recording permission (already asked for). Input Monitoring only for "Show clicks".
- ffmpeg. The encoder in `crates/encode` is ready on macOS. Windows still needs a frame source and click tracking.

## Impact on data

None. Same settings, history and save folder.

## Open question

Is B right, and does the mock `docs/design/04-recording.html` look right?
