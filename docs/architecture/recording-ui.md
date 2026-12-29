# Recording in the app

How `app/src/recorder/` and the record mode of the overlay work, and why. The look is in [the approved mock](../design/04-recording.html); the video engine is in [recording-pipeline.md](recording-pipeline.md).

## Choosing what to record

- Record opens the same overlay as a screenshot (`Area::Record`), with a different bar and no drawing. So selecting, resizing and moving the bar work the same in both.
- The overlay stays open until the video has started. If it can't start, the reason is shown there and "Try again" keeps the chosen area. Esc still closes it while the video is starting, so a start that gets stuck can't lock the screen. A recording that begins after that is thrown away.
- The overlay windows are taken out of screen captures just before the start. Otherwise the first frames would show the dimmed screen.

## The bar and the line

- They are two windows of their own, not one. The line lets clicks through to the app below it, and the bar must take them.
- Both are kept out of the video by the system: `sharingType = none` on macOS, `WDA_EXCLUDEFROMCAPTURE` on Windows. Checked with ScreenCaptureKit on macOS 27.2: a window with this setting is missing from the capture. macOS doesn't promise this for the future, so check again on a new version. If it stops working, exclude the windows by id in the capture filter.
- They never take the keyboard focus, so the app being recorded keeps it.
- For the whole screen there is no line, and the bar sits above the Dock or taskbar.
- GPUI has no settings for these things. They are set on the system's own window after GPUI made it, outside GPUI's update, because the system may call back into GPUI at once (`platform::float_outside_app_update`).

## While recording

- `Recorder` is the only place that knows the state. The bar, the line, the menu and the menu bar icon only watch it.
- The time shown leaves out pauses, as the video does. It is checked four times a second and redrawn only when the second changes.
- The same check notices when the engine stopped by itself. That goes through the normal stop, so what was recorded is kept.
- Recording pauses when the computer goes to sleep and goes on after it wakes, but only if sleep paused it.
- Record in the menu and its shortcut stop a running recording. Quit stops it, waits for the file, then quits.

## Saving

- Stopping can take many seconds, so it runs in the background. A new recording can't start until it is done.
- The file is looked at before saying "Recording saved": it must exist, not be empty and be a complete MP4. If the engine reported an error but the file is playable, the message says the part so far was kept.
- With "copy automatically" on, the file itself is copied, with its path as text on macOS.
