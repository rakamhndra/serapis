package dev.serapis.agent

import android.content.Context
import android.content.pm.PackageManager
import android.util.Base64
import java.io.File
import java.io.FileOutputStream
import java.io.OutputStream
import org.json.JSONArray
import org.json.JSONObject

/** M1 serves the status, launch, stop, screenshot and install methods. */
class Commands(private val context: Context) {
    private var upload: File? = null
    private var uploadOut: OutputStream? = null
    private var reinstall: Boolean = false

    fun dispatch(payload: ByteArray): ByteArray {
        val request = try {
            Json.parse(payload)
        } catch (error: Exception) {
            return Json.error(0, "invalid request: ${error.message}")
        }

        return try {
            when (request.method) {
                "get_status" -> Json.result(
                    request.id,
                    JSONObject()
                        .put("boot_state", if (Shell.bootCompleted()) "ready" else "booting")
                        .put("agent_version", "0.1.0")
                        .toString(),
                )
                "launch_app" -> launch(request)
                "focus_task" -> focusTask(request)
                "resize_task" -> resizeTask(request)
                "close_task" -> closeTask(request)
                "get_app_icon" -> appIcon(request)
                "get_app_label" -> appLabel(request)
                "get_runtime_stats" -> runtimeStats(request)
                "stop_app" -> stop(request)
                "get_screenshot" -> screenshot(request)
                "list_packages" -> listPackages(request)
                "install_package" -> install(request)
                else -> Json.error(request.id, "unknown method: ${request.method}")
            }
        } catch (error: Exception) {
            resetUpload()
            Json.error(request.id, error.message ?: "command failed")
        }
    }

    /**
     * The control API calls the field `package_name`; `package` is the pre-rename key that older
     * hosts still send, so both spellings reach the same package.
     */
    private fun packageName(request: Json.Request): String =
        request.params.optString("package_name").ifEmpty { request.params.optString("package") }

    private fun launch(request: Json.Request): ByteArray {
        val name = packageName(request)
        if (name.isEmpty()) {
            return Json.error(request.id, "package is required")
        }
        val displayId = if (!request.params.isNull("display_id")) {
            try {
                WindowBridge.parseDisplayId(request.params.opt("display_id"))
            } catch (error: IllegalArgumentException) {
                return Json.error(request.id, error.message ?: "invalid display_id")
            }
        } else {
            null
        }
        val taskId = Shell.launch(context, name, displayId)
        return Json.result(request.id, WindowBridge.launchResult(taskId))
    }

    private fun focusTask(request: Json.Request): ByteArray {
        val raw = if (request.params.isNull("task_id")) null else request.params.opt("task_id")
        val info = try {
            val taskId = WindowBridge.parseDisplayId(raw)
            if (taskId == null) {
                WindowBridge.focused(context)
                    ?: return Json.error(request.id, "no focused task is available")
            } else {
                WindowBridge.focus(context, taskId)
            }
        } catch (error: Throwable) {
            val cause = error.cause ?: error
            return Json.error(request.id, cause.message ?: "focus failed")
        }
        return Json.result(
            request.id,
            WindowBridge.focusResult(info.taskId, info.displayId),
        )
    }

    private fun resizeTask(request: Json.Request): ByteArray {
        val taskId = try {
            if (request.params.isNull("task_id")) {
                return Json.error(request.id, "task_id is required")
            }
            WindowBridge.parsePositiveInt("task_id", request.params.opt("task_id"))
        } catch (error: IllegalArgumentException) {
            return Json.error(request.id, error.message ?: "invalid task_id")
        }
        val fields = listOf("width", "height", "dpi")
        val values = IntArray(fields.size)
        for ((index, name) in fields.withIndex()) {
            if (request.params.isNull(name)) {
                return Json.error(request.id, "$name is required")
            }
            try {
                values[index] = WindowBridge.parsePositiveInt(name, request.params.opt(name))
            } catch (error: IllegalArgumentException) {
                return Json.error(request.id, error.message ?: "invalid $name")
            }
        }
        val info = try {
            WindowBridge.resize(context, taskId, values[0], values[1], values[2])
        } catch (error: Throwable) {
            val message = error.message ?: error.cause?.message ?: "resize failed"
            return Json.error(request.id, message)
        }
        return Json.result(request.id, WindowBridge.resizeResult(info))
    }

    private fun closeTask(request: Json.Request): ByteArray {
        val taskId = try {
            if (request.params.isNull("task_id")) {
                return Json.error(request.id, "task_id is required")
            }
            WindowBridge.parsePositiveInt("task_id", request.params.opt("task_id"))
        } catch (error: IllegalArgumentException) {
            return Json.error(request.id, error.message ?: "invalid task_id")
        }
        val info = try {
            WindowBridge.close(context, taskId)
        } catch (error: Throwable) {
            val cause = error.cause ?: error
            return Json.error(request.id, cause.message ?: "close failed")
        }
        return Json.result(request.id, WindowBridge.closeResult(info))
    }

    /** Renders one installed package's icon as a bounded 96x96 BGRA payload. */
    private fun appIcon(request: Json.Request): ByteArray {
        val name = packageName(request)
        if (name.isEmpty()) {
            return Json.error(request.id, "package is required")
        }
        val payload = try {
            AppIcon.render(context, name)
        } catch (error: PackageManager.NameNotFoundException) {
            return Json.error(request.id, "package not found: $name")
        } catch (error: Throwable) {
            val cause = error.cause ?: error
            val detail = cause.message ?: cause.javaClass.simpleName
            return Json.error(request.id, "icon for $name failed: $detail")
        }
        val encoded = Base64.encodeToString(payload.bgra, Base64.NO_WRAP)
        // The frame limit is 1 MiB, like `screenshot`: an oversized reply desyncs `hvc3`.
        if (encoded.length + 256 > Frames.MAX_FRAME) {
            return Json.error(request.id, "app icon too large for one frame")
        }
        val result = JSONObject()
            .put("package_name", name)
            .put("width", AppIcon.EDGE)
            .put("height", AppIcon.EDGE)
            .put("format", "bgra")
            .put("data", encoded)
        return Json.result(request.id, result.toString())
    }

    /** Returns an installed package's application label as reported by PackageManager. */
    private fun appLabel(request: Json.Request): ByteArray {
        val name = packageName(request)
        if (name.isEmpty()) {
            return Json.error(request.id, "package is required")
        }
        val label = try {
            val info = context.packageManager.getApplicationInfo(
                name,
                PackageManager.ApplicationInfoFlags.of(0),
            )
            context.packageManager.getApplicationLabel(info).toString()
        } catch (error: PackageManager.NameNotFoundException) {
            return Json.error(request.id, "package not found: $name")
        } catch (error: Throwable) {
            val cause = error.cause ?: error
            val detail = cause.message ?: cause.javaClass.simpleName
            return Json.error(request.id, "label for $name failed: $detail")
        }
        val result = JSONObject()
            .put("package_name", name)
            .put("label", label)
        return Json.result(request.id, result.toString())
    }

    /** Task 7 diagnostics: SurfaceFlinger layer count and available guest memory. */
    private fun runtimeStats(request: Json.Request): ByteArray {
        val (code, dump) = Shell.run("dumpsys", "SurfaceFlinger", "--list")
        if (code != 0 || dump.contains("Permission Denial")) {
            return Json.error(request.id, "cannot read SurfaceFlinger layers")
        }
        val snapshot = RuntimeStats.read(context, dump)
        if (snapshot.surfaceLayers <= 0) {
            return Json.error(request.id, "SurfaceFlinger reported no layers")
        }
        RuntimeStats.log(snapshot)
        return Json.result(request.id, snapshot.json())
    }

    /** Stops the app; the package stays installed, so `app list` still reports it. */
    private fun stop(request: Json.Request): ByteArray {
        val name = packageName(request)
        if (name.isEmpty()) {
            return Json.error(request.id, "package is required")
        }
        Shell.forceStop(context, name)
        return Json.result(request.id, "ok")
    }

    /** The installed package names, sorted, so `serapis app list` can show them. */
    private fun listPackages(request: Json.Request): ByteArray {
        val packages = context.packageManager
            .getInstalledPackages(0)
            .map { it.packageName }
            .sorted()
        return Json.result(request.id, JSONObject().put("packages", JSONArray(packages)).toString())
    }

    private fun screenshot(request: Json.Request): ByteArray {
        val png = Shell.screenshot(stagingDir())
        val encoded = Base64.encodeToString(png, Base64.NO_WRAP)
        // The frame limit is 1 MiB. An oversized reply would be rejected by the host and desync
        // `hvc3`, so report it as an error that still fits in one frame.
        if (encoded.length + 64 > Frames.MAX_FRAME) {
            return Json.error(request.id, "screenshot too large for one frame")
        }
        return Json.result(request.id, encoded)
    }

    /**
     * Uploads one APK in pieces: `begin` opens a file, `chunk` appends base64 bytes, and `commit`
     * installs it. The frame limit is 1 MiB, so the caller sends chunks.
     */
    private fun install(request: Json.Request): ByteArray {
        return when (request.params.optString("mode")) {
            "begin" -> {
                resetUpload()
                val name = safeName(request.params.optString("name", "upload.apk"))
                reinstall = request.params.optBoolean("reinstall", false)
                val file = File(stagingDir(), name)
                upload = file
                uploadOut = FileOutputStream(file)
                Json.result(request.id, "started")
            }
            "chunk" -> {
                val out = uploadOut ?: return Json.error(request.id, "no upload in progress")
                try {
                    out.write(Base64.decode(request.params.optString("data"), Base64.DEFAULT))
                } catch (error: Exception) {
                    resetUpload()
                    return Json.error(request.id, "chunk failed: ${error.message}")
                }
                Json.result(request.id, "ok")
            }
            "commit" -> commit(request)
            else -> Json.error(request.id, "unknown install mode")
        }
    }

    private fun commit(request: Json.Request): ByteArray {
        val file = upload ?: return Json.error(request.id, "no upload in progress")
        val packageName = context.packageManager
            .getPackageArchiveInfo(file.absolutePath, 0)
            ?.packageName
        try {
            val args = if (reinstall) {
                arrayOf("pm", "install", "-r", file.absolutePath)
            } else {
                arrayOf("pm", "install", file.absolutePath)
            }
            val (code, output) = Shell.run(*args)
            // `pm install` can exit 0 while printing `Failure [reason]`, so success comes from the
            // output; a non-zero exit is also a failure. Both are reported as a structured result
            // instead of being swallowed by a thrown exception.
            val success = code == 0 && output.contains("Success", ignoreCase = true)
            val result = JSONObject()
                .put("success", success)
                .put("output", output.trim())
            packageName?.let { result.put("package_name", it) }
            if (!success) {
                result.put(
                    "failure_reason",
                    output.trim().lines().lastOrNull { it.isNotBlank() } ?: "install failed",
                )
            }
            return Json.result(request.id, result.toString())
        } finally {
            resetUpload()
        }
    }

    /** Keep the uploaded name inside the cache dir: a client must not escape with `../`. */
    private fun safeName(raw: String): String =
        File(raw).name.takeUnless { it.isBlank() || it == "." || it == ".." } ?: "upload.apk"

    /**
     * Staging for uploads and screenshots. The service is `directBootAware`, so it can run before
     * the user unlocks; `cacheDir` is credential-encrypted and not mounted then, while the
     * device-protected context's cache is available from direct boot.
     */
    private fun stagingDir(): File =
        context.createDeviceProtectedStorageContext().cacheDir.apply { mkdirs() }

    private fun resetUpload() {
        try {
            uploadOut?.close()
        } catch (_: Exception) {
        }
        uploadOut = null
        upload?.delete()
        upload = null
    }
}
