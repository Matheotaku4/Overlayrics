package io.github.matheotaku4.overlayrics.lyrics

import java.io.StringReader
import javax.xml.parsers.DocumentBuilderFactory
import org.w3c.dom.Document
import org.w3c.dom.Element
import org.w3c.dom.Node
import org.xml.sax.InputSource

/**
 * Analyseur TTML (style Apple Music / Better Lyrics), portage fidèle de
 * `crates/core/src/parse/ttml.rs`.
 *
 * Prise en charge :
 * - lignes `<p begin end ttm:agent>` ;
 * - `<span>` datés imbriqués : syllabes ou mots ;
 * - chœurs : `<span ttm:role="x-bg">` (ou `x-bg-v`, `background`) ;
 * - duos : `ttm:agent` sur les lignes et `<ttm:agent xml:id><ttm:name>` dans
 *   les métadonnées ;
 * - `xml:lang` pour la langue et la détection droite-à-gauche ;
 * - `<br/>` comme espace.
 *
 * Le XML est lu avec `javax.xml.parsers` (présent sur Android et sur la JVM),
 * sans entités externes. `parse` retourne null si le document est invalide,
 * sans racine `<tt>` ou sans ligne exploitable.
 */
object TtmlParser {
    private data class Atom(val text: String, val timing: Pair<Long, Long>?, val bg: Boolean)

    private data class RawLine(
        val begin: Long?,
        val end: Long?,
        val agent: String?,
        val words: List<LyricWord>,
        val background: List<LyricWord>,
    )

    fun parse(content: String): LyricsDoc? {
        val xml = content.trimStart('\uFEFF')
        val doc = parseDocument(xml) ?: return null
        val root = doc.documentElement ?: return null
        if (local(root) != "tt") return null

        val language = attr(root, "lang")?.trim()?.takeIf { it.isNotEmpty() }
        val rtl = language?.let(::isRtlLang) ?: false

        // Métadonnées des agents : <ttm:agent xml:id="v1"><ttm:name>Artiste</ttm:name></ttm:agent>
        val agents = HashMap<String, String>()
        for (node in allElements(root)) {
            if (local(node) != "agent") continue
            val id = attr(node, "id") ?: continue
            val name = elementChildren(node)
                .firstOrNull { local(it) == "name" }
                ?.let(::textContent)
                ?.trim()
                ?.takeIf { it.isNotEmpty() }
            if (name != null) agents[id] = name
        }

        val rawLines = ArrayList<RawLine>()
        var sawSyllables = false

        for (p in allElements(root)) {
            if (local(p) != "p") continue
            // Ignore les paragraphes imbriqués dans un autre paragraphe.
            if (hasParagraphAncestor(p)) continue
            val begin = attr(p, "begin")?.let(::parseTime)
            val end = attr(p, "end")?.let(::parseTime)
            val agent = attr(p, "agent")?.trim()?.takeIf { it.isNotEmpty() }

            val atoms = ArrayList<Atom>()
            collectAtoms(p, false, atoms)

            val startHint = begin
                ?: atoms.mapNotNull { it.timing?.first }.minOrNull()
                ?: 0L
            val endHint = end
                ?: atoms.mapNotNull { it.timing?.second }.maxOrNull()
            val words = buildWords(atoms, false, startHint, endHint ?: startHint)
            val background = buildWords(atoms, true, startHint, endHint ?: startHint)

            for (w in words + background) {
                if (w.parts.count { it.timed } > 1) sawSyllables = true
            }

            // Un paragraphe sans horodatage ni texte est une ligne vide : ignoré.
            if (begin == null && words.isEmpty() && background.isEmpty()) continue
            rawLines.add(RawLine(begin, end, agent, words, background))
        }

        if (rawLines.isEmpty()) return null

        val count = rawLines.size
        // Résolution des bornes de lignes manquantes.
        val starts = LongArray(count)
        var cursor = 0L
        for ((i, rl) in rawLines.withIndex()) {
            val firstWord = rl.words.minOfOrNull { it.startMs }
                ?: rl.background.minOfOrNull { it.startMs }
            val start = rl.begin ?: firstWord ?: if (i == 0) 0L else cursor
            starts[i] = start
            val explicitEnd = rl.end
            if (explicitEnd != null) {
                if (explicitEnd > cursor) cursor = explicitEnd
            } else {
                val lastWord = rl.words.maxOfOrNull { it.endMs }
                    ?: rl.background.maxOfOrNull { it.endMs }
                cursor = maxOf(cursor, start, (lastWord ?: start) + 500L)
            }
        }

        val lines = ArrayList<LyricLine>(count)
        for ((i, rl) in rawLines.withIndex()) {
            val start = starts[i]
            val lastWordEnd = rl.words.maxOfOrNull { it.endMs } ?: start
            val bgEnd = rl.background.maxOfOrNull { it.endMs } ?: start
            val nextStart = starts.getOrNull(i + 1)
            val explicitEnd = rl.end?.takeIf { it > start }
            val fallbackEnd = nextStart?.takeIf { it > start }
                ?: maxOf(start, maxOf(lastWordEnd, bgEnd), start + 1200L)
            var end = explicitEnd ?: fallbackEnd
            end = maxOf(end, lastWordEnd, bgEnd, start)

            val words = rl.words.map { w ->
                normalizeWord(w, start, end)
            }
            val background = rl.background.map { w ->
                normalizeWord(w, start, end)
            }

            lines.add(
                LyricLine(
                    startMs = start,
                    endMs = end,
                    text = "",
                    words = words,
                    background = background,
                    agent = rl.agent,
                    singer = rl.agent?.let { agents[it] },
                ),
            )
        }

        val sorted = lines.sortedBy { it.startMs }

        // Niveau de synchronisation.
        val anyTimedWord = sorted.any { l ->
            l.words.any { it.hasParts() } || l.background.any { it.hasParts() }
        }
        val multiWordLine = sorted.any { l ->
            val timedCount = l.words.count { it.hasParts() }
            timedCount > 1 ||
                l.words.any { w ->
                    w.hasParts() && (
                        w.startMs > l.startMs + 1 ||
                            w.endMs + 1 < l.endMs ||
                            w.parts.count { it.timed } > 1
                        )
                } ||
                l.background.any { it.hasParts() }
        }
        val sync = when {
            sawSyllables -> SyncLevel.SYLLABLE
            anyTimedWord && multiWordLine -> SyncLevel.WORD
            else -> SyncLevel.LINE
        }

        return LyricsDoc(
            sync = sync,
            lines = sorted,
            format = LyricsFormat.TTML,
            language = language,
            rtl = rtl,
        ).refreshed()
    }

    /**
     * Normalise un mot d'une ligne TTML : plage héritée de la ligne pour un mot
     * littéral sans horodatage, bornes recalculées sur les fragments datés puis
     * ramenées dans la ligne.
     */
    private fun normalizeWord(word: LyricWord, start: Long, end: Long): LyricWord {
        var w = word
        if (!w.hasParts() && w.startMs == 0L && w.endMs == 0L) {
            w = w.copy(startMs = start, endMs = end)
        }
        val timed = w.parts.filter { it.timed }
        if (timed.isNotEmpty()) {
            val firstStart = timed.minOf { it.startMs }
            val lastEnd = timed.maxOf { it.endMs }
            val newStart = firstStart
            val newEnd = maxOf(lastEnd, newStart)
            w = w.copy(startMs = newStart, endMs = newEnd)
        }
        val clampedStart = w.startMs.coerceAtLeast(start).coerceAtMost(end)
        val clampedEnd = w.endMs.coerceAtLeast(clampedStart).coerceAtMost(end)
        return w.copy(startMs = clampedStart, endMs = clampedEnd)
    }

    /** Analyse une expression temporelle TTML en millisecondes. */
    fun parseTime(input: String): Long? {
        val s = input.trim()
        if (s.isEmpty()) return null
        // Temps relatif « 12.5s » ou « 500ms ».
        if (s.endsWith("ms")) {
            val v = s.substring(0, s.length - 2).toDoubleOrNull() ?: return null
            return offsetMs(v)
        }
        if (s.endsWith("s")) {
            val v = s.substring(0, s.length - 1).toDoubleOrNull() ?: return null
            return offsetMs(v * 1000.0)
        }
        val parts = s.split(':')
        val hours: Double
        val minutes: Double
        val seconds: Double
        when (parts.size) {
            1 -> {
                hours = 0.0
                minutes = 0.0
                seconds = parseSeconds(parts[0]) ?: return null
            }
            2 -> {
                hours = 0.0
                minutes = parts[0].toDoubleOrNull() ?: return null
                seconds = parseSeconds(parts[1]) ?: return null
            }
            3 -> {
                hours = parts[0].toDoubleOrNull() ?: return null
                minutes = parts[1].toDoubleOrNull() ?: return null
                seconds = parseSeconds(parts[2]) ?: return null
            }
            4 -> {
                // HH:MM:SS:frames (les images sont lues comme des centièmes).
                hours = parts[0].toDoubleOrNull() ?: return null
                minutes = parts[1].toDoubleOrNull() ?: return null
                val sec = parts[2].toDoubleOrNull() ?: return null
                val frac = parts[3].toDoubleOrNull() ?: return null
                seconds = sec + frac / 100.0
            }
            else -> return null
        }
        if (!hours.isFinite() || !minutes.isFinite() || !seconds.isFinite()) return null
        if (hours < 0.0 || minutes < 0.0 || seconds < 0.0) return null
        val totalMs = (hours * 3600.0 + minutes * 60.0 + seconds) * 1000.0
        if (!totalMs.isFinite() || totalMs < 0.0) return null
        return Math.round(totalMs)
    }

    private fun offsetMs(value: Double): Long? {
        if (!value.isFinite()) return null
        return Math.round(value.coerceAtLeast(0.0))
    }

    private fun parseSeconds(s: String): Double? =
        // Virgule acceptée comme séparateur décimal (« 12,500 »).
        s.replace(',', '.').toDoubleOrNull()

    /** Langue écrite de droite à gauche (arabe, hébreu, persan…). */
    fun isRtlLang(lang: String): Boolean {
        val base = lang.split('-', '_').firstOrNull().orEmpty().lowercase()
        return base in RTL_LANGS
    }

    private val RTL_LANGS = setOf("ar", "he", "fa", "ur", "yi", "ps", "sd", "ug", "dv")

    // ------------------------------------------------------------------ XML

    private fun parseDocument(xml: String): Document? = try {
        val factory = DocumentBuilderFactory.newInstance()
        factory.isNamespaceAware = true
        factory.isValidating = false
        for (feature in listOf(
            "http://xml.org/sax/features/external-general-entities",
            "http://xml.org/sax/features/external-parameter-entities",
            "http://apache.org/xml/features/nonvalidating/load-external-dtd",
        )) {
            try {
                factory.setFeature(feature, false)
            } catch (_: Exception) {
                // Fonctionnalité absente de l'analyseur du système : sans effet ici.
            }
        }
        val builder = factory.newDocumentBuilder()
        builder.setEntityResolver { _, _ -> InputSource(StringReader("")) }
        builder.parse(InputSource(StringReader(xml)))
    } catch (_: Exception) {
        null
    }

    private fun local(node: Node): String {
        val ln = node.localName
        if (ln != null) return ln
        return (node.nodeName ?: "").substringAfterLast(':')
    }

    /** Premier attribut dont le nom local vaut [localName] (avec ou sans préfixe). */
    private fun attr(node: Node, localName: String): String? {
        val attrs = node.attributes ?: return null
        for (i in 0 until attrs.length) {
            val a = attrs.item(i) ?: continue
            val attrLocal = a.localName ?: (a.nodeName ?: "").substringAfterLast(':')
            if (attrLocal == localName || a.nodeName == localName) return a.nodeValue
        }
        return null
    }

    private fun elementChildren(node: Node): List<Element> {
        val children = node.childNodes
        val out = ArrayList<Element>()
        for (i in 0 until children.length) {
            val child = children.item(i)
            if (child is Element) out.add(child)
        }
        return out
    }

    /** Tous les éléments sous [root], dans l'ordre du document (pré-ordre), racine comprise. */
    private fun allElements(root: Element): List<Element> {
        val out = ArrayList<Element>()
        fun walk(node: Node) {
            if (node is Element) out.add(node)
            val children = node.childNodes
            for (i in 0 until children.length) {
                val child = children.item(i)
                if (child is Element) walk(child)
            }
        }
        walk(root)
        return out
    }

    private fun hasParagraphAncestor(p: Element): Boolean {
        var node: Node? = p.parentNode
        while (node != null) {
            if (node is Element && local(node) == "p") return true
            node = node.parentNode
        }
        return false
    }

    /** Contenu texte de tous les nœuds texte descendants, dans l'ordre du document. */
    private fun textContent(node: Node): String {
        val sb = StringBuilder()
        fun walk(n: Node) {
            val children = n.childNodes
            for (i in 0 until children.length) {
                val child = children.item(i) ?: continue
                when (child.nodeType) {
                    Node.TEXT_NODE, Node.CDATA_SECTION_NODE -> sb.append(child.nodeValue ?: "")
                    Node.ELEMENT_NODE -> walk(child)
                    else -> Unit
                }
            }
        }
        walk(node)
        return sb.toString()
    }

    private fun hasTimedSpan(node: Node): Boolean {
        if (node !is Element || local(node) != "span") return false
        if (attr(node, "begin")?.let(::parseTime) != null) return true
        val children = node.childNodes
        for (i in 0 until children.length) {
            if (hasTimedSpan(children.item(i))) return true
        }
        return false
    }

    private fun collectAtoms(node: Node, bg: Boolean, atoms: MutableList<Atom>) {
        val children = node.childNodes
        for (i in 0 until children.length) {
            val child = children.item(i) ?: continue
            when (child.nodeType) {
                Node.TEXT_NODE, Node.CDATA_SECTION_NODE -> {
                    val t = child.nodeValue
                    if (!t.isNullOrEmpty()) atoms.add(Atom(t, null, bg))
                }
                Node.ELEMENT_NODE -> {
                    val el = child as Element
                    when (local(el)) {
                        "br" -> atoms.add(Atom(" ", null, bg))
                        "span" -> {
                            val role = attr(el, "role")
                            val roleBg = role == "x-bg" || role == "x-bg-v" || role == "background"
                            val childBg = bg || roleBg
                            val begin = attr(el, "begin")?.let(::parseTime)
                            val end = attr(el, "end")?.let(::parseTime)
                            val nestedTimed = elementChildren(el).any(::hasTimedSpan) ||
                                run {
                                    val nested = el.childNodes
                                    (0 until nested.length).any { hasTimedSpan(nested.item(it)) }
                                }
                            if (begin != null) {
                                if (!nestedTimed) {
                                    val text = textContent(el)
                                    val e = end ?: begin
                                    if (text.isNotEmpty()) {
                                        atoms.add(Atom(text, begin to maxOf(e, begin), childBg))
                                    }
                                } else {
                                    // Enveloppe datée : ses enfants portent le vrai minutage.
                                    collectAtoms(el, childBg, atoms)
                                }
                            } else {
                                collectAtoms(el, childBg, atoms)
                            }
                        }
                        else -> collectAtoms(el, bg, atoms)
                    }
                }
                else -> Unit
            }
        }
    }

    private fun buildWords(atoms: List<Atom>, wantBg: Boolean, lineStart: Long, lineEnd: Long): List<LyricWord> {
        val words = ArrayList<LyricWord>()
        var current = ArrayList<LyricPart>()

        fun flush() {
            if (current.isEmpty()) return
            val taken = current
            current = ArrayList()
            val hasTimed = taken.any { it.timed }
            val text = taken.joinToString("") { it.text }
            if (text.isBlank()) return
            if (hasTimed) {
                val start = taken.filter { it.timed }.minOf { it.startMs }
                val end = maxOf(taken.filter { it.timed }.maxOf { it.endMs }, start)
                val parts = taken.map { p ->
                    if (p.timed) p else p.copy(startMs = start, endMs = end)
                }
                words.add(LyricWord(text, start, end, parts))
            } else {
                // Mot purement littéral : minutage de ligne, aucun fragment.
                words.add(LyricWord(text, lineStart, lineEnd, emptyList()))
            }
        }

        for (atom in atoms) {
            if (atom.bg != wantBg) continue
            val text = atom.text
            if (text.isBlank()) {
                flush()
                continue
            }
            if (text.first().isWhitespace()) flush()
            val timing = atom.timing
            if (timing != null) {
                // Un span daté est une unité datée même s'il contient des espaces :
                // son minutage n'est jamais inventé ni réparti entre les mots.
                val (b, e) = timing
                current.add(LyricPart(text.trim(), b, maxOf(e, b), timed = true))
            } else {
                val tokens = splitWhitespace(text)
                for ((i, tok) in tokens.withIndex()) {
                    if (i > 0) flush()
                    current.add(LyricPart(tok, 0L, 0L, timed = false))
                }
            }
            if (text.last().isWhitespace()) flush()
        }
        flush()
        return words
    }

    private fun splitWhitespace(text: String): List<String> {
        val out = ArrayList<String>()
        val sb = StringBuilder()
        for (ch in text) {
            if (ch.isWhitespace()) {
                if (sb.isNotEmpty()) {
                    out.add(sb.toString())
                    sb.setLength(0)
                }
            } else {
                sb.append(ch)
            }
        }
        if (sb.isNotEmpty()) out.add(sb.toString())
        return out
    }
}
