#[cfg(target_os = "android")]
mod activity;
#[cfg(target_os = "android")]
mod app;
#[cfg(target_os = "android")]
mod files;
#[cfg(target_os = "android")]
mod hardware_modifiers;
#[cfg(target_os = "android")]
mod keyboard;
#[cfg(any(test, target_os = "android"))]
mod text_delta;

// SAFETY: android-activity calls this single symbol with its AndroidApp and the Rust ABI.
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
fn android_main(android: winit::platform::android::activity::AndroidApp) {
    app::run(android);
}
