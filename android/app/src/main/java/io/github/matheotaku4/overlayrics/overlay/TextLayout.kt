package io.github.matheotaku4.overlayrics.overlay

import android.graphics.Paint
import android.graphics.Typeface
import io.github.matheotaku4.overlayrics.lyrics.LyricLine
import io.github.matheotaku4.overlayrics.lyrics.LyricWord
import kotlin.math.roundToLong

/** Un mot placé dans une rangée (coordonnées relatives à la rangée). */
data class PlacedWord(val wordIndex: Int, val text: String, val x: Float, val width: Float)

/** Une rangée de mots après retour à la ligne. */
data class LayoutRow(val words: List<PlacedWord>, val width: Float)

/** Mise en page d'une ligne à une taille de texte donnée. */
data class ItemLayout(
    val itemIndex: Int,
    val rows: List<LayoutRow>,
    val textSizePx: Float,
    val lineHeight: Float,
    val blockHeight: Float,
)

/**
 * Mesure et découpe les lignes en rangées qui tiennent dans `maxWidth`.
 * Cache par (élément, taille de texte) ; recréé quand la largeur change.
 */
class TextLayoutCache(private val maxWidth: Int) {
    private val entries = HashMap<Long, ItemLayout>()
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create("sans-serif", Typeface.NORMAL)
    }
    private var spaceWidth = -1f
    private var spaceSize = -1f

    fun paint(): Paint = paint

    fun lineLayout(itemIndex: Int, line: LyricLine, textSizePx: Float): ItemLayout {
        val sizeKey = (textSizePx * 10f).roundToLong()
        val key = (itemIndex.toLong() shl 32) xor sizeKey
        entries[key]?.let { if (it.textSizePx == textSizePx) return it }

        paint.textSize = textSizePx
        if (spaceSize != textSizePx || spaceWidth < 0f) {
            spaceWidth = paint.measureText(" ")
            spaceSize = textSizePx
        }
        val tokens: List<LyricWord> = line.words.ifEmpty {
            listOf(LyricWord(line.text, line.startMs, line.endMs))
        }
        val rows = ArrayList<LayoutRow>()
        var current = ArrayList<PlacedWord>()
        var currentWidth = 0f
        for ((index, token) in tokens.withIndex()) {
            val wordWidth = paint.measureText(token.text)
            val needed = if (current.isEmpty()) wordWidth else currentWidth + spaceWidth + wordWidth
            if (current.isNotEmpty() && needed > maxWidth) {
                rows.add(LayoutRow(current, currentWidth))
                current = ArrayList()
                currentWidth = 0f
            }
            val x = if (current.isEmpty()) 0f else currentWidth + spaceWidth
            current.add(PlacedWord(index, token.text, x, wordWidth))
            currentWidth = x + wordWidth
        }
        if (current.isNotEmpty()) rows.add(LayoutRow(current, currentWidth))

        val lineHeight = textSizePx * 1.28f
        val layout = ItemLayout(
            itemIndex = itemIndex,
            rows = rows,
            textSizePx = textSizePx,
            lineHeight = lineHeight,
            blockHeight = rows.size * lineHeight,
        )
        entries[key] = layout
        return layout
    }
}
