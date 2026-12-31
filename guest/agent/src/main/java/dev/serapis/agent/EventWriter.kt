package dev.serapis.agent

import android.util.Log
import java.io.DataOutputStream
import java.io.File

/**
 * Writes the `hvc4` event channel: one `boot_completed` event, then a heartbeat every second.
 *
 * The supervisor waits for the event before it reports the guest ready, and uses the heartbeats
 * to keep its watchdog quiet. `boot_completed` is written only after the framework sets
 * `sys.boot_completed=1`, so `ready` means Android finished booting, not merely that the agent
 * opened its channels.
 */
class EventWriter(private val device: File) {
    fun run() {
        try {
            DataOutputStream(device.outputStream().buffered()).use { output ->
                Log.i(TAG, "opening ${device.absolutePath}")
                while (!Shell.bootCompleted()) {
                    Thread.sleep(500)
                }
                Log.i(TAG, "framework ready: sys.boot_completed=1")
                Frames.write(output, Frames.EVENT, "boot_completed".toByteArray(Charsets.UTF_8))
                while (true) {
                    Thread.sleep(1_000)
                    Frames.write(output, Frames.HEARTBEAT, ByteArray(0))
                }
            }
        } catch (error: Exception) {
            Log.e(TAG, "event channel stopped", error)
        }
    }

    private companion object {
        const val TAG = "SerapisAgent"
    }
}
