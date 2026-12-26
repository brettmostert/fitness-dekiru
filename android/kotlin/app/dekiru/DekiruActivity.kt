package app.dekiru

import android.os.Handler
import android.os.Looper
import android.view.WindowManager
import dev.rune.RuneActivity

/**
 * Rune's activity, plus what Rune doesn't do on Android yet: keeping the screen on through a
 * workout, so the clock and cues don't stop when the phone would sleep. The app says whether it
 * wants that (`DekiruNative.wantsAwake`); this checks once a second while the app is in front.
 */
class DekiruActivity : RuneActivity() {
    private val handler = Handler(Looper.getMainLooper())
    private var awake = false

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
            handler.postDelayed(this, 1000)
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
}

/** Calls into the app's Rust library (`libdekiru_android.so`, loaded by RuneActivity). */
object DekiruNative {
    @JvmStatic external fun wantsAwake(): Boolean
}
