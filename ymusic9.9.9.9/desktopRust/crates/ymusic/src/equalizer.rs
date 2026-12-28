//! Spatial & Channel Control dialog (EQ removed):
//! - Left card: Đảo loa Trái / Phải & Cân bằng kênh (Balance + Kênh T -> ra P / Giữa / Kênh P -> ra T)
//! - Right card: Âm thanh không gian 3D / 8D (radar tương tác, 8D tự xoay / Góc cố định, tốc độ xoay, Reverb 3D)

use std::cell::Cell;
use std::f32::consts::PI;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::{StyledExt, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::elevated_dialog::{button_bar, chrome, scroll_body, text_button, title_bar_with};
use crate::playback::Playback;

const DIALOG_WIDTH: f32 = 820.;
const RADAR_SIZE: f32 = 132.;
const RADAR_ORBIT_R: f32 = 46.;

#[derive(Clone, Copy, Debug)]
struct Lr3dState {
    swap_lr: bool,
    balance: f32, // -100..=100
    route: i32,   // 0 = binh thuong, 1 = T->P, 2 = P->T
    sp_on: bool,
    sp_orbit: bool,
    angle_deg: f32,
    orbit_sec: f32, // 2.0..=20.0
    reverb_pct: f32, // 0..=100
}

impl Default for Lr3dState {
    fn default() -> Self {
        Self {
            swap_lr: false,
            balance: 0.0,
            route: 0,
            sp_on: false,
            sp_orbit: true,
            angle_deg: -132.0,
            orbit_sec: 2.0,
            reverb_pct: 0.0,
        }
    }
}

fn cfg_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(|d| PathBuf::from(d).join("ymusic-lr3d.cfg"))
}

impl Lr3dState {
    fn load() -> Self {
        let mut st = Self::default();
        if let Some(p) = cfg_path() {
            if let Ok(txt) = std::fs::read_to_string(p) {
                let parts: Vec<&str> = txt.trim().split(',').collect();
                if parts.len() >= 8 {
                    st.swap_lr = parts[0] == "1";
                    if let Ok(v) = parts[1].parse::<f32>() { st.balance = v.clamp(-100.0, 100.0); }
                    if let Ok(v) = parts[2].parse::<i32>() { st.route = if v == 1 || v == 2 { v } else { 0 }; }
                    st.sp_on = parts[3] == "1";
                    st.sp_orbit = parts[4] == "1";
                    if let Ok(v) = parts[5].parse::<f32>() { st.angle_deg = v.clamp(-180.0, 180.0); }
                    if let Ok(v) = parts[6].parse::<f32>() { st.orbit_sec = v.clamp(2.0, 20.0); }
                    if let Ok(v) = parts[7].parse::<f32>() { st.reverb_pct = v.clamp(0.0, 100.0); }
                }
            }
        }
        st
    }

    fn save(&self) {
        if let Some(p) = cfg_path() {
            let line = format!(
                "{},{:.1},{},{},{},{:.1},{:.1},{:.0}",
                i32::from(self.swap_lr),
                self.balance,
                self.route,
                i32::from(self.sp_on),
                i32::from(self.sp_orbit),
                self.angle_deg,
                self.orbit_sec,
                self.reverb_pct
            );
            let _ = std::fs::write(p, line);
        }
    }

    fn push_audio(&self) {
        ym_mse::set_lr3d(
            self.swap_lr,
            self.balance / 100.0,
            self.route,
            self.sp_on,
            self.sp_orbit,
            self.angle_deg,
            self.orbit_sec,
            self.reverb_pct / 100.0,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragKind {
    Balance,
    Speed,
    Reverb,
    Radar,
}

fn format_balance(val: f32) -> String {
    let r = val.round() as i32;
    if r == 0 {
        "Giữa (0%)".to_owned()
    } else if r < 0 {
        format!("Trái {}%", r.abs())
    } else {
        format!("Phải {}%", r)
    }
}

fn format_angle(deg: f32) -> String {
    let r = deg.round() as i32;
    if r == 0 {
        "Trước 0°".to_owned()
    } else if r.abs() >= 179 {
        "Sau 180°".to_owned()
    } else if r < 0 {
        format!("Trái {}°", r)
    } else {
        format!("Phải +{}°", r)
    }
}

pub struct EqualizerDialog {
    _playback: Entity<Playback>,
    st: Lr3dState,
    drag: Option<DragKind>,
    bal_bounds: Rc<Cell<Bounds<Pixels>>>,
    speed_bounds: Rc<Cell<Bounds<Pixels>>>,
    rev_bounds: Rc<Cell<Bounds<Pixels>>>,
    radar_bounds: Rc<Cell<Bounds<Pixels>>>,
    scroll: ScrollHandle,
}

impl EqualizerDialog {
    pub fn open(playback: Entity<Playback>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(playback, cx));
        window.open_dialog(cx, move |dialog, window, _| {
            chrome(dialog, DIALOG_WIDTH, window).child(view.clone())
        });
    }

    fn new(playback: Entity<Playback>, _cx: &mut Context<Self>) -> Self {
        let st = Lr3dState::load();
        st.push_audio();
        Self {
            _playback: playback,
            st,
            drag: None,
            bal_bounds: Rc::default(),
            speed_bounds: Rc::default(),
            rev_bounds: Rc::default(),
            radar_bounds: Rc::default(),
            scroll: ScrollHandle::new(),
        }
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        self.st.push_audio();
        self.st.save();
        cx.notify();
    }

    fn update_from_pos(&mut self, kind: DragKind, pos: Point<Pixels>, cx: &mut Context<Self>) {
        match kind {
            DragKind::Balance => {
                let b = self.bal_bounds.get();
                let w = f32::from(b.size.width).max(1.0);
                let f = ((f32::from(pos.x - b.origin.x)) / w).clamp(0.0, 1.0);
                self.st.route = 0;
                self.st.balance = (f * 200.0 - 100.0).round();
            }
            DragKind::Speed => {
                let b = self.speed_bounds.get();
                let w = f32::from(b.size.width).max(1.0);
                let f = ((f32::from(pos.x - b.origin.x)) / w).clamp(0.0, 1.0);
                self.st.orbit_sec = (2.0 + f * 18.0 * 2.0).round() / 2.0;
                self.st.orbit_sec = self.st.orbit_sec.clamp(2.0, 20.0);
            }
            DragKind::Reverb => {
                let b = self.rev_bounds.get();
                let w = f32::from(b.size.width).max(1.0);
                let f = ((f32::from(pos.x - b.origin.x)) / w).clamp(0.0, 1.0);
                self.st.reverb_pct = (f * 100.0).round();
            }
            DragKind::Radar => {
                let b = self.radar_bounds.get();
                let cx0 = f32::from(b.origin.x) + f32::from(b.size.width) * 0.5;
                let cy0 = f32::from(b.origin.y) + f32::from(b.size.height) * 0.5;
                let dx = f32::from(pos.x) - cx0;
                let dy = f32::from(pos.y) - cy0;
                self.st.sp_orbit = false;
                self.st.angle_deg = dx.atan2(-dy).to_degrees();
            }
        }
        self.commit(cx);
    }

    fn slider_row(
        &self,
        id: &'static str,
        label: &'static str,
        value_text: String,
        fraction: f32,
        bounds_cell: Rc<Cell<Bounds<Pixels>>>,
        kind: DragKind,
        cx: &mut Context<Self>,
    ) -> Div {
        let f = fraction.clamp(0.0, 1.0);
        let accent = rgb(0xf42953);
        let track_bg = rgb(0x3a1520);
        let thumb_core = rgb(0x0d0e12);
        let bcell = bounds_cell.clone();

        v_flex()
            .w_full()
            .gap(px(6.))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(div().text_size(px(12.)).text_color(rgb(0xa1a1aa)).child(label))
                    .child(div().text_size(px(12.)).font_semibold().text_color(rgb(0xf4f4f5)).child(value_text)),
            )
            .child(
                div()
                    .id(id)
                    .relative()
                    .w_full()
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, ev: &MouseDownEvent, _, cx| {
                            view.drag = Some(kind);
                            view.update_from_pos(kind, ev.position, cx);
                        }),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                bcell.set(bounds);
                            },
                            move |bounds, _, window, _| {
                                let w = f32::from(bounds.size.width).max(1.0);
                                let h = f32::from(bounds.size.height);
                                let mid_y = f32::from(bounds.origin.y) + h * 0.5;
                                let x0 = f32::from(bounds.origin.x);
                                let tx = x0 + w * f;
                                window.paint_quad(fill(
                                    Bounds::new(point(px(x0), px(mid_y - 2.)), size(px(w), px(4.))),
                                    track_bg,
                                ).corner_radii(px(2.)));
                                window.paint_quad(fill(
                                    Bounds::new(point(px(x0), px(mid_y - 2.)), size(px(w * f), px(4.))),
                                    accent,
                                ).corner_radii(px(2.)));
                                window.paint_quad(fill(
                                    Bounds::new(point(px(tx - 8.), px(mid_y - 8.)), size(px(16.), px(16.))),
                                    accent,
                                ).corner_radii(px(8.)));
                                window.paint_quad(fill(
                                    Bounds::new(point(px(tx - 4.5), px(mid_y - 4.5)), size(px(9.), px(9.))),
                                    thumb_core,
                                ).corner_radii(px(4.5)));
                            },
                        )
                        .size_full(),
                    ),
            )
    }

    fn pill_btn(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        active: bool,
        wine: bool,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (bg, border, fg) = if active {
            (rgb(0xe95569), rgb(0xf16d7e), rgb(0xffffff))
        } else if wine {
            (rgb(0x2a1119), rgb(0x8f253c), rgb(0xff5c77))
        } else {
            (rgb(0x18191f), rgb(0x2f323d), rgb(0xf4f4f5))
        };
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .px(px(10.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_size(px(12.5))
            .font_semibold()
            .text_color(fg)
            .cursor_pointer()
            .hover(|s| s.opacity(0.92))
            .on_click(cx.listener(move |view, _, _, cx| on_click(view, cx)))
            .child(label.into())
    }

    fn radar(&self, angle_deg: f32, active: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let rcell = self.radar_bounds.clone();
        let rad = angle_deg * PI / 180.0;
        let dx = rad.sin() * RADAR_ORBIT_R;
        let dy = -rad.cos() * RADAR_ORBIT_R;

        div()
            .id("lr3d-radar")
            .relative()
            .flex_none()
            .w(px(RADAR_SIZE))
            .h(px(RADAR_SIZE))
            .rounded_full()
            .bg(rgb(0x0b0c10))
            .border_1()
            .border_color(rgb(0x30323c))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, ev: &MouseDownEvent, _, cx| {
                    view.drag = Some(DragKind::Radar);
                    view.update_from_pos(DragKind::Radar, ev.position, cx);
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        rcell.set(bounds);
                    },
                    move |bounds, _, window, _| {
                        let c = bounds.center();
                        let cx0 = f32::from(c.x);
                        let cy0 = f32::from(c.y);

                        // Inner ring
                        window.paint_quad(
                            outline(
                                Bounds::new(point(px(cx0 - 36.), px(cy0 - 36.)), size(px(72.), px(72.))),
                                rgb(0x23252e),
                                BorderStyle::Solid,
                            )
                            .corner_radii(px(36.)),
                        );
                        // Crosshair
                        window.paint_quad(fill(
                            Bounds::new(point(px(cx0 - 0.5), px(cy0 - 52.)), size(px(1.), px(104.))),
                            rgb(0x23252e),
                        ));
                        window.paint_quad(fill(
                            Bounds::new(point(px(cx0 - 52.), px(cy0 - 0.5)), size(px(104.), px(1.))),
                            rgb(0x23252e),
                        ));
                        // Listener center
                        window.paint_quad(fill(
                            Bounds::new(point(px(cx0 - 11.), px(cy0 - 11.)), size(px(22.), px(22.))),
                            rgb(0x6b7280),
                        ).corner_radii(px(11.)));
                        window.paint_quad(fill(
                            Bounds::new(point(px(cx0 - 9.5), px(cy0 - 9.5)), size(px(19.), px(19.))),
                            rgb(0x1d1f27),
                        ).corner_radii(px(9.5)));

                        if active {
                            let tx = cx0 + dx;
                            let ty = cy0 + dy;
                            let mut pb = PathBuilder::stroke(px(2.));
                            pb.move_to(c);
                            pb.line_to(point(px(tx), px(ty)));
                            if let Ok(path) = pb.build() {
                                window.paint_path(path, rgb(0xf42953));
                            }
                            window.paint_quad(fill(
                                Bounds::new(point(px(tx - 11.), px(ty - 11.)), size(px(22.), px(22.))),
                                rgba(0xf4295338),
                            ).corner_radii(px(11.)));
                            window.paint_quad(fill(
                                Bounds::new(point(px(tx - 7.5), px(ty - 7.5)), size(px(15.), px(15.))),
                                rgb(0xf4f4f5),
                            ).corner_radii(px(7.5)));
                            window.paint_quad(fill(
                                Bounds::new(point(px(tx - 6.), px(ty - 6.)), size(px(12.), px(12.))),
                                rgb(0xf42953),
                            ).corner_radii(px(6.)));
                        }
                    },
                )
                .size_full(),
            )
            .child(div().absolute().top(px(7.)).left_0().right_0().flex().justify_center().text_size(px(10.)).text_color(rgb(0xa1a1aa)).child("Trước"))
            .child(div().absolute().bottom(px(7.)).left_0().right_0().flex().justify_center().text_size(px(10.)).text_color(rgb(0xa1a1aa)).child("Sau"))
            .child(div().absolute().left(px(9.)).top_0().bottom_0().flex().items_center().text_size(px(10.)).text_color(rgb(0xa1a1aa)).child("T"))
            .child(div().absolute().right(px(9.)).top_0().bottom_0().flex().items_center().text_size(px(10.)).text_color(rgb(0xa1a1aa)).child("P"))
    }
}

impl Render for EqualizerDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let live_angle = if self.st.sp_on && self.st.sp_orbit && self.drag != Some(DragKind::Radar) {
            self.st.angle_deg = ym_mse::lr3d_angle_deg();
            window.request_animation_frame();
            self.st.angle_deg
        } else {
            self.st.angle_deg
        };

        let left_card = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(14.))
            .p(px(16.))
            .rounded(px(12.))
            .bg(rgb(0x111216))
            .border_1()
            .border_color(rgb(0x24262e))
            .child(
                div()
                    .text_size(px(14.))
                    .font_semibold()
                    .text_color(rgb(0xf4f4f5))
                    .child("Đảo loa Trái / Phải & Cân bằng kênh"),
            )
            .child(self.pill_btn(
                "lr3d-swap-btn",
                if self.st.swap_lr {
                    "⇄ Đang đảo loa Trái ↔ Phải   [BẬT]"
                } else {
                    "⇄ Đảo loa Trái ↔ Phải   [TẮT]"
                },
                self.st.swap_lr,
                false,
                |view, cx| {
                    view.st.route = 0;
                    view.st.swap_lr = !view.st.swap_lr;
                    view.commit(cx);
                },
                cx,
            ))
            .child(self.slider_row(
                "lr3d-bal-slider",
                "Cân bằng loa (Balance)",
                if self.st.route == 1 {
                    "Kênh T → ra P".to_owned()
                } else if self.st.route == 2 {
                    "Kênh P → ra T".to_owned()
                } else {
                    format_balance(self.st.balance)
                },
                (self.st.balance + 100.0) / 200.0,
                self.bal_bounds.clone(),
                DragKind::Balance,
                cx,
            ))
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        self.pill_btn(
                            "lr3d-route-lr",
                            "Kênh T → ra P",
                            false,
                            self.st.route == 1,
                            |view, cx| {
                                view.st.route = 1;
                                view.st.balance = 100.0;
                                view.commit(cx);
                            },
                            cx,
                        )
                        .flex_1(),
                    )
                    .child(
                        self.pill_btn(
                            "lr3d-route-c",
                            "Giữa (0%)",
                            false,
                            self.st.route == 0 && self.st.balance.round() as i32 == 0,
                            |view, cx| {
                                view.st.route = 0;
                                view.st.balance = 0.0;
                                view.commit(cx);
                            },
                            cx,
                        )
                        .flex_1(),
                    )
                    .child(
                        self.pill_btn(
                            "lr3d-route-rl",
                            "Kênh P → ra T",
                            false,
                            self.st.route == 2,
                            |view, cx| {
                                view.st.route = 2;
                                view.st.balance = -100.0;
                                view.commit(cx);
                            },
                            cx,
                        )
                        .flex_1(),
                    ),
            );

        let right_card = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(14.))
            .p(px(16.))
            .rounded(px(12.))
            .bg(rgb(0x111216))
            .border_1()
            .border_color(rgb(0x24262e))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_semibold()
                            .text_color(rgb(0xf4f4f5))
                            .child("Âm thanh không gian 3D / 8D"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(0xd4d4d8))
                            .child(if self.st.sp_on { format_angle(live_angle) } else { "Đã tắt".to_owned() }),
                    )
                    .child(self.pill_btn(
                        "lr3d-3d-btn",
                        if self.st.sp_on { "3D đang BẬT" } else { "3D đang TẮT" },
                        self.st.sp_on,
                        false,
                        |view, cx| {
                            view.st.sp_on = !view.st.sp_on;
                            view.commit(cx);
                        },
                        cx,
                    )),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap(px(16.))
                    .items_center()
                    .child(self.radar(live_angle, self.st.sp_on, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(12.))
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap(px(10.))
                                    .child(
                                        self.pill_btn(
                                            "lr3d-mode-orbit",
                                            "8D tự xoay",
                                            false,
                                            self.st.sp_orbit,
                                            |view, cx| {
                                                view.st.sp_orbit = true;
                                                view.commit(cx);
                                            },
                                            cx,
                                        )
                                        .flex_1(),
                                    )
                                    .child(
                                        self.pill_btn(
                                            "lr3d-mode-fixed",
                                            "Góc cố định",
                                            false,
                                            !self.st.sp_orbit,
                                            |view, cx| {
                                                view.st.sp_orbit = false;
                                                view.commit(cx);
                                            },
                                            cx,
                                        )
                                        .flex_1(),
                                    ),
                            )
                            .child(self.slider_row(
                                "lr3d-speed-slider",
                                "Tốc độ xoay vòng 8D",
                                format!("{:.1}s / vòng", self.st.orbit_sec),
                                (self.st.orbit_sec - 2.0) / 18.0,
                                self.speed_bounds.clone(),
                                DragKind::Speed,
                                cx,
                            ))
                            .child(self.slider_row(
                                "lr3d-rev-slider",
                                "Độ sâu phòng (Reverb 3D)",
                                format!("{:.0}%", self.st.reverb_pct),
                                self.st.reverb_pct / 100.0,
                                self.rev_bounds.clone(),
                                DragKind::Reverb,
                                cx,
                            )),
                    ),
            );

        let body = h_flex()
            .w_full()
            .px(px(16.))
            .py(px(16.))
            .gap(px(14.))
            .items_stretch()
            .child(left_card)
            .child(right_card);

        let reset = text_button("eq-reset", "Đặt lại", false, true, cx);
        let ok = text_button("eq-ok", "OK", true, true, cx);
        let buttons = h_flex()
            .gap(px(8.))
            .child(reset.on_click(cx.listener(|view, _, _, cx| {
                view.st = Lr3dState::default();
                view.commit(cx);
            })))
            .child(ok.on_click(|_, window, cx| window.close_dialog(cx)));

        v_flex()
            .w_full()
            .child(title_bar_with("Đảo loa L/R & Âm thanh 3D / 8D", None::<Div>, cx))
            .child(scroll_body("equalizer-body", &self.scroll, body, window, cx))
            .child(button_bar(buttons, cx))
            .when(self.drag.is_some(), |dialog| {
                dialog.child(
                    div()
                        .absolute()
                        .inset_0()
                        .on_mouse_move(cx.listener(|view, ev: &MouseMoveEvent, _, cx| {
                            if let Some(kind) = view.drag {
                                view.update_from_pos(kind, ev.position, cx);
                            }
                        }))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|view, _, _, cx| {
                                view.drag = None;
                                cx.notify();
                            }),
                        ),
                )
            })
    }
}