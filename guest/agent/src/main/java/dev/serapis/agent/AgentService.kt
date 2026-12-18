package dev.serapis.agent

import android.app.Service
import android.content.Intent
import android.os.IBinder
import android.util.Log
import java.io.File
import kotlin.concurrent.thread

/** Opens the two channels when the system starts the service. */
class AgentService : Service() {
    override fun onCreate() {
        super.onCreate()
        val hvc3 = File("/dev/hvc3")
        val hvc4 = File("/dev/hvc4")
        makeRaw(hvc3)
        makeRaw(hvc4)
        thread(name = "serapis-input-bind", isDaemon = true) {
            repeat(60) {
                val bound = try {
                    WindowBridge.bindTouchscreens(applicationContext)
                } catch (error: Throwable) {
                    Log.i(WindowBridge.TAG, "touch_bind_error=${error.javaClass.simpleName}: ${error.message}")
                    0
                }
                if (bound > 0) return@thread
                Thread.sleep(1000)
            }
        }
        thread(name = "serapis-hvc3", isDaemon = true) {
            HvcServer(hvc3, Commands(applicationContext)).run()
        }
        thread(name = "serapis-hvc4", isDaemon = true) {
            EventWriter(hvc4).run()
        }
    }

    /**
     * A virtio-console port appears as a tty, and a tty cooks and echoes input by default. The
     * frame protocol is byte-exact, so the port has to stay in raw mode. Closing the fd that set
     * raw mode lets the tty fall back to its default, so a small shell holds the fd open for the
     * lifetime of the service instead.
     */
    private fun makeRaw(device: File) {
        try {
            val process = ProcessBuilder(
                "/system/bin/sh",
                "-c",
                "exec < ${device.absolutePath}; " +
                    "/system/bin/stty raw -echo -icanon && echo READY; " +
                    "exec /system/bin/sleep 1000000000",
            )
                .redirectErrorStream(true)
                .start()

            // Wait until stty has actually run, then leave the shell holding the descriptor.
            // Without the wait, the boot event can reach the supervisor before the port is raw.
            val ready = java.util.concurrent.CountDownLatch(1)
            thread(name = "serapis-raw-${device.name}", isDaemon = true) {
                try {
                    process.inputStream.bufferedReader().useLines { lines ->
                        for (line in lines) {
                            if (line.trim() == "READY") {
                                ready.countDown()
                                break
                            }
                        }
                    }
                } catch (_: Exception) {
                }
            }
            if (!ready.await(2, java.util.concurrent.TimeUnit.SECONDS)) {
                Log.w(TAG, "stty did not confirm raw mode for ${device.absolutePath}")
            }
        } catch (error: Exception) {
            Log.e(TAG, "stty failed for ${device.absolutePath}", error)
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int = START_STICKY

    override fun onBind(intent: Intent?): IBinder? = null

    private companion object {
        const val TAG = "SerapisAgent"
    }
}
