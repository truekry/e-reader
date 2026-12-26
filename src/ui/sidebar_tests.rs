use super::*;
use crate::model::{Language, LanguagePref};
use eframe::egui::{Event, Pos2, RawInput};

struct Btn {
    label: String,
    rect: Rect,
}

fn run_header(
    ctx: &egui::Context,
    i18n: &I18n,
    palette: &Palette,
    tab: &mut SidebarTab,
    width: f32,
) -> (Vec<Btn>, Vec<Action>) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 200.0))),
        ..Default::default()
    };
    let mut actions = Vec::new();
    let mut out = ctx.run_ui(raw, |ui| {
        sidebar_header(ui, i18n, palette, tab, false, &mut actions);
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
                    Some(Btn {
                        label: node.label()?.to_owned(),
                        rect: Rect::from_min_max(
                            pos2((rect.x0 / ppp) as f32, (rect.y0 / ppp) as f32),
                            pos2((rect.x1 / ppp) as f32, (rect.y1 / ppp) as f32),
                        ),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.textures_delta.clear();
    (buttons, actions)
}

#[test]
fn tab_widths_fit_regular_compact_and_tiny_space() {
    // Wide header: regular padding and full labels.
    let ([a, b], pad) = fit_tab_widths(800.0, [108.0, 66.0]);
    assert_eq!(pad, TAB_PAD_X);
    assert_eq!(a, 128.0);
    assert_eq!(b, 86.0);

    // 256 pt sidebar inner width after the close button: both tabs share one row.
    let avail = 256.0 - 2.0 * 10.0 - HEADER_CLOSE_SIZE - HEADER_GAP;
    let ([a, b], pad) = fit_tab_widths(avail, [108.0, 66.0]);
    assert_eq!(pad, TAB_PAD_X_COMPACT);
    assert!(a + b + TAB_GAP <= avail + 0.01, "{a} + {b} <= {avail}");
    assert!(a > 0.0 && b > 0.0);

    // Tiny overlay: still two positive, non-overlapping widths.
    let ([a, b], _) = fit_tab_widths(60.0, [108.0, 66.0]);
    assert!(a > 0.0 && b > 0.0);
    assert!(a + b + TAB_GAP <= 60.0 + 0.01);
}

#[test]
fn header_shows_both_tabs_and_close_in_one_row_at_256_pt() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let i18n = I18n::load(LanguagePref::De, Language::De);
    let palette = Palette::light();
    let mut tab = SidebarTab::Toc;
    // Docked sidebar at 256 pt: 256 minus the panel's 2 x 10 inner margin.
    let width = 236.0;
    let (buttons, actions) = run_header(&ctx, &i18n, &palette, &mut tab, width);
    assert!(actions.is_empty());
    let texts = drawn_texts(&ctx, &i18n, &palette, &mut tab, width);
    for label in ["Inhaltsverzeichnis", "Lesezeichen"] {
        assert!(
            texts
                .iter()
                .any(|(text, elided, _)| text == label && !*elided),
            "German tab {label:?} should stay unelided at 256 pt: {texts:?}"
        );
    }
    let find = |label: &str| {
        buttons
            .iter()
            .find(|b| b.label == label)
            .unwrap_or_else(|| {
                panic!(
                    "missing button {label:?}: {:?}",
                    buttons.iter().map(|b| &b.label).collect::<Vec<_>>()
                )
            })
    };
    let toc = find("Inhaltsverzeichnis");
    let bookmarks = find("Lesezeichen");
    let close = find("Inhalt schließen");
    for b in [toc, bookmarks, close] {
        assert!(
            b.rect.left() >= -0.5 && b.rect.right() <= width + 0.5,
            "{} outside {width}: {:?}",
            b.label,
            b.rect
        );
    }
    let cy = toc.rect.center().y;
    assert!(
        (bookmarks.rect.center().y - cy).abs() < 0.6,
        "tabs on one row"
    );
    assert!((close.rect.center().y - cy).abs() < 0.6, "close on tab row");
    assert!(toc.rect.right() <= bookmarks.rect.left() + 0.01);
    assert!(bookmarks.rect.right() <= close.rect.left() + 0.01);
}

#[test]
fn clicking_bookmarks_tab_selects_it() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let i18n = I18n::load(LanguagePref::De, Language::De);
    let palette = Palette::light();
    let mut tab = SidebarTab::Toc;
    let width = 500.0;
    let (buttons, _) = run_header(&ctx, &i18n, &palette, &mut tab, width);
    let target = buttons
        .iter()
        .find(|b| b.label == "Lesezeichen")
        .unwrap()
        .rect
        .center();
    let pointer = |pressed| {
        vec![
            Event::PointerMoved(target),
            Event::PointerButton {
                pos: target,
                button: eframe::egui::PointerButton::Primary,
                pressed,
                modifiers: eframe::egui::Modifiers::NONE,
            },
        ]
    };
    let _ = run_header_events(&ctx, &i18n, &palette, &mut tab, width, pointer(true));
    let _ = run_header_events(&ctx, &i18n, &palette, &mut tab, width, pointer(false));
    assert_eq!(tab, SidebarTab::Bookmarks);
}

fn drawn_texts(
    ctx: &egui::Context,
    i18n: &I18n,
    palette: &Palette,
    tab: &mut SidebarTab,
    width: f32,
) -> Vec<(String, bool, f32)> {
    fn walk(shape: &egui::Shape, out: &mut Vec<(String, bool, f32)>) {
        match shape {
            egui::Shape::Text(text) => {
                out.push((
                    text.galley.job.text.clone(),
                    text.galley.elided,
                    text.galley.size().x,
                ));
            }
            egui::Shape::Vec(inner) => {
                for shape in inner {
                    walk(shape, out);
                }
            }
            _ => {}
        }
    }
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 200.0))),
        ..Default::default()
    };
    let mut actions = Vec::new();
    let out = ctx.run_ui(raw, |ui| {
        sidebar_header(ui, i18n, palette, tab, false, &mut actions);
    });
    let mut texts = Vec::new();
    for primitive in &out.shapes {
        walk(&primitive.shape, &mut texts);
    }
    texts
}

fn run_header_events(
    ctx: &egui::Context,
    i18n: &I18n,
    palette: &Palette,
    tab: &mut SidebarTab,
    width: f32,
    events: Vec<Event>,
) -> (Vec<Btn>, Vec<Action>) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 200.0))),
        events,
        ..Default::default()
    };
    let mut actions = Vec::new();
    let mut out = ctx.run_ui(raw, |ui| {
        sidebar_header(ui, i18n, palette, tab, false, &mut actions);
    });
    out.textures_delta.clear();
    (Vec::new(), actions)
}
