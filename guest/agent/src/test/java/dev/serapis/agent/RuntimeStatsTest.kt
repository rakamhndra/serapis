package dev.serapis.agent

import org.junit.Assert.assertEquals
import org.junit.Test

class RuntimeStatsTest {
    @Test
    fun layer_count_counts_non_blank_lines() {
        val dump = "StatusBar#0\r\nWallpaper#1\r\n\r\n#2\n  \n"
        assertEquals(3, RuntimeStats.layerCount(dump))
        assertEquals(0, RuntimeStats.layerCount(""))
    }

    @Test
    fun snapshot_serializes_the_two_fields() {
        assertEquals(
            "{\"surface_layers\":42,\"mem_avail_kb\":900000}",
            RuntimeStats.Snapshot(42, 900000L).json(),
        )
    }
}
