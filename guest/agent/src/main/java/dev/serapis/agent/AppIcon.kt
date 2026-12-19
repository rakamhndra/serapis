package dev.serapis.agent

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.util.Log

/** A bounded access-ordered cache: the least recently used entries are evicted first. */
class IconCache(private val maxEntries: Int, private val maxBytes: Int) {
    private val entries = LinkedHashMap<String, ByteArray>(16, 0.75f, true)
    private var bytes = 0

    fun get(packageName: String): ByteArray? = entries[packageName]

    fun put(packageName: String, bgra: ByteArray) {
        entries.remove(packageName)?.let { bytes -= it.size }
        entries[packageName] = bgra
        bytes += bgra.size
        val iterator = entries.entries.iterator()
        while (iterator.hasNext() && (entries.size > maxEntries || bytes > maxBytes)) {
            val eldest = iterator.next()
            if (eldest.key == packageName) continue
            bytes -= eldest.value.size
            iterator.remove()
        }
    }

    fun size(): Int = entries.size

    fun bytes(): Int = bytes
}

/**
 * Renders one installed package's launcher icon into a 96x96 BGRA frame.
 *
 * Any `Drawable` is rasterized through `setBounds` plus `Canvas.draw`, so
 * `AdaptiveIconDrawable`, `VectorDrawable`, `BitmapDrawable` and `LayerDrawable` all take the
 * same path without a per-type branch.
 */
object AppIcon {
    const val EDGE = 96
    const val MAX_CACHE_ENTRIES = 16
    const val MAX_CACHE_BYTES = 256 * 1024

    class Payload(val packageName: String, val bgra: ByteArray)

    private val cache = IconCache(MAX_CACHE_ENTRIES, MAX_CACHE_BYTES)

    @Synchronized
    fun render(context: Context, packageName: String): Payload {
        cache.get(packageName)?.let { cached ->
            Log.i(
                WindowBridge.TAG,
                "app_icon package=$packageName drawable=cached bytes=${cached.size} cached=true",
            )
            return Payload(packageName, cached)
        }
        val drawable = context.packageManager.getApplicationIcon(packageName)
        val bitmap = Bitmap.createBitmap(EDGE, EDGE, Bitmap.Config.ARGB_8888)
        try {
            val canvas = Canvas(bitmap)
            drawable.setBounds(0, 0, EDGE, EDGE)
            drawable.draw(canvas)
            val pixels = IntArray(EDGE * EDGE)
            bitmap.getPixels(pixels, 0, EDGE, 0, 0, EDGE, EDGE)
            val bgra = packBgra(pixels)
            cache.put(packageName, bgra)
            Log.i(
                WindowBridge.TAG,
                "app_icon package=$packageName drawable=${drawable.javaClass.simpleName} " +
                    "size=${EDGE}x$EDGE bytes=${bgra.size}",
            )
            return Payload(packageName, bgra)
        } finally {
            bitmap.recycle()
        }
    }

    /** Packs ARGB_8888 pixels (`0xAARRGGBB`) into top-down BGRA rows. */
    fun packBgra(argb: IntArray): ByteArray {
        val out = ByteArray(argb.size * 4)
        var offset = 0
        for (pixel in argb) {
            out[offset] = (pixel and 0xFF).toByte()
            out[offset + 1] = ((pixel ushr 8) and 0xFF).toByte()
            out[offset + 2] = ((pixel ushr 16) and 0xFF).toByte()
            out[offset + 3] = ((pixel ushr 24) and 0xFF).toByte()
            offset += 4
        }
        return out
    }
}
