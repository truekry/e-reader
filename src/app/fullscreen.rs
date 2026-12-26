//! Fullscreen state: remembers the window view before entering so leaving
//! restores its size and maximized state, and reveals the bars at the top edge.

use eframe::egui::{self, ViewportCommand};

/// Top strip (logical points) that reveals the bars in fullscreen.
const REVEAL_EDGE: f32 = 4.0;
/// Title bar and header stay visible while the pointer is over them.
const HOLD_ZONE: f32 = 96.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct WindowView {
    maximized: bool,
    inner_size: Option<egui::Vec2>,
}

#[derive(Debug, Default)]
pub(crate) struct Fullscreen {
    active: bool,
    bars_shown: bool,
    previous: Option<WindowView>,
}

impl Fullscreen {
    pub(crate) fn active(&self) -> bool {
        self.active
    }

    /// Toggle fullscreen: entering stores the current window view, leaving
    /// restores its size or maximized state.
    pub(crate) fn toggle(&mut self, ctx: &egui::Context) {
        if self.active {
            self.exit(ctx);
        } else {
            self.enter(ctx);
        }
    }

    fn enter(&mut self, ctx: &egui::Context) {
        let (maximized, inner_size) = ctx.input(|i| {
            let viewport = i.viewport();
            (
                viewport.maximized.unwrap_or(false),
                viewport.inner_rect.map(|rect| rect.size()),
            )
        });
        self.previous = Some(WindowView {
            maximized,
            inner_size,
        });
        self.active = true;
        self.bars_shown = false;
        // Windows otherwise keeps the fullscreen bounds when already maximized.
        if maximized {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
    }

    fn exit(&mut self, ctx: &egui::Context) {
        if !self.active {
            return;
        }
        self.active = false;
        self.bars_shown = true;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        if let Some(view) = self.previous.take() {
            if view.maximized {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
            } else if let Some(size) = view.inner_size {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            }
        }
    }

    /// Whether title bar and header are shown this frame. Outside fullscreen
    /// always; in fullscreen only while a tool dialog (search/bookmarks) is
    /// open or the pointer reaches the top edge or rests over the bars.
    pub(crate) fn bars_visible(&mut self, ctx: &egui::Context, tools_open: bool) -> bool {
        if !self.active {
            self.bars_shown = true;
            return true;
        }
        if tools_open {
            self.bars_shown = true;
            return true;
        }
        let top = ctx.content_rect().top();
        let offset = ctx.input(|i| i.pointer.hover_pos()).map(|p| p.y - top);
        if offset.is_some_and(|y| y <= REVEAL_EDGE) {
            self.bars_shown = true;
        } else if !offset.is_some_and(|y| (0.0..=HOLD_ZONE).contains(&y)) {
            self.bars_shown = false;
        }
        self.bars_shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2, Event, Pos2, RawInput, Rect, Vec2, ViewportId, ViewportInfo};

    fn viewport(maximized: bool, size: Vec2) -> ViewportInfo {
        ViewportInfo {
            maximized: Some(maximized),
            inner_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        }
    }

    #[test]
    fn leaving_restores_window_size_or_maximized_state() {
        let ctx = egui::Context::default();
        // First frame emits the initial theme command; ignore it.
        let mut warm = ctx.run_ui(RawInput::default(), |_| {});
        warm.textures_delta.clear();
        let mut fs = Fullscreen::default();
        let raw = |info: ViewportInfo| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 720.0))),
            viewports: std::iter::once((ViewportId::ROOT, info)).collect(),
            ..Default::default()
        };
        let commands = |fs: &mut Fullscreen, ctx: &egui::Context, input: RawInput| {
            let mut output = ctx.run_ui(input, |ui| {
                fs.toggle(ui.ctx());
            });
            output.textures_delta.clear();
            output
                .viewport_output
                .get(&ViewportId::ROOT)
                .map(|viewport| viewport.commands.clone())
                .unwrap_or_default()
        };

        // Normal window: enter fullscreen, leave restores the inner size.
        assert_eq!(
            commands(&mut fs, &ctx, raw(viewport(false, vec2(1000.0, 720.0)))),
            vec![ViewportCommand::Fullscreen(true)]
        );
        assert!(fs.active());
        assert_eq!(
            commands(&mut fs, &ctx, raw(viewport(true, vec2(1920.0, 1080.0)))),
            vec![
                ViewportCommand::Fullscreen(false),
                ViewportCommand::InnerSize(vec2(1000.0, 720.0)),
            ]
        );
        assert!(!fs.active());

        // Maximized window: leave restores maximized, not the old size.
        assert_eq!(
            commands(&mut fs, &ctx, raw(viewport(true, vec2(1920.0, 1080.0)))),
            vec![
                ViewportCommand::Maximized(false),
                ViewportCommand::Fullscreen(true)
            ]
        );
        assert_eq!(
            commands(&mut fs, &ctx, raw(viewport(false, vec2(1920.0, 1080.0)))),
            vec![
                ViewportCommand::Fullscreen(false),
                ViewportCommand::Maximized(true),
            ]
        );
    }

    #[test]
    fn bars_hide_until_top_edge_or_tool_dialog() {
        let ctx = egui::Context::default();
        let mut fs = Fullscreen::default();
        let run = |fs: &mut Fullscreen, events: Vec<Event>, tools: bool| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 720.0))),
                viewports: std::iter::once((
                    ViewportId::ROOT,
                    viewport(false, vec2(1000.0, 720.0)),
                ))
                .collect(),
                events,
                ..Default::default()
            };
            let mut visible = false;
            let mut output = ctx.run_ui(raw, |ui| {
                visible = fs.bars_visible(ui.ctx(), tools);
            });
            output.textures_delta.clear();
            visible
        };
        let at = |x: f32, y: f32| vec![Event::PointerMoved(pos2(x, y))];

        assert!(
            run(&mut fs, vec![], false),
            "bars visible outside fullscreen"
        );
        {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 720.0))),
                    ..Default::default()
                },
                |ui| fs.toggle(ui.ctx()),
            );
            output.textures_delta.clear();
        }
        assert!(!run(&mut fs, at(500.0, 300.0), false));
        assert!(run(&mut fs, at(500.0, 1.0), false), "top edge reveals");
        assert!(run(&mut fs, at(500.0, 60.0), false), "stays over the bars");
        assert!(!run(&mut fs, at(500.0, 300.0), false), "hides again below");
        assert!(run(&mut fs, at(500.0, 2.0), false));
        assert!(
            run(&mut fs, at(500.0, 300.0), true),
            "tool dialog keeps bars"
        );
        assert!(!run(&mut fs, at(500.0, 300.0), false));
    }
}
