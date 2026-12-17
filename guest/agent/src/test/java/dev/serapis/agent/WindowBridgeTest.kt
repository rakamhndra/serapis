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
    fun an_invalid_display_id_is_rejected() {
        assertThrows(IllegalArgumentException::class.java) { WindowBridge.parseDisplayId(-1) }
        assertThrows(IllegalArgumentException::class.java) { WindowBridge.parseDisplayId("two") }
        assertThrows(IllegalArgumentException::class.java) {
            WindowBridge.parseDisplayId(Int.MAX_VALUE.toLong() + 1)
        }
    }
}
