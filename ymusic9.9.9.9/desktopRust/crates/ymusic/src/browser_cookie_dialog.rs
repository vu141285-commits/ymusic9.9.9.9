//! Dialog for importing browser cookies (JSON, Netscape cookies.txt, Cookie header, cURL, or
//! name=value lines) directly into the embedded WebView2 browser and YMusic's cookie jar.

use std::collections::BTreeSet;

use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, StyledExt, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ym_i18n::{Str, t};
use ym_signin::SessionCookie;

use crate::a11y::FocusList;
use crate::account::AccountController;
use crate::assets::MaterialIcon;
use crate::elevated_dialog::{DEFAULT_WIDTH, ROW_HORIZONTAL, button_bar, chrome, press, scroll_body, text_button, title_bar};
use crate::graph::{AppGraph, on_core};
use crate::shell::{ShellHandle, browser_cookie_signature, with_mirrored_gaia_cookies};
use crate::spinner::BusyButton;

const DIALOG_WIDTH: f32 = 580.;

pub struct BrowserCookieImportDialog {
    domain_input: Entity<InputState>,
    cookie_input: Entity<TextareaState>,
    error: Option<String>,
    busy: bool,
    focused: bool,
    focus: FocusList,
    scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

impl BrowserCookieImportDialog {
    pub fn open(current_url: String, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(current_url, window, cx));
        let dialog_view = view.clone();
        window.open_dialog(cx, move |dialog, window, _| {
            let submit = dialog_view.clone();
            chrome(dialog, DIALOG_WIDTH.max(DEFAULT_WIDTH), window)
                .on_ok(move |_, window, cx| {
                    submit.update(cx, |this, cx| this.submit(window, cx));
                    false
                })
                .child(dialog_view.clone())
        });
    }

    fn new(current_url: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let vi = ym_i18n::current_locale().starts_with("vi");
        let default_domain = default_cookie_domain(&current_url);
        let domain_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("youtube.com, google.com, github.com, grok.com, copilot.com, pinterest.com...")
                .default_value(default_domain)
        });

        let paste_hint = if vi {
            "Dán cookie dạng JSON, Netscape (cookies.txt), Header Cookie:, cURL hoặc từng dòng name=value..."
        } else {
            "Paste cookies as JSON, Netscape cookies.txt, Cookie: header, cURL, or name=value lines..."
        };
        let cookie_input = cx.new(|cx| TextareaState::new(window, cx).placeholder(paste_hint).auto_grow(5, 11));

        let domain_sub = cx.subscribe_in(&domain_input, window, |this: &mut Self, _, _: &InputEvent, _, cx| {
            this.error = None;
            cx.notify();
        });
        let cookie_sub = cx.subscribe_in(&cookie_input, window, |this: &mut Self, _, _: &InputEvent, _, cx| {
            this.error = None;
            cx.notify();
        });

        Self {
            domain_input,
            cookie_input,
            error: None,
            busy: false,
            focused: false,
            focus: FocusList::modal(None, cx),
            scroll: ScrollHandle::new(),
            _subs: vec![domain_sub, cookie_sub],
        }
    }

    fn paste_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
        if text.trim().is_empty() {
            let vi = ym_i18n::current_locale().starts_with("vi");
            self.error = Some(
                if vi { "Clipboard đang trống hoặc không có văn bản cookie." } else { "Clipboard has no cookie text." }
                    .to_owned(),
            );
            cx.notify();
            return;
        }
        self.error = None;
        self.cookie_input.update(cx, |input, cx| input.set_value(text, window, cx));
        cx.notify();
    }

    fn pick_cookie_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let vi = ym_i18n::current_locale().starts_with("vi");
        let pick_title = if vi { "Chọn file cookie (.txt / .json)" } else { "Choose cookie file (.txt / .json)" };
        let pick = crate::desktop::file_dialog(
            rfd::AsyncFileDialog::new()
                .set_title(pick_title)
                .add_filter("Cookie", &["txt", "json", "cookies"])
                .pick_file(),
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = pick.await else {
                return;
            };
            let path = file.path().to_path_buf();
            let read = std::fs::read_to_string(&path);
            let _ = this.update_in(cx, |dialog, window, cx| match read {
                Ok(content) if !content.trim().is_empty() => {
                    dialog.error = None;
                    dialog.cookie_input.update(cx, |input, cx| input.set_value(content, window, cx));
                    cx.notify();
                }
                Ok(_) => {
                    dialog.error = Some(
                        if vi { "File đã chọn đang trống." } else { "Selected file is empty." }.to_owned(),
                    );
                    cx.notify();
                }
                Err(err) => {
                    dialog.error = Some(
                        if vi {
                            format!("Không đọc được file: {err}")
                        } else {
                            format!("Could not read file: {err}")
                        },
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn parsed_preview(&self, cx: &App) -> Vec<SessionCookie> {
        let raw = self.cookie_input.read(cx).value().to_string();
        let fallback = self.domain_input.read(cx).value().to_string();
        parse_cookies_with_domain(&raw, &fallback)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let vi = ym_i18n::current_locale().starts_with("vi");
        let raw = self.cookie_input.read(cx).value().to_string();
        let fallback = self.domain_input.read(cx).value().to_string();
        let parsed = parse_cookies_with_domain(&raw, &fallback);
        if parsed.is_empty() {
            self.error = Some(
                if vi {
                    "Không nhận diện được cookie hợp lệ. Hỗ trợ JSON, Netscape cookies.txt, Header Cookie:, cURL hoặc name=value."
                } else {
                    "No valid cookies detected. Supports JSON, Netscape cookies.txt, Cookie: header, cURL, or name=value."
                }
                .to_owned(),
            );
            cx.notify();
            return;
        }

        let mirrored = with_mirrored_gaia_cookies(parsed);
        let imported_count = mirrored.len();
        let sig = browser_cookie_signature(&mirrored);
        let stored_cookies: Vec<ym_engine::StoredCookie> = mirrored.iter().map(to_stored_cookie).collect();
        let has_auth_tokens = ym_signin::looks_signed_in(&mirrored);
        let was_signed_in = AccountController::global(cx).read(cx).signed_in;
        let guest = cx.global::<AppGraph>().guest;

        let graph = cx.global::<AppGraph>();
        let (jar, engines, log) = (graph.cookies.clone(), graph.engines.clone(), graph.log.fork("import-cookie"));
        self.busy = true;
        self.error = None;
        cx.notify();

        let work = on_core(cx, async move {
            let save_list = mirrored.clone();
            let save_jar = jar.clone();
            let save_res = tokio::task::spawn_blocking(move || {
                for cookie in &save_list {
                    let domain = ym_signin::import_domain(cookie);
                    let Ok(url) = url::Url::parse(&format!("https://{domain}/")) else {
                        continue;
                    };
                    save_jar
                        .save_from_response(&url, &[ym_signin::to_set_cookie(cookie)])
                        .map_err(|err| err.to_string())?;
                }
                Ok::<_, String>(())
            })
            .await
            .map_err(|err| err.to_string())?;
            save_res?;

            let refresh_account = if !guest && has_auth_tokens && !was_signed_in {
                engines.current().login_status(&log).await.unwrap_or(false)
            } else {
                !guest && has_auth_tokens && was_signed_in
            };
            Ok::<_, String>((stored_cookies, sig, refresh_account, imported_count))
        });

        cx.spawn_in(window, async move |this, cx| {
            let outcome = work.await;
            let _ = this.update_in(cx, |dialog, window, cx| {
                dialog.busy = false;
                match outcome {
                    Some(Ok((stored, sig, refresh_account, count))) => {
                        if let Some(shell) =
                            cx.try_global::<ShellHandle>().and_then(|handle| handle.0.upgrade())
                        {
                            shell.update(cx, |shell, cx| {
                                shell.apply_imported_browser_cookies(stored, sig, refresh_account, cx);
                            });
                        }
                        window.close_dialog(cx);
                        let msg = if vi {
                            format!("Đã import {count} cookie vào trình duyệt và tải lại trang")
                        } else {
                            format!("Imported {count} cookies and reloaded page")
                        };
                        window.push_notification(msg, cx);
                    }
                    Some(Err(err)) => {
                        dialog.error = Some(err);
                        cx.notify();
                    }
                    None => {
                        dialog.error = Some(
                            if vi { "Tác vụ bị hủy." } else { "Operation cancelled." }.to_owned(),
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

impl Render for BrowserCookieImportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focused {
            self.focused = true;
            let input = self.cookie_input.clone();
            window.defer(cx, move |window, cx| {
                input.update(cx, |state, cx| state.focus(window, cx));
            });
        }

        let vi = ym_i18n::current_locale().starts_with("vi");
        let theme = cx.theme().clone();
        let raw_text = self.cookie_input.read(cx).value().to_string();
        let has_text = !raw_text.trim().is_empty();
        let preview = if has_text { self.parsed_preview(cx) } else { Vec::new() };

        let domains_summary = if !preview.is_empty() {
            let domains: BTreeSet<String> = preview
                .iter()
                .map(|c| ym_signin::import_domain(c).to_ascii_lowercase())
                .collect();
            let total_domains = domains.len();
            let list: Vec<String> = domains.into_iter().take(4).collect();
            let more = if total_domains > 4 { ", ..." } else { "" };
            Some(if vi {
                format!("Đã nhận diện {} cookie ({}{more})", preview.len(), list.join(", "))
            } else {
                format!("Detected {} cookies ({}{more})", preview.len(), list.join(", "))
            })
        } else {
            None
        };

        let quick_actions = h_flex()
            .w_full()
            .gap_2()
            .flex_wrap()
            .items_center()
            .child(
                Button::new("cookie-import-paste")
                    .outline()
                    .small()
                    .rounded(ButtonRounded::Size(px(8.)))
                    .icon(MaterialIcon::EditOutlined)
                    .label(if vi { "Dán từ Clipboard" } else { "Paste Clipboard" })
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.paste_from_clipboard(window, cx))),
            )
            .child(
                Button::new("cookie-import-file")
                    .outline()
                    .small()
                    .rounded(ButtonRounded::Size(px(8.)))
                    .icon(MaterialIcon::FolderOutlined)
                    .label(if vi { "Chọn file (.txt / .json)" } else { "Choose file (.txt / .json)" })
                    .disabled(self.busy)
                    .on_click(cx.listener(|this, _, window, cx| this.pick_cookie_file(window, cx))),
            )
            .when(has_text, |row| {
                row.child(
                    Button::new("cookie-import-clear")
                        .ghost()
                        .small()
                        .rounded(ButtonRounded::Size(px(8.)))
                        .label(if vi { "Xóa" } else { "Clear" })
                        .disabled(self.busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.error = None;
                            this.cookie_input.update(cx, |input, cx| input.set_value(String::new(), window, cx));
                            cx.notify();
                        })),
                )
            });

        let body_content = v_flex()
            .w_full()
            .px(px(ROW_HORIZONTAL))
            .py(px(16.))
            .gap_3()
            .child(
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(div().text_xs().font_semibold().text_color(theme.muted_foreground).child(
                        if vi {
                            "Domain mặc định (khi dán dạng Header Cookie / cURL / name=value)"
                        } else {
                            "Default domain (for Cookie header / cURL / name=value)"
                        },
                    ))
                    .child(Input::new(&self.domain_input).text_size(px(13.))),
            )
            .child(quick_actions)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(4.))
                    .child(div().text_xs().font_semibold().text_color(theme.muted_foreground).child(
                        if vi { "Nội dung Cookie" } else { "Cookie data" },
                    ))
                    .child(Textarea::new(&self.cookie_input).text_size(px(12.5))),
            )
            .when_some(domains_summary, |col, summary| {
                col.child(div().text_xs().font_medium().text_color(rgb(0x22C55E)).child(summary))
            })
            .when_some(self.error.clone(), |col, err| {
                col.child(div().text_xs().text_color(theme.danger).child(err))
            });

        let can_submit = has_text && !self.busy;
        let buttons = h_flex()
            .gap_1()
            .child(press(
                &self.focus,
                0,
                text_button("cookie-import-cancel", t(Str::DialogCancel), false, !self.busy, cx),
                !self.busy,
                |_, window, cx| window.close_dialog(cx),
                cx,
            ))
            .child(press(
                &self.focus,
                1,
                text_button(
                    "cookie-import-submit",
                    if vi { "Import Cookie" } else { "Import Cookies" },
                    true,
                    can_submit,
                    cx,
                )
                .busy(self.busy),
                can_submit,
                cx.listener(|this, _, window, cx| this.submit(window, cx)),
                cx,
            ));

        v_flex()
            .w_full()
            .child(title_bar(if vi { "Import Cookie trình duyệt" } else { "Import Browser Cookies" }, cx))
            .child(scroll_body("browser-cookie-body", &self.scroll, body_content, window, cx))
            .child(button_bar(buttons, cx))
    }
}

fn default_cookie_domain(raw_url: &str) -> String {
    let Ok(parsed) = url::Url::parse(raw_url.trim()) else {
        return "google.com".to_owned();
    };
    let host = parsed.host_str().unwrap_or("").trim().to_ascii_lowercase();
    if host.is_empty() {
        return "google.com".to_owned();
    }
    if host == "youtube.com" || host.ends_with(".youtube.com") {
        return "youtube.com".to_owned();
    }
    if host == "google.com" || host.ends_with(".google.com") {
        return "google.com".to_owned();
    }
    if host == "github.com" || host.ends_with(".github.com") {
        return "github.com".to_owned();
    }
    if host == "bing.com" || host.ends_with(".bing.com") {
        return "bing.com".to_owned();
    }
    if host == "grok.com" || host.ends_with(".grok.com") {
        return "grok.com".to_owned();
    }
    if host == "copilot.com" || host.ends_with(".copilot.com") {
        return "copilot.com".to_owned();
    }
    if host == "pinterest.com" || host.ends_with(".pinterest.com") {
        return "pinterest.com".to_owned();
    }
    host.strip_prefix("www.").unwrap_or(&host).to_owned()
}

fn paste_has_explicit_domains(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.starts_with(['{', '[']) {
        return trimmed.contains("\"domain\"") || trimmed.contains("\"d\"");
    }
    let lines: Vec<&str> = trimmed.lines().map(str::trim_end).collect();
    let first = lines
        .iter()
        .find(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .copied()
        .unwrap_or_default();
    if !first.contains('\t') {
        return false;
    }
    let lower = first.to_lowercase();
    if lower.contains("name") && lower.contains("value") {
        return lower.split('\t').any(|col| col.trim() == "domain");
    }
    first.split('\t').count() >= 7
}

fn parse_cookies_with_domain(raw: &str, fallback_domain: &str) -> Vec<SessionCookie> {
    let mut cookies = ym_signin::parse_cookie_paste(raw);
    let clean_fallback = fallback_domain.trim().trim_start_matches('.').to_ascii_lowercase();
    if !clean_fallback.is_empty() && !paste_has_explicit_domains(raw) {
        for cookie in &mut cookies {
            cookie.domain = clean_fallback.clone();
        }
    }
    cookies
}

fn to_stored_cookie(cookie: &SessionCookie) -> ym_engine::StoredCookie {
    let domain = ym_signin::import_domain(cookie).to_owned();
    let is_host_prefix = cookie.name.starts_with("__Host-");
    let path = if is_host_prefix || cookie.path.trim().is_empty() {
        "/".to_owned()
    } else {
        cookie.path.clone()
    };
    let expires_at_secs = cookie.expires_at.map(|ms| if ms > 1_000_000_000_000 { ms / 1000 } else { ms });
    ym_engine::StoredCookie {
        name: cookie.name.clone(),
        value: cookie.value.clone(),
        domain,
        host_only: is_host_prefix,
        path,
        secure: cookie.secure || cookie.name.starts_with("__Secure-") || is_host_prefix,
        http_only: cookie.http_only,
        expires_at_secs,
    }
}
