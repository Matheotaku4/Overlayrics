package io.github.matheotaku4.overlayrics.data

/** Styles d'affichage de l'overlay, comme sur le bureau. */
enum class OverlayStyle(val id: String, val label: String) {
    KARAOKE("karaoke", "Karaoké"),
    SCROLL("scroll", "Défilement"),
    PANEL("panel", "Panneau latéral");

    /** Taille logique par défaut (pixels « bureau ») : largeur × hauteur. */
    fun defaultWidth(): Float = when (this) {
        KARAOKE -> 920f
        SCROLL -> 760f
        PANEL -> 660f
    }

    fun defaultHeight(): Float = when (this) {
        KARAOKE -> 200f
        SCROLL -> 440f
        PANEL -> 580f
    }

    fun next(): OverlayStyle = when (this) {
        KARAOKE -> SCROLL
        SCROLL -> PANEL
        PANEL -> KARAOKE
    }

    companion object {
        fun fromId(id: String?): OverlayStyle = entries.firstOrNull { it.id == id } ?: KARAOKE
    }
}

/** Positions préréglées de l'overlay sur l'écran (comme `PositionPreset` du bureau). */
enum class OverlayPosition(val id: String, val label: String) {
    TOP_LEFT("top_left", "Haut gauche"),
    TOP_CENTER("top_center", "Haut centre"),
    TOP_RIGHT("top_right", "Haut droite"),
    CENTER_LEFT("center_left", "Milieu gauche"),
    CENTER("center", "Centre"),
    CENTER_RIGHT("center_right", "Milieu droite"),
    BOTTOM_LEFT("bottom_left", "Bas gauche"),
    BOTTOM_CENTER("bottom_center", "Bas centre"),
    BOTTOM_RIGHT("bottom_right", "Bas droite"),
    CUSTOM("custom", "Personnalisée");

    companion object {
        fun fromId(id: String?): OverlayPosition = entries.firstOrNull { it.id == id } ?: BOTTOM_CENTER
    }
}

/**
 * Réglages de l'overlay : mêmes options que le bureau (style, position, texte,
 * fond, contour, crédit, silences, décalages, lecteur préféré…).
 *
 * Les tailles de texte et les marges sont exprimées en pixels « bureau »
 * (44 px par défaut, marges 36 / 72 px) : sur le téléphone, tout l'overlay est
 * mis à l'échelle de la largeur de la fenêtre, ce qui garde exactement les
 * mêmes proportions que sur un écran de bureau.
 */
data class OverlaySettings(
    val style: OverlayStyle = OverlayStyle.KARAOKE,
    val position: OverlayPosition = OverlayPosition.BOTTOM_CENTER,
    /** Position personnalisée : fractions (0..1) de l'espace libre de l'écran. */
    val customXFraction: Float = 0.5f,
    val customYFraction: Float = 0.5f,
    val marginX: Int = 36,
    val marginY: Int = 72,
    /** Largeur / hauteur de la fenêtre en dp ; null = taille par défaut du style. */
    val widthDp: Float? = null,
    val heightDp: Float? = null,
    /** Famille de police ; vide = police système par défaut. */
    val fontFamily: String = "",
    /** Taille de police en pixels « bureau » (44 px = look Better Lyrics). */
    val fontSizePx: Float = 44f,
    val lineHeight: Float = 1.25f,
    val opacity: Float = 0.97f,
    val background: Boolean = true,
    val backgroundOpacity: Float = 0.42f,
    val radius: Float = 22f,
    val outline: Boolean = true,
    val outlineWidth: Float = 1.5f,
    val showCover: Boolean = true,
    val showCredit: Boolean = true,
    val showInstrumental: Boolean = true,
    val showTrackInfo: Boolean = true,
    val instrumentalGapMs: Int = 6_000,
    val hideOnPause: Boolean = false,
    val hideWithoutLyrics: Boolean = false,
    /** Décalage automatique selon la latence de la sortie audio. */
    val autoOffset: Boolean = true,
    val offsetMs: Int = 0,
    val fpsLimit: Int = 60,
    /** Lecteur préféré (paquet de la session média) ; vide = priorité à celui qui joue. */
    val preferredPlayer: String = "",
    val reduceMotion: Boolean = false,
    val editMode: Boolean = false,
) {
    fun clamped(): OverlaySettings = copy(
        customXFraction = customXFraction.takeIf { it.isFinite() }?.coerceIn(0f, 1f) ?: 0.5f,
        customYFraction = customYFraction.takeIf { it.isFinite() }?.coerceIn(0f, 1f) ?: 0.5f,
        marginX = marginX.coerceIn(MIN_MARGIN, MAX_MARGIN),
        marginY = marginY.coerceIn(MIN_MARGIN, MAX_MARGIN),
        widthDp = widthDp?.takeIf { it.isFinite() }?.coerceIn(MIN_WIDTH_DP, MAX_WIDTH_DP),
        heightDp = heightDp?.takeIf { it.isFinite() }?.coerceIn(MIN_HEIGHT_DP, MAX_HEIGHT_DP),
        fontFamily = fontFamily.trim(),
        fontSizePx = fontSizePx.takeIf { it.isFinite() }?.coerceIn(MIN_FONT_PX, MAX_FONT_PX) ?: 44f,
        lineHeight = lineHeight.takeIf { it.isFinite() }?.coerceIn(MIN_LINE_HEIGHT, MAX_LINE_HEIGHT) ?: 1.25f,
        opacity = opacity.takeIf { it.isFinite() }?.coerceIn(MIN_OPACITY, 1f) ?: 0.97f,
        backgroundOpacity = backgroundOpacity.takeIf { it.isFinite() }?.coerceIn(0f, 1f) ?: 0.42f,
        radius = radius.takeIf { it.isFinite() }?.coerceIn(0f, MAX_RADIUS) ?: 22f,
        outlineWidth = outlineWidth.takeIf { it.isFinite() }?.coerceIn(0f, MAX_OUTLINE) ?: 1.5f,
        instrumentalGapMs = instrumentalGapMs.coerceIn(MIN_GAP_MS, MAX_GAP_MS),
        offsetMs = offsetMs.coerceIn(MIN_OFFSET_MS, MAX_OFFSET_MS),
        fpsLimit = fpsLimit.coerceIn(MIN_FPS, MAX_FPS),
        preferredPlayer = preferredPlayer.trim(),
    )

    companion object {
        const val MIN_FONT_PX = 12f
        const val MAX_FONT_PX = 120f
        const val MIN_LINE_HEIGHT = 0.9f
        const val MAX_LINE_HEIGHT = 2.4f
        const val MIN_OPACITY = 0.05f
        const val MAX_RADIUS = 120f
        const val MAX_OUTLINE = 6f
        const val MIN_GAP_MS = 2_000
        const val MAX_GAP_MS = 60_000
        const val MIN_OFFSET_MS = -10_000
        const val MAX_OFFSET_MS = 10_000
        const val OFFSET_STEP_MS = 50
        const val MIN_FPS = 5
        const val MAX_FPS = 144
        const val MIN_MARGIN = 0
        const val MAX_MARGIN = 400
        const val MIN_WIDTH_DP = 180f
        const val MAX_WIDTH_DP = 720f
        const val MIN_HEIGHT_DP = 70f
        const val MAX_HEIGHT_DP = 760f
    }
}

/** Préréglages d'apparence, identiques à ceux du bureau (`overlayrics preset`). */
enum class PresetGroup(val label: String) {
    DEFAULT("Par défaut"),
    SIZE("Taille"),
    OPACITY("Opacité"),
    GAMING("Jeu"),
}

enum class Preset(val id: String, val label: String, val description: String, val group: PresetGroup) {
    BETTER_LYRICS(
        "better_lyrics",
        "Better Lyrics (par défaut)",
        "Look Better Lyrics : texte blanc, taille 44 px, fond translucide à 42 % — le préréglage par défaut",
        PresetGroup.DEFAULT,
    ),
    SIZE_SMALL("size_small", "Petit (30 px)", "Texte de 30 px, interligne 1,20", PresetGroup.SIZE),
    SIZE_NORMAL("size_normal", "Normal (44 px)", "Texte de 44 px, interligne 1,25 (valeur par défaut)", PresetGroup.SIZE),
    SIZE_LARGE("size_large", "Grand (60 px)", "Texte de 60 px, interligne 1,25", PresetGroup.SIZE),
    OPACITY_NORMAL("opacity_normal", "Normale (fond 42 %)", "Overlay à 97 %, fond affiché à 42 %", PresetGroup.OPACITY),
    OPACITY_LIGHT("opacity_light", "Légère (fond 22 %)", "Overlay à 90 %, fond affiché à 22 %", PresetGroup.OPACITY),
    OPACITY_NONE("opacity_none", "Sans fond (0 %)", "Overlay opaque à 100 %, aucun fond", PresetGroup.OPACITY),
    MINIMAL(
        "minimal",
        "Minimal (jeu)",
        "Petites paroles de 26 px, sans fond, contour renforcé, sans titre ni pochette : discret en jeu",
        PresetGroup.GAMING,
    );

    /** Applique le préréglage : les champs hors de son périmètre (position, style…) sont conservés. */
    fun apply(settings: OverlaySettings): OverlaySettings = when (this) {
        BETTER_LYRICS -> settings.copy(
            fontSizePx = 44f,
            lineHeight = 1.25f,
            opacity = 0.97f,
            background = true,
            backgroundOpacity = 0.42f,
            radius = 22f,
            outline = true,
            outlineWidth = 1.5f,
            showCover = true,
            showCredit = true,
            showInstrumental = true,
            showTrackInfo = true,
        )
        SIZE_SMALL -> settings.copy(fontSizePx = 30f, lineHeight = 1.20f)
        SIZE_NORMAL -> settings.copy(fontSizePx = 44f, lineHeight = 1.25f)
        SIZE_LARGE -> settings.copy(fontSizePx = 60f, lineHeight = 1.25f)
        OPACITY_NORMAL -> settings.copy(opacity = 0.97f, background = true, backgroundOpacity = 0.42f)
        OPACITY_LIGHT -> settings.copy(opacity = 0.90f, background = true, backgroundOpacity = 0.22f)
        OPACITY_NONE -> settings.copy(opacity = 1.0f, background = false, backgroundOpacity = 0f)
        MINIMAL -> settings.copy(
            fontSizePx = 26f,
            lineHeight = 1.15f,
            opacity = 1.0f,
            background = false,
            backgroundOpacity = 0f,
            radius = 0f,
            outline = true,
            outlineWidth = 2.5f,
            showCover = false,
            showTrackInfo = false,
            showInstrumental = true,
            showCredit = true,
        )
    }.clamped()

    companion object {
        fun ofGroup(group: PresetGroup): List<Preset> = entries.filter { it.group == group }
    }
}

/** Sources de paroles : activation, ordre de priorité et clé Better Lyrics. */
data class SourceSettings(
    val order: List<String> = DEFAULT_ORDER,
    val betterLyricsApiKey: String = "",
) {
    /** Identifiants connus, dans l'ordre par défaut. */
    fun enabled(): List<String> = order.map { it.trim().lowercase() }.filter { it in KNOWN }.distinct()

    fun isEnabled(id: String): Boolean = id in enabled()

    fun setEnabled(id: String, enabled: Boolean): SourceSettings {
        if (id !in KNOWN) return this
        val list = enabled().toMutableList()
        if (enabled) {
            if (id !in list) list.add(id)
        } else {
            list.remove(id)
        }
        return copy(order = list)
    }

    fun move(id: String, delta: Int): SourceSettings {
        val list = enabled().toMutableList()
        val pos = list.indexOf(id)
        if (pos < 0) return this
        val next = (pos + delta).coerceIn(0, list.size - 1)
        if (next == pos) return this
        list.removeAt(pos)
        list.add(next, id)
        return copy(order = list)
    }

    companion object {
        val KNOWN = listOf("betterlyrics", "unison", "lrclib", "youlyplus", "lrcred")
        val DEFAULT_ORDER = KNOWN

        fun label(id: String): String = when (id) {
            "betterlyrics" -> "Better Lyrics"
            "unison" -> "Unison"
            "lrclib" -> "LRCLIB"
            "youlyplus" -> "YouLyPlus"
            "lrcred" -> "lrc.red"
            else -> id
        }
    }
}

/** Choix manuel mémorisé pour un morceau. */
enum class ManualChoice(val id: String) {
    /** Paroles choisies ou importées, stockées dans le cache manuel. */
    MANUAL("manual"),
    /** L'utilisateur a marqué ce morceau « pas de paroles ». */
    NONE("none");

    companion object {
        fun fromId(id: String?): ManualChoice? = entries.firstOrNull { it.id == id }
    }
}
