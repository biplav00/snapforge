#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::{cover_display_outside_app_update, is_mirror};

#[cfg(not(target_os = "macos"))]
pub fn cover_display_outside_app_update(
    _: &gpui::AsyncApp,
    _: gpui::AnyWindowHandle,
    _: gpui::Size<gpui::Pixels>,
) {
}

#[cfg(not(target_os = "macos"))]
pub fn is_mirror(_: gpui::DisplayId) -> bool {
    false
}
