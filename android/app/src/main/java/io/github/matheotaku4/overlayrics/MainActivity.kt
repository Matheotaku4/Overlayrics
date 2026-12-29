package io.github.matheotaku4.overlayrics

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import io.github.matheotaku4.overlayrics.ui.OverlayricsScreen
import io.github.matheotaku4.overlayrics.ui.OverlayricsTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val app = application as OverlayricsApp
        setContent {
            OverlayricsTheme {
                OverlayricsScreen(app)
            }
        }
    }
}
