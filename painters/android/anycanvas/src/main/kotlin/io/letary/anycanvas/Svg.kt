// The Kotlin binding of the SVG half of the C API (include/anycanvas/anycanvas.h). Its natives
// (src/main/cpp/anycanvas_jni.cpp) are compiled into the host's own native library, which links the
// Rust core: this module builds no .so, and a host that has not loaded that library fails on the
// first call. A draw list crosses JNI as Object[]{ float[] words, byte[] strings }, the strings
// NUL-terminated UTF-8 (exact, unlike JNI's modified UTF-8).
package io.letary.anycanvas

import java.io.Closeable

/** A parsed SVG document. Immutable: it may be drawn from any thread. */
class Svg private constructor(private var handle: Long) : Closeable {
    /** The natural size, px. */
    val width: Float
    val height: Float

    init {
        val size = FloatArray(2)
        nativeSize(handle, size)
        width = size[0]; height = size[1]
    }

    /** The draw list fitted into w × h device px, centered, its aspect kept (either ≤ 0: the natural
     *  size); `tint` (ARGB) replaces every color. */
    fun draw(w: Float = 0f, h: Float = 0f, tint: Int? = null): DrawList {
        check(handle != 0L) { "closed" }
        val raw = nativeDraw(handle, w, h, tint != null, tint ?: 0)
        return DrawList(raw[0] as FloatArray, unpackStrings(raw[1] as ByteArray))
    }

    override fun close() {
        if (handle != 0L) { nativeFree(handle); handle = 0L }
    }

    companion object {
        /** Parses markup; null when it is no document with a size. */
        fun parse(markup: ByteArray): Svg? {
            val handle = nativeParse(markup)
            return if (handle == 0L) null else Svg(handle)
        }

        fun parse(markup: String): Svg? = parse(markup.toByteArray(Charsets.UTF_8))

        /** Whether bytes of an unknown format are SVG (only the first 512 are looked at). */
        fun looksLikeSvg(bytes: ByteArray): Boolean = nativeLooksLikeSvg(bytes)

        internal fun unpackStrings(bytes: ByteArray): Array<String> {
            if (bytes.isEmpty()) return emptyArray()
            val list = ArrayList<String>()
            var start = 0
            for (i in bytes.indices) {
                if (bytes[i] == 0.toByte()) { list.add(String(bytes, start, i - start, Charsets.UTF_8)); start = i + 1 }
            }
            return list.toTypedArray()
        }

        @JvmStatic private external fun nativeParse(markup: ByteArray): Long
        @JvmStatic private external fun nativeFree(svg: Long)
        @JvmStatic private external fun nativeSize(svg: Long, out: FloatArray)
        @JvmStatic private external fun nativeDraw(svg: Long, w: Float, h: Float, hasTint: Boolean, tintArgb: Int): Array<Any>
        @JvmStatic private external fun nativeLooksLikeSvg(bytes: ByteArray): Boolean
    }
}
