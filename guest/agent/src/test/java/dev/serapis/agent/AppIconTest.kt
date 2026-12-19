package dev.serapis.agent

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AppIconTest {
    @Test
    fun argb_pixels_pack_into_bgra_bytes() {
        val bgra = AppIcon.packBgra(
            intArrayOf(0xFF112233.toInt(), 0x80445566.toInt()),
        )
        assertArrayEquals(
            byteArrayOf(
                0x33, 0x22, 0x11, 0xFF.toByte(),
                0x66, 0x55, 0x44, 0x80.toByte(),
            ),
            bgra,
        )
    }

    @Test
    fun the_icon_frame_is_square_and_96_pixels() {
        assertEquals(96, AppIcon.EDGE)
        assertEquals(96 * 96 * 4, AppIcon.packBgra(IntArray(96 * 96)).size)
    }

    @Test
    fun the_cache_evicts_the_least_recently_used_entry() {
        val cache = IconCache(2, 1024)
        val a = byteArrayOf(1)
        val b = byteArrayOf(2)
        val c = byteArrayOf(3)
        cache.put("a", a)
        cache.put("b", b)
        assertEquals(1, cache.get("a")?.size)
        cache.put("c", c)
        assertNull(cache.get("b"))
        assertEquals(2, cache.size())
        assertEquals(2, cache.bytes())
        assertArrayEquals(a, cache.get("a"))
        assertArrayEquals(c, cache.get("c"))
    }

    @Test
    fun replacing_an_entry_counts_its_bytes_once() {
        val cache = IconCache(4, 1024)
        cache.put("a", ByteArray(10))
        cache.put("a", ByteArray(4))
        assertEquals(1, cache.size())
        assertEquals(4, cache.bytes())
    }

    @Test
    fun the_byte_cap_evicts_older_entries() {
        val cache = IconCache(4, 8)
        cache.put("a", ByteArray(4))
        cache.put("b", ByteArray(4))
        cache.put("c", ByteArray(4))
        assertNull(cache.get("a"))
        assertEquals(8, cache.bytes())
        assertEquals(2, cache.size())
    }
}
