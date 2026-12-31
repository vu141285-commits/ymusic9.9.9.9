package io.ymusic.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import java.awt.Desktop
import java.net.URI

@Composable
internal actual fun rememberTvCastController(): TvCastController = remember {
    object : TvCastController {
        override suspend fun discover(): List<CastDevice> = emptyList()
        override suspend fun cast(device: CastDevice, videoId: String, startSec: Long): Boolean = false
        override fun openCastSettings() {}
        override fun openPairPage() {
            runCatching {
                if (Desktop.isDesktopSupported()) Desktop.getDesktop().browse(URI("https://www.youtube.com/pair"))
            }
        }
    }
}