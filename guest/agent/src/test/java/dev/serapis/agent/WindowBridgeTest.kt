package dev.serapis.agent

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import org.json.JSONObject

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
        val result = WindowBridge.launchResult(42)
        assertEquals(42, JSONObject(result).getInt("task_id"))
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
