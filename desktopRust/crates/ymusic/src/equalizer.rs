//! The DSP Equalizer dialog aligned with the 6-channel FFmpeg real-time & export rack:
//! Clarity (6kHz), Ambience (Echo), Surround Sound (Extrastereo), Stereo Motion (Pulsator),
//! Dynamic Boost (Compressor), and Bass Boost (Sub-Bass 80Hz), synced with browser & downloads.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::slider::SliderState;
use gpui_kit::component::button::{Button, ButtonRounded};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{ActiveTheme, Icon, Sizable, StyledExt, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ym_download::DspSettings;
use ym_i18n::{Str, t};
use ym_mse::Tone;

use crate::a11y::{FocusList, SliderStop};
use crate::assets::MaterialIcon;
use crate::audio_effects::{AudioEffects, GAIN_RANGE, VIRTUALIZER_RANGE};
use crate::downloads::{load_browser_dsp, save_browser_dsp};
use crate::elevated_dialog::{button_bar, chrome, press, scroll_body, text_button, title_bar};
use crate::graph::AppGraph;
use crate::playback::Playback;

const DIALOG_WIDTH: f32 = 840.;
const SLIDER_MAX: f32 = 100.;
const SLIDER_STEP: f32 = 5.;
const HORIZ_HIT_HEIGHT: f32 = 22.;
const HORIZ_PAD_X: f32 = 8.;
const HORIZ_THUMB: f32 = 14.;

const STOP_PRESET_BASE: usize = 0;
const STOP_CHANNEL_BASE: usize = 5;
const STOP_RESET: usize = 11;
const STOP_OK: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DspChannel {
    Clarity,
    Ambience,
    Surround,
    Stereo,
    Dynamic,
    Bass,
}

impl DspChannel {
    const ALL: [Self; 6] = [
        Self::Clarity,
        Self::Ambience,
        Self::Surround,
        Self::Stereo,
        Self::Dynamic,
        Self::Bass,
    ];

    fn index(self) -> usize {
        match self {
            Self::Clarity => 0,
            Self::Ambience => 1,
            Self::Surround => 2,
            Self::Stereo => 3,
            Self::Dynamic => 4,
            Self::Bass => 5,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Clarity => "Clarity — Độ trong / Treble (6kHz):",
            Self::Ambience => "Ambience — Độ vang không gian (Echo):",
            Self::Surround => "Surround Sound — Âm thanh vòm 3D (Extrastereo):",
            Self::Stereo => "Stereo Motion — Chạy trái-phải 3D (Pulsator):",
            Self::Dynamic => "Dynamic Boost — Nén / Tăng độ động (Compressor):",
            Self::Bass => "Bass Boost — Tăng dải trầm Sub-Bass (80Hz):",
        }
    }

    fn get(self, dsp: DspSettings) -> u8 {
        match self {
            Self::Clarity => dsp.clarity,
            Self::Ambience => dsp.ambience,
            Self::Surround => dsp.surround,
            Self::Stereo => dsp.stereo,
            Self::Dynamic => dsp.dynamic,
            Self::Bass => dsp.bass,
        }
    }

    fn set(self, dsp: &mut DspSettings, value: u8) {
        let clamped = value.min(100);
        match self {
            Self::Clarity => dsp.clarity = clamped,
            Self::Ambience => dsp.ambience = clamped,
            Self::Surround => dsp.surround = clamped,
            Self::Stereo => dsp.stereo = clamped,
            Self::Dynamic => dsp.dynamic = clamped,
            Self::Bass => dsp.bass = clamped,
        }
    }
}

#[derive(Clone, Copy)]
struct DspPreset {
    name: &'static str,
    icon: MaterialIcon,
    values: DspSettings,
}

impl DspPreset {
    fn matches(&self, dsp: DspSettings) -> bool {
        self.values.clarity == dsp.clarity
            && self.values.ambience == dsp.ambience
            && self.values.surround == dsp.surround
            && self.values.stereo == dsp.stereo
            && self.values.dynamic == dsp.dynamic
            && self.values.bass == dsp.bass
    }
}

const DSP_PRESETS: [DspPreset; 5] = [
    DspPreset {
        name: "Test Loa Sự Kiện (Mặc định)",
        icon: MaterialIcon::VolumeUpOutlined,
        values: DspSettings {
            enabled: true,
            clarity: 100,
            ambience: 0,
            surround: 10,
            stereo: 100,
            dynamic: 100,
            bass: 0,
        },
    },
    DspPreset {
        name: "Siêu Trầm Bass Boost",
        icon: MaterialIcon::GraphicEqOutlined,
        values: DspSettings {
            enabled: true,
            clarity: 65,
            ambience: 10,
            surround: 25,
            stereo: 35,
            dynamic: 90,
            bass: 100,
        },
    },
    DspPreset {
        name: "Bolero / Vocal Trong Trẻo",
        icon: MaterialIcon::RecordVoiceOverOutlined,
        values: DspSettings {
            enabled: true,
            clarity: 85,
            ambience: 35,
            surround: 20,
            stereo: 15,
            dynamic: 75,
            bass: 25,
        },
    },
    DspPreset {
        name: "Sân Khấu Vòm 3D Rộng",
        icon: MaterialIcon::HeadphonesOutlined,
        values: DspSettings {
            enabled: true,
            clarity: 80,
            ambience: 55,
            surround: 100,
            stereo: 80,
            dynamic: 85,
            bass: 40,
        },
    },
    DspPreset {
        name: "Mặc định phẳng (Flat 0%)",
        icon: MaterialIcon::RefreshOutlined,
        values: DspSettings {
            enabled: true,
            clarity: 0,
            ambience: 0,
            surround: 0,
            stereo: 0,
            dynamic: 0,
            bass: 0,
        },
    },
];

pub(crate) fn dsp_to_tone(dsp: DspSettings) -> Tone {
    if !dsp.enabled {
        return Tone::default();
    }
    let clarity = f32::from(dsp.clarity) / 100.0;
    let ambience = f32::from(dsp.ambience) / 100.0;
    let surround = f32::from(dsp.surround) / 100.0;
    let stereo = f32::from(dsp.stereo) / 100.0;
    let dynamic = f32::from(dsp.dynamic) / 100.0;
    let bass = f32::from(dsp.bass) / 100.0;

    let eq_db = [
        (bass * 4.5).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        (bass * 3.5).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        (bass * 1.5).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        (ambience * 1.5).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        (ambience * 1.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        (clarity * 1.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        (clarity * 2.5).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        (clarity * 5.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        (clarity * 7.5 + ambience * 1.5).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        (clarity * 5.0 + ambience * 2.5).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
    ];

    Tone {
        eq_db,
        bass_db: (bass * 11.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        virtualizer: (1.0 + surround * 0.70 + ambience * 0.25 + stereo * 0.05)
            .clamp(VIRTUALIZER_RANGE.0, VIRTUALIZER_RANGE.1),
        preamp_db: (dynamic * 5.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1),
        stereo_motion: stereo.clamp(0.0, 1.0),
    }
}

struct Inks {
    row_bg: Hsla,
    row_border: Hsla,
    track: Hsla,
    thumb_core: Hsla,
    muted: Hsla,
}

impl Inks {
    fn of(cx: &App) -> Self {
        let pick = |dark: u32, light: u32| -> Hsla {
            rgb(if cx.theme().mode.is_dark() { dark } else { light }).into()
        };
        Self {
            row_bg: pick(0x16161b, 0xf2f2f6),
            row_border: pick(0x2b2b34, 0xd8d8df),
            track: pick(0x282831, 0xd4d4dc),
            thumb_core: pick(0x18181d, 0xffffff),
            muted: pick(0x8f8f9b, 0x5c5c66),
        }
    }
}

pub struct EqualizerDialog {
    playback: Entity<Playback>,
    dsp: DspSettings,
    models: Vec<Entity<SliderState>>,
    dragging: Option<DspChannel>,
    horiz_areas: [Rc<Cell<Bounds<Pixels>>>; 6],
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
        let dsp = load_browser_dsp(cx.global::<AppGraph>().settings.as_ref());
        let models = DspChannel::ALL
            .into_iter()
            .map(|channel| {
                let initial = f32::from(channel.get(dsp));
                cx.new(|_| SliderState::new().min(0.).max(SLIDER_MAX).step(1.).default_value(initial))
            })
            .collect();
        let subscriptions = vec![cx.observe_in(&playback, window, |view, _, window, cx| view.sync(window, cx))];
        let scroll = ScrollHandle::new();
        Self {
            playback,
            dsp,
            models,
            dragging: None,
            horiz_areas: Default::default(),
            focus: FocusList::modal(Some(scroll.clone()), cx),
            scroll,
            _subscriptions: subscriptions,
        }
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for channel in DspChannel::ALL {
            let state = &self.models[channel.index()];
            let target = f32::from(channel.get(self.dsp));
            if (state.read(cx).value().end() - target).abs() > 0.5 {
                state.update(cx, |slider, cx| slider.set_value(target, window, cx));
            }
        }
        cx.notify();
    }

    fn apply_dsp(&mut self, next: DspSettings, cx: &mut Context<Self>) {
        let clamped = next.clamped();
        self.dsp = clamped;
        let graph = cx.global::<AppGraph>();
        let (settings, log) = (graph.settings.clone(), graph.log.fork("dsp"));
        graph.tokio.spawn_blocking(move || save_browser_dsp(settings.as_ref(), clamped, &log));
        let effects = AudioEffects { tone: dsp_to_tone(clamped), ..self.playback.read(cx).effects };
        self.playback.update(cx, |playback, cx| playback.set_effects(effects, cx));
        cx.notify();
    }

    fn set_channel(&mut self, channel: DspChannel, value: u8, cx: &mut Context<Self>) {
        let mut next = self.dsp;
        channel.set(&mut next, value);
        self.apply_dsp(next, cx);
    }

    fn step_channel(&mut self, channel: DspChannel, delta: f32, cx: &mut Context<Self>) {
        let current = f32::from(channel.get(self.dsp));
        let stepped = (current + delta * SLIDER_STEP).round().clamp(0., SLIDER_MAX) as u8;
        self.set_channel(channel, stepped, cx);
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.apply_dsp(DspSettings::default(), cx);
    }

    fn value_at(&self, channel: DspChannel, pos_x: Pixels) -> u8 {
        let bounds = self.horiz_areas[channel.index()].get();
        let usable = (f32::from(bounds.size.width) - 2. * HORIZ_PAD_X).max(1.);
        let fraction = ((f32::from(pos_x - bounds.left()) - HORIZ_PAD_X) / usable).clamp(0., 1.);
        (fraction * SLIDER_MAX).round().clamp(0., SLIDER_MAX) as u8
    }

    fn press_slider(&mut self, channel: DspChannel, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.dragging = Some(channel);
        let value = self.value_at(channel, position.x);
        self.set_channel(channel, value, cx);
    }

    fn drag_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.dragging = None;
            cx.notify();
            return;
        }
        if let Some(channel) = self.dragging {
            let value = self.value_at(channel, event.position.x);
            self.set_channel(channel, value, cx);
        }
    }

    fn drag_listener(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moves = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        moves.update(cx, |dialog, cx| dialog.drag_to(event, cx)).ok();
                    }
                });
                let ups = view.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        ups.update(cx, |dialog, cx| {
                            dialog.dragging = None;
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

    fn lit_channel(&self, window: &Window, cx: &App) -> Option<DspChannel> {
        if let Some(channel) = self.dragging {
            return Some(channel);
        }
        if !window.last_input_was_keyboard() {
            return None;
        }
        DspChannel::ALL
            .into_iter()
            .find(|channel| self.focus.handle(STOP_CHANNEL_BASE + channel.index(), cx).is_focused(window))
    }

    fn presets_row(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let inks = Inks::of(cx);
        let mut row = h_flex().w_full().flex_wrap().items_center().gap(px(8.)).child(
            div()
                .text_size(px(12.))
                .font_medium()
                .text_color(theme.muted_foreground)
                .mr(px(4.))
                .child("Cấu hình mẫu (Presets):"),
        );

        for (index, preset) in DSP_PRESETS.iter().enumerate() {
            let selected = preset.matches(self.dsp);
            let values = preset.values;
            let button = Button::new(("dsp-preset", index))
                .outline()
                .small()
                .rounded(ButtonRounded::Size(px(6.)))
                .bg(if selected { theme.primary.opacity(0.16) } else { inks.row_bg })
                .border_color(if selected { theme.primary } else { inks.row_border })
                .text_color(if selected { theme.foreground } else { theme.muted_foreground })
                .icon(Icon::new(preset.icon))
                .label(preset.name)
                .toggled(selected)
                .on_click(cx.listener(move |dialog, _, _, cx| {
                    dialog.apply_dsp(DspSettings { enabled: dialog.dsp.enabled, ..values }, cx);
                }));
            row = row.child(self.focus.button(STOP_PRESET_BASE + index, button, cx));
        }
        row
    }

    fn channel_row(&self, channel: DspChannel, lit: bool, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let inks = Inks::of(cx);
        let enabled = self.dsp.enabled;
        let value = channel.get(self.dsp);
        let fraction = (f32::from(value) / SLIDER_MAX).clamp(0., 1.);
        let accent = if enabled { theme.primary } else { inks.muted };
        let value_text = format!("{value}%");
        let bounds_cell = self.horiz_areas[channel.index()].clone();
        let colors = SliderColors {
            accent,
            track: inks.track,
            core: inks.thumb_core,
            held: lit,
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
                cx.listener(move |dialog, event: &MouseDownEvent, _, cx| {
                    dialog.press_slider(channel, event.position, cx);
                }),
            );

        let view = cx.entity().downgrade();
        let stop = SliderStop {
            value_text: Some(value_text.clone().into()),
            vertical: false,
            on_step: Some(Rc::new(move |delta, _, cx| {
                view.update(cx, |dialog, cx| dialog.step_channel(channel, delta, cx)).ok();
            })),
            ..SliderStop::new(("dsp-channel", channel.index()), channel.label())
        };
        let slider = self
            .focus
            .slider(STOP_CHANNEL_BASE + channel.index(), &self.models[channel.index()], stop, track, cx)
            .flex_1()
            .min_w(px(140.))
            .rounded(px(6.));

        h_flex()
            .w_full()
            .items_center()
            .gap(px(14.))
            .px(px(14.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(inks.row_bg)
            .border_1()
            .border_color(if lit { accent.opacity(0.6) } else { inks.row_border })
            .layout_direction(LayoutDirection::Ltr)
            .child(
                div()
                    .w(px(335.))
                    .flex_shrink_0()
                    .text_size(px(13.))
                    .font_semibold()
                    .text_color(if enabled { theme.foreground } else { theme.muted_foreground })
                    .child(channel.label()),
            )
            .child(slider)
            .child(
                div()
                    .w(px(46.))
                    .flex_shrink_0()
                    .text_right()
                    .text_size(px(13.))
                    .font_bold()
                    .text_color(if enabled && value > 0 { accent } else { inks.muted })
                    .child(value_text),
            )
    }
}

impl Render for EqualizerDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let lit = self.lit_channel(window, cx);
        let enabled = self.dsp.enabled;

        let header = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                h_flex()
                    .items_center()
                    .gap(px(10.))
                    .min_w_0()
                    .child(Icon::new(MaterialIcon::GraphicEqOutlined).size(px(20.)).text_color(theme.primary))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_bold()
                            .text_color(theme.primary)
                            .child("BỘ TỰ CHỈNH HIỆU ỨNG ÂM THANH DSP (FFMPEG REAL-TIME & EXPORT)"),
                    ),
            )
            .child(
                Checkbox::new("dsp-enabled")
                    .checked(enabled)
                    .label("Kích hoạt bộ lọc DSP")
                    .on_click(cx.listener(|dialog, checked: &bool, _, cx| {
                        dialog.apply_dsp(DspSettings { enabled: *checked, ..dialog.dsp }, cx);
                    })),
            );

        let mut sliders = v_flex().w_full().gap(px(8.));
        for channel in DspChannel::ALL {
            sliders = sliders.child(self.channel_row(channel, lit == Some(channel), cx));
        }

        let body = v_flex()
            .w_full()
            .px(px(18.))
            .py(px(16.))
            .gap(px(12.))
            .child(header)
            .child(self.presets_row(cx))
            .child(sliders)
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.muted_foreground)
                    .child("Mẹo: Cấu hình DSP được đồng bộ giữa trình phát trực tiếp và tính năng tải về kèm DSP 6 kênh."),
            );

        let reset = text_button("eq-reset", t(Str::SoundReset), false, true, cx);
        let ok = text_button("eq-ok", t(Str::SoundOk), true, true, cx);
        let buttons = h_flex()
            .child(press(&self.focus, STOP_RESET, reset, true, cx.listener(|dialog, _, _, cx| dialog.reset(cx)), cx))
            .child(press(&self.focus, STOP_OK, ok, true, |_, window, cx| window.close_dialog(cx), cx));

        v_flex()
            .w_full()
            .child(title_bar(t(Str::SoundEq), cx))
            .child(scroll_body("equalizer-body", &self.scroll, body, window, cx))
            .child(button_bar(buttons, cx))
            .when(self.dragging.is_some(), |dialog| dialog.child(self.drag_listener(cx)))
    }
}

struct SliderColors {
    accent: Hsla,
    track: Hsla,
    core: Hsla,
    held: bool,
}

fn paint_horizontal_slider(area: Bounds<Pixels>, fraction: f32, colors: &SliderColors, window: &mut Window) {
    let width = f32::from(area.size.width);
    let usable = (width - 2. * HORIZ_PAD_X).max(1.);
    let center_y = area.center().y;
    let track_height = 6.;
    let left_x = area.left() + px(HORIZ_PAD_X);
    let thumb_x = left_x + px(usable * fraction);

    window.paint_quad(quad(
        Bounds::new(point(left_x, center_y - px(track_height / 2.)), size(px(usable), px(track_height))),
        px(track_height / 2.),
        colors.track,
        px(0.),
        transparent_black(),
        BorderStyle::Solid,
    ));

    let fill_width = (usable * fraction).max(0.);
    if fill_width > 0.5 {
        window.paint_quad(quad(
            Bounds::new(point(left_x, center_y - px(track_height / 2.)), size(px(fill_width), px(track_height))),
            px(track_height / 2.),
            colors.accent,
            px(0.),
            transparent_black(),
            BorderStyle::Solid,
        ));
    }

    if colors.held {
        let halo = HORIZ_THUMB + 8.;
        window.paint_quad(quad(
            Bounds::centered_at(point(thumb_x, center_y), size(px(halo), px(halo))),
            px(halo / 2.),
            colors.accent.opacity(0.24),
            px(0.),
            transparent_black(),
            BorderStyle::Solid,
        ));
    }

    window.paint_quad(quad(
        Bounds::centered_at(point(thumb_x, center_y), size(px(HORIZ_THUMB), px(HORIZ_THUMB))),
        px(HORIZ_THUMB / 2.),
        colors.core,
        px(3.),
        colors.accent,
        BorderStyle::Solid,
    ));
}
