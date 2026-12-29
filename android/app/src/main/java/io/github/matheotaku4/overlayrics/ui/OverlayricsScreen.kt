package io.github.matheotaku4.overlayrics.ui

import android.Manifest
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.matheotaku4.overlayrics.BuildConfig
import io.github.matheotaku4.overlayrics.OverlayricsApp
import io.github.matheotaku4.overlayrics.data.ManualChoice
import io.github.matheotaku4.overlayrics.data.OverlayPosition
import io.github.matheotaku4.overlayrics.data.OverlaySettings
import io.github.matheotaku4.overlayrics.data.OverlayStyle
import io.github.matheotaku4.overlayrics.data.Preset
import io.github.matheotaku4.overlayrics.data.PresetGroup
import io.github.matheotaku4.overlayrics.data.SettingsStore
import io.github.matheotaku4.overlayrics.data.SourceSettings
import io.github.matheotaku4.overlayrics.lyrics.CandidateSearch
import io.github.matheotaku4.overlayrics.lyrics.LyricsResult
import io.github.matheotaku4.overlayrics.lyrics.SyncLevel
import io.github.matheotaku4.overlayrics.lyrics.TextMatch
import io.github.matheotaku4.overlayrics.lyrics.providers.LyricsCandidate
import io.github.matheotaku4.overlayrics.media.PlayerInfo
import io.github.matheotaku4.overlayrics.media.TrackInfo
import io.github.matheotaku4.overlayrics.overlay.LyricsUiState
import io.github.matheotaku4.overlayrics.overlay.LyricsView
import io.github.matheotaku4.overlayrics.overlay.OverlayMetrics
import io.github.matheotaku4.overlayrics.overlay.OverlayService
import io.github.matheotaku4.overlayrics.overlay.OverlayState
import io.github.matheotaku4.overlayrics.overlay.TrackUi
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
fun OverlayricsScreen(app: OverlayricsApp) {
    val context = LocalContext.current
    val settings by app.settings.settings.collectAsStateWithLifecycle()
    val sources by app.settings.sources.collectAsStateWithLifecycle()
    val offsetRevision by app.settings.trackOffsetRevision.collectAsStateWithLifecycle()
    val manualRevision by app.settings.manualRevision.collectAsStateWithLifecycle()
    val running by OverlayState.serviceRunning.collectAsStateWithLifecycle()
    val nowPlaying by OverlayState.nowPlaying.collectAsStateWithLifecycle()
    val lyricsState by OverlayState.lyrics.collectAsStateWithLifecycle()
    val players by OverlayState.players.collectAsStateWithLifecycle()
    val currentOutput by OverlayState.currentOutput.collectAsStateWithLifecycle()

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

    val currentTrack = nowPlaying?.let { TrackInfo(it.title, it.artist, it.album, it.durationMs) }
    val trackKey = currentTrack?.let { TextMatch.offsetKey(it) }.orEmpty()
    val trackOffset = if (trackKey.isEmpty()) {
        0
    } else {
        remember(trackKey, offsetRevision) { app.settings.trackOffset(trackKey) }
    }
    val manualChoice = if (trackKey.isEmpty()) {
        null
    } else {
        remember(trackKey, manualRevision) { app.settings.manualChoice(trackKey) }
    }
    val learnedValue = if (currentOutput.isEmpty()) {
        null
    } else {
        remember(currentOutput, offsetRevision) { app.settings.learnedValue(currentOutput) }
    }
    val learnedTracks = if (currentOutput.isEmpty()) {
        0
    } else {
        remember(currentOutput, offsetRevision) { app.settings.learnedTracks(currentOutput) }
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
            editMode = settings.editMode,
            onOpenOverlayPermission = { openOverlaySettings(context) },
            onOpenListenerAccess = { openNotificationAccessSettings(context) },
            onRetryLyrics = { OverlayService.retry(context) },
            onToggleEdit = { OverlayService.toggleEdit(context) },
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
        if (currentTrack != null) {
            ManualLyricsCard(
                track = currentTrack,
                sources = sources,
                manualChoice = manualChoice,
                scope = scope,
                onReload = { OverlayService.reload(context) },
                onReadUri = { uri -> readTextFile(context, uri) },
                app = app,
            )
        }
        SyncCard(
            settings = settings,
            store = app.settings,
            trackKey = trackKey,
            trackOffset = trackOffset,
            currentOutput = currentOutput,
            players = players,
            learnedValue = learnedValue,
            learnedTracks = learnedTracks,
            onGlobalDelta = { delta -> app.settings.adjustGlobalOffset(delta) },
            onTrackDelta = { delta ->
                if (trackKey.isNotEmpty()) app.settings.adjustTrackOffset(trackKey, delta)
            },
            onTrackReset = {
                if (trackKey.isNotEmpty()) app.settings.resetTrackOffset(trackKey)
            },
            onResetLearned = {
                if (currentOutput.isNotEmpty()) app.settings.resetLearned(currentOutput)
            },
        )
        SourcesCard(sources = sources, store = app.settings)
        PlayersCard(
            settings = settings,
            store = app.settings,
            players = players,
            currentOutput = currentOutput,
        )
        AppearanceCard(settings = settings, store = app.settings)
        PreviewCard(settings = settings)
        AboutCard(
            cacheMessage = cacheMessage,
            onClearCache = {
                scope.launch {
                    val removed = withContext(Dispatchers.IO) { app.repository.clearCache() }
                    cacheMessage = if (removed == 0) "Cache déjà vide" else "Cache vidé ($removed fichiers)"
                }
            },
        )
    }
}

private suspend fun readTextFile(context: android.content.Context, uri: Uri): String? =
    withContext(Dispatchers.IO) {
        try {
            context.contentResolver.openInputStream(uri)?.use { input ->
                val out = java.io.ByteArrayOutputStream()
                val buf = ByteArray(16 * 1024)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    out.write(buf, 0, n)
                    if (out.size() > MAX_IMPORT_BYTES) return@withContext null
                }
                String(out.toByteArray(), Charsets.UTF_8)
            }
        } catch (_: Exception) {
            null
        }
    }

private const val MAX_IMPORT_BYTES = 2 * 1024 * 1024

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
            text = "Paroles synchronisées en surimpression sur n'importe quelle application, avec les mêmes fonctions et animations que le bureau.",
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
    editMode: Boolean,
    onOpenOverlayPermission: () -> Unit,
    onOpenListenerAccess: () -> Unit,
    onRetryLyrics: () -> Unit,
    onToggleEdit: () -> Unit,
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
        if (running) {
            OutlinedButton(
                onClick = onToggleEdit,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(46.dp),
                shape = RoundedCornerShape(12.dp),
            ) {
                Text(
                    text = if (editMode) "Terminer le mode édition" else "Mode édition (déplacer, redimensionner, pincer)",
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        val canRetry = running && nowPlaying != null && !editMode &&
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
            description = "Pour lire les lecteurs de musique (Spotify, YouTube Music, lecteur local…).",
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
private fun ManualLyricsCard(
    track: TrackInfo,
    sources: SourceSettings,
    manualChoice: ManualChoice?,
    scope: kotlinx.coroutines.CoroutineScope,
    onReload: () -> Unit,
    onReadUri: suspend (Uri) -> String?,
    app: OverlayricsApp,
) {
    var query by remember(track.identity) { mutableStateOf("${track.title} ${track.artist}".trim()) }
    var searching by remember { mutableStateOf(false) }
    var fetching by remember { mutableStateOf(false) }
    var search by remember(track.identity) { mutableStateOf<CandidateSearch?>(null) }
    var message by remember(track.identity) { mutableStateOf<String?>(null) }
    val importLauncher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            fetching = true
            message = null
            val result = withContext(Dispatchers.IO) {
                val text = onReadUri(uri)
                if (text == null) {
                    LyricsResult.Failed("fichier illisible ou trop volumineux")
                } else {
                    app.repository.importLyrics(track, text, uri.lastPathSegment)
                }
            }
            fetching = false
            when (result) {
                is LyricsResult.Found -> {
                    app.settings.setManualChoice(TextMatch.offsetKey(track), ManualChoice.MANUAL)
                    message = "Paroles importées : ${result.doc.sourceLabel}"
                    onReload()
                }
                is LyricsResult.Failed -> message = result.message
                LyricsResult.NotFound -> message = "Aucune parole trouvée"
            }
        }
    }
    SectionCard(title = "Paroles") {
        val status = when (manualChoice) {
            ManualChoice.MANUAL -> "Choix manuel actif (sélection ou fichier importé)"
            ManualChoice.NONE -> "Morceau marqué « pas de paroles »"
            null -> "Recherche automatique dans les sources activées"
        }
        Text(status, style = MaterialTheme.typography.bodySmall, color = CreamDim)
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            label = { Text("Titre et artiste") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
            FilledTonalButton(
                onClick = {
                    if (!searching) {
                        searching = true
                        message = null
                        scope.launch {
                            val q = query.trim().ifEmpty { "${track.title} ${track.artist}".trim() }
                            val result = withContext(Dispatchers.IO) { app.repository.search(track, q, sources) }
                            search = result
                            searching = false
                            if (result.candidates.isEmpty()) {
                                message = result.errors.firstOrNull() ?: "Aucune parole trouvée"
                            }
                        }
                    }
                },
                enabled = !searching && !fetching,
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
            ) {
                Text(if (searching) "Recherche…" else "Chercher", style = MaterialTheme.typography.labelMedium)
            }
            OutlinedButton(
                onClick = { importLauncher.launch(arrayOf("*/*")) },
                enabled = !fetching,
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
            ) {
                Text("Importer un fichier", style = MaterialTheme.typography.labelMedium)
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
            OutlinedButton(
                onClick = {
                    scope.launch {
                        withContext(Dispatchers.IO) { app.repository.clearManual(track) }
                        app.settings.setManualChoice(TextMatch.offsetKey(track), null)
                        search = null
                        message = "Recherche automatique rétablie"
                        onReload()
                    }
                },
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
            ) {
                Text("Paroles auto", style = MaterialTheme.typography.labelMedium)
            }
            OutlinedButton(
                onClick = {
                    scope.launch {
                        withContext(Dispatchers.IO) { app.repository.clearManual(track) }
                        app.settings.setManualChoice(TextMatch.offsetKey(track), ManualChoice.NONE)
                        search = null
                        message = "Ce morceau n'aura pas de paroles"
                        onReload()
                    }
                },
                shape = RoundedCornerShape(12.dp),
                modifier = Modifier.weight(1f),
                contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
            ) {
                Text("Pas de paroles", style = MaterialTheme.typography.labelMedium)
            }
        }
        if (fetching) {
            Text("Chargement des paroles…", style = MaterialTheme.typography.bodySmall, color = CreamDim)
        }
        message?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = CreamDim)
        }
        val result = search
        if (result != null && result.candidates.isNotEmpty()) {
            Text(
                "${result.candidates.size} résultat(s) — touchez pour choisir",
                style = MaterialTheme.typography.labelMedium,
                color = CreamDim,
            )
            for (candidate in result.candidates.take(15)) {
                CandidateRow(candidate) {
                    if (!fetching) {
                        fetching = true
                        message = null
                        scope.launch {
                            val fetched = withContext(Dispatchers.IO) {
                                app.repository.fetchCandidate(track, candidate, sources)
                            }
                            fetching = false
                            when (fetched) {
                                is LyricsResult.Found -> {
                                    app.settings.setManualChoice(TextMatch.offsetKey(track), ManualChoice.MANUAL)
                                    message = "Paroles choisies : ${fetched.doc.sourceLabel}"
                                    search = null
                                    onReload()
                                }
                                is LyricsResult.Failed -> message = fetched.message
                                LyricsResult.NotFound -> message = "Paroles indisponibles pour ce résultat"
                            }
                        }
                    }
                }
            }
        }
        if (result != null && result.errors.isNotEmpty()) {
            Text(
                "Sources en échec : ${result.errors.distinct().joinToString(" · ")}",
                style = MaterialTheme.typography.bodySmall,
                color = AccentRed,
            )
        }
        Text(
            text = "Le choix manuel et les fichiers importés (LRC, LRC enrichi, TTML, texte) restent mémorisés pour ce morceau.",
            style = MaterialTheme.typography.bodySmall,
            color = CreamDim,
        )
    }
}

@Composable
private fun CandidateRow(candidate: LyricsCandidate, onClick: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(InkRaised)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 9.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Text(
            text = listOf(candidate.sourceLabel, syncLabel(candidate.sync), candidate.formatLabel)
                .filter { it.isNotBlank() }
                .joinToString(" · "),
            style = MaterialTheme.typography.labelMedium,
            color = AccentGreen,
        )
        Text(
            text = listOf(candidate.title, candidate.artist).filter { it.isNotBlank() }.joinToString(" — "),
            style = MaterialTheme.typography.bodyMedium,
            fontWeight = FontWeight.Medium,
            color = Cream,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (candidate.preview.isNotBlank()) {
            Text(
                text = candidate.preview.replace('\n', ' '),
                style = MaterialTheme.typography.bodySmall,
                color = CreamDim,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun SyncCard(
    settings: OverlaySettings,
    store: SettingsStore,
    trackKey: String,
    trackOffset: Int,
    currentOutput: String,
    players: List<PlayerInfo>,
    learnedValue: Int?,
    learnedTracks: Int,
    onGlobalDelta: (Int) -> Unit,
    onTrackDelta: (Int) -> Unit,
    onTrackReset: () -> Unit,
    onResetLearned: () -> Unit,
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
        HorizontalDivider(color = OutlineDark)
        ToggleRow(
            title = "Décalage automatique",
            description = "Apprend le décalage manuel habituel par lecteur : au moins 3 morceaux cohérents, médiane à ±150 ms, puis la valeur apprise remplace le décalage global au morceau suivant.",
            checked = settings.autoOffset,
        ) { value -> store.update { it.copy(autoOffset = value) } }
        if (settings.autoOffset) {
            val playerLabel = players.firstOrNull { it.id == currentOutput }?.label ?: currentOutput.ifEmpty { "aucun lecteur" }
            val learnedLabel = when {
                learnedValue != null -> "valeur apprise : ${formatOffset(learnedValue)} ($learnedTracks morceaux)"
                learnedTracks > 0 -> "$learnedTracks / 3 morceaux observés pour apprendre"
                else -> "aucun échantillon pour ce lecteur"
            }
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.weight(1f)) {
                    Text(playerLabel, style = MaterialTheme.typography.bodySmall, color = Cream)
                    Text(learnedLabel, style = MaterialTheme.typography.bodySmall, color = CreamDim)
                }
                if (learnedTracks > 0) {
                    OutlinedButton(
                        onClick = onResetLearned,
                        shape = RoundedCornerShape(12.dp),
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Text("Oublier", style = MaterialTheme.typography.labelMedium)
                    }
                }
            }
            OutlinedButton(
                onClick = {
                    if (currentOutput.isNotEmpty()) {
                        store.setActiveContext(currentOutput, trackKey)
                    }
                },
                enabled = learnedValue != null && learnedValue != settings.offsetMs,
                shape = RoundedCornerShape(12.dp),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
            ) {
                Text("Appliquer la valeur apprise", style = MaterialTheme.typography.labelMedium)
            }
        }
        Text(
            text = "Un décalage positif avance les paroles. Le décalage par morceau est mémorisé ; un changement manuel du décalage global est retenu comme échantillon pour le lecteur courant.",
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
private fun SourcesCard(sources: SourceSettings, store: SettingsStore) {
    SectionCard(title = "Sources de paroles") {
        val enabled = sources.enabled()
        Text(
            text = "Les sources activées sont essayées dans cet ordre ; le meilleur résultat est choisi par précision de synchronisation (syllabes > mots > lignes > texte), puis par correspondance du morceau.",
            style = MaterialTheme.typography.bodySmall,
            color = CreamDim,
        )
        for (id in SourceSettings.KNOWN) {
            val on = id in enabled
            val index = enabled.indexOf(id)
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.weight(1f).padding(end = 8.dp)) {
                    Text(SourceSettings.label(id), style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
                    Text(sourceHint(id), style = MaterialTheme.typography.bodySmall, color = CreamDim)
                }
                if (on) {
                    SmallIconButton("↑", enabled = index > 0) {
                        store.updateSources { it.move(id, -1) }
                    }
                    SmallIconButton("↓", enabled = index in 0 until enabled.lastIndex) {
                        store.updateSources { it.move(id, 1) }
                    }
                }
                Switch(checked = on, onCheckedChange = { value -> store.updateSources { it.setEnabled(id, value) } })
            }
        }
        HorizontalDivider(color = OutlineDark)
        Text("Clé Better Lyrics (facultative)", style = MaterialTheme.typography.labelMedium, color = CreamDim)
        OutlinedTextField(
            value = sources.betterLyricsApiKey,
            onValueChange = { value -> store.updateSources { it.copy(betterLyricsApiKey = value.trim()) } },
            label = { Text("X-API-Key") },
            singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
            modifier = Modifier.fillMaxWidth(),
        )
        Text(
            text = "Sans clé, Better Lyrics répond 401 et les autres sources prennent le relais. La clé reste sur cet appareil (préférences privées de l'application).",
            style = MaterialTheme.typography.bodySmall,
            color = CreamDim,
        )
    }
}

@Composable
private fun SmallIconButton(label: String, enabled: Boolean, onClick: () -> Unit) {
    OutlinedButton(
        onClick = onClick,
        enabled = enabled,
        shape = RoundedCornerShape(10.dp),
        contentPadding = PaddingValues(0.dp),
        modifier = Modifier
            .padding(end = 4.dp)
            .size(38.dp),
    ) {
        Text(label, style = MaterialTheme.typography.labelLarge)
    }
}

private fun sourceHint(id: String): String = when (id) {
    "betterlyrics" -> "TTML syllabique, synchronisation par syllabe (clé API)"
    "unison" -> "TTML / LRC / texte, crédit Unison affiché"
    "lrclib" -> "LRC enrichi et texte, sans clé"
    "youlyplus" -> "KPoe mot à mot, crédit YouLyPlus affiché"
    "lrcred" -> "TTML ou LRC enrichi via ISRC, crédit lrc.red affiché"
    else -> ""
}

@Composable
private fun PlayersCard(
    settings: OverlaySettings,
    store: SettingsStore,
    players: List<PlayerInfo>,
    currentOutput: String,
) {
    SectionCard(title = "Lecteur préféré") {
        if (players.isEmpty()) {
            Text(
                "Aucun lecteur actif détecté pour le moment. Le lecteur qui joue est suivi automatiquement.",
                style = MaterialTheme.typography.bodySmall,
                color = CreamDim,
            )
        }
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            PlayerRow("Automatique", "Suivre le lecteur qui joue, sinon le dernier suivi", settings.preferredPlayer.isEmpty()) {
                store.update { it.copy(preferredPlayer = "") }
            }
            for (player in players) {
                val label = buildString {
                    append(player.label)
                    if (player.playing) append(" · en lecture")
                    if (player.id == currentOutput) append(" · suivi")
                }
                PlayerRow(label, player.id, settings.preferredPlayer == player.id) {
                    store.update { it.copy(preferredPlayer = player.id) }
                }
            }
            val preferred = settings.preferredPlayer
            if (preferred.isNotEmpty() && players.none { it.id == preferred }) {
                PlayerRow("$preferred (hors ligne)", "Lecteur préféré enregistré", true) {}
            }
        }
    }
}

@Composable
private fun PlayerRow(title: String, subtitle: String, selected: Boolean, onClick: () -> Unit) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(if (selected) InkRaised else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 8.dp),
    ) {
        Text(
            text = if (selected) "●" else "○",
            color = if (selected) AccentGreen else CreamDim,
            modifier = Modifier.width(22.dp),
        )
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
            Text(subtitle, style = MaterialTheme.typography.bodySmall, color = CreamDim)
        }
    }
}

private val FONT_FAMILIES = listOf(
    "" to "Sans-serif",
    "serif" to "Serif",
    "monospace" to "Monospace",
    "sans-serif-condensed" to "Condensée",
    "sans-serif-medium" to "Medium",
)

@Composable
private fun AppearanceCard(settings: OverlaySettings, store: SettingsStore) {
    SectionCard(title = "Apparence") {
        FieldLabel("Style")
        SegmentedChoice(
            options = listOf(
                OverlayStyle.KARAOKE to OverlayStyle.KARAOKE.label,
                OverlayStyle.SCROLL to OverlayStyle.SCROLL.label,
                OverlayStyle.PANEL to "Panneau",
            ),
            selected = settings.style,
            onSelect = { style -> store.update { it.copy(style = style) } },
        )
        FieldLabel("Police")
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            for ((value, label) in FONT_FAMILIES) {
                val active = settings.fontFamily == value
                OutlinedButton(
                    onClick = { store.update { it.copy(fontFamily = value) } },
                    shape = RoundedCornerShape(12.dp),
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                ) {
                    Text(
                        label,
                        style = MaterialTheme.typography.labelMedium,
                        fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                    )
                }
            }
        }
        FieldLabel("Position")
        PositionGrid(
            selected = settings.position,
            onSelect = { pos -> store.update { it.copy(position = pos) } },
        )
        FieldLabel("Préréglages")
        for (group in PresetGroup.entries) {
            Text(group.label, style = MaterialTheme.typography.bodySmall, color = CreamDim)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (preset in Preset.ofGroup(group)) {
                    OutlinedButton(
                        onClick = {
                            store.update { preset.apply(it) }
                        },
                        shape = RoundedCornerShape(12.dp),
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        Text(preset.label, style = MaterialTheme.typography.labelMedium)
                    }
                }
            }
        }
        val activePreset = Preset.entries.firstOrNull { preset -> preset.apply(settings) == settings }
        Text(
            text = activePreset?.let { "Préréglage actif : ${it.label}" } ?: "Préréglage personnalisé",
            style = MaterialTheme.typography.bodySmall,
            color = CreamDim,
        )
        HorizontalDivider(color = OutlineDark)
        SliderRow(
            title = "Taille du texte",
            valueLabel = "${settings.fontSizePx.roundToInt()} px",
            value = settings.fontSizePx,
            range = OverlaySettings.MIN_FONT_PX..OverlaySettings.MAX_FONT_PX,
            steps = 53,
        ) { value -> store.update { it.copy(fontSizePx = (value / 2f).roundToInt() * 2f) } }
        SliderRow(
            title = "Interligne",
            valueLabel = String.format(java.util.Locale.ROOT, "%.2f", settings.lineHeight),
            value = settings.lineHeight,
            range = OverlaySettings.MIN_LINE_HEIGHT..OverlaySettings.MAX_LINE_HEIGHT,
            steps = 14,
        ) { value -> store.update { it.copy(lineHeight = (value * 20f).roundToInt() / 20f) } }
        SliderRow(
            title = "Opacité de l'overlay",
            valueLabel = "${(settings.opacity * 100f).roundToInt()} %",
            value = settings.opacity,
            range = OverlaySettings.MIN_OPACITY..1f,
        ) { value -> store.update { it.copy(opacity = (value * 100f).roundToInt() / 100f) } }
        ToggleRow(
            title = "Fond",
            description = "Panneau sombre translucide derrière les paroles.",
            checked = settings.background,
        ) { value -> store.update { it.copy(background = value) } }
        if (settings.background) {
            SliderRow(
                title = "Opacité du fond",
                valueLabel = "${(settings.backgroundOpacity * 100f).roundToInt()} %",
                value = settings.backgroundOpacity,
                range = 0f..1f,
            ) { value -> store.update { it.copy(backgroundOpacity = (value * 100f).roundToInt() / 100f) } }
        }
        SliderRow(
            title = "Arrondi des coins",
            valueLabel = "${settings.radius.roundToInt()} px",
            value = settings.radius,
            range = 0f..OverlaySettings.MAX_RADIUS,
        ) { value -> store.update { it.copy(radius = value.roundToInt().toFloat()) } }
        ToggleRow(
            title = "Contour du texte",
            description = "Huit copies noires à 60 % autour des lettres (0,0426 em).",
            checked = settings.outline,
        ) { value -> store.update { it.copy(outline = value) } }
        if (settings.outline) {
            SliderRow(
                title = "Épaisseur du contour",
                valueLabel = String.format(java.util.Locale.ROOT, "%.1f px", settings.outlineWidth),
                value = settings.outlineWidth,
                range = 0f..OverlaySettings.MAX_OUTLINE,
            ) { value -> store.update { it.copy(outlineWidth = (value * 10f).roundToInt() / 10f) } }
        }
        SliderRow(
            title = "Marge horizontale",
            valueLabel = "${settings.marginX} px",
            value = settings.marginX.toFloat(),
            range = 0f..160f,
        ) { value -> store.update { it.copy(marginX = (value / 4f).roundToInt() * 4) } }
        SliderRow(
            title = "Marge verticale",
            valueLabel = "${settings.marginY} px",
            value = settings.marginY.toFloat(),
            range = 0f..240f,
        ) { value -> store.update { it.copy(marginY = (value / 4f).roundToInt() * 4) } }
        if (settings.widthDp != null || settings.heightDp != null) {
            OutlinedButton(
                onClick = { store.update { it.copy(widthDp = null, heightDp = null) } },
                shape = RoundedCornerShape(12.dp),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
            ) {
                Text("Taille de fenêtre par défaut", style = MaterialTheme.typography.labelMedium)
            }
        }
        HorizontalDivider(color = OutlineDark)
        ToggleRow(
            title = "Pochette (Panneau)",
            description = "Pochette du lecteur, sinon iTunes, sinon Cover Art Archive.",
            checked = settings.showCover,
        ) { value -> store.update { it.copy(showCover = value) } }
        ToggleRow(
            title = "Titre et artiste (Panneau)",
            description = "Affiche le morceau en cours sous la pochette ou en tête du panneau.",
            checked = settings.showTrackInfo,
        ) { value -> store.update { it.copy(showTrackInfo = value) } }
        ToggleRow(
            title = "Afficher le crédit",
            description = "Source des paroles sous les lignes (le crédit Unison, YouLyPlus et lrc.red reste toujours affiché).",
            checked = settings.showCredit,
        ) { value -> store.update { it.copy(showCredit = value) } }
        ToggleRow(
            title = "Notes pendant les silences",
            description = "Affiche trois points animés quand aucune ligne n'est chantée assez longtemps.",
            checked = settings.showInstrumental,
        ) { value -> store.update { it.copy(showInstrumental = value) } }
        if (settings.showInstrumental) {
            SliderRow(
                title = "Silence minimum",
                valueLabel = "${settings.instrumentalGapMs / 1000} s",
                value = settings.instrumentalGapMs.toFloat(),
                range = OverlaySettings.MIN_GAP_MS.toFloat()..OverlaySettings.MAX_GAP_MS.toFloat(),
            ) { value ->
                store.update { it.copy(instrumentalGapMs = (value / 500f).roundToInt() * 500) }
            }
        }
        ToggleRow(
            title = "Masquer en pause",
            description = "L'overlay disparaît quand la lecture est en pause.",
            checked = settings.hideOnPause,
        ) { value -> store.update { it.copy(hideOnPause = value) } }
        ToggleRow(
            title = "Masquer sans paroles",
            description = "L'overlay disparaît quand aucune parole n'est trouvée ou chargée.",
            checked = settings.hideWithoutLyrics,
        ) { value -> store.update { it.copy(hideWithoutLyrics = value) } }
        ToggleRow(
            title = "Mouvement réduit",
            description = "Pas de balayage animé, de halo, de vague, d'oscillation ni de défilement fluide.",
            checked = settings.reduceMotion,
        ) { value -> store.update { it.copy(reduceMotion = value) } }
        SliderRow(
            title = "Limite d'images",
            valueLabel = "${settings.fpsLimit} i/s",
            value = settings.fpsLimit.toFloat(),
            range = OverlaySettings.MIN_FPS.toFloat()..OverlaySettings.MAX_FPS.toFloat(),
        ) { value -> store.update { it.copy(fpsLimit = (value / 5f).roundToInt() * 5) } }
    }
}

@Composable
private fun PositionGrid(selected: OverlayPosition, onSelect: (OverlayPosition) -> Unit) {
    val rows = listOf(
        listOf(OverlayPosition.TOP_LEFT to "Haut gauche", OverlayPosition.TOP_CENTER to "Haut centre", OverlayPosition.TOP_RIGHT to "Haut droite"),
        listOf(OverlayPosition.CENTER_LEFT to "Milieu gauche", OverlayPosition.CENTER to "Centre", OverlayPosition.CENTER_RIGHT to "Milieu droite"),
        listOf(OverlayPosition.BOTTOM_LEFT to "Bas gauche", OverlayPosition.BOTTOM_CENTER to "Bas centre", OverlayPosition.BOTTOM_RIGHT to "Bas droite"),
    )
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        for (row in rows) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
                for ((value, label) in row) {
                    PositionCell(label, value == selected, Modifier.weight(1f)) { onSelect(value) }
                }
            }
        }
        PositionCell(
            label = "Personnalisée (glisser en mode édition)",
            selected = selected == OverlayPosition.CUSTOM,
            modifier = Modifier.fillMaxWidth(),
        ) { onSelect(OverlayPosition.CUSTOM) }
    }
}

@Composable
private fun PositionCell(label: String, selected: Boolean, modifier: Modifier, onClick: () -> Unit) {
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(10.dp))
            .background(if (selected) Cream else InkRaised)
            .clickable(onClick = onClick)
            .padding(horizontal = 4.dp, vertical = 9.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelMedium,
            color = if (selected) Ink else CreamDim,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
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
    SectionCard(title = "Aperçu") {
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val previewWidthDp = maxWidth
            val previewSettings = remember(settings) { settings.copy(editMode = false) }
            val previewHeightDp = OverlayMetrics.previewHeightDp(previewSettings, previewWidthDp.value)
            AndroidView(
                factory = { context ->
                    LyricsView(context).apply {
                        source = {
                            val cycle = (demoDoc.durationMs ?: 20_000L) + 600L
                            val position = (SystemClock.elapsedRealtime() - demoStart) % cycle
                            LyricsView.Snapshot(
                                doc = demoDoc,
                                docVersion = DemoLyrics.VERSION,
                                positionMs = position,
                                playing = true,
                                settings = previewSettings,
                                title = "Démo",
                                artist = "Overlayrics",
                            )
                        }
                    }
                },
                update = { view ->
                    view.source = {
                        val cycle = (demoDoc.durationMs ?: 20_000L) + 600L
                        val position = (SystemClock.elapsedRealtime() - demoStart) % cycle
                        LyricsView.Snapshot(
                            doc = demoDoc,
                            docVersion = DemoLyrics.VERSION,
                            positionMs = position,
                            playing = true,
                            settings = previewSettings,
                            title = "Démo",
                            artist = "Overlayrics",
                        )
                    }
                },
                modifier = Modifier
                    .fillMaxWidth()
                    .height(previewHeightDp.dp)
                    .clip(RoundedCornerShape(16.dp))
                    .background(Ink),
            )
        }
        Text(
            text = "Paroles de démonstration animées avec vos réglages actuels (mêmes animations que sur le bureau).",
            style = MaterialTheme.typography.bodySmall,
            color = CreamDim,
        )
    }
}

@Composable
private fun AboutCard(cacheMessage: String?, onClearCache: () -> Unit) {
    SectionCard(title = "À propos") {
        Text(
            text = "Paroles fournies par Better Lyrics, Unison, LRCLIB, YouLyPlus et lrc.red, avec le crédit de la source. " +
                "Pochettes : lecteur, iTunes ou Cover Art Archive. " +
                "Aucun compte, aucune publicité, aucune télémétrie : le réseau ne sert qu'à chercher les paroles et les pochettes.",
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
            text = "Overlayrics ${BuildConfig.VERSION_NAME} (Android et bureau, même version) · Licence GPL-3.0-or-later",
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

private fun syncLabel(sync: SyncLevel): String = when (sync) {
    SyncLevel.SYLLABLE -> "syllabes"
    SyncLevel.WORD -> "mot à mot"
    SyncLevel.LINE -> "ligne par ligne"
    SyncLevel.PLAIN -> "texte simple"
}

private fun statusSubtitle(running: Boolean, state: LyricsUiState, hasListenerAccess: Boolean): String {
    if (!running) return "Activez l'overlay pour afficher les paroles."
    if (!hasListenerAccess) return "Accès aux notifications manquant : autorisez-le pour détecter la musique."
    return when (state) {
        LyricsUiState.Idle -> "En attente d'un lecteur…"
        LyricsUiState.Loading -> "Recherche des paroles…"
        is LyricsUiState.Ready -> "Paroles : ${state.source} · ${syncLabel(state.sync)}" + if (state.cached) " · cache" else ""
        LyricsUiState.Instrumental -> "Morceau instrumental"
        LyricsUiState.NotFound -> "Aucune parole trouvée"
        is LyricsUiState.Error -> "Erreur : ${state.message}"
    }
}

private fun formatOffset(ms: Int): String = when {
    ms > 0 -> "+$ms ms"
    else -> "$ms ms"
}
