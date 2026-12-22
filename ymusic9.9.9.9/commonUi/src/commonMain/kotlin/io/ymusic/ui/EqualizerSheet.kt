package io.ymusic.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.ymusic.player.PlaybackConfig
import io.ymusic.settings.AppSettings
import io.ymusic.settings.flow
import io.ymusic.settings.put
import io.ymusic.ui.resources.Res
import io.ymusic.ui.resources.settings_system_audio_fx
import io.ymusic.ui.resources.settings_system_audio_fx_hint
import io.ymusic.ui.resources.sound_eq
import io.ymusic.ui.resources.sound_eq_band
import io.ymusic.ui.resources.sound_eq_hint
import io.ymusic.ui.resources.sound_ok
import io.ymusic.ui.resources.sound_preset_bass
import io.ymusic.ui.resources.sound_preset_classical
import io.ymusic.ui.resources.sound_preset_custom
import io.ymusic.ui.resources.sound_preset_electronic
import io.ymusic.ui.resources.sound_preset_flat
import io.ymusic.ui.resources.sound_preset_jazz
import io.ymusic.ui.resources.sound_preset_pop
import io.ymusic.ui.resources.sound_preset_rock
import io.ymusic.ui.resources.sound_preset_treble
import io.ymusic.ui.resources.sound_preset_voice
import io.ymusic.ui.resources.sound_reset
import kotlinx.coroutines.launch
import org.jetbrains.compose.resources.StringResource
import org.jetbrains.compose.resources.stringResource
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.roundToInt

private val EQ_HZ = listOf("31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k")
private const val EQ_MAX_DB = 12f
private const val FX_MAX = 10f
private const val FX_STEPS_PER_UNIT = 2f
private const val FX_KEY_STEP = 1f / FX_MAX
private const val VIRTUALIZER_MIN = 0.5f
private const val VIRTUALIZER_MAX = 2f

private val DIALOG_MAX_WIDTH = 780.dp
private val WIDE_BREAKPOINT = 620.dp
private val EFFECTS_PANEL_WIDTH = 224.dp
private val PANEL_CORNER = 12.dp
private val GRAPH_HEIGHT = 178.dp
private val GRAPH_PAD_Y = 18.dp
private val HORIZ_HIT_HEIGHT = 22.dp
private val HORIZ_PAD_X = 8.dp
private val HORIZ_THUMB = 13.dp
private val MINI_KNOB_SIZE = 30.dp
private val MINI_KNOB_STROKE = 3.dp
private const val KNOB_START_DEGREES = 135f
private const val KNOB_SWEEP_DEGREES = 270f
private const val KNOB_HUB_FRACTION = 0.15f
private val POWER_OUTER = 54.dp
private val POWER_INNER = 42.dp
private val MENU_CURVE_WIDTH = 26.dp
private val MENU_CURVE_HEIGHT = 12.dp
private const val DISABLED_ALPHA = 0.38f

private data class EqPreset(val label: StringResource, val bands: List<Float>)

private val EQ_PRESETS = listOf(
    EqPreset(Res.string.sound_preset_flat, List(10) { 0f }),
    EqPreset(Res.string.sound_preset_bass, listOf(6f, 5f, 3f, 1f, 0f, 0f, 0f, 0f, 0f, 0f)),
    EqPreset(Res.string.sound_preset_treble, listOf(0f, 0f, 0f, 0f, 0f, 0f, 1f, 3f, 5f, 6f)),
    EqPreset(Res.string.sound_preset_voice, listOf(-4f, -3f, -1f, 1f, 3f, 4f, 3f, 1f, 0f, -1f)),
    EqPreset(Res.string.sound_preset_jazz, listOf(4f, 3f, 1f, 2f, -2f, -2f, 0f, 1f, 3f, 4f)),
    EqPreset(Res.string.sound_preset_rock, listOf(5f, 4f, 3f, 1f, -1f, -1f, 1f, 3f, 4f, 5f)),
    EqPreset(Res.string.sound_preset_pop, listOf(-1f, 2f, 4f, 4f, 1f, -1f, -2f, -2f, 1f, 2f)),
    EqPreset(Res.string.sound_preset_classical, listOf(5f, 4f, 3f, 2f, -1f, -1f, 0f, 2f, 3f, 4f)),
    EqPreset(Res.string.sound_preset_electronic, listOf(4f, 3f, 1f, 0f, -2f, 2f, 1f, 2f, 3f, 4f)),
)

/** Console palette mirroring desktopRust/crates/ymusic/src/equalizer.rs::Inks. */
private class EqInks(isDark: Boolean) {
    val panelBg = if (isDark) Color(0xFF111114) else Color(0xFFF2F2F5)
    val panelBorder = if (isDark) Color(0xFF2A2A31) else Color(0xFFD8D8DF)
    val track = if (isDark) Color(0xFF26262E) else Color(0xFFD4D4DC)
    val gridLine = if (isDark) Color(0xFF2E2E37) else Color(0xFFDCDCE4)
    val zeroLine = if (isDark) Color(0xFF464652) else Color(0xFFB8B8C6)
    val thumbCore = if (isDark) Color(0xFF18181D) else Color(0xFFFFFFFF)
    val muted = if (isDark) Color(0xFF9A9AA6) else Color(0xFF5C5C66)
    val powerRing = if (isDark) Color(0xFF0B0B0D) else Color(0xFFE4E4EB)
}

/** Layered FxSound rack state mapped onto player EQ, bass boost, virtualizer, and preamp. */
private data class FxRack(
    val baseEq: List<Float> = List(10) { 0f },
    val clarity: Float = 0f,
    val ambience: Float = 0f,
    val surround: Float = 0f,
    val stereoMotion: Float = 0f,
    val dynamicBoost: Float = 0f,
    val bassBoost: Float = 0f,
) {
    fun effectiveBands(): List<Float> = List(10) { i ->
        (baseEq.getOrElse(i) { 0f } + bandOffset(i, clarity, ambience)).coerceIn(-EQ_MAX_DB, EQ_MAX_DB)
    }

    fun bassBoostDb(): Float = (bassBoost * 1.2f).coerceIn(-EQ_MAX_DB, EQ_MAX_DB)

    fun virtualizerWidth(): Float = (1f + surround * 0.1f + ambience * 0.03f).coerceIn(VIRTUALIZER_MIN, VIRTUALIZER_MAX)

    fun stereoMotionAmount(): Float = (stereoMotion / FX_MAX).coerceIn(0f, 1f)

    fun preampDb(): Float = (dynamicBoost * 1.2f).coerceIn(-EQ_MAX_DB, EQ_MAX_DB)

    fun withBand(index: Int, displayDb: Float): FxRack {
        val offset = bandOffset(index, clarity, ambience)
        val updated = baseEq.toMutableList()
        while (updated.size < 10) updated.add(0f)
        updated[index] = (displayDb - offset).coerceIn(-EQ_MAX_DB, EQ_MAX_DB)
        return copy(baseEq = updated)
    }

    fun matchesConfig(config: PlaybackConfig): Boolean {
        val expectedBands = effectiveBands()
        val liveBands = List(10) { config.eqBands.getOrElse(it) { 0f } }
        return expectedBands.indices.all { abs(expectedBands[it] - liveBands[it]) < 0.25f } &&
            abs(bassBoostDb() - config.bassBoostDb) < 0.25f &&
            abs(preampDb() - config.preampDb) < 0.25f &&
            abs(virtualizerWidth() - config.virtualizer) < 0.05f &&
            abs(stereoMotionAmount() - config.stereoMotion) < 0.05f
    }

    fun encode(): String {
        val values = buildList(15) {
            repeat(10) { add(baseEq.getOrElse(it) { 0f }) }
            add(clarity)
            add(ambience)
            add(surround)
            add(dynamicBoost)
            add(bassBoost)
        }
        return values.joinToString(",") { formatTwoDecimals(it) }
    }

    companion object {
        fun bandOffset(index: Int, clarity: Float, ambience: Float): Float {
            val clarityBoost = when (index) {
                5 -> 0.10f
                6 -> 0.22f
                7 -> 0.38f
                8 -> 0.50f
                9 -> 0.60f
                else -> 0f
            } * clarity
            val ambienceBoost = when (index) {
                3 -> 0.15f
                4 -> 0.10f
                8 -> 0.18f
                9 -> 0.25f
                else -> 0f
            } * ambience
            return clarityBoost + ambienceBoost
        }

        fun fromConfig(config: PlaybackConfig): FxRack = FxRack(
            baseEq = List(10) { config.eqBands.getOrElse(it) { 0f } },
            clarity = 0f,
            ambience = 0f,
            surround = ((config.virtualizer - 1f) / 0.1f).coerceIn(0f, FX_MAX),
            stereoMotion = (config.stereoMotion * FX_MAX).coerceIn(0f, FX_MAX),
            dynamicBoost = (config.preampDb / 1.2f).coerceIn(0f, FX_MAX),
            bassBoost = (config.bassBoostDb / 1.2f).coerceIn(0f, FX_MAX),
        )

        fun load(raw: String, config: PlaybackConfig): FxRack {
            val nums = raw.split(',').mapNotNull { it.trim().toFloatOrNull() }
            if (nums.size == 15) {
                val parsed = FxRack(
                    baseEq = nums.subList(0, 10).map { it.coerceIn(-EQ_MAX_DB, EQ_MAX_DB) },
                    clarity = nums[10].coerceIn(0f, FX_MAX),
                    ambience = nums[11].coerceIn(0f, FX_MAX),
                    surround = nums[12].coerceIn(0f, FX_MAX),
                    stereoMotion = (config.stereoMotion * FX_MAX).coerceIn(0f, FX_MAX),
                    dynamicBoost = nums[13].coerceIn(0f, FX_MAX),
                    bassBoost = nums[14].coerceIn(0f, FX_MAX),
                )
                if (parsed.matchesConfig(config)) return parsed
            }
            return fromConfig(config)
        }
    }
}

private enum class FxControl(val title: String) {
    Clarity("Clarity"),
    Ambience("Ambience"),
    Surround("Surround Sound"),
    StereoMotion("Stereo Motion"),
    DynamicBoost("Dynamic Boost"),
    BassBoost("Bass Boost"),
}

private fun FxRack.valueOf(control: FxControl): Float = when (control) {
    FxControl.Clarity -> clarity
    FxControl.Ambience -> ambience
    FxControl.Surround -> surround
    FxControl.StereoMotion -> stereoMotion
    FxControl.DynamicBoost -> dynamicBoost
    FxControl.BassBoost -> bassBoost
}

private fun FxRack.withValue(control: FxControl, value: Float): FxRack {
    val clamped = value.coerceIn(0f, FX_MAX)
    return when (control) {
        FxControl.Clarity -> copy(clarity = clamped)
        FxControl.Ambience -> copy(ambience = clamped)
        FxControl.Surround -> copy(surround = clamped)
        FxControl.StereoMotion -> copy(stereoMotion = clamped)
        FxControl.DynamicBoost -> copy(dynamicBoost = clamped)
        FxControl.BassBoost -> copy(bassBoost = clamped)
    }
}

private fun formatTwoDecimals(value: Float): String {
    val scaled = (value * 100f).roundToInt()
    val sign = if (scaled < 0) "-" else ""
    val mag = abs(scaled)
    val whole = mag / 100
    val frac = (mag % 100).toString().padStart(2, '0')
    return "$sign$whole.$frac"
}

private fun snapFx(fraction: Float): Float =
    ((fraction.coerceIn(0f, 1f) * FX_MAX * FX_STEPS_PER_UNIT).roundToInt() / FX_STEPS_PER_UNIT).coerceIn(0f, FX_MAX)

/**
 * Equalizer dialog matching the Windows EXE FxSound-style console: 5 horizontal FX sliders
 * (Clarity, Ambience, Surround Sound, Dynamic Boost, Bass Boost), an interactive 10-band Catmull-Rom
 * EQ curve with dashed guides and mini rotary knobs underneath, a preset selector in the title bar,
 * and a central Power/Bypass toggle for instant A/B comparison.
 */
@Composable
internal fun EqualizerFxSheet(graph: AppGraph, onDismiss: () -> Unit) {
    val player = graph.player
    val config by player.config.collectAsStateWithLifecycle()
    val scope = rememberCoroutineScope()
    val enabled = config.inAppAudioFx
    val isDark = DesignColors.isDark
    val inks = remember(isDark) { EqInks(isDark) }
    val scroll = rememberScrollState()

    var fx by remember {
        val raw = graph.settings.flow(AppSettings.eqFxSound).value
        mutableStateOf(FxRack.load(raw, config))
    }
    var bypassedFx by remember { mutableStateOf<FxRack?>(null) }
    var bypassedSwapLr by remember { mutableStateOf<Boolean?>(null) }

    fun pushToPlayer(target: FxRack, swapLr: Boolean = config.swapLr) {
        player.setEqBands(target.effectiveBands())
        player.setBassBoost(target.bassBoostDb())
        player.setVirtualizer(target.virtualizerWidth())
        player.setPreamp(target.preampDb())
        player.setStereoMotion(target.stereoMotionAmount())
        player.setSwapLr(swapLr)
    }

    fun applyFx(next: FxRack, swapLr: Boolean = bypassedSwapLr ?: config.swapLr) {
        bypassedFx = null
        bypassedSwapLr = null
        fx = next
        pushToPlayer(next, swapLr)
        scope.launch { graph.settings.put(AppSettings.eqFxSound, next.encode()) }
    }

    fun togglePower() {
        val saved = bypassedFx
        if (saved != null) {
            val savedSwap = bypassedSwapLr ?: config.swapLr
            bypassedFx = null
            bypassedSwapLr = null
            fx = saved
            pushToPlayer(saved, savedSwap)
        } else {
            bypassedFx = fx
            bypassedSwapLr = config.swapLr
            player.setEqBands(List(10) { 0f })
            player.setBassBoost(0f)
            player.setVirtualizer(1f)
            player.setPreamp(0f)
            player.setStereoMotion(0f)
            player.setSwapLr(false)
        }
    }

    val powerOn = enabled && bypassedFx == null
    val displayFx = bypassedFx ?: fx
    val displayBands = displayFx.effectiveBands()
    val controlsModifier = if (enabled) Modifier else Modifier.alpha(DISABLED_ALPHA)

    ElevatedBarDialog(
        title = stringResource(Res.string.sound_eq),
        onDismiss = onDismiss,
        maxWidth = DIALOG_MAX_WIDTH,
        canScrollBackward = scroll.canScrollBackward,
        canScrollForward = scroll.canScrollForward,
        titleAction = if (enabled) {
            {
                PresetMenu(displayFx.baseEq) { selectedBands ->
                    applyFx(displayFx.copy(baseEq = selectedBands))
                }
            }
        } else {
            null
        },
        buttons = {
            if (enabled) {
                DialogSecondaryButton(stringResource(Res.string.sound_reset)) {
                    applyFx(FxRack(), swapLr = false)
                }
            }
            TextButton(onClick = onDismiss) {
                Text(stringResource(Res.string.sound_ok), color = DesignColors.Accent)
            }
        },
    ) {
        Column(
            Modifier.verticalScroll(scroll).padding(vertical = DesignSpacing.Space16),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            if (graph.systemAudioEffects) {
                ToggleRow(
                    graph,
                    AppSettings.systemAudioEffects,
                    Res.string.settings_system_audio_fx,
                    Res.string.settings_system_audio_fx_hint,
                )
            }
            BoxWithConstraints(
                controlsModifier.fillMaxWidth().padding(horizontal = DesignSpacing.Space16),
            ) {
                val wide = maxWidth >= WIDE_BREAKPOINT
                CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                    if (wide) {
                        Row(
                            Modifier.fillMaxWidth().height(IntrinsicSize.Min),
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                            verticalAlignment = Alignment.Top,
                        ) {
                            EffectsPanel(
                                fx = displayFx,
                                active = powerOn,
                                enabled = enabled,
                                inks = inks,
                                onChange = { control, value -> applyFx(displayFx.withValue(control, value)) },
                                modifier = Modifier.width(EFFECTS_PANEL_WIDTH).fillMaxHeight(),
                            )
                            EqConsolePanel(
                                bands = displayBands,
                                active = powerOn,
                                enabled = enabled,
                                inks = inks,
                                onBandChange = { index, db -> applyFx(displayFx.withBand(index, db)) },
                                modifier = Modifier.weight(1f),
                            )
                        }
                    } else {
                        Column(
                            Modifier.fillMaxWidth(),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            EffectsPanel(
                                fx = displayFx,
                                active = powerOn,
                                enabled = enabled,
                                inks = inks,
                                onChange = { control, value -> applyFx(displayFx.withValue(control, value)) },
                                modifier = Modifier.fillMaxWidth(),
                            )
                            EqConsolePanel(
                                bands = displayBands,
                                active = powerOn,
                                enabled = enabled,
                                inks = inks,
                                onBandChange = { index, db -> applyFx(displayFx.withBand(index, db)) },
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
            }
            Row(
                controlsModifier.fillMaxWidth().padding(horizontal = DesignSpacing.Space16),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    stringResource(Res.string.sound_eq_hint),
                    style = TextStyle(fontSize = 11.sp, color = DesignColors.InkSecondary),
                    modifier = Modifier.weight(1f),
                )
                PowerToggleButton(
                    active = powerOn,
                    enabled = enabled,
                    inks = inks,
                    label = stringResource(Res.string.sound_eq),
                    onClick = ::togglePower,
                )
                Box(
                    Modifier.weight(1f),
                    contentAlignment = Alignment.CenterEnd,
                ) {
                    val swapped = powerOn && config.swapLr
                    val shape = RoundedCornerShape(8.dp)
                    val bg = if (swapped) DesignColors.Accent.copy(alpha = 0.18f) else inks.panelBg
                    val borderColor = if (swapped) DesignColors.Accent else inks.panelBorder
                    val fg = if (swapped) DesignColors.Accent else DesignColors.InkSecondary
                    Text(
                        if (swapped) "Đang đảo L ↔ R" else "Đảo L ↔ R",
                        style = TextStyle(fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = fg),
                        modifier = Modifier
                            .clip(shape)
                            .background(bg)
                            .border(1.dp, borderColor, shape)
                            .clickable(enabled = enabled, role = Role.Switch) {
                                val nextSwap = !(bypassedSwapLr ?: config.swapLr)
                                applyFx(displayFx, swapLr = nextSwap)
                            }
                            .padding(horizontal = 12.dp, vertical = 6.dp),
                    )
                }
            }
        }
    }
}

/** The current preset's name ("Custom" when the base bands match none); opens the list with mini curves. */
@Composable
private fun PresetMenu(bands: List<Float>, onSelect: (List<Float>) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val match = EQ_PRESETS.firstOrNull { bandsMatch(bands, it.bands) }
    val isDark = DesignColors.isDark
    val menuBg = if (isDark) Color(0xFF111114) else Color(0xFFF2F2F5)
    val menuBorder = if (isDark) Color(0xFF2A2A31) else Color(0xFFD8D8DF)
    val shape = RoundedCornerShape(8.dp)
    Box {
        Row(
            Modifier
                .clip(shape)
                .background(menuBg)
                .border(1.dp, menuBorder, shape)
                .clickable(role = Role.DropdownList) { open = true }
                .padding(horizontal = 12.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                stringResource(match?.label ?: Res.string.sound_preset_custom),
                style = TextStyle(fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = DesignColors.Ink),
            )
            val chevron = DesignColors.InkSecondary
            Canvas(Modifier.size(10.dp)) {
                val path = Path().apply {
                    moveTo(size.width * 0.2f, size.height * 0.35f)
                    lineTo(size.width * 0.5f, size.height * 0.65f)
                    lineTo(size.width * 0.8f, size.height * 0.35f)
                }
                drawPath(path, chevron, style = Stroke(1.6.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
            }
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            EQ_PRESETS.forEach { preset ->
                val selected = preset == match
                DropdownMenuItem(
                    leadingIcon = { MiniCurve(preset.bands, if (selected) DesignColors.Accent else DesignColors.InkSecondary) },
                    text = {
                        Text(
                            stringResource(preset.label),
                            style = TextStyle(
                                fontSize = 14.sp,
                                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                                color = if (selected) DesignColors.Accent else DesignColors.Ink,
                            ),
                        )
                    },
                    onClick = {
                        onSelect(preset.bands)
                        open = false
                    },
                )
            }
        }
    }
}

@Composable
private fun MiniCurve(bands: List<Float>, color: Color) {
    Canvas(Modifier.size(MENU_CURVE_WIDTH, MENU_CURVE_HEIGHT)) {
        val points = bands.indices.map { i ->
            Offset(size.width * i / (bands.size - 1), size.height / 2f - bands[i] / EQ_MAX_DB * size.height / 2f)
        }
        drawPath(smoothPath(points), color, style = Stroke(1.5.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
    }
}

/** Left FxSound-style effects rack: Clarity, Ambience, Surround Sound, Dynamic Boost, Bass Boost. */
@Composable
private fun EffectsPanel(
    fx: FxRack,
    active: Boolean,
    enabled: Boolean,
    inks: EqInks,
    onChange: (FxControl, Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val shape = RoundedCornerShape(PANEL_CORNER)
    Column(
        modifier
            .clip(shape)
            .background(inks.panelBg)
            .border(1.dp, inks.panelBorder, shape)
            .padding(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
    ) {
        FxControl.entries.forEach { control ->
            HorizontalFxSlider(
                title = control.title,
                value = fx.valueOf(control),
                active = active,
                enabled = enabled,
                inks = inks,
                onChange = { onChange(control, it) },
            )
        }
    }
}

@Composable
private fun HorizontalFxSlider(
    title: String,
    value: Float,
    active: Boolean,
    enabled: Boolean,
    inks: EqInks,
    onChange: (Float) -> Unit,
) {
    val accent = if (active) DesignColors.Accent else inks.muted
    val isZero = value < 0.05f
    val valueText = trimFloat(value)
    val fraction = (value / FX_MAX).coerceIn(0f, 1f)
    val latestOnChange by rememberUpdatedState(onChange)
    val isEnabled by rememberUpdatedState(enabled)
    var dragging by remember { mutableStateOf(false) }
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()
    val held = dragging || focused

    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Row(
            Modifier.fillMaxWidth().a11ySilent(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                title,
                style = TextStyle(
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                    color = if (held) DesignColors.Ink else DesignColors.InkSecondary,
                ),
            )
            Text(
                valueText,
                style = TextStyle(
                    fontSize = 11.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = if (!active || isZero) inks.muted else accent,
                ),
            )
        }
        Box(
            Modifier
                .fillMaxWidth()
                .height(HORIZ_HIT_HEIGHT)
                .adjustable(
                    label = title,
                    value = valueText,
                    fraction = fraction,
                    step = FX_KEY_STEP,
                    enabled = enabled,
                    interactionSource = interaction,
                    vertical = false,
                    onSet = { latestOnChange(snapFx(it)) },
                )
                .pointerInput(Unit) {
                    val padPx = HORIZ_PAD_X.toPx()
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        if (!isEnabled) return@awaitEachGesture
                        dragging = true
                        down.consume()
                        fun updateAt(x: Float) {
                            val usable = (size.width - 2f * padPx).coerceAtLeast(1f)
                            val f = ((x - padPx) / usable).coerceIn(0f, 1f)
                            latestOnChange(snapFx(f))
                        }
                        updateAt(down.position.x)
                        drag(down.id) { move ->
                            updateAt(move.position.x)
                            move.consume()
                        }
                        dragging = false
                    }
                },
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val padPx = HORIZ_PAD_X.toPx()
                val usable = (size.width - 2f * padPx).coerceAtLeast(1f)
                val cy = size.height / 2f
                val trackH = 4.dp.toPx()
                val corner = CornerRadius(trackH / 2f)
                val thumbX = padPx + usable * fraction

                // Background track
                drawRoundRect(
                    color = inks.track,
                    topLeft = Offset(padPx, cy - trackH / 2f),
                    size = Size(usable, trackH),
                    cornerRadius = corner,
                )
                // Active filled rail
                val fillW = (usable * fraction).coerceAtLeast(0f)
                if (fillW > 0.5f) {
                    drawRoundRect(
                        color = accent,
                        topLeft = Offset(padPx, cy - trackH / 2f),
                        size = Size(fillW, trackH),
                        cornerRadius = corner,
                    )
                }
                val thumbRadius = HORIZ_THUMB.toPx() / 2f
                if (held) {
                    drawCircle(
                        color = accent.copy(alpha = 0.24f),
                        radius = thumbRadius + 4.dp.toPx(),
                        center = Offset(thumbX, cy),
                    )
                }
                // FxSound-style hollow ring thumb
                val stroke = 3.dp.toPx()
                drawCircle(color = inks.thumbCore, radius = thumbRadius, center = Offset(thumbX, cy))
                drawCircle(
                    color = accent,
                    radius = thumbRadius - stroke / 2f,
                    center = Offset(thumbX, cy),
                    style = Stroke(width = stroke),
                )
            }
        }
    }
}

/** Right FxSound-style EQ console: smooth interactive curve graph + 10 aligned mini rotary knobs. */
@Composable
private fun EqConsolePanel(
    bands: List<Float>,
    active: Boolean,
    enabled: Boolean,
    inks: EqInks,
    onBandChange: (index: Int, db: Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val accent = if (active) DesignColors.Accent else inks.muted
    val shape = RoundedCornerShape(PANEL_CORNER)
    var activeBand by remember { mutableStateOf<Int?>(null) }
    var focusedBand by remember { mutableStateOf<Int?>(null) }
    val litBand = activeBand ?: focusedBand
    val latestOnBandChange by rememberUpdatedState(onBandChange)
    val isEnabled by rememberUpdatedState(enabled)
    val density = LocalDensity.current
    val padYPx = with(density) { GRAPH_PAD_Y.toPx() }

    Column(
        modifier
            .clip(shape)
            .background(inks.panelBg)
            .border(1.dp, inks.panelBorder, shape)
            .padding(horizontal = 10.dp, vertical = 14.dp),
    ) {
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(GRAPH_HEIGHT)
                .pointerInput(bands.size) {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        if (!isEnabled) return@awaitEachGesture
                        val colWidth = size.width / 10f
                        val index = (down.position.x / colWidth).toInt().coerceIn(0, 9)
                        fun dbAt(y: Float): Float {
                            val usable = (size.height - 2f * padYPx).coerceAtLeast(1f)
                            return ((1f - (y - padYPx) / usable) * 2f * EQ_MAX_DB - EQ_MAX_DB)
                                .coerceIn(-EQ_MAX_DB, EQ_MAX_DB)
                                .roundToInt()
                                .toFloat()
                        }
                        activeBand = index
                        down.consume()
                        latestOnBandChange(index, dbAt(down.position.y))
                        drag(down.id) { move ->
                            latestOnBandChange(index, dbAt(move.position.y))
                            move.consume()
                        }
                        activeBand = null
                    }
                },
        ) {
            val usableH = (size.height - 2f * padYPx).coerceAtLeast(1f)
            fun yOf(db: Float) = padYPx + (EQ_MAX_DB - db) / (2f * EQ_MAX_DB) * usableH
            fun xOf(index: Int) = (index + 0.5f) / 10f * size.width

            // Horizontal reference lines (+12 dB, 0 dB, -12 dB)
            val edgePad = 4.dp.toPx()
            listOf(
                EQ_MAX_DB to inks.gridLine.copy(alpha = 0.55f),
                0f to inks.zeroLine,
                -EQ_MAX_DB to inks.gridLine.copy(alpha = 0.55f),
            ).forEach { (db, color) ->
                val y = yOf(db)
                drawLine(color, Offset(edgePad, y), Offset(size.width - edgePad, y), strokeWidth = 1.dp.toPx())
            }

            val points = List(10) { i -> Offset(xOf(i), yOf(bands.getOrElse(i) { 0f })) }
            val dashEffect = PathEffect.dashPathEffect(floatArrayOf(4.dp.toPx(), 4.dp.toPx()), 0f)
            points.forEach { pt ->
                drawLine(
                    color = inks.gridLine,
                    start = Offset(pt.x, edgePad),
                    end = Offset(pt.x, size.height - edgePad),
                    strokeWidth = 1.dp.toPx(),
                    pathEffect = dashEffect,
                )
            }

            // Shaded translucent area fill beneath the Catmull-Rom curve
            val fillPath = smoothPath(points).apply {
                lineTo(points.last().x, size.height - edgePad)
                lineTo(points.first().x, size.height - edgePad)
                close()
            }
            drawPath(fillPath, color = accent.copy(alpha = 0.14f))

            // Smooth curve glow + primary stroke
            val curve = smoothPath(points)
            drawPath(
                curve,
                color = accent.copy(alpha = 0.20f),
                style = Stroke(width = 6.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round),
            )
            drawPath(
                curve,
                color = accent,
                style = Stroke(width = 2.25.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round),
            )

            // Hollow circular nodes on each band
            val nodeRadius = 5.5.dp.toPx()
            val nodeStroke = 2.5.dp.toPx()
            points.forEachIndexed { index, pt ->
                if (litBand == index) {
                    drawCircle(color = accent.copy(alpha = 0.25f), radius = 10.dp.toPx(), center = pt)
                }
                drawCircle(color = inks.thumbCore, radius = nodeRadius, center = pt)
                drawCircle(
                    color = accent,
                    radius = nodeRadius - nodeStroke / 2f,
                    center = pt,
                    style = Stroke(width = nodeStroke),
                )
            }
        }

        Row(Modifier.fillMaxWidth().padding(top = 8.dp)) {
            bands.indices.forEach { index ->
                val db = bands[index]
                val held = litBand == index
                MiniBandKnobColumn(
                    hz = EQ_HZ[index],
                    db = db,
                    active = active,
                    held = held,
                    enabled = enabled,
                    inks = inks,
                    onFocusChange = { isFocused ->
                        if (isFocused) focusedBand = index else if (focusedBand == index) focusedBand = null
                    },
                    onChange = { nextDb -> onBandChange(index, nextDb) },
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

@Composable
private fun MiniBandKnobColumn(
    hz: String,
    db: Float,
    active: Boolean,
    held: Boolean,
    enabled: Boolean,
    inks: EqInks,
    onFocusChange: (Boolean) -> Unit,
    onChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val accent = if (active) DesignColors.Accent else inks.muted
    val fraction = ((db + EQ_MAX_DB) / (2f * EQ_MAX_DB)).coerceIn(0f, 1f)
    val latestFraction by rememberUpdatedState(fraction)
    val latestOnChange by rememberUpdatedState(onChange)
    val latestFocus by rememberUpdatedState(onFocusChange)
    val isEnabled by rememberUpdatedState(enabled)
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()
    LaunchedEffect(focused) { latestFocus(focused) }
    val isZero = db.roundToInt() == 0

    val a11yLabel = stringResource(Res.string.sound_eq)
    val a11yValue = stringResource(Res.string.sound_eq_band, hz, db.roundToInt())

    Column(
        modifier,
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(
            hz,
            style = TextStyle(
                fontSize = 10.sp,
                fontWeight = FontWeight.Medium,
                color = if (held) accent else DesignColors.InkSecondary,
            ),
            textAlign = TextAlign.Center,
            modifier = Modifier.a11ySilent(),
        )
        Box(
            Modifier
                .size(MINI_KNOB_SIZE)
                .adjustable(
                    label = a11yLabel,
                    value = a11yValue,
                    fraction = fraction,
                    step = 1f / (2f * EQ_MAX_DB),
                    enabled = enabled,
                    interactionSource = interaction,
                    vertical = true,
                    onSet = { f -> latestOnChange((f * 2f * EQ_MAX_DB - EQ_MAX_DB).roundToInt().toFloat()) },
                )
                .pointerInput(Unit) {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        if (!isEnabled) return@awaitEachGesture
                        down.consume()
                        var current = latestFraction
                        val hub = Offset(size.width / 2f, size.height / 2f)
                        var lastAngle = angleDegrees(down.position - hub)
                        drag(down.id) { move ->
                            val fromHub = move.position - hub
                            val angle = angleDegrees(fromHub)
                            val step = if (fromHub.getDistance() < size.width * KNOB_HUB_FRACTION) {
                                val delta = move.positionChange()
                                (delta.x - delta.y) / (size.height * 1.5f)
                            } else {
                                ((angle - lastAngle + 540f) % 360f - 180f) / KNOB_SWEEP_DEGREES
                            }
                            lastAngle = angle
                            current = (current + step).coerceIn(0f, 1f)
                            latestOnChange((current * 2f * EQ_MAX_DB - EQ_MAX_DB).roundToInt().toFloat())
                            move.consume()
                        }
                    }
                },
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val stroke = MINI_KNOB_STROKE.toPx()
                val radius = size.minDimension / 2f - stroke / 2f - 2.dp.toPx()
                val topLeft = Offset(center.x - radius, center.y - radius)
                val arcSize = Size(radius * 2f, radius * 2f)
                drawArc(
                    color = inks.track,
                    startAngle = KNOB_START_DEGREES,
                    sweepAngle = KNOB_SWEEP_DEGREES,
                    useCenter = false,
                    topLeft = topLeft,
                    size = arcSize,
                    style = Stroke(width = stroke, cap = StrokeCap.Round),
                )
                val sweep = KNOB_SWEEP_DEGREES * fraction
                if (sweep > 0f) {
                    if (held) {
                        drawArc(
                            color = accent.copy(alpha = 0.3f),
                            startAngle = KNOB_START_DEGREES,
                            sweepAngle = sweep,
                            useCenter = false,
                            topLeft = topLeft,
                            size = arcSize,
                            style = Stroke(width = stroke * 2.2f, cap = StrokeCap.Round),
                        )
                    }
                    drawArc(
                        color = accent,
                        startAngle = KNOB_START_DEGREES,
                        sweepAngle = sweep,
                        useCenter = false,
                        topLeft = topLeft,
                        size = arcSize,
                        style = Stroke(width = stroke, cap = StrokeCap.Round),
                    )
                }
                val inner = (radius - stroke - 2.dp.toPx()).coerceAtLeast(4.dp.toPx())
                drawCircle(color = inks.thumbCore, radius = inner, center = center)
                drawCircle(color = inks.track, radius = inner, center = center, style = Stroke(width = 1.dp.toPx()))

                val rad = (KNOB_START_DEGREES + sweep) * PI.toFloat() / 180f
                val dot = Offset(center.x + kotlin.math.cos(rad) * radius, center.y + kotlin.math.sin(rad) * radius)
                drawCircle(color = accent, radius = 2.5.dp.toPx(), center = dot)
                drawCircle(color = inks.thumbCore, radius = 2.5.dp.toPx(), center = dot, style = Stroke(width = 1.dp.toPx()))
            }
        }
        Text(
            dbLabel(db),
            style = TextStyle(
                fontSize = 10.sp,
                fontWeight = FontWeight.Bold,
                color = if (!active || (isZero && !held)) inks.muted else accent,
            ),
            textAlign = TextAlign.Center,
            modifier = Modifier.a11ySilent(),
        )
    }
}

/** Central circular Power/Bypass button for instant A/B comparison. */
@Composable
private fun PowerToggleButton(
    active: Boolean,
    enabled: Boolean,
    inks: EqInks,
    label: String,
    onClick: () -> Unit,
) {
    val accent = DesignColors.Accent
    val fill = if (active) accent else inks.track
    val glyph = if (active) Color.White else inks.muted
    Box(
        Modifier
            .size(POWER_OUTER)
            .clip(CircleShape)
            .background(inks.powerRing)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .a11yActionLabel(label),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(POWER_INNER)
                .clip(CircleShape)
                .background(fill)
                .then(if (active) Modifier.border(2.dp, accent.copy(alpha = 0.24f), CircleShape) else Modifier),
            contentAlignment = Alignment.Center,
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val radius = size.minDimension * 0.24f
                val stroke = 2.2.dp.toPx()
                val arcTopLeft = Offset(center.x - radius, center.y - radius)
                val arcSize = Size(radius * 2f, radius * 2f)
                drawArc(
                    color = glyph,
                    startAngle = 305f,
                    sweepAngle = 290f,
                    useCenter = false,
                    topLeft = arcTopLeft,
                    size = arcSize,
                    style = Stroke(width = stroke, cap = StrokeCap.Round),
                )
                drawLine(
                    color = glyph,
                    start = Offset(center.x, center.y - radius - 2.dp.toPx()),
                    end = Offset(center.x, center.y - 0.5.dp.toPx()),
                    strokeWidth = stroke,
                    cap = StrokeCap.Round,
                )
            }
        }
    }
}

private fun dbLabel(db: Float): String {
    val value = db.roundToInt()
    return when {
        value > 0 -> "+$value"
        value < 0 -> "−${-value}"
        else -> "0"
    }
}

private fun angleDegrees(v: Offset): Float = atan2(v.y, v.x) * 180f / PI.toFloat()

private fun smoothPath(points: List<Offset>): Path = Path().apply {
    moveTo(points[0].x, points[0].y)
    for (i in 0 until points.lastIndex) {
        val p0 = points[(i - 1).coerceAtLeast(0)]
        val p1 = points[i]
        val p2 = points[i + 1]
        val p3 = points[(i + 2).coerceAtMost(points.lastIndex)]
        cubicTo(
            p1.x + (p2.x - p0.x) / 6f, p1.y + (p2.y - p0.y) / 6f,
            p2.x - (p3.x - p1.x) / 6f, p2.y - (p3.y - p1.y) / 6f,
            p2.x, p2.y,
        )
    }
}

internal fun eqPresetLabel(eqBands: List<Float>): StringResource {
    val bands = List(EQ_HZ.size) { eqBands.getOrElse(it) { 0f } }
    return EQ_PRESETS.firstOrNull { bandsMatch(bands, it.bands) }?.label ?: Res.string.sound_preset_custom
}

private fun bandsMatch(a: List<Float>, b: List<Float>): Boolean =
    a.size == b.size && a.indices.all { abs(a[it] - b[it]) < 0.2f }
