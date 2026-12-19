package dev.serapis.fixture

import android.app.Activity
import android.content.res.Configuration
import android.os.Bundle
import android.util.Log
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.widget.TextView

/** Debug-only probe app: logs keys and touches so routing can be verified per window. */
class MainActivity : Activity() {
    private var keys = 0
    private var touches = 0
    private lateinit var label: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        label = TextView(this).apply {
            gravity = Gravity.CENTER
            textSize = 28f
            text = "fixture ${packageName}\nkeys=$keys touches=$touches"
        }
        setContentView(label)
        Log.i("INPUT_FIXTURE", "ready pkg=$packageName")
        logConfig("create")
        label.post { logConfig("layout") }
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        Log.i("INPUT_FIXTURE", "onConfigurationChanged pkg=$packageName")
        logConfig("onConfigurationChanged")
        label.post { logConfig("layout") }
    }

    private fun logConfig(event: String) {
        val config = resources.configuration
        Log.i(
            "INPUT_FIXTURE",
            "config pkg=$packageName event=$event screenWidthDp=${config.screenWidthDp} " +
                "screenHeightDp=${config.screenHeightDp} densityDpi=${config.densityDpi} " +
                "viewWidth=${label.width} viewHeight=${label.height}",
        )
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        keys++
        label.text = "fixture ${packageName}\nkeys=$keys touches=$touches"
        Log.i("INPUT_FIXTURE", "pkg=$packageName key=$keyCode count=$keys")
        return true
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        touches++
        label.text = "fixture ${packageName}\nkeys=$keys touches=$touches"
        Log.i(
            "INPUT_FIXTURE",
            "pkg=$packageName action=${event.actionMasked} x=${event.x.toInt()} y=${event.y.toInt()} count=$touches",
        )
        return true
    }
}
