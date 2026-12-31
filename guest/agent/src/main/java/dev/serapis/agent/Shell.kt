package dev.serapis.agent

import java.io.File

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager

/** The small set of guest actions M1 needs. */
object Shell {
    /** Run a command and return its exit code and combined output, without throwing on failure. */
    fun run(vararg command: String): Pair<Int, String> {
        val process = ProcessBuilder(*command).redirectErrorStream(true).start()
        val output = process.inputStream.use { it.readBytes().toString(Charsets.UTF_8) }
        return process.waitFor() to output
    }

    fun exec(vararg command: String): String {
        val (code, output) = run(*command)
        check(code == 0) { "${command.joinToString(" ")} exited $code: ${output.trim()}" }
        return output
    }

    /**
     * True once Android's framework has finished booting (`sys.boot_completed=1`). Uses `getprop`
     * because `SystemProperties` is a hidden API; a failed probe reports false so callers retry.
     */
    fun bootCompleted(): Boolean = try {
        val (code, output) = run("getprop", "sys.boot_completed")
        code == 0 && output.trim() == "1"
    } catch (_: Exception) {
        false
    }

    /**
     * Launches the package's default activity through the framework. `monkey` runs as the app uid
     * and is killed (exit 137), while `getLaunchIntentForPackage` + `startActivity` runs in-process
     * with the agent's own identity. A non-null [displayId] targets a secondary scanout through
     * [WindowBridge].
     */
    fun launch(context: Context, packageName: String, displayId: Int? = null): Int? {
        val intent = context.packageManager.getLaunchIntentForPackage(packageName)
            ?: error("$packageName has no launcher activity")
        intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return WindowBridge.launch(context, intent, WindowBridge.targetDisplay(displayId))
    }

    /**
     * Stops the package's task and processes with `am force-stop`.
     *
     * The package lookup runs first: `am` does not reliably fail for a name that matches nothing,
     * so a missing package must be an error here instead of a stop that silently did nothing. A
     * non-zero exit from `am` throws through [exec] rather than reporting success.
     */
    fun forceStop(context: Context, packageName: String) {
        try {
            context.packageManager.getPackageInfo(
                packageName,
                PackageManager.PackageInfoFlags.of(0),
            )
        } catch (_: PackageManager.NameNotFoundException) {
            error("$packageName is not installed")
        }
        exec("am", "force-stop", packageName)
    }

    /**
     * PNG bytes of the current screen. `screencap` needs a system app, which this is. The temp
     * file goes in [directory] (the device-protected cache), which exists before the user unlocks.
     */
    fun screenshot(directory: File): ByteArray {
        val file = File.createTempFile("serapis-shot", ".png", directory)
        try {
            exec("screencap", "-p", file.absolutePath)
            return file.readBytes()
        } finally {
            file.delete()
        }
    }
}