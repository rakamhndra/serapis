package dev.serapis.agent

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class WindowBridgeTest {
    @Test
    fun an_absent_display_targets_the_primary_display() {
        assertEquals(0, WindowBridge.targetDisplay(null))
    }

    @Test
    fun a_requested_display_is_kept() {
        assertEquals(1, WindowBridge.targetDisplay(1))
        assertEquals(2, WindowBridge.targetDisplay(2))
    }

    @Test
    fun a_valid_display_id_parses() {
        assertEquals(2, WindowBridge.parseDisplayId(2))
        assertEquals(2, WindowBridge.parseDisplayId("2"))
        assertNull(WindowBridge.parseDisplayId(null))
    }

    @Test
    fun a_missing_task_id_keeps_the_legacy_ok_result() {
        assertEquals("ok", WindowBridge.launchResult(null))
        assertEquals("ok", WindowBridge.launchResult(0))
    }

    @Test
    fun a_launch_result_carries_the_positive_task_id() {
        assertEquals("{\"task_id\":42}", WindowBridge.launchResult(42))
    }

    @Test
    fun a_focus_result_carries_the_task_and_display() {
        assertEquals(
            "{\"task_id\":42,\"display_id\":2}",
            WindowBridge.focusResult(42, 2),
        )
    }

    @Test
    fun a_close_result_carries_the_task_display_and_cleanup_flags() {
        assertEquals(
            "{\"task_id\":14,\"display_id\":2,\"cleared\":true,\"stopped\":true}",
            WindowBridge.closeResult(WindowBridge.CloseInfo(14, 2, true, true)),
        )
        assertEquals(
            "{\"task_id\":14,\"display_id\":2,\"cleared\":false,\"stopped\":true}",
            WindowBridge.closeResult(WindowBridge.CloseInfo(14, 2, false, true)),
        )
    }

    @Test
    fun close_verification_reads_the_task_id_and_package_from_dumps() {
        val activities = """
            * Task{8f1a #14 type=standard A=10234:dev.serapis.fixture.two U=0 visible=true}
            * Task{9a2b #13 type=standard A=1000:com.android.settings U=0 visible=true}
        """.trimIndent()
        assertEquals(true, WindowBridge.taskPresentInActivities(14, activities))
        assertEquals(false, WindowBridge.taskPresentInActivities(15, activities))
        val unrelated = "Transition #15 android.os.BinderProxy\nActivityRecord{abc u0 other.app/.MainActivity t150}"
        assertEquals(false, WindowBridge.taskPresentInActivities(15, unrelated))
        val stale = "mLastFocusedRootTask=Task{7a1af13 #15 type=standard A=10124:dev.serapis.fixture.three}"
        assertEquals(false, WindowBridge.taskPresentInActivities(15, stale))
        val record = "* Hist  #0: ActivityRecord{abc u0 dev.serapis.fixture.two/.MainActivity t14}"
        assertEquals(true, WindowBridge.taskPresentInActivities(14, record))

        val surfaces = """
            com.android.settings/com.android.settings.Settings#0
            dev.serapis.fixture.three/dev.serapis.fixture.MainActivity#0
        """.trimIndent()
        assertEquals(true, WindowBridge.packagePresentInSurfaces("dev.serapis.fixture.three", surfaces))
        assertEquals(false, WindowBridge.packagePresentInSurfaces("dev.serapis.fixture.two", surfaces))
        assertEquals(false, WindowBridge.packagePresentInSurfaces("", surfaces))
    }

    @Test
    fun a_resize_result_carries_the_task_display_size_and_density() {
        assertEquals(
            "{\"task_id\":14,\"display_id\":2,\"width\":335,\"height\":1200,\"dpi\":160}",
            WindowBridge.resizeResult(WindowBridge.ResizeInfo(14, 2, 335, 1200, 160)),
        )
    }

    @Test
    fun positive_resize_fields_are_validated() {
        assertEquals(335, WindowBridge.parsePositiveInt("width", 335))
        assertEquals(1200, WindowBridge.parsePositiveInt("height", "1200"))
        for (bad in listOf<Any?>(null, 0, -1, "0", "two", 1024.5, Double.NaN, 4294967296L, 2147483648L)) {
            assertThrows(IllegalArgumentException::class.java) {
                WindowBridge.parsePositiveInt("dpi", bad)
            }
        }
    }

    @Test
    fun resize_dimensions_are_clamped_by_guest_bounds() {
        WindowBridge.validateResizeDimensions(335, 1200, 160)
        WindowBridge.validateResizeDimensions(160, 4096, 120)
        WindowBridge.validateResizeDimensions(4096, 160, 640)
        for (bad in listOf(
            Triple(159, 1200, 320),
            Triple(4097, 1200, 320),
            Triple(335, 159, 320),
            Triple(335, 4097, 320),
            Triple(335, 1200, 119),
            Triple(335, 1200, 641),
        )) {
            assertThrows(IllegalArgumentException::class.java) {
                WindowBridge.validateResizeDimensions(bad.first, bad.second, bad.third)
            }
        }
    }

    @Test
    fun an_invalid_display_id_is_rejected() {
        assertThrows(IllegalArgumentException::class.java) { WindowBridge.parseDisplayId(-1) }
        assertThrows(IllegalArgumentException::class.java) { WindowBridge.parseDisplayId("two") }
        assertThrows(IllegalArgumentException::class.java) {
            WindowBridge.parseDisplayId(Int.MAX_VALUE.toLong() + 1)
        }
    }
}
