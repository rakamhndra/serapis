package dev.serapis.agent

import android.app.ActivityManager
import android.content.Context
import android.util.Log

/** Task 7 runtime diagnostics: SurfaceFlinger layer count and guest available memory. */
object RuntimeStats {
    /** Counts the non-blank lines of a `dumpsys SurfaceFlinger --list` dump. */
    fun layerCount(dump: String): Int =
        dump.lineSequence().count { it.isNotBlank() }

    /** Reads one snapshot from a layer dump and the guest memory service. */
    fun read(context: Context, dump: String): Snapshot {
        val manager = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
        val info = ActivityManager.MemoryInfo()
        manager.getMemoryInfo(info)
        return Snapshot(layerCount(dump), info.availMem / 1024)
    }

    /** One snapshot serialized into the agent reply. */
    data class Snapshot(val surfaceLayers: Int, val memAvailKb: Long) {
        fun json(): String =
            "{\"surface_layers\":$surfaceLayers,\"mem_avail_kb\":$memAvailKb}"
    }

    /** Logs the snapshot so the host log capture carries the same numbers. */
    fun log(snapshot: Snapshot) {
        Log.i(
            WindowBridge.TAG,
            "runtime_stats surface_layers=${snapshot.surfaceLayers} mem_avail_kb=${snapshot.memAvailKb}",
        )
    }
}
