//! FetchV-style stream sniffer & quality picker dialog for non-YouTube media captured in the
//! in-app browser (HLS `.m3u8`, DASH `.mpd`, or direct MP4/WebM/MP3 links), plus manual stream
//! URL entry.

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, StyledExt, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ym_download::names;
use ym_i18n::{Str, t};

use crate::a11y::FocusList;
use crate::browser_view::DetectedMediaKind;
use crate::downloads::{
    BrowserMediaRequest, StreamProbeResult, download_browser_media, download_dsp_enabled, load_browser_dsp,
    probe_browser_stream, set_download_dsp_enabled_async, usable_download_folder,
};
use crate::elevated_dialog::{DEFAULT_WIDTH, ROW_HORIZONTAL, button_bar, chrome, scroll_body, text_button, title_bar};
use crate::graph::AppGraph;
use crate::spinner::Spinner;

const DIALOG_WIDTH: f32 = 600.;

enum ProbePhase {
    Idle,
    Loading,
    Ready(StreamProbeResult),
    Failed(String),
}

#[derive(Clone)]
pub struct FetchvBlobHook {
    pub can_record: bool,
    pub is_recording: bool,
    pub on_toggle: Arc<dyn Fn(&mut Window, &mut App) + 'static>,
}

pub struct BrowserStreamPicker {
    streams: Vec<BrowserMediaRequest>,
    selected_stream: usize,
    selected_variant: usize,
    probe: ProbePhase,
    probe_seq: u64,
    referer: Option<String>,
    file_name: Entity<InputState>,
    manual_url: Entity<InputState>,
    bake_dsp: bool,
    dsp_summary: String,
    ffmpeg_ok: bool,
    blob_hook: Option<FetchvBlobHook>,
    focus: FocusList,
    scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

impl BrowserStreamPicker {
    /// Opens the FetchV-style stream picker after ensuring a usable download folder is set.
    pub fn open(
        streams: Vec<BrowserMediaRequest>,
        default_title: String,
        referer: Option<String>,
        window: &mut Window,
        cx: &mut App,
    ) {
        Self::open_with_fetchv(streams, default_title, referer, None, window, cx);
    }

    pub fn open_with_fetchv(
        streams: Vec<BrowserMediaRequest>,
        default_title: String,
        referer: Option<String>,
        blob_hook: Option<FetchvBlobHook>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let folder = usable_download_folder(window, cx);
        window
            .spawn(cx, async move |cx| {
                if folder.await.is_some() {
                    let _ = cx.update(|window, cx| {
                        Self::show(streams, default_title, referer, blob_hook, window, cx);
                    });
                }
            })
            .detach();
    }

    fn show(
        streams: Vec<BrowserMediaRequest>,
        default_title: String,
        referer: Option<String>,
        blob_hook: Option<FetchvBlobHook>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let picker = cx.new(|cx| Self::new(streams, default_title, referer, blob_hook, window, cx));
        window.open_dialog(cx, move |dialog, window, _| {
            chrome(dialog, DIALOG_WIDTH.max(DEFAULT_WIDTH), window)
                .on_ok(|_, _, _| false)
                .child(picker.clone())
        });
    }

    fn new(
        streams: Vec<BrowserMediaRequest>,
        default_title: String,
        referer: Option<String>,
        blob_hook: Option<FetchvBlobHook>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let vi = ym_i18n::current_locale().starts_with("vi");
        let stem = {
            let cleaned = names::from_title(&default_title);
            if cleaned.is_empty() { "video".to_owned() } else { cleaned }
        };
        let file_name = cx.new(|cx| InputState::new(window, cx).default_value(stem));
        let manual_hint = if vi {
            "Hoặc dán link .m3u8 / .mpd / .mp4 vào đây..."
        } else {
            "Or paste a direct .m3u8 / .mpd / .mp4 URL..."
        };
        let manual_url = cx.new(|cx| InputState::new(window, cx).placeholder(manual_hint));
        let name_sub = cx.subscribe_in(&file_name, window, |_this: &mut Self, input, event, window, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let raw = input.read(cx).value().to_string();
            if names::has_forbidden(&raw) {
                let clean = names::strip_forbidden(&raw);
                input.update(cx, |state, cx| state.set_value(clean, window, cx));
            }
            cx.notify();
        });
        let manual_sub = cx.subscribe(&manual_url, |this: &mut Self, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.probe_seq = this.probe_seq.saturating_add(1);
                this.probe = ProbePhase::Idle;
                cx.notify();
            }
        });
        let settings = &cx.global::<AppGraph>().settings;
        let bake_dsp = download_dsp_enabled(settings.as_ref());
        let dsp_summary = load_browser_dsp(settings.as_ref()).summary();
        let ffmpeg_ok = ym_ffmpeg::find_binary().is_some();
        let scroll = ScrollHandle::new();
        let mut picker = Self {
            streams,
            selected_stream: 0,
            selected_variant: 0,
            probe: ProbePhase::Idle,
            probe_seq: 0,
            referer,
            file_name,
            manual_url,
            bake_dsp,
            dsp_summary,
            ffmpeg_ok,
            blob_hook,
            focus: FocusList::modal(Some(scroll.clone()), cx),
            scroll,
            _subs: vec![name_sub, manual_sub],
        };
        if !picker.streams.is_empty() {
            picker.probe_selected(cx);
        }
        picker
    }

    fn probe_selected(&mut self, cx: &mut Context<Self>) {
        let Some(req) = self.streams.get(self.selected_stream).cloned() else {
            self.probe = ProbePhase::Idle;
            return;
        };
        self.probe_seq = self.probe_seq.saturating_add(1);
        let seq = self.probe_seq;
        self.selected_variant = 0;
        self.probe = ProbePhase::Loading;
        let fut = probe_browser_stream(req, cx);
        cx.spawn(async move |this, cx| {
            let outcome = fut.await;
            let _ = this.update(cx, |picker, cx| {
                if picker.probe_seq != seq {
                    return;
                }
                picker.probe = match outcome {
                    Some(Ok(result)) => ProbePhase::Ready(result),
                    Some(Err(err)) => ProbePhase::Failed(err),
                    None => ProbePhase::Failed("cancelled".to_owned()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn finalized_stem(&self, cx: &App) -> String {
        let finalized = names::finalize(&self.file_name.read(cx).value());
        if finalized.is_empty() { "video".to_owned() } else { finalized }
    }

    fn infer_kind_from_url(url: &str) -> DetectedMediaKind {
        let lower = url.to_ascii_lowercase();
        if lower.contains(".m3u8") || lower.contains("mpegurl") {
            DetectedMediaKind::Hls
        } else if lower.contains(".mpd") || lower.contains("dash+xml") {
            DetectedMediaKind::Dash
        } else {
            DetectedMediaKind::Direct
        }
    }

    fn active_download_request(&self, cx: &App) -> Option<BrowserMediaRequest> {
        let manual = self.manual_url.read(cx).value().trim().to_owned();
        let title = self.finalized_stem(cx);
        if manual.starts_with("http://") || manual.starts_with("https://") {
            let cookies = self.streams.first().and_then(|s| s.cookies.clone());
            return Some(BrowserMediaRequest {
                kind: Self::infer_kind_from_url(&manual),
                url: manual,
                audio_url: None,
                title,
                referer: self.referer.clone(),
                cookies,
            });
        }
        let base = self.streams.get(self.selected_stream)?;
        match &self.probe {
            ProbePhase::Ready(result) => {
                if result.drm_blocked {
                    return None;
                }
                if let Some(variant) = result.variants.get(self.selected_variant) {
                    Some(BrowserMediaRequest {
                        url: variant.url.clone(),
                        audio_url: variant.audio_url.clone(),
                        title,
                        kind: variant.kind,
                        referer: base.referer.clone(),
                        cookies: base.cookies.clone(),
                    })
                } else {
                    let mut req = base.clone();
                    req.title = title;
                    Some(req)
                }
            }
            ProbePhase::Idle | ProbePhase::Failed(_) | ProbePhase::Loading => {
                let mut req = base.clone();
                req.title = title;
                Some(req)
            }
        }
    }

    fn stream_badge(kind: DetectedMediaKind) -> &'static str {
        match kind {
            DetectedMediaKind::Hls => "HLS",
            DetectedMediaKind::Dash => "DASH",
            DetectedMediaKind::Direct => "MP4",
            DetectedMediaKind::YouTube => "YT",
        }
    }

    fn short_url(url: &str) -> String {
        if let Ok(parsed) = url::Url::parse(url)
            && let Some(host) = parsed.host_str()
        {
            let tail = parsed.path();
            let combined = format!("{host}{tail}");
            if combined.chars().count() > 54 {
                let prefix: String = combined.chars().take(52).collect();
                return format!("{prefix}...");
            }
            return combined;
        }
        url.chars().take(54).collect()
    }

    fn start_download(&self, window: &mut Window, cx: &mut App) {
        let Some(req) = self.active_download_request(cx) else {
            return;
        };
        window.close_dialog(cx);
        download_browser_media(req, window, cx);
    }
}

impl Render for BrowserStreamPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vi = ym_i18n::current_locale().starts_with("vi");
        let theme = cx.theme().clone();
        let manual = self.manual_url.read(cx).value().trim().to_owned();
        let using_manual = manual.starts_with("http://") || manual.starts_with("https://");
        let drm_blocked = !using_manual
            && matches!(&self.probe, ProbePhase::Ready(res) if res.drm_blocked);
        let can_download = !drm_blocked && self.active_download_request(cx).is_some();

        let title = if vi {
            "FetchV — Tải video & bắt luồng (M3U8 / HLS / MP4)"
        } else {
            "FetchV — Stream & Blob Downloader"
        };

        let streams_section = v_flex()
            .w_full()
            .gap_2()
            .child(
                div().text_xs().font_semibold().text_color(theme.muted_foreground).child(if vi {
                    format!("Luồng phát hiện được ({})", self.streams.len())
                } else {
                    format!("Detected streams ({})", self.streams.len())
                }),
            )
            .when(self.streams.is_empty(), |col| {
                col.child(
                    div()
                        .p_3()
                        .rounded(px(8.))
                        .bg(theme.secondary.opacity(0.6))
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(if vi {
                            "Chưa bắt được luồng tự động. Hãy bấm Play video trên trang, hoặc dán trực tiếp link .m3u8 / .mpd / .mp4 ở bên dưới."
                        } else {
                            "No stream captured yet. Play the video on the page, or paste a direct .m3u8 / .mpd / .mp4 URL below."
                        }),
                )
            })
            .children(self.streams.iter().enumerate().map(|(idx, stream)| {
                let selected = !using_manual && idx == self.selected_stream;
                let badge = Self::stream_badge(stream.kind);
                let url_label = Self::short_url(&stream.url);
                div()
                    .id(("browser-stream", idx))
                    .w_full()
                    .px_3()
                    .py_2()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if selected { theme.primary } else { theme.border })
                    .bg(if selected { theme.primary.opacity(0.1) } else { theme.secondary.opacity(0.35) })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected_stream = idx;
                        this.probe_selected(cx);
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .px_2()
                                    .py(px(2.))
                                    .rounded(px(4.))
                                    .bg(theme.primary.opacity(0.16))
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(theme.primary)
                                    .child(badge),
                            )
                            .child(div().flex_1().min_w_0().truncate().text_xs().child(url_label)),
                    )
            }));

        let quality_section = (!using_manual && !self.streams.is_empty()).then(|| {
            v_flex()
                .w_full()
                .gap_2()
                .child(
                    div().text_xs().font_semibold().text_color(theme.muted_foreground).child(if vi {
                        "Chất lượng / Độ phân giải"
                    } else {
                        "Quality / Resolution"
                    }),
                )
                .child(match &self.probe {
                    ProbePhase::Idle | ProbePhase::Loading => h_flex()
                        .gap_2()
                        .items_center()
                        .child(Spinner::new().small())
                        .child(div().text_xs().text_color(theme.muted_foreground).child(if vi {
                            "Đang phân tích luồng video..."
                        } else {
                            "Inspecting stream variants..."
                        }))
                        .into_any_element(),
                    ProbePhase::Failed(err) => div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(if vi {
                            format!("Không đọc trước được danh sách phân giải ({err}) — vẫn có thể bấm Tải về thử.")
                        } else {
                            format!("Could not pre-inspect playlist ({err}) — you can still try downloading.")
                        })
                        .into_any_element(),
                    ProbePhase::Ready(res) if res.drm_blocked => div()
                        .p_3()
                        .rounded(px(8.))
                        .bg(theme.danger.opacity(0.12))
                        .text_xs()
                        .text_color(theme.danger)
                        .child(if vi {
                            "Video này được mã hóa bản quyền (DRM Widevine/FairPlay), không thể tải về."
                        } else {
                            "This stream is DRM-protected and cannot be downloaded."
                        })
                        .into_any_element(),
                    ProbePhase::Ready(res) => v_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            h_flex().w_full().flex_wrap().gap_2().children(res.variants.iter().enumerate().map(
                                |(idx, variant)| {
                                    let active = idx == self.selected_variant;
                                    let btn = Button::new(("stream-variant", idx))
                                        .small()
                                        .rounded(ButtonRounded::Size(px(8.)))
                                        .label(variant.label.clone())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.selected_variant = idx;
                                            cx.notify();
                                        }));
                                    if active { btn.primary() } else { btn.outline() }
                                },
                            )),
                        )
                        .when(res.aes_encrypted, |col| {
                            col.child(
                                div().text_xs().text_color(theme.primary).child(if vi {
                                    "Phát hiện mã hóa HLS AES-128 — app sẽ tự giải mã khi tải."
                                } else {
                                    "HLS AES-128 encryption detected — will decrypt automatically."
                                }),
                            )
                        })
                        .into_any_element(),
                })
        });

        let blob_section = self
            .blob_hook
            .as_ref()
            .filter(|hook| hook.can_record || hook.is_recording)
            .map(|hook| {
                let on_toggle = hook.on_toggle.clone();
                let is_rec = hook.is_recording;
                let btn = Button::new("fetchv-blob-record")
                    .small()
                    .rounded(ButtonRounded::Size(px(8.)))
                    .icon(Icon::empty().path(crate::assets::FETCHV_ICON))
                    .label(if is_rec {
                        if vi { "Dừng & lưu ghi hình (FetchV)" } else { "Stop & Save Recording (FetchV)" }
                    } else if vi {
                        "Ghi trực tiếp Video Blob / Livestream (FetchV)"
                    } else {
                        "Record Blob / Live Video (FetchV)"
                    })
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        on_toggle(window, cx);
                    });
                let btn = if is_rec { btn.danger() } else { btn.outline() };
                v_flex()
                    .w_full()
                    .p_3()
                    .gap_2()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.secondary.opacity(0.35))
                    .child(div().text_xs().text_color(theme.muted_foreground).child(if vi {
                        "Nếu trang chỉ phát luồng blob/livestream không có link trực tiếp, FetchV có thể ghi lại video đang phát."
                    } else {
                        "If this player only exposes a blob/livestream without a downloadable URL, FetchV can record it live."
                    }))
                    .child(btn)
            });

        let body_content = v_flex()
            .w_full()
            .px(px(ROW_HORIZONTAL))
            .py(px(16.))
            .gap_4()
            .child(streams_section)
            .children(quality_section)
            .children(blob_section)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(div().text_xs().font_semibold().text_color(theme.muted_foreground).child(
                        if vi { "Tên file lưu" } else { "File name" },
                    ))
                    .child(
                        Input::new(&self.file_name).text_size(px(13.)).suffix(
                            div().text_size(px(13.)).text_color(theme.muted_foreground).child(".mp4"),
                        ),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(div().text_xs().font_semibold().text_color(theme.muted_foreground).child(
                        if vi { "Link thủ công (M3U8 / MPD / MP4)" } else { "Manual stream URL" },
                    ))
                    .child(Input::new(&self.manual_url).text_size(px(13.))),
            )
            .when(self.ffmpeg_ok, |col| {
                let dsp_label = if vi {
                    "Tải về kèm âm thanh DSP 6 kênh"
                } else {
                    "Apply 6-channel DSP EQ when downloading"
                };
                col.child(
                    v_flex()
                        .w_full()
                        .gap(px(2.))
                        .child(
                            Checkbox::new("browser-bake-dsp")
                                .checked(self.bake_dsp)
                                .label(dsp_label)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.bake_dsp = *checked;
                                    set_download_dsp_enabled_async(*checked, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .pl(px(24.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(self.dsp_summary.clone()),
                        ),
                )
            });

        let cancel_btn = self.focus.button(
            0,
            text_button("bs-cancel", t(Str::DialogCancel), false, true, cx)
                .on_click(|_, window, cx| window.close_dialog(cx)),
            cx,
        );
        let download_btn = self.focus.button(
            1,
            text_button(
                "bs-download",
                if vi { "Tải về" } else { "Download" },
                true,
                can_download,
                cx,
            )
            .disabled(!can_download)
            .on_click(cx.listener(|this, _, window, cx| this.start_download(window, cx))),
            cx,
        );

        v_flex()
            .w_full()
            .child(title_bar(title, cx))
            .child(scroll_body("browser-dl-body", &self.scroll, body_content, window, cx))
            .child(button_bar(h_flex().gap_1().child(cancel_btn).child(download_btn), cx))
    }
}
