# Overlay and drawing

Rust code has no comments, so the reasons behind the odd parts are here.

## Overlay window (`app/src/platform/macos.rs`)

- GPUI's popup has a hidden title bar, which gives it rounded corners and lets macOS push it below the menu bar. We make it borderless at level 1000, the level the Qt app used. Changing the style can drop keyboard focus, so we give it back to the view.
- `cover_display_outside_app_update` must run outside `cx.update`. Changing the window frame calls back into GPUI, which panics if it is already borrowed.
- The window layer is set to sRGB because captures are sRGB. GPUI leaves it unset, so colours could shift when the screen freezes.
- GPUI lists mirrored displays and the capture crate does not. They are filtered out so both use the same display order.
- GPUI sets the cursor only for the window with the keyboard. Moving onto another display activates that window.
- `inactive_frame_interval: None` stops GPUI from limiting windows without the keyboard to 30 fps.
- Capture fullscreen opens the same overlay with the whole display under the pointer selected, so it can be drawn on before saving. The Qt app did the same.

## Bar and text box (`app/src/overlay`)

- Enter is handled in `screen.rs` and stopped there. Otherwise the gpui-kit text box also adds a line break.
- Clicks on the bar prevent the default focus change, so open text keeps the keyboard.
- Moving to another display does not activate it while typing, because that would take the keyboard away.
- Button widths are fixed so the bar can be placed without measuring text.
- Typed text looks about 5% wider than saved text, because GPUI and `crates/draw` space letters differently.
- Cancelling during a save closes the overlay, but the save still finishes.

## Test switches

Run these with a throwaway `HOME` whose settings have auto-copy off. A save during the test replaces the clipboard otherwise.


- `snapforge --capture` and `snapforge --fullscreen` open the overlay at launch.
- `SNAPFORGE_TEST_CLOSE_MS=<ms>` closes it by itself.
- `SNAPFORGE_TEST_DRAG=1` runs a scripted drag and prints frame times.

## Drawing (`crates/draw`)

- The overlay shows the same pixels that are saved, so the screen and the file can't differ.
- Drawings keep screen coordinates. `composite` takes the picture's origin, so resizing the selection does not move them.
- Redact is a solid box because blurred text can sometimes be recovered. It covers whole pixels because a half-covered edge pixel shows what is under it.
- `blend_rounded` replaces `image::imageops::overlay`, which rounds down and can turn solid pixels slightly see-through.
- `straight_alpha` skips empty and solid pixels. That cut a full-screen arrow from 27 ms to 8 ms. It also reuses the last result, which helps large flat fills.
- `macos_letter_spacing_em` matches Qt's text width at 12 and 16 points. It is skipped from U+0590 up, because extra space pulls joined letters apart.
- Limits: points are kept within 16384 pixels, and a layer over 8192 x 8192 pixels is cut to that area.
