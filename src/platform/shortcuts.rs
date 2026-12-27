//! egui glue for the configurable keyboard shortcuts stored in `Preferences`.
//!
//! Matching rules: Ctrl and Alt must match exactly. A binding without Shift
//! still matches an extra Shift press (so `Ctrl+=` works as `Ctrl++` on
//! layouts where `+` needs Shift and Shift+PageDown keeps paging), unless a
//! binding with an explicit Shift for the same key exists; that one wins (so
//! `F3` and `Shift+F3` can both be bound).

use eframe::egui::{self, Event, InputState, Key};

use crate::model::{BindingKey, KeyBinding, KeyboardShortcuts, ShortcutCommand};

/// Result of reading one frame of input while the settings window records a
/// new shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capture {
    Key(KeyBinding),
    /// Backspace/Delete: remove the binding instead of replacing it.
    Clear,
}

/// Map an egui key to a bindable key, if it can be part of a shortcut.
pub fn key_to_binding_key(key: Key) -> Option<BindingKey> {
    Some(match key {
        Key::ArrowLeft => BindingKey::ArrowLeft,
        Key::ArrowRight => BindingKey::ArrowRight,
        Key::ArrowUp => BindingKey::ArrowUp,
        Key::ArrowDown => BindingKey::ArrowDown,
        Key::PageUp => BindingKey::PageUp,
        Key::PageDown => BindingKey::PageDown,
        Key::Home => BindingKey::Home,
        Key::End => BindingKey::End,
        Key::Space => BindingKey::Space,
        Key::Enter => BindingKey::Enter,
        Key::Tab => BindingKey::Tab,
        Key::Plus => BindingKey::Plus,
        Key::Equals => BindingKey::Equals,
        Key::Minus => BindingKey::Minus,
        Key::F3 => BindingKey::F3,
        Key::F11 => BindingKey::F11,
        Key::A => BindingKey::A,
        Key::B => BindingKey::B,
        Key::C => BindingKey::C,
        Key::D => BindingKey::D,
        Key::E => BindingKey::E,
        Key::F => BindingKey::F,
        Key::G => BindingKey::G,
        Key::H => BindingKey::H,
        Key::I => BindingKey::I,
        Key::J => BindingKey::J,
        Key::K => BindingKey::K,
        Key::L => BindingKey::L,
        Key::M => BindingKey::M,
        Key::N => BindingKey::N,
        Key::O => BindingKey::O,
        Key::P => BindingKey::P,
        Key::Q => BindingKey::Q,
        Key::R => BindingKey::R,
        Key::S => BindingKey::S,
        Key::T => BindingKey::T,
        Key::U => BindingKey::U,
        Key::V => BindingKey::V,
        Key::W => BindingKey::W,
        Key::X => BindingKey::X,
        Key::Y => BindingKey::Y,
        Key::Z => BindingKey::Z,
        _ => return None,
    })
}

/// egui key for a stored binding key (inverse of [`key_to_binding_key`]).
pub fn binding_key_to_egui(key: BindingKey) -> Key {
    match key {
        BindingKey::ArrowLeft => Key::ArrowLeft,
        BindingKey::ArrowRight => Key::ArrowRight,
        BindingKey::ArrowUp => Key::ArrowUp,
        BindingKey::ArrowDown => Key::ArrowDown,
        BindingKey::PageUp => Key::PageUp,
        BindingKey::PageDown => Key::PageDown,
        BindingKey::Home => Key::Home,
        BindingKey::End => Key::End,
        BindingKey::Space => Key::Space,
        BindingKey::Enter => Key::Enter,
        BindingKey::Tab => Key::Tab,
        BindingKey::Plus => Key::Plus,
        BindingKey::Equals => Key::Equals,
        BindingKey::Minus => Key::Minus,
        BindingKey::F3 => Key::F3,
        BindingKey::F11 => Key::F11,
        BindingKey::A => Key::A,
        BindingKey::B => Key::B,
        BindingKey::C => Key::C,
        BindingKey::D => Key::D,
        BindingKey::E => Key::E,
        BindingKey::F => Key::F,
        BindingKey::G => Key::G,
        BindingKey::H => Key::H,
        BindingKey::I => Key::I,
        BindingKey::J => Key::J,
        BindingKey::K => Key::K,
        BindingKey::L => Key::L,
        BindingKey::M => Key::M,
        BindingKey::N => Key::N,
        BindingKey::O => Key::O,
        BindingKey::P => Key::P,
        BindingKey::Q => Key::Q,
        BindingKey::R => Key::R,
        BindingKey::S => Key::S,
        BindingKey::T => Key::T,
        BindingKey::U => Key::U,
        BindingKey::V => Key::V,
        BindingKey::W => Key::W,
        BindingKey::X => Key::X,
        BindingKey::Y => Key::Y,
        BindingKey::Z => Key::Z,
    }
}

/// Whether `binding` was triggered in this frame's input.
///
/// Reads the modifiers attached to the key event itself, so synthetic input
/// without `RawInput::modifiers` behaves like real keyboard input.
fn binding_pressed(input: &InputState, binding: &KeyBinding, allow_repeat: bool) -> bool {
    let key = binding_key_to_egui(binding.key);
    input.events.iter().any(|event| {
        let Event::Key {
            key: pressed_key,
            pressed,
            repeat,
            modifiers,
            ..
        } = event
        else {
            return false;
        };
        *pressed
            && (allow_repeat || !repeat)
            && *pressed_key == key
            && modifiers.ctrl == binding.ctrl
            && modifiers.alt == binding.alt
            && (!binding.shift || modifiers.shift)
    })
}

/// Whether an explicit Shift binding of any command claims the same combination
/// as the Shift-neutral `binding`, so a plain `F3` does not fire on `Shift+F3`.
fn explicit_shift_claims(
    input: &InputState,
    shortcuts: &KeyboardShortcuts,
    binding: &KeyBinding,
) -> bool {
    if binding.shift {
        return false;
    }
    shortcuts.entries.iter().any(|entry| {
        entry.keys.iter().any(|other| {
            other.shift
                && other.key == binding.key
                && other.ctrl == binding.ctrl
                && other.alt == binding.alt
                && binding_pressed(input, other, true)
        })
    })
}

/// Whether any binding of `command` was triggered in this frame's input.
pub fn command_pressed(
    input: &InputState,
    shortcuts: &KeyboardShortcuts,
    command: ShortcutCommand,
) -> bool {
    use ShortcutCommand::{PauseReading, StartReading, StopReading};
    let allow_repeat = !matches!(command, StartReading | PauseReading | StopReading);
    shortcuts.keys_for(command).iter().any(|binding| {
        binding_pressed(input, binding, allow_repeat)
            && !explicit_shift_claims(input, shortcuts, binding)
    })
}

/// All commands triggered this frame, in [`ShortcutCommand::ALL`] order.
///
/// Scroll and page commands are also returned; the reader consumes them, the
/// coordinator ignores them.
pub fn pressed_commands(
    ctx: &egui::Context,
    shortcuts: &KeyboardShortcuts,
) -> Vec<ShortcutCommand> {
    ctx.input(|input| {
        ShortcutCommand::ALL
            .into_iter()
            .filter(|&command| command_pressed(input, shortcuts, command))
            .collect()
    })
}

/// Caption of the first binding of `command`, if it has one (for tooltips).
pub fn first_binding_label(
    shortcuts: &KeyboardShortcuts,
    command: ShortcutCommand,
) -> Option<String> {
    shortcuts.keys_for(command).first().map(KeyBinding::label)
}

/// Read a new binding from this frame's key events while recording.
/// Returns `None` for frames without a usable key press (modifier-only or
/// Escape: Escape still closes the settings window).
pub fn capture_binding(input: &InputState) -> Option<Capture> {
    for event in &input.events {
        let Event::Key {
            key,
            pressed,
            repeat,
            modifiers,
            ..
        } = event
        else {
            continue;
        };
        if !*pressed || *repeat {
            continue;
        }
        if matches!(*key, Key::Backspace | Key::Delete) {
            return Some(Capture::Clear);
        }
        let key = key_to_binding_key(*key)?;
        return Some(Capture::Key(KeyBinding {
            key,
            ctrl: modifiers.ctrl,
            alt: modifiers.alt,
            shift: modifiers.shift,
        }));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Modifiers, RawInput};

    fn press(ctx: &egui::Context, key: Key, modifiers: Modifiers) -> Vec<ShortcutCommand> {
        // RawInput has no modifier field; the modifiers live on the key events.
        let raw = RawInput {
            events: vec![
                Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                },
                Event::Key {
                    key,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers,
                },
            ],
            ..Default::default()
        };
        let shortcuts = KeyboardShortcuts::default();
        let mut commands = Vec::new();
        let mut output = ctx.run_ui(raw, |ui| {
            commands = pressed_commands(ui.ctx(), &shortcuts);
        });
        output.textures_delta.clear();
        commands
    }

    #[test]
    fn reading_controls_ignore_key_repeat_but_navigation_keeps_it() {
        let ctx = egui::Context::default();
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        let event = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers,
        };
        let shortcuts = KeyboardShortcuts::default();
        let frame = |events| {
            let raw = RawInput {
                events,
                ..Default::default()
            };
            let mut commands = Vec::new();
            let mut output = ctx.run_ui(raw, |ui| {
                commands = pressed_commands(ui.ctx(), &shortcuts);
            });
            output.textures_delta.clear();
            commands
        };
        let held = || {
            vec![
                event(Key::R, ctrl),
                event(Key::P, ctrl),
                event(Key::S, ctrl),
            ]
        };
        assert_eq!(
            frame(held()),
            vec![
                ShortcutCommand::StartReading,
                ShortcutCommand::PauseReading,
                ShortcutCommand::StopReading
            ]
        );
        let mut repeated = held();
        repeated.push(event(Key::PageDown, Modifiers::NONE));
        assert_eq!(frame(repeated), vec![ShortcutCommand::PageDown]);
    }

    fn capture(ctx: &egui::Context, events: Vec<Event>) -> Option<Capture> {
        let raw = RawInput {
            events,
            ..Default::default()
        };
        let mut captured = None;
        let mut output = ctx.run_ui(raw, |ui| {
            captured = ui.input(capture_binding);
        });
        output.textures_delta.clear();
        captured
    }

    fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn every_binding_key_roundtrips_to_egui() {
        let all = [
            BindingKey::ArrowLeft,
            BindingKey::ArrowRight,
            BindingKey::ArrowUp,
            BindingKey::ArrowDown,
            BindingKey::PageUp,
            BindingKey::PageDown,
            BindingKey::Home,
            BindingKey::End,
            BindingKey::Space,
            BindingKey::Enter,
            BindingKey::Tab,
            BindingKey::Plus,
            BindingKey::Equals,
            BindingKey::Minus,
            BindingKey::F3,
            BindingKey::F11,
            BindingKey::A,
            BindingKey::B,
            BindingKey::C,
            BindingKey::D,
            BindingKey::E,
            BindingKey::F,
            BindingKey::G,
            BindingKey::H,
            BindingKey::I,
            BindingKey::J,
            BindingKey::K,
            BindingKey::L,
            BindingKey::M,
            BindingKey::N,
            BindingKey::O,
            BindingKey::P,
            BindingKey::Q,
            BindingKey::R,
            BindingKey::S,
            BindingKey::T,
            BindingKey::U,
            BindingKey::V,
            BindingKey::W,
            BindingKey::X,
            BindingKey::Y,
            BindingKey::Z,
        ];
        for key in all {
            assert_eq!(key_to_binding_key(binding_key_to_egui(key)), Some(key));
            assert!(!key.label().is_empty());
        }
        assert_eq!(key_to_binding_key(Key::Escape), None);
    }

    #[test]
    fn default_shortcuts_match_their_key_combinations() {
        let ctx = egui::Context::default();
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        let alt = Modifiers {
            alt: true,
            ..Modifiers::NONE
        };
        let alt_shift = Modifiers {
            alt: true,
            shift: true,
            ..Modifiers::NONE
        };

        assert_eq!(press(&ctx, Key::O, ctrl), vec![ShortcutCommand::OpenFile]);
        assert_eq!(
            press(&ctx, Key::T, ctrl),
            vec![ShortcutCommand::ToggleContents]
        );
        assert_eq!(press(&ctx, Key::L, ctrl), vec![ShortcutCommand::Library]);
        assert_eq!(
            press(&ctx, Key::R, ctrl),
            vec![ShortcutCommand::StartReading]
        );
        assert_eq!(
            press(&ctx, Key::P, ctrl),
            vec![ShortcutCommand::PauseReading]
        );
        assert_eq!(
            press(&ctx, Key::S, ctrl),
            vec![ShortcutCommand::StopReading]
        );
        assert_eq!(
            press(&ctx, Key::ArrowDown, ctrl),
            vec![ShortcutCommand::VolumeDown]
        );
        assert_eq!(
            press(&ctx, Key::ArrowUp, ctrl),
            vec![ShortcutCommand::VolumeUp]
        );
        assert_eq!(
            press(&ctx, Key::Equals, ctrl),
            vec![ShortcutCommand::ZoomIn]
        );
        assert_eq!(press(&ctx, Key::Plus, ctrl), vec![ShortcutCommand::ZoomIn]);
        assert_eq!(
            press(&ctx, Key::Minus, ctrl),
            vec![ShortcutCommand::ZoomOut]
        );
        assert_eq!(
            press(&ctx, Key::ArrowLeft, alt),
            vec![ShortcutCommand::PrevChapter]
        );
        assert_eq!(
            press(&ctx, Key::ArrowRight, alt),
            vec![ShortcutCommand::NextChapter]
        );
        assert_eq!(press(&ctx, Key::G, ctrl), vec![ShortcutCommand::GoTo]);
        assert_eq!(
            press(&ctx, Key::ArrowLeft, alt_shift),
            vec![ShortcutCommand::Back],
            "explicit Shift binding wins over Alt+Left chapter shortcut"
        );
        assert_eq!(
            press(&ctx, Key::ArrowRight, alt_shift),
            vec![ShortcutCommand::Forward],
            "explicit Shift binding wins over Alt+Right chapter shortcut"
        );
        assert_eq!(
            press(&ctx, Key::PageDown, Modifiers::NONE),
            vec![ShortcutCommand::PageDown]
        );
        assert_eq!(
            press(&ctx, Key::PageUp, Modifiers::NONE),
            vec![ShortcutCommand::PageUp]
        );
        assert_eq!(
            press(&ctx, Key::ArrowDown, Modifiers::NONE),
            vec![ShortcutCommand::LineDown]
        );
        assert_eq!(
            press(&ctx, Key::ArrowUp, Modifiers::NONE),
            vec![ShortcutCommand::LineUp]
        );
        assert_eq!(press(&ctx, Key::F, ctrl), vec![ShortcutCommand::Search]);
        assert_eq!(press(&ctx, Key::B, ctrl), vec![ShortcutCommand::Bookmark]);
        assert_eq!(
            press(&ctx, Key::F3, Modifiers::NONE),
            vec![ShortcutCommand::NextMatch]
        );
        assert_eq!(
            press(
                &ctx,
                Key::F3,
                Modifiers {
                    shift: true,
                    ..Modifiers::NONE
                }
            ),
            vec![ShortcutCommand::PreviousMatch],
            "explicit Shift binding wins over shift-neutral F3"
        );
        assert_eq!(
            press(&ctx, Key::F11, Modifiers::NONE),
            vec![ShortcutCommand::ToggleFullscreen]
        );

        // Modifiers must match: Ctrl+O is not Alt+O or plain O, Ctrl+Alt+O is not Ctrl+O.
        assert!(press(&ctx, Key::O, Modifiers::NONE).is_empty());
        assert!(press(&ctx, Key::O, alt).is_empty());
        assert!(press(
            &ctx,
            Key::O,
            Modifiers {
                ctrl: true,
                alt: true,
                ..Modifiers::NONE
            }
        )
        .is_empty());

        // Extra Shift is ignored unless the binding requires it (Ctrl+Shift+Equals still zooms).
        assert_eq!(
            press(
                &ctx,
                Key::Equals,
                Modifiers {
                    ctrl: true,
                    shift: true,
                    ..Modifiers::NONE
                }
            ),
            vec![ShortcutCommand::ZoomIn]
        );
        assert_eq!(
            press(
                &ctx,
                Key::PageDown,
                Modifiers {
                    shift: true,
                    ..Modifiers::NONE
                }
            ),
            vec![ShortcutCommand::PageDown]
        );
    }

    #[test]
    fn custom_bindings_replace_defaults_and_unbind_commands() {
        let ctx = egui::Context::default();
        let mut shortcuts = KeyboardShortcuts::default();
        shortcuts
            .assign(
                ShortcutCommand::PageDown,
                0,
                KeyBinding::new(BindingKey::Space),
            )
            .unwrap();
        shortcuts.remove(ShortcutCommand::OpenFile, 0);

        let raw = RawInput {
            events: vec![
                key_event(Key::PageDown, true, Modifiers::NONE),
                key_event(Key::PageDown, false, Modifiers::NONE),
            ],
            ..Default::default()
        };
        let mut old_page_down = Vec::new();
        let mut output = ctx.run_ui(raw, |ui| {
            old_page_down = pressed_commands(ui.ctx(), &shortcuts);
        });
        output.textures_delta.clear();
        assert!(old_page_down.is_empty(), "old PageDown binding is gone");

        let raw = RawInput {
            events: vec![
                key_event(Key::Space, true, Modifiers::NONE),
                key_event(Key::Space, false, Modifiers::NONE),
            ],
            ..Default::default()
        };
        let mut new_page_down = Vec::new();
        let mut output = ctx.run_ui(raw, |ui| {
            new_page_down = pressed_commands(ui.ctx(), &shortcuts);
        });
        output.textures_delta.clear();
        assert_eq!(new_page_down, vec![ShortcutCommand::PageDown]);

        assert_eq!(
            first_binding_label(&shortcuts, ShortcutCommand::PageDown).as_deref(),
            Some("Space")
        );
        assert_eq!(
            first_binding_label(&shortcuts, ShortcutCommand::OpenFile),
            None
        );
        assert_eq!(KeyBinding::ctrl(BindingKey::O).label(), "Ctrl+O");
        assert_eq!(KeyBinding::alt(BindingKey::ArrowLeft).label(), "Alt+Left");
        assert_eq!(KeyBinding::new(BindingKey::PageUp).label(), "Page Up");
    }

    #[test]
    fn capture_reads_keys_modifiers_and_clear() {
        let ctx = egui::Context::default();
        let none = Modifiers::NONE;
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };

        assert_eq!(
            capture(&ctx, vec![key_event(Key::O, true, ctrl)]),
            Some(Capture::Key(KeyBinding::ctrl(BindingKey::O)))
        );
        assert_eq!(
            capture(
                &ctx,
                vec![key_event(
                    Key::ArrowRight,
                    true,
                    Modifiers {
                        alt: true,
                        ..Modifiers::NONE
                    }
                )]
            ),
            Some(Capture::Key(KeyBinding::alt(BindingKey::ArrowRight)))
        );
        // Release events and modifier-only frames are ignored; Escape stays free
        // for closing the settings window.
        assert_eq!(capture(&ctx, vec![key_event(Key::O, false, none)]), None);
        assert_eq!(
            capture(&ctx, vec![key_event(Key::Escape, true, none)]),
            None
        );
        // A held key sends repeat events after the first key-down; repeats are
        // ignored by the recorder (egui only marks a repeat after the key-down).
        assert_eq!(
            capture(&ctx, vec![key_event(Key::A, true, none)]),
            Some(Capture::Key(KeyBinding::new(BindingKey::A)))
        );
        let repeated = Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: none,
        };
        assert_eq!(capture(&ctx, vec![repeated]), None);
        // Backspace/Delete clear the binding.
        assert_eq!(
            capture(&ctx, vec![key_event(Key::Backspace, true, none)]),
            Some(Capture::Clear)
        );
        assert_eq!(
            capture(&ctx, vec![key_event(Key::Delete, true, none)]),
            Some(Capture::Clear)
        );
        // Only F3 and F11 are bindable function keys.
        assert_eq!(
            capture(&ctx, vec![key_event(Key::F3, true, none)]),
            Some(Capture::Key(KeyBinding::new(BindingKey::F3)))
        );
        assert_eq!(
            capture(
                &ctx,
                vec![
                    key_event(Key::F3, false, none),
                    key_event(
                        Key::F3,
                        true,
                        Modifiers {
                            shift: true,
                            ..Modifiers::NONE
                        }
                    )
                ]
            ),
            Some(Capture::Key(KeyBinding::shift(BindingKey::F3)))
        );
        assert_eq!(
            capture(&ctx, vec![key_event(Key::F11, true, none)]),
            Some(Capture::Key(KeyBinding::new(BindingKey::F11)))
        );
        assert_eq!(capture(&ctx, vec![key_event(Key::F5, true, none)]), None);
    }
}
