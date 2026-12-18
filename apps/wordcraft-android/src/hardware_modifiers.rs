//! The Android winit backend delivers modifier keys without modifier snapshots.

use craft::ui::runtime::commands::ClipboardHandle;
use egui::{Context, Event, Key, Modifiers, RawInput};

#[derive(Default)]
pub(crate) struct HardwareModifiers {
    control: [bool; 2],
    shift: [bool; 2],
    alt: [bool; 2],
}

impl HardwareModifiers {
    pub(crate) fn apply(&mut self, ctx: &Context, input: &mut RawInput) {
        let events = std::mem::take(&mut input.events);
        input.events.reserve(events.len());
        for mut event in events {
            match &mut event {
                Event::Key { key, physical_key, pressed, modifiers, .. } => {
                    let before = self.current();
                    self.set_held(physical_key.unwrap_or(*key), *pressed);
                    *modifiers = self.current();
                    if *modifiers != before {
                        input.events.push(Event::ModifiersChanged(*modifiers));
                    }
                    // egui-winit emits a clipboard event for Shift+Insert only on Windows.
                    if *key == Key::Insert && *pressed && *modifiers == Modifiers::SHIFT {
                        let text = ClipboardHandle::of(ctx).read_text().ok().flatten().unwrap_or_default();
                        input.events.push(Event::Paste(text));
                        continue;
                    }
                }
                Event::PointerButton { modifiers, .. } | Event::MouseWheel { modifiers, .. } => {
                    *modifiers = self.current();
                }
                // The backend can also emit printable text for a shortcut. Keep text from AltGr layouts.
                Event::Text(_) if self.control.contains(&true) && !self.alt[1] => continue,
                Event::WindowFocused(false) => *self = Self::default(),
                _ => {}
            }
            input.events.push(event);
        }
        if !input.focused {
            *self = Self::default();
        }
    }

    fn set_held(&mut self, key: Key, pressed: bool) {
        match key {
            Key::ControlLeft => self.control[0] = pressed,
            Key::ControlRight => self.control[1] = pressed,
            Key::ShiftLeft => self.shift[0] = pressed,
            Key::ShiftRight => self.shift[1] = pressed,
            Key::AltLeft => self.alt[0] = pressed,
            Key::AltRight => self.alt[1] = pressed,
            _ => {}
        }
    }

    fn current(&self) -> Modifiers {
        let ctrl = self.control.contains(&true);
        Modifiers { ctrl, command: ctrl, shift: self.shift.contains(&true), alt: self.alt.contains(&true), ..Modifiers::NONE }
    }
}
