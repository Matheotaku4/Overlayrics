package io.github.matheotaku4.overlayrics.overlay

import android.graphics.Paint

/** Un mot placé dans une rangée (coordonnées relatives à la rangée, en px logiques). */
data class BlPlacedWord(val wordIndex: Int, val text: String, val x: Float, val width: Float)

/** Une rangée de mots après retour à la ligne. */
data class BlRow(val words: List<BlPlacedWord>, val width: Float)

/** Bloc de texte mis en page : rangées, hauteur de rangée et hauteur totale. */
data class BlBlock(
    val rows: List<BlRow>,
    val fontPx: Float,
    val rowHeight: Float,
    val height: Float,
) {
    /** Ligne de base du texte dans une rangée (relativement au haut du bloc). */
    fun baseline(rowIndex: Int, paint: Paint): Float {
        val fm = paint.fontMetrics
        val top = rowIndex * rowHeight
        return top + (rowHeight - (fm.descent - fm.ascent)) / 2f - fm.ascent
    }
}

/**
 * Mise en page des paroles en px logiques : coupe les mots en rangées qui
 * tiennent dans `maxWidth`, avec l'interligne demandé. Le `Paint` fourni doit
 * déjà avoir la bonne taille et la bonne police.
 */
object BlLayout {
    fun measure(paint: Paint, fontPx: Float, words: List<String>, maxWidth: Float, lineHeight: Float): BlBlock {
        paint.textSize = fontPx
        val space = paint.measureText(" ")
        val rows = ArrayList<BlRow>()
        var current = ArrayList<BlPlacedWord>()
        var currentWidth = 0f
        for ((index, text) in words.withIndex()) {
            val w = paint.measureText(text)
            val needed = if (current.isEmpty()) w else currentWidth + space + w
            if (current.isNotEmpty() && needed > maxWidth) {
                rows.add(BlRow(current, currentWidth))
                current = ArrayList()
                currentWidth = 0f
            }
            val x = if (current.isEmpty()) 0f else currentWidth + space
            current.add(BlPlacedWord(index, text, x, w))
            currentWidth = x + w
        }
        if (current.isNotEmpty()) rows.add(BlRow(current, currentWidth))
        val rowHeight = fontPx * lineHeight
        return BlBlock(rows, fontPx, rowHeight, rows.size * rowHeight)
    }
}
