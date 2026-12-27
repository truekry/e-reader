//! Headless UI tests: synthetic frames through `egui::Context::run_ui` with
//! `Chrome::show`, using AccessKit bounds to locate and click widgets.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{
    self, accesskit, pos2, vec2, Color32, Event, Key, Modifiers, PointerButton, Pos2, RawInput,
    Rect, Shape, Vec2,
};

use crate::model::{
    Action, BookIndex, ChapterRef, ErrorKind, Language, LanguagePref, Notice, Preferences,
    ReaderError, ReadingFont, ReadingMode, Severity, Target, ThemeMode, ThemePref,
};
use crate::platform::{I18n, Palette};
use crate::reader::{ReaderOutput, ReaderTexts};
use crate::sample::{self, sample_book};
use crate::tts::dictionary::Rule;
use crate::tts::voices::{Catalog, Voice};
use crate::tts::{Command as SpeechCommand, Playback};

use super::{Chrome, ChromeState, Phase};

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct TestDroppedFile(PathBuf);

impl egui::DroppedFile for TestDroppedFile {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
}

struct Scene<'a> {
    phase: Phase<'a>,
    busy: bool,
    notice: Option<&'a Notice>,
    active_toc: Option<&'a str>,
}

impl<'a> Scene<'a> {
    fn start() -> Self {
        Self {
            phase: Phase::Start,
            busy: false,
            notice: None,
            active_toc: None,
        }
    }

    fn loading(name: &'a str) -> Self {
        Self {
            phase: Phase::Loading { file_name: name },
            busy: false,
            notice: None,
            active_toc: None,
        }
    }

    fn open_error(error: &'a ReaderError) -> Self {
        Self {
            phase: Phase::OpenError { error },
            busy: false,
            notice: None,
            active_toc: None,
        }
    }

    fn reading(index: &'a BookIndex, chapter: usize) -> Self {
        Self {
            phase: Phase::Reading { index, chapter },
            busy: false,
            notice: None,
            active_toc: None,
        }
    }

    fn with_active_toc(mut self, active: &'a str) -> Self {
        self.active_toc = Some(active);
        self
    }
}

#[derive(Clone, Debug)]
struct ReaderCall {
    has_prev: bool,
    has_next: bool,
    input_enabled: bool,
    texts: ReaderTexts,
    max_rect: Rect,
}

struct FrameResult {
    urls: Vec<String>,
    actions: Vec<Action>,
    ak: Option<accesskit::TreeUpdate>,
    shapes: Vec<egui::epaint::ClippedShape>,
    ppp: f32,
    reader_calls: Vec<ReaderCall>,
}

struct Harness {
    ctx: egui::Context,
    chrome: Chrome,
    prefs: Preferences,
    i18n: I18n,
    palette: Palette,
    window: Vec2,
    time: f64,
    reader_output: ReaderOutput,
}

impl Harness {
    fn new(width: f32, height: f32) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let prefs = Preferences::default();
        let palette = Palette::light();
        palette.apply(&ctx);
        Self {
            ctx,
            chrome: Chrome::new(),
            prefs,
            i18n: I18n::load(LanguagePref::En, Language::En),
            palette,
            window: vec2(width, height),
            time: 0.0,
            reader_output: ReaderOutput::default(),
        }
    }

    fn frame(&mut self, events: Vec<Event>, scene: &Scene<'_>) -> FrameResult {
        self.frame_with_files(events, scene, Vec::new(), Vec::new())
    }

    fn frame_with_files(
        &mut self,
        events: Vec<Event>,
        scene: &Scene<'_>,
        dropped: Vec<PathBuf>,
        hovered: Vec<PathBuf>,
    ) -> FrameResult {
        let Self {
            ctx,
            chrome,
            prefs,
            i18n,
            palette,
            window,
            time,
            reader_output,
        } = self;
        *time += 1.0 / 60.0;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, *window)),
            time: Some(*time),
            events,
            dropped_files: dropped
                .iter()
                .map(|p| Arc::new(TestDroppedFile(p.clone())) as egui::DroppedFileHandle)
                .collect(),
            hovered_files: hovered
                .iter()
                .map(|p| egui::HoveredFile {
                    path: Some(p.clone()),
                    mime: String::new(),
                })
                .collect(),
            ..Default::default()
        };
        let phase = match &scene.phase {
            Phase::Start => Phase::Start,
            Phase::Loading { file_name } => Phase::Loading { file_name },
            Phase::OpenError { error } => Phase::OpenError { error },
            Phase::Reading { index, chapter } => Phase::Reading {
                index,
                chapter: *chapter,
            },
        };
        let state = ChromeState {
            prefs,
            i18n,
            palette,
            phase,
            busy: scene.busy,
            notice: scene.notice,
            active_toc: scene.active_toc,
        };
        let mut actions = Vec::new();
        let mut reader_calls = Vec::new();
        let output_for_frame = reader_output.clone();
        let mut callback = |ui: &mut egui::Ui,
                            texts: &ReaderTexts,
                            has_prev: bool,
                            has_next: bool,
                            input_enabled: bool|
         -> ReaderOutput {
            reader_calls.push(ReaderCall {
                has_prev,
                has_next,
                input_enabled,
                texts: texts.clone(),
                max_rect: ui.max_rect(),
            });
            output_for_frame.clone()
        };
        let mut state = Some(state);
        let mut output = ctx.run_ui(raw, |ui| {
            let state = state.take().expect("run_ui calls the closure once");
            actions = chrome.show(ui, state, &mut callback);
        });
        let ak = output.platform_output.accesskit_update.clone();
        let shapes = std::mem::take(&mut output.shapes);
        // Headless test: no renderer consumes the font atlas updates.
        output.textures_delta.clear();
        FrameResult {
            urls: output
                .platform_output
                .commands
                .iter()
                .filter_map(|command| match command {
                    egui::OutputCommand::OpenUrl(target) => Some(target.url.clone()),
                    _ => None,
                })
                .collect(),
            actions,
            ak,
            shapes,
            ppp: ctx.pixels_per_point(),
            reader_calls,
        }
    }

    fn warm(&mut self, scene: &Scene<'_>, frames: usize) -> FrameResult {
        let mut last = self.frame(Vec::new(), scene);
        for _ in 1..frames {
            last = self.frame(Vec::new(), scene);
        }
        last
    }

    /// Press and release at `pos`, merging the actions of both frames.
    fn click(&mut self, scene: &Scene<'_>, pos: Pos2) -> FrameResult {
        let press = self.frame(
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            scene,
        );
        let mut release = self.frame(
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            scene,
        );
        let mut actions = press.actions;
        actions.append(&mut release.actions);
        release.actions = actions;
        release
    }
}

fn key_events(key: Key) -> Vec<Event> {
    vec![
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
        Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        },
    ]
}

// ---------------------------------------------------------------------------
// AccessKit / shape inspection helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct AkNode {
    label: Option<String>,
    value: Option<String>,
    role: accesskit::Role,
    rect: Option<Rect>,
    toggled: Option<accesskit::Toggled>,
    disabled: bool,
    focused: bool,
}

fn nodes(update: &Option<accesskit::TreeUpdate>, ppp: f32) -> Vec<AkNode> {
    let Some(update) = update else {
        return Vec::new();
    };
    let ppp = ppp as f64;
    update
        .nodes
        .iter()
        .map(|(id, node)| AkNode {
            label: node.label().map(str::to_owned),
            value: node.value().map(str::to_owned),
            role: node.role(),
            rect: node.bounds().map(|b| {
                Rect::from_min_max(
                    pos2((b.x0 / ppp) as f32, (b.y0 / ppp) as f32),
                    pos2((b.x1 / ppp) as f32, (b.y1 / ppp) as f32),
                )
            }),
            toggled: node.toggled(),
            disabled: node.is_disabled(),
            focused: update.focus == *id,
        })
        .collect()
}

fn has_text(list: &[AkNode], text: &str) -> bool {
    list.iter()
        .any(|n| n.value.as_deref() == Some(text) || n.label.as_deref() == Some(text))
}

fn by_label<'a>(list: &'a [AkNode], label: &str) -> Vec<&'a AkNode> {
    list.iter()
        .filter(|n| n.label.as_deref() == Some(label))
        .collect()
}

fn only_button<'a>(list: &'a [AkNode], label: &str) -> &'a AkNode {
    let mut found: Vec<&AkNode> = list
        .iter()
        .filter(|n| n.label.as_deref() == Some(label) && n.role == accesskit::Role::Button)
        .collect();
    assert!(!found.is_empty(), "button {label:?} not found");
    assert_eq!(found.len(), 1, "button {label:?} not unique");
    found.remove(0)
}

fn only_checkbox<'a>(list: &'a [AkNode], label: &str) -> &'a AkNode {
    let mut found: Vec<&AkNode> = list
        .iter()
        .filter(|n| {
            n.label.as_deref() == Some(label)
                && matches!(
                    n.role,
                    accesskit::Role::CheckBox | accesskit::Role::RadioButton
                )
        })
        .collect();
    assert!(!found.is_empty(), "checkbox {label:?} not found");
    assert_eq!(found.len(), 1, "checkbox {label:?} not unique");
    found.remove(0)
}

fn only_combo(list: &[AkNode]) -> &AkNode {
    let found: Vec<&AkNode> = list
        .iter()
        .filter(|n| n.role == accesskit::Role::ComboBox && n.rect.is_some())
        .collect();
    assert!(!found.is_empty(), "combo box not found");
    assert_eq!(found.len(), 1, "combo box not unique");
    found[0]
}

fn only_labeled<'a>(list: &'a [AkNode], label: &str) -> &'a AkNode {
    let found: Vec<&AkNode> = list
        .iter()
        .filter(|n| n.label.as_deref() == Some(label))
        .collect();
    assert!(!found.is_empty(), "node {label:?} not found");
    assert_eq!(found.len(), 1, "node {label:?} not unique");
    found[0]
}

fn node_center(node: &AkNode) -> Pos2 {
    node.rect.expect("node has bounds").center()
}

/// The header's gear settings button; the settings window title uses the
/// same text once the window is open, so restrict to the header strip.
fn header_settings_button(list: &[AkNode]) -> AkNode {
    let found: Vec<&AkNode> = list
        .iter()
        .filter(|n| {
            n.label.as_deref() == Some("Reading settings")
                && n.role == accesskit::Role::Button
                && n.rect.is_some_and(|r| r.top() < 45.0)
        })
        .collect();
    assert_eq!(found.len(), 1, "header settings button");
    found[0].clone()
}

#[derive(Clone, Debug)]
struct TextInfo {
    text: String,
    rect: Rect,
    elided: bool,
    rows: usize,
    color: Color32,
}

fn text_shapes(shapes: &[egui::epaint::ClippedShape]) -> Vec<TextInfo> {
    fn walk(shape: &Shape, out: &mut Vec<TextInfo>) {
        match shape {
            Shape::Text(text) => {
                out.push(TextInfo {
                    text: text.galley.job.text.clone(),
                    rect: text.visual_bounding_rect(),
                    elided: text.galley.elided,
                    rows: text.galley.rows.len(),
                    color: text
                        .galley
                        .job
                        .sections
                        .first()
                        .map(|section| section.format.color)
                        .unwrap_or(Color32::PLACEHOLDER),
                });
            }
            Shape::Vec(inner) => {
                for shape in inner {
                    walk(shape, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for primitive in shapes {
        walk(&primitive.shape, &mut out);
    }
    out
}

fn rect_strokes(shapes: &[egui::epaint::ClippedShape]) -> Vec<(Rect, egui::Stroke)> {
    fn walk(shape: &Shape, out: &mut Vec<(Rect, egui::Stroke)>) {
        match shape {
            Shape::Rect(rect) if rect.stroke.width > 0.0 => {
                out.push((rect.rect, rect.stroke));
            }
            Shape::Vec(inner) => {
                for shape in inner {
                    walk(shape, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for primitive in shapes {
        walk(&primitive.shape, &mut out);
    }
    out
}

fn filled_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(Rect, Color32)> {
    fn walk(shape: &Shape, out: &mut Vec<(Rect, Color32)>) {
        match shape {
            Shape::Rect(rect) => out.push((rect.rect, rect.fill)),
            Shape::Vec(inner) => {
                for shape in inner {
                    walk(shape, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for primitive in shapes {
        walk(&primitive.shape, &mut out);
    }
    out
}

fn sorted_sliders(list: &[AkNode]) -> Vec<AkNode> {
    let mut sliders: Vec<AkNode> = list
        .iter()
        .filter(|n| n.role == accesskit::Role::Slider && n.rect.is_some())
        .cloned()
        .collect();
    sliders.sort_by(|a, b| {
        a.rect
            .unwrap()
            .top()
            .partial_cmp(&b.rect.unwrap().top())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    sliders
}

fn set_pref_action(actions: &[Action]) -> Option<&Preferences> {
    actions.iter().find_map(|action| match action {
        Action::SetPreferences(prefs) => Some(prefs),
        _ => None,
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn symbol_glyphs_are_available() {
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            ..Default::default()
        },
        |_ui| {},
    );
    output.textures_delta.clear();
    for symbol in ['×', '‹', '›', '…'] {
        let ok = ctx.fonts_mut(|fonts| fonts.has_glyph(&egui::FontId::proportional(14.0), symbol));
        assert!(ok, "glyph {symbol:?} missing from egui default fonts");
    }
}

#[test]
fn start_view_opens_dialog_and_handles_drop() {
    let mut h = Harness::new(1000.0, 720.0);
    let scene = Scene::start();
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "e-reader"), "app name shown");
    assert!(has_text(&list, "or drag and drop an EPUB file here"));
    let open = only_button(&list, "Open EPUB");
    let r = h.click(&scene, node_center(open));
    assert_eq!(r.actions, vec![Action::OpenDialog]);

    // Hovering files shows the drop overlay text (the area becomes visible
    // after its sizing frame).
    let hover = h.frame_with_files(
        Vec::new(),
        &scene,
        Vec::new(),
        vec![PathBuf::from("C:/tmp/book.epub")],
    );
    let _ = hover;
    let hover = h.frame_with_files(
        Vec::new(),
        &scene,
        Vec::new(),
        vec![PathBuf::from("C:/tmp/book.epub")],
    );
    assert!(
        text_shapes(&hover.shapes)
            .iter()
            .any(|t| t.text == "Drop books here to import"),
        "drop overlay shown while hovering files"
    );

    // Dropped files: first .epub (case-insensitive), otherwise the first file.
    let dropped = h.frame_with_files(
        Vec::new(),
        &scene,
        vec![
            PathBuf::from("C:/tmp/notes.txt"),
            PathBuf::from("C:/tmp/Book.EPUB"),
            PathBuf::from("C:/tmp/other.epub"),
        ],
        Vec::new(),
    );
    assert_eq!(
        dropped.actions,
        vec![Action::OpenPath(PathBuf::from("C:/tmp/Book.EPUB"))]
    );
    let fallback = h.frame_with_files(
        Vec::new(),
        &scene,
        vec![PathBuf::from("C:/tmp/cover.png")],
        Vec::new(),
    );
    assert_eq!(
        fallback.actions,
        vec![Action::OpenPath(PathBuf::from("C:/tmp/cover.png"))]
    );
}

#[test]
fn long_title_truncates_in_narrow_header() {
    let long_title = "Ein außergewöhnlich langer Buchtitel über die Kunst des Lesens in schmalen Fenstern und bei hoher Anzeigeskalierung".to_owned();
    let index = BookIndex {
        id: "long-title".into(),
        title: long_title.clone(),
        chapters: vec![ChapterRef {
            path: "a.xhtml".into(),
            title: None,
        }],
        toc: None,
    };

    let mut narrow = Harness::new(420.0, 700.0);
    let scene = Scene::reading(&index, 0);
    let r = narrow.warm(&scene, 4);
    let texts = text_shapes(&r.shapes);
    let title = texts
        .iter()
        .find(|t| t.text == long_title)
        .expect("title is drawn");
    assert!(title.elided, "long title must be elided in a narrow header");
    assert!(title.rect.left() >= 0.0 && title.rect.right() <= 420.0);
    let list = nodes(&r.ak, r.ppp);
    let aa = header_settings_button(&list);
    let open = only_button(&list, "Open");
    assert!(
        title.rect.right() <= aa.rect.unwrap().left() + 0.5,
        "title {:?} must not overlap the right buttons {:?}",
        title.rect,
        aa.rect
    );
    assert!(
        title.rect.left() >= open.rect.unwrap().right() - 0.5,
        "title {:?} must not overlap the left buttons {:?}",
        title.rect,
        open.rect
    );
    // Accessible name keeps the full title.
    assert!(
        list.iter()
            .any(|n| n.label.as_deref() == Some(long_title.as_str())),
        "full title is exposed as accessible name"
    );

    // Fullscreen and the always-present contents button take header space.
    let mut wide = Harness::new(1500.0, 700.0);
    let r = wide.warm(&scene, 4);
    let texts = text_shapes(&r.shapes);
    let title = texts
        .iter()
        .find(|t| t.text == long_title)
        .expect("title is drawn");
    assert!(!title.elided, "wide window shows the full title");
    assert!(
        (title.rect.center().x - 750.0).abs() < 90.0,
        "title is roughly centred: {:?}",
        title.rect
    );
}

#[test]
fn toc_tree_expands_jumps_and_marks_active() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    let scene = Scene::reading(index, 0).with_active_toc("1.0");
    let r = h.warm(&scene, 4);

    // Docked sidebar leaves the reader the rest of the width.
    let call = r.reader_calls.last().unwrap();
    assert!(
        (call.max_rect.width() - 740.0).abs() < 1.0,
        "{:?}",
        call.max_rect
    );

    let list = nodes(&r.ak, r.ppp);
    let ch1 = only_button(&list, "Chapter 1: The Beginning").clone();
    let first = only_button(&list, "First Section").clone();
    let second = only_button(&list, "Second Section").clone();
    // "1" is an ancestor of active "1.0": expanded, both children visible;
    // "0" stays collapsed.
    assert!(by_label(&list, "A Nested Section").is_empty());
    assert_eq!(first.toggled, Some(accesskit::Toggled::True));
    assert_eq!(second.toggled, Some(accesskit::Toggled::False));
    assert_eq!(ch1.toggled, Some(accesskit::Toggled::False));

    // Active node paints palette.selection behind its row.
    let selection = Palette::light().selection;
    let first_rect = first.rect.unwrap();
    let rects = filled_rects(&r.shapes);
    assert!(
        rects
            .iter()
            .any(|(rect, fill)| *fill == selection && rect.contains(first_rect.center())),
        "active row has palette.selection background"
    );

    // Clicking a node jumps to its target.
    let r = h.click(&scene, first_rect.center());
    assert_eq!(
        r.actions,
        vec![Action::Jump(Target::new(
            sample::SAMPLE_CHAPTER_2,
            Some("erster-abschnitt".into())
        ))]
    );

    // Expand "Chapter 1" via its toggle.
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let ch1_rect = only_button(&list, "Chapter 1: The Beginning").rect.unwrap();
    let expand = list
        .iter()
        .find(|n| {
            n.label.as_deref() == Some("Expand section")
                && n.rect.is_some_and(|r| {
                    r.center().y >= ch1_rect.top() && r.center().y <= ch1_rect.bottom()
                })
        })
        .expect("expand toggle in the Chapter 1 row")
        .clone();
    let r = h.click(&scene, node_center(&expand));
    assert!(r.actions.is_empty(), "toggling emits no action");
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let nested = only_button(&list, "A Nested Section").clone();
    let r = h.click(&scene, node_center(&nested));
    assert_eq!(
        r.actions,
        vec![Action::Jump(Target::new(
            sample::SAMPLE_CHAPTER_1,
            Some("nested".into())
        ))]
    );

    // Collapse "Chapter 1" again via the toggle.
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let collapse = list
        .iter()
        .find(|n| {
            n.label.as_deref() == Some("Collapse section")
                && n.rect.is_some_and(|r| {
                    r.center().y >= ch1_rect.top() && r.center().y <= ch1_rect.bottom()
                })
        })
        .expect("collapse toggle in the Chapter 1 row")
        .clone();
    let _ = h.click(&scene, node_center(&collapse));
    let r = h.frame(Vec::new(), &scene);
    assert!(by_label(&nodes(&r.ak, r.ppp), "A Nested Section").is_empty());
}

#[test]
fn active_toc_change_auto_expands_ancestors() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    let plain = Scene::reading(index, 0);
    let r = h.warm(&plain, 4);
    assert!(by_label(&nodes(&r.ak, r.ppp), "First Section").is_empty());

    let mut with_active = Scene::reading(index, 0);
    with_active.active_toc = Some("1.1");
    let r = h.frame(Vec::new(), &with_active);
    let list = nodes(&r.ak, r.ppp);
    let second = only_button(&list, "Second Section").clone();
    let first = only_button(&list, "First Section").clone();
    assert_eq!(second.toggled, Some(accesskit::Toggled::True));
    assert_eq!(first.toggled, Some(accesskit::Toggled::False));
}

#[test]
fn fullscreen_stays_between_speech_and_settings_at_minimum_width() {
    use crate::tts::Playback;
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    for language in [Language::De, Language::En, Language::Fr, Language::Es] {
        let mut h = Harness::new(360., 420.);
        h.prefs.sidebar_open = false;
        h.i18n = I18n::load(LanguagePref::System, language);
        for playback in [
            Playback::Idle,
            Playback::Loading,
            Playback::Playing,
            Playback::Paused,
        ] {
            h.chrome.speech.playback = playback;
            let r = h.warm(&scene, 4);
            let list = nodes(&r.ak, r.ppp);
            let rect = |key| only_button(&list, &h.i18n.tr(key)).rect.unwrap();
            let speak = rect(if playback == Playback::Idle {
                "header.read_aloud"
            } else {
                "header.stop"
            });
            let full = rect("fullscreen.button");
            let settings = rect("header.settings_tooltip");
            assert!(
                speak.right() <= full.left()
                    && full.right() <= settings.left()
                    && settings.right() <= 360.5,
                "{language:?} {playback:?}: {speak:?} {full:?} {settings:?}"
            );
            assert_eq!(
                h.click(&scene, full.center()).actions,
                vec![Action::ToggleFullscreen]
            );
        }
    }
}

#[test]
fn header_navigation_buttons_and_settings_entry() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    let scene0 = Scene::reading(index, 0);
    let r = h.warm(&scene0, 4);
    let list = nodes(&r.ak, r.ppp);
    let prev = only_button(&list, "Previous chapter").clone();
    let next = only_button(&list, "Next chapter").clone();
    assert!(prev.disabled, "previous disabled on first chapter");
    assert!(!next.disabled);
    let r = h.click(&scene0, node_center(&next));
    assert_eq!(r.actions, vec![Action::NextChapter]);

    let scene1 = Scene::reading(index, 1);
    let r = h.frame(Vec::new(), &scene1);
    let list = nodes(&r.ak, r.ppp);
    let prev = only_button(&list, "Previous chapter").clone();
    let next = only_button(&list, "Next chapter").clone();
    assert!(!prev.disabled);
    assert!(next.disabled, "next disabled on last chapter");
    let r = h.click(&scene1, node_center(&prev));
    assert_eq!(r.actions, vec![Action::PrevChapter]);

    let r = h.frame(Vec::new(), &scene1);
    let open = only_button(&nodes(&r.ak, r.ppp), "Open").clone();
    let r = h.click(&scene1, node_center(&open));
    assert_eq!(r.actions, vec![Action::OpenDialog]);

    let r = h.frame(Vec::new(), &scene1);
    let contents = only_button(&nodes(&r.ak, r.ppp), "Contents").clone();
    let r = h.click(&scene1, node_center(&contents));
    assert_eq!(r.actions, vec![Action::ToggleSidebar]);

    let r = h.frame(Vec::new(), &scene1);
    let settings_button = only_button(&nodes(&r.ak, r.ppp), "Reading settings").clone();
    let r = h.click(&scene1, node_center(&settings_button));
    assert!(
        h.chrome.settings_open(),
        "settings button opens the settings window; actions: {:?}",
        r.actions
    );
    assert!(r.actions.is_empty());
}

#[test]
fn header_settings_button_is_a_painted_gear_in_every_language() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    let labels = [
        (Language::De, "Leseeinstellungen"),
        (Language::En, "Reading settings"),
        (Language::Fr, "Paramètres de lecture"),
        (Language::Es, "Ajustes de lectura"),
    ];
    fn gear_marks(shapes: &[egui::epaint::ClippedShape], rect: Rect) -> (usize, usize) {
        fn walk(shape: &Shape, rect: Rect, circles: &mut usize, segments: &mut usize) {
            match shape {
                Shape::Circle(circle) if rect.contains(circle.center) => *circles += 1,
                Shape::LineSegment { points, .. } if points.iter().all(|p| rect.contains(*p)) => {
                    *segments += 1;
                }
                Shape::Vec(inner) => {
                    for shape in inner {
                        walk(shape, rect, circles, segments);
                    }
                }
                _ => {}
            }
        }
        let (mut circles, mut segments) = (0, 0);
        for clipped in shapes {
            walk(&clipped.shape, rect, &mut circles, &mut segments);
        }
        (circles, segments)
    }

    for (language, label) in labels {
        let mut h = Harness::new(1000.0, 720.0);
        h.i18n = I18n::load(LanguagePref::System, language);
        let r = h.warm(&scene, 3);
        let list = nodes(&r.ak, r.ppp);
        let settings = only_button(&list, label).clone();
        let rect = settings.rect.expect("settings button bounds");
        assert!((rect.width() - 32.0).abs() < 0.5);
        assert!((rect.height() - 32.0).abs() < 0.5);
        assert!(
            !text_shapes(&r.shapes)
                .iter()
                .any(|t| t.text == "Aa" && t.rect.intersects(rect)),
            "{language:?}: header must not draw the old Aa glyph"
        );
        if language == Language::En {
            let (circles, segments) = gear_marks(&r.shapes, rect);
            assert!(
                circles >= 2 && segments >= 8,
                "settings button must paint a gear ({circles} circles, {segments} segments)"
            );
        }
        let r = h.click(&scene, rect.center());
        assert!(
            h.chrome.settings_open(),
            "{language:?}: gear opens the settings window"
        );
        assert!(r.actions.is_empty());
    }
}

#[test]
fn single_chapter_without_toc_still_has_bookmark_access() {
    let mut index = sample_book().index;
    index.chapters.truncate(1);
    index.toc = None;
    let mut h = Harness::new(1000.0, 720.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(&index, 0);
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    assert!(!by_label(&list, "Contents").is_empty());
    assert!(by_label(&list, "Previous chapter").is_empty());
    assert!(by_label(&list, "Next chapter").is_empty());
    let call = r.reader_calls.last().unwrap();
    assert!(
        (call.max_rect.width() - 1000.0).abs() < 0.5,
        "no sidebar margin without TOC: {:?}",
        call.max_rect
    );
}

#[test]
fn settings_page_edits_reset_and_closes() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 1500.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let r = h.warm(&scene, 3);
    let aa = header_settings_button(&nodes(&r.ak, r.ppp));
    let _ = h.click(&scene, node_center(&aa));
    assert!(h.chrome.settings_open());

    // The settings page replaces header, sidebar and reader entirely.
    let r = h.warm(&scene, 3);
    assert!(
        r.reader_calls.is_empty(),
        "reader callback is not invoked while the settings page is open"
    );
    let list = nodes(&r.ak, r.ppp);
    assert!(
        by_label(&list, "Open").is_empty(),
        "header is not drawn under the settings page"
    );
    for label in [
        "Reading settings",
        "Back",
        "Reset",
        "Appearance",
        "Typography",
        "Keyboard shortcuts",
        "Color scheme",
        "System",
        "Light",
        "Dark",
        "OLED",
        "Sepia",
        "Language",
        "Deutsch",
        "Book colors",
        "Background",
        "Text color",
        "Theme background",
        "Theme text color",
    ] {
        assert!(has_text(&list, label), "missing settings label {label:?}");
    }
    let texts = text_shapes(&r.shapes);
    assert!(
        texts.iter().any(|t| t.text == "Reading settings"),
        "page title drawn"
    );
    // Typography controls live on their own category page.
    let top = |text| texts.iter().find(|t| t.text == text).unwrap().rect.top();
    assert!(top("Language") < top("Color scheme"));
    assert!(top("Color scheme") < top("Highlight color"));
    assert!(by_label(&list, "Sans Serif").is_empty());
    assert!(by_label(&list, "Font size").is_empty());

    // Theme -> Dark.
    let dark = only_button(&list, "Dark").clone();
    let r = h.click(&scene, node_center(&dark));
    let prefs = set_pref_action(&r.actions).expect("SetPreferences for theme");
    assert_eq!(prefs.theme, ThemePref::Dark);
    assert_eq!(prefs.font_size, 20.0);
    h.prefs.theme = ThemePref::Dark;

    // Language -> Deutsch.
    let r = h.frame(Vec::new(), &scene);
    let de = only_button(&nodes(&r.ak, r.ppp), "Deutsch").clone();
    let r = h.click(&scene, node_center(&de));
    let prefs = set_pref_action(&r.actions).expect("SetPreferences for language");
    assert_eq!(prefs.language, LanguagePref::De);
    assert_eq!(prefs.theme, ThemePref::Dark);
    h.prefs.language = LanguagePref::De;

    // Switch category -> Typography.
    h.chrome.system_fonts = vec!["Arial".to_owned(), "Georgia".to_owned()];
    h.prefs.cover_width = 255.;
    let r = h.frame(Vec::new(), &scene);
    let typography = only_button(&nodes(&r.ak, r.ppp), "Typography").clone();
    let r = h.click(&scene, node_center(&typography));
    assert!(r.reader_calls.is_empty());
    assert!(
        set_pref_action(&r.actions).is_none(),
        "opening typography must preserve the cover size"
    );
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    for label in [
        "Reading font",
        "Serif",
        "Font size",
        "Line height",
        "Page layout",
        "Maximum column width",
        "Inner margin",
        "Cover size",
        "Text layout",
        "Justify text",
        "Hyphenation",
        "Paragraph spacing",
        "Letter spacing",
        "Reading mode",
        "Scroll",
        "Single page",
        "Two pages",
        "Switch chapters automatically",
        "Back",
        "Reset",
    ] {
        assert!(has_text(&list, label), "missing typography label {label:?}");
    }

    let _ = h.click(&scene, node_center(only_combo(&list)));
    let r = h.warm(&scene, 2);
    let font = only_button(&nodes(&r.ak, r.ppp), "Georgia").clone();
    let r = h.click(&scene, node_center(&font));
    let prefs = set_pref_action(&r.actions).expect("SetPreferences for font");
    assert_eq!(prefs.system_font.as_deref(), Some("Georgia"));
    assert_eq!(prefs.reading_font, ReadingFont::Serif);
    assert_eq!(prefs.theme, ThemePref::Dark);
    h.prefs.system_font = prefs.system_font.clone();

    // Sliders in order: font size, line height, column width, margin, cover
    // size, paragraph spacing and letter spacing.
    let r = h.frame(Vec::new(), &scene);
    let sliders = sorted_sliders(&nodes(&r.ak, r.ppp));
    assert_eq!(sliders.len(), 7);
    assert_eq!(Preferences::default().cover_width, 160.0);
    let font_rect = sliders[0].rect.unwrap();
    let r = h.click(&scene, pos2(font_rect.right() - 1.0, font_rect.center().y));
    let prefs = set_pref_action(&r.actions).expect("SetPreferences from font size slider");
    assert!(
        prefs.font_size > 25.0 && prefs.font_size <= 40.0,
        "font size after right click: {}",
        prefs.font_size
    );
    assert_eq!(prefs.theme, ThemePref::Dark);

    let r = h.frame(Vec::new(), &scene);
    let sliders = sorted_sliders(&nodes(&r.ak, r.ppp));
    let font_rect = sliders[0].rect.unwrap();
    let r = h.click(&scene, pos2(font_rect.left() + 1.0, font_rect.center().y));
    let prefs = set_pref_action(&r.actions).expect("SetPreferences from font size slider");
    assert!(
        prefs.font_size < 15.0 && prefs.font_size >= 12.0,
        "font size after left click: {}",
        prefs.font_size
    );

    // Cover size slider, 100..=260 px.
    let r = h.frame(Vec::new(), &scene);
    let sliders = sorted_sliders(&nodes(&r.ak, r.ppp));
    let cover_rect = sliders[4].rect.unwrap();
    let r = h.click(
        &scene,
        pos2(cover_rect.right() - 1.0, cover_rect.center().y),
    );
    let prefs = set_pref_action(&r.actions).expect("SetPreferences from cover size slider");
    assert!(
        prefs.cover_width >= 240.0 && prefs.cover_width <= 260.0,
        "cover size after right click: {}",
        prefs.cover_width
    );
    let r = h.frame(Vec::new(), &scene);
    let sliders = sorted_sliders(&nodes(&r.ak, r.ppp));
    let cover_rect = sliders[4].rect.unwrap();
    let r = h.click(&scene, pos2(cover_rect.left() + 1.0, cover_rect.center().y));
    let prefs = set_pref_action(&r.actions).expect("SetPreferences from cover size slider");
    assert!(
        prefs.cover_width >= 100.0 && prefs.cover_width <= 120.0,
        "cover size after left click: {}",
        prefs.cover_width
    );

    // Reset emits ResetPreferences.
    let r = h.frame(Vec::new(), &scene);
    let reset = only_button(&nodes(&r.ak, r.ppp), "Reset").clone();
    let r = h.click(&scene, node_center(&reset));
    assert_eq!(r.actions, vec![Action::ResetPreferences]);
    assert!(h.chrome.settings_open(), "reset keeps the page open");

    // Back returns to the reader.
    let r = h.frame(Vec::new(), &scene);
    let back = only_button(&nodes(&r.ak, r.ppp), "Back").clone();
    let r = h.click(&scene, node_center(&back));
    assert!(!h.chrome.settings_open());
    assert!(r.actions.contains(&Action::CloseSettings));
    let r = h.frame(Vec::new(), &scene);
    assert!(
        r.reader_calls.last().unwrap().input_enabled,
        "reader input returns after leaving the settings page"
    );

    // Reopen, then Escape closes settings and re-enables reader input.
    let r = h.frame(Vec::new(), &scene);
    let aa = header_settings_button(&nodes(&r.ak, r.ppp));
    let _ = h.click(&scene, node_center(&aa));
    assert!(h.chrome.settings_open());
    let _ = h.warm(&scene, 2);
    let r = h.frame(key_events(Key::Escape), &scene);
    assert_eq!(r.actions, vec![Action::CloseSettings]);
    assert!(!h.chrome.settings_open());
    let r = h.frame(Vec::new(), &scene);
    assert!(r.reader_calls.last().unwrap().input_enabled);
    let list = nodes(&r.ak, r.ppp);
    assert!(by_label(&list, "Back").is_empty());
}

#[test]
fn narrow_overlay_closes_on_scrim_selection_and_escape() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(640.0, 700.0);
    let scene = Scene::reading(index, 0);
    let r = h.warm(&scene, 4);

    // Reader keeps the full width; keyboard input is disabled while overlay is open.
    let call = r.reader_calls.last().unwrap();
    assert!(!call.input_enabled, "reader input disabled under overlay");
    assert!(
        (call.max_rect.width() - 640.0).abs() < 0.5,
        "overlay keeps reader full width: {:?}",
        call.max_rect
    );
    let list = nodes(&r.ak, r.ppp);
    let ch2 = only_button(&list, "Chapter 2: The Second Chapter").clone();
    assert!(
        ch2.rect.unwrap().right() <= 260.0 + 1.0,
        "overlay stays within sidebar width: {:?}",
        ch2.rect
    );

    // Clicking the scrim right of the sidebar closes the overlay.
    let r = h.click(&scene, pos2(600.0, 400.0));
    assert_eq!(r.actions, vec![Action::CloseSidebar]);
    h.prefs.sidebar_open = false;
    let r = h.frame(Vec::new(), &scene);
    assert!(r.reader_calls.last().unwrap().input_enabled);
    assert!(by_label(&nodes(&r.ak, r.ppp), "Chapter 2: The Second Chapter").is_empty());

    // Reopen: selecting a target emits Jump and CloseSidebar.
    h.prefs.sidebar_open = true;
    let r = h.warm(&scene, 4);
    let ch2 = only_button(&nodes(&r.ak, r.ppp), "Chapter 2: The Second Chapter").clone();
    let r = h.click(&scene, node_center(&ch2));
    assert_eq!(
        r.actions,
        vec![
            Action::Jump(Target::new(sample::SAMPLE_CHAPTER_2, None)),
            Action::CloseSidebar
        ]
    );
    h.prefs.sidebar_open = false;
    let _ = h.frame(Vec::new(), &scene);

    // Escape closes the overlay.
    h.prefs.sidebar_open = true;
    let r = h.warm(&scene, 4);
    // Focus lands on the overlay close button when the overlay opens.
    let focused = nodes(&r.ak, r.ppp).into_iter().find(|n| n.focused);
    assert!(
        focused.is_some_and(|n| n.label.as_deref() == Some("Close contents")),
        "overlay close button gets initial keyboard focus"
    );
    let r = h.frame(key_events(Key::Escape), &scene);
    assert_eq!(r.actions, vec![Action::CloseSidebar]);
    assert!(
        by_label(&nodes(&r.ak, r.ppp), "Chapter 2: The Second Chapter").is_empty(),
        "overlay hidden on the Escape frame"
    );
    h.prefs.sidebar_open = false;
    let r = h.frame(Vec::new(), &scene);
    assert!(r.reader_calls.last().unwrap().input_enabled);
}

#[test]
fn escape_closes_settings_before_overlay() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(640.0, 700.0);
    let scene = Scene::reading(index, 0);
    let r = h.warm(&scene, 4);
    // Header button is not covered by the overlay below the header.
    let aa = header_settings_button(&nodes(&r.ak, r.ppp));
    let _ = h.click(&scene, node_center(&aa));
    assert!(h.chrome.settings_open());
    let _ = h.warm(&scene, 3);

    // First Escape closes only the settings window.
    let r = h.frame(key_events(Key::Escape), &scene);
    assert_eq!(r.actions, vec![Action::CloseSettings]);
    assert!(!h.chrome.settings_open());
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let ch2 = only_button(&list, "Chapter 2: The Second Chapter");
    assert!(ch2.rect.is_some());
    assert!(!r.reader_calls.last().unwrap().input_enabled);

    // Second Escape closes the overlay.
    let r = h.frame(key_events(Key::Escape), &scene);
    assert_eq!(r.actions, vec![Action::CloseSidebar]);
}

#[test]
fn docked_sidebar_resizes_and_follows_external_prefs() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    let scene = Scene::reading(index, 0);
    let r = h.warm(&scene, 4);
    let call = r.reader_calls.last().unwrap();
    assert!(
        (call.max_rect.width() - 740.0).abs() < 1.0,
        "{:?}",
        call.max_rect
    );

    let handle = only_labeled(&nodes(&r.ak, r.ppp), "Resize contents sidebar").clone();
    let handle_rect = handle.rect.unwrap();
    let start = handle_rect.center();
    let _ = h.frame(
        vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ],
        &scene,
    );
    let mid = start + vec2(20.0, 0.0);
    let mid_frame = h.frame(vec![Event::PointerMoved(mid)], &scene);
    let end = start + vec2(40.0, 0.0);
    let end_frame = h.frame(vec![Event::PointerMoved(end)], &scene);
    let release = h.frame(
        vec![Event::PointerButton {
            pos: end,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }],
        &scene,
    );
    let widths: Vec<f32> = mid_frame
        .actions
        .iter()
        .chain(end_frame.actions.iter())
        .chain(release.actions.iter())
        .filter_map(|a| match a {
            Action::SetSidebarWidth(w) => Some(*w),
            _ => None,
        })
        .collect();
    assert!(widths.contains(&300.0), "drag emits width 300: {widths:?}");

    // Coordinator applies the width -> reader narrows.
    h.prefs.sidebar_width = 300.0;
    let r = h.frame(Vec::new(), &scene);
    assert!(
        (r.reader_calls.last().unwrap().max_rect.width() - 700.0).abs() < 1.0,
        "{:?}",
        r.reader_calls.last().unwrap().max_rect
    );

    // External reset (e.g. ResetPreferences) restores the default width.
    h.prefs = Preferences::default();
    let r = h.frame(Vec::new(), &scene);
    assert!(
        (r.reader_calls.last().unwrap().max_rect.width() - 740.0).abs() < 1.0,
        "{:?}",
        r.reader_calls.last().unwrap().max_rect
    );

    // Keyboard focus on the handle: arrow keys resize in 10-point steps.
    let handle = only_labeled(&nodes(&r.ak, r.ppp), "Resize contents sidebar").clone();
    let _ = h.click(&scene, node_center(&handle));
    let r = h.frame(key_events(Key::ArrowRight), &scene);
    assert!(
        r.actions.contains(&Action::SetSidebarWidth(270.0)),
        "ArrowRight on focused handle: {:?}",
        r.actions
    );
}

#[test]
fn notice_toast_shows_retry_and_dismiss() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    h.prefs.sidebar_open = false;

    let notice = Notice::key(7, Severity::Warning, "notice.read_only_storage");
    let mut scene = Scene::reading(index, 0);
    scene.notice = Some(&notice);
    let r = h.warm(&scene, 5);
    let text = "The data folder is read-only. Settings and reading positions are kept for this session only.";
    assert!(
        text_shapes(&r.shapes).iter().any(|t| t.text == text),
        "notice text is drawn"
    );
    let list = nodes(&r.ak, r.ppp);
    assert!(
        by_label(&list, "Try again").is_empty(),
        "no retry without retry path"
    );
    let dismiss = only_button(&list, "Dismiss").clone();
    let r = h.click(&scene, node_center(&dismiss));
    assert_eq!(r.actions, vec![Action::DismissNotice]);

    // Error notice with retry path.
    let error =
        ReaderError::new(ErrorKind::MissingChapter).with_param("path", "OEBPS/missing.xhtml");
    let notice = Notice::error(8, error, Some(PathBuf::from("C:/books/broken.epub")));
    let mut scene = Scene::reading(index, 0);
    scene.notice = Some(&notice);
    let r = h.warm(&scene, 5);
    assert!(
        text_shapes(&r.shapes)
            .iter()
            .any(|t| t.text == "A chapter is missing from the EPUB: OEBPS/missing.xhtml"),
        "error notice text uses i18n.error"
    );
    let retry = only_button(&nodes(&r.ak, r.ppp), "Try again").clone();
    let r = h.click(&scene, node_center(&retry));
    assert_eq!(r.actions, vec![Action::Retry]);

    // Narrow window: long unbroken path wraps and stays inside the window.
    let mut narrow = Harness::new(360.0, 640.0);
    let error = ReaderError::file_not_found(
        "C:/sehr/langer/Pfad/ohne/Leerzeichen/der/umbrochen/werden/muss/kapitel.xhtml",
    );
    let notice = Notice::error(9, error, None);
    let mut scene_n = Scene::reading(index, 0);
    scene_n.notice = Some(&notice);
    let r = narrow.warm(&scene_n, 6);
    let texts = text_shapes(&r.shapes);
    let message = texts
        .iter()
        .find(|t| t.text.starts_with("The file was not found"))
        .expect("error text drawn");
    assert!(
        message.rect.left() >= 0.0 && message.rect.right() <= 360.5,
        "toast respects window bounds: {:?}",
        message.rect
    );
    assert!(message.rows > 1, "long path wraps: {} rows", message.rows);
}

#[test]
fn keyboard_focus_and_activation() {
    // Start: Tab focuses the primary button, Enter activates it.
    let mut h = Harness::new(1000.0, 720.0);
    let scene = Scene::start();
    let _ = h.warm(&scene, 3);
    let r = h.frame(key_events(Key::Tab), &scene);
    let list = nodes(&r.ak, r.ppp);
    let focused = list.iter().find(|n| n.focused).expect("focus after Tab");
    assert_eq!(focused.label.as_deref(), Some("Open EPUB"));
    let r = h.frame(key_events(Key::Enter), &scene);
    assert_eq!(r.actions, vec![Action::OpenDialog]);

    // Overlay: initial focus is the close button; Tab crosses both tabs to the first TOC
    // row, which shows an accent focus ring; Enter jumps.
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(640.0, 700.0);
    let scene = Scene::reading(index, 0);
    // Wait longer than the Area fade-in (0.2 s) so focus colours are opaque.
    let r = h.warm(&scene, 16);
    let focused = nodes(&r.ak, r.ppp)
        .into_iter()
        .find(|n| n.focused)
        .expect("overlay close button focused");
    assert_eq!(focused.label.as_deref(), Some("Close contents"));
    for tab in ["Table of contents", "Bookmarks"] {
        let r = h.frame(key_events(Key::Tab), &scene);
        assert!(nodes(&r.ak, r.ppp)
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(tab)));
    }
    let r = h.frame(key_events(Key::Tab), &scene);
    let list = nodes(&r.ak, r.ppp);
    let focused = list
        .iter()
        .find(|n| n.focused)
        .expect("a TOC row gets focus after the close button");
    assert_eq!(
        focused.label.as_deref(),
        Some("Chapter 1: The Beginning"),
        "focus order after the close button"
    );
    let row_rect = focused.rect.unwrap();
    let accent = Palette::light().accent;
    assert!(
        rect_strokes(&r.shapes).iter().any(|(rect, stroke)| {
            stroke.color == accent
                && rect.center().y >= row_rect.top() - 2.0
                && rect.center().y <= row_rect.bottom() + 2.0
        }),
        "focused TOC row draws a visible accent focus ring"
    );
    let r = h.frame(key_events(Key::Enter), &scene);
    assert_eq!(
        r.actions,
        vec![
            Action::Jump(Target::new(sample::SAMPLE_CHAPTER_1, None)),
            Action::CloseSidebar
        ]
    );
}

#[test]
fn loading_and_open_error_views() {
    let mut h = Harness::new(900.0, 700.0);
    let scene = Scene::loading("Mein Buch.epub");
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "Opening Mein Buch.epub…"));
    assert!(list
        .iter()
        .any(|n| n.role == accesskit::Role::ProgressIndicator));

    let error = ReaderError::file_not_found("C:/missing/book.epub");
    let scene = Scene::open_error(&error);
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "Could not open the book"));
    assert!(has_text(
        &list,
        "The file was not found: C:/missing/book.epub"
    ));
    let retry = only_button(&list, "Try again").clone();
    let r = h.click(&scene, node_center(&retry));
    assert_eq!(r.actions, vec![Action::Retry]);

    let r = h.frame(Vec::new(), &scene);
    let open = only_button(&nodes(&r.ak, r.ppp), "Open another file").clone();
    let r = h.click(&scene, node_center(&open));
    assert_eq!(r.actions, vec![Action::OpenDialog]);

    // Narrow window: a long error message wraps inside the window and Retry
    // stays reachable.
    let mut narrow = Harness::new(360.0, 640.0);
    let error = ReaderError::file_not_found(
        "C:/sehr/langer/Pfad/ohne/Leerzeichen/der/umbrochen/werden/muss/kapitel.xhtml",
    );
    let scene = Scene::open_error(&error);
    let r = narrow.warm(&scene, 3);
    let texts = text_shapes(&r.shapes);
    let msg = texts
        .iter()
        .find(|t| t.text.starts_with("The file was not found"))
        .expect("error message drawn");
    assert!(
        msg.rect.left() >= 0.0 && msg.rect.right() <= 360.5,
        "error text stays inside the window: {:?}",
        msg.rect
    );
    assert!(msg.rows > 1, "long path wraps: {} rows", msg.rows);
    let retry = only_button(&nodes(&r.ak, r.ppp), "Try again").clone();
    assert!(retry.rect.is_some());
}

#[test]
fn reader_callback_arguments_and_output_mapping() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    h.prefs.sidebar_open = false;
    let target = Target::new("x.xhtml", Some("a".into()));
    h.reader_output = ReaderOutput {
        link_clicked: Some(target.clone()),
        prev_clicked: true,
        next_clicked: true,
        auto_scroll_finished: false,
        anchor_missing: true,
        position_reset: true,
    };
    let mut scene = Scene::reading(index, 0);
    scene.busy = true;
    let r = h.warm(&scene, 3);
    let call = r.reader_calls.last().unwrap();
    assert!(!call.has_prev);
    assert!(call.has_next);
    assert!(call.input_enabled);
    assert_eq!(call.texts.prev_chapter, "Previous chapter");
    assert_eq!(call.texts.next_chapter, "Next chapter");
    assert_eq!(call.texts.end_of_book, "End of book");
    assert_eq!(call.texts.image_unavailable, "Image unavailable");
    assert_eq!(
        r.actions,
        vec![
            Action::Jump(target),
            Action::PrevChapter,
            Action::NextChapter,
            Action::AnchorMissing,
            Action::PositionReset
        ]
    );
    let list = nodes(&r.ak, r.ppp);
    assert!(
        list.iter().any(|n| n.label.as_deref() == Some("Loading…")
            && n.role == accesskit::Role::ProgressIndicator),
        "busy spinner is labelled"
    );

    let scene1 = Scene::reading(index, 1);
    let r = h.frame(Vec::new(), &scene1);
    let call = r.reader_calls.last().unwrap();
    assert!(call.has_prev);
    assert!(!call.has_next);

    // Dropping a file while reading still opens it.
    let dropped = h.frame_with_files(
        Vec::new(),
        &scene1,
        vec![PathBuf::from("D:/books/next.epub")],
        Vec::new(),
    );
    assert!(dropped
        .actions
        .contains(&Action::OpenPath(PathBuf::from("D:/books/next.epub"))));
}

#[test]
fn escape_without_open_overlay_or_settings_is_harmless() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    let r = h.frame(key_events(Key::Escape), &scene);
    assert!(r.actions.is_empty());
}

#[test]
fn light_and_dark_palettes_render_without_hardcoded_focus_colors() {
    // Smoke check: the header and active TOC use the supplied palette colours.
    let book = sample_book();
    let index = &book.index;
    for (name, palette) in [
        ("light", Palette::light()),
        ("dark", Palette::dark()),
        ("oled", Palette::oled()),
    ] {
        let mut h = Harness::new(1000.0, 720.0);
        h.palette = palette;
        palette.apply(&h.ctx);
        let scene = Scene::reading(index, 0).with_active_toc("0");
        let r = h.warm(&scene, 4);
        let rects = filled_rects(&r.shapes);
        assert!(
            rects.iter().any(|(_, fill)| *fill == palette.selection),
            "{name}: active TOC row uses palette.selection"
        );
        assert!(
            rects.iter().any(|(_, fill)| *fill == palette.bg),
            "{name}: central panel uses palette.bg"
        );
        assert!(
            rects.iter().any(|(_, fill)| *fill == palette.panel),
            "{name}: header/sidebar use palette.panel"
        );
        let r = h.frame(Vec::new(), &Scene::reading(index, 0).with_active_toc("0"));
        assert!(r.actions.is_empty());
    }
}

#[test]
fn library_button_is_reachable_in_every_header_phase() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);

    let reading = Scene::reading(index, 0);
    let r = h.warm(&reading, 3);
    let library = only_button(&nodes(&r.ak, r.ppp), "Library").clone();
    let r = h.click(&reading, node_center(&library));
    assert_eq!(r.actions, vec![Action::Library]);

    let loading = Scene::loading("Buch.epub");
    let r = h.warm(&loading, 3);
    let library = only_button(&nodes(&r.ak, r.ppp), "Library").clone();
    let r = h.click(&loading, node_center(&library));
    assert_eq!(r.actions, vec![Action::Library]);

    let error = ReaderError::file_not_found("C:/missing/book.epub");
    let open_error = Scene::open_error(&error);
    let r = h.warm(&open_error, 3);
    let library = only_button(&nodes(&r.ak, r.ppp), "Library").clone();
    let r = h.click(&open_error, node_center(&library));
    assert_eq!(r.actions, vec![Action::Library]);
}

#[test]
fn open_settings_opens_window_and_settings_only_draw_works_for_shelf() {
    // Chrome::open_settings before Chrome::show (start view / shelf path).
    let mut h = Harness::new(900.0, 700.0);
    let scene = Scene::start();
    let _ = h.warm(&scene, 3);
    h.chrome.open_settings();
    assert!(h.chrome.settings_open());
    let r = h.warm(&scene, 3);
    assert!(
        text_shapes(&r.shapes)
            .iter()
            .any(|t| t.text == "Reading settings"),
        "settings window is drawn although no header is shown"
    );
    let r = h.frame(key_events(Key::Escape), &scene);
    assert_eq!(r.actions, vec![Action::CloseSettings]);
    assert!(!h.chrome.settings_open());

    // Standalone settings-only draw for a shelf drawn by the coordinator.
    let ctx = egui::Context::default();
    let prefs = Preferences::default();
    let i18n = I18n::load(LanguagePref::En, Language::En);
    let palette = Palette::light();
    let mut chrome = Chrome::new();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0));

    // Without open_settings nothing is drawn.
    let mut actions = Vec::new();
    let mut open = true;
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| {
            let state = ChromeState {
                prefs: &prefs,
                i18n: &i18n,
                palette: &palette,
                phase: Phase::Start,
                busy: false,
                notice: None,
                active_toc: None,
            };
            open = chrome.show_settings_only(ui, &state, &mut actions);
        },
    );
    out.textures_delta.clear();
    assert!(!open);
    assert!(actions.is_empty());

    // Shelf clicked its settings button: Chrome::open_settings + show_settings_only.
    // A new egui window may need a sizing frame before it paints its title.
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| {
            let state = ChromeState {
                prefs: &prefs,
                i18n: &i18n,
                palette: &palette,
                phase: Phase::Start,
                busy: false,
                notice: None,
                active_toc: None,
            };
            let mut ignored = Vec::new();
            let _ = chrome.show_settings_only(ui, &state, &mut ignored);
        },
    );
    out.textures_delta.clear();
    for attempt in 0..3 {
        let mut actions = Vec::new();
        let mut open = false;
        out = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let state = ChromeState {
                    prefs: &prefs,
                    i18n: &i18n,
                    palette: &palette,
                    phase: Phase::Start,
                    busy: false,
                    notice: None,
                    active_toc: None,
                };
                chrome.open_settings();
                open = chrome.show_settings_only(ui, &state, &mut actions);
            },
        );
        out.textures_delta.clear();
        assert!(open, "settings window open on the shelf");
        assert!(actions.is_empty());
        if attempt == 2 {
            assert!(
                text_shapes(&out.shapes)
                    .iter()
                    .any(|t| t.text == "Reading settings"),
                "settings window drawn by show_settings_only"
            );
        }
    }

    // Escape closes via show_settings_only and emits CloseSettings.
    let mut actions = Vec::new();
    let mut open = true;
    let mut out = ctx.run_ui(
        RawInput {
            screen_rect: Some(screen),
            events: key_events(Key::Escape),
            ..Default::default()
        },
        |ui| {
            let state = ChromeState {
                prefs: &prefs,
                i18n: &i18n,
                palette: &palette,
                phase: Phase::Start,
                busy: false,
                notice: None,
                active_toc: None,
            };
            open = chrome.show_settings_only(ui, &state, &mut actions);
        },
    );
    out.textures_delta.clear();
    assert!(!open);
    assert_eq!(actions, vec![Action::CloseSettings]);
    assert!(!chrome.settings_open());
}

#[test]
fn chrome_show_routes_settings_page_without_reading_underneath() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.open_settings();

    let r = h.frame(Vec::new(), &scene);
    assert!(
        r.reader_calls.is_empty(),
        "Chrome::show must not invoke the reader while the settings page is open"
    );
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "Reading settings"));
    assert_eq!(by_label(&list, "Back").len(), 1);
    assert!(
        by_label(&list, "Open").is_empty(),
        "header hidden under page"
    );
    assert!(only_button(&list, "Appearance").rect.is_some());

    // Switching category keeps the reader out of the frame as well.
    let keyboard = only_button(&list, "Keyboard shortcuts").clone();
    let r = h.click(&scene, node_center(&keyboard));
    assert!(r.reader_calls.is_empty());
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "Keyboard shortcuts"));
    assert!(has_text(&list, "Add shortcut"));

    // Escape closes the page and lets the normal view (reader) resume.
    let r = h.frame(key_events(Key::Escape), &scene);
    assert_eq!(r.actions, vec![Action::CloseSettings]);
    assert!(!h.chrome.settings_open());
    assert!(!r.reader_calls.is_empty(), "reader resumes after Escape");
    assert!(r.reader_calls.last().unwrap().input_enabled);
}

#[test]
fn settings_window_offers_oled_theme() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    let scene = Scene::reading(index, 0);
    let r = h.warm(&scene, 3);
    let aa = header_settings_button(&nodes(&r.ak, r.ppp));
    let _ = h.click(&scene, node_center(&aa));
    assert!(h.chrome.settings_open());

    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    let oled = only_button(&list, "OLED").clone();
    let r = h.click(&scene, node_center(&oled));
    let prefs = set_pref_action(&r.actions).expect("SetPreferences for OLED");
    assert_eq!(prefs.theme, ThemePref::Oled);
    assert_eq!(prefs.keyboard, Preferences::default().keyboard);
    assert_eq!(prefs.font_size, 20.0);
}

#[test]
fn settings_page_is_responsive_on_narrow_windows() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(400.0, 1600.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let r = h.warm(&scene, 3);
    let aa = header_settings_button(&nodes(&r.ak, r.ppp));
    let _ = h.click(&scene, node_center(&aa));
    assert!(h.chrome.settings_open());

    let r = h.warm(&scene, 3);
    assert!(r.reader_calls.is_empty());
    let list = nodes(&r.ak, r.ppp);
    for label in [
        "Reading settings",
        "Back",
        "Reset",
        "Appearance",
        "Typography",
        "Keyboard shortcuts",
        "Color scheme",
        "Sepia",
        "Book colors",
        "Theme background",
        "Theme text color",
        "Language",
    ] {
        assert!(has_text(&list, label), "missing narrow label {label:?}");
    }
    for node in &list {
        if let Some(rect) = node.rect {
            assert!(
                rect.left() >= -0.5 && rect.right() <= 400.5,
                "settings control {:?} exceeds narrow window: {rect:?}",
                node.label
            );
        }
    }

    // Category tabs switch the page on narrow windows too.
    let typography = only_button(&list, "Typography").clone();
    let _ = h.click(&scene, node_center(&typography));
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    for label in [
        "Reading font",
        "Serif",
        "Font size",
        "Line height",
        "Page layout",
        "Maximum column width",
        "Inner margin",
        "Cover size",
        "Text layout",
        "Justify text",
        "Hyphenation",
        "Paragraph spacing",
        "Letter spacing",
        "Reading mode",
        "Scroll",
        "Single page",
        "Two pages",
        "Switch chapters automatically",
    ] {
        assert!(has_text(&list, label), "missing narrow label {label:?}");
    }
    let sliders = sorted_sliders(&list);
    assert_eq!(sliders.len(), 7);
    for slider in &sliders {
        let rect = slider.rect.unwrap();
        assert!(
            rect.left() >= -0.5 && rect.right() <= 400.5,
            "slider exceeds narrow window: {rect:?}"
        );
    }
    for node in &list {
        if let Some(rect) = node.rect {
            assert!(
                rect.left() >= -0.5 && rect.right() <= 400.5,
                "typography control {:?} exceeds narrow window: {rect:?}",
                node.label
            );
        }
    }

    // The cover size slider is live on narrow windows as well.
    let cover_rect = sliders[4].rect.unwrap();
    let r = h.click(
        &scene,
        pos2(cover_rect.right() - 1.0, cover_rect.center().y),
    );
    let prefs = set_pref_action(&r.actions).expect("SetPreferences from cover size slider");
    assert!(prefs.cover_width >= 240.0 && prefs.cover_width <= 260.0);

    // Back closes the page.
    let r = h.frame(Vec::new(), &scene);
    let back = only_button(&nodes(&r.ak, r.ppp), "Back").clone();
    let r = h.click(&scene, node_center(&back));
    assert!(!h.chrome.settings_open());
    assert!(r.actions.contains(&Action::CloseSettings));
}

// ---------------------------------------------------------------------------
// Step 2: horizontal settings bar, highlight colour, read aloud, dictionary
// ---------------------------------------------------------------------------

fn voice(id: &str, language: &str, name: &str) -> Voice {
    Voice {
        id: id.to_owned(),
        language: language.to_owned(),
        name: name.to_owned(),
        path: PathBuf::from(format!("C:/app/tts/languages/{id}.safetensors")),
    }
}

/// Text inputs in reading order (top to bottom, then left to right).
fn text_inputs(list: &[AkNode]) -> Vec<AkNode> {
    let mut out: Vec<AkNode> = list
        .iter()
        .filter(|n| n.role == accesskit::Role::TextInput && n.rect.is_some())
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        let ra = a.rect.unwrap();
        let rb = b.rect.unwrap();
        ra.top()
            .partial_cmp(&rb.top())
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                ra.left()
                    .partial_cmp(&rb.left())
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    out
}

fn click_settings_tab(h: &mut Harness, scene: &Scene<'_>, label: &str) -> FrameResult {
    let r = h.frame(Vec::new(), scene);
    let button = only_button(&nodes(&r.ak, r.ppp), label).clone();
    h.click(scene, node_center(&button))
}

#[test]
fn settings_bar_is_single_horizontal_navigation_on_all_widths() {
    for (width, height) in [(1600., 900.), (1100.0, 760.0), (400.0, 760.0)] {
        let book = sample_book();
        let index = &book.index;
        let mut h = Harness::new(width, height);
        h.prefs.sidebar_open = false;
        let scene = Scene::reading(index, 0);
        let _ = h.warm(&scene, 3);
        h.chrome.open_settings();
        let r = h.warm(&scene, 4);
        let list = nodes(&r.ak, r.ppp);
        for label in [
            "Reading settings",
            "Back",
            "Reset",
            "Appearance",
            "Typography",
            "Keyboard shortcuts",
            "Read aloud",
        ] {
            assert!(has_text(&list, label), "{width}: missing {label:?}");
        }
        // Tabs share the action row on wide screens and wrap on small ones.
        let back = only_button(&list, "Back");
        let reset = only_button(&list, "Reset");
        let back_rect = back.rect.unwrap();
        let reset_rect = reset.rect.unwrap();
        assert!((back_rect.center().y - reset_rect.center().y).abs() < 2.0);
        assert!(back_rect.right() < reset_rect.left());
        assert!(
            (reset_rect.center().x - width * 0.5).abs() < 2.0,
            "{width}: {reset_rect:?}"
        );
        let mut last_x = -1.0;
        let mut tab_tops = Vec::new();
        for tab in [
            "Appearance",
            "Typography",
            "Keyboard shortcuts",
            "Read aloud",
        ] {
            let node = only_button(&list, tab);
            let rect = node.rect.unwrap();
            assert!(
                rect.left() >= -0.5 && rect.right() <= width + 0.5,
                "{width}: tab {tab:?} exceeds window: {rect:?}"
            );
            if width >= 1600.0 {
                assert!((rect.center().y - back_rect.center().y).abs() < 2.0);
                assert!(rect.left() > back_rect.right() && rect.right() < reset_rect.left());
            } else {
                assert!(rect.top() >= back_rect.bottom() - 2.0);
            }
            tab_tops.push(rect.top());
            if (rect.top() - *tab_tops.first().unwrap()).abs() < 1.0 {
                assert!(rect.left() > last_x, "{width}: tabs keep their order");
            }
            last_x = rect.left();
        }
        // All four categories stay available without a separate dictionary tab.
        assert!(by_label(&list, "Dictionary").is_empty());
        if width > 900.0 {
            let first = tab_tops.first().unwrap();
            assert!(tab_tops.iter().all(|top| (top - first).abs() < 1.0));
        }
    }
}

#[test]
fn highlight_color_defaults_hex_preview_and_theme_default() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.open_settings();
    let r = h.warm(&scene, 4);
    let list = nodes(&r.ak, r.ppp);
    for label in [
        "Highlight color",
        "Theme default",
        "Hex value",
        "Preview",
        "The stars are calling.",
    ] {
        assert!(has_text(&list, label), "missing {label:?}");
    }
    // Theme default preview draws the sentence with the palette's sentence fill.
    let default_palette = Palette::for_preferences(ThemeMode::Light, None);
    assert!(
        filled_rects(&r.shapes)
            .iter()
            .any(|(_, fill)| *fill == default_palette.sentence),
        "default sentence highlight is painted"
    );

    // A stored custom colour shows in the hex field and drives the live preview.
    let red = [0xFF, 0x00, 0x00];
    h.prefs.highlight_rgb = Some(red);
    h.palette = Palette::for_preferences(ThemeMode::Light, Some(red));
    h.palette.apply(&h.ctx);
    let r = h.frame(Vec::new(), &scene);
    let custom = Palette::for_preferences(ThemeMode::Light, Some(red));
    let texts = text_shapes(&r.shapes);
    assert!(
        texts.iter().any(|t| t.text == "#FF0000"),
        "hex field shows the stored colour"
    );
    assert!(
        filled_rects(&r.shapes)
            .iter()
            .any(|(_, fill)| *fill == custom.sentence),
        "preview uses the derived sentence colour"
    );
    assert_ne!(custom.sentence, default_palette.sentence);

    // "Theme default" clears the custom colour via SetPreferences.
    let default_button = only_button(&nodes(&r.ak, r.ppp), "Theme default").clone();
    let r = h.click(&scene, node_center(&default_button));
    let prefs = set_pref_action(&r.actions).expect("SetPreferences for theme default");
    assert_eq!(prefs.highlight_rgb, None);
    assert_eq!(prefs.theme, ThemePref::System);
    assert_eq!(prefs.font_size, 20.0);
}

#[test]
fn highlight_hex_input_accepts_valid_colors_and_rejects_invalid_ones() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.open_settings();
    let r = h.warm(&scene, 4);
    let inputs = text_inputs(&nodes(&r.ak, r.ppp));
    assert_eq!(inputs.len(), 1, "only the hex field is a text input");
    let hex_rect = inputs[0].rect.unwrap();
    let _ = h.click(&scene, hex_rect.center());
    let r = h.frame(vec![Event::Text("#00ff00".into())], &scene);
    let prefs = set_pref_action(&r.actions).expect("SetPreferences from valid hex");
    assert_eq!(prefs.highlight_rgb, Some([0x00, 0xFF, 0x00]));
    h.prefs.highlight_rgb = prefs.highlight_rgb;
    h.palette = Palette::for_preferences(ThemeMode::Light, prefs.highlight_rgb);
    h.palette.apply(&h.ctx);
    let r = h.frame(Vec::new(), &scene);
    let texts = text_shapes(&r.shapes);
    assert!(
        texts.iter().any(|t| t.text == "#00ff00"),
        "typed text stays in the field"
    );

    // Invalid input keeps the last valid colour and shows the hint.
    let inputs = text_inputs(&nodes(&r.ak, r.ppp));
    let hex_rect = inputs[0].rect.unwrap();
    let _ = h.click(&scene, hex_rect.center());
    let r = h.frame(vec![Event::Text("zz".into())], &scene);
    assert!(
        set_pref_action(&r.actions).is_none(),
        "invalid hex must not change preferences"
    );
    let r = h.frame(Vec::new(), &scene);
    assert!(has_text(
        &nodes(&r.ak, r.ppp),
        "Enter a hex color such as #0E7C7B."
    ));
}

#[test]
fn settings_voice_tab_lists_catalog_problems_and_sends_scan() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.speech.languages_missing = true;
    h.chrome.speech.catalog = Catalog {
        voices: vec![
            voice("english/alba", "english", "alba"),
            voice("german/juergen", "german", "juergen"),
        ],
        problems: vec![(
            PathBuf::from("C:/app/tts/languages/bad"),
            "voices.error.bad",
        )],
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    h.chrome.open_settings();
    let _ = h.warm(&scene, 3);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(!has_text(&list, "Installation status"));
    let rescan = only_button(&list, "Rescan").clone();
    let _ = h.click(&scene, node_center(&rescan));
    assert!(matches!(
        h.chrome.speech.command.take(),
        Some(SpeechCommand::Scan)
    ));
    let info = only_button(&list, "Voice installation information");
    h.click(&scene, node_center(info));
    let r = h.warm(&scene, 5);
    let list = nodes(&r.ak, r.ppp);
    for label in [
        "Voice",
        "Installation status",
        "Rescan",
        "Select a voice…",
        "Available languages and voices at Pocket TTS",
        "Ignored entries",
    ] {
        assert!(has_text(&list, label), "missing {label:?}");
    }
    let texts = text_shapes(&r.shapes);
    let expected_folder = format!(
        "Voice folder: {}",
        PathBuf::from("C:/app/tts").join("languages").display()
    );
    assert!(
        texts.iter().any(|t| t.text == expected_folder),
        "voice folder path is shown as tts/languages: {expected_folder}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.text.starts_with("The voice folder does not exist yet.")),
        "missing voice folder explains how to create it"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.text == "C:/app/tts/languages/bad: voices.error.bad"),
        "invalid entries are listed with their reason, even before translations exist"
    );

    // Link is a focusable button and does not open anything on its own.
    let link = only_button(&list, "Available languages and voices at Pocket TTS").clone();
    assert!(!link.disabled);

    h.frame(key_events(Key::Escape), &scene);
    assert!(h.chrome.settings_open());
    assert!(!h.chrome.speech_info_open);
}

#[test]
fn settings_voice_dropdown_selects_and_preselects_single_voice() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.speech.catalog = Catalog {
        voices: vec![
            voice("english/alba", "english", "alba"),
            voice("german/juergen", "german", "juergen"),
        ],
        problems: Vec::new(),
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let combo = only_combo(&list).clone();
    assert_eq!(combo.label.as_deref(), Some("Language and voice"));
    assert_eq!(combo.value.as_deref(), Some("Select a voice…"));
    let _ = h.click(&scene, node_center(&combo));
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "English · alba"));
    assert!(has_text(&list, "German · juergen"));
    let german = only_button(&list, "German · juergen").clone();
    let r = h.click(&scene, node_center(&german));
    let prefs = set_pref_action(&r.actions).expect("SetPreferences for voice");
    assert_eq!(prefs.voice_id.as_deref(), Some("german/juergen"));
    h.prefs.voice_id = prefs.voice_id.clone();
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "German · juergen"));
    let path = "File: C:/app/tts/languages/german/juergen.safetensors";
    assert!(!has_text(&list, path));
    h.click(
        &scene,
        node_center(only_button(&list, "Voice installation information")),
    );
    let r = h.warm(&scene, 5);
    assert!(text_shapes(&r.shapes).iter().any(|t| t.text == path));
    h.frame(key_events(Key::Escape), &scene);
    h.prefs.volume = 50;
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    for label in [
        "Volume",
        "Quiet",
        "Loud",
        "Speech rate",
        "End of sentence (ms)",
        "End of line (ms)",
        "End of paragraph (ms)",
    ] {
        assert!(has_text(&list, label), "missing {label:?}");
    }
    let texts = text_shapes(&r.shapes);
    let text_rect = |text: &str| {
        texts
            .iter()
            .find(|t| t.text == text)
            .unwrap_or_else(|| panic!("missing text {text:?}"))
            .rect
    };
    let sliders = sorted_sliders(&list);
    assert_eq!(
        sliders.len(),
        5,
        "volume, speech rate and three pause sliders"
    );
    let volume = sliders[0].rect.unwrap();
    assert!(
        text_rect("Quiet").right() < volume.left(),
        "Quiet sits left of the slider"
    );
    assert!(
        text_rect("Loud").left() > volume.right(),
        "Loud sits right of the slider"
    );
    let r = h.click(&scene, pos2(volume.left() + 1.0, volume.center().y));
    let prefs = set_pref_action(&r.actions).expect("volume setting");
    assert_eq!(prefs.volume, 0);
    h.prefs.volume = prefs.volume;
    let r = h.warm(&scene, 2);
    let list = nodes(&r.ak, r.ppp);
    let volume = sorted_sliders(&list)[0].rect.unwrap();
    let r = h.click(&scene, pos2(volume.right() - 1.0, volume.center().y));
    let prefs = set_pref_action(&r.actions).expect("volume setting");
    assert_eq!(prefs.volume, 100);
    h.prefs.volume = prefs.volume;
    let r = h.warm(&scene, 2);
    let list = nodes(&r.ak, r.ppp);
    let pauses = sorted_sliders(&list);
    assert_eq!(pauses.len(), 5);
    for (index, slider) in pauses[2..].iter().enumerate() {
        let rect = slider.rect.unwrap();
        let r = h.click(&scene, pos2(rect.right() - 1.0, rect.center().y));
        let prefs = set_pref_action(&r.actions).expect("pause setting");
        let mut expected = [200, 350, 600];
        expected[index] = 5000;
        assert_eq!(
            [
                prefs.sentence_pause_ms,
                prefs.line_pause_ms,
                prefs.paragraph_pause_ms
            ],
            expected
        );
    }
    assert!(only_button(&list, "Play test sentence").disabled);
    h.chrome.dictionary_test = "Hallo.".into();
    h.chrome.dictionary_draft = vec![Rule {
        language: Some("german".into()),
        phrase: "Hallo".into(),
        spoken: "Guten Tag".into(),
        case_sensitive: false,
    }];
    let r = h.warm(&scene, 2);
    let list = nodes(&r.ak, r.ppp);
    h.click(
        &scene,
        node_center(only_button(&list, "Play test sentence")),
    );
    let Some(SpeechCommand::Preview(text, rules)) = h.chrome.speech.command.take() else {
        panic!("preview must play the unsaved draft")
    };
    assert_eq!(text, "Hallo.");
    assert_eq!(rules, h.chrome.dictionary_draft);
    assert!(h.chrome.speech.rules.is_empty());
    h.chrome.speech.playback = Playback::Playing;
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(only_button(&list, "Play test sentence").disabled);
    h.click(&scene, node_center(only_button(&list, "Stop")));
    assert!(matches!(
        h.chrome.speech.command.take(),
        Some(SpeechCommand::Stop)
    ));
    h.chrome.speech.playback = Playback::Idle;

    // A missing saved voice is reported and never silently replaced.
    h.prefs.voice_id = Some("english/gone".into());
    let r = h.frame(Vec::new(), &scene);
    assert!(set_pref_action(&r.actions).is_none());
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(
        &list,
        "The previously selected voice is not available: english/gone"
    ));

    // Exactly one available voice is preselected on first start.
    let mut single = Harness::new(1100.0, 760.0);
    single.prefs.sidebar_open = false;
    let _ = single.warm(&scene, 3);
    single.chrome.speech.catalog = Catalog {
        voices: vec![voice("english/alba", "english", "alba")],
        problems: Vec::new(),
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    single.chrome.open_settings();
    let _ = single.warm(&scene, 2);
    let r = click_settings_tab(&mut single, &scene, "Read aloud");
    let mut selected = set_pref_action(&r.actions).and_then(|p| p.voice_id.clone());
    if selected.is_none() {
        let r = single.frame(Vec::new(), &scene);
        selected = set_pref_action(&r.actions).and_then(|p| p.voice_id.clone());
    }
    assert_eq!(selected.as_deref(), Some("english/alba"));
}

#[test]
fn book_active_voice_matches_dropdown_warning_preview_and_global_fallback() {
    let book = sample_book();
    let index = &book.index;
    let scene = Scene::reading(index, 0);
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let _ = h.warm(&scene, 3);
    h.chrome.speech.catalog = Catalog {
        voices: vec![
            voice("english/alba", "english", "alba"),
            voice("german/juergen", "german", "juergen"),
        ],
        problems: Vec::new(),
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");

    // Global English A, book German B: the dropdown shows B like the preview.
    h.prefs.voice_id = Some("english/alba".into());
    h.chrome.speech.active_voice_id = Some("german/juergen".into());
    h.chrome.dictionary_test = "Hallo.".into();
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let combo = only_combo(&list).clone();
    assert_eq!(combo.value.as_deref(), Some("German · juergen"));
    assert!(
        !only_button(&list, "Play test sentence").disabled,
        "preview uses the active book voice"
    );

    // Switching from effective book B back to global A emits A when the app
    // supplies effective preferences (voice B) to the settings page.
    h.prefs.voice_id = Some("german/juergen".into());
    let r = h.frame(Vec::new(), &scene);
    let combo = only_combo(&nodes(&r.ak, r.ppp)).clone();
    let _ = h.click(&scene, node_center(&combo));
    let r = h.frame(Vec::new(), &scene);
    let english = only_button(&nodes(&r.ak, r.ppp), "English · alba").clone();
    let r = h.click(&scene, node_center(&english));
    let prefs = set_pref_action(&r.actions).expect("switching back to global English");
    assert_eq!(prefs.voice_id.as_deref(), Some("english/alba"));
    assert_eq!(
        prefs.speech_rate, h.prefs.speech_rate,
        "other preferences stay unchanged"
    );

    // A missing stored book voice B is warned about even while global A exists.
    h.prefs.voice_id = Some("english/alba".into());
    h.chrome.speech.active_voice_id = Some("german/removed".into());
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let combo = only_combo(&list).clone();
    assert_eq!(combo.value.as_deref(), Some("Select a voice…"));
    assert!(has_text(
        &list,
        "The previously selected voice is not available: german/removed"
    ));
    assert!(!has_text(
        &list,
        "The previously selected voice is not available: english/alba"
    ));
    assert!(has_text(&list, "Play test sentence"));
    assert!(
        only_button(&list, "Play test sentence").disabled,
        "missing active book voice disables the preview like playback"
    );
}

#[test]
fn settings_voice_tab_reports_engine_unavailability() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.speech.catalog = Catalog {
        voices: Vec::new(),
        problems: Vec::new(),
        unavailable: Some("voices.error.no_engine"),
        root: PathBuf::from("C:/app/tts"),
    };
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "No voice selected."));
    let info = only_button(&list, "Voice installation information");
    h.click(&scene, node_center(info));
    let r = h.warm(&scene, 5);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "Read aloud is not available"));
    assert!(has_text(&list, "voices.error.no_engine"));
    let link = only_button(&list, "Available languages and voices at Pocket TTS");
    let url = "https://huggingface.co/kyutai/pocket-tts-without-voice-cloning/tree/main/languages";
    assert!(r.urls.is_empty());
    assert_eq!(h.click(&scene, node_center(link)).urls, [url]);
    assert!(
        (0..20).any(|_| {
            let frame = h.frame(key_events(Key::Tab), &scene);
            assert!(frame.urls.is_empty());
            nodes(&frame.ak, frame.ppp)
                .iter()
                .any(|node| node.focused && node.label == link.label)
        }),
        "Tab must reach the official voice link without installed voices"
    );
    assert_eq!(h.frame(key_events(Key::Enter), &scene).urls, [url]);
}

#[test]
fn header_shows_read_aloud_controls_for_each_playback_state() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    h.prefs.sidebar_open = false;
    h.chrome.speech.catalog = Catalog {
        voices: vec![voice("english/alba", "english", "alba")],
        problems: Vec::new(),
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    let scene = Scene::reading(index, 0);

    // Idle without a selected voice: disabled Read aloud with explaining hint.
    let r = h.warm(&scene, 3);
    let read = only_button(&nodes(&r.ak, r.ppp), "Read aloud").clone();
    assert!(read.disabled, "Read aloud is disabled without a voice");
    let _ = h.click(&scene, node_center(&read));
    assert!(h.chrome.speech.command.is_none());

    // With a selected voice: clicking starts playback (Toggle).
    h.prefs.voice_id = Some("english/alba".into());
    let r = h.frame(Vec::new(), &scene);
    let read = only_button(&nodes(&r.ak, r.ppp), "Read aloud").clone();
    assert!(!read.disabled);
    let _ = h.click(&scene, node_center(&read));
    assert!(matches!(
        h.chrome.speech.command,
        Some(SpeechCommand::Toggle)
    ));
    h.chrome.speech.command = None;

    // Playing: Pause and Stop.
    h.chrome.speech.playback = Playback::Playing;
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let pause = only_button(&list, "Pause").clone();
    let stop = only_button(&list, "Stop").clone();
    assert!(!pause.disabled && !stop.disabled);
    let _ = h.click(&scene, node_center(&pause));
    assert!(matches!(
        h.chrome.speech.command,
        Some(SpeechCommand::Toggle)
    ));
    h.chrome.speech.command = None;
    let r = h.frame(Vec::new(), &scene);
    let stop = only_button(&nodes(&r.ak, r.ppp), "Stop").clone();
    let _ = h.click(&scene, node_center(&stop));
    assert!(matches!(h.chrome.speech.command, Some(SpeechCommand::Stop)));
    h.chrome.speech.command = None;

    // Paused: Resume and Stop.
    h.chrome.speech.playback = Playback::Paused;
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(!only_button(&list, "Resume").disabled);
    assert!(has_text(&list, "Stop"));

    // Loading: status text plus enabled Stop; no Pause/Resume toggle.
    h.chrome.speech.playback = Playback::Loading;
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "Voice is loading…"));
    assert!(!only_button(&list, "Stop").disabled);
    assert!(by_label(&list, "Pause").is_empty());
    assert!(by_label(&list, "Resume").is_empty());

    // Buffering shows its own status and keeps Stop reachable.
    h.chrome.speech.playback = Playback::Buffering;
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "Buffering audio…"));
    let stop = only_button(&list, "Stop").clone();
    let _ = h.click(&scene, node_center(&stop));
    assert!(matches!(h.chrome.speech.command, Some(SpeechCommand::Stop)));
    h.chrome.speech.command = None;

    // Back to Idle: Read aloud returns.
    h.chrome.speech.playback = Playback::Idle;
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(!only_button(&list, "Read aloud").disabled);
    assert!(by_label(&list, "Stop").is_empty());
}

#[test]
fn narrow_header_keeps_voice_controls_inside_the_window() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(420.0, 700.0);
    h.prefs.sidebar_open = false;
    h.prefs.voice_id = Some("english/alba".into());
    h.chrome.speech.catalog = Catalog {
        voices: vec![voice("english/alba", "english", "alba")],
        problems: Vec::new(),
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    for playback in [
        Playback::Idle,
        Playback::Playing,
        Playback::Paused,
        Playback::Loading,
        Playback::Buffering,
    ] {
        h.chrome.speech.playback = playback;
        let scene = Scene::reading(index, 0);
        let r = h.frame(Vec::new(), &scene);
        let list = nodes(&r.ak, r.ppp);
        for node in &list {
            if let Some(rect) = node.rect {
                assert!(
                    rect.left() >= -0.5 && rect.right() <= 420.5,
                    "{playback:?}: {:?} exceeds narrow header: {rect:?}",
                    node.label
                );
            }
        }
    }
}

#[test]
fn header_sentence_step_buttons_emit_step_commands() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    let mut h = Harness::new(1000.0, 720.0);
    h.prefs.sidebar_open = false;
    h.prefs.voice_id = Some("english/alba".into());
    h.chrome.speech.catalog = Catalog {
        voices: vec![voice("english/alba", "english", "alba")],
        problems: Vec::new(),
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    for playback in [Playback::Playing, Playback::Paused] {
        h.chrome.speech.playback = playback;
        let r = h.frame(Vec::new(), &scene);
        let list = nodes(&r.ak, r.ppp);
        let prev = only_button(&list, "Previous sentence").clone();
        let next = only_button(&list, "Next sentence").clone();
        assert!(!prev.disabled && !next.disabled);
        let _ = h.click(&scene, node_center(&prev));
        assert!(matches!(
            h.chrome.speech.command.take(),
            Some(SpeechCommand::StepSentence(-1))
        ));
        let _ = h.click(&scene, node_center(&next));
        assert!(matches!(
            h.chrome.speech.command.take(),
            Some(SpeechCommand::StepSentence(1))
        ));
    }
    h.chrome.speech.playback = Playback::Idle;
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(by_label(&list, "Previous sentence").is_empty());
    assert!(by_label(&list, "Next sentence").is_empty());
}

#[test]
fn header_sentence_controls_fit_all_languages_at_narrow_and_wide_widths() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    for language in [Language::En, Language::De, Language::Fr, Language::Es] {
        for width in [
            360.0, 420.0, 640.0, 720.0, 760.0, 840.0, 950.0, 1000.0, 1600.0,
        ] {
            let mut h = Harness::new(width, 720.0);
            h.prefs.sidebar_open = false;
            h.i18n = I18n::load(LanguagePref::System, language);
            h.chrome.speech.catalog = Catalog {
                voices: vec![voice("english/alba", "english", "alba")],
                problems: Vec::new(),
                unavailable: None,
                root: PathBuf::from("C:/app/tts"),
            };
            for playback in [
                Playback::Idle,
                Playback::Playing,
                Playback::Paused,
                Playback::Loading,
                Playback::Buffering,
            ] {
                h.chrome.speech.playback = playback;
                let r = h.warm(&scene, 2);
                let list = nodes(&r.ak, r.ppp);
                let mut buttons: Vec<_> = list
                    .iter()
                    .filter(|n| n.role == accesskit::Role::Button)
                    .filter_map(|n| n.rect)
                    .filter(|r| r.top() < 45.)
                    .collect();
                buttons.sort_by(|a, b| a.left().total_cmp(&b.left()));
                assert!(
                    buttons
                        .windows(2)
                        .all(|pair| pair[0].right() <= pair[1].left() + 0.5),
                    "{language:?} {width} {playback:?}: overlapping buttons: {buttons:?}"
                );
                if matches!(playback, Playback::Playing | Playback::Paused) {
                    assert!(only_button(&list, &h.i18n.tr("header.prev_sentence"))
                        .rect
                        .is_some());
                    assert!(only_button(&list, &h.i18n.tr("header.next_sentence"))
                        .rect
                        .is_some());
                }
                for node in &list {
                    if let Some(rect) = node.rect {
                        assert!(
                            rect.left() >= -0.5 && rect.right() <= width + 0.5,
                            "{language:?} {width} {playback:?}: {:?} exceeds header: {rect:?}",
                            node.label
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn narrow_header_sleep_timer_starts_shows_remaining_and_cancels_in_every_language() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    for language in [Language::En, Language::De, Language::Fr, Language::Es] {
        let mut h = Harness::new(420.0, 700.0);
        h.prefs.sidebar_open = false;
        h.prefs.voice_id = Some("english/alba".into());
        h.i18n = I18n::load(LanguagePref::System, language);
        h.chrome.speech.catalog = Catalog {
            voices: vec![voice("english/alba", "english", "alba")],
            problems: Vec::new(),
            unavailable: None,
            root: PathBuf::from("C:/app/tts"),
        };
        h.chrome.speech.playback = Playback::Playing;
        let r = h.warm(&scene, 3);
        let list = nodes(&r.ak, r.ppp);
        for node in &list {
            if let Some(rect) = node.rect {
                assert!(
                    rect.left() >= -0.5 && rect.right() <= 420.5,
                    "{language:?}: {:?} exceeds narrow header: {rect:?}",
                    node.label
                );
            }
        }
        let timer_label = h.i18n.tr("header.sleep_timer");
        let timer = only_button(&list, &timer_label).clone();
        let _ = h.click(&scene, node_center(&timer));
        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..3 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let five_label = h.i18n.tr_args("header.sleep_minutes", &[("minutes", "5")]);
        let five = only_button(&list, &five_label).clone();
        let popup_rect = five.rect.expect("popup item bounds");
        assert!(
            popup_rect.left() >= -0.5 && popup_rect.right() <= 420.5,
            "{language:?}: sleep timer popup exceeds narrow window: {popup_rect:?}"
        );
        let _ = h.click(&scene, node_center(&five));
        let remaining = h
            .chrome
            .speech
            .sleep_remaining(std::time::Instant::now())
            .expect("sleep timer started");
        assert!(
            remaining > std::time::Duration::from_secs(4 * 60)
                && remaining <= std::time::Duration::from_secs(5 * 60),
            "{language:?}: {remaining:?}"
        );
        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..2 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let active = list
            .iter()
            .find(|n| {
                n.role == accesskit::Role::Button
                    && n.label
                        .as_deref()
                        .is_some_and(|label| label.contains(':') && label != timer_label)
            })
            .cloned()
            .expect("active sleep timer shows remaining time");
        let active_rect = active.rect.unwrap();
        assert!(
            active_rect.left() >= -0.5 && active_rect.right() <= 420.5,
            "{language:?}: active timer exceeds narrow header: {active_rect:?}"
        );
        assert!(
            text_shapes(&r.shapes).iter().any(|t| t.text.contains(':')),
            "{language:?}: remaining time is visible"
        );
        let _ = h.click(&scene, node_center(&active));
        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..3 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let cancel = only_button(&list, &h.i18n.tr("header.sleep_cancel")).clone();
        let _ = h.click(&scene, node_center(&cancel));
        assert!(
            h.chrome.speech.sleep_deadline.is_none(),
            "{language:?}: cancel clears the timer"
        );
        let r = h.frame(Vec::new(), &scene);
        let list = nodes(&r.ak, r.ppp);
        assert!(only_button(&list, &timer_label).rect.is_some());
    }
}

#[test]
fn header_sleep_timer_is_keyboard_reachable_and_enter_opens_menu() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    let mut h = Harness::new(1000.0, 720.0);
    h.prefs.sidebar_open = false;
    h.prefs.voice_id = Some("english/alba".into());
    h.chrome.speech.catalog = Catalog {
        voices: vec![voice("english/alba", "english", "alba")],
        problems: Vec::new(),
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    h.chrome.speech.playback = Playback::Playing;
    let _ = h.warm(&scene, 3);
    let mut reached = false;
    for _ in 0..40 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some("Sleep timer"))
        {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab must reach the sleep timer button");
    let _ = h.frame(key_events(Key::Enter), &scene);
    let _ = h.frame(Vec::new(), &scene);
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(
        only_button(&list, "5 min").rect.is_some(),
        "Enter opens the sleep timer menu"
    );
    assert!(
        only_button(&list, "Stop at chapter end").rect.is_some(),
        "sleep timer menu offers stopping at chapter end"
    );
}

#[test]
fn narrow_header_sleep_chapter_starts_shows_active_and_replaces_time_timer_in_every_language() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    for language in [Language::En, Language::De, Language::Fr, Language::Es] {
        let mut h = Harness::new(420.0, 700.0);
        h.prefs.sidebar_open = false;
        h.prefs.voice_id = Some("english/alba".into());
        h.i18n = I18n::load(LanguagePref::System, language);
        h.chrome.speech.catalog = Catalog {
            voices: vec![voice("english/alba", "english", "alba")],
            problems: Vec::new(),
            unavailable: None,
            root: PathBuf::from("C:/app/tts"),
        };
        h.chrome.speech.playback = Playback::Playing;
        let r = h.warm(&scene, 3);
        let list = nodes(&r.ak, r.ppp);
        for node in &list {
            if let Some(rect) = node.rect {
                assert!(
                    rect.left() >= -0.5 && rect.right() <= 420.5,
                    "{language:?}: {:?} exceeds narrow header: {rect:?}",
                    node.label
                );
            }
        }
        let timer_label = h.i18n.tr("header.sleep_timer");
        let timer = only_button(&list, &timer_label).clone();
        let _ = h.click(&scene, node_center(&timer));
        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..3 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let chapter_label = h.i18n.tr("header.sleep_chapter");
        let chapter = only_button(&list, &chapter_label).clone();
        let chapter_rect = chapter.rect.expect("chapter popup item bounds");
        assert!(
            chapter_rect.left() >= -0.5 && chapter_rect.right() <= 420.5,
            "{language:?}: chapter popup item exceeds narrow window: {chapter_rect:?}"
        );
        let _ = h.click(&scene, node_center(&chapter));
        assert!(
            h.chrome.speech.sleep_at_chapter_end,
            "{language:?}: chapter sleep selected"
        );
        assert!(h.chrome.speech.sleep_deadline.is_none());

        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..2 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let active_label = h.i18n.tr("header.sleep_chapter_active");
        let active = only_button(&list, &active_label).clone();
        let active_rect = active.rect.unwrap();
        assert!(
            active_rect.left() >= -0.5 && active_rect.right() <= 420.5,
            "{language:?}: active chapter sleep exceeds narrow header: {active_rect:?}"
        );
        let short = h.i18n.tr("header.sleep_chapter_short");
        assert!(
            text_shapes(&r.shapes)
                .iter()
                .any(|t| t.text.contains(&short)),
            "{language:?}: chapter sleep label visible"
        );

        // A minute timer replaces chapter mode.
        let _ = h.click(&scene, node_center(&active));
        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..3 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let five_label = h.i18n.tr_args("header.sleep_minutes", &[("minutes", "5")]);
        let five = only_button(&list, &five_label).clone();
        let _ = h.click(&scene, node_center(&five));
        assert!(
            h.chrome.speech.sleep_deadline.is_some(),
            "{language:?}: time timer started"
        );
        assert!(
            !h.chrome.speech.sleep_at_chapter_end,
            "{language:?}: time timer replaces chapter mode"
        );

        // Choosing chapter mode again replaces the time timer.
        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..2 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let active_time = list
            .iter()
            .find(|n| {
                n.role == accesskit::Role::Button
                    && n.label
                        .as_deref()
                        .is_some_and(|label| label.contains(':') && label != timer_label)
            })
            .cloned()
            .expect("active sleep timer shows remaining time");
        let _ = h.click(&scene, node_center(&active_time));
        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..3 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let chapter = only_button(&list, &chapter_label).clone();
        let _ = h.click(&scene, node_center(&chapter));
        assert!(
            h.chrome.speech.sleep_at_chapter_end,
            "{language:?}: chapter mode replaces time timer"
        );
        assert!(
            h.chrome.speech.sleep_deadline.is_none(),
            "{language:?}: time timer cleared"
        );

        // The existing cancel command clears chapter mode.
        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..2 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let active = only_button(&list, &active_label).clone();
        let _ = h.click(&scene, node_center(&active));
        let mut r = h.frame(Vec::new(), &scene);
        for _ in 0..3 {
            r = h.frame(Vec::new(), &scene);
        }
        let list = nodes(&r.ak, r.ppp);
        let cancel = only_button(&list, &h.i18n.tr("header.sleep_cancel")).clone();
        let _ = h.click(&scene, node_center(&cancel));
        assert!(
            !h.chrome.speech.sleep_at_chapter_end,
            "{language:?}: cancel clears chapter mode"
        );
        assert!(h.chrome.speech.sleep_deadline.is_none());
        let r = h.frame(Vec::new(), &scene);
        let list = nodes(&r.ak, r.ppp);
        assert!(only_button(&list, &timer_label).rect.is_some());
    }
}

#[test]
fn speech_rate_slider_changes_preference() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let _ = h.warm(&scene, 3);
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.warm(&scene, 2);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "Speech rate"));
    assert!(text_shapes(&r.shapes).iter().any(|t| t.text == "1.00×"));
    let sliders = sorted_sliders(&list);
    assert_eq!(sliders.len(), 5);
    let rate = sliders[1].rect.unwrap();
    let r = h.click(&scene, pos2(rate.right() - 1.0, rate.center().y));
    let prefs = set_pref_action(&r.actions).expect("speech rate setting");
    assert_eq!(prefs.speech_rate, crate::model::SPEECH_RATE_MAX);
    h.prefs.speech_rate = 1.25;
    let r = h.warm(&scene, 2);
    assert!(text_shapes(&r.shapes).iter().any(|t| t.text == "1.25×"));
    let list = nodes(&r.ak, r.ppp);
    let rate = sorted_sliders(&list)[1].rect.unwrap();
    let r = h.click(&scene, pos2(rate.left() + 1.0, rate.center().y));
    let prefs = set_pref_action(&r.actions).expect("speech rate setting");
    assert_eq!(prefs.speech_rate, crate::model::SPEECH_RATE_MIN);
}

#[test]
fn dictionary_add_save_preview_and_delete_rules() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1100.0, 920.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.frame(Vec::new(), &scene);
    assert!(h.chrome.dictionary_test.is_empty());
    assert!(!text_shapes(&r.shapes)
        .iter()
        .any(|t| t.text.contains("Pegasi")));
    assert!(only_button(&nodes(&r.ak, r.ppp), "Play test sentence").disabled);
    h.chrome.dictionary_test = "Two Pegasi fly. Pegasus stays.".into();
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    for label in [
        "Dictionary",
        "Add entry",
        "Save",
        "Preview",
        "Test sentence",
        "No entries yet. Add a rule to change how words are spoken.",
    ] {
        assert!(has_text(&list, label), "missing {label:?}");
    }
    // Text previews work for all supported languages without any installed voice.
    let texts = text_shapes(&r.shapes);
    assert!(texts
        .iter()
        .any(|t| t.text == "In the book and highlight: Two Pegasi fly. Pegasus stays."));
    for language in ["English", "German", "French", "Spanish"] {
        let preview = format!("For the {language} voice: Two Pegasi fly. Pegasus stays.");
        assert!(texts.iter().any(|t| t.text == preview), "missing {preview}");
    }

    // Add entry: empty rule shows validation hint and Save stays disabled.
    let add = only_button(&list, "Add entry").clone();
    let _ = h.click(&scene, node_center(&add));
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "Word or phrase"));
    assert!(has_text(&list, "Say as"));
    assert!(only_button(&list, "Save").disabled);

    // Fill phrase and spoken form: "Pegasi" -> "pegasee".
    let inputs = text_inputs(&list);
    assert_eq!(inputs.len(), 3, "phrase, spoken and test sentence inputs");
    let phrase_rect = inputs[1].rect.unwrap();
    let _ = h.click(&scene, phrase_rect.center());
    let r = h.frame(vec![Event::Text("Pegasi".into())], &scene);
    assert!(set_pref_action(&r.actions).is_none());
    let inputs = text_inputs(&nodes(&r.ak, r.ppp));
    let spoken_rect = inputs[2].rect.unwrap();
    let _ = h.click(&scene, spoken_rect.center());
    h.frame(vec![Event::Text("p".into())], &scene);
    h.frame(Vec::new(), &scene);
    let r = h.frame(vec![Event::Text("egasee".into())], &scene);
    assert_eq!(
        h.chrome.dictionary_draft[0].spoken, "pegasee",
        "validation must not steal focus"
    );
    assert!(set_pref_action(&r.actions).is_none());
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let texts = text_shapes(&r.shapes);
    assert!(
        texts
            .iter()
            .any(|t| t.text == "For the English voice: Two pegasee fly. Pegasus stays."),
        "all-language rule applies to the English preview"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.text == "For the German voice: Two pegasee fly. Pegasus stays."),
        "book text is unchanged"
    );
    // Choose German only: English preview returns to the original.
    let language = list
        .iter()
        .find(|node| {
            node.role == accesskit::Role::ComboBox && node.label.as_deref() == Some("Language")
        })
        .unwrap()
        .clone();
    assert_eq!(language.label.as_deref(), Some("Language"));
    let _ = h.click(&scene, node_center(&language));
    let r = h.frame(Vec::new(), &scene);
    let german = only_button(&nodes(&r.ak, r.ppp), "German").clone();
    let _ = h.click(&scene, node_center(&german));
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let save = only_button(&list, "Save").clone();
    assert!(!save.disabled, "Save enabled for valid dirty rules");
    let r = h.click(&scene, node_center(&save));
    let _ = r;
    match &h.chrome.speech.command {
        Some(SpeechCommand::Save(rules)) => {
            assert_eq!(rules.len(), 1);
            assert_eq!(rules[0].phrase, "Pegasi");
            assert_eq!(rules[0].spoken, "pegasee");
            assert_eq!(rules[0].language.as_deref(), Some("german"));
            assert!(!rules[0].case_sensitive);
        }
        other => panic!("expected Save command, got {other:?}"),
    }
    h.chrome.speech.command = None;

    // Delete removes the row again.
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let delete = only_button(&list, "Delete").clone();
    let _ = h.click(&scene, node_center(&delete));
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(by_label(&list, "Word or phrase").is_empty());
    assert!(has_text(
        &list,
        "No entries yet. Add a rule to change how words are spoken."
    ));
}

#[test]
fn sidebar_tabs_share_the_close_row_and_search_preserves_both_panels() {
    let book =
        crate::epub::EpubBook::open(std::path::Path::new("tests/fixtures/epub2_nested.epub"))
            .unwrap();
    let scene = Scene::reading(book.index(), 0);
    for language in [Language::De, Language::En, Language::Fr, Language::Es] {
        let mut h = Harness::new(1200., 800.);
        h.i18n = I18n::load(LanguagePref::System, language);
        h.prefs.sidebar_width = 256.;
        h.chrome.source = Some(book.clone());
        let r = h.warm(&scene, 5);
        let before = r.reader_calls.last().unwrap().max_rect;
        let list = nodes(&r.ak, r.ppp);
        let tab = |key| only_button(&list, &h.i18n.tr(key)).rect.unwrap();
        let toc = tab("bookmark.tab_contents");
        let marks = tab("bookmark.tab_bookmarks");
        let close = tab("toc.close");
        assert!(toc.right() <= marks.left() && marks.right() <= close.left());
        assert!((toc.center().y - close.center().y).abs() < 3.);
        assert!((marks.center().y - close.center().y).abs() < 3.);
        h.chrome.search.open();
        let r = h.warm(&scene, 4);
        assert_eq!(before, r.reader_calls.last().unwrap().max_rect);
        let list = nodes(&r.ak, r.ppp);
        assert_eq!(
            only_button(&list, &h.i18n.tr("toc.close")).rect,
            Some(close)
        );
    }
}

#[test]
fn settings_at_1600_by_900_use_two_columns_in_each_language() {
    fn check_grid(frame: &FrameResult) {
        let mut cards: Vec<_> = rect_strokes(&frame.shapes)
            .into_iter()
            .map(|(rect, _)| rect)
            .filter(|r| (700.0..800.).contains(&r.width()) && r.height() > 80.)
            .collect();
        cards.sort_by(|a, b| {
            a.top()
                .total_cmp(&b.top())
                .then(a.left().total_cmp(&b.left()))
        });
        assert_eq!(cards.len(), 4, "{cards:?}");
        for [left, right] in cards.as_chunks::<2>().0 {
            assert_eq!(left.y_range(), right.y_range(), "{cards:?}");
            assert!((left.width() - right.width()).abs() < 1., "{cards:?}");
        }
        assert_eq!(cards[0].x_range(), cards[2].x_range());
        assert_eq!(cards[1].x_range(), cards[3].x_range());
        let gap = cards[1].left() - cards[0].right();
        assert!(
            gap > 0. && (cards[2].top() - cards[0].bottom() - gap).abs() < 1.,
            "{cards:?}"
        );
    }

    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    for language in [Language::En, Language::De, Language::Fr, Language::Es] {
        let mut h = Harness::new(1600., 900.);
        let i18n = I18n::load(LanguagePref::System, language);
        h.i18n = i18n.clone();
        h.chrome.open_settings();
        h.chrome.speech.rules = ["First", "Second"]
            .map(|phrase| Rule {
                phrase: phrase.into(),
                spoken: "example".into(),
                ..Default::default()
            })
            .to_vec();
        let r = h.warm(&scene, 4);
        check_grid(&r);
        let list = nodes(&r.ak, r.ppp);
        let reset = node_center(only_button(&list, &i18n.tr("settings.reset")));
        assert!((reset.x - 800.).abs() < 2.);
        assert!(node_center(only_button(&list, &i18n.tr("settings.theme.sepia"))).x < 800.);
        assert!(node_center(only_button(&list, &i18n.tr("settings.reader_bg_default"))).x > 800.);
        click_settings_tab(&mut h, &scene, &i18n.tr("settings.typography"));
        let r = h.warm(&scene, 3);
        check_grid(&r);
        let list = nodes(&r.ak, r.ppp);
        assert!(node_center(only_combo(&list)).x < 800.);
        assert!(node_center(only_checkbox(&list, &i18n.tr("settings.auto_chapter"))).x > 800.);
        let sliders = sorted_sliders(&list);
        for [left, right] in sliders[..4].as_chunks::<2>().0 {
            assert!(
                (node_center(left).y - node_center(right).y).abs() < 1.,
                "{language:?}: {left:?}, {right:?}"
            );
        }
        click_settings_tab(&mut h, &scene, &i18n.tr("settings.shortcuts"));
        let r = h.warm(&scene, 3);
        let list = nodes(&r.ak, r.ppp);
        for key in ["Alt+Shift+Left", "Alt+Shift+Right"] {
            let rect = only_button(&list, key).rect.unwrap();
            assert!(rect.bottom() <= 880., "{language:?}: {key} {rect:?}");
        }
        click_settings_tab(&mut h, &scene, &i18n.tr("settings.read_aloud"));
        let r = h.warm(&scene, 4);
        let list = nodes(&r.ak, r.ppp);
        let deletes = by_label(&list, &i18n.tr("settings.dictionary_delete"));
        assert_eq!(deletes.len(), 2);
        let (a, b) = (node_center(deletes[0]), node_center(deletes[1]));
        assert!(
            (a.y - b.y).abs() < 2. && (a.x - b.x).abs() > 700.,
            "{language:?}: {a:?}, {b:?}"
        );
        for node in deletes {
            let rect = node.rect.unwrap();
            assert!(
                rect.right() < 1600. && rect.bottom() < 900.,
                "{language:?}: {rect:?}"
            );
        }
    }
}

#[test]
fn wrapped_shortcuts_keep_both_columns_aligned() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    for language in [Language::En, Language::De, Language::Fr, Language::Es] {
        let mut h = Harness::new(820., 1600.);
        let i18n = I18n::load(LanguagePref::System, language);
        h.i18n = i18n.clone();
        h.chrome.open_settings();
        h.warm(&scene, 3);
        click_settings_tab(&mut h, &scene, &i18n.tr("settings.shortcuts"));
        let frame = h.warm(&scene, 3);
        let cards: Vec<_> = rect_strokes(&frame.shapes)
            .into_iter()
            .map(|(rect, _)| rect)
            .filter(|r| (340.0..380.).contains(&r.width()) && r.height() > 30.)
            .collect();
        assert_eq!(
            cards.len(),
            crate::model::ShortcutCommand::ALL.len(),
            "{language:?}: {cards:?}"
        );
        for [left, right] in cards.as_chunks::<2>().0 {
            assert_eq!(
                left.y_range(),
                right.y_range(),
                "{language:?}: {left:?}, {right:?}"
            );
        }
    }
}

#[test]
fn wide_settings_pair_shortcuts_and_dictionary_entries_and_align_voice_cards() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    let mut h = Harness::new(1600., 900.);
    h.chrome.speech.rules = ["First", "Second", "Third"]
        .map(|phrase| Rule {
            phrase: phrase.into(),
            spoken: "example".into(),
            ..Default::default()
        })
        .to_vec();
    h.chrome.open_settings();
    h.warm(&scene, 3);
    click_settings_tab(&mut h, &scene, "Keyboard shortcuts");
    let r = h.warm(&scene, 3);
    let texts = text_shapes(&r.shapes);
    let label = |s| texts.iter().find(|t| t.text == s).unwrap().rect;
    let first = label("Back to library");
    let second = label("Open file");
    assert!(first.right() < second.left() && (first.center().y - second.center().y).abs() < 3.);
    click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.warm(&scene, 5);
    let list = nodes(&r.ak, r.ppp);
    let mut deletes: Vec<_> = by_label(&list, "Delete")
        .iter()
        .map(|n| n.rect.unwrap())
        .collect();
    assert_eq!(deletes.len(), 3);
    deletes.sort_by(|a, b| {
        a.top()
            .total_cmp(&b.top())
            .then(a.left().total_cmp(&b.left()))
    });
    assert!(
        deletes[0].right() < deletes[1].left() && (deletes[0].top() - deletes[1].top()).abs() < 2.
    );
    assert!(deletes[2].top() > deletes[0].bottom());
    assert!(!text_shapes(&r.shapes).iter().any(|t| t.text == "Delete"));
    let cards: Vec<_> = rect_strokes(&r.shapes)
        .into_iter()
        .map(|(r, _)| r)
        .filter(|r| (700.0..830.).contains(&r.width()) && r.height() > 150.)
        .collect();
    assert_eq!(cards.len(), 2, "{cards:?}");
    assert!(
        (cards[0].height() - cards[1].height()).abs() < 1.,
        "{cards:?}"
    );
    let _ = h.click(&scene, deletes[1].center());
    assert_eq!(
        h.chrome
            .dictionary_draft
            .iter()
            .map(|r| r.phrase.as_str())
            .collect::<Vec<_>>(),
        ["First", "Third"]
    );
}

#[test]
fn narrow_voice_and_dictionary_pages_fit_german_labels() {
    let book = sample_book();
    let index = &book.index;
    for (tab, set_up) in [("Vorlesen", true), ("Vorlesen", false)] {
        let mut h = Harness::new(400.0, 760.0);
        h.prefs.sidebar_open = false;
        h.i18n = I18n::load(LanguagePref::De, Language::En);
        h.chrome.speech.catalog = Catalog {
            voices: vec![
                voice("english/alba", "english", "alba"),
                voice("german/juergen", "german", "juergen"),
            ],
            problems: vec![(
                PathBuf::from("C:/app/tts/languages/bad"),
                "tts.problem.empty",
            )],
            unavailable: None,
            root: PathBuf::from("C:/app/tts"),
        };
        if !set_up {
            h.prefs.voice_id = Some("german/juergen".into());
            h.chrome.speech.rules = vec![Rule {
                language: None,
                phrase: "Pegasi".into(),
                spoken: "pegasee".into(),
                case_sensitive: false,
            }];
        }
        let scene = Scene::reading(index, 0);
        let _ = h.warm(&scene, 3);
        h.chrome.open_settings();
        let _ = h.warm(&scene, 2);
        let _ = click_settings_tab(&mut h, &scene, tab);
        let r = h.frame(Vec::new(), &scene);
        let list = nodes(&r.ak, r.ppp);
        let page_marker = if set_up {
            "Vorschau"
        } else {
            "Eintrag hinzufügen"
        };
        assert!(
            has_text(&list, page_marker),
            "{tab}: expected page contents {page_marker:?}"
        );
        for node in &list {
            if let Some(rect) = node.rect {
                assert!(
                    rect.left() >= -0.5 && rect.right() <= 400.5,
                    "{tab}: {:?} exceeds narrow window: {rect:?}",
                    node.label
                );
            }
        }
        // The empty preview has no glyphs, hence no bounding rectangle.
        for text in text_shapes(&r.shapes).iter().filter(|t| !t.text.is_empty()) {
            assert!(
                text.rect.left() >= -0.5 && text.rect.right() <= 400.5,
                "{tab}: drawn text {:?} exceeds narrow window: {:?}",
                text.text,
                text.rect
            );
        }
    }
}

#[test]
fn settings_tabs_are_keyboard_focusable_and_activate_with_enter() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.open_settings();
    let _ = h.warm(&scene, 3);
    let accent = h.palette.accent;
    let mut focused_label = String::new();
    for _ in 0..7 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        focused_label = list
            .iter()
            .find(|n| n.focused)
            .and_then(|n| n.label.clone())
            .unwrap_or_default();
        if focused_label == "Read aloud" {
            assert!(
                rect_strokes(&r.shapes).iter().any(
                    |(_, stroke)| stroke.color == accent || stroke.color == h.palette.on_accent
                ),
                "focused tab draws a visible focus ring"
            );
            break;
        }
    }
    assert_eq!(focused_label, "Read aloud", "Tab reaches the last category");
    let r = h.frame(key_events(Key::Enter), &scene);
    assert!(has_text(
        &nodes(&r.ak, r.ppp),
        "No entries yet. Add a rule to change how words are spoken."
    ));
    let _ = r;
}

#[test]
fn dictionary_syncs_external_rules_and_shows_save_errors() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.speech.rules = vec![Rule {
        language: Some("english".into()),
        phrase: "Pegasi".into(),
        spoken: "pegasee".into(),
        case_sensitive: false,
    }];
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    h.chrome.dictionary_test = "Two Pegasi fly. Pegasus stays.".into();
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(&list, "English"));
    assert!(only_button(&list, "Save").disabled, "not dirty yet");
    let texts = text_shapes(&r.shapes);
    assert!(texts
        .iter()
        .any(|t| t.text == "For the English voice: Two pegasee fly. Pegasus stays."));
    assert!(texts
        .iter()
        .any(|t| t.text == "For the German voice: Two Pegasi fly. Pegasus stays."));

    // A valid dirty rule can be saved while there is no dictionary error.
    h.chrome.dictionary_draft = vec![Rule {
        language: Some("english".into()),
        phrase: "Pegasi".into(),
        spoken: "pegasee eye".into(),
        case_sensitive: false,
    }];
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(!only_button(&list, "Save").disabled);

    // A load/save error blocks saving and is shown visibly in the page.
    h.chrome.speech.dictionary_error = Some("tts.dictionary_read");
    h.chrome.speech.saving = true;
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(has_text(
        &list,
        "Cannot read or validate pronunciation.json. The file is protected from changes."
    ));
    assert!(has_text(&list, "Saving…"));
    assert!(only_button(&list, "Save").disabled);
    h.chrome.speech.saving = false;
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(
        only_button(&list, "Save").disabled,
        "dictionary error blocks saving even when saving is idle"
    );

    // Clearing the test sentence stays empty instead of refilling the default.
    let inputs = text_inputs(&list);
    let test_rect = inputs.first().expect("test sentence input").rect.unwrap();
    let _ = h.click(&scene, test_rect.center());
    let _ = h.frame(ctrl_key_events(Key::A), &scene);
    let _ = h.frame(key_events(Key::Backspace), &scene);
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let inputs = text_inputs(&list);
    assert_eq!(
        inputs.first().and_then(|n| n.value.as_deref()),
        Some(""),
        "test sentence can be emptied"
    );
    assert!(h.chrome.dictionary_test.is_empty());
}

#[test]
fn chapter_volume_fades_in_at_bottom_right_with_loud_at_top() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1000.0, 720.0);
    h.prefs.sidebar_open = false;
    h.prefs.volume = 50;
    let scene = Scene::reading(index, 0);
    let r = h.warm(&scene, 3);
    assert!(
        sorted_sliders(&nodes(&r.ak, r.ppp)).is_empty(),
        "volume overlay stays hidden without pointer proximity"
    );

    let corner = pos2(950.0, 680.0);
    let mut r = h.frame(vec![Event::PointerMoved(corner)], &scene);
    for _ in 0..16 {
        r = h.frame(vec![Event::PointerMoved(corner)], &scene);
    }
    let list = nodes(&r.ak, r.ppp);
    for label in ["Volume", "Loud", "Quiet"] {
        assert!(has_text(&list, label), "missing {label:?}");
    }
    let sliders = sorted_sliders(&list);
    assert_eq!(sliders.len(), 1, "one vertical chapter volume slider");
    let rect = sliders[0].rect.unwrap();
    assert!(
        rect.right() > 900.0 && rect.bottom() < 720.0,
        "bottom-right corner: {rect:?}"
    );
    let texts = text_shapes(&r.shapes);
    let text_rect = |text: &str| texts.iter().find(|t| t.text == text).unwrap().rect;
    let title = text_rect("Volume");
    let loud = text_rect("Loud");
    let quiet = text_rect("Quiet");
    assert!(loud.bottom() <= rect.top() + 2.0, "Loud above the slider");
    assert!(quiet.top() >= rect.bottom() - 2.0, "Quiet below the slider");
    for (name, label) in [("Volume", title), ("Loud", loud), ("Quiet", quiet)] {
        assert!(
            (label.center().x - rect.center().x).abs() < 3.0,
            "{name} must be centered in the box: label {label:?}, slider {rect:?}"
        );
    }

    let r = h.click(&scene, pos2(rect.center().x, rect.top() + 2.0));
    let prefs = set_pref_action(&r.actions).expect("loud end");
    assert!(prefs.volume >= 90, "top is loud: {}", prefs.volume);
    h.prefs.volume = prefs.volume;
    let r = h.warm(&scene, 2);
    let list = nodes(&r.ak, r.ppp);
    let rect = sorted_sliders(&list)[0].rect.unwrap();
    let r = h.click(&scene, pos2(rect.center().x, rect.bottom() - 2.0));
    let prefs = set_pref_action(&r.actions).expect("quiet end");
    assert!(prefs.volume <= 10, "bottom is quiet: {}", prefs.volume);
    h.prefs.volume = prefs.volume;

    let away = pos2(700.0, 300.0);
    for _ in 0..16 {
        let r = h.frame(vec![Event::PointerMoved(away)], &scene);
        if sorted_sliders(&nodes(&r.ak, r.ppp)).is_empty() {
            return;
        }
    }
    panic!("volume overlay did not fade out after the pointer left");
}

fn ctrl_key_events(key: Key) -> Vec<Event> {
    vec![
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers {
                ctrl: true,
                command: true,
                ..Modifiers::NONE
            },
        },
        Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers {
                ctrl: true,
                command: true,
                ..Modifiers::NONE
            },
        },
    ]
}

#[test]
fn reading_comfort_controls_edit_and_render_in_every_language_when_narrow() {
    let book = sample_book();
    let index = &book.index;
    for language in [Language::En, Language::De, Language::Fr, Language::Es] {
        let code = language.code();
        let i18n = I18n::load(LanguagePref::System, language);
        let tr = |key: &str| i18n.tr(key);
        let mut h = Harness::new(400.0, 1600.0);
        h.i18n = i18n.clone();
        h.prefs.sidebar_open = false;
        let scene = Scene::reading(index, 0);
        let _ = h.warm(&scene, 3);
        h.chrome.open_settings();
        let r = h.warm(&scene, 4);
        let list = nodes(&r.ak, r.ppp);

        // Appearance: Sepia swatch, reader colours and reset buttons.
        for key in [
            "settings.theme.sepia",
            "settings.reader_colors",
            "settings.reader_colors_hint",
            "settings.reader_bg",
            "settings.reader_text",
            "settings.reader_bg_default",
            "settings.reader_text_default",
        ] {
            let text = tr(key);
            assert_ne!(text, key, "{code}: untranslated {key}");
            assert!(has_text(&list, &text), "{code}: missing {text}");
        }
        let sepia = only_button(&list, &tr("settings.theme.sepia")).clone();
        assert!(node_center(&sepia).x >= 0.0);
        let r = h.click(&scene, node_center(&sepia));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from Sepia swatch");
        assert_eq!(prefs.theme, ThemePref::Sepia, "{code}");
        h.prefs.theme = ThemePref::Sepia;
        h.palette = Palette::sepia();
        h.palette.apply(&h.ctx);

        // Low-contrast custom colours are corrected in the live preview.
        let bg = [0xF0, 0xF0, 0xF0];
        let text = [0xF8, 0xF8, 0xF8];
        h.prefs.reader_bg_rgb = Some(bg);
        h.prefs.reader_text_rgb = Some(text);
        let r = h.frame(Vec::new(), &scene);
        let expected = Palette::sepia().with_reader_colors(Some(bg), Some(text));
        assert_ne!(
            expected.text,
            Color32::from_rgb(text[0], text[1], text[2]),
            "{code}: contrast correction must darken the text"
        );
        let shapes = text_shapes(&r.shapes);
        let sentence = tr("settings.highlight_preview_sentence");
        assert!(
            shapes
                .iter()
                .any(|shape| shape.text == sentence && shape.color == expected.text),
            "{code}: reader-colour preview text uses the corrected colour"
        );
        assert!(
            filled_rects(&r.shapes)
                .iter()
                .any(|(_, fill)| *fill == expected.bg),
            "{code}: reader-colour preview background is painted"
        );
        let list = nodes(&r.ak, r.ppp);
        assert!(has_text(
            &list,
            &format!("#{:02X}{:02X}{:02X}", bg[0], bg[1], bg[2])
        ));
        assert!(has_text(
            &list,
            &format!("#{:02X}{:02X}{:02X}", text[0], text[1], text[2])
        ));

        let bg_reset = only_button(&list, &tr("settings.reader_bg_default")).clone();
        let r = h.click(&scene, node_center(&bg_reset));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from background reset");
        assert_eq!(prefs.reader_bg_rgb, None, "{code}: background reset");
        assert_eq!(
            prefs.reader_text_rgb,
            Some(text),
            "{code}: text colour kept"
        );
        h.prefs = (*prefs).clone();
        let r = h.frame(Vec::new(), &scene);
        let text_reset =
            only_button(&nodes(&r.ak, r.ppp), &tr("settings.reader_text_default")).clone();
        let r = h.click(&scene, node_center(&text_reset));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from text reset");
        assert_eq!(prefs.reader_text_rgb, None, "{code}: text colour reset");
        assert_eq!(prefs.reader_bg_rgb, None);
        h.prefs = (*prefs).clone();

        // Typography tab: text layout, reading mode and chapter boundaries.
        let r = h.frame(Vec::new(), &scene);
        let typography = only_button(&nodes(&r.ak, r.ppp), &tr("settings.typography")).clone();
        let r = h.click(&scene, node_center(&typography));
        assert!(
            set_pref_action(&r.actions).is_none(),
            "{code}: switching tabs must not change preferences"
        );
        let r = h.frame(Vec::new(), &scene);
        let list = nodes(&r.ak, r.ppp);
        for key in [
            "settings.text_layout",
            "settings.justify",
            "settings.hyphenation",
            "settings.paragraph_spacing",
            "settings.letter_spacing",
            "settings.reading_mode",
            "settings.mode.scroll",
            "settings.mode.single",
            "settings.mode.double",
            "settings.auto_chapter",
            "settings.profile_hint",
        ] {
            let text = tr(key);
            assert_ne!(text, key, "{code}: untranslated {key}");
            assert!(has_text(&list, &text), "{code}: missing {text}");
        }
        for node in &list {
            if let Some(rect) = node.rect {
                assert!(
                    rect.left() >= -0.5 && rect.right() <= 400.5,
                    "{code}: {:?} exceeds narrow window: {rect:?}",
                    node.label
                );
            }
        }

        let justify = only_checkbox(&list, &tr("settings.justify")).clone();
        let r = h.click(&scene, node_center(&justify));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from justify");
        assert!(prefs.justify, "{code}: justify enabled");
        h.prefs.justify = true;
        let r = h.frame(Vec::new(), &scene);
        let hyphenation = only_checkbox(&nodes(&r.ak, r.ppp), &tr("settings.hyphenation")).clone();
        let r = h.click(&scene, node_center(&hyphenation));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from hyphenation");
        assert!(prefs.hyphenation, "{code}: hyphenation enabled");
        assert!(prefs.justify, "{code}: justify kept");
        h.prefs.hyphenation = true;

        // Paragraph spacing slider (index 5) max 2.5.
        let r = h.frame(Vec::new(), &scene);
        let sliders = sorted_sliders(&nodes(&r.ak, r.ppp));
        assert!(
            sliders.len() == 7,
            "{code}: expected typography sliders, got {}",
            sliders.len()
        );
        let rect = sliders[5].rect.unwrap();
        let r = h.click(&scene, pos2(rect.right() - 1.0, rect.center().y));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from paragraph spacing");
        assert!(
            prefs.paragraph_spacing >= 2.45 && prefs.paragraph_spacing <= 2.5,
            "{code}: paragraph spacing max {}",
            prefs.paragraph_spacing
        );
        h.prefs.paragraph_spacing = prefs.paragraph_spacing;
        let r = h.frame(Vec::new(), &scene);
        let rect = sorted_sliders(&nodes(&r.ak, r.ppp))[5].rect.unwrap();
        let r = h.click(&scene, pos2(rect.left() + 1.0, rect.center().y));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from paragraph spacing min");
        assert!(
            prefs.paragraph_spacing >= 0.5 && prefs.paragraph_spacing <= 0.55,
            "{code}: paragraph spacing min {}",
            prefs.paragraph_spacing
        );
        h.prefs.paragraph_spacing = prefs.paragraph_spacing;

        // Letter spacing slider (index 6) 0.0..=4.0.
        let r = h.frame(Vec::new(), &scene);
        let rect = sorted_sliders(&nodes(&r.ak, r.ppp))[6].rect.unwrap();
        let r = h.click(&scene, pos2(rect.right() - 1.0, rect.center().y));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from letter spacing");
        assert!(
            prefs.letter_spacing >= 3.9 && prefs.letter_spacing <= 4.0,
            "{code}: letter spacing max {}",
            prefs.letter_spacing
        );
        h.prefs.letter_spacing = prefs.letter_spacing;
        let r = h.frame(Vec::new(), &scene);
        let rect = sorted_sliders(&nodes(&r.ak, r.ppp))[6].rect.unwrap();
        let r = h.click(&scene, pos2(rect.left() + 1.0, rect.center().y));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from letter spacing min");
        assert!(
            prefs.letter_spacing >= 0.0 && prefs.letter_spacing <= 0.05,
            "{code}: letter spacing min {}",
            prefs.letter_spacing
        );
        h.prefs.letter_spacing = prefs.letter_spacing;

        // Reading modes: single and double page disable auto-scroll.
        let r = h.frame(Vec::new(), &scene);
        let single = only_button(&nodes(&r.ak, r.ppp), &tr("settings.mode.single")).clone();
        let r = h.click(&scene, node_center(&single));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from single page");
        assert_eq!(prefs.reading_mode, ReadingMode::SinglePage, "{code}");
        h.prefs.reading_mode = ReadingMode::SinglePage;
        let r = h.frame(Vec::new(), &scene);
        let list = nodes(&r.ak, r.ppp);
        assert!(!has_text(&list, &tr("settings.auto_scroll")));
        let double = only_button(&list, &tr("settings.mode.double")).clone();
        let r = h.click(&scene, node_center(&double));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from double page");
        assert_eq!(prefs.reading_mode, ReadingMode::DoublePage, "{code}");
        h.prefs.reading_mode = ReadingMode::DoublePage;
        let r = h.frame(Vec::new(), &scene);
        let scroll = only_button(&nodes(&r.ak, r.ppp), &tr("settings.mode.scroll")).clone();
        let r = h.click(&scene, node_center(&scroll));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from scroll mode");
        assert_eq!(prefs.reading_mode, ReadingMode::Scroll, "{code}");
        h.prefs.reading_mode = ReadingMode::Scroll;

        let r = h.frame(Vec::new(), &scene);
        let list = nodes(&r.ak, r.ppp);
        let switch = only_checkbox(&list, &tr("settings.auto_chapter"));
        let r = h.click(&scene, node_center(switch));
        let prefs = set_pref_action(&r.actions).expect("disable chapter changes");
        assert!(!prefs.auto_chapter);
        h.prefs = prefs.clone();
        let back = only_button(&list, &tr("settings.back"));
        h.click(&scene, node_center(back));
        let r = h.warm(&scene, 3);
        let list = nodes(&r.ak, r.ppp);
        let auto = only_button(&list, &tr("settings.auto_scroll")).clone();
        assert!(
            !auto.disabled,
            "{code}: auto-scroll available in scroll mode"
        );
        let r = h.click(&scene, node_center(&auto));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from auto-scroll");
        assert!(prefs.auto_scroll, "{code}: auto-scroll enabled");
        h.prefs.auto_scroll = true;
        let _ = h.frame(vec![Event::PointerMoved(pos2(350., 1560.))], &scene);
        let r = h.warm(&scene, 16);
        let list = nodes(&r.ak, r.ppp);
        assert!(has_text(&list, &tr("settings.auto_scroll_speed")));
        assert!(!has_text(&list, &tr("settings.volume")));
        let sliders = sorted_sliders(&list);
        assert_eq!(sliders.len(), 1);
        let speed = sliders[0].clone();
        assert!(
            !speed.disabled,
            "{code}: speed slider enabled with auto-scroll"
        );
        let rect = speed.rect.unwrap();
        let r = h.click(&scene, pos2(rect.center().x, rect.top() + 1.0));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from auto-scroll speed");
        assert!(
            prefs.auto_scroll_speed >= 290.0 && prefs.auto_scroll_speed <= 300.0,
            "{code}: auto-scroll speed max {}",
            prefs.auto_scroll_speed
        );
        h.prefs = (*prefs).clone();
        let r = h.frame(Vec::new(), &scene);
        let rect = sorted_sliders(&nodes(&r.ak, r.ppp))[0].rect.unwrap();
        let r = h.click(&scene, pos2(rect.center().x, rect.bottom() - 1.0));
        let prefs = set_pref_action(&r.actions).expect("SetPreferences from auto-scroll min");
        assert!(
            prefs.auto_scroll_speed >= 10.0 && prefs.auto_scroll_speed <= 15.0,
            "{code}: auto-scroll speed min {}",
            prefs.auto_scroll_speed
        );
        h.prefs = (*prefs).clone();
        h.chrome.speech.playback = crate::tts::Playback::Playing;
        let r = h.warm(&scene, 3);
        let list = nodes(&r.ak, r.ppp);
        assert!(has_text(&list, &tr("settings.volume")));
        assert!(!has_text(&list, &tr("settings.auto_scroll")));
    }
}

#[test]
fn speech_preview_test_sentence_limits_input_to_120_chars() {
    let book = sample_book();
    let index = &book.index;
    let mut h = Harness::new(1100.0, 920.0);
    h.prefs.sidebar_open = false;
    let scene = Scene::reading(index, 0);
    let _ = h.warm(&scene, 3);
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.frame(Vec::new(), &scene);
    let inputs = text_inputs(&nodes(&r.ak, r.ppp));
    assert_eq!(inputs.len(), 1, "only the test sentence is a text input");
    let _ = h.click(&scene, inputs[0].rect.unwrap().center());

    // Paste 100 umlauts (each one character) and type 20 more up to the limit.
    let pasted = "Ü".repeat(100);
    h.frame(vec![Event::Paste(pasted.clone())], &scene);
    assert_eq!(h.chrome.dictionary_test, pasted);
    let typed = "ä".repeat(20);
    h.frame(vec![Event::Text(typed.clone())], &scene);
    assert_eq!(h.chrome.dictionary_test, format!("{pasted}{typed}"));
    assert_eq!(h.chrome.dictionary_test.chars().count(), 120);

    // Further typing and pasting beyond the limit is ignored.
    h.frame(vec![Event::Text("z".into())], &scene);
    h.frame(vec![Event::Paste("ö".repeat(10))], &scene);
    assert_eq!(h.chrome.dictionary_test, format!("{pasted}{typed}"));

    // Pasting more than the limit into an empty field keeps the first 120 chars.
    h.chrome.dictionary_test.clear();
    let r = h.frame(Vec::new(), &scene);
    let inputs = text_inputs(&nodes(&r.ak, r.ppp));
    let _ = h.click(&scene, inputs[0].rect.unwrap().center());
    h.frame(vec![Event::Paste("ü".repeat(130))], &scene);
    assert_eq!(h.chrome.dictionary_test, "ü".repeat(120));
    assert_eq!(h.chrome.dictionary_test.chars().count(), 120);
}

#[test]
fn minimum_header_chapter_sleep_is_keyboard_usable_without_overlap_all_languages() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    for language in [Language::En, Language::De, Language::Fr, Language::Es] {
        let mut h = Harness::new(360.0, 420.0);
        h.prefs.sidebar_open = false;
        h.prefs.voice_id = Some("english/alba".into());
        h.i18n = I18n::load(LanguagePref::System, language);
        h.chrome.speech.catalog = Catalog {
            voices: vec![voice("english/alba", "english", "alba")],
            problems: Vec::new(),
            unavailable: None,
            root: PathBuf::from("C:/app/tts"),
        };
        h.chrome.speech.playback = Playback::Playing;
        let _ = h.warm(&scene, 4);

        let timer_label = h.i18n.tr("header.sleep_timer");
        let mut focused_timer = false;
        for _ in 0..40 {
            let r = h.frame(key_events(Key::Tab), &scene);
            let list = nodes(&r.ak, r.ppp);
            if list
                .iter()
                .any(|n| n.focused && n.label.as_deref() == Some(timer_label.as_str()))
            {
                focused_timer = true;
                break;
            }
        }
        assert!(
            focused_timer,
            "{language:?}: Tab must reach the sleep timer in 360x420"
        );
        let _ = h.frame(key_events(Key::Enter), &scene);
        let r = h.warm(&scene, 3);
        let list = nodes(&r.ak, r.ppp);
        let chapter_label = h.i18n.tr("header.sleep_chapter");
        let chapter = only_button(&list, &chapter_label).clone();
        let chapter_rect = chapter.rect.expect("chapter menu item bounds");
        assert!(
            chapter_rect.left() >= -0.5
                && chapter_rect.right() <= 360.5
                && chapter_rect.bottom() <= 420.5,
            "{language:?}: chapter menu item exceeds 360x420: {chapter_rect:?}"
        );
        let mut reached_chapter = false;
        for _ in 0..10 {
            let r = h.frame(key_events(Key::Tab), &scene);
            let list = nodes(&r.ak, r.ppp);
            if list
                .iter()
                .any(|n| n.focused && n.label.as_deref() == Some(chapter_label.as_str()))
            {
                reached_chapter = true;
                break;
            }
        }
        assert!(
            reached_chapter,
            "{language:?}: Tab must reach Stop at chapter end"
        );
        let _ = h.frame(key_events(Key::Enter), &scene);
        assert!(
            h.chrome.speech.sleep_at_chapter_end,
            "{language:?}: keyboard selects chapter-end mode"
        );
        assert!(h.chrome.speech.sleep_deadline.is_none());

        let r = h.warm(&scene, 3);
        let list = nodes(&r.ak, r.ppp);
        for node in &list {
            if let Some(rect) = node.rect {
                assert!(
                    rect.left() >= -0.5
                        && rect.right() <= 360.5
                        && rect.top() >= -0.5
                        && rect.bottom() <= 420.5,
                    "{language:?}: {:?} exceeds 360x420: {rect:?}",
                    node.label
                );
            }
        }
        let active_label = h.i18n.tr("header.sleep_chapter_active");
        assert!(
            only_button(&list, &active_label).rect.is_some(),
            "{language:?}: active chapter timer exposes its state"
        );
        let buttons: Vec<&AkNode> = list
            .iter()
            .filter(|n| n.role == accesskit::Role::Button && n.rect.is_some())
            .collect();
        for (i, a) in buttons.iter().enumerate() {
            for b in buttons.iter().skip(i + 1) {
                let ra = a.rect.unwrap();
                let rb = b.rect.unwrap();
                assert!(
                    !ra.intersects(rb),
                    "{language:?}: {:?} overlaps {:?}: {ra:?} {rb:?}",
                    a.label,
                    b.label
                );
            }
        }

        // Escape closes the timer popup and returns focus to its button.
        let mut focused_active = false;
        for _ in 0..40 {
            let r = h.frame(key_events(Key::Tab), &scene);
            let list = nodes(&r.ak, r.ppp);
            if list
                .iter()
                .any(|n| n.focused && n.label.as_deref() == Some(active_label.as_str()))
            {
                focused_active = true;
                break;
            }
        }
        assert!(
            focused_active,
            "{language:?}: Tab reaches the active chapter timer"
        );
        let _ = h.frame(key_events(Key::Enter), &scene);
        let r = h.warm(&scene, 2);
        assert!(
            by_label(&nodes(&r.ak, r.ppp), &chapter_label)
                .iter()
                .any(|n| n.rect.is_some()),
            "{language:?}: Enter reopens the timer menu"
        );
        let _ = h.frame(key_events(Key::Tab), &scene);
        let _ = h.frame(key_events(Key::Escape), &scene);
        let r = h.warm(&scene, 2);
        let list = nodes(&r.ak, r.ppp);
        assert!(
            h.chrome.speech.sleep_at_chapter_end,
            "{language:?}: Escape in the menu keeps chapter mode"
        );
        assert!(
            by_label(&list, &chapter_label).is_empty(),
            "{language:?}: Escape closes the timer menu"
        );
        assert!(
            list.iter()
                .any(|n| { n.focused && n.label.as_deref() == Some(active_label.as_str()) }),
            "{language:?}: Escape returns focus to the timer"
        );
    }
}

#[test]
fn bookmark_rename_and_delete_work_with_keyboard_only_and_return_focus() {
    use crate::model::ReadingPosition;
    use crate::reader::parse_chapter;
    let book = sample_book();
    let parsed = parse_chapter(book.chapter(sample::SAMPLE_CHAPTER_1).unwrap());
    let scene = Scene::reading(&book.index, 0);
    let mut h = Harness::new(640.0, 700.0);
    h.prefs.sidebar_open = true;
    h.prefs.sidebar_width = 260.0;
    h.chrome.source =
        Some(crate::epub::EpubBook::open(Path::new("tests/fixtures/epub2_nested.epub")).unwrap());
    for block in [0usize, 2usize] {
        let pos = ReadingPosition {
            book_id: book.index.id.clone(),
            chapter: sample::SAMPLE_CHAPTER_1.into(),
            block,
            char_offset: 0,
        };
        h.chrome.bookmarks.add(pos, &parsed);
    }
    h.chrome.bookmarks.close();
    let _ = h.warm(&scene, 5);
    let bookmarks_tab = h.i18n.tr("bookmark.tab_bookmarks");

    let mut reached_tab = false;
    for _ in 0..15 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(bookmarks_tab.as_str()))
        {
            reached_tab = true;
            break;
        }
    }
    assert!(reached_tab, "Tab reaches the bookmarks tab");
    let _ = h.frame(key_events(Key::Enter), &scene);
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    let row_label = list
        .iter()
        .find(|n| {
            n.role == accesskit::Role::Button
                && n.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Chapter 1: The Beginning"))
        })
        .and_then(|n| n.label.clone())
        .expect("first bookmark row");
    let remaining_label = list
        .iter()
        .find(|n| {
            n.role == accesskit::Role::Button
                && n.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Some paragraphs"))
        })
        .and_then(|n| n.label.clone())
        .expect("second bookmark row");

    let mut reached_row = false;
    for _ in 0..12 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(row_label.as_str()))
        {
            reached_row = true;
            break;
        }
    }
    assert!(reached_row, "Tab reaches the first bookmark row");

    // Tab order: row -> Rename -> Delete; Enter on Rename opens the modal.
    let rename_label = h.i18n.tr("bookmark.rename");
    let mut focused_rename = false;
    for _ in 0..3 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(rename_label.as_str()))
        {
            focused_rename = true;
            break;
        }
    }
    assert!(focused_rename, "Tab reaches the Rename action on the row");
    let _ = h.frame(key_events(Key::Enter), &scene);
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    assert!(
        h.chrome.bookmarks.is_open(),
        "Rename opens its dialog from the keyboard"
    );
    assert!(
        has_text(&list, &h.i18n.tr("bookmark.rename_title")),
        "rename dialog heading visible"
    );
    let _ = h.frame(vec![Event::Text("Spot".into())], &scene);
    let _ = h.frame(key_events(Key::Enter), &scene);
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    assert!(
        !h.chrome.bookmarks.is_open(),
        "Enter in the name field saves and closes the dialog"
    );
    assert!(
        list.iter().any(|n| {
            n.focused
                && n.role == accesskit::Role::Button
                && n.label
                    .as_deref()
                    .is_some_and(|label| label.starts_with("Spot"))
        }),
        "focus returns to the renamed bookmark row"
    );

    // Focus is on the row; Tab to Rename, then Delete, Enter opens confirmation.
    let delete_label = h.i18n.tr("bookmark.delete");
    let mut focused_delete = false;
    for _ in 0..3 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(delete_label.as_str()))
        {
            focused_delete = true;
            break;
        }
    }
    assert!(focused_delete, "Tab reaches the Delete action on the row");
    let _ = h.frame(key_events(Key::Enter), &scene);
    let _ = h.warm(&scene, 3);
    assert!(h.chrome.bookmarks.is_open(), "Delete opens confirmation");
    let mut focused_confirm = None;
    for _ in 0..10 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        let focused = list.iter().find(|n| n.focused && n.rect.is_some());
        if let Some(node) = focused {
            let label = node.label.clone().unwrap_or_default();
            if label == delete_label || label == h.i18n.tr("bookmark.cancel") {
                focused_confirm = Some(label);
                break;
            }
        }
    }
    assert_eq!(
        focused_confirm.as_deref(),
        Some(delete_label.as_str()),
        "Tab reaches the confirm Delete button"
    );
    let _ = h.frame(key_events(Key::Enter), &scene);
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    assert!(
        !h.chrome.bookmarks.is_open(),
        "confirming Delete closes the dialog"
    );
    assert!(
        !list.iter().any(|n| {
            n.label
                .as_deref()
                .is_some_and(|label| label.starts_with("Spot"))
                && n.rect.is_some()
        }),
        "confirmed bookmark is removed"
    );
    assert!(
        list.iter().any(|n| {
            n.focused
                && n.role == accesskit::Role::Button
                && n.label.as_deref() == Some(remaining_label.as_str())
        }),
        "focus moves to the remaining bookmark"
    );

    // Escape cancels Rename, keeps the bookmark and returns focus to its row.
    let mut focused_rename = false;
    for _ in 0..3 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(rename_label.as_str()))
        {
            focused_rename = true;
            break;
        }
    }
    assert!(focused_rename, "Tab reaches Rename on the remaining row");
    let _ = h.frame(key_events(Key::Enter), &scene);
    let _ = h.warm(&scene, 2);
    assert!(h.chrome.bookmarks.is_open(), "Rename dialog opens");
    // The application handles Escape through close_tools() before drawing.
    h.chrome.close_tools();
    let r = h.warm(&scene, 4);
    let list = nodes(&r.ak, r.ppp);
    assert!(!h.chrome.bookmarks.is_open(), "Escape cancels Rename");
    assert!(
        list.iter().any(|n| {
            n.focused
                && n.role == accesskit::Role::Button
                && n.label.as_deref() == Some(remaining_label.as_str())
        }),
        "Escape returns focus to the bookmark row"
    );
}

#[test]
fn settings_voice_picker_and_info_popup_are_keyboard_usable_with_and_without_voices() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);

    // Installed voices: keyboard opens the picker and selects an option.
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let _ = h.warm(&scene, 3);
    h.chrome.speech.catalog = Catalog {
        voices: vec![
            voice("english/alba", "english", "alba"),
            voice("german/juergen", "german", "juergen"),
        ],
        problems: Vec::new(),
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    assert!(!only_combo(&list).disabled);
    let mut focused_combo = false;
    for _ in 0..25 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list
            .iter()
            .any(|n| n.focused && n.role == accesskit::Role::ComboBox)
        {
            focused_combo = true;
            break;
        }
    }
    assert!(focused_combo, "Tab reaches the voice picker");
    let _ = h.frame(key_events(Key::Enter), &scene);
    let _ = h.warm(&scene, 3);
    let mut reached_option = false;
    for _ in 0..8 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list.iter().any(|n| {
            n.focused
                && n.role == accesskit::Role::Button
                && n.label.as_deref() == Some("German · juergen")
        }) {
            reached_option = true;
            break;
        }
    }
    assert!(reached_option, "Tab reaches a voice option");
    let r = h.frame(key_events(Key::Enter), &scene);
    let prefs = set_pref_action(&r.actions).expect("Enter selects the focused voice");
    assert_eq!(prefs.voice_id.as_deref(), Some("german/juergen"));

    // No installed voices: empty picker is disabled, info popup is keyboard
    // accessible and closing it returns focus to its button.
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let _ = h.warm(&scene, 3);
    h.chrome.speech.catalog = Catalog {
        voices: Vec::new(),
        problems: Vec::new(),
        unavailable: Some("voices.error.no_engine"),
        root: PathBuf::from("C:/app/tts"),
    };
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let r = h.frame(Vec::new(), &scene);
    let list = nodes(&r.ak, r.ppp);
    let combo = only_combo(&list).clone();
    assert!(combo.disabled, "empty voice picker is disabled");
    let info_label = h.i18n.tr("settings.voice_info");
    let mut focused_info = false;
    for _ in 0..25 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        assert!(
            !list
                .iter()
                .any(|n| n.focused && n.role == accesskit::Role::ComboBox),
            "disabled empty picker is skipped by Tab"
        );
        if list
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(info_label.as_str()))
        {
            focused_info = true;
            break;
        }
    }
    assert!(focused_info, "Tab reaches the info button without voices");
    let _ = h.frame(key_events(Key::Enter), &scene);
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    assert!(h.chrome.speech_info_open, "Enter opens the info popup");
    assert!(
        has_text(&list, &h.i18n.tr("settings.read_aloud_status_title")),
        "status popup heading visible"
    );
    let _ = h.frame(key_events(Key::Escape), &scene);
    let r = h.warm(&scene, 3);
    assert!(!h.chrome.speech_info_open, "Escape closes the status popup");
    assert!(
        h.chrome.settings_open(),
        "Escape in the status popup keeps settings open"
    );
    assert!(
        nodes(&r.ak, r.ppp)
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(info_label.as_str())),
        "focus returns to the info button after Escape"
    );
    let _ = h.frame(key_events(Key::Enter), &scene);
    let _ = h.warm(&scene, 3);
    assert!(h.chrome.speech_info_open);
    let close_label = h.i18n.tr("notice.dismiss");
    let mut focused_close = false;
    for _ in 0..8 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(close_label.as_str()))
        {
            focused_close = true;
            break;
        }
    }
    assert!(focused_close, "Tab reaches the popup close button");
    let _ = h.frame(key_events(Key::Enter), &scene);
    let r = h.warm(&scene, 3);
    assert!(!h.chrome.speech_info_open, "Enter closes the status popup");
    assert!(
        nodes(&r.ak, r.ppp)
            .iter()
            .any(|n| n.focused && n.label.as_deref() == Some(info_label.as_str())),
        "focus returns to the info button after closing"
    );
}

#[test]
fn escape_closes_open_popup_before_settings_and_returns_focus() {
    let book = sample_book();
    let scene = Scene::reading(&book.index, 0);
    let mut h = Harness::new(1100.0, 760.0);
    h.prefs.sidebar_open = false;
    let _ = h.warm(&scene, 3);
    h.chrome.speech.catalog = Catalog {
        voices: vec![
            voice("english/alba", "english", "alba"),
            voice("german/juergen", "german", "juergen"),
        ],
        problems: Vec::new(),
        unavailable: None,
        root: PathBuf::from("C:/app/tts"),
    };
    h.chrome.open_settings();
    let _ = h.warm(&scene, 2);
    let _ = click_settings_tab(&mut h, &scene, "Read aloud");
    let _ = h.warm(&scene, 2);
    let mut focused_combo = false;
    for _ in 0..25 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list
            .iter()
            .any(|n| n.focused && n.role == accesskit::Role::ComboBox)
        {
            focused_combo = true;
            break;
        }
    }
    assert!(focused_combo, "Tab reaches the voice picker");
    let _ = h.frame(key_events(Key::Enter), &scene);
    let r = h.warm(&scene, 3);
    assert!(
        has_text(&nodes(&r.ak, r.ppp), "German · juergen"),
        "combo popup is open"
    );
    // Move focus into an option, then Escape must close only the popup.
    let mut focused_option = false;
    for _ in 0..8 {
        let r = h.frame(key_events(Key::Tab), &scene);
        let list = nodes(&r.ak, r.ppp);
        if list.iter().any(|n| {
            n.focused
                && n.role == accesskit::Role::Button
                && n.label.as_deref() == Some("German · juergen")
        }) {
            focused_option = true;
            break;
        }
    }
    assert!(focused_option, "Tab reaches a voice option");
    let r = h.frame(key_events(Key::Escape), &scene);
    assert!(
        h.chrome.settings_open(),
        "Escape closes the popup first, not settings"
    );
    assert!(r.actions.is_empty(), "settings stays open: {:?}", r.actions);
    let r = h.warm(&scene, 3);
    let list = nodes(&r.ak, r.ppp);
    assert!(
        !has_text(&list, "German · juergen"),
        "Escape closes the combo popup"
    );
    assert!(
        list.iter()
            .any(|n| n.focused && n.role == accesskit::Role::ComboBox),
        "focus returns to the voice picker: {:?}",
        list.iter()
            .filter(|n| n.focused)
            .map(|n| (n.role, n.label.clone()))
            .collect::<Vec<_>>()
    );
    // A second Escape closes the settings page.
    let r = h.frame(key_events(Key::Escape), &scene);
    assert!(!h.chrome.settings_open());
    assert!(r.actions.contains(&Action::CloseSettings));
}
