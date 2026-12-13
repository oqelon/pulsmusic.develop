package ru.pulse.mobile

import android.graphics.Path

/**
 * Фигуры логотипа PRO — тот же рисунок, что в приложении (src/ui/shapes.jsx: hashStr, glyphParts, quarter, leaf):
 * по строке-зерну четыре клетки 2×2, в каждой — четверть круга, «лист» или пусто, с поворотом и тоном.
 */
object Glyph {
    class Part(val i: Int, val kind: Int, val r: Int, val tone: Int)   // kind: 0 — пусто, 1 — четверть, 2 — лист

    /** FNV-1a по кодовым точкам (как Math.imul в JS) */
    private fun hash(s: String): Int {
        var h = 2166136261L.toInt()
        var i = 0
        while (i < s.length) { val cp = s.codePointAt(i); h = (h xor cp) * 16777619; i += Character.charCount(cp) }
        return h
    }

    fun parts(seed: String): List<Part> {
        var h = hash(seed); if (h == 0) h = 1
        fun next(): Long { h = h xor (h shl 13); h = h xor (h ushr 17); h = h xor (h shl 5); return h.toLong() and 0xffffffffL }
        var empty = false
        val out = ArrayList<Part>()
        for (i in 0 until 4) {
            val v = (next() % 8).toInt()
            val kind = if (v == 7 && !empty) 0 else if (v >= 5) 2 else 1
            if (kind == 0) empty = true
            val r = ((next() % 4) * 90).toInt()
            val tone = if (next() % 3 == 0L) 1 else 0
            out.add(Part(i, kind, r, tone))
        }
        return out
    }

    fun quarter(x: Float, y: Float, s: Float) = Path().apply { moveTo(x, y); cubicTo(x + s * 0.552f, y, x + s, y + s * 0.448f, x + s, y + s); lineTo(x, y + s); lineTo(x, y); close() }
    fun leaf(x: Float, y: Float, s: Float) = Path().apply { moveTo(x + s, y); cubicTo(x + s, y + s * 0.552f, x + s * 0.552f, y + s, x, y + s); cubicTo(x, y + s * 0.448f, x + s * 0.448f, y, x + s, y); close() }
}
