use super::*;
use crate::model::{Language, LanguagePref};
use eframe::egui::{Pos2, RawInput};

fn run(width: f32) -> Vec<(String, Rect)> {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let i18n = I18n::load(LanguagePref::En, Language::En);
    let palette = Palette::light();
    let mut keyboard = KeyboardShortcuts::default();
    let mut chrome = Chrome::new();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 3000.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        shortcuts_controls(ui, &mut keyboard, &i18n, &palette, &mut chrome);
    });
    let ppp = ctx.pixels_per_point() as f64;
    let buttons = out
        .platform_output
        .accesskit_update
        .as_ref()
        .map(|update| {
            update
                .nodes
                .iter()
                .filter_map(|(_, node)| {
                    if node.role() != Role::Button {
                        return None;
                    }
                    let rect = node.bounds()?;
                    Some((
                        node.label()?.to_owned(),
                        Rect::from_min_max(
                            pos2((rect.x0 / ppp) as f32, (rect.y0 / ppp) as f32),
                            pos2((rect.x1 / ppp) as f32, (rect.y1 / ppp) as f32),
                        ),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    out.textures_delta.clear();
    buttons
}

fn run_in(language: Language, width: f32) -> (Vec<(String, Rect)>, Vec<String>) {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let i18n = I18n::load(LanguagePref::System, language);
    let palette = Palette::light();
    let mut keyboard = KeyboardShortcuts::default();
    let mut chrome = Chrome::new();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 4000.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        shortcuts_controls(ui, &mut keyboard, &i18n, &palette, &mut chrome);
    });
    let ppp = ctx.pixels_per_point() as f64;
    let mut buttons = Vec::new();
    let mut labels = Vec::new();
    if let Some(update) = out.platform_output.accesskit_update.as_ref() {
        for (_, node) in &update.nodes {
            if let Some(label) = node.label() {
                labels.push(label.to_owned());
                if node.role() == Role::Button {
                    if let Some(rect) = node.bounds() {
                        buttons.push((
                            label.to_owned(),
                            Rect::from_min_max(
                                pos2((rect.x0 / ppp) as f32, (rect.y0 / ppp) as f32),
                                pos2((rect.x1 / ppp) as f32, (rect.y1 / ppp) as f32),
                            ),
                        ));
                    }
                }
            }
            if let Some(value) = node.value() {
                labels.push(value.to_owned());
            }
        }
    }
    out.textures_delta.clear();
    (buttons, labels)
}

#[test]
fn navigation_shortcuts_are_translated_and_fit_wide_and_narrow() {
    for language in [Language::En, Language::De, Language::Fr, Language::Es] {
        let i18n = I18n::load(LanguagePref::System, language);
        for width in [TWO_COLUMN_MIN_WIDTH, 200.0] {
            let (buttons, labels) = run_in(language, width);
            for command in [
                ShortcutCommand::GoTo,
                ShortcutCommand::Back,
                ShortcutCommand::Forward,
            ] {
                let label = i18n.tr(command.key());
                assert_ne!(label, command.key(), "{}: {label}", language.code());
                assert!(
                    labels.iter().any(|node| node == &label),
                    "{} at width {width}: missing shortcut label {label:?}",
                    language.code()
                );
            }
            for caption in ["Ctrl+G", "Alt+Shift+Left", "Alt+Shift+Right"] {
                let (_, rect) = buttons
                    .iter()
                    .find(|(label, _)| label == caption)
                    .unwrap_or_else(|| {
                        panic!("{} at width {width}: missing {caption:?}", language.code())
                    });
                assert!(
                    rect.left() >= -0.5 && rect.right() <= width + 0.5,
                    "{} at width {width}: {caption:?} exceeds width: {rect:?}",
                    language.code()
                );
            }
            assert_eq!(
                buttons
                    .iter()
                    .filter(|(label, _)| label == &i18n.tr("settings.shortcut_add"))
                    .count(),
                ShortcutCommand::ALL.len() - 1
            );
        }
    }
}

#[test]
fn wide_shortcuts_use_two_columns_and_narrow_uses_one() {
    let wide = run(TWO_COLUMN_MIN_WIDTH);
    let rect = |list: &[(String, Rect)], label: &str| {
        list.iter()
            .find(|(l, _)| l == label)
            .unwrap_or_else(|| panic!("missing {label:?}"))
            .1
    };
    let library = rect(&wide, "Ctrl+L");
    let open = rect(&wide, "Ctrl+O");
    let toggle = rect(&wide, "Ctrl+T");
    assert!(
        (library.center().y - open.center().y).abs() < 1.0,
        "first two commands side by side: {library:?} {open:?}"
    );
    assert!(library.right() <= open.left() + 0.5);
    assert!(
        toggle.top() >= library.bottom() - 0.5,
        "third command starts the next row in the left column: {toggle:?} {library:?}"
    );

    let narrow = run(TWO_COLUMN_MIN_WIDTH - 1.0);
    let library = rect(&narrow, "Ctrl+L");
    let open = rect(&narrow, "Ctrl+O");
    assert!(
        open.top() >= library.bottom() - 0.5,
        "narrow layout stacks commands in one column: {library:?} {open:?}"
    );
}
