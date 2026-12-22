package io.ymusic.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/** Monochrome Bing ribbon mark from desktopRust/crates/ymusic/src/assets.rs. */
internal val BingIcon: ImageVector by lazy {
    ImageVector.Builder(
        name = "Bing",
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).addPath(
        pathData = addPathNodes(
            "M5.71 2.02L9.5 3.35v12.82l5.74-3.32-2.78-1.3-.99-3.09 8.15 2.86v4.14L9.5 21.3l-3.79-2.12V2.02z",
        ),
        fill = SolidColor(Color.Black),
    ).build()
}
