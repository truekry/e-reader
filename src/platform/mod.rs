//! Platform services: system language, system theme, palette, i18n and
//! configurable shortcuts.
//! Owned by Subagent 4 (`src/platform/`, `src/settings/`, `assets/i18n/`).

pub mod i18n;
pub mod palette;
pub mod shortcuts;
pub mod system;

pub use i18n::I18n;
pub use palette::Palette;
pub use shortcuts::{
    capture_binding, command_pressed, first_binding_label, pressed_commands, Capture,
};
pub use system::{
    normalize_language_tag, system_language, system_theme_mode, try_system_theme_mode,
};
