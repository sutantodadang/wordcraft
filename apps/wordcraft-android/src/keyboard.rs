//! Delivers GameActivity's keyboard callbacks to the focused egui editor.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use craft::host::Wake;
use egui::output::{IMEOutput, IMESurroundingText, ImeChangeCause};
use egui::{Context, Event, FullOutput, ImeEvent, ImeResetId, RawInput, plugin::Plugin};
use jni::objects::{JObject, JString, JValue};
use jni::{Env, JavaVM, jni_sig, jni_str, native_method};

use crate::activity::{Activity, lock};
use crate::text_delta::{byte_offset, suffix_edit};

static CURRENT: Mutex<Weak<KeyboardEvents>> = Mutex::new(Weak::new());
static NEXT_CONTEXT: AtomicI64 = AtomicI64::new(1);

enum Signal {
    Reset,
    Text { text: String, compose_start: i32, compose_end: i32 },
}

pub(crate) struct KeyboardEvents {
    queue: Mutex<Vec<(i64, Signal)>>,
    wake: Wake,
}

pub(crate) struct Keyboard {
    activity: Activity,
    events: Weak<KeyboardEvents>,
    current: Option<IMEOutput>,
    context: i64,
    reset_pending: bool,
    reset_request: Option<ImeResetId>,
    committed: String,
    preedit: String,
}

impl Keyboard {
    pub(crate) fn install(ctx: &Context, activity: Activity, wake: Wake) -> Arc<KeyboardEvents> {
        let events = Arc::new(KeyboardEvents { queue: Mutex::new(Vec::new()), wake });
        let weak = Arc::downgrade(&events);
        *lock(&CURRENT) = weak.clone();
        ctx.add_plugin(Self {
            activity,
            events: weak,
            current: None,
            context: 0,
            reset_pending: false,
            reset_request: None,
            committed: String::new(),
            preedit: String::new(),
        });
        events
    }

    fn update_context(&mut self, next: Option<IMEOutput>) {
        let owner = |output: &Option<IMEOutput>| output.as_ref().map(|ime| (ime.owner, ime.context_generation));
        let changed_owner = owner(&next) != owner(&self.current);
        let changed_by_app = next.as_ref().is_some_and(|current| {
            self.current.as_ref().is_some_and(|previous| {
                (current.change_cause == ImeChangeCause::Other && current.surrounding_text != previous.surrounding_text)
                    || (current.reset_request != previous.reset_request && current.reset_request.is_some())
            })
        });
        self.current = next;
        if changed_owner || changed_by_app {
            self.reset();
        }
    }

    fn input(&mut self, raw: &mut RawInput) {
        let Some(events) = self.events.upgrade() else { return };
        let signals = std::mem::take(&mut *lock(&events.queue));
        let accepts_text = self.current.is_some() && raw.focused;
        if accepts_text && !self.reset_pending {
            self.acknowledge_reset(raw);
        }
        for (context, signal) in signals {
            if context != self.context {
                continue;
            }
            match signal {
                Signal::Reset => {
                    // The Android picker can cover the window while the reset completes.
                    self.reset_pending = false;
                    if accepts_text {
                        self.acknowledge_reset(raw);
                    }
                }
                Signal::Text { text, compose_start, compose_end } if accepts_text && !self.reset_pending => {
                    self.text(&text, compose_start, compose_end, &mut raw.events);
                }
                Signal::Text { .. } => {}
            }
        }
    }

    fn acknowledge_reset(&mut self, raw: &mut RawInput) {
        if let Some(id) = self.reset_request.take() {
            raw.events.push(Event::ImeResetCompleted { request_id: id });
        }
    }

    fn reset(&mut self) {
        self.context = NEXT_CONTEXT.fetch_add(1, Ordering::Relaxed);
        self.committed.clear();
        self.preedit.clear();
        if let Some(IMEOutput { surrounding_text: IMESurroundingText::Available(payload), .. }) = &self.current
            && let Some(prefix) = payload.text.get(..payload.cursor.min(payload.anchor))
        {
            let start = prefix.ceil_char_boundary(prefix.len().saturating_sub(256));
            self.committed.push_str(&prefix[start..]);
        }
        self.reset_pending = true;
        self.reset_request = self.current.as_ref().and_then(|ime| ime.reset_request);
        let result = JavaVM::singleton().and_then(|vm| {
            vm.attach_current_thread_for_scope(|env| -> jni::errors::Result<()> {
                let prefix = JString::from_str(env, &self.committed)?;
                env.call_method(
                    self.activity.as_ref(),
                    jni_str!("resetKeyboard"),
                    jni_sig!((context: jlong, prefix: JString) -> void),
                    &[JValue::Long(self.context), JValue::Object(prefix.as_ref())],
                )?;
                Ok(())
            })
        });
        if let Err(error) = result {
            eprintln!("Android keyboard context could not be set: {error}");
        }
    }

    fn text(&mut self, text: &str, compose_start: i32, compose_end: i32, events: &mut Vec<Event>) {
        let (committed, preedit) = if let (Some(start), Some(end)) = (byte_offset(text, compose_start), byte_offset(text, compose_end))
            && let Some(composition) = text.get(start..end)
            && !composition.is_empty()
        {
            // State is seeded with the prefix before the caret. The active word is at its end.
            if end != text.len() {
                return;
            }
            (&text[..start], composition)
        } else {
            (text, "")
        };
        let (before_bytes, inserted) = suffix_edit(&self.committed, committed);
        let changed = before_bytes != 0 || !inserted.is_empty();
        if before_bytes != 0 {
            events.push(Event::Ime(ImeEvent::DeleteSurroundingBytes { before_bytes, after_bytes: 0 }));
        }
        if changed {
            events.push(Event::Ime(ImeEvent::Commit(inserted.to_owned())));
        }
        if (changed && !preedit.is_empty()) || (!changed && self.preedit != preedit) {
            events.push(Event::Ime(ImeEvent::Preedit { text: preedit.to_owned(), active_range_chars: None }));
        }
        committed.clone_into(&mut self.committed);
        preedit.clone_into(&mut self.preedit);
    }
}

impl Plugin for Keyboard {
    fn debug_name(&self) -> &'static str {
        "WordCraft Android keyboard"
    }

    fn input_hook(&mut self, _ctx: &Context, raw: &mut RawInput) {
        self.input(raw);
    }

    fn output_hook(&mut self, _ctx: &Context, output: &mut FullOutput) {
        self.update_context(output.platform_output.ime.clone());
    }
}

fn enqueue(context: i64, signal: Signal) {
    if let Some(events) = lock(&CURRENT).upgrade() {
        lock(&events.queue).push((context, signal));
        events.wake.wake();
    }
}

const _: jni::NativeMethod = native_method! {
    java_type = ai.storyteller.wordcraft.WordCraftActivity,
    extern fn keyboard_reset(context: jlong),
};
fn keyboard_reset(_env: &mut Env<'_>, _activity: JObject<'_>, context: i64) -> jni::errors::Result<()> {
    enqueue(context, Signal::Reset);
    Ok(())
}

const _: jni::NativeMethod = native_method! {
    java_type = ai.storyteller.wordcraft.WordCraftActivity,
    extern fn keyboard_text(context: jlong, text: JString, start: jint, end: jint),
};
fn keyboard_text(
    env: &mut Env<'_>,
    _activity: JObject<'_>,
    context: i64,
    text: JString<'_>,
    compose_start: i32,
    compose_end: i32,
) -> jni::errors::Result<()> {
    enqueue(context, Signal::Text { text: text.try_to_string(env)?, compose_start, compose_end });
    Ok(())
}
