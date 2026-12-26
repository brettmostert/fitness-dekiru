//! Dekiru on Android. Rune's activity (here `app.dekiru.DekiruActivity`, kotlin/) loads this
//! library (`libdekiru_android.so`) and runs the app; everything else is the `dekiru` library, as
//! on the desktop.
//!
//! Build and run on an emulator or phone: see docs/android.md.

rune::android_main!(dekiru::run);

#[cfg(target_os = "android")]
mod activity {
    //! What `DekiruActivity` asks the app (`DekiruNative`), for what Rune doesn't do on Android yet.
    use std::ffi::c_void;
    use std::sync::atomic::Ordering;

    /// Whether the screen should stay on: through a workout.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_dekiru_DekiruNative_wantsAwake(_env: *mut c_void, _class: *mut c_void) -> u8 {
        u8::from(dekiru::KEEP_AWAKE.load(Ordering::Relaxed))
    }

    /// The microphone: 0 not wanted, 1 wanted and not asked for yet, 2 wanted and answered.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_dekiru_DekiruNative_wantsMic(_env: *mut c_void, _class: *mut c_void) -> i32 {
        match (dekiru::WANTS_MIC.load(Ordering::Relaxed), dekiru::MIC.load(Ordering::Relaxed)) {
            (false, _) => 0,
            (true, 0) => 1,
            (true, _) => 2,
        }
    }

    /// Android's answer: the microphone is allowed or not.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_app_dekiru_DekiruNative_micAnswer(_env: *mut c_void, _class: *mut c_void, allowed: u8) {
        dekiru::MIC.store(if allowed != 0 { 1 } else { 2 }, Ordering::Relaxed);
    }
}
