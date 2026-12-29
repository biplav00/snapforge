# Menu bar icon, shortcuts and notifications

Rust code has no comments, so the reasons behind the odd parts are here.

## Actions (`app/src/actions.rs`)

- The menu and the shortcuts both go through `actions::run`, so they always do the same thing.
- While the overlay is open, everything except Quit is ignored. A window would open behind it.
- A capture picked in the menu waits 200 ms, so the closing menu is not in the picture.
- Quit asks first if Preferences has unsaved changes.
- While recording, the menu shows the time, Pause and Stop recording instead of the capture rows, and the icon turns red. The Record shortcut then stops.

## Shortcuts (`app/src/hotkeys.rs`)

- They are registered again when the settings change, and one second after the Mac wakes, because macOS can drop them during sleep. The whole manager is replaced, since the event handler can be lost too.
- They are released while Preferences records a new one. Otherwise pressing a shortcut that is in use would run it.
- A shortcut that another app holds gives one notification, not one at every retry.
- Letters mean the key's place on a US keyboard, as in the Qt app.
- In the settings file `Cmd` means Ctrl on Windows. `Chord::hotkey` does the translation, because the library would read it as the Windows key.

## Menu bar icon (`app/src/menu_bar.rs`)

- macOS colors the icon itself, so it is a plain black shape. Windows does not, so there it sits on a dark tile that shows on any taskbar.

## Notifications (`app/src/notices.rs`)

- "Show notification" turns off the good news. Problems are always shown.
- macOS only allows them from an app bundle. Running the bare program shows none.
- A new capture replaces the previous capture's notification.
