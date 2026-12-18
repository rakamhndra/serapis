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
    private const val DESKTOP_MODE_RESTRICTION_PROPERTY =
        "persist.wm.debug.desktop_mode_enforce_device_restrictions"

    data class FocusInfo(val taskId: Int, val displayId: Int)

    /** The focus result string returned by the agent. */
    fun focusResult(taskId: Int, displayId: Int): String =
        "{\"task_id\":$taskId,\"display_id\":$displayId}"

    /** Focus [taskId], then wait briefly for ActivityTaskManager to report it focused. */
    fun focus(context: Context, taskId: Int): FocusInfo {
        require(taskId > 0) { "task_id must be positive" }
        val service = activityTaskManagerService()
        var invoked = false
        for (name in listOf("setFocusedTask", "moveTaskToFront")) {
            val method = service.javaClass.methods.firstOrNull { candidate ->
                candidate.name == name &&
                    candidate.parameterTypes.isNotEmpty() &&
                    candidate.parameterTypes[0] == Int::class.javaPrimitiveType
            } ?: continue
            try {
                when (method.parameterTypes.size) {
                    1 -> method.invoke(service, taskId)
                    3 -> method.invoke(
                        service,
                        taskId,
                        0,
                        if (method.parameterTypes[2] == android.os.Bundle::class.java) {
                            android.os.Bundle()
                        } else {
                            null
                        },
                    )
                    else -> continue
                }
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

    private fun intProperty(target: Any, name: String): Int? {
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

    private fun inputBinder(): Any {
        val binder = Class.forName("android.os.ServiceManager")
            .getMethod("getService", String::class.java)
            .invoke(null, "input")
            ?: throw IllegalStateException("input service is unavailable")
        val stub = Class.forName("android.hardware.input.IInputManager\$Stub")
        return stub.getMethod("asInterface", android.os.IBinder::class.java)
            .invoke(null, binder)
            ?: throw IllegalStateException("IInputManager is unavailable")
    }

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
