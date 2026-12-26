package app.dekiru

import android.Manifest
import android.content.pm.PackageManager
import android.os.Handler
import android.os.Looper
import android.view.WindowManager
import dev.rune.RuneActivity

/**
 * Rune's activity, plus what Rune doesn't do on Android yet:
 * - keeping the screen on through a workout, so the clock and cues don't stop when the phone
 *   would sleep (`DekiruNative.wantsAwake`);
 * - asking for the microphone when the voice coach starts listening (`DekiruNative.wantsMic`).
 *
 * It asks the app twice a second while the app is in front.
 */
class DekiruActivity : RuneActivity() {
    private val handler = Handler(Looper.getMainLooper())
    private var awake = false
    private var asking = false

    private val check = object : Runnable {
        override fun run() {
            val want = DekiruNative.wantsAwake()
            if (want != awake) {
                awake = want
                if (want) {
                    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                } else {
                    window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                }
            }
            val mic = DekiruNative.wantsMic()
            if (mic != 0) {
                // Allowed, perhaps since in Settings: say so whatever was said before.
                if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
                    DekiruNative.micAnswer(true)
                } else if (mic == 1 && !asking) {
                    asking = true
                    requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), REQUEST_MIC)
                }
            }
            handler.postDelayed(this, 500)
        }
    }

    override fun onResume() {
        super.onResume()
        handler.post(check)
    }

    override fun onPause() {
        handler.removeCallbacks(check)
        super.onPause()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        if (requestCode == REQUEST_MIC) {
            asking = false
            DekiruNative.micAnswer(grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED)
            return
        }
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    }

    private companion object {
        const val REQUEST_MIC = 0xD0C
    }
}

/** Calls into the app's Rust library (`libdekiru_android.so`, loaded by RuneActivity). */
object DekiruNative {
    @JvmStatic external fun wantsAwake(): Boolean
    @JvmStatic external fun wantsMic(): Int
    @JvmStatic external fun micAnswer(allowed: Boolean)
}
