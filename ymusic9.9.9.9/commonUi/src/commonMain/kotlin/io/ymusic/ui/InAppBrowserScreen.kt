package io.ymusic.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.RemoveCircleOutline
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.ymusic.settings.AppSettings
import io.ymusic.settings.flow
import io.ymusic.settings.put
import io.ymusic.ui.resources.Res
import io.ymusic.ui.resources.cd_back
import io.ymusic.ui.resources.cd_close
import io.ymusic.ui.resources.cd_search
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.stringResource

internal const val GOOGLE_HOME_URL = "https://www.google.com"
internal const val BING_HOME_URL = "https://www.bing.com"
internal const val GMAIL_HOME_URL = "https://mail.google.com"

private val AD_BLOCK_GREEN = Color(0xFF22C55E)

private enum class OmniboxEngine(val key: String, val label: String, val badge: String) {
    Google("google", "Google", "G"),
    Bing("bing", "Bing", "B"),
    YouTube("youtube", "YouTube", "YT");

    fun next(): OmniboxEngine = when (this) {
        Google -> Bing
        Bing -> YouTube
        YouTube -> Google
    }

    companion object {
        fun fromKey(key: String): OmniboxEngine = entries.firstOrNull { it.key == key } ?: Google
    }
}

private fun encodeQueryComponent(raw: String): String = buildString {
    for (byte in raw.encodeToByteArray()) {
        val c = byte.toInt() and 0xFF
        val unreserved = (c in 'a'.code..'z'.code) ||
            (c in 'A'.code..'Z'.code) ||
            (c in '0'.code..'9'.code) ||
            c == '-'.code || c == '_'.code || c == '.'.code || c == '~'.code
        when {
            c == ' '.code -> append('+')
            unreserved -> append(c.toChar())
            else -> {
                append('%')
                append(c.toString(16).uppercase().padStart(2, '0'))
            }
        }
    }
}

private fun resolveBrowserInput(raw: String, engine: OmniboxEngine): String {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) {
        return when (engine) {
            OmniboxEngine.Google -> GOOGLE_HOME_URL
            OmniboxEngine.Bing -> BING_HOME_URL
            OmniboxEngine.YouTube -> "https://www.youtube.com"
        }
    }
    if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) return trimmed
    val looksLikeHost = !trimmed.contains(' ') && trimmed.contains('.')
    if (looksLikeHost) return "https://$trimmed"
    val encoded = encodeQueryComponent(trimmed)
    return when (engine) {
        OmniboxEngine.Google -> "https://www.google.com/search?q=$encoded"
        OmniboxEngine.Bing -> "https://www.bing.com/search?q=$encoded"
        OmniboxEngine.YouTube -> "https://www.youtube.com/results?search_query=$encoded"
    }
}

/**
 * In-app browser mirroring desktopRust/crates/ymusic/src/shell.rs:
 * top navigation + omnibox bar (Google / Bing / YouTube switcher, quick links),
 * sub-bar with title, AdBlock toggle pill with blocked counter, open externally, and close.
 */
@Composable
internal fun InAppBrowserScreen(
    graph: AppGraph,
    initialUrl: String,
    state: LoginWebViewState,
    onClose: () -> Unit,
) {
    val browser = graph.loginBrowser
    val uriHandler = LocalUriHandler.current
    val scope = rememberCoroutineScope()
    val savedEngine by remember(graph) { graph.settings.flow(AppSettings.browserOmniboxEngine) }.collectAsStateWithLifecycle()
    val adBlockOn by remember(graph) { graph.settings.flow(AppSettings.browserAdBlock) }.collectAsStateWithLifecycle()
    val engine = OmniboxEngine.fromKey(savedEngine)
    var addressText by remember { mutableStateOf(initialUrl) }
    val currentUrl = state.currentUrl ?: initialUrl

    LaunchedEffect(adBlockOn) { state.adBlockEnabled = adBlockOn }
    LaunchedEffect(state.currentUrl) {
        state.currentUrl?.let { addressText = it }
    }

    if (browser == null) {
        LaunchedEffect(initialUrl) {
            uriHandler.openUri(initialUrl)
            onClose()
        }
        return
    }

    fun submit(raw: String, targetEngine: OmniboxEngine = engine) {
        val url = resolveBrowserInput(raw, targetEngine)
        addressText = url
        state.navigate?.invoke(url)
    }

    Column(Modifier.fillMaxSize().background(DesignColors.Surface)) {
        // Primary browser omnibox bar
        Row(
            Modifier
                .fillMaxWidth()
                .background(DesignColors.SurfaceElevated)
                .padding(horizontal = 6.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            IconButton(
                onClick = { if (state.canGoBack) state.goBack() else onClose() },
                modifier = Modifier.size(34.dp),
            ) {
                Icon(
                    Icons.AutoMirrored.Filled.ArrowBack,
                    contentDescription = stringResource(Res.string.cd_back),
                    tint = DesignColors.InkMuted,
                    modifier = Modifier.size(18.dp),
                )
            }
            IconButton(
                onClick = { submit(if (engine == OmniboxEngine.Bing) BING_HOME_URL else GOOGLE_HOME_URL) },
                modifier = Modifier.size(34.dp),
            ) {
                Icon(
                    Icons.Default.Home,
                    contentDescription = "Home",
                    tint = DesignColors.InkMuted,
                    modifier = Modifier.size(18.dp),
                )
            }
            IconButton(
                onClick = { state.refresh?.invoke() },
                modifier = Modifier.size(34.dp),
            ) {
                Icon(
                    Icons.Default.Refresh,
                    contentDescription = "Reload",
                    tint = DesignColors.InkMuted,
                    modifier = Modifier.size(18.dp),
                )
            }
            // Omnibox pill
            Row(
                Modifier
                    .weight(1f)
                    .height(36.dp)
                    .clip(CircleShape)
                    .background(DesignColors.SettingsCard)
                    .border(1.dp, DesignColors.Outline, CircleShape)
                    .padding(horizontal = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Box(
                    Modifier
                        .clip(CircleShape)
                        .background(DesignColors.Placeholder)
                        .clickable(role = Role.Button) {
                            scope.launch {
                                graph.settings.put(AppSettings.browserOmniboxEngine, engine.next().key)
                            }
                        }
                        .padding(horizontal = 8.dp, vertical = 4.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        engine.badge,
                        style = TextStyle(fontSize = 11.sp, fontWeight = FontWeight.ExtraBold, color = DesignColors.Ink),
                    )
                }
                BasicTextField(
                    value = addressText,
                    onValueChange = { addressText = it },
                    singleLine = true,
                    textStyle = TextStyle(fontSize = 13.sp, color = DesignColors.Ink),
                    cursorBrush = SolidColor(DesignColors.Accent),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Go),
                    keyboardActions = KeyboardActions(onGo = { submit(addressText) }),
                    modifier = Modifier.weight(1f),
                )
                IconButton(
                    onClick = { submit(addressText) },
                    modifier = Modifier.size(28.dp),
                ) {
                    Icon(
                        Icons.Default.Search,
                        contentDescription = stringResource(Res.string.cd_search),
                        tint = DesignColors.InkMuted,
                        modifier = Modifier.size(16.dp),
                    )
                }
            }
        }
        HorizontalDivider(color = DesignColors.Divider)

        // Sub-bar: forward, page title, AdBlock toggle, external browser, close
        Row(
            Modifier
                .fillMaxWidth()
                .height(38.dp)
                .background(DesignColors.SurfaceElevated)
                .padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            if (state.canGoForward) {
                IconButton(
                    onClick = { state.forward?.invoke() },
                    modifier = Modifier.size(28.dp),
                ) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowForward,
                        contentDescription = "Forward",
                        tint = DesignColors.InkMuted,
                        modifier = Modifier.size(16.dp),
                    )
                }
            }
            Text(
                state.title?.takeIf { it.isNotBlank() } ?: currentUrl,
                style = TextStyle(fontSize = 12.sp, fontWeight = FontWeight.Medium, color = DesignColors.InkSecondary),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            // AdBlock toggle pill matching shell.rs
            val adShape = RoundedCornerShape(999.dp)
            Row(
                Modifier
                    .clip(adShape)
                    .background(if (adBlockOn) DesignColors.SettingsCard else Color.Transparent)
                    .border(1.dp, if (adBlockOn) DesignColors.Outline else Color.Transparent, adShape)
                    .clickable(role = Role.Switch) {
                        scope.launch { graph.settings.put(AppSettings.browserAdBlock, !adBlockOn) }
                    }
                    .padding(horizontal = 8.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(
                    if (adBlockOn) Icons.Outlined.CheckCircle else Icons.Outlined.RemoveCircleOutline,
                    contentDescription = null,
                    tint = if (adBlockOn) AD_BLOCK_GREEN else DesignColors.InkSecondary,
                    modifier = Modifier.size(14.dp),
                )
                Text(
                    if (adBlockOn) {
                        if (state.blockedCount > 0) "AdBlock · ${state.blockedCount}" else "AdBlock: On"
                    } else {
                        "AdBlock: Off"
                    },
                    style = TextStyle(
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Medium,
                        color = if (adBlockOn) DesignColors.Ink else DesignColors.InkSecondary,
                    ),
                )
            }
            IconButton(
                onClick = { uriHandler.openUri(currentUrl) },
                modifier = Modifier.size(28.dp),
            ) {
                Icon(
                    Icons.AutoMirrored.Outlined.OpenInNew,
                    contentDescription = "Open in browser",
                    tint = DesignColors.InkMuted,
                    modifier = Modifier.size(16.dp),
                )
            }
            IconButton(
                onClick = onClose,
                modifier = Modifier.size(28.dp),
            ) {
                Icon(
                    Icons.Default.Close,
                    contentDescription = stringResource(Res.string.cd_close),
                    tint = DesignColors.InkMuted,
                    modifier = Modifier.size(18.dp),
                )
            }
        }
        if (state.progress in 0f..0.99f) {
            LinearProgressIndicator(
                progress = { state.progress },
                color = DesignColors.Accent,
                trackColor = DesignColors.Divider,
                modifier = Modifier.fillMaxWidth().height(2.dp),
            )
        } else {
            HorizontalDivider(color = DesignColors.Divider)
        }
        browser(
            initialUrl,
            null,
            state,
            {},
            Modifier.weight(1f).fillMaxWidth(),
        )
    }
}
