//! The Equalizer dialog styled after an audio-console FX rack: a left column of 5 FxSound-style
//! horizontal effect sliders (Clarity, Ambience, Surround Sound, Dynamic Boost, Bass Boost), an
//! interactive 10-band EQ curve with dashed guides and mini rotary knobs underneath, a preset
//! selector in the title bar, and a central Power/Bypass toggle for instant A/B comparison.

use std::cell::Cell;
use std::f32::consts::PI;
use std::rc::Rc;

use gpui_kit::base::actions::Confirm;
use gpui_kit::base::slider::SliderState;
use gpui_kit::component::button::{Button, ButtonRounded};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ym_i18n::{Str, t, tf};
use ym_mse::Tone;

use crate::a11y::{FocusList, SliderStop};
use crate::audio_effects::{AudioEffects, EQ_PRESETS, GAIN_RANGE, VIRTUALIZER_RANGE, preset_name, preset_of};
use crate::elevated_dialog::{button_bar, chrome, press, scroll_body, text_button, title_bar_with};
use crate::graph::AppGraph;
use crate::playback::Playback;
use crate::speed_pitch::trimmed;

const BAND_LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
const GAIN_MAX: f32 = GAIN_RANGE.1;
const FX_MAX: f32 = 10.;
const FX_STEPS_PER_UNIT: f32 = 2.;
const FX_KEY_STEP: f32 = 1.;
const FX_SETTINGS_KEY: &str = "player.eq.fxsound";

const DIALOG_WIDTH: f32 = 780.;
const EFFECTS_PANEL_WIDTH: f32 = 224.;
const PANEL_CORNER: f32 = 12.;

const GRAPH_HEIGHT: f32 = 178.;
const GRAPH_PAD_Y: f32 = 18.;

const HORIZ_HIT_HEIGHT: f32 = 18.;
const HORIZ_PAD_X: f32 = 8.;
const HORIZ_THUMB: f32 = 13.;

const MINI_KNOB_SIZE: f32 = 30.;
const MINI_KNOB_STROKE: f32 = 3.;
const KNOB_START: f32 = 135.;
const KNOB_SWEEP: f32 = 270.;
/// Near the hub the angle is unstable: there an up/right drag raises instead.
const KNOB_HUB_FRACTION: f32 = 0.15;

const POWER_OUTER: f32 = 54.;
const POWER_INNER: f32 = 42.;
const MENU_CURVE: (f32, f32) = (26., 12.);

const STOP_PRESET: usize = 0;
const STOP_CLARITY: usize = 1;
const STOP_AMBIENCE: usize = 2;
const STOP_SURROUND: usize = 3;
const STOP_STEREO_MOTION: usize = 4;
const STOP_DYNAMIC_BOOST: usize = 5;
const STOP_BASS_BOOST: usize = 6;
const STOP_BAND_BASE: usize = 7;
const STOP_POWER: usize = STOP_BAND_BASE + 10;
const STOP_SWAP_LR: usize = STOP_POWER + 1;
const STOP_RESET: usize = STOP_SWAP_LR + 1;
const STOP_OK: usize = STOP_RESET + 1;

/// `+6`, `−4`, `0`: whole dB, with a true minus.
fn db_label(db: f32) -> String {
    let value = db.round() as i32;
    match value.signum() {
        1 => format!("+{value}"),
        -1 => format!("−{}", -value),
        _ => "0".to_owned(),
    }
}

/// A band node's Y center inside the graph canvas, for `db`.
fn graph_y_of(db: f32) -> f32 {
    GRAPH_PAD_Y + (GAIN_MAX - db) / (2. * GAIN_MAX) * (GRAPH_HEIGHT - 2. * GRAPH_PAD_Y)
}

/// The whole dB at `y` inside the graph canvas.
fn graph_db_at(y: f32) -> f32 {
    ((1. - (y - GRAPH_PAD_Y) / (GRAPH_HEIGHT - 2. * GRAPH_PAD_Y)) * 2. * GAIN_MAX - GAIN_MAX)
        .clamp(-GAIN_MAX, GAIN_MAX)
        .round()
}

/// X center of band `index` (`0..10`) inside a box of `width` and `left`.
fn band_x(left: Pixels, width: f32, index: usize) -> Pixels {
    left + px((index as f32 + 0.5) / 10. * width)
}

/// Screen-space angle in degrees; y points down, so clockwise is positive.
fn angle_of(offset: Point<Pixels>) -> f32 {
    f32::from(offset.y).atan2(f32::from(offset.x)) * 180. / PI
}

/// Layered FxSound rack state mapped onto `ym_mse::Tone` so all 5 effects shape live audio and
/// preserve the user's underlying 10-band curve and preset selection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct FxRack {
    base_eq: [f32; 10],
    clarity: f32,
    ambience: f32,
    surround: f32,
    stereo_motion: f32,
    dynamic_boost: f32,
    bass_boost: f32,
    swap_lr: bool,
}

impl FxRack {
    fn band_offset(index: usize, clarity: f32, ambience: f32) -> f32 {
        let clarity_boost = match index {
            5 => 0.10, // 1k presence
            6 => 0.22, // 2k definition
            7 => 0.38, // 4k crispness
            8 => 0.50, // 8k brilliance
            9 => 0.60, // 16k air
            _ => 0.0,
        } * clarity;
        let ambience_boost = match index {
            3 => 0.15, // 250 warm body
            4 => 0.10, // 500 fullness
            8 => 0.18, // 8k room shimmer
            9 => 0.25, // 16k spatial air
            _ => 0.0,
        } * ambience;
        clarity_boost + ambience_boost
    }

    fn to_tone(self) -> Tone {
        let mut eq_db = [0.0; 10];
        for (index, slot) in eq_db.iter_mut().enumerate() {
            *slot = (self.base_eq[index] + Self::band_offset(index, self.clarity, self.ambience))
                .clamp(-GAIN_MAX, GAIN_MAX);
        }
        Tone {
            eq_db,
            bass_db: (self.bass_boost * 1.2).clamp(-GAIN_MAX, GAIN_MAX),
            virtualizer: (1.0 + self.surround * 0.1 + self.ambience * 0.03)
                .clamp(VIRTUALIZER_RANGE.0, VIRTUALIZER_RANGE.1),
            preamp_db: (self.dynamic_boost * 1.2).clamp(-GAIN_MAX, GAIN_MAX),
            swap_lr: self.swap_lr,
            stereo_motion: (self.stereo_motion / FX_MAX).clamp(0.0, 1.0),
        }
    }

    fn from_tone(tone: &Tone) -> Self {
        Self {
            base_eq: tone.eq_db,
            clarity: 0.0,
            ambience: 0.0,
            surround: ((tone.virtualizer - 1.0) / 0.1).clamp(0.0, FX_MAX),
            stereo_motion: (tone.stereo_motion * FX_MAX).clamp(0.0, FX_MAX),
            dynamic_boost: (tone.preamp_db / 1.2).clamp(0.0, FX_MAX),
            bass_boost: (tone.bass_db / 1.2).clamp(0.0, FX_MAX),
            swap_lr: tone.swap_lr,
        }
    }

    fn matches_tone(&self, tone: &Tone) -> bool {
        let expected = self.to_tone();
        expected.eq_db.iter().zip(&tone.eq_db).all(|(a, b)| (a - b).abs() < 0.25)
            && (expected.bass_db - tone.bass_db).abs() < 0.25
            && (expected.preamp_db - tone.preamp_db).abs() < 0.25
            && (expected.virtualizer - tone.virtualizer).abs() < 0.05
            && expected.swap_lr == tone.swap_lr
            && (expected.stereo_motion - tone.stereo_motion).abs() < 0.05
    }

    fn load(cx: &App, live_tone: &Tone) -> Self {
        let raw = cx.global::<AppGraph>().settings.get_raw(FX_SETTINGS_KEY).ok().flatten().unwrap_or_default();
        let nums: Vec<f32> = raw.split(',').filter_map(|v| v.trim().parse::<f32>().ok()).collect();
        if nums.len() == 15 {
            let mut base_eq = [0.0; 10];
            for (dst, val) in base_eq.iter_mut().zip(&nums[0..10]) {
                *dst = val.clamp(-GAIN_MAX, GAIN_MAX);
            }
            let clamp_fx = |v: f32| v.clamp(0.0, FX_MAX);
            let parsed = Self {
                base_eq,
                clarity: clamp_fx(nums[10]),
                ambience: clamp_fx(nums[11]),
                surround: clamp_fx(nums[12]),
                stereo_motion: (live_tone.stereo_motion * FX_MAX).clamp(0.0, FX_MAX),
                dynamic_boost: clamp_fx(nums[13]),
                bass_boost: clamp_fx(nums[14]),
                swap_lr: live_tone.swap_lr,
            };
            if parsed.matches_tone(live_tone) {
                return parsed;
            }
        }
        Self::from_tone(live_tone)
    }

    fn save(&self, cx: &App) {
        let mut parts: Vec<String> = self.base_eq.iter().map(|v| format!("{v:.2}")).collect();
        parts.extend([
            format!("{:.2}", self.clarity),
            format!("{:.2}", self.ambience),
            format!("{:.2}", self.surround),
            format!("{:.2}", self.dynamic_boost),
            format!("{:.2}", self.bass_boost),
        ]);
        let graph = cx.global::<AppGraph>();
        let settings = graph.settings.clone();
        settings.stage_raw(FX_SETTINGS_KEY, parts.join(","));
        let _ = graph.tokio.spawn_blocking(move || {
            let _ = settings.commit(FX_SETTINGS_KEY);
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Clarity,
    Ambience,
    Surround,
    StereoMotion,
    DynamicBoost,
    BassBoost,
    Band(usize),
}

impl Control {
    fn model(self) -> usize {
        match self {
            Control::Clarity => 0,
            Control::Ambience => 1,
            Control::Surround => 2,
            Control::StereoMotion => 3,
            Control::DynamicBoost => 4,
            Control::BassBoost => 5,
            Control::Band(index) => 6 + index,
        }
    }

    fn horiz_slot(self) -> Option<usize> {
        match self {
            Control::Clarity => Some(0),
            Control::Ambience => Some(1),
            Control::Surround => Some(2),
            Control::StereoMotion => Some(3),
            Control::DynamicBoost => Some(4),
            Control::BassBoost => Some(5),
            Control::Band(_) => None,
        }
    }

    fn of(self, fx: &FxRack, tone: &Tone) -> f32 {
        match self {
            Control::Clarity => fx.clarity,
            Control::Ambience => fx.ambience,
            Control::Surround => fx.surround,
            Control::StereoMotion => fx.stereo_motion,
            Control::DynamicBoost => fx.dynamic_boost,
            Control::BassBoost => fx.bass_boost,
            Control::Band(index) => tone.eq_db[index],
        }
    }

    fn set(self, fx: &mut FxRack, value: f32) {
        match self {
            Control::Clarity => fx.clarity = value.clamp(0., FX_MAX),
            Control::Ambience => fx.ambience = value.clamp(0., FX_MAX),
            Control::Surround => fx.surround = value.clamp(0., FX_MAX),
            Control::StereoMotion => fx.stereo_motion = value.clamp(0., FX_MAX),
            Control::DynamicBoost => fx.dynamic_boost = value.clamp(0., FX_MAX),
            Control::BassBoost => fx.bass_boost = value.clamp(0., FX_MAX),
            Control::Band(index) => {
                let offset = FxRack::band_offset(index, fx.clarity, fx.ambience);
                fx.base_eq[index] = (value - offset).clamp(-GAIN_MAX, GAIN_MAX);
            }
        }
    }

    /// Where a control's value sits on its normalized sweep, 0..=1.
    fn fraction(self, value: f32) -> f32 {
        match self {
            Control::Band(_) => (value + GAIN_MAX) / (2. * GAIN_MAX),
            _ => (value / FX_MAX).clamp(0., 1.),
        }
    }

    fn at_fraction(self, fraction: f32) -> f32 {
        let fraction = fraction.clamp(0., 1.);
        match self {
            Control::Band(_) => (fraction * 2. * GAIN_MAX - GAIN_MAX).round(),
            _ => ((fraction * FX_MAX * FX_STEPS_PER_UNIT).round() / FX_STEPS_PER_UNIT).clamp(0., FX_MAX),
        }
    }

    /// One arrow press: 1 dB on EQ bands, or 1 unit on the 0..10 FX sliders.
    fn stepped(self, value: f32, delta: f32) -> f32 {
        match self {
            Control::Band(_) => (value + delta).round().clamp(-GAIN_MAX, GAIN_MAX),
            _ => (value + delta * FX_KEY_STEP).clamp(0., FX_MAX),
        }
    }
}

enum Drag {
    /// Horizontal left-panel slider.
    Horizontal(Control),
    /// Vertical drag on a band column inside the EQ curve graph.
    GraphBand(usize),
    /// Rotary mini-knob under a band column.
    Knob { index: usize, fraction: f32, angle: f32, last: Point<Pixels> },
}

/// Recessed console palette tailored for the FxSound-style dark & light equalizer surfaces.
struct Inks {
    panel_bg: Hsla,
    panel_border: Hsla,
    track: Hsla,
    grid_line: Hsla,
    zero_line: Hsla,
    thumb_core: Hsla,
    muted: Hsla,
    power_ring: Hsla,
}

impl Inks {
    fn of(cx: &App) -> Self {
        let hex = |dark: u32, light: u32| -> Hsla { rgb(if cx.theme().mode.is_dark() { dark } else { light }).into() };
        Self {
            panel_bg: hex(0x111114, 0xf2f2f5),
            panel_border: hex(0x2a2a31, 0xd8d8df),
            track: hex(0x26262e, 0xd4d4dc),
            grid_line: hex(0x2e2e37, 0xdcdce4),
            zero_line: hex(0x464652, 0xb8b8c6),
            thumb_core: hex(0x18181d, 0xffffff),
            muted: hex(0x9a9aa6, 0x5c5c66),
            power_ring: hex(0x0b0b0d, 0xe4e4eb),
        }
    }
}

pub struct EqualizerDialog {
    playback: Entity<Playback>,
    /// What screen readers and arrow keys read per control.
    models: Vec<Entity<SliderState>>,
    fx: FxRack,
    drag: Option<Drag>,
    /// Stores the active FX rack while bypassed by the Power button so A/B toggling restores it.
    bypassed_fx: Option<FxRack>,
    /// Last painted bounds for interactive canvases.
    graph_area: Rc<Cell<Bounds<Pixels>>>,
    horiz_areas: [Rc<Cell<Bounds<Pixels>>>; 6],
    band_knobs: [Rc<Cell<Bounds<Pixels>>>; 10],
    focus: FocusList,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EqualizerDialog {
    pub fn open(playback: Entity<Playback>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(playback, window, cx));
        window.open_dialog(cx, move |dialog, window, _| {
            chrome(dialog, DIALOG_WIDTH, window).child(view.clone())
        });
    }

    fn new(playback: Entity<Playback>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let live_tone = playback.read(cx).effects.tone;
        let fx = FxRack::load(cx, &live_tone);
        let display_tone = fx.to_tone();
        let model = |control: Control, cx: &mut Context<Self>| {
            let (min, max, step) = match control {
                Control::Band(_) => (-GAIN_MAX, GAIN_MAX, 1.),
                _ => (0., FX_MAX, 1. / FX_STEPS_PER_UNIT),
            };
            cx.new(|_| SliderState::new().min(min).max(max).step(step).default_value(control.of(&fx, &display_tone)))
        };
        let models = Self::controls().into_iter().map(|control| model(control, cx)).collect();
        let subscriptions = vec![cx.observe_in(&playback, window, |view, _, window, cx| view.sync(window, cx))];
        let scroll = ScrollHandle::new();
        Self {
            playback,
            models,
            fx,
            drag: None,
            bypassed_fx: None,
            graph_area: Rc::default(),
            horiz_areas: Default::default(),
            band_knobs: Default::default(),
            focus: FocusList::modal(Some(scroll.clone()), cx),
            scroll,
            _subscriptions: subscriptions,
        }
    }

    fn controls() -> Vec<Control> {
        let effects = [
            Control::Clarity,
            Control::Ambience,
            Control::Surround,
            Control::StereoMotion,
            Control::DynamicBoost,
            Control::BassBoost,
        ];
        effects.into_iter().chain((0..10).map(Control::Band)).collect()
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let live_tone = self.playback.read(cx).effects.tone;
        if self.bypassed_fx.is_none() && !self.fx.matches_tone(&live_tone) {
            self.fx = FxRack::from_tone(&live_tone);
        }
        let active_fx = self.bypassed_fx.unwrap_or(self.fx);
        let active_tone = active_fx.to_tone();
        for control in Self::controls() {
            let state = &self.models[control.model()];
            let target = control.of(&active_fx, &active_tone);
            if (state.read(cx).value().end() - target).abs() > 0.01 {
                state.update(cx, |slider, cx| slider.set_value(target, window, cx));
            }
        }
        cx.notify();
    }

    fn apply_fx(&mut self, fx: FxRack, cx: &mut Context<Self>) {
        self.bypassed_fx = None;
        self.fx = fx;
        fx.save(cx);
        let effects = AudioEffects { tone: fx.to_tone(), ..self.playback.read(cx).effects };
        self.playback.update(cx, |playback, cx| playback.set_effects(effects, cx));
    }

    fn set(&mut self, control: Control, value: f32, cx: &mut Context<Self>) {
        let mut fx = self.bypassed_fx.unwrap_or(self.fx);
        control.set(&mut fx, value);
        self.apply_fx(fx, cx);
    }

    fn step(&mut self, control: Control, delta: f32, cx: &mut Context<Self>) {
        let fx = self.bypassed_fx.unwrap_or(self.fx);
        let tone = fx.to_tone();
        let value = control.of(&fx, &tone);
        self.set(control, control.stepped(value, delta), cx);
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.apply_fx(FxRack::default(), cx);
    }

    fn toggle_swap_lr(&mut self, cx: &mut Context<Self>) {
        let mut fx = self.bypassed_fx.unwrap_or(self.fx);
        fx.swap_lr = !fx.swap_lr;
        self.apply_fx(fx, cx);
    }

    fn toggle_power(&mut self, cx: &mut Context<Self>) {
        if let Some(saved) = self.bypassed_fx.take() {
            self.fx = saved;
            let effects = AudioEffects { tone: saved.to_tone(), ..self.playback.read(cx).effects };
            self.playback.update(cx, |playback, cx| playback.set_effects(effects, cx));
        } else {
            self.bypassed_fx = Some(self.fx);
            let effects = AudioEffects { tone: Tone::default(), ..self.playback.read(cx).effects };
            self.playback.update(cx, |playback, cx| playback.set_effects(effects, cx));
        }
        cx.notify();
    }

    fn horiz_value_at(&self, control: Control, x: Pixels) -> f32 {
        let Some(slot) = control.horiz_slot() else {
            return 0.;
        };
        let bounds = self.horiz_areas[slot].get();
        let usable = (f32::from(bounds.size.width) - 2. * HORIZ_PAD_X).max(1.);
        let fraction = ((f32::from(x - bounds.left()) - HORIZ_PAD_X) / usable).clamp(0., 1.);
        control.at_fraction(fraction)
    }

    fn press_horiz(&mut self, control: Control, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag = Some(Drag::Horizontal(control));
        let value = self.horiz_value_at(control, position.x);
        self.set(control, value, cx);
        cx.notify();
    }

    fn press_graph_band(&mut self, index: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag = Some(Drag::GraphBand(index));
        let db = graph_db_at(f32::from(position.y - self.graph_area.get().top()));
        self.set(Control::Band(index), db, cx);
        cx.notify();
    }

    fn press_knob(&mut self, index: usize, position: Point<Pixels>, cx: &mut Context<Self>) {
        let bounds = self.band_knobs[index].get();
        let hub = bounds.center();
        let control = Control::Band(index);
        let fx = self.bypassed_fx.unwrap_or(self.fx);
        let tone = fx.to_tone();
        let fraction = control.fraction(control.of(&fx, &tone));
        self.drag = Some(Drag::Knob { index, fraction, angle: angle_of(position - hub), last: position });
        cx.notify();
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            cx.notify();
            return;
        }
        let position = event.position;
        match self.drag {
            Some(Drag::Horizontal(control)) => {
                let value = self.horiz_value_at(control, position.x);
                self.set(control, value, cx);
            }
            Some(Drag::GraphBand(index)) => {
                let db = graph_db_at(f32::from(position.y - self.graph_area.get().top()));
                self.set(Control::Band(index), db, cx);
            }
            Some(Drag::Knob { index, fraction, angle, last }) => {
                let bounds = self.band_knobs[index].get();
                let from_hub = position - bounds.center();
                let size = f32::from(bounds.size.width).max(1.);
                let turned = angle_of(from_hub);
                let distance = f32::from(from_hub.x).hypot(f32::from(from_hub.y));
                let step = if distance < size * KNOB_HUB_FRACTION {
                    let moved = position - last;
                    f32::from(moved.x - moved.y) / (f32::from(bounds.size.height).max(1.) * 1.5)
                } else {
                    ((turned - angle + 540.) % 360. - 180.) / KNOB_SWEEP
                };
                let fraction = (fraction + step).clamp(0., 1.);
                self.drag = Some(Drag::Knob { index, fraction, angle: turned, last: position });
                let control = Control::Band(index);
                self.set(control, control.at_fraction(fraction), cx);
            }
            None => {}
        }
    }

    /// While a drag is on, follows the pointer anywhere in the window until the button comes up.
    fn drag_listener(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moves = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        moves.update(cx, |view, cx| view.drag_to(event, cx)).ok();
                    }
                });
                let ups = view.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        ups.update(cx, |view, cx| {
                            view.drag = None;
                            cx.notify();
                        })
                        .ok();
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// The control currently highlighted: dragged, else keyboard-focused.
    fn lit(&self, window: &Window, cx: &App) -> Option<Control> {
        match self.drag {
            Some(Drag::Horizontal(control)) => return Some(control),
            Some(Drag::GraphBand(index) | Drag::Knob { index, .. }) => return Some(Control::Band(index)),
            None => {}
        }
        if !window.last_input_was_keyboard() {
            return None;
        }
        Self::controls().into_iter().find(|control| self.focus.handle(Self::stop(*control), cx).is_focused(window))
    }

    fn stop(control: Control) -> usize {
        match control {
            Control::Clarity => STOP_CLARITY,
            Control::Ambience => STOP_AMBIENCE,
            Control::Surround => STOP_SURROUND,
            Control::StereoMotion => STOP_STEREO_MOTION,
            Control::DynamicBoost => STOP_DYNAMIC_BOOST,
            Control::BassBoost => STOP_BASS_BOOST,
            Control::Band(index) => STOP_BAND_BASE + index,
        }
    }

    fn preset_menu(&self, fx: &FxRack, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let inks = Inks::of(cx);
        let current = preset_of(&fx.base_eq);
        let name = preset_name(&fx.base_eq);
        let view = cx.entity().downgrade();
        let (accent, ink, secondary) = (theme.primary, theme.foreground, theme.muted_foreground);
        let button = Button::new("eq-preset")
            .outline()
            .small()
            .rounded(ButtonRounded::Size(px(8.)))
            .h_auto()
            .px(px(12.))
            .py(px(6.))
            .bg(inks.panel_bg)
            .border_color(inks.panel_border)
            .text_size(px(13.))
            .font_semibold()
            .text_color(ink)
            .label(name)
            .dropdown_caret(true)
            .accessibility_label(format!("{}, {name}", t(Str::SoundEq)))
            .track_focus(&self.focus.handle(STOP_PRESET, cx))
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu.restyle(|style| style.check_visible = Some(false));
                for (index, (label, bands)) in EQ_PRESETS.into_iter().enumerate() {
                    let selected = current == Some(index);
                    let view = view.clone();
                    let row = move |_: &mut Window, _: &mut App| {
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(mini_curve(bands, if selected { accent } else { secondary }))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                                    .text_color(if selected { accent } else { ink })
                                    .child(t(label)),
                            )
                    };
                    menu = menu.item(PopupMenuItem::element(row).checked(selected).on_click(move |_, _, cx| {
                        view.update(cx, |view, cx| {
                            let mut fx = view.bypassed_fx.unwrap_or(view.fx);
                            fx.base_eq = bands;
                            view.apply_fx(fx, cx);
                        })
                        .ok();
                    }));
                }
                menu
            });
        self.focus.wrap(STOP_PRESET, button, cx)
    }

    fn slider_stop(
        &self,
        control: Control,
        label: String,
        value: String,
        vertical: bool,
        element: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let view = cx.entity().downgrade();
        let stop = SliderStop {
            value_text: Some(value.into()),
            vertical,
            on_step: Some(Rc::new(move |delta, _, cx| {
                view.update(cx, |view, cx| view.step(control, delta, cx)).ok();
            })),
            ..SliderStop::new(("eq-control", control.model()), label)
        };
        self.focus.slider(Self::stop(control), &self.models[control.model()], stop, element, cx)
    }

    /// Left FxSound-style effects rack: Clarity, Ambience, Surround Sound, Dynamic Boost, Bass Boost.
    fn effects_panel(&self, fx: &FxRack, active: bool, lit: Option<Control>, cx: &mut Context<Self>) -> Div {
        let inks = Inks::of(cx);
        v_flex()
            .w(px(EFFECTS_PANEL_WIDTH))
            .flex_shrink_0()
            .rounded(px(PANEL_CORNER))
            .bg(inks.panel_bg)
            .border_1()
            .border_color(inks.panel_border)
            .px(px(16.))
            .py(px(14.))
            .gap(px(10.))
            .justify_between()
            .child(self.horizontal_slider(Control::Clarity, fx.clarity, active, lit == Some(Control::Clarity), cx))
            .child(self.horizontal_slider(Control::Ambience, fx.ambience, active, lit == Some(Control::Ambience), cx))
            .child(self.horizontal_slider(Control::Surround, fx.surround, active, lit == Some(Control::Surround), cx))
            .child(self.horizontal_slider(
                Control::StereoMotion,
                fx.stereo_motion,
                active,
                lit == Some(Control::StereoMotion),
                cx,
            ))
            .child(self.horizontal_slider(
                Control::DynamicBoost,
                fx.dynamic_boost,
                active,
                lit == Some(Control::DynamicBoost),
                cx,
            ))
            .child(self.horizontal_slider(
                Control::BassBoost,
                fx.bass_boost,
                active,
                lit == Some(Control::BassBoost),
                cx,
            ))
    }

    fn horizontal_slider(
        &self,
        control: Control,
        value: f32,
        active: bool,
        held: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let inks = Inks::of(cx);
        let accent = if active { theme.primary } else { inks.muted };
        let title = match control {
            Control::Clarity => "Clarity",
            Control::Ambience => "Ambience",
            Control::Surround => "Surround Sound",
            Control::StereoMotion => "Stereo Motion",
            Control::DynamicBoost => "Dynamic Boost",
            Control::BassBoost => "Bass Boost",
            Control::Band(_) => unreachable!(),
        };
        let value_text = trimmed(value);
        let is_zero = value < 0.05;
        let fraction = control.fraction(value);
        let slot = control.horiz_slot().unwrap_or(0);
        let bounds_cell = self.horiz_areas[slot].clone();
        let colors = HorizSliderColors {
            accent,
            track: inks.track,
            core: inks.thumb_core,
            held,
        };
        let track = div()
            .relative()
            .w_full()
            .h(px(HORIZ_HIT_HEIGHT))
            .cursor_pointer()
            .child(
                canvas(
                    |_, _, _| {},
                    move |area, _, window, _| {
                        bounds_cell.set(area);
                        paint_horizontal_slider(area, fraction, &colors, window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, _, cx| view.press_horiz(control, event.position, cx)),
            );

        v_flex()
            .w_full()
            .gap(px(2.))
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_medium()
                            .text_color(if held { theme.foreground } else { theme.muted_foreground })
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_semibold()
                            .text_color(if !active || is_zero { inks.muted } else { accent })
                            .child(value_text.clone()),
                    ),
            )
            .child(self.slider_stop(control, title.to_owned(), value_text, false, track, cx).rounded(px(6.)))
    }

    /// Right FxSound-style EQ console: smooth interactive curve graph + 10 aligned mini rotary knobs.
    fn eq_console(&self, tone: &Tone, active: bool, lit: Option<Control>, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let inks = Inks::of(cx);
        let accent = if active { theme.primary } else { inks.muted };
        let bands = tone.eq_db;

        let graph_colors = GraphColors {
            accent,
            grid_line: inks.grid_line,
            zero_line: inks.zero_line,
            node_core: inks.thumb_core,
        };
        let graph_area = self.graph_area.clone();
        let lit_band = match lit {
            Some(Control::Band(index)) => Some(index),
            _ => None,
        };

        let mut hit_columns = h_flex().absolute().inset_0();
        for index in 0..10 {
            hit_columns = hit_columns.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                            view.press_graph_band(index, event.position, cx);
                        }),
                    ),
            );
        }

        let graph = div()
            .relative()
            .w_full()
            .h(px(GRAPH_HEIGHT))
            .child(
                canvas(
                    move |area, _, _| graph_area.set(area),
                    move |area, _, window, _| {
                        paint_eq_graph(area, &bands, lit_band, &graph_colors, window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(hit_columns);

        let mut band_row = h_flex().w_full().pt(px(8.));
        for (index, db) in bands.iter().enumerate() {
            let held = lit == Some(Control::Band(index));
            band_row = band_row.child(self.band_knob_column(index, *db, active, held, cx));
        }

        v_flex()
            .flex_1()
            .min_w_0()
            .rounded(px(PANEL_CORNER))
            .bg(inks.panel_bg)
            .border_1()
            .border_color(inks.panel_border)
            .px(px(10.))
            .py(px(14.))
            .child(graph)
            .child(band_row)
    }

    fn band_knob_column(&self, index: usize, db: f32, active: bool, held: bool, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let inks = Inks::of(cx);
        let accent = if active { theme.primary } else { inks.muted };
        let control = Control::Band(index);
        let fraction = control.fraction(db).clamp(0., 1.);
        let bounds_cell = self.band_knobs[index].clone();
        let colors = MiniKnobColors {
            accent,
            track: inks.track,
            core: inks.thumb_core,
            held,
        };
        let dial = div()
            .relative()
            .size(px(MINI_KNOB_SIZE))
            .cursor_pointer()
            .child(
                canvas(
                    |_, _, _| {},
                    move |area, _, window, _| {
                        bounds_cell.set(area);
                        paint_mini_knob(area, fraction, &colors, window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, _, cx| view.press_knob(index, event.position, cx)),
            );

        let label = t(Str::SoundEq).to_owned();
        let value = tf(Str::SoundEqBand, &[&BAND_LABELS[index], &(db.round() as i32)]);
        let is_zero = db.round() as i32 == 0;

        v_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(10.))
                    .font_medium()
                    .text_color(if held { accent } else { theme.muted_foreground })
                    .child(BAND_LABELS[index]),
            )
            .child(self.slider_stop(control, label, value, true, dial, cx).rounded_full())
            .child(
                div()
                    .text_size(px(10.))
                    .font_bold()
                    .text_color(if !active || (is_zero && !held) { inks.muted } else { accent })
                    .child(db_label(db)),
            )
    }

    fn power_button(&self, active: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = cx.theme().clone();
        let inks = Inks::of(cx);
        let accent = theme.primary;
        let fill = if active { accent } else { inks.track };
        let glyph = if active { white() } else { inks.muted };
        let glow = active.then(|| accent.opacity(0.24));
        let ring = inks.power_ring;

        let button = div()
            .id("eq-power")
            .role(Role::Button)
            .aria_label(t(Str::SoundEq))
            .size(px(POWER_OUTER))
            .rounded_full()
            .bg(ring)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .size(px(POWER_INNER))
                    .rounded_full()
                    .bg(fill)
                    .when_some(glow, |disc, glow_color| disc.border_2().border_color(glow_color))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |area, _, window, _| paint_power_glyph(area, glyph, window),
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
            .on_action(cx.listener(|view, _: &Confirm, _, cx| view.toggle_power(cx)))
            .on_click(cx.listener(|view, _, _, cx| view.toggle_power(cx)));

        self.focus.item(STOP_POWER, button, cx)
    }
}

impl Render for EqualizerDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let active = self.bypassed_fx.is_none();
        let display_fx = self.bypassed_fx.unwrap_or(self.fx);
        let display_tone = display_fx.to_tone();
        let lit = self.lit(window, cx);

        let body = v_flex()
            .w_full()
            .px(px(16.))
            .py(px(16.))
            .gap(px(14.))
            .child(
                h_flex()
                    .w_full()
                    .gap(px(12.))
                    .items_stretch()
                    .layout_direction(LayoutDirection::Ltr)
                    .child(self.effects_panel(&display_fx, active, lit, cx))
                    .child(self.eq_console(&display_tone, active, lit, cx)),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.))
                            .text_color(theme.muted_foreground)
                            .child(t(Str::SoundEqHint)),
                    )
                    .child(self.power_button(active, cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .justify_end()
                            .child({
                                let swapped = active && display_fx.swap_lr;
                                let inks = Inks::of(cx);
                                let bg = if swapped { theme.primary.opacity(0.18) } else { inks.panel_bg };
                                let border = if swapped { theme.primary } else { inks.panel_border };
                                let fg = if swapped { theme.primary } else { theme.muted_foreground };
                                let btn = div()
                                    .id("eq-swap-lr")
                                    .cursor_pointer()
                                    .px(px(12.))
                                    .py(px(6.))
                                    .rounded(px(8.))
                                    .bg(bg)
                                    .border_1()
                                    .border_color(border)
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(if swapped { "Đang đảo L ↔ R" } else { "Đảo L ↔ R" })
                                    .on_action(cx.listener(|view, _: &Confirm, _, cx| view.toggle_swap_lr(cx)))
                                    .on_click(cx.listener(|view, _, _, cx| view.toggle_swap_lr(cx)));
                                self.focus.item(STOP_SWAP_LR, btn, cx)
                            }),
                    ),
            );

        let reset = text_button("eq-reset", t(Str::SoundReset), false, true, cx);
        let ok = text_button("eq-ok", t(Str::SoundOk), true, true, cx);
        let buttons = h_flex()
            .child(press(&self.focus, STOP_RESET, reset, true, cx.listener(|view, _, _, cx| view.reset(cx)), cx))
            .child(press(&self.focus, STOP_OK, ok, true, |_, window, cx| window.close_dialog(cx), cx));
        let preset = self.preset_menu(&display_fx, cx);

        v_flex()
            .w_full()
            .child(title_bar_with(t(Str::SoundEq), Some(preset), cx))
            .child(scroll_body("equalizer-body", &self.scroll, body, window, cx))
            .child(button_bar(buttons, cx))
            .when(self.drag.is_some(), |dialog| dialog.child(self.drag_listener(cx)))
    }
}

struct HorizSliderColors {
    accent: Hsla,
    track: Hsla,
    core: Hsla,
    held: bool,
}

fn paint_horizontal_slider(area: Bounds<Pixels>, fraction: f32, colors: &HorizSliderColors, window: &mut Window) {
    let width = f32::from(area.size.width);
    let usable = (width - 2. * HORIZ_PAD_X).max(1.);
    let cy = area.center().y;
    let track_h = 4.;
    let left_x = area.left() + px(HORIZ_PAD_X);
    let thumb_x = left_x + px(usable * fraction);

    // Background rail
    window.paint_quad(quad(
        Bounds::new(point(left_x, cy - px(track_h / 2.)), size(px(usable), px(track_h))),
        px(track_h / 2.),
        colors.track,
        px(0.),
        transparent_black(),
        BorderStyle::Solid,
    ));

    // Active filled bar
    let fill_w = (usable * fraction).max(0.);
    if fill_w > 0.5 {
        window.paint_quad(quad(
            Bounds::new(point(left_x, cy - px(track_h / 2.)), size(px(fill_w), px(track_h))),
            px(track_h / 2.),
            colors.accent,
            px(0.),
            transparent_black(),
            BorderStyle::Solid,
        ));
    }

    // Focus/drag halo
    if colors.held {
        let halo = HORIZ_THUMB + 8.;
        window.paint_quad(quad(
            Bounds::centered_at(point(thumb_x, cy), size(px(halo), px(halo))),
            px(halo / 2.),
            colors.accent.opacity(0.24),
            px(0.),
            transparent_black(),
            BorderStyle::Solid,
        ));
    }

    // FxSound-style hollow ring thumb
    window.paint_quad(quad(
        Bounds::centered_at(point(thumb_x, cy), size(px(HORIZ_THUMB), px(HORIZ_THUMB))),
        px(HORIZ_THUMB / 2.),
        colors.core,
        px(3.),
        colors.accent,
        BorderStyle::Solid,
    ));
}

struct GraphColors {
    accent: Hsla,
    grid_line: Hsla,
    zero_line: Hsla,
    node_core: Hsla,
}

fn paint_eq_graph(
    area: Bounds<Pixels>,
    bands: &[f32; 10],
    lit_band: Option<usize>,
    colors: &GraphColors,
    window: &mut Window,
) {
    let width = f32::from(area.size.width);
    let top = area.top();
    let bottom = area.bottom();

    // Horizontal reference lines (+12 dB, 0 dB, -12 dB)
    for (db, color) in [(GAIN_MAX, colors.grid_line.opacity(0.55)), (0., colors.zero_line), (-GAIN_MAX, colors.grid_line.opacity(0.55))] {
        let y = top + px(graph_y_of(db));
        window.paint_quad(fill(
            Bounds::new(point(area.left() + px(4.), y), size(px((width - 8.).max(0.)), px(1.))),
            color,
        ));
    }

    // Vertical dashed guides at each of the 10 bands
    let points: Vec<Point<Pixels>> = bands
        .iter()
        .enumerate()
        .map(|(index, db)| point(band_x(area.left(), width, index), top + px(graph_y_of(*db))))
        .collect();

    for pt in &points {
        let mut guide = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(4.)]);
        guide.move_to(point(pt.x, top + px(4.)));
        guide.line_to(point(pt.x, bottom - px(4.)));
        if let Ok(path) = guide.build() {
            window.paint_path(path, colors.grid_line);
        }
    }

    // Shaded translucent area fill beneath the Catmull-Rom curve down to the bottom edge
    let mut area_fill = PathBuilder::fill();
    area_fill.move_to(point(points[0].x, bottom - px(4.)));
    area_fill.line_to(points[0]);
    for index in 0..points.len() - 1 {
        let before = points[index.saturating_sub(1)];
        let (from, to) = (points[index], points[index + 1]);
        let after = points[(index + 2).min(points.len() - 1)];
        let control_a = point(from.x + (to.x - before.x) / 6., from.y + (to.y - before.y) / 6.);
        let control_b = point(to.x - (after.x - from.x) / 6., to.y - (after.y - from.y) / 6.);
        area_fill.cubic_bezier_to(to, control_a, control_b);
    }
    area_fill.line_to(point(points[points.len() - 1].x, bottom - px(4.)));
    area_fill.close();
    if let Ok(path) = area_fill.build() {
        window.paint_path(path, colors.accent.opacity(0.14));
    }

    // Smooth curve stroke + subtle glow underneath
    let build_curve = |stroke_width: f32| {
        let mut path = PathBuilder::stroke(px(stroke_width));
        path.move_to(points[0]);
        for index in 0..points.len() - 1 {
            let before = points[index.saturating_sub(1)];
            let (from, to) = (points[index], points[index + 1]);
            let after = points[(index + 2).min(points.len() - 1)];
            let control_a = point(from.x + (to.x - before.x) / 6., from.y + (to.y - before.y) / 6.);
            let control_b = point(to.x - (after.x - from.x) / 6., to.y - (after.y - from.y) / 6.);
            path.cubic_bezier_to(to, control_a, control_b);
        }
        path.build()
    };
    if let Ok(glow) = build_curve(6.) {
        window.paint_path(glow, colors.accent.opacity(0.20));
    }
    if let Ok(curve) = build_curve(2.25) {
        window.paint_path(curve, colors.accent);
    }

    // Circular FxSound-style nodes on each band
    for (index, pt) in points.iter().enumerate() {
        let held = lit_band == Some(index);
        if held {
            window.paint_quad(quad(
                Bounds::centered_at(*pt, size(px(20.), px(20.))),
                px(10.),
                colors.accent.opacity(0.25),
                px(0.),
                transparent_black(),
                BorderStyle::Solid,
            ));
        }
        window.paint_quad(quad(
            Bounds::centered_at(*pt, size(px(11.), px(11.))),
            px(5.5),
            colors.node_core,
            px(2.5),
            colors.accent,
            BorderStyle::Solid,
        ));
    }
}

struct MiniKnobColors {
    accent: Hsla,
    track: Hsla,
    core: Hsla,
    held: bool,
}

fn paint_mini_knob(area: Bounds<Pixels>, fraction: f32, colors: &MiniKnobColors, window: &mut Window) {
    let diameter = f32::from(area.size.width.min(area.size.height));
    let center = area.center();
    let radius = diameter / 2. - MINI_KNOB_STROKE / 2. - 2.;

    if let Some(track) = arc_band(center, radius, MINI_KNOB_STROKE, KNOB_START, KNOB_SWEEP) {
        window.paint_path(track, colors.track);
    }
    let sweep = KNOB_SWEEP * fraction;
    if sweep > 0. {
        if colors.held {
            if let Some(glow) = arc_band(center, radius, MINI_KNOB_STROKE * 2.2, KNOB_START, sweep) {
                window.paint_path(glow, colors.accent.opacity(0.3));
            }
        }
        if let Some(value) = arc_band(center, radius, MINI_KNOB_STROKE, KNOB_START, sweep) {
            window.paint_path(value, colors.accent);
        }
    }

    let inner = (radius - MINI_KNOB_STROKE - 2.).max(4.);
    window.paint_quad(quad(
        Bounds::centered_at(center, size(px(2. * inner), px(2. * inner))),
        px(inner),
        colors.core,
        px(1.),
        colors.track,
        BorderStyle::Solid,
    ));

    // Tip indicator dot on the arc (like FxSound's bottom rotary dials)
    let angle = (KNOB_START + sweep).to_radians();
    let dot = point(center.x + px(angle.cos() * radius), center.y + px(angle.sin() * radius));
    window.paint_quad(quad(
        Bounds::centered_at(dot, size(px(5.), px(5.))),
        px(2.5),
        colors.accent,
        px(1.),
        colors.core,
        BorderStyle::Solid,
    ));
}

/// Vector Power glyph (280° open ring + top vertical stem) so no external icon asset is needed.
fn paint_power_glyph(area: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let center = area.center();
    let radius = f32::from(area.size.width.min(area.size.height)) * 0.24;
    // Top gap centered at -90° (270°): start at -55° (305°), sweep 290° around the bottom.
    if let Some(ring) = arc_band(center, radius, 2.2, 305., 290.) {
        window.paint_path(ring, color);
    }
    let stem_h = radius * 0.95;
    window.paint_quad(quad(
        Bounds::new(point(center.x - px(1.1), center.y - px(radius + 2.2)), size(px(2.2), px(stem_h))),
        px(1.1),
        color,
        px(0.),
        transparent_black(),
        BorderStyle::Solid,
    ));
}

/// An arc `width` wide around `center`, from `start` clockwise through `sweep` degrees, with round
/// ends: filled as one outline so a translucent arc does not darken where its caps overlap.
fn arc_band(center: Point<Pixels>, radius: f32, width: f32, start: f32, sweep: f32) -> Option<Path<Pixels>> {
    let (outer, inner, cap) = (radius + width / 2., radius - width / 2., width / 2.);
    let at = |distance: f32, degrees: f32| {
        let angle = degrees.to_radians();
        point(center.x + px(angle.cos() * distance), center.y + px(angle.sin() * distance))
    };
    let radii = |radius: f32| point(px(radius), px(radius));
    let (end, large) = (start + sweep, sweep > 180.);
    let mut path = PathBuilder::fill();
    path.move_to(at(outer, start));
    path.arc_to(radii(outer), px(0.), large, true, at(outer, end));
    path.arc_to(radii(cap), px(0.), false, true, at(inner, end));
    path.arc_to(radii(inner), px(0.), large, false, at(inner, start));
    path.arc_to(radii(cap), px(0.), false, true, at(outer, start));
    path.close();
    path.build().ok()
}

/// A preset's curve for its menu row: a Catmull-Rom spline through the ten bands.
fn mini_curve(bands: [f32; 10], color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |area, _, window, _| {
            let (width, height) = (f32::from(area.size.width), f32::from(area.size.height));
            let points: Vec<Point<Pixels>> = bands
                .iter()
                .enumerate()
                .map(|(index, db)| {
                    let x = width * index as f32 / (bands.len() - 1) as f32;
                    let y = height / 2. - db / GAIN_MAX * height / 2.;
                    point(area.left() + px(x), area.top() + px(y))
                })
                .collect();
            let mut path = PathBuilder::stroke(px(1.5));
            path.move_to(points[0]);
            for index in 0..points.len() - 1 {
                let before = points[index.saturating_sub(1)];
                let (from, to) = (points[index], points[index + 1]);
                let after = points[(index + 2).min(points.len() - 1)];
                let control_a = point(from.x + (to.x - before.x) / 6., from.y + (to.y - before.y) / 6.);
                let control_b = point(to.x - (after.x - from.x) / 6., to.y - (after.y - from.y) / 6.);
                path.cubic_bezier_to(to, control_a, control_b);
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .w(px(MENU_CURVE.0))
    .h(px(MENU_CURVE.1))
    .flex_shrink_0()
}
