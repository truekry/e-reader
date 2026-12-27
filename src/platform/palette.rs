//! Central colour palette for the UI and the reader.

use eframe::egui::{self, Color32};
use egui::{CornerRadius, Stroke};

use crate::model::ThemeMode;

/// All colours used by the UI and the reader. Book colours are never applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub mode: ThemeMode,
    /// Reading area background.
    pub bg: Color32,
    /// Header, sidebar and window background.
    pub panel: Color32,
    /// Subtle alternate surface (hover, quote, image placeholder).
    pub panel_alt: Color32,
    /// Primary text.
    pub text: Color32,
    /// Secondary text and hints.
    pub muted: Color32,
    /// Accent colour for primary actions and keyboard focus.
    pub accent: Color32,
    /// Text/icon colour on top of `accent`.
    pub on_accent: Color32,
    /// Internal link colour.
    pub link: Color32,
    /// Background of the active TOC entry and selected controls.
    pub selection: Color32,
    /// Tinted background behind the sentence currently read aloud.
    pub sentence: Color32,
    /// Outline for the current sentence; visible on `bg` and `sentence`.
    pub sentence_outline: Color32,
    /// Subtle borders and separators.
    pub border: Color32,
    /// Error text/icons.
    pub error: Color32,
    /// Warning text/icons.
    pub warning: Color32,
}

impl Palette {
    /// Cool paper surfaces with slate ink and a deep teal accent.
    pub fn light() -> Self {
        let accent = Color32::from_rgb(0x0E, 0x7C, 0x7B);
        let selection = Color32::from_rgb(0xD2, 0xE9, 0xE6);
        Self {
            mode: ThemeMode::Light,
            bg: Color32::from_rgb(0xF7, 0xF8, 0xFA),
            panel: Color32::from_rgb(0xEE, 0xF1, 0xF5),
            panel_alt: Color32::from_rgb(0xE4, 0xE9, 0xEF),
            text: Color32::from_rgb(0x17, 0x21, 0x2B),
            muted: Color32::from_rgb(0x4F, 0x5D, 0x6B),
            accent,
            on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            link: Color32::from_rgb(0x0A, 0x5F, 0x78),
            selection,
            sentence: selection,
            sentence_outline: accent,
            border: Color32::from_rgb(0xCB, 0xD4, 0xDE),
            error: Color32::from_rgb(0xB4, 0x23, 0x18),
            warning: Color32::from_rgb(0x86, 0x54, 0x00),
        }
    }

    /// Slate ink surfaces with a soft teal accent.
    pub fn dark() -> Self {
        let accent = Color32::from_rgb(0x4F, 0xD1, 0xC5);
        let selection = Color32::from_rgb(0x1E, 0x3E, 0x44);
        Self {
            mode: ThemeMode::Dark,
            bg: Color32::from_rgb(0x0F, 0x15, 0x1B),
            panel: Color32::from_rgb(0x15, 0x1D, 0x25),
            panel_alt: Color32::from_rgb(0x1E, 0x29, 0x33),
            text: Color32::from_rgb(0xE8, 0xEE, 0xF4),
            muted: Color32::from_rgb(0x9A, 0xA9, 0xB8),
            accent,
            on_accent: Color32::from_rgb(0x06, 0x20, 0x24),
            link: Color32::from_rgb(0x6B, 0xC5, 0xE0),
            selection,
            sentence: selection,
            sentence_outline: accent,
            border: Color32::from_rgb(0x2A, 0x37, 0x43),
            error: Color32::from_rgb(0xF5, 0xA8, 0xA0),
            warning: Color32::from_rgb(0xF0, 0xC3, 0x6A),
        }
    }

    /// True-black palette for OLED panels: pure black reading surface,
    /// near-black slate panels, restrained teal accent and slightly dimmed
    /// text to limit halation.
    pub fn oled() -> Self {
        let accent = Color32::from_rgb(0x5C, 0xC8, 0xC0);
        let selection = Color32::from_rgb(0x12, 0x3A, 0x3B);
        Self {
            mode: ThemeMode::Oled,
            bg: Color32::from_rgb(0x00, 0x00, 0x00),
            panel: Color32::from_rgb(0x06, 0x09, 0x0C),
            panel_alt: Color32::from_rgb(0x0F, 0x16, 0x1C),
            text: Color32::from_rgb(0xE6, 0xEC, 0xEC),
            muted: Color32::from_rgb(0x94, 0xA3, 0xAD),
            accent,
            on_accent: Color32::from_rgb(0x03, 0x1A, 0x19),
            link: Color32::from_rgb(0x72, 0xC6, 0xDE),
            selection,
            sentence: selection,
            sentence_outline: accent,
            border: Color32::from_rgb(0x1B, 0x26, 0x2D),
            error: Color32::from_rgb(0xF2, 0xA8, 0xA3),
            warning: Color32::from_rgb(0xEB, 0xC0, 0x6A),
        }
    }

    /// Warm sepia paper with dark brown ink and a muted brown accent.
    pub fn sepia() -> Self {
        let accent = Color32::from_rgb(0x8A, 0x5A, 0x2B);
        let selection = Color32::from_rgb(0xE3, 0xD2, 0xAE);
        Self {
            mode: ThemeMode::Sepia,
            bg: Color32::from_rgb(0xF4, 0xEC, 0xD8),
            panel: Color32::from_rgb(0xEE, 0xE5, 0xCF),
            panel_alt: Color32::from_rgb(0xE4, 0xD8, 0xBC),
            text: Color32::from_rgb(0x3B, 0x30, 0x24),
            muted: Color32::from_rgb(0x63, 0x55, 0x44),
            accent,
            on_accent: Color32::from_rgb(0xFF, 0xF8, 0xEC),
            link: Color32::from_rgb(0x7A, 0x45, 0x1E),
            selection,
            sentence: selection,
            sentence_outline: accent,
            border: Color32::from_rgb(0xD0, 0xBF, 0x9C),
            error: Color32::from_rgb(0xA0, 0x2A, 0x1F),
            warning: Color32::from_rgb(0x86, 0x54, 0x00),
        }
    }

    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::light(),
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Oled => Self::oled(),
            ThemeMode::Sepia => Self::sepia(),
        }
    }

    /// Derive the reading-surface palette from the chrome palette: optional
    /// custom background and text colours override only the book area. Chrome
    /// surfaces (`panel`, `panel_alt`, `border`, status colours) stay
    /// unchanged; ink and marks are adjusted just enough to stay readable.
    pub fn with_reader_colors(mut self, bg: Option<[u8; 3]>, text: Option<[u8; 3]>) -> Self {
        if bg.is_none() && text.is_none() {
            return self;
        }
        let from_rgb = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
        let background = bg.map(from_rgb).unwrap_or(self.bg);
        self.bg = background;
        // Mix towards whichever extreme reaches more contrast on this paper.
        let toward_white = contrast_ratio(Color32::WHITE, background)
            >= contrast_ratio(Color32::BLACK, background);
        self.text = match text {
            Some(chosen) => {
                let chosen = from_rgb(chosen);
                if contrast_ratio(chosen, background) >= TEXT_MIN_CONTRAST {
                    chosen
                } else {
                    ensure_contrast(chosen, &[background], TEXT_MIN_CONTRAST, toward_white)
                }
            }
            None => {
                let ink = if contrast_ratio(self.text, background) >= READER_TEXT_CONTRAST {
                    self.text
                } else {
                    ensure_contrast(self.text, &[background], READER_TEXT_CONTRAST, toward_white)
                };
                if contrast_ratio(ink, background) >= TEXT_MIN_CONTRAST {
                    ink
                } else {
                    ensure_contrast(ink, &[background], TEXT_MIN_CONTRAST, toward_white)
                }
            }
        };
        if contrast_ratio(self.muted, background) < READER_TEXT_CONTRAST {
            self.muted = ensure_contrast(
                self.muted,
                &[background],
                READER_TEXT_CONTRAST,
                toward_white,
            );
        }
        if contrast_ratio(self.link, background) < READER_TEXT_CONTRAST {
            self.link =
                ensure_contrast(self.link, &[background], READER_TEXT_CONTRAST, toward_white);
        }
        let mark = ensure_contrast(self.accent, &[background], MARK_MIN_CONTRAST, toward_white);
        self.selection = reader_surface(
            background,
            mark,
            &[self.panel, self.panel_alt],
            &[self.text, self.muted, self.link],
            self.text,
        );
        self.sentence = self.selection;
        self.sentence_outline = ensure_contrast(
            mark,
            &[background, self.selection],
            MARK_MIN_CONTRAST,
            toward_white,
        );
        self
    }

    /// Palette for a resolved theme and an optional user-chosen highlight RGB.
    /// `None` returns the unchanged theme default; `Some(rgb)` derives accent,
    /// `on_accent`, `selection` and the sentence colours from that colour.
    pub fn for_preferences(mode: ThemeMode, rgb: Option<[u8; 3]>) -> Self {
        let base = Self::for_mode(mode);
        match rgb {
            None => base,
            Some(rgb) => base.with_highlight(rgb),
        }
    }

    fn with_highlight(self, rgb: [u8; 3]) -> Self {
        let chosen = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        let dark = relative_luminance(self.bg) < 0.5;
        let accent = ensure_contrast(
            chosen,
            &[self.bg, self.panel, self.panel_alt],
            ACCENT_ADJUST_TARGET,
            dark,
        );
        let on_accent = if contrast_ratio(self.on_accent, accent) >= TEXT_MIN_CONTRAST {
            self.on_accent
        } else if contrast_ratio(Color32::WHITE, accent) >= contrast_ratio(Color32::BLACK, accent) {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let selection = tinted_surface(
            self.bg,
            accent,
            &[self.panel, self.panel_alt],
            &[self.text, self.muted, self.link],
        );
        let sentence_outline =
            ensure_contrast(accent, &[self.bg, selection], MARK_MIN_CONTRAST, dark);
        Self {
            accent,
            on_accent,
            selection,
            sentence: selection,
            sentence_outline,
            ..self
        }
    }

    /// Apply the palette to the egui context (widgets, windows, focus rings).
    pub fn apply(&self, ctx: &egui::Context) {
        let mut visuals = match self.mode {
            ThemeMode::Light | ThemeMode::Sepia => egui::Visuals::light(),
            ThemeMode::Dark | ThemeMode::Oled => egui::Visuals::dark(),
        };
        let corner = CornerRadius::same(8);
        let shadow_alpha = match self.mode {
            ThemeMode::Light | ThemeMode::Sepia => 32,
            ThemeMode::Dark => 96,
            ThemeMode::Oled => 120,
        };
        let shadow = egui::epaint::Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(6, 12, 18, shadow_alpha),
        };

        visuals.panel_fill = self.panel;
        visuals.window_fill = self.panel;
        visuals.window_stroke = Stroke::new(1.0, self.border);
        visuals.window_corner_radius = CornerRadius::same(12);
        visuals.window_shadow = shadow;
        visuals.popup_shadow = shadow;
        visuals.menu_corner_radius = CornerRadius::same(8);
        visuals.faint_bg_color = self.panel_alt;
        visuals.extreme_bg_color = self.panel_alt;
        visuals.text_edit_bg_color = Some(self.panel_alt);
        visuals.override_text_color = Some(self.text);
        visuals.weak_text_color = Some(self.muted);
        visuals.hyperlink_color = self.link;
        visuals.error_fg_color = self.error;
        visuals.warn_fg_color = self.warning;
        visuals.selection.bg_fill = self.selection;
        visuals.selection.stroke = Stroke::new(1.5, self.text);
        visuals.text_cursor.stroke = Stroke::new(2.0, self.accent);
        visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
        visuals.slider_trailing_fill = true;

        let w = &mut visuals.widgets;
        // Resting text, separators, window outlines.
        w.noninteractive.bg_fill = self.panel;
        w.noninteractive.weak_bg_fill = self.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        w.noninteractive.corner_radius = corner;

        // Resting interactive widgets: calm neutral surface with a hairline border.
        w.inactive.bg_fill = self.panel_alt;
        w.inactive.weak_bg_fill = self.panel_alt;
        w.inactive.bg_stroke = Stroke::new(1.0, self.border);
        w.inactive.fg_stroke = Stroke::new(1.0, self.text);
        w.inactive.corner_radius = corner;
        w.inactive.expansion = 0.0;

        // Hover: teal-tinted surface plus a thin accent hairline.
        w.hovered.bg_fill = self.selection;
        w.hovered.weak_bg_fill = self.selection;
        w.hovered.bg_stroke = Stroke::new(1.0, self.accent);
        w.hovered.fg_stroke = Stroke::new(1.5, self.text);
        w.hovered.corner_radius = corner;
        w.hovered.expansion = 0.0;

        // Pressed or keyboard-focused: tinted surface with a clear accent ring
        // so keyboard focus is always visible.
        w.active.bg_fill = self.selection;
        w.active.weak_bg_fill = self.selection;
        w.active.bg_stroke = Stroke::new(2.0, self.accent);
        w.active.fg_stroke = Stroke::new(1.5, self.text);
        w.active.corner_radius = corner;
        w.active.expansion = 0.0;

        // Open menus / combo boxes.
        w.open.bg_fill = self.panel_alt;
        w.open.weak_bg_fill = self.panel_alt;
        w.open.bg_stroke = Stroke::new(1.0, self.accent);
        w.open.fg_stroke = Stroke::new(1.0, self.text);
        w.open.corner_radius = corner;
        w.open.expansion = 0.0;

        let (theme, pref) = match self.mode {
            ThemeMode::Light | ThemeMode::Sepia => {
                (egui::Theme::Light, egui::ThemePreference::Light)
            }
            // egui only knows light/dark; OLED builds on the dark visuals.
            ThemeMode::Dark | ThemeMode::Oled => (egui::Theme::Dark, egui::ThemePreference::Dark),
        };
        ctx.style_mut_of(theme, |style| {
            style.visuals = visuals;
            // UI metrics only; the book font size preference never affects these.
            style.spacing.item_spacing = egui::vec2(8.0, 6.0);
            style.spacing.button_padding = egui::vec2(12.0, 6.0);
            style.spacing.interact_size.y = 30.0;
            style.spacing.window_margin = egui::Margin::same(12);
            style.spacing.menu_margin = egui::Margin::same(6);
        });
        ctx.set_theme(pref);
    }
}

/// Contrast target when the chosen colour has to be lightened or darkened
/// for focus rings: slightly above 3.0 so a tinted selection keeps them visible.
const ACCENT_ADJUST_TARGET: f32 = 3.2;
/// Minimum WCAG contrast for non-text marks (focus ring, sentence outline).
const MARK_MIN_CONTRAST: f32 = 3.0;
/// Minimum WCAG contrast for text on derived surfaces.
const TEXT_MIN_CONTRAST: f32 = 4.5;
/// Target for automatic reading ink on a custom background (falls back to
/// [`TEXT_MIN_CONTRAST`] when 7.0 is impossible, e.g. on mid-grey paper).
const READER_TEXT_CONTRAST: f32 = 7.0;
/// Largest share of the accent mixed into `bg` for the selection/sentence
/// surface, in steps of [`TINT_STEP`].
const TINT_STEPS: u32 = 180;
const TINT_STEP: f32 = 0.001;

fn channel_luminance(v: u8) -> f32 {
    let s = f32::from(v) / 255.0;
    if s <= 0.03928 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(c: Color32) -> f32 {
    0.2126 * channel_luminance(c.r())
        + 0.7152 * channel_luminance(c.g())
        + 0.0722 * channel_luminance(c.b())
}

/// WCAG contrast ratio (1.0 ..= 21.0).
fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let lerp = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(lerp(a.r(), b.r()), lerp(a.g(), b.g()), lerp(a.b(), b.b()))
}

/// Move `color` towards white (`toward_white`) or black just far enough to
/// reach `min` contrast against every surface.
fn ensure_contrast(color: Color32, surfaces: &[Color32], min: f32, toward_white: bool) -> Color32 {
    if surfaces
        .iter()
        .all(|&surface| contrast_ratio(color, surface) >= min)
    {
        return color;
    }
    let target = if toward_white {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        let candidate = mix(color, target, mid);
        if surfaces
            .iter()
            .all(|&surface| contrast_ratio(candidate, surface) >= min)
        {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    mix(color, target, hi)
}

/// Strongest tint of `accent` over `surface` that stays readable for all
/// foregrounds, keeps the accent mark visible on it and differs from the
/// other surfaces.
fn tinted_surface(
    surface: Color32,
    accent: Color32,
    other_surfaces: &[Color32],
    foregrounds: &[Color32],
) -> Color32 {
    let feasible = |candidate: Color32| {
        candidate != surface
            && other_surfaces.iter().all(|&other| candidate != other)
            && foregrounds
                .iter()
                .all(|&fg| contrast_ratio(fg, candidate) >= TEXT_MIN_CONTRAST)
            && contrast_ratio(accent, candidate) >= MARK_MIN_CONTRAST
    };
    for step in (1..=TINT_STEPS).rev() {
        let candidate = mix(surface, accent, step as f32 * TINT_STEP);
        if feasible(candidate) {
            return candidate;
        }
    }
    mix(surface, accent, TINT_STEP)
}

/// Tinted selection surface for custom reading colours. Falls back to
/// darkening or lightening the paper away from the ink when no accent tint
/// keeps every foreground readable.
fn reader_surface(
    background: Color32,
    accent: Color32,
    other_surfaces: &[Color32],
    foregrounds: &[Color32],
    ink: Color32,
) -> Color32 {
    let feasible = |candidate: Color32| {
        candidate != background
            && other_surfaces.iter().all(|&other| candidate != other)
            && foregrounds
                .iter()
                .all(|&fg| contrast_ratio(fg, candidate) >= TEXT_MIN_CONTRAST)
            && contrast_ratio(accent, candidate) >= MARK_MIN_CONTRAST
    };
    let tinted = tinted_surface(background, accent, other_surfaces, foregrounds);
    if feasible(tinted) {
        return tinted;
    }
    let targets = if relative_luminance(ink) > relative_luminance(background) {
        [Color32::BLACK, Color32::WHITE]
    } else {
        [Color32::WHITE, Color32::BLACK]
    };
    for target in targets {
        for step in (1..=20).rev() {
            let candidate = mix(background, target, step as f32 * 0.01);
            if feasible(candidate) {
                return candidate;
            }
        }
    }
    if background != Color32::BLACK {
        mix(background, Color32::BLACK, 0.02)
    } else {
        mix(background, Color32::WHITE, 0.02)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_contrast(label: &str, fg: Color32, bg: Color32, min: f32) {
        let ratio = contrast_ratio(fg, bg);
        assert!(
            ratio >= min,
            "{label}: contrast {ratio:.2} is below {min:.2}"
        );
    }

    #[test]
    fn light_and_dark_palettes_are_readable() {
        for palette in [
            Palette::light(),
            Palette::dark(),
            Palette::oled(),
            Palette::sepia(),
        ] {
            let name = format!("{:?}", palette.mode);
            // Body text.
            assert_contrast(&format!("{name} text/bg"), palette.text, palette.bg, 7.0);
            assert_contrast(
                &format!("{name} text/panel"),
                palette.text,
                palette.panel,
                7.0,
            );
            assert_contrast(
                &format!("{name} text/panel_alt"),
                palette.text,
                palette.panel_alt,
                7.0,
            );
            assert_contrast(
                &format!("{name} text/selection"),
                palette.text,
                palette.selection,
                4.5,
            );
            // Secondary text and hints.
            assert_contrast(&format!("{name} muted/bg"), palette.muted, palette.bg, 4.5);
            assert_contrast(
                &format!("{name} muted/panel"),
                palette.muted,
                palette.panel,
                4.5,
            );
            assert_contrast(
                &format!("{name} muted/panel_alt"),
                palette.muted,
                palette.panel_alt,
                4.5,
            );
            // Links.
            assert_contrast(&format!("{name} link/bg"), palette.link, palette.bg, 4.5);
            assert_contrast(
                &format!("{name} link/panel"),
                palette.link,
                palette.panel,
                4.5,
            );
            assert_contrast(
                &format!("{name} link/selection"),
                palette.link,
                palette.selection,
                4.5,
            );
            // Accent for focus rings and primary actions (non-text >= 3.0).
            assert_contrast(
                &format!("{name} accent/bg"),
                palette.accent,
                palette.bg,
                3.0,
            );
            assert_contrast(
                &format!("{name} accent/panel"),
                palette.accent,
                palette.panel,
                3.0,
            );
            assert_contrast(
                &format!("{name} accent/selection"),
                palette.accent,
                palette.selection,
                3.0,
            );
            assert_contrast(
                &format!("{name} on_accent/accent"),
                palette.on_accent,
                palette.accent,
                4.5,
            );
            // Status colours.
            assert_contrast(&format!("{name} error/bg"), palette.error, palette.bg, 4.5);
            assert_contrast(
                &format!("{name} error/panel"),
                palette.error,
                palette.panel,
                4.5,
            );
            assert_contrast(
                &format!("{name} warning/bg"),
                palette.warning,
                palette.bg,
                4.5,
            );
            assert_contrast(
                &format!("{name} warning/panel"),
                palette.warning,
                palette.panel,
                4.5,
            );
            // Selection must stand out from all neutral surfaces.
            assert_ne!(palette.selection, palette.bg);
            assert_ne!(palette.selection, palette.panel);
            assert_ne!(palette.selection, palette.panel_alt);
            // The accent ring and link must be distinguishable from each other.
            assert_ne!(palette.accent, palette.link);
            // Spoken-sentence highlight, outline and readability on it.
            assert_contrast(
                &format!("{name} text/sentence"),
                palette.text,
                palette.sentence,
                7.0,
            );
            assert_contrast(
                &format!("{name} muted/sentence"),
                palette.muted,
                palette.sentence,
                4.5,
            );
            assert_contrast(
                &format!("{name} link/sentence"),
                palette.link,
                palette.sentence,
                4.5,
            );
            assert_contrast(
                &format!("{name} sentence_outline/bg"),
                palette.sentence_outline,
                palette.bg,
                3.0,
            );
            assert_contrast(
                &format!("{name} sentence_outline/sentence"),
                palette.sentence_outline,
                palette.sentence,
                3.0,
            );
            assert_ne!(palette.sentence, palette.bg);
            assert_ne!(palette.sentence, palette.panel);
            assert_ne!(palette.sentence, palette.panel_alt);
            assert_eq!(palette.sentence, palette.selection);
            assert_eq!(palette.sentence_outline, palette.accent);
        }
    }

    #[test]
    fn for_mode_selects_matching_palette() {
        assert_eq!(Palette::for_mode(ThemeMode::Light), Palette::light());
        assert_eq!(Palette::for_mode(ThemeMode::Dark), Palette::dark());
        assert_eq!(Palette::for_mode(ThemeMode::Oled), Palette::oled());
        assert_eq!(Palette::for_mode(ThemeMode::Sepia), Palette::sepia());
        assert_eq!(Palette::light().mode, ThemeMode::Light);
        assert_eq!(Palette::dark().mode, ThemeMode::Dark);
        assert_eq!(Palette::oled().mode, ThemeMode::Oled);
        assert_eq!(Palette::sepia().mode, ThemeMode::Sepia);
        // Sepia is warm paper: red >= green > blue in the background.
        let sepia = Palette::sepia();
        assert!(sepia.bg.r() >= sepia.bg.g() && sepia.bg.g() > sepia.bg.b());
        assert_ne!(Palette::light().bg, Palette::dark().bg);
        // OLED uses a true-black reading surface and dimmer panels than dark.
        assert_eq!(Palette::oled().bg, Color32::BLACK);
        assert_ne!(Palette::oled().panel, Palette::dark().panel);
        assert_ne!(Palette::oled().selection, Palette::oled().panel_alt);
    }

    #[test]
    fn for_preferences_without_rgb_keeps_theme_defaults() {
        for mode in [
            ThemeMode::Light,
            ThemeMode::Dark,
            ThemeMode::Oled,
            ThemeMode::Sepia,
        ] {
            assert_eq!(
                Palette::for_preferences(mode, None),
                Palette::for_mode(mode)
            );
        }
        assert_eq!(
            Palette::for_preferences(ThemeMode::Light, None),
            Palette::light()
        );
        assert_eq!(
            Palette::for_preferences(ThemeMode::Dark, None),
            Palette::dark()
        );
        assert_eq!(
            Palette::for_preferences(ThemeMode::Oled, None),
            Palette::oled()
        );
        assert_eq!(
            Palette::for_preferences(ThemeMode::Sepia, None),
            Palette::sepia()
        );
    }

    fn rgb(c: Color32) -> [u8; 3] {
        [c.r(), c.g(), c.b()]
    }

    fn custom_cases() -> Vec<[u8; 3]> {
        let mut cases = vec![
            [0x00, 0x00, 0x00],
            [0xFF, 0xFF, 0xFF],
            [0x80, 0x80, 0x80],
            [0xFF, 0x00, 0x00],
            [0x00, 0xFF, 0x00],
            [0x00, 0x00, 0xFF],
            [0xFF, 0xFF, 0x00],
            [0x00, 0xFF, 0xFF],
            [0xFF, 0x00, 0xFF],
            [0x0E, 0x7C, 0x7B],
            [0x4F, 0xD1, 0xC5],
            [0x5C, 0xC8, 0xC0],
        ];
        for mode in [
            ThemeMode::Light,
            ThemeMode::Dark,
            ThemeMode::Oled,
            ThemeMode::Sepia,
        ] {
            let base = Palette::for_mode(mode);
            for surface in [base.bg, base.panel, base.panel_alt] {
                cases.push(rgb(surface));
            }
            cases.push(rgb(base.text));
            cases.push(rgb(base.link));
        }
        // 6^3 grid across the RGB cube.
        for r in [0u8, 51, 102, 153, 204, 255] {
            for g in [0u8, 51, 102, 153, 204, 255] {
                for b in [0u8, 51, 102, 153, 204, 255] {
                    cases.push([r, g, b]);
                }
            }
        }
        cases.sort();
        cases.dedup();
        cases
    }

    #[test]
    fn custom_highlight_derives_readable_ui_and_sentence_colours() {
        for mode in [
            ThemeMode::Light,
            ThemeMode::Dark,
            ThemeMode::Oled,
            ThemeMode::Sepia,
        ] {
            let base = Palette::for_mode(mode);
            for rgb in custom_cases() {
                let p = Palette::for_preferences(mode, Some(rgb));
                let label = format!("mode {mode:?} rgb {rgb:?}");
                assert_eq!(p.mode, mode, "{label}");
                // Neutral surfaces, text, links, borders and status colours stay.
                assert_eq!(p.bg, base.bg, "{label}");
                assert_eq!(p.panel, base.panel, "{label}");
                assert_eq!(p.panel_alt, base.panel_alt, "{label}");
                assert_eq!(p.text, base.text, "{label}");
                assert_eq!(p.muted, base.muted, "{label}");
                assert_eq!(p.link, base.link, "{label}");
                assert_eq!(p.border, base.border, "{label}");
                assert_eq!(p.error, base.error, "{label}");
                assert_eq!(p.warning, base.warning, "{label}");
                // Readable accent, focus ring and text/icons on the accent.
                for (surface_name, surface) in [
                    ("bg", p.bg),
                    ("panel", p.panel),
                    ("panel_alt", p.panel_alt),
                    ("selection", p.selection),
                ] {
                    assert_contrast(
                        &format!("{label} accent/{surface_name}"),
                        p.accent,
                        surface,
                        MARK_MIN_CONTRAST,
                    );
                }
                assert_contrast(
                    &format!("{label} on_accent/accent"),
                    p.on_accent,
                    p.accent,
                    TEXT_MIN_CONTRAST,
                );
                // Text, hints and links stay readable on selection and sentence.
                for (name, fg) in [("text", p.text), ("muted", p.muted), ("link", p.link)] {
                    assert_contrast(
                        &format!("{label} {name}/selection"),
                        fg,
                        p.selection,
                        TEXT_MIN_CONTRAST,
                    );
                    assert_contrast(
                        &format!("{label} {name}/sentence"),
                        fg,
                        p.sentence,
                        TEXT_MIN_CONTRAST,
                    );
                }
                // Surfaces stay distinct; the sentence outline is visible on
                // both the page and the sentence surface.
                assert_eq!(p.sentence, p.selection, "{label}");
                assert_ne!(p.selection, p.bg, "{label}");
                assert_ne!(p.selection, p.panel, "{label}");
                assert_ne!(p.selection, p.panel_alt, "{label}");
                assert_contrast(
                    &format!("{label} sentence_outline/bg"),
                    p.sentence_outline,
                    p.bg,
                    MARK_MIN_CONTRAST,
                );
                assert_contrast(
                    &format!("{label} sentence_outline/sentence"),
                    p.sentence_outline,
                    p.sentence,
                    MARK_MIN_CONTRAST,
                );
            }
        }
    }

    #[test]
    fn custom_extremes_are_adjusted_for_the_active_theme() {
        // A colour equal to a surface gets adjusted to a visible contrast.
        for mode in [
            ThemeMode::Light,
            ThemeMode::Dark,
            ThemeMode::Oled,
            ThemeMode::Sepia,
        ] {
            let base = Palette::for_mode(mode);
            for surface in [base.bg, base.panel, base.panel_alt] {
                let p = Palette::for_preferences(mode, Some(rgb(surface)));
                assert_ne!(p.accent, surface, "mode {mode:?}");
                assert_contrast(
                    &format!("mode {mode:?} accent/source surface"),
                    p.accent,
                    surface,
                    MARK_MIN_CONTRAST,
                );
            }
        }

        // Pure white on light/sepia and pure black on dark/OLED are adjusted.
        for mode in [ThemeMode::Light, ThemeMode::Sepia] {
            let base = Palette::for_mode(mode);
            let light_white = Palette::for_preferences(mode, Some([255, 255, 255]));
            assert_ne!(light_white.accent, Color32::WHITE);
            assert_contrast(
                &format!("{mode:?} white accent/bg"),
                light_white.accent,
                base.bg,
                MARK_MIN_CONTRAST,
            );
        }
        for mode in [ThemeMode::Dark, ThemeMode::Oled] {
            let base = Palette::for_mode(mode);
            let dark_black = Palette::for_preferences(mode, Some([0, 0, 0]));
            assert_ne!(dark_black.accent, Color32::BLACK);
            assert_ne!(dark_black.accent, base.bg);
            assert_contrast(
                &format!("{mode:?} black accent/bg"),
                dark_black.accent,
                base.bg,
                MARK_MIN_CONTRAST,
            );
        }

        // A colour that already has enough contrast in the theme stays exact.
        let p = Palette::for_preferences(ThemeMode::Light, Some([0x0E, 0x7C, 0x7B]));
        assert_eq!(p.accent, Color32::from_rgb(0x0E, 0x7C, 0x7B));
    }

    #[test]
    fn apply_sets_visuals_and_theme_for_concrete_mode() {
        let ctx = egui::Context::default();
        for (palette, theme) in [
            (Palette::dark(), egui::Theme::Dark),
            (Palette::oled(), egui::Theme::Dark),
            (Palette::light(), egui::Theme::Light),
            (Palette::sepia(), egui::Theme::Light),
        ] {
            palette.apply(&ctx);
            assert_eq!(ctx.theme(), theme);
            let style = ctx.style_of(theme);
            let v = &style.visuals;
            assert_eq!(v.dark_mode, theme == egui::Theme::Dark);
            assert_eq!(v.override_text_color, Some(palette.text));
            assert_eq!(v.weak_text_color, Some(palette.muted));
            assert_eq!(v.panel_fill, palette.panel);
            assert_eq!(v.window_fill, palette.panel);
            assert_eq!(v.window_stroke.color, palette.border);
            assert_eq!(v.hyperlink_color, palette.link);
            assert_eq!(v.error_fg_color, palette.error);
            assert_eq!(v.warn_fg_color, palette.warning);
            assert_eq!(v.selection.bg_fill, palette.selection);
            assert_eq!(v.text_edit_bg_color, Some(palette.panel_alt));
            assert_eq!(v.widgets.noninteractive.fg_stroke.color, palette.text);
            assert_eq!(v.widgets.inactive.weak_bg_fill, palette.panel_alt);
            assert_eq!(v.widgets.inactive.bg_stroke.color, palette.border);
            assert_eq!(v.widgets.hovered.weak_bg_fill, palette.selection);
            assert_eq!(v.widgets.hovered.bg_stroke.color, palette.accent);
            // Keyboard focus uses the `active` visuals: strong accent ring.
            assert_eq!(v.widgets.active.bg_stroke.color, palette.accent);
            assert!(v.widgets.active.bg_stroke.width >= 2.0);
            assert_eq!(v.widgets.active.fg_stroke.color, palette.text);
            assert_eq!(v.widgets.open.bg_stroke.color, palette.accent);
        }
    }

    #[test]
    fn apply_keeps_default_ui_text_styles() {
        // The book font size preference must never change UI text styles.
        let reference = egui::Context::default();
        let reference_sizes: Vec<f32> = reference
            .style_of(egui::Theme::Light)
            .text_styles
            .values()
            .map(|font_id| font_id.size)
            .collect();
        let ctx = egui::Context::default();
        Palette::for_mode(ThemeMode::Light).apply(&ctx);
        let sizes: Vec<f32> = ctx
            .style_of(egui::Theme::Light)
            .text_styles
            .values()
            .map(|font_id| font_id.size)
            .collect();
        assert_eq!(sizes, reference_sizes);
    }

    #[test]
    fn reader_colors_only_change_the_book_surface_and_keep_contrast() {
        for mode in [
            ThemeMode::Light,
            ThemeMode::Dark,
            ThemeMode::Oled,
            ThemeMode::Sepia,
        ] {
            let base = Palette::for_mode(mode);
            assert_eq!(base.with_reader_colors(None, None), base);

            for bg in [
                [0x10, 0x14, 0x18],
                [0xF4, 0xEC, 0xD8],
                [0x80, 0x80, 0x80],
                [0x00, 0x00, 0x00],
                [0xFF, 0xFF, 0xFF],
                [0x1E, 0x3E, 0x44],
            ] {
                let p = base.with_reader_colors(Some(bg), None);
                let label = format!("{mode:?} bg {bg:?}");
                // Chrome stays on the theme palette.
                assert_eq!(p.mode, base.mode, "{label}");
                assert_eq!(p.panel, base.panel, "{label}");
                assert_eq!(p.panel_alt, base.panel_alt, "{label}");
                assert_eq!(p.accent, base.accent, "{label}");
                assert_eq!(p.on_accent, base.on_accent, "{label}");
                assert_eq!(p.border, base.border, "{label}");
                assert_eq!(p.error, base.error, "{label}");
                assert_eq!(p.warning, base.warning, "{label}");
                // Book surface uses the chosen background and readable ink.
                assert_eq!(rgb(p.bg), bg, "{label}");
                assert_contrast(&format!("{label} text/bg"), p.text, p.bg, TEXT_MIN_CONTRAST);
                assert_contrast(
                    &format!("{label} muted/bg"),
                    p.muted,
                    p.bg,
                    TEXT_MIN_CONTRAST,
                );
                assert_contrast(&format!("{label} link/bg"), p.link, p.bg, TEXT_MIN_CONTRAST);
                for (name, fg) in [("text", p.text), ("muted", p.muted), ("link", p.link)] {
                    assert_contrast(
                        &format!("{label} {name}/selection"),
                        fg,
                        p.selection,
                        TEXT_MIN_CONTRAST,
                    );
                }
                assert_eq!(p.sentence, p.selection, "{label}");
                assert_ne!(p.selection, p.bg, "{label}");
                assert_ne!(p.selection, p.panel, "{label}");
                assert_ne!(p.selection, p.panel_alt, "{label}");
                assert_contrast(
                    &format!("{label} outline/bg"),
                    p.sentence_outline,
                    p.bg,
                    MARK_MIN_CONTRAST,
                );
                assert_contrast(
                    &format!("{label} outline/sentence"),
                    p.sentence_outline,
                    p.sentence,
                    MARK_MIN_CONTRAST,
                );
            }

            // Explicit colours are kept when readable, and repaired when not.
            let custom =
                base.with_reader_colors(Some([0x1B, 0x1B, 0x1B]), Some([0xE0, 0xC0, 0x80]));
            assert_eq!(rgb(custom.bg), [0x1B, 0x1B, 0x1B]);
            assert_eq!(rgb(custom.text), [0xE0, 0xC0, 0x80]);
            assert_contrast(
                "chosen text on chosen bg",
                custom.text,
                custom.bg,
                TEXT_MIN_CONTRAST,
            );

            let unreadable =
                base.with_reader_colors(Some([0x20, 0x20, 0x20]), Some([0x24, 0x24, 0x24]));
            assert_eq!(rgb(unreadable.bg), [0x20, 0x20, 0x20]);
            assert_ne!(unreadable.text, Color32::from_rgb(0x24, 0x24, 0x24));
            assert_contrast(
                "repaired text on chosen bg",
                unreadable.text,
                unreadable.bg,
                TEXT_MIN_CONTRAST,
            );

            // Text-only override keeps the theme background and stays readable.
            let text_only = base.with_reader_colors(None, Some(rgb(base.bg)));
            assert_eq!(text_only.bg, base.bg);
            assert_ne!(text_only.text, base.bg);
            assert_contrast(
                "repaired text on theme bg",
                text_only.text,
                base.bg,
                TEXT_MIN_CONTRAST,
            );
        }

        // Auto ink reaches 7.0 on clearly dark or light paper.
        let dark_paper = Palette::light().with_reader_colors(Some([0x10, 0x14, 0x18]), None);
        assert_contrast(
            "auto text on dark paper",
            dark_paper.text,
            dark_paper.bg,
            7.0,
        );
        let light_paper = Palette::dark().with_reader_colors(Some([0xF4, 0xEC, 0xD8]), None);
        assert_contrast(
            "auto text on light paper",
            light_paper.text,
            light_paper.bg,
            7.0,
        );
    }
}
