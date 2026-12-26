//! Dekiru on Android. Rune's activity (here `app.dekiru.DekiruActivity`, kotlin/) loads this
//! library (`libdekiru_android.so`) and runs the app; everything else is the `dekiru` library, as
//! on the desktop.
//!
//! Build and run on an emulator or phone: see docs/android.md.

rune::android_main!(dekiru::run);

/// Whether the screen should stay on: through a workout. `DekiruActivity` asks once a second,
/// since Rune's own keep-awake does nothing on Android yet.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_dekiru_DekiruNative_wantsAwake(_env: *mut std::ffi::c_void, _class: *mut std::ffi::c_void) -> u8 {
    u8::from(dekiru::KEEP_AWAKE.load(std::sync::atomic::Ordering::Relaxed))
}
