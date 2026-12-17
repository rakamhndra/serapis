package dev.serapis.agent

import org.junit.Assert.assertEquals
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
}
