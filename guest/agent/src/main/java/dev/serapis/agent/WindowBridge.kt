package dev.serapis.agent

import android.app.ActivityManager
import android.app.ActivityOptions
import android.content.Context
import android.content.Intent
import android.hardware.display.DisplayManager
import android.provider.Settings
import android.util.Log

/**
 * M3 Task 1 WindowBridge prototype.
 *
 * Discovers the displays the guest sees, launches an activity on a chosen display id, and logs
 * the SurfaceControl hand-over and mirror probes for the M3 plan's §5 questions. The object is
 * self-contained so Task 2 can move it into a separate system app without touching the agent's
 * dispatch code.
 */
object WindowBridge {
    const val TAG = "WINDOWBRIDGE"
    const val MIN_RESIZE_SIZE = 160
    const val MAX_RESIZE_SIZE = 4096
    const val MIN_RESIZE_DPI = 120
    const val MAX_RESIZE_DPI = 640
    private const val USER_SYSTEM = 0
    private const val DESKTOP_MODE_RESTRICTION_PROPERTY =
        "persist.wm.debug.desktop_mode_enforce_device_restrictions"
    private val appliedResizes = java.util.concurrent.ConcurrentHashMap<Int, ResizeInfo>()

    data class FocusInfo(val taskId: Int, val displayId: Int)

    /**
     * The resize result echoed by the agent after both WindowManager calls succeed.
     * Android applies the display configuration asynchronously, so this is the accepted target,
     * not a post-layout display readback.
     */
    data class ResizeInfo(
        val taskId: Int,
        val displayId: Int,
        val width: Int,
        val height: Int,
        val dpi: Int,
    )

    /** The closed task, its display and whether display cleanup and the stop both completed. */
    data class CloseInfo(
        val taskId: Int,
        val displayId: Int,
        val cleared: Boolean,
        val stopped: Boolean,
    )

    /** The close result string returned by the agent. */
    fun closeResult(info: CloseInfo): String =
        "{\"task_id\":${info.taskId},\"display_id\":${info.displayId}," +
            "\"cleared\":${info.cleared},\"stopped\":${info.stopped}}"

    /** The resize result string returned by the agent. */
    fun resizeResult(info: ResizeInfo): String =
        "{\"task_id\":${info.taskId},\"display_id\":${info.displayId}," +
            "\"width\":${info.width},\"height\":${info.height},\"dpi\":${info.dpi}}"

    /** Parses a required positive `Int` field, rejecting zero, negatives and overflow. */
    fun parsePositiveInt(name: String, value: Any?): Int {
        val parsed = when (value) {
            null -> throw IllegalArgumentException("$name must be a positive integer")
            is Number -> {
                val asDouble = value.toDouble()
                if (!asDouble.isFinite() || asDouble != kotlin.math.floor(asDouble)) {
                    throw IllegalArgumentException("$name must be a positive integer")
                }
                value.toLong()
            }
            is String -> value.trim().toLongOrNull()
                ?: throw IllegalArgumentException("$name must be a positive integer")
            else -> throw IllegalArgumentException("$name must be a positive integer")
        }
        if (parsed <= 0 || parsed > Int.MAX_VALUE) {
            throw IllegalArgumentException("$name must be a positive integer")
        }
        return parsed.toInt()
    }

    /** Enforces the same display bounds as the shell policy at the guest trust boundary. */
    fun validateResizeDimensions(width: Int, height: Int, dpi: Int) {
        if (width !in MIN_RESIZE_SIZE..MAX_RESIZE_SIZE) {
            throw IllegalArgumentException(
                "width must be between $MIN_RESIZE_SIZE and $MAX_RESIZE_SIZE",
            )
        }
        if (height !in MIN_RESIZE_SIZE..MAX_RESIZE_SIZE) {
            throw IllegalArgumentException(
                "height must be between $MIN_RESIZE_SIZE and $MAX_RESIZE_SIZE",
            )
        }
        if (dpi !in MIN_RESIZE_DPI..MAX_RESIZE_DPI) {
            throw IllegalArgumentException("dpi must be between $MIN_RESIZE_DPI and $MAX_RESIZE_DPI")
        }
    }

    /** The focus result string returned by the agent. */
    fun focusResult(taskId: Int, displayId: Int): String =
        "{\"task_id\":$taskId,\"display_id\":$displayId}"

    /** Focus [taskId], then wait briefly for ActivityTaskManager to report it focused. */
    fun focus(context: Context, taskId: Int): FocusInfo {
        require(taskId > 0) { "task_id must be positive" }
        val service = activityTaskManagerService()
        var invoked = false
        for (name in listOf("setFocusedRootTask", "setFocusedTask")) {
            val method = service.javaClass.methods.firstOrNull { candidate ->
                candidate.name == name &&
                    candidate.parameterTypes.size == 1 &&
                    candidate.parameterTypes[0] == Int::class.javaPrimitiveType
            } ?: continue
            try {
                method.invoke(service, taskId)
                invoked = true
                Log.i(TAG, "focus_api=${method.name} task=$taskId")
                break
            } catch (error: Throwable) {
                Log.i(TAG, "focus_error=${method.name}:${error.cause ?: error}")
            }
        }
        if (!invoked) {
            throw IllegalStateException("focus task $taskId is not supported by this platform")
        }
        repeat(20) {
            val focused = focused(service)
            if (focused != null && focused.taskId == taskId) {
                Log.i(TAG, "focused task=${focused.taskId} display=${focused.displayId}")
                return focused
            }
            Thread.sleep(100)
        }
        val current = focused(service)
        Log.i(TAG, "focus_confirm_failed task=$taskId current=${current ?: "none"}")
        throw IllegalStateException("task $taskId did not become the focused task (current: $current)")
    }

    /** Query the guest's currently focused task and display. */
    fun focused(context: Context): FocusInfo? = focused(activityTaskManagerService())

    private fun focused(service: Any): FocusInfo? {
        for (name in listOf("getFocusedRootTaskInfo", "getFocusedTaskInfo")) {
            val method = service.javaClass.methods.firstOrNull {
                it.name == name && it.parameterTypes.isEmpty()
            } ?: continue
            try {
                val info = method.invoke(service) ?: continue
                val taskId = intProperty(info, "taskId") ?: intProperty(info, "rootTaskId")
                val displayId = intProperty(info, "displayId")
                if (taskId != null && taskId > 0 && displayId != null && displayId >= 0) {
                    return FocusInfo(taskId, displayId)
                }
            } catch (error: Throwable) {
                Log.i(TAG, "focus_query_error=${method.name}:${error.cause ?: error}")
            }
        }
        return null
    }

    private fun intProperty(target: Any?, name: String): Int? {
        if (target == null) return null
        val getter = "get${name.replaceFirstChar { it.uppercase() }}"
        for (methodName in listOf(getter, name)) {
            try {
                val method = target.javaClass.methods.firstOrNull {
                    it.name == methodName && it.parameterTypes.isEmpty()
                }
                if (method != null) {
                    val value = method.invoke(target)
                    if (value is Number) return value.toInt()
                }
            } catch (_: Throwable) {
            }
            try {
                val field = target.javaClass.getDeclaredField(name)
                field.isAccessible = true
                val value = field.get(target)
                if (value is Number) return value.toInt()
            } catch (_: Throwable) {
            }
        }
        return null
    }

    private fun activityTaskManagerService(): Any =
        Class.forName("android.app.ActivityTaskManager").getMethod("getService").invoke(null)
            ?: throw IllegalStateException("ActivityTaskManager service is unavailable")

    private fun serviceInterface(serviceName: String, stubClassName: String): Any {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, serviceName)
            ?: throw IllegalStateException("$serviceName service is unavailable")
        val stub = Class.forName(stubClassName)
        return stub.getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder)
            ?: throw IllegalStateException("$stubClassName interface is unavailable")
    }

    private fun windowManagerService(): Any =
        serviceInterface("window", "android.view.IWindowManager\$Stub")

    private fun currentUserId(): Int = try {
        Class.forName("android.os.UserHandle").getMethod("myUserId").invoke(null) as? Int
            ?: USER_SYSTEM
    } catch (_: Throwable) {
        USER_SYSTEM
    }

    private fun setForcedDisplaySize(window: Any, displayId: Int, width: Int, height: Int) {
        val intClass = Int::class.javaPrimitiveType!!
        val setSize = window.javaClass.getMethod(
            "setForcedDisplaySize",
            intClass,
            intClass,
            intClass,
        )
        setSize.invoke(window, displayId, width, height)
    }

    private fun setForcedDisplayDensity(window: Any, displayId: Int, dpi: Int, user: Int) {
        val intClass = Int::class.javaPrimitiveType!!
        val setDensity = window.javaClass.getMethod(
            "setForcedDisplayDensityForUser",
            intClass,
            intClass,
            intClass,
        )
        setDensity.invoke(window, displayId, dpi, user)
    }

    private fun applyForcedDisplay(
        window: Any,
        displayId: Int,
        width: Int,
        height: Int,
        dpi: Int,
        user: Int,
    ) {
        setForcedDisplaySize(window, displayId, width, height)
        setForcedDisplayDensity(window, displayId, dpi, user)
    }

    /** Resolves the display that hosts [taskId] from ActivityTaskManager's root task list. */
    private fun taskDisplayId(service: Any, taskId: Int): Int? {
        for (name in listOf("getAllRootTaskInfos", "getRootTaskInfos")) {
            val method = service.javaClass.methods.firstOrNull {
                it.name == name && it.parameterTypes.isEmpty()
            } ?: continue
            try {
                val list = method.invoke(service) as? List<*> ?: continue
                for (info in list) {
                    val id = intProperty(info, "taskId")
                        ?: intProperty(info, "rootTaskId")
                        ?: intProperty(info, "id")
                    if (id != taskId) continue
                    val displayId = intProperty(info, "displayId")
                    if (displayId != null && displayId >= 0) return displayId
                }
            } catch (error: Throwable) {
                Log.i(TAG, "task_query_error=${method.name}:${error.cause ?: error}")
            }
        }
        val getTasks = service.javaClass.methods.firstOrNull {
            it.name == "getTasks" && it.parameterTypes.size == 1 &&
                it.parameterTypes[0] == Int::class.javaPrimitiveType
        }
        if (getTasks != null) {
            try {
                val list = getTasks.invoke(service, 1024) as? List<*> ?: emptyList<Any>()
                for (info in list) {
                    val id = intProperty(info, "taskId") ?: intProperty(info, "id")
                    if (id != taskId) continue
                    val displayId = intProperty(info, "displayId")
                    if (displayId != null && displayId >= 0) return displayId
                }
            } catch (error: Throwable) {
                Log.i(TAG, "task_query_error=getTasks:${error.cause ?: error}")
            }
        }
        val current = focused(service)
        return if (current?.taskId == taskId) current.displayId else null
    }

    /**
     * Resizes the display that hosts [taskId] through `IWindowManager`.
     * The agent owns the forced-size/density call; the shell owns the policy.
     * The returned [ResizeInfo] is the accepted target echoed after both calls succeed.
     */
    fun resize(context: Context, taskId: Int, width: Int, height: Int, dpi: Int): ResizeInfo {
        require(taskId > 0) { "task_id must be positive" }
        validateResizeDimensions(width, height, dpi)
        val displayId = taskDisplayId(activityTaskManagerService(), taskId)
            ?: throw IllegalStateException("task $taskId is not on a display")
        val granted = context.checkSelfPermission(android.Manifest.permission.WRITE_SECURE_SETTINGS) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED
        Log.i(TAG, "resize_permission task=$taskId write_secure_settings=$granted")
        if (!granted) {
            throw IllegalStateException(
                "resize task $taskId requires WRITE_SECURE_SETTINGS (privapp allowlist)",
            )
        }
        val window = windowManagerService()
        val user = currentUserId()
        val previous = appliedResizes[displayId]
        var sizeApplied = false
        try {
            setForcedDisplaySize(window, displayId, width, height)
            sizeApplied = true
            setForcedDisplayDensity(window, displayId, dpi, user)
        } catch (error: Throwable) {
            var rollbackNote = ""
            if (sizeApplied) {
                try {
                    if (previous != null) {
                        applyForcedDisplay(
                            window,
                            displayId,
                            previous.width,
                            previous.height,
                            previous.dpi,
                            user,
                        )
                    } else if (!clearResize(displayId)) {
                        rollbackNote = "; rollback clear was partial or failed"
                    }
                } catch (rollbackError: Throwable) {
                    rollbackNote = "; rollback failed: ${rollbackError.cause ?: rollbackError}"
                }
            }
            val cause = error.cause ?: error
            throw IllegalStateException(
                "resize task $taskId on display $displayId failed: " +
                    "${cause.javaClass.simpleName}: ${cause.message}$rollbackNote",
                cause,
            )
        }
        Log.i(
            TAG,
            "resize_task task=$taskId display=$displayId width=$width height=$height dpi=$dpi",
        )
        val info = ResizeInfo(taskId, displayId, width, height, dpi)
        appliedResizes[displayId] = info
        return info
    }

    /** Rolls back forced size and density for [displayId]; also used when a task window closes. */
    fun clearResize(displayId: Int): Boolean {
        if (displayId < 0) return false
        val window = windowManagerService()
        val user = currentUserId()
        var sizeCleared = false
        var densityCleared = false
        try {
            val clearSize = window.javaClass.getMethod(
                "clearForcedDisplaySize",
                Int::class.javaPrimitiveType!!,
            )
            clearSize.invoke(window, displayId)
            sizeCleared = true
        } catch (error: Throwable) {
            Log.i(TAG, "resize_clear_error=clearForcedDisplaySize:${error.cause ?: error}")
        }
        try {
            val clearDensity = window.javaClass.getMethod(
                "clearForcedDisplayDensityForUser",
                Int::class.javaPrimitiveType!!,
                Int::class.javaPrimitiveType!!,
            )
            clearDensity.invoke(window, displayId, user)
            densityCleared = true
        } catch (error: Throwable) {
            Log.i(TAG, "resize_clear_error=clearForcedDisplayDensityForUser:${error.cause ?: error}")
        }
        appliedResizes.remove(displayId)
        val cleared = sizeCleared && densityCleared
        Log.i(
            TAG,
            "resize_clear display=$displayId size_cleared=$sizeCleared " +
                "density_cleared=$densityCleared cleared=$cleared",
        )
        return cleared
    }

    /** The package name of a task info from its top or base activity component. */
    private fun taskPackageName(info: Any?): String? {
        if (info == null) return null
        for (name in listOf("topActivity", "baseActivity", "origActivity", "realActivity")) {
            val component = objectProperty(info, name) ?: continue
            val packageName = try {
                component.javaClass.methods.firstOrNull {
                    it.name == "getPackageName" && it.parameterTypes.isEmpty()
                }?.invoke(component) as? String
            } catch (_: Throwable) {
                null
            }
            if (!packageName.isNullOrEmpty()) return packageName
        }
        return null
    }

    private fun objectProperty(target: Any, name: String): Any? {
        val getter = "get${name.replaceFirstChar { it.uppercase() }}"
        for (methodName in listOf(getter, name)) {
            try {
                val method = target.javaClass.methods.firstOrNull {
                    it.name == methodName && it.parameterTypes.isEmpty()
                }
                if (method != null) {
                    val value = method.invoke(target)
                    if (value != null) return value
                }
            } catch (_: Throwable) {
            }
        }
        var candidate: Class<*>? = target.javaClass
        while (candidate != null) {
            try {
                val field = candidate.getDeclaredField(name)
                field.isAccessible = true
                val value = field.get(target)
                if (value != null) return value
            } catch (_: Throwable) {
            }
            candidate = candidate.superclass
        }
        return null
    }

    /** Resolves the package that owns [taskId] from ActivityTaskManager's task list. */
    private fun taskPackage(service: Any, taskId: Int): String? {
        for (name in listOf("getAllRootTaskInfos", "getRootTaskInfos")) {
            val method = service.javaClass.methods.firstOrNull {
                it.name == name && it.parameterTypes.isEmpty()
            } ?: continue
            try {
                val list = method.invoke(service) as? List<*> ?: continue
                for (info in list) {
                    val id = intProperty(info, "taskId")
                        ?: intProperty(info, "rootTaskId")
                        ?: intProperty(info, "id")
                    if (id != taskId) continue
                    taskPackageName(info)?.let { return it }
                }
            } catch (error: Throwable) {
                Log.i(TAG, "task_query_error=${method.name}:${error.cause ?: error}")
            }
        }
        val getTasks = service.javaClass.methods.firstOrNull {
            it.name == "getTasks" && it.parameterTypes.size == 1 &&
                it.parameterTypes[0] == Int::class.javaPrimitiveType
        }
        if (getTasks != null) {
            try {
                val list = getTasks.invoke(service, 1024) as? List<*> ?: emptyList<Any>()
                for (info in list) {
                    val id = intProperty(info, "taskId") ?: intProperty(info, "id")
                    if (id != taskId) continue
                    taskPackageName(info)?.let { return it }
                }
            } catch (error: Throwable) {
                Log.i(TAG, "task_query_error=getTasks:${error.cause ?: error}")
            }
        }
        return null
    }

    private fun taskRecordPattern(taskId: Int): Regex =
        Regex("^\\s*\\* Task\\{[^\\n]*#$taskId(?!\\d)")

    private fun activityRecordPattern(taskId: Int): Regex =
        Regex("^\\s*\\* Hist\\s+#\\d+:[^\\n]*\\bActivityRecord\\{[^\\n]*\\bt$taskId(?!\\d)")

    /** Whether a stopped task id is still present as a task or activity record in an activities dump. */
    fun taskPresentInActivities(taskId: Int, dump: String): Boolean {
        if (taskId <= 0) return false
        val taskPattern = taskRecordPattern(taskId)
        val activityPattern = activityRecordPattern(taskId)
        return dump.lineSequence().any { line ->
            taskPattern.containsMatchIn(line) || activityPattern.containsMatchIn(line)
        }
    }

    private fun taskMatchLineInActivities(taskId: Int, dump: String): String? {
        if (taskId <= 0) return null
        val taskPattern = taskRecordPattern(taskId)
        val activityPattern = activityRecordPattern(taskId)
        return dump.lineSequence().firstOrNull { line ->
            taskPattern.containsMatchIn(line) || activityPattern.containsMatchIn(line)
        }?.trim()?.take(160)
    }

    /** Whether a package still has a layer in a `dumpsys SurfaceFlinger --list` dump. */
    fun packagePresentInSurfaces(packageName: String, dump: String): Boolean =
        packageName.isNotEmpty() && dump.contains(packageName)

    private fun verifyClose(taskId: Int, packageName: String) {
        try {
            var presentTask = true
            var presentSurface = true
            var activityExit = 0
            var surfaceExit = 0
            var queriesOk = false
            var attempts = 0
            var matchLine = ""
            for (attempt in 1..10) {
                attempts = attempt
                val activity = Shell.run("dumpsys", "activity", "activities")
                val surface = Shell.run("dumpsys", "SurfaceFlinger", "--list")
                activityExit = activity.first
                surfaceExit = surface.first
                val activityOk = activityExit == 0 && !activity.second.contains("Permission Denial")
                val surfaceOk = surfaceExit == 0 && !surface.second.contains("Permission Denial")
                queriesOk = activityOk && surfaceOk
                if (!queriesOk) {
                    presentTask = true
                    presentSurface = true
                    break
                }
                presentTask = taskPresentInActivities(taskId, activity.second)
                presentSurface = packagePresentInSurfaces(packageName, surface.second)
                matchLine = if (presentTask) {
                    taskMatchLineInActivities(taskId, activity.second) ?: ""
                } else {
                    ""
                }
                if (!presentTask && !presentSurface) break
                Thread.sleep(100)
            }
            Log.i(
                TAG,
                "close_verify task=$taskId package=$packageName task_present=$presentTask " +
                    "surface_present=$presentSurface queries_ok=$queriesOk " +
                    "activity_exit=$activityExit surface_exit=$surfaceExit attempts=$attempts " +
                    "task_match=${matchLine.replace("\"", "'")}",
            )
        } catch (error: Throwable) {
            Log.i(TAG, "close_verify_error task=$taskId ${error.javaClass.simpleName}: ${error.message}")
        }
    }

    /**
     * Closes [taskId]: clears its display's forced size and density, then runs the same
     * force-stop path `stopApp` uses so the package stays installed.
     */
    fun close(context: Context, taskId: Int): CloseInfo {
        require(taskId > 0) { "task_id must be positive" }
        val service = activityTaskManagerService()
        val displayId = taskDisplayId(service, taskId)
            ?: throw IllegalStateException("task $taskId is not on a display")
        val packageName = taskPackage(service, taskId)
            ?: throw IllegalStateException("task $taskId has no resolvable package")
        val cleared = clearResize(displayId)
        Shell.forceStop(context, packageName)
        val installed = try {
            context.packageManager.getPackageInfo(
                packageName,
                android.content.pm.PackageManager.PackageInfoFlags.of(0),
            )
            true
        } catch (_: android.content.pm.PackageManager.NameNotFoundException) {
            false
        }
        if (!installed) {
            throw IllegalStateException("package $packageName is not installed after closing task $taskId")
        }
        Log.i(
            TAG,
            "close_task task=$taskId display=$displayId package=$packageName " +
                "cleared=$cleared stopped=true installed=$installed",
        )
        verifyClose(taskId, packageName)
        return CloseInfo(taskId, displayId, cleared, true)
    }

    /**
     * Associates each crosvm touchscreen device with the matching guest display by descriptor.
     * The platform does not infer this for multi-display virtio touchscreens; without it every
     * device binds to the default display.
     */
    fun bindTouchscreens(context: Context): Int {
        val inputManager = context.getSystemService(Context.INPUT_SERVICE) ?: return 0
        val deviceIds = inputManager.javaClass.methods
            .firstOrNull { it.name == "getInputDeviceIds" && it.parameterTypes.isEmpty() }
            ?.invoke(inputManager) as? IntArray ?: return 0
        val getDevice = inputManager.javaClass.methods.firstOrNull {
            it.name == "getInputDevice" && it.parameterTypes.size == 1 &&
                it.parameterTypes[0] == Int::class.javaPrimitiveType
        } ?: return 0
        val displays = (context.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager)
            .displays.sortedBy { it.displayId }
        val service = inputBinder()
        var bound = 0
        for (id in deviceIds) {
            val device = getDevice.invoke(inputManager, id) ?: continue
            val name = device.javaClass.methods.firstOrNull {
                it.name == "getName" && it.parameterTypes.isEmpty()
            }?.invoke(device) as? String ?: continue
            if (!name.startsWith("Crosvm Virtio Multitouch Touchscreen ")) continue
            val index = name.substringAfterLast(' ').toIntOrNull() ?: continue
            val display = displays.getOrNull(index) ?: continue
            val descriptor = stringProperty(device, "descriptor") ?: continue
            val uniqueId = stringProperty(display, "uniqueId") ?: continue
            service.javaClass.getMethod(
                "addUniqueIdAssociationByDescriptor",
                String::class.java,
                String::class.java,
            ).invoke(service, descriptor, uniqueId)
            bound++
            Log.i(TAG, "touch_bind device=$name index=$index display=${display.displayId} uniqueId=$uniqueId descriptor=$descriptor")
        }
        Log.i(TAG, "touch_bind_count=$bound devices=${deviceIds.size} displays=${displays.map { it.displayId }}")
        return bound
    }

    private fun inputBinder(): Any =
        serviceInterface("input", "android.hardware.input.IInputManager\$Stub")

    private fun stringProperty(target: Any, name: String): String? {
        val getter = "get${name.replaceFirstChar { it.uppercase() }}"
        for (methodName in listOf(getter, name)) {
            try {
                val method = target.javaClass.methods.firstOrNull {
                    it.name == methodName && it.parameterTypes.isEmpty()
                }
                val value = method?.invoke(target)
                if (value is String) return value
            } catch (_: Throwable) {
            }
        }
        return null
    }

    /** The display id a launch targets; an omitted value means the default display. */
    fun targetDisplay(requested: Int?): Int = requested ?: 0

    /**
     * Parses the raw `display_id` value into a non-negative display id; `null` means the field
     * was absent or null. Throws [IllegalArgumentException] for anything else.
     */
    fun parseDisplayId(value: Any?): Int? {
        if (value == null) {
            return null
        }
        val parsed = when (value) {
            is Number -> value.toLong()
            is String -> value.trim().toLongOrNull()
                ?: throw IllegalArgumentException("display_id must be a non-negative number")
            else -> throw IllegalArgumentException("display_id must be a non-negative number")
        }
        if (parsed < 0 || parsed > Int.MAX_VALUE) {
            throw IllegalArgumentException("display_id must be a non-negative number")
        }
        return parsed.toInt()
    }

    /** Log the displays the guest sees, one line per display. */
    fun logDisplays(context: Context) {
        try {
            val manager = context.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
            for (display in manager.displays) {
                val mode = display.mode
                Log.i(
                    TAG,
                    "display id=${display.displayId} name=${display.name} flags=${display.flags} " +
                        "state=${display.state} size=${mode?.physicalWidth}x${mode?.physicalHeight}",
                )
            }
        } catch (error: Throwable) {
            Log.i(TAG, "displays_error=${error.javaClass.simpleName}: ${error.message}")
        }
    }

    /** The launch result string; a missing task id keeps the legacy `ok` value. */
    fun launchResult(taskId: Int?): String {
        if (taskId == null || taskId <= 0) {
            return "ok"
        }
        return "{\"task_id\":$taskId}"
    }

    /** Launch [intent] on [displayId]; display 0 uses the agent's original default path. */
    fun launch(context: Context, intent: Intent, displayId: Int): Int? {
        val packageName = intent.component?.packageName ?: intent.`package` ?: ""
        if (displayId != 0) {
            logMirrorSetting(context)
            logDesktopModeRestriction()
        }
        logDisplays(context)
        if (displayId == 0) {
            context.startActivity(intent)
            val taskId = awaitRunningTaskId(context, packageName)
            Log.i(TAG, "launched display=0 package=$packageName task=${taskId ?: "none"}")
            return taskId
        }
        val taskId = runningTaskId(context, packageName)
        Log.i(TAG, "launch display=$displayId package=$packageName existing_task=${taskId ?: "none"}")
        if (taskId != null) {
            Log.i(TAG, "handover_attempt task=$taskId source=0 target=$displayId")
            val moved = tryHandover(taskId, displayId)
            Log.i(TAG, "handover_result moved=$moved")
            if (moved) {
                return taskId
            }
            Log.i(TAG, "mirror_attempt source=0 target=$displayId")
            val mirrored = tryMirror(displayId)
            Log.i(TAG, "mirror_ok=$mirrored")
            Log.i(TAG, "fallback=fresh_launch display=$displayId")
        }
        try {
            val options = ActivityOptions.makeBasic()
            options.setLaunchDisplayId(displayId)
            context.startActivity(intent, options.toBundle())
            val launched = awaitRunningTaskId(context, packageName)
            Log.i(TAG, "launched display=$displayId package=$packageName task=${launched ?: "none"}")
            return launched
        } catch (error: Throwable) {
            Log.i(TAG, "launch_error display=$displayId ${error.javaClass.simpleName}: ${error.message}")
            // `am start --display` is the fallback path when the framework call is refused.
            val component = intent.component
            if (component != null) {
                val resolved = "${component.packageName}/${component.className}"
                val (code, output) = Shell.run(
                    "am", "start", "--display", displayId.toString(), "-n", resolved,
                )
                Log.i(TAG, "am_start_launch display=$displayId exit=$code output=${output.trim().take(200)}")
                // `am` can print an error on stdout while still exiting 0.
                if (code == 0 && !output.contains("Error", ignoreCase = true) &&
                    !output.contains("Exception", ignoreCase = true)
                ) {
                    val launched = awaitRunningTaskId(context, packageName)
                    Log.i(TAG, "launched display=$displayId package=$packageName task=${launched ?: "none"} via am")
                    return launched
                }
            }
            throw IllegalStateException("cannot launch $packageName on display $displayId", error)
        }
    }

    /** Android creates the task asynchronously, so allow a short bounded settle before answering. */
    private fun awaitRunningTaskId(context: Context, packageName: String): Int? {
        repeat(10) {
            val taskId = runningTaskId(context, packageName)
            if (taskId != null) {
                return taskId
            }
            Thread.sleep(100)
        }
        return null
    }

    /**
     * AOSP's SecondaryDisplayPolicy forces the `Settings.Secure` key `mirror_built_in_display` on
     * for a built-in secondary display when desktop mode is unsupported on the internal display,
     * and a mirrored display marks itself `canHostTasks=false`. Reading the value is diagnostic
     * only; this prototype does not mutate it.
     */
    private fun logMirrorSetting(context: Context) {
        try {
            val value = Settings.Secure.getInt(
                context.contentResolver,
                "mirror_built_in_display",
                -1,
            )
            Log.i(TAG, "mirror_setting key=mirror_built_in_display secure_value=$value")
        } catch (error: Throwable) {
            Log.i(TAG, "mirror_setting_error=${error.javaClass.simpleName}: ${error.message}")
        }
    }

    /**
     * Reads the desktop-mode device restriction property with `getprop`. The probe has no guest
     * shell, so this line makes the property visible in the host's logcat capture.
     */
    private fun logDesktopModeRestriction() {
        try {
            val (code, output) = Shell.run("getprop", DESKTOP_MODE_RESTRICTION_PROPERTY)
            val value = output.trim().ifEmpty { "<unset>" }
            Log.i(
                TAG,
                "prop key=$DESKTOP_MODE_RESTRICTION_PROPERTY exit=$code value=$value",
            )
        } catch (error: Throwable) {
            Log.i(TAG, "prop_error=${error.javaClass.simpleName}: ${error.message}")
        }
    }

    /** The id of a running task whose top or base activity belongs to [packageName]. */
    private fun runningTaskId(context: Context, packageName: String): Int? {
        if (packageName.isEmpty()) {
            return null
        }
        return try {
            val manager = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
            @Suppress("DEPRECATION")
            val tasks = manager.getRunningTasks(32)
            tasks.firstOrNull { task ->
                task.baseActivity?.packageName == packageName ||
                    task.topActivity?.packageName == packageName
            }?.id
        } catch (error: Throwable) {
            Log.i(TAG, "running_tasks_error=${error.javaClass.simpleName}: ${error.message}")
            null
        }
    }

    /** SurfaceControl hand-over probe: can a running task move to another display? */
    private fun tryHandover(taskId: Int, displayId: Int): Boolean {
        return try {
            val atmClass = Class.forName("android.app.ActivityTaskManager")
            val service = atmClass.getMethod("getService").invoke(null)
            val declared = service.javaClass.methods
                .filter { it.name.startsWith("moveTask") }
                .map { it.name }
                .distinct()
            Log.i(TAG, "handover_apis=${declared.joinToString(",")}")
            for (name in listOf("moveTaskToDisplay")) {
                val method = service.javaClass.methods.firstOrNull {
                    it.name == name && it.parameterTypes.size == 2 &&
                        it.parameterTypes[0] == Int::class.javaPrimitiveType &&
                        it.parameterTypes[1] == Int::class.javaPrimitiveType
                } ?: continue
                try {
                    val result = method.invoke(service, taskId, displayId)
                    val moved = result is Boolean && result
                    Log.i(TAG, "handover_api=${method.name} result=$result moved=$moved")
                    return moved
                } catch (error: Throwable) {
                    val cause = error.cause ?: error
                    Log.i(TAG, "handover_error=${method.name}:${cause.javaClass.simpleName}:${cause.message}")
                }
            }
            false
        } catch (error: Throwable) {
            Log.i(TAG, "handover_error=${error.javaClass.simpleName}: ${error.message}")
            false
        }
    }

    /**
     * Mirror probe for §5 question 2. A mirror needs a SurfaceControl layer token for the target
     * display, which the public SDK does not expose; logging the available APIs and returning false
     * is the honest prototype answer.
     */
    private fun tryMirror(displayId: Int): Boolean {
        return try {
            val surfaceControl = Class.forName("android.view.SurfaceControl")
            val candidates = surfaceControl.declaredMethods
                .filter { it.name.contains("mirror", ignoreCase = true) || it.name == "getInternalDisplayToken" }
                .map { it.toString() }
            Log.i(TAG, "mirror_apis=${candidates.joinToString("|")}")
            Log.i(TAG, "mirror_target=$displayId reason=no_public_display_layer_token")
            false
        } catch (error: Throwable) {
            Log.i(TAG, "mirror_error=${error.javaClass.simpleName}: ${error.message}")
            false
        }
    }
}
