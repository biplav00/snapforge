# History, Preferences and the log

Rust code has no comments, so the reasons behind the odd parts are here.

## Windows (`app/src/windows`)

- `snapforge --history` and `snapforge --preferences` open the windows until the menu bar icon exists.
- `Frame` is the shared window. It handles Tab and Cmd+W, and takes the keyboard when the focused control disappears, because GPUI would otherwise send keys nowhere.
- Cmd+W and the close button both ask `Content::may_close`, so unsaved settings are never lost silently.

## History

- Remove and Clear only change the list and its thumbnails, never the user's files. Clear needs a second click. The second click of a double click does not count.
- Load, copy, remove and clear run one after another, so an old load can't bring back a removed item. Closing the window lets the waiting jobs finish.
- Thumbnails are written after the screenshot is saved. For pictures under 10 seconds old, the window looks again every second.
- Card ids use the file path, so a refresh in the middle of a click can't act on another file.
- "Take a screenshot" closes the window and waits 150 ms, so it is not in the picture.
- Thumbnails are drawn 1 px larger and clipped, because GPUI leaves a dark line at the edge.
- The shortcut in the empty state is fixed text. Change it when the shortcut can be changed.

## Preferences

- Save reads the file again and writes only what was changed here, so other keys and newer values survive.
- Shortcuts are checked for clashes across all groups, because an "Anywhere" shortcut also works while drawing.
- Saved but without effect until their features exist: recording options, Show notification, Remember last region and the "Anywhere" shortcuts.

## Log (`app/src/logs.rs`)

- The file is `snapforge.log` in `~/Library/Logs/Snapforge` on macOS. At 10 MiB it becomes `snapforge.log.1`. The window shows the last 2,000 lines.
- A separate thread writes the file, so logging can't slow down drawing.
- Only Snapforge's own events are kept. Setting values, typed text and clipboard contents must not be logged.
- Crashes are not logged, because the text could hold something the user typed.
