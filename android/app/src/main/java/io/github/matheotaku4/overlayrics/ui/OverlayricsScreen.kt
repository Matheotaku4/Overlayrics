package io.github.matheotaku4.overlayrics.ui

import android.Manifest
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.matheotaku4.overlayrics.BuildConfig
import io.github.matheotaku4.overlayrics.OverlayricsApp
import io.github.matheotaku4.overlayrics.data.OverlayAnchor
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import io.github.matheotaku4.overlayrics.data.OverlayStyle
import io.github.matheotaku4.overlayrics.data.SettingsStore
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.overlay.DisplayList
import io.github.matheotaku4.overlayrics.overlay.LyricsUiState
import io.github.matheotaku4.overlayrics.overlay.LyricsView
import io.github.matheotaku4.overlayrics.overlay.OverlayMetrics
import io.github.matheotaku4.overlayrics.overlay.OverlayService
import io.github.matheotaku4.overlayrics.overlay.OverlayState
import io.github.matheotaku4.overlayrics.overlay.TrackUi
import java.io.File
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
fun OverlayricsScreen(app: OverlayricsApp) {
    val context = LocalContext.current
    val settings by app.settings.settings.collectAsStateWithLifecycle()
    val offsetRevision by app.settings.trackOffsetRevision.collectAsStateWithLifecycle()
    val running by OverlayState.serviceRunning.collectAsStateWithLifecycle()
    val nowPlaying by OverlayState.nowPlaying.collectAsStateWithLifecycle()
    val lyricsState by OverlayState.lyrics.collectAsStateWithLifecycle()

    // Les autorisations changent dans les écrans système : on les relit au retour.
    var permissionTick by remember { mutableStateOf(0) }
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) permissionTick++
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }
    val hasOverlayPermission = remember(permissionTick) { Settings.canDrawOverlays(context) }
    val hasListenerAccess = remember(permissionTick) { hasNotificationAccess(context) }

    val notificationPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { permissionTick++ }

    val scope = rememberCoroutineScope()
    var cacheMessage by remember { mutableStateOf<String?>(null) }

    val trackKey = nowPlaying?.let {
        TextMatch.offsetKey(TrackInfo(it.title, it.artist, it.album, it.durationMs))
    }.orEmpty()
    val trackOffset = if (trackKey.isEmpty()) {
        0
    } else {
        remember(trackKey, offsetRevision) { app.settings.trackOffset(trackKey) }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .verticalScroll(rememberScrollState())
            .statusBarsPadding()
            .navigationBarsPadding()
            .padding(horizontal = 18.dp)
            .padding(top = 12.dp, bottom = 28.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Header()
        StatusCard(
            running = running,
            nowPlaying = nowPlaying,
            lyricsState = lyricsState,
            hasOverlayPermission = hasOverlayPermission,
            hasListenerAccess = hasListenerAccess,
            onOpenOverlayPermission = { openOverlaySettings(context) },
            onOpenListenerAccess = { openNotificationAccessSettings(context) },
            onRetryLyrics = { OverlayService.retry(context) },
            onToggleOverlay = {
                if (running) {
                    OverlayService.stop(context)
                } else if (!Settings.canDrawOverlays(context)) {
                    openOverlaySettings(context)
                } else {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                        !hasNotificationPermission(context)
                    ) {
                        notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                    }
                    OverlayService.start(context)
                }
            },
        )
        SyncCard(
            settings = settings,
            trackKey = trackKey,
            trackOffset = trackOffset,
            onGlobalDelta = { delta ->
                app.settings.update { it.copy(offsetMs = it.offsetMs + delta) }
            },
            onTrackDelta = { delta ->
                if (trackKey.isNotEmpty()) app.settings.adjustTrackOffset(trackKey, delta)
            },
            onTrackReset = {
                if (trackKey.isNotEmpty()) app.settings.resetTrackOffset(trackKey)
            },
        )
        AppearanceCard(settings = settings, store = app.settings)
        PreviewCard(settings = settings)
        AboutCard(
            cacheMessage = cacheMessage,
            onClearCache = {
                scope.launch {
                    val removed = withContext(Dispatchers.IO) {
                        val dir = File(app.cacheDir, "lyrics")
                        val count = dir.listFiles()?.count { it.isFile } ?: 0
                        app.repository.clearCache()
                        count
                    }
                    cacheMessage = if (removed == 0) "Cache déjà vide" else "Cache vidé ($removed)"
                }
            },
        )
    }
}

@Composable
private fun Header() {
    Column(Modifier.padding(top = 6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                text = "Overlayrics",
                style = MaterialTheme.typography.headlineMedium,
                color = Cream,
            )
            Spacer(Modifier.width(10.dp))
            Surface(color = InkRaised, shape = RoundedCornerShape(50)) {
                Text(
                    text = "Android ${BuildConfig.VERSION_NAME}",
                    style = MaterialTheme.typography.labelMedium,
                    color = CreamDim,
                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                )
            }
        }
        Text(
            text = "Paroles synchronisées en surimpression sur n'importe quelle application.",
            style = MaterialTheme.typography.bodyMedium,
            color = CreamDim,
            modifier = Modifier.padding(top = 4.dp),
        )
    }
}

@Composable
private fun SectionCard(title: String?, content: @Composable ColumnScope.() -> Unit) {
    Card(
        colors = CardDefaults.cardColors(containerColor = InkSurface),
        shape = RoundedCornerShape(20.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (title != null) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleMedium,
                    color = Cream,
                )
            }
            content()
        }
    }
}

@Composable
private fun StatusCard(
    running: Boolean,
    nowPlaying: TrackUi?,
    lyricsState: LyricsUiState,
    hasOverlayPermission: Boolean,
    hasListenerAccess: Boolean,
    onOpenOverlayPermission: () -> Unit,
    onOpenListenerAccess: () -> Unit,
    onRetryLyrics: () -> Unit,
    onToggleOverlay: () -> Unit,
) {
    SectionCard(title = "Overlay") {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(10.dp)
                    .clip(CircleShape)
                    .background(if (running) AccentGreen else OutlineDark),
            )
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    text = statusTitle(running, nowPlaying),
                    style = MaterialTheme.typography.bodyLarge,
                    fontWeight = FontWeight.Medium,
                    color = Cream,
                )
                Text(
                    text = statusSubtitle(running, lyricsState, hasListenerAccess),
                    style = MaterialTheme.typography.bodySmall,
                    color = CreamDim,
                )
            }
        }
        Button(
            onClick = onToggleOverlay,
            modifier = Modifier
                .fillMaxWidth()
                .height(52.dp),
            shape = RoundedCornerShape(14.dp),
            colors = if (running) {
                ButtonDefaults.buttonColors(containerColor = InkRaised, contentColor = Cream)
            } else {
                ButtonDefaults.buttonColors()
            },
        ) {
            Text(
                text = if (running) "Masquer l'overlay" else "Afficher l'overlay",
                style = MaterialTheme.typography.labelLarge,
            )
        }
        val canRetry = running && nowPlaying != null &&
            (lyricsState is LyricsUiState.Error || lyricsState is LyricsUiState.NotFound)
        if (canRetry) {
            OutlinedButton(
                onClick = onRetryLyrics,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(46.dp),
                shape = RoundedCornerShape(12.dp),
            ) {
                Text("Réessayer la recherche de paroles", style = MaterialTheme.typography.labelMedium)
            }
        }
        HorizontalDivider(color = OutlineDark)
        PermissionRow(
            title = "Accès aux notifications",
            description = "Pour lire le lecteur de musique (Spotify, YouTube Music, lecteur local…).",
            granted = hasListenerAccess,
            actionLabel = "Autoriser",
            onAction = onOpenListenerAccess,
        )
        PermissionRow(
            title = "Affichage par-dessus les autres applications",
            description = "Indispensable pour afficher les paroles sur les autres applications.",
            granted = hasOverlayPermission,
            actionLabel = "Autoriser",
            onAction = onOpenOverlayPermission,
        )
    }
}

@Composable
private fun PermissionRow(
    title: String,
    description: String,
    granted: Boolean,
    actionLabel: String,
    onAction: () -> Unit,
) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Text(
            text = if (granted) "✓" else "!",
            color = if (granted) AccentGreen else AccentRed,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.width(22.dp),
        )
        Column(Modifier.weight(1f).padding(end = 8.dp)) {
            Text(title, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
            Text(description, style = MaterialTheme.typography.bodySmall, color = CreamDim)
        }
        if (granted) {
            Text(
                text = "Accordé",
                style = MaterialTheme.typography.labelMedium,
                color = AccentGreen,
            )
        } else {
            FilledTonalButton(
                onClick = onAction,
                shape = RoundedCornerShape(12.dp),
                contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
            ) {
                Text(actionLabel, style = MaterialTheme.typography.labelMedium)
            }
        }
    }
}

@Composable
private fun SyncCard(
    settings: OverlaySettings,
    trackKey: String,
    trackOffset: Int,
    onGlobalDelta: (Int) -> Unit,
    onTrackDelta: (Int) -> Unit,
    onTrackReset: () -> Unit,
) {
    SectionCard(title = "Synchronisation") {
        OffsetRow(title = "Décalage global", valueMs = settings.offsetMs, onDelta = onGlobalDelta)
        if (trackKey.isNotEmpty()) {
            OffsetRow(
                title = "Ce morceau",
                valueMs = trackOffset,
                onDelta = onTrackDelta,
                onReset = if (trackOffset != 0) onTrackReset else null,
            )
        }
        Text(
            text = "Un décalage positif avance les paroles. Le décalage par morceau est mémorisé.",
            style = MaterialTheme.typography.bodySmall,
            color = CreamDim,
        )
    }
}

@Composable
private fun OffsetRow(
    title: String,
    valueMs: Int,
    onDelta: (Int) -> Unit,
    onReset: (() -> Unit)? = null,
) {
    val step = OverlaySettings.OFFSET_STEP_MS
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
                modifier = Modifier.weight(1f),
            )
            Text(
                text = formatOffset(valueMs),
                style = MaterialTheme.typography.labelLarge,
                color = Cream,
            )
        }
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            OutlinedButton(
                onClick = { onDelta(-step) },
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(12.dp),
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp),
            ) {
                Text("−$step ms", style = MaterialTheme.typography.labelMedium)
            }
            OutlinedButton(
                onClick = { onDelta(step) },
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(12.dp),
                contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp),
            ) {
                Text("+$step ms", style = MaterialTheme.typography.labelMedium)
            }
            if (onReset != null) {
                OutlinedButton(
                    onClick = onReset,
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(12.dp),
                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 8.dp),
                ) {
                    Text("Effacer", style = MaterialTheme.typography.labelMedium)
                }
            }
        }
    }
}

@Composable
private fun AppearanceCard(settings: OverlaySettings, store: SettingsStore) {
    SectionCard(title = "Apparence") {
        FieldLabel("Style")
        SegmentedChoice(
            options = listOf(
                OverlayStyle.KARAOKE to OverlayStyle.KARAOKE.label,
                OverlayStyle.SCROLL to OverlayStyle.SCROLL.label,
            ),
            selected = settings.style,
            onSelect = { style -> store.update { it.copy(style = style) } },
        )
        FieldLabel("Position")
        SegmentedChoice(
            options = OverlayAnchor.entries.map { it to it.label },
            selected = settings.anchor,
            onSelect = { anchor -> store.update { it.copy(anchor = anchor) } },
        )
        SliderRow(
            title = "Taille du texte",
            valueLabel = "${settings.fontSizeSp.roundToInt()} sp",
            value = settings.fontSizeSp,
            range = OverlaySettings.MIN_FONT_SP..OverlaySettings.MAX_FONT_SP,
            steps = 11,
        ) { value ->
            store.update { it.copy(fontSizeSp = (value / 2f).roundToInt() * 2f) }
        }
        SliderRow(
            title = "Opacité",
            valueLabel = "${(settings.opacity * 100f).roundToInt()} %",
            value = settings.opacity,
            range = OverlaySettings.MIN_OPACITY..1f,
        ) { value ->
            store.update { it.copy(opacity = value) }
        }
        SliderRow(
            title = "Fond",
            valueLabel = "${(settings.backgroundOpacity * 100f).roundToInt()} %",
            value = settings.backgroundOpacity,
            range = 0f..OverlaySettings.MAX_BACKGROUND,
        ) { value ->
            store.update { it.copy(backgroundOpacity = value) }
        }
        HorizontalDivider(color = OutlineDark)
        ToggleRow(
            title = "Afficher le crédit",
            description = "Source des paroles sous les lignes (le crédit lrc.red reste toujours affiché).",
            checked = settings.showCredit,
        ) { value -> store.update { it.copy(showCredit = value) } }
        ToggleRow(
            title = "Notes pendant les silences",
            description = "Affiche ♪ quand aucune ligne n'est chantée pendant 6 s ou plus.",
            checked = settings.showInstrumental,
        ) { value -> store.update { it.copy(showInstrumental = value) } }
        ToggleRow(
            title = "Masquer en pause",
            description = "L'overlay disparaît quand la lecture est en pause.",
            checked = settings.hideOnPause,
        ) { value -> store.update { it.copy(hideOnPause = value) } }
        ToggleRow(
            title = "Mouvement réduit",
            description = "Pas de balayage animé ni de défilement fluide.",
            checked = settings.reduceMotion,
        ) { value -> store.update { it.copy(reduceMotion = value) } }
    }
}

@Composable
private fun FieldLabel(text: String) {
    Text(
        text = text,
        style = MaterialTheme.typography.labelMedium,
        color = CreamDim,
    )
}

@Composable
private fun <T> SegmentedChoice(
    options: List<Pair<T, String>>,
    selected: T,
    onSelect: (T) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(InkRaised)
            .padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        for ((value, label) in options) {
            val active = value == selected
            Box(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(10.dp))
                    .background(if (active) Cream else Color.Transparent)
                    .clickable { onSelect(value) }
                    .padding(vertical = 10.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = label,
                    style = MaterialTheme.typography.labelLarge,
                    color = if (active) Ink else CreamDim,
                    fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                )
            }
        }
    }
}

@Composable
private fun SliderRow(
    title: String,
    valueLabel: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    steps: Int = 0,
    onChange: (Float) -> Unit,
) {
    Column {
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
                modifier = Modifier.weight(1f),
            )
            Text(text = valueLabel, style = MaterialTheme.typography.labelLarge, color = Cream)
        }
        Slider(
            value = value.coerceIn(range.start, range.endInclusive),
            onValueChange = onChange,
            valueRange = range,
            steps = steps,
        )
    }
}

@Composable
private fun ToggleRow(
    title: String,
    description: String?,
    checked: Boolean,
    onChange: (Boolean) -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable { onChange(!checked) }
            .padding(vertical = 2.dp),
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
            if (description != null) {
                Text(description, style = MaterialTheme.typography.bodySmall, color = CreamDim)
            }
        }
        Switch(checked = checked, onCheckedChange = onChange)
    }
}

@Composable
private fun PreviewCard(settings: OverlaySettings) {
    val demoDoc = remember { DemoLyrics.doc }
    val demoStart = remember { SystemClock.elapsedRealtime() }
    val items = remember(settings.showInstrumental) {
        DisplayList.build(demoDoc, settings.showInstrumental, demoDoc.durationMs)
    }
    // Même hauteur que la fenêtre d'overlay réelle pour ce style et cette taille.
    val fontScale = LocalDensity.current.fontScale
    val previewHeight = OverlayMetrics.heightDp(
        fontSizeSp = settings.fontSizeSp,
        style = settings.style,
        hasCredit = settings.showCredit,
        fontScale = fontScale,
    ).dp
    SectionCard(title = "Aperçu") {
        AndroidView(
            factory = { context -> LyricsView(context) },
            update = { view ->
                val currentSettings = settings
                val currentItems = items
                val version = currentItems.size * 31 + if (currentSettings.showInstrumental) 1 else 2
                view.source = {
                    val cycle = (demoDoc.durationMs ?: 20_000L) + 600L
                    val position = (SystemClock.elapsedRealtime() - demoStart) % cycle
                    LyricsView.Snapshot(
                        items = currentItems,
                        itemsVersion = version,
                        positionMs = position,
                        playing = true,
                        style = currentSettings.style,
                        settings = currentSettings,
                        credit = demoDoc.creditText(true),
                        sync = demoDoc.sync,
                    )
                }
            },
            modifier = Modifier
                .fillMaxWidth()
                .height(previewHeight)
                .clip(RoundedCornerShape(16.dp))
                .background(Ink),
        )
        Text(
            text = "Paroles de démonstration animées avec vos réglages actuels.",
            style = MaterialTheme.typography.bodySmall,
            color = CreamDim,
        )
    }
}

@Composable
private fun AboutCard(cacheMessage: String?, onClearCache: () -> Unit) {
    SectionCard(title = "À propos") {
        Text(
            text = "Paroles fournies par LRCLIB et lrc.red, avec le crédit de la source. " +
                "Aucun compte, aucune publicité, aucune télémétrie : le réseau ne sert qu'à chercher les paroles.",
            style = MaterialTheme.typography.bodySmall,
            color = CreamDim,
        )
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            OutlinedButton(
                onClick = onClearCache,
                shape = RoundedCornerShape(12.dp),
                contentPadding = PaddingValues(horizontal = 14.dp, vertical = 8.dp),
            ) {
                Text("Vider le cache des paroles", style = MaterialTheme.typography.labelMedium)
            }
            if (cacheMessage != null) {
                Text(cacheMessage, style = MaterialTheme.typography.bodySmall, color = AccentGreen)
            }
        }
        Text(
            text = "Overlayrics ${BuildConfig.VERSION_NAME} (Android) · Licence GPL-3.0-or-later",
            style = MaterialTheme.typography.bodySmall,
            color = CreamDim,
        )
    }
}

private fun statusTitle(running: Boolean, nowPlaying: TrackUi?): String = when {
    !running -> "Overlay masqué"
    nowPlaying == null -> "Aucun lecteur détecté"
    else -> listOf(nowPlaying.title, nowPlaying.artist)
        .filter { it.isNotBlank() }
        .joinToString(" — ")
}

private fun statusSubtitle(running: Boolean, state: LyricsUiState, hasListenerAccess: Boolean): String {
    if (!running) return "Activez l'overlay pour afficher les paroles."
    if (!hasListenerAccess) return "Accès aux notifications manquant : autorisez-le pour détecter la musique."
    return when (state) {
        LyricsUiState.Idle -> "En attente d'un lecteur…"
        LyricsUiState.Loading -> "Recherche des paroles…"
        is LyricsUiState.Ready -> {
            val sync = when (state.sync) {
                SyncLevel.WORD -> "mot à mot"
                SyncLevel.LINE -> "ligne par ligne"
                SyncLevel.PLAIN -> "texte simple"
            }
            "Paroles : ${state.source} · $sync" + if (state.cached) " · cache" else ""
        }
        LyricsUiState.Instrumental -> "Morceau instrumental"
        LyricsUiState.NotFound -> "Paroles introuvables pour ce morceau"
        is LyricsUiState.Error -> "Erreur : ${state.message}"
    }
}

private fun formatOffset(ms: Int): String = when {
    ms > 0 -> "+$ms ms"
    else -> "$ms ms"
}
