//! Share the Java activity reference between its own thread and the Rust runner.

use std::sync::{Arc, Mutex, MutexGuard};

use jni::objects::JObject;
use jni::refs::Global;
use jni::{Env, JavaVM, jni_sig, jni_str, native_method};

pub(crate) type Activity = Arc<Global<JObject<'static>>>;
static CURRENT: Mutex<Option<Activity>> = Mutex::new(None);

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

pub(crate) fn current() -> Option<Activity> {
    lock(&CURRENT).clone()
}

pub(crate) fn show_startup_error() {
    if let (Some(activity), Ok(vm)) = (current(), JavaVM::singleton()) {
        let _ = vm.attach_current_thread_for_scope(|env| -> jni::errors::Result<()> {
            env.call_method(activity.as_ref(), jni_str!("showStartupError"), jni_sig!(() -> void), &[])?;
            Ok(())
        });
    }
}

const _: jni::NativeMethod = native_method! {
    java_type = ai.storyteller.wordcraft.WordCraftActivity,
    extern fn attach(),
};
fn attach<'local>(env: &mut Env<'local>, activity: JObject<'local>) -> jni::errors::Result<()> {
    *lock(&CURRENT) = Some(Arc::new(env.new_global_ref(activity)?));
    Ok(())
}

const _: jni::NativeMethod = native_method! {
    java_type = ai.storyteller.wordcraft.WordCraftActivity,
    extern fn detach(),
};
fn detach<'local>(env: &mut Env<'local>, activity: JObject<'local>) -> jni::errors::Result<()> {
    let mut current = lock(&CURRENT);
    if let Some(previous) = current.as_ref()
        && env.is_same_object(previous.as_ref(), &activity)?
    {
        *current = None;
    }
    Ok(())
}
