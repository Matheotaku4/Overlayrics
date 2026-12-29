package io.github.matheotaku4.overlayrics

import android.app.Application
import io.github.matheotaku4.overlayrics.data.SettingsStore
import io.github.matheotaku4.overlayrics.lyrics.LyricsRepository
import io.github.matheotaku4.overlayrics.util.UrlConnectionHttpFetcher
import java.io.File

/** Objets partagés de l'application (un seul processus). */
class OverlayricsApp : Application() {
    lateinit var settings: SettingsStore
        private set
    lateinit var repository: LyricsRepository
        private set
    lateinit var http: UrlConnectionHttpFetcher
        private set
    lateinit var userAgent: String
        private set

    override fun onCreate() {
        super.onCreate()
        settings = SettingsStore(this)
        userAgent = "Overlayrics/${BuildConfig.VERSION_NAME} (Android; $PROJECT_URL)"
        http = UrlConnectionHttpFetcher(userAgent)
        repository = LyricsRepository(
            cacheDir = File(cacheDir, "lyrics"),
            http = http,
            appVersion = BuildConfig.VERSION_NAME,
        )
    }

    companion object {
        const val PROJECT_URL = "https://github.com/Matheotaku4/Overlayrics"
    }
}
