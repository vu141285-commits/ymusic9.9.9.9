//! In-app embedded web browser backed by `wry` (WebView2 on Windows, WKWebView on macOS),
//! with an external-browser fallback on other platforms.
//!
//! On Windows, `wry::WebViewBuilder::build_as_child` synchronously pumps the Win32 message loop
//! while WebView2 initializes; calling it inside a GPUI callback (while `AppCell` is borrowed)
//! would re-enter `WndProc` and panic on a double borrow. To avoid that, Windows initialization
//! posts `WM_CREATE_WEBVIEW` to a window subclass so creation runs directly on the top-level
//! message loop when GPUI holds no borrows.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::{Bounds, Pixels, Window};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserStatus {
    Idle,
    Starting,
    Ready,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectedMediaKind {
    #[serde(rename = "youtube")]
    YouTube,
    Hls,
    Dash,
    Direct,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedMedia {
    pub url: String,
    pub title: String,
    pub kind: DetectedMediaKind,
    pub cookies: String,
}

impl DetectedMedia {
    pub fn is_youtube(&self) -> bool {
        self.kind == DetectedMediaKind::YouTube
    }
}

#[derive(Clone, Debug)]
pub enum BrowserEvent {
    Ready(Result<(), String>),
    LoadStarted(String),
    LoadFinished(String),
    TitleChanged(String),
    UrlChanged(String),
    NewWindow(String),
    AdBlocked,
    MediaDetected(Vec<DetectedMedia>),
    CookiesCaptured(Vec<ym_signin::SessionCookie>),
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod platform {
    use std::cell::{Cell, RefCell};
    use std::collections::HashSet;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    use futures::channel::mpsc::UnboundedSender;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use wry::cookie::{Cookie as WryCookie, time::OffsetDateTime};
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

    use super::{BrowserEvent, DetectedMedia};

    #[derive(serde::Deserialize)]
    struct MediaItemPayload {
        url: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        kind: Option<super::DetectedMediaKind>,
        #[serde(default)]
        is_youtube: bool,
        #[serde(default)]
        cookies: String,
    }

    #[derive(serde::Deserialize)]
    struct MediaPayload {
        #[serde(default)]
        streams: Vec<MediaItemPayload>,
        #[serde(default)]
        url: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        kind: Option<super::DetectedMediaKind>,
        #[serde(default)]
        is_youtube: bool,
        #[serde(default)]
        cookies: String,
    }

    pub(super) struct ActiveWebView {
        webview: WebView,
        _context: WebContext,
        sender: UnboundedSender<BrowserEvent>,
    }

    pub(super) struct PendingInit {
        pub(super) hwnd: isize,
        pub(super) data_dir: Option<PathBuf>,
        pub(super) sender: UnboundedSender<BrowserEvent>,
        pub(super) adblock: Arc<AtomicBool>,
        pub(super) blocked_count: Arc<AtomicU64>,
        pub(super) seed_cookies: Arc<Mutex<Vec<ym_engine::StoredCookie>>>,
    }

    thread_local! {
        static WEBVIEW: RefCell<Option<ActiveWebView>> = const { RefCell::new(None) };
        static PENDING_INIT: RefCell<Option<PendingInit>> = const { RefCell::new(None) };
        static PENDING_CLEAR_SITE_URL: RefCell<Option<String>> = const { RefCell::new(None) };
        #[cfg(target_os = "windows")]
        static WEBVIEW_HWND: Cell<isize> = const { Cell::new(0) };
    }

    const GAIA_SHARED_COOKIES: &[&str] = &[
        "SID",
        "HSID",
        "SSID",
        "APISID",
        "SAPISID",
        "SIDCC",
        "__Secure-1PSID",
        "__Secure-3PSID",
        "__Secure-1PAPISID",
        "__Secure-3PAPISID",
        "__Secure-1PSIDTS",
        "__Secure-3PSIDTS",
        "__Secure-1PSIDCC",
        "__Secure-3PSIDCC",
    ];

    const AUTH_CLEAR_NAMES: &[&str] = &[
        "SID",
        "HSID",
        "SSID",
        "APISID",
        "SAPISID",
        "LOGIN_INFO",
        "SIDCC",
        "OSID",
        "__Secure-OSID",
        "__Secure-1PSID",
        "__Secure-3PSID",
        "__Secure-1PAPISID",
        "__Secure-3PAPISID",
        "__Secure-1PSIDTS",
        "__Secure-3PSIDTS",
        "__Secure-1PSIDCC",
        "__Secure-3PSIDCC",
        "__Host-1PLSID",
        "__Host-3PLSID",
    ];

    const SYNC_URLS: &[(&str, &str)] = &[
        ("https://www.youtube.com/", "youtube.com"),
        ("https://www.google.com/", "google.com"),
        ("https://accounts.google.com/", "accounts.google.com"),
        ("https://gemini.google.com/", "gemini.google.com"),
        ("https://aistudio.google.com/", "aistudio.google.com"),
        ("https://mail.google.com/", "mail.google.com"),
    ];

    #[allow(clippy::too_many_arguments)]
    fn build_wry_cookie(
        name: String,
        value: String,
        domain: String,
        host_only: bool,
        path: String,
        secure: bool,
        http_only: bool,
        expires_at_secs: Option<i64>,
    ) -> Option<WryCookie<'static>> {
        let clean_domain = domain.trim().trim_start_matches('.');
        if name.trim().is_empty() || clean_domain.is_empty() {
            return None;
        }
        let is_host_prefix = name.starts_with("__Host-");
        let is_secure_prefix = name.starts_with("__Secure-") || is_host_prefix;
        let final_domain = if is_host_prefix || host_only {
            clean_domain.to_owned()
        } else {
            format!(".{clean_domain}")
        };
        let final_path = if is_host_prefix || path.trim().is_empty() {
            "/".to_owned()
        } else {
            path
        };
        let mut builder = WryCookie::build((name, value))
            .domain(final_domain)
            .path(final_path)
            .secure(secure || is_secure_prefix)
            .http_only(http_only);
        if let Some(secs) = expires_at_secs
            && let Ok(dt) = OffsetDateTime::from_unix_timestamp(secs)
        {
            builder = builder.expires(dt);
        }
        Some(builder.build())
    }

    fn to_wry_cookies(stored: &[ym_engine::StoredCookie]) -> Vec<WryCookie<'static>> {
        let mut out = Vec::with_capacity(stored.len() + 16);
        let mut yt_present = HashSet::<String>::new();
        let mut google_present = HashSet::<String>::new();

        for c in stored {
            let dom = c.domain.trim().trim_start_matches('.').to_ascii_lowercase();
            if dom == "youtube.com" || dom.ends_with(".youtube.com") {
                yt_present.insert(c.name.clone());
            } else if dom == "google.com" || dom.ends_with(".google.com") {
                google_present.insert(c.name.clone());
            }
            if let Some(cookie) = build_wry_cookie(
                c.name.clone(),
                c.value.clone(),
                c.domain.clone(),
                c.host_only,
                c.path.clone(),
                c.secure,
                c.http_only,
                c.expires_at_secs,
            ) {
                out.push(cookie);
            }
        }

        let mut mirrored_keys = HashSet::<(String, &'static str)>::new();
        for c in stored {
            if c.value.is_empty() || !GAIA_SHARED_COOKIES.contains(&c.name.as_str()) {
                continue;
            }
            let dom = c.domain.trim().trim_start_matches('.').to_ascii_lowercase();
            let target_domain = if (dom == "youtube.com" || dom.ends_with(".youtube.com"))
                && !google_present.contains(&c.name)
            {
                Some("google.com")
            } else if (dom == "google.com" || dom.ends_with(".google.com"))
                && !yt_present.contains(&c.name)
            {
                Some("youtube.com")
            } else {
                None
            };
            if let Some(target) = target_domain
                && mirrored_keys.insert((c.name.clone(), target))
                && let Some(cookie) = build_wry_cookie(
                    c.name.clone(),
                    c.value.clone(),
                    target.to_owned(),
                    false,
                    "/".to_owned(),
                    c.secure || c.name.starts_with("__Secure-"),
                    c.http_only,
                    c.expires_at_secs,
                )
            {
                out.push(cookie);
            }
        }
        out
    }

    fn apply_cookies_on_webview(wv: &WebView, stored: &[ym_engine::StoredCookie]) {
        for cookie in to_wry_cookies(stored) {
            let _ = wv.set_cookie(&cookie);
        }
    }

    fn collect_auth_cookies(wv: &WebView) -> Vec<ym_signin::SessionCookie> {
        let mut seen = HashSet::<(String, String, String)>::new();
        let mut collected = Vec::new();
        for &(url, fallback_domain) in SYNC_URLS {
            let Ok(list) = wv.cookies_for_url(url) else {
                continue;
            };
            for cookie in list {
                let name = cookie.name().to_owned();
                let value = cookie.value().to_owned();
                if name.is_empty() || value.is_empty() {
                    continue;
                }
                let domain = cookie
                    .domain()
                    .map(|d| d.trim().trim_start_matches('.').to_owned())
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| fallback_domain.to_owned());
                let path = cookie
                    .path()
                    .map(|p| p.trim().to_owned())
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| "/".to_owned());
                if !seen.insert((domain.clone(), name.clone(), path.clone())) {
                    continue;
                }
                let expires_at = cookie
                    .expires_datetime()
                    .map(|dt| (dt.unix_timestamp_nanos() / 1_000_000) as i64);
                collected.push(ym_signin::SessionCookie {
                    name,
                    value,
                    domain,
                    path,
                    secure: cookie.secure().unwrap_or(false)
                        || cookie.name().starts_with("__Secure-")
                        || cookie.name().starts_with("__Host-"),
                    http_only: cookie.http_only().unwrap_or(false),
                    expires_at,
                });
            }
        }
        collected
    }

    fn clear_auth_cookies(wv: &WebView) {
        for &(url, fallback_domain) in SYNC_URLS {
            let Ok(list) = wv.cookies_for_url(url) else {
                continue;
            };
            for cookie in list {
                let name = cookie.name();
                if !AUTH_CLEAR_NAMES.contains(&name)
                    && !name.starts_with("__Secure-1P")
                    && !name.starts_with("__Secure-3P")
                {
                    continue;
                }
                let domain = cookie
                    .domain()
                    .map(str::to_owned)
                    .filter(|d| !d.trim().is_empty())
                    .unwrap_or_else(|| fallback_domain.to_owned());
                let path = cookie
                    .path()
                    .map(str::to_owned)
                    .filter(|p| !p.trim().is_empty())
                    .unwrap_or_else(|| "/".to_owned());
                let expired = WryCookie::build((name.to_owned(), String::new()))
                    .domain(domain)
                    .path(path)
                    .secure(cookie.secure().unwrap_or(false) || name.starts_with("__Secure-") || name.starts_with("__Host-"))
                    .http_only(cookie.http_only().unwrap_or(false))
                    .expires(OffsetDateTime::UNIX_EPOCH)
                    .build();
                let _ = wv.set_cookie(&expired);
            }
        }
    }

    fn clear_cookies_for_url(wv: &WebView, raw_url: &str) {
        let Ok(parsed) = url::Url::parse(raw_url.trim()) else {
            return;
        };
        let Some(host) = parsed.host_str() else {
            return;
        };
        let host_lower = host.to_ascii_lowercase();
        let scheme = parsed.scheme();
        if scheme != "http" && scheme != "https" {
            return;
        }
        let mut urls = vec![format!("{scheme}://{host_lower}/")];
        let parts: Vec<&str> = host_lower.split('.').collect();
        if parts.len() > 2 {
            let parent = parts[parts.len() - 2..].join(".");
            urls.push(format!("{scheme}://{parent}/"));
        }
        let mut seen = HashSet::<(String, String, String)>::new();
        for target_url in &urls {
            let Ok(list) = wv.cookies_for_url(target_url) else {
                continue;
            };
            for cookie in list {
                let name = cookie.name().to_owned();
                let domain = cookie
                    .domain()
                    .map(|d| d.trim().to_owned())
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| host_lower.clone());
                let path = cookie
                    .path()
                    .map(|p| p.trim().to_owned())
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| "/".to_owned());
                if !seen.insert((name.clone(), domain.clone(), path.clone())) {
                    continue;
                }
                let expired = WryCookie::build((name.clone(), String::new()))
                    .domain(domain)
                    .path(path)
                    .secure(
                        cookie.secure().unwrap_or(false)
                            || name.starts_with("__Secure-")
                            || name.starts_with("__Host-"),
                    )
                    .http_only(cookie.http_only().unwrap_or(false))
                    .expires(OffsetDateTime::UNIX_EPOCH)
                    .build();
                let _ = wv.set_cookie(&expired);
            }
        }
        let _ = wv.evaluate_script(
            "try { localStorage.clear(); sessionStorage.clear(); } catch (_) {}",
        );
        let _ = wv.reload();
    }

    struct RawParentHandle(RawWindowHandle);

    impl HasWindowHandle for RawParentHandle {
        fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
            // SAFETY: callers only pass a handle belonging to the live main window for the synchronous
            // duration of `WebViewBuilder::build_as_child`.
            Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(self.0) })
        }
    }

    fn is_auth_popup_url(raw: &str) -> bool {
        let Ok(parsed) = url::Url::parse(raw) else {
            return false;
        };
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return false;
        }
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        let path_query = format!(
            "{}{}",
            parsed.path().to_ascii_lowercase(),
            parsed
                .query()
                .map(|q| format!("?{}", q.to_ascii_lowercase()))
                .unwrap_or_default()
        );
        if host == "accounts.google.com"
            || host.starts_with("accounts.google.")
            || host == "accounts.youtube.com"
            || host == "appleid.apple.com"
            || host == "login.microsoftonline.com"
            || host == "login.live.com"
            || host == "accounts.x.ai"
            || host.ends_with(".auth0.com")
            || (host == "github.com"
                && (path_query.starts_with("/login") || path_query.starts_with("/sessions")))
        {
            return true;
        }
        path_query.contains("/oauth")
            || path_query.contains("/gsi/")
            || path_query.contains("/signin")
            || path_query.contains("/login")
    }

    const FEDCM_DISABLE_SCRIPT: &str = r#"(() => {
  try {
    for (const key of ['IdentityCredential', 'IdentityProvider', 'IdentityUserInfo']) {
      if (key in window) {
        try { delete window[key]; } catch (_) {}
        if (key in window) {
          try {
            Object.defineProperty(window, key, {
              value: undefined,
              configurable: true,
              writable: true
            });
          } catch (_) {}
        }
      }
    }
    if (typeof CredentialsContainer !== 'undefined' && CredentialsContainer.prototype && typeof CredentialsContainer.prototype.get === 'function') {
      const origProtoGet = CredentialsContainer.prototype.get;
      CredentialsContainer.prototype.get = function(options) {
        if (options && typeof options === 'object' && ('identity' in options || options.identity)) {
          return Promise.reject(new DOMException('IdentityCredential is not supported', 'NotSupportedError'));
        }
        return origProtoGet.apply(this, arguments);
      };
    }
    if (navigator.credentials && typeof navigator.credentials.get === 'function') {
      const origGet = navigator.credentials.get.bind(navigator.credentials);
      navigator.credentials.get = function(options) {
        if (options && typeof options === 'object' && ('identity' in options || options.identity)) {
          return Promise.reject(new DOMException('IdentityCredential is not supported', 'NotSupportedError'));
        }
        return origGet(options);
      };
    }
  } catch (_) {}
})();"#;

    #[cfg(target_os = "windows")]
    fn disable_fedcm_in_preferences(data_dir: &std::path::Path) {
        let prefs_path = data_dir.join("EBWebView").join("Default").join("Preferences");
        if !prefs_path.is_file() {
            return;
        }
        let Ok(raw) = std::fs::read_to_string(&prefs_path) else {
            return;
        };
        let Ok(mut root) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return;
        };
        let Some(root_obj) = root.as_object_mut() else {
            return;
        };
        let profile = root_obj
            .entry("profile")
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
        let Some(profile_obj) = profile.as_object_mut() else {
            return;
        };
        let defaults = profile_obj
            .entry("default_content_setting_values")
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
        let Some(defaults_obj) = defaults.as_object_mut() else {
            return;
        };
        if defaults_obj.get("federated_identity_api").and_then(|v| v.as_i64()) == Some(2) {
            return;
        }
        defaults_obj.insert("federated_identity_api".to_owned(), serde_json::json!(2));
        if let Ok(updated) = serde_json::to_string(&root) {
            let _ = std::fs::write(&prefs_path, updated);
        }
    }

    pub(super) fn create_webview(
        raw_parent: RawWindowHandle,
        data_dir: Option<PathBuf>,
        sender: &UnboundedSender<BrowserEvent>,
        adblock: Arc<AtomicBool>,
        blocked_count: Arc<AtomicU64>,
        seed_cookies: Arc<Mutex<Vec<ym_engine::StoredCookie>>>,
    ) -> Result<(), String> {
        if let Some(dir) = &data_dir {
            let _ = std::fs::create_dir_all(dir);
            #[cfg(target_os = "windows")]
            disable_fedcm_in_preferences(dir);
        }
        let mut context = WebContext::new(data_dir);
        let nav_start = sender.clone();
        let nav_adblock = adblock.clone();
        let nav_blocked = blocked_count.clone();
        let new_win = sender.clone();
        let new_adblock = adblock.clone();
        let new_blocked = blocked_count.clone();
        let load_ev = sender.clone();
        let title_ev = sender.clone();
        let ipc_ev = sender.clone();
        let ipc_blocked = blocked_count;
        let init_script = format!(
            "{}\n{}\n{}",
            FEDCM_DISABLE_SCRIPT,
            crate::adblock::build_init_script(adblock.load(Ordering::Relaxed)),
            MEDIA_TRACKER_SCRIPT
        );

        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_url("about:blank")
            .with_visible(false)
            .with_bounds(Rect {
                position: PhysicalPosition::new(0i32, 0i32).into(),
                size: PhysicalSize::new(320u32, 240u32).into(),
            })
            .with_initialization_script(init_script)
            .with_ipc_handler(move |request| {
                let body = request.body().as_str();
                if body == "adblocked" {
                    ipc_blocked.fetch_add(1, Ordering::Relaxed);
                    let _ = ipc_ev.unbounded_send(BrowserEvent::AdBlocked);
                } else if let Some(url) = body.strip_prefix("url:") {
                    if url.starts_with("http://") || url.starts_with("https://") {
                        let _ = ipc_ev.unbounded_send(BrowserEvent::UrlChanged(url.to_owned()));
                    }
                } else if let Some(json) = body.strip_prefix("media:") {
                    let convert = |item: MediaItemPayload| -> Option<DetectedMedia> {
                        let url = item.url.trim();
                        if url.is_empty() || (!url.starts_with("http://") && !url.starts_with("https://")) {
                            return None;
                        }
                        let kind = item.kind.unwrap_or(if item.is_youtube {
                            super::DetectedMediaKind::YouTube
                        } else {
                            super::DetectedMediaKind::Direct
                        });
                        Some(DetectedMedia {
                            url: url.to_owned(),
                            title: item.title.trim().to_owned(),
                            kind,
                            cookies: item.cookies,
                        })
                    };
                    let streams = serde_json::from_str::<MediaPayload>(json)
                        .map(|payload| {
                            if !payload.streams.is_empty() {
                                payload.streams.into_iter().filter_map(convert).collect::<Vec<_>>()
                            } else {
                                convert(MediaItemPayload {
                                    url: payload.url,
                                    title: payload.title,
                                    kind: payload.kind,
                                    is_youtube: payload.is_youtube,
                                    cookies: payload.cookies,
                                })
                                .into_iter()
                                .collect()
                            }
                        })
                        .unwrap_or_default();
                    let _ = ipc_ev.unbounded_send(BrowserEvent::MediaDetected(streams));
                }
            })
            .with_navigation_handler(move |url| {
                if nav_adblock.load(Ordering::Relaxed) && crate::adblock::is_ad_url(&url) {
                    nav_blocked.fetch_add(1, Ordering::Relaxed);
                    let _ = nav_start.unbounded_send(BrowserEvent::AdBlocked);
                    return false;
                }
                let allowed = url.starts_with("http://")
                    || url.starts_with("https://")
                    || url == "about:blank"
                    || url.starts_with("data:")
                    || url.starts_with("blob:");
                if allowed && url != "about:blank" {
                    let _ = nav_start.unbounded_send(BrowserEvent::LoadStarted(url));
                }
                allowed
            })
            .with_new_window_req_handler(move |url, features| {
                if new_adblock.load(Ordering::Relaxed) && crate::adblock::is_ad_url(&url) {
                    new_blocked.fetch_add(1, Ordering::Relaxed);
                    let _ = new_win.unbounded_send(BrowserEvent::AdBlocked);
                    return NewWindowResponse::Deny;
                }
                if is_auth_popup_url(&url) || (url == "about:blank" && features.size.is_some()) {
                    return NewWindowResponse::Allow;
                }
                if new_adblock.load(Ordering::Relaxed)
                    && (url == "about:blank"
                        || (!url.starts_with("http://") && !url.starts_with("https://")))
                {
                    new_blocked.fetch_add(1, Ordering::Relaxed);
                    let _ = new_win.unbounded_send(BrowserEvent::AdBlocked);
                    return NewWindowResponse::Deny;
                }
                if url.starts_with("http://") || url.starts_with("https://") {
                    let _ = new_win.unbounded_send(BrowserEvent::NewWindow(url));
                }
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |event, url| {
                if url == "about:blank" {
                    return;
                }
                match event {
                    PageLoadEvent::Started => {
                        let _ = load_ev.unbounded_send(BrowserEvent::LoadStarted(url));
                    }
                    PageLoadEvent::Finished => {
                        let _ = load_ev.unbounded_send(BrowserEvent::LoadFinished(url));
                    }
                }
            })
            .with_document_title_changed_handler(move |title| {
                let _ = title_ev.unbounded_send(BrowserEvent::TitleChanged(title));
            });

        #[cfg(target_os = "windows")]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            builder.with_additional_browser_args(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,FedCm,FedCmWithoutWellKnownEnforcement,FedCmAuthz,TrackingProtection3pcd --autoplay-policy=no-user-gesture-required --dns-over-https-mode=secure --dns-over-https-templates=https://dns.google/dns-query{?dns}",
            )
        };

        let parent = RawParentHandle(raw_parent);
        let webview = builder.build_as_child(&parent).map_err(|err| err.to_string())?;
        if let Ok(cookies) = seed_cookies.lock()
            && !cookies.is_empty()
        {
            apply_cookies_on_webview(&webview, &cookies);
        }
        WEBVIEW.with(|slot| {
            *slot.borrow_mut() = Some(ActiveWebView {
                webview,
                _context: context,
                sender: sender.clone(),
            });
        });
        Ok(())
    }

    pub(super) fn with_webview<R>(f: impl FnOnce(&WebView) -> R) -> Option<R> {
        WEBVIEW.with(|slot| slot.borrow().as_ref().map(|active| f(&active.webview)))
    }

    pub(super) fn apply_seed_cookies(stored: &[ym_engine::StoredCookie]) {
        if stored.is_empty() {
            return;
        }
        with_webview(|wv| apply_cookies_on_webview(wv, stored));
    }

    pub(super) fn clear_webview() {
        PENDING_INIT.with(|slot| {
            slot.borrow_mut().take();
        });
        WEBVIEW.with(|slot| {
            slot.borrow_mut().take();
        });
        #[cfg(target_os = "windows")]
        WEBVIEW_HWND.with(|slot| slot.set(0));
    }

    #[cfg(target_os = "windows")]
    const WM_CREATE_WEBVIEW: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 0x42;
    #[cfg(target_os = "windows")]
    const WM_SYNC_COOKIES: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 0x43;
    #[cfg(target_os = "windows")]
    const WM_CLEAR_COOKIES: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 0x44;
    #[cfg(target_os = "windows")]
    const WM_CLEAR_SITE_COOKIES: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 0x45;

    #[cfg(target_os = "windows")]
    pub(super) fn schedule_init(
        window: &gpui_kit::Window,
        data_dir: Option<PathBuf>,
        sender: UnboundedSender<BrowserEvent>,
        adblock: Arc<AtomicBool>,
        blocked_count: Arc<AtomicU64>,
        seed_cookies: Arc<Mutex<Vec<ym_engine::StoredCookie>>>,
    ) -> Result<(), String> {
        use std::sync::atomic::{AtomicBool, Ordering};
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::Shell::SetWindowSubclass;
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

        const BROWSER_SUBCLASS: usize = 2;
        static SUBCLASSED: AtomicBool = AtomicBool::new(false);

        let hwnd_ptr = crate::desktop::window_hwnd(window).ok_or_else(|| "missing HWND".to_owned())?;
        let hwnd = HWND(hwnd_ptr);
        WEBVIEW_HWND.with(|slot| slot.set(hwnd_ptr as isize));
        PENDING_INIT.with(|slot| {
            *slot.borrow_mut() = Some(PendingInit {
                hwnd: hwnd_ptr as isize,
                data_dir,
                sender: sender.clone(),
                adblock,
                blocked_count,
                seed_cookies,
            });
        });

        if !SUBCLASSED.swap(true, Ordering::AcqRel) {
            // SAFETY: `hwnd` is GPUI's live top-level window on the UI thread; subclass id 2 does not
            // collide with `desktop.rs`'s id 1, and `browser_subclass` removes itself on `WM_NCDESTROY`.
            let installed = unsafe { SetWindowSubclass(hwnd, Some(browser_subclass), BROWSER_SUBCLASS, 0) }.as_bool();
            if !installed {
                SUBCLASSED.store(false, Ordering::Release);
                return Err("SetWindowSubclass failed".to_owned());
            }
        }

        // SAFETY: `hwnd` is a live window on this thread; posting `WM_CREATE_WEBVIEW` defers creation
        // until the top-level message loop runs without any GPUI `AppCell` borrow held.
        unsafe { PostMessageW(Some(hwnd), WM_CREATE_WEBVIEW, WPARAM(0), LPARAM(0)) }
            .map_err(|err| err.to_string())?;
        Ok(())
    }

    #[cfg(target_os = "windows")]
    pub(super) fn request_cookie_sync() {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

        let raw = WEBVIEW_HWND.with(|slot| slot.get());
        if raw != 0 {
            let hwnd = HWND(raw as *mut std::ffi::c_void);
            // SAFETY: `hwnd` is the live subclassed top-level window; posting defers cookie extraction
            // to the top-level message loop so WebView2 COM calls never re-enter GPUI borrows.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_SYNC_COOKIES, WPARAM(0), LPARAM(0)) };
        }
    }

    #[cfg(target_os = "windows")]
    pub(super) fn request_clear_cookies() {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

        let raw = WEBVIEW_HWND.with(|slot| slot.get());
        if raw != 0 {
            let hwnd = HWND(raw as *mut std::ffi::c_void);
            // SAFETY: `hwnd` is the live subclassed top-level window; posting defers cookie clearing
            // to the top-level message loop so WebView2 COM calls never re-enter GPUI borrows.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_CLEAR_COOKIES, WPARAM(0), LPARAM(0)) };
        }
    }

    #[cfg(target_os = "windows")]
    pub(super) fn request_clear_site_cookies(url: String) {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

        PENDING_CLEAR_SITE_URL.with(|slot| {
            *slot.borrow_mut() = Some(url);
        });
        let raw = WEBVIEW_HWND.with(|slot| slot.get());
        if raw != 0 {
            let hwnd = HWND(raw as *mut std::ffi::c_void);
            let _ = unsafe { PostMessageW(Some(hwnd), WM_CLEAR_SITE_COOKIES, WPARAM(0), LPARAM(0)) };
        }
    }

    #[cfg(target_os = "windows")]
    unsafe extern "system" fn browser_subclass(
        hwnd: windows::Win32::Foundation::HWND,
        message: u32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
        subclass: usize,
        _data: usize,
    ) -> windows::Win32::Foundation::LRESULT {
        use std::num::NonZeroIsize;
        use windows::Win32::Foundation::LRESULT;
        use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
        use windows::Win32::UI::WindowsAndMessaging::WM_NCDESTROY;

        if message == WM_CREATE_WEBVIEW {
            let _ = std::panic::catch_unwind(|| {
                let pending = PENDING_INIT.with(|slot| slot.borrow_mut().take());
                if let Some(init) = pending {
                    let outcome = match NonZeroIsize::new(init.hwnd) {
                        Some(non_zero) => {
                            let handle = raw_window_handle::Win32WindowHandle::new(non_zero);
                            create_webview(
                                RawWindowHandle::Win32(handle),
                                init.data_dir,
                                &init.sender,
                                init.adblock,
                                init.blocked_count,
                                init.seed_cookies,
                            )
                        }
                        None => Err("null HWND".to_owned()),
                    };
                    let _ = init.sender.unbounded_send(BrowserEvent::Ready(outcome));
                }
            });
            return LRESULT(0);
        }
        if message == WM_SYNC_COOKIES {
            let _ = std::panic::catch_unwind(|| {
                WEBVIEW.with(|slot| {
                    if let Some(active) = slot.borrow().as_ref() {
                        let cookies = collect_auth_cookies(&active.webview);
                        if !cookies.is_empty() {
                            let _ = active.sender.unbounded_send(BrowserEvent::CookiesCaptured(cookies));
                        }
                    }
                });
            });
            return LRESULT(0);
        }
        if message == WM_CLEAR_COOKIES {
            let _ = std::panic::catch_unwind(|| {
                with_webview(clear_auth_cookies);
            });
            return LRESULT(0);
        }
        if message == WM_CLEAR_SITE_COOKIES {
            let _ = std::panic::catch_unwind(|| {
                let target = PENDING_CLEAR_SITE_URL.with(|slot| slot.borrow_mut().take());
                if let Some(url) = target {
                    with_webview(|wv| clear_cookies_for_url(wv, &url));
                }
            });
            return LRESULT(0);
        }
        if message == WM_NCDESTROY {
            clear_webview();
            // SAFETY: window is destroying on its owning thread; uninstall subclass before teardown.
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(browser_subclass), subclass) };
        }
        // SAFETY: forward all other messages with the arguments received from Windows.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn schedule_init(
        window: &gpui_kit::Window,
        data_dir: Option<PathBuf>,
        sender: UnboundedSender<BrowserEvent>,
        adblock: Arc<AtomicBool>,
        blocked_count: Arc<AtomicU64>,
        seed_cookies: Arc<Mutex<Vec<ym_engine::StoredCookie>>>,
    ) -> Result<(), String> {
        let handle = HasWindowHandle::window_handle(window).map_err(|err| err.to_string())?;
        let outcome = create_webview(handle.as_raw(), data_dir, &sender, adblock, blocked_count, seed_cookies);
        let _ = sender.unbounded_send(BrowserEvent::Ready(outcome));
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub(super) fn request_cookie_sync() {
        WEBVIEW.with(|slot| {
            if let Some(active) = slot.borrow().as_ref() {
                let cookies = collect_auth_cookies(&active.webview);
                if !cookies.is_empty() {
                    let _ = active.sender.unbounded_send(BrowserEvent::CookiesCaptured(cookies));
                }
            }
        });
    }

    #[cfg(target_os = "macos")]
    pub(super) fn request_clear_cookies() {
        with_webview(clear_auth_cookies);
    }

    #[cfg(target_os = "macos")]
    pub(super) fn request_clear_site_cookies(url: String) {
        with_webview(|wv| clear_cookies_for_url(wv, &url));
    }

    pub(super) fn set_bounds(origin_x: i32, origin_y: i32, width: u32, height: u32) {
        with_webview(|wv| {
            let _ = wv.set_bounds(Rect {
                position: PhysicalPosition::new(origin_x, origin_y).into(),
                size: PhysicalSize::new(width.max(1), height.max(1)).into(),
            });
        });
    }

    pub(super) fn set_visible(visible: bool) {
        with_webview(|wv| {
            let _ = wv.set_visible(visible);
            if !visible {
                let _ = wv.focus_parent();
            }
        });
    }

    pub(super) fn load_url(url: &str) {
        with_webview(|wv| {
            let _ = wv.load_url(url);
        });
    }

    pub(super) fn reload() {
        with_webview(|wv| {
            let _ = wv.reload();
        });
    }

    pub(super) fn go_back() {
        with_webview(|wv| {
            let _ = wv.go_back();
        });
    }

    pub(super) fn go_forward() {
        with_webview(|wv| {
            let _ = wv.go_forward();
        });
    }

    pub(super) fn history_flags() -> (bool, bool) {
        with_webview(|wv| (wv.can_go_back().unwrap_or(false), wv.can_go_forward().unwrap_or(false)))
            .unwrap_or((false, false))
    }

    pub(super) fn eval_script(js: &str) {
        with_webview(|wv| {
            let _ = wv.evaluate_script(js);
        });
    }

    const MEDIA_TRACKER_SCRIPT: &str = r#"(() => {
  if (window.__ymTrackerInstalled) return;
  window.__ymTrackerInstalled = true;

  const isTopFrame = (() => {
    try { return window === window.top; } catch (_) { return false; }
  })();

  let lastUrl = '';
  let lastPageKey = '';
  let lastMediaSig = '';
  let capturedStreams = [];

  function send(msg) {
    try {
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        window.ipc.postMessage(msg);
      }
    } catch (_) {}
  }

  function cleanTitle(raw) {
    return (raw || '')
      .replace(/\s*-\s*YouTube Music$/i, '')
      .replace(/\s*-\s*YouTube$/i, '')
      .trim();
  }

  function extractYtWatchUrl(rawUrl) {
    if (!rawUrl || typeof rawUrl !== 'string') return null;
    try {
      const u = new URL(rawUrl, window.location.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
      const host = u.hostname.toLowerCase();
      if ((host === 'google.com' || host.startsWith('www.google.') || host.includes('.google.')) && u.pathname === '/url') {
        const inner = u.searchParams.get('q') || u.searchParams.get('url');
        if (inner && (inner.startsWith('http://') || inner.startsWith('https://'))) {
          return extractYtWatchUrl(inner);
        }
      }
      if (host === 'youtu.be') {
        const id = u.pathname.replace(/^\/+/, '').split('/')[0];
        if (/^[A-Za-z0-9_-]{11}$/.test(id)) {
          return 'https://www.youtube.com/watch?v=' + id;
        }
      }
      if (
        host === 'youtube.com' ||
        host.endsWith('.youtube.com') ||
        host === 'youtube-nocookie.com' ||
        host.endsWith('.youtube-nocookie.com')
      ) {
        const parts = u.pathname.split('/').filter(Boolean);
        let id = null;
        if (parts[0] === 'watch') {
          id = u.searchParams.get('v');
        } else if (
          parts[0] === 'shorts' ||
          parts[0] === 'live' ||
          parts[0] === 'embed' ||
          parts[0] === 'v'
        ) {
          id = parts[1];
        }
        if (id && /^[A-Za-z0-9_-]{11}$/.test(id)) {
          return u.origin + '/watch?v=' + id;
        }
      }
    } catch (_) {}
    return null;
  }

  function currentPageYtTitle() {
    const selectors = [
      'ytmusic-player-bar .title',
      'h1.ytd-watch-metadata yt-formatted-string',
      'h1.ytd-video-primary-info-renderer yt-formatted-string',
      '#movie_player a.ytp-title-link',
      '.slim-video-information-title'
    ];
    for (let i = 0; i < selectors.length; i++) {
      const el = document.querySelector(selectors[i]);
      const txt = el && el.textContent ? el.textContent.trim() : '';
      if (txt) return cleanTitle(txt);
    }
    return cleanTitle(document.title);
  }

  function resetIfNavigated() {
    const u = window.location.href.split('#')[0];
    if (lastPageKey && lastPageKey !== u) {
      capturedStreams = [];
    }
    lastPageKey = u;
  }

  function classifyStreamUrl(rawUrl, contentType) {
    if (!rawUrl || typeof rawUrl !== 'string') return null;
    if (rawUrl.startsWith('blob:') || rawUrl.startsWith('data:')) return null;
    try {
      const u = new URL(rawUrl, window.location.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
      const host = u.hostname.toLowerCase();
      if (
        host === 'googlevideo.com' ||
        host.endsWith('.googlevideo.com') ||
        host.includes('doubleclick.') ||
        host.includes('googlesyndication.')
      ) {
        return null;
      }
      const lowerPath = u.pathname.toLowerCase();
      const lowerHref = u.href.toLowerCase();
      const ct = (contentType || '').toLowerCase();

      if (/\.(ts|m4s|cmfv|cmfa|vtt|srt|key|png|jpe?g|webp|gif|svg|woff2?|css|js)(\?|$)/i.test(lowerPath) &&
          !ct.includes('mpegurl') && !ct.includes('dash+xml')) {
        return null;
      }

      if (ct.includes('mpegurl') || /\.m3u8($|[?#&])/i.test(lowerHref)) {
        let score = 90;
        if (/master|playlist|index|manifest/i.test(lowerPath)) score += 20;
        if (/chunklist|variant/i.test(lowerPath)) score -= 10;
        if (/audio|subtitle|caption|vtt/i.test(lowerPath) && !/video/i.test(lowerPath)) score -= 25;
        return { url: u.href, kind: 'hls', score };
      }

      if (ct.includes('dash+xml') || /\.mpd($|[?#&])/i.test(lowerHref)) {
        return { url: u.href, kind: 'dash', score: 75 };
      }

      if (ct.startsWith('video/') || /\.(mp4|m4v|webm|mov|mkv)($|[?#&])/i.test(lowerPath)) {
        if (u.searchParams.has('bytestart') || u.searchParams.has('range')) return null;
        return { url: u.href, kind: 'direct', score: 80 };
      }

      if (ct.startsWith('audio/') || /\.(mp3|m4a|aac|ogg|opus)($|[?#&])/i.test(lowerPath)) {
        return { url: u.href, kind: 'direct', score: 65 };
      }
    } catch (_) {}
    return null;
  }

  function addCandidate(candidate, titleHint) {
    if (!candidate) return;
    resetIfNavigated();
    if (!isTopFrame) {
      try {
        window.top.postMessage({
          __ymChildStream: {
            url: candidate.url,
            kind: candidate.kind,
            score: candidate.score,
            title: cleanTitle(titleHint || document.title)
          }
        }, '*');
      } catch (_) {}
      return;
    }
    const existing = capturedStreams.find((item) => item.url === candidate.url);
    if (existing) {
      existing.score = Math.max(existing.score, candidate.score);
      existing.seenAt = Date.now();
    } else {
      capturedStreams.push({
        url: candidate.url,
        kind: candidate.kind,
        score: candidate.score,
        title: titleHint ? cleanTitle(titleHint) : '',
        seenAt: Date.now()
      });
      if (capturedStreams.length > 30) {
        capturedStreams.shift();
      }
    }
  }

  function sniffBodyMagic(rawUrl, text) {
    if (!text || typeof text !== 'string') return null;
    const head = text.slice(0, 1024).trimStart();
    if (head.startsWith('#EXTM3U')) {
      return classifyStreamUrl(rawUrl, 'application/vnd.apple.mpegurl') || { url: rawUrl, kind: 'hls', score: 95 };
    }
    if (head.startsWith('<MPD') || (head.startsWith('<?xml') && head.includes('<MPD'))) {
      return classifyStreamUrl(rawUrl, 'application/dash+xml') || { url: rawUrl, kind: 'dash', score: 80 };
    }
    return null;
  }

  function looksLikeManifestCandidate(rawUrl, ct) {
    const c = (ct || '').toLowerCase();
    if (c.includes('mpegurl') || c.includes('dash+xml') || c.includes('text/plain') || c.includes('octet-stream') || c === '') {
      const u = (rawUrl || '').toLowerCase();
      if (/\.(png|jpe?g|webp|gif|svg|css|js|woff2?|ts|m4s|mp4|webm)(\?|$)/i.test(u)) return false;
      return c.includes('mpegurl') || c.includes('dash+xml') || /m3u8|hls|mpd|dash|manifest|playlist|master|stream/i.test(u);
    }
    return false;
  }

  function recordNetworkCandidate(rawUrl, contentType) {
    const candidate = classifyStreamUrl(rawUrl, contentType);
    if (candidate) {
      addCandidate(candidate, '');
      setTimeout(scanMedia, 40);
      return true;
    }
    return false;
  }

  try {
    if (typeof performance !== 'undefined' && typeof performance.setResourceTimingBufferSize === 'function') {
      performance.setResourceTimingBufferSize(2000);
    }
    if (typeof PerformanceObserver === 'function') {
      const obs = new PerformanceObserver((list) => {
        try {
          const entries = list.getEntries();
          for (let i = 0; i < entries.length; i++) {
            const name = entries[i] && entries[i].name;
            if (name) {
              const candidate = classifyStreamUrl(name, '');
              if (candidate) {
                addCandidate(candidate, '');
                setTimeout(scanMedia, 40);
              }
            }
          }
        } catch (_) {}
      });
      obs.observe({ type: 'resource', buffered: true });
    }
  } catch (_) {}

  try {
    const prevFetch = window.fetch;
    if (typeof prevFetch === 'function') {
      window.fetch = function(input, init) {
        const reqUrl = typeof input === 'string' ? input : (input && input.url ? input.url : '');
        const p = prevFetch.apply(this, arguments);
        try {
          p.then((res) => {
            if (res && res.ok) {
              const finalUrl = res.url || reqUrl;
              const ct = (res.headers && res.headers.get('content-type')) || '';
              if (!recordNetworkCandidate(finalUrl, ct) && looksLikeManifestCandidate(finalUrl, ct)) {
                try {
                  res.clone().text().then((txt) => {
                    const magic = sniffBodyMagic(finalUrl, txt);
                    if (magic) {
                      addCandidate(magic, '');
                      setTimeout(scanMedia, 40);
                    }
                  }).catch(() => {});
                } catch (_) {}
              }
            }
          }).catch(() => {});
        } catch (_) {}
        return p;
      };
    }
  } catch (_) {}

  try {
    const origXhrOpen = XMLHttpRequest.prototype.open;
    const origXhrSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function(method, url) {
      try {
        this.__ymReqUrl = url ? String(url) : '';
      } catch (_) {}
      return origXhrOpen.apply(this, arguments);
    };
    XMLHttpRequest.prototype.send = function() {
      try {
        if (!this.__ymStreamHooked) {
          this.__ymStreamHooked = true;
          this.addEventListener('load', () => {
            try {
              if (this.status >= 200 && this.status < 300) {
                const finalUrl = this.responseURL || this.__ymReqUrl || '';
                const ct = this.getResponseHeader('content-type') || '';
                if (!recordNetworkCandidate(finalUrl, ct) && (this.responseType === '' || this.responseType === 'text')) {
                  const magic = sniffBodyMagic(finalUrl, this.responseText || '');
                  if (magic) {
                    addCandidate(magic, '');
                    setTimeout(scanMedia, 40);
                  }
                }
              }
            } catch (_) {}
          });
        }
      } catch (_) {}
      return origXhrSend.apply(this, arguments);
    };
  } catch (_) {}

  if (isTopFrame) {
    window.addEventListener('message', (ev) => {
      try {
        if (ev && ev.data && ev.data.__ymChildStream) {
          const item = ev.data.__ymChildStream;
          if (item && typeof item.url === 'string' && typeof item.kind === 'string') {
            addCandidate({ url: item.url, kind: item.kind, score: Number(item.score) || 70 }, item.title || '');
            setTimeout(scanMedia, 40);
          }
        }
      } catch (_) {}
    });
  }

  function scanPerformanceResources() {
    try {
      if (!performance || typeof performance.getEntriesByType !== 'function') return;
      const entries = performance.getEntriesByType('resource');
      for (let i = 0; i < entries.length; i++) {
        const name = entries[i] && entries[i].name;
        if (name) {
          const candidate = classifyStreamUrl(name, '');
          if (candidate) addCandidate(candidate, '');
        }
      }
    } catch (_) {}
  }

  function safeCookies() {
    try { return document.cookie || ''; } catch (_) { return ''; }
  }

  function collectMediaElements(root, out) {
    try {
      const nodes = root.querySelectorAll('video, audio');
      for (let i = 0; i < nodes.length; i++) out.push(nodes[i]);
      const all = root.querySelectorAll('*');
      for (let i = 0; i < all.length; i++) {
        if (all[i].shadowRoot) collectMediaElements(all[i].shadowRoot, out);
      }
    } catch (_) {}
  }

  function detectStreams() {
    const href = window.location.href;
    const result = [];
    const seen = new Set();
    const pushStream = (item) => {
      if (!item || !item.url || seen.has(item.url)) return;
      seen.add(item.url);
      result.push(item);
    };

    const directYt = extractYtWatchUrl(href);
    if (directYt) {
      pushStream({
        url: directYt,
        title: currentPageYtTitle(),
        kind: 'youtube',
        cookies: ''
      });
      return result;
    }

    const host = (window.location.hostname || '').toLowerCase();
    const onYtSite = host === 'youtube.com' || host.endsWith('.youtube.com');
    const player = document.querySelector('#movie_player');
    const playingAd = !!(player && (player.classList.contains('ad-showing') || player.classList.contains('ad-interrupting')));

    if (onYtSite && !playingAd) {
      const titleLink =
        document.querySelector('#movie_player a.ytp-title-link[href*="v="]') ||
        document.querySelector('ytmusic-player-bar a.ytp-title-link[href*="v="]');
      if (titleLink && titleLink.href) {
        const ytUrl = extractYtWatchUrl(titleLink.href);
        const video = (player && player.querySelector('video')) || document.querySelector('video');
        const hasLoaded = !!(video && (video.currentSrc || !video.paused || video.readyState > 0));
        if (ytUrl && (hasLoaded || document.querySelector('ytmusic-player-bar .title'))) {
          pushStream({
            url: ytUrl,
            title: currentPageYtTitle(),
            kind: 'youtube',
            cookies: ''
          });
          return result;
        }
      }
    }

    const iframes = document.querySelectorAll('iframe[src]');
    for (let i = 0; i < iframes.length; i++) {
      const frame = iframes[i];
      const rect = frame.getBoundingClientRect();
      if (rect.width >= 140 && rect.height >= 90) {
        const ytUrl = extractYtWatchUrl(frame.src);
        if (ytUrl) {
          pushStream({
            url: ytUrl,
            title: cleanTitle(frame.title || document.title),
            kind: 'youtube',
            cookies: ''
          });
        }
      }
    }

    const dialog = document.querySelector('[role="dialog"], g-lightbox, #video-viewer');
    if (dialog && dialog.offsetParent !== null) {
      const vidNode = dialog.querySelector('[data-vid]');
      const vid = vidNode && vidNode.getAttribute('data-vid');
      if (vid && /^[A-Za-z0-9_-]{11}$/.test(vid)) {
        pushStream({
          url: 'https://www.youtube.com/watch?v=' + vid,
          title: cleanTitle(document.title),
          kind: 'youtube',
          cookies: ''
        });
      }
      const links = dialog.querySelectorAll('a[href]');
      for (let i = 0; i < links.length; i++) {
        const ytUrl = extractYtWatchUrl(links[i].href);
        if (ytUrl) {
          pushStream({
            url: ytUrl,
            title: cleanTitle(links[i].textContent || document.title),
            kind: 'youtube',
            cookies: ''
          });
        }
      }
    }

    if (!onYtSite && !playingAd) {
      const cookies = safeCookies();
      const mediaEls = [];
      collectMediaElements(document, mediaEls);
      mediaEls.sort((a, b) => {
        const aPlaying = !a.paused && !a.ended ? 1 : 0;
        const bPlaying = !b.paused && !b.ended ? 1 : 0;
        if (aPlaying !== bPlaying) return bPlaying - aPlaying;
        const ar = a.getBoundingClientRect();
        const br = b.getBoundingClientRect();
        return br.width * br.height - ar.width * ar.height;
      });
      for (let i = 0; i < mediaEls.length; i++) {
        const el = mediaEls[i];
        const sourceEl = el.querySelector('source[src]');
        const src = el.currentSrc || el.src || (sourceEl && sourceEl.src) || '';
        if (!src || src.startsWith('blob:') || src.startsWith('data:')) continue;
        try {
          const u = new URL(src, href);
          if (u.protocol !== 'http:' && u.protocol !== 'https:') continue;
          if (u.hostname.endsWith('.googlevideo.com') || u.hostname === 'googlevideo.com') continue;
          const rect = el.getBoundingClientRect();
          const isAudio = el.tagName === 'AUDIO';
          const playerLike = el.controls || !el.muted || isAudio || (rect.width >= 200 && rect.height >= 120);
          if (playerLike && (el.readyState >= 1 || !el.paused || el.src)) {
            const candidate = classifyStreamUrl(u.href, '') || { url: u.href, kind: 'direct', score: 80 };
            pushStream({
              url: candidate.url,
              title: cleanTitle(el.getAttribute('title') || el.getAttribute('aria-label') || document.title),
              kind: candidate.kind,
              cookies
            });
          }
        } catch (_) {}
      }

      scanPerformanceResources();
      if (capturedStreams.length > 0) {
        const sorted = capturedStreams.slice().sort((a, b) => {
          if (b.score !== a.score) return b.score - a.score;
          return b.seenAt - a.seenAt;
        });
        for (let i = 0; i < sorted.length && result.length < 20; i++) {
          const item = sorted[i];
          pushStream({
            url: item.url,
            title: cleanTitle(document.title || item.title),
            kind: item.kind,
            cookies
          });
        }
      }
    }

    return result;
  }

  function reportUrl() {
    if (!isTopFrame) return;
    const href = window.location.href || '';
    if (href && href !== lastUrl && (href.startsWith('http://') || href.startsWith('https://'))) {
      lastUrl = href;
      send('url:' + href);
    }
  }

  function scanMedia() {
    resetIfNavigated();
    reportUrl();
    if (!isTopFrame) {
      scanPerformanceResources();
      return;
    }
    const streams = detectStreams();
    const sig = streams.length > 0 ? JSON.stringify({ streams }) : '';
    if (sig !== lastMediaSig) {
      lastMediaSig = sig;
      send('media:' + (sig || '{"streams":[]}'));
    }
  }

  window.__ymScanMedia = scanMedia;

  for (const method of ['pushState', 'replaceState']) {
    try {
      const orig = history[method];
      if (typeof orig === 'function') {
        history[method] = function() {
          const res = orig.apply(this, arguments);
          setTimeout(scanMedia, 50);
          return res;
        };
      }
    } catch (_) {}
  }

  window.addEventListener('popstate', () => setTimeout(scanMedia, 50));
  window.addEventListener('hashchange', () => setTimeout(scanMedia, 50));
  window.addEventListener('yt-navigate-finish', () => setTimeout(scanMedia, 120));
  document.addEventListener('play', () => setTimeout(scanMedia, 80), true);
  document.addEventListener('playing', () => setTimeout(scanMedia, 80), true);
  document.addEventListener('loadedmetadata', () => setTimeout(scanMedia, 80), true);
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => setTimeout(scanMedia, 120), { once: true });
  } else {
    setTimeout(scanMedia, 120);
  }
  setInterval(scanMedia, 1000);
})();"#;
}

pub struct BrowserHost {
    status: BrowserStatus,
    url: String,
    title: String,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    visible: bool,
    last_physical_bounds: Option<(i32, i32, u32, u32)>,
    adblock_enabled: Arc<AtomicBool>,
    blocked_count: Arc<AtomicU64>,
    seed_cookies: Arc<Mutex<Vec<ym_engine::StoredCookie>>>,
    detected_media: Option<DetectedMedia>,
    detected_streams: Vec<DetectedMedia>,
    pending_gemini_prompt: Option<String>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    sender: futures::channel::mpsc::UnboundedSender<BrowserEvent>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    receiver: Option<futures::channel::mpsc::UnboundedReceiver<BrowserEvent>>,
}

impl Default for BrowserHost {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserHost {
    pub fn new() -> Self {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let (sender, receiver) = futures::channel::mpsc::unbounded();
        Self {
            status: BrowserStatus::Idle,
            url: String::new(),
            title: String::new(),
            loading: false,
            can_go_back: false,
            can_go_forward: false,
            visible: false,
            last_physical_bounds: None,
            adblock_enabled: Arc::new(AtomicBool::new(true)),
            blocked_count: Arc::new(AtomicU64::new(0)),
            seed_cookies: Arc::new(Mutex::new(Vec::new())),
            detected_media: None,
            detected_streams: Vec::new(),
            pending_gemini_prompt: None,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            sender,
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            receiver: Some(receiver),
        }
    }

    pub fn set_seed_cookies(&mut self, cookies: Vec<ym_engine::StoredCookie>) {
        let auth_only: Vec<ym_engine::StoredCookie> = cookies
            .into_iter()
            .filter(|c| is_google_or_youtube_cookie_domain(&c.domain))
            .collect();
        if let Ok(mut slot) = self.seed_cookies.lock() {
            *slot = auth_only;
        }
    }

    pub fn import_cookies(&mut self, cookies: Vec<ym_engine::StoredCookie>) {
        if cookies.is_empty() {
            return;
        }
        if let Ok(mut slot) = self.seed_cookies.lock() {
            for incoming in &cookies {
                let incoming_dom = incoming.domain.trim_start_matches('.');
                slot.retain(|old| {
                    !(old.name == incoming.name
                        && old.path == incoming.path
                        && old.domain.trim_start_matches('.').eq_ignore_ascii_case(incoming_dom))
                });
                slot.push(incoming.clone());
            }
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            platform::apply_seed_cookies(&cookies);
        }
    }

    pub fn clear_google_cookies(&mut self) {
        if let Ok(mut slot) = self.seed_cookies.lock() {
            slot.clear();
        }
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            platform::request_clear_cookies();
        }
    }

    pub fn clear_site_cookies(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready && !self.url.is_empty() {
            self.loading = true;
            platform::request_clear_site_cookies(self.url.clone());
        }
    }

    pub fn sync_cookies_if_auth_site(&self, url: &str) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready && is_google_or_youtube_site(url) {
            platform::request_cookie_sync();
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let _ = url;
    }

    pub fn set_pending_gemini_prompt(&mut self, prompt: String) {
        let trimmed = prompt.trim().to_owned();
        if !trimmed.is_empty() {
            self.pending_gemini_prompt = Some(trimmed);
        }
    }

    pub fn detected_media(&self) -> Option<&DetectedMedia> {
        self.detected_media.as_ref()
    }

    pub fn detected_streams(&self) -> &[DetectedMedia] {
        &self.detected_streams
    }

    pub fn probe_media(&self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            platform::eval_script("window.__ymScanMedia && window.__ymScanMedia();");
        }
    }

    pub fn adblock_enabled(&self) -> bool {
        self.adblock_enabled.load(Ordering::Relaxed)
    }

    pub fn set_adblock_enabled(&mut self, enabled: bool) {
        self.adblock_enabled.store(enabled, Ordering::Relaxed);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            platform::eval_script(&format!(
                "window.__ymAdBlockSet && window.__ymAdBlockSet({enabled});"
            ));
        }
    }

    pub fn blocked_count(&self) -> u64 {
        self.blocked_count.load(Ordering::Relaxed)
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    pub fn take_receiver(&mut self) -> Option<futures::channel::mpsc::UnboundedReceiver<BrowserEvent>> {
        self.receiver.take()
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    pub fn take_receiver(&mut self) -> Option<futures::channel::mpsc::UnboundedReceiver<BrowserEvent>> {
        None
    }

    pub fn is_supported() -> bool {
        cfg!(any(target_os = "windows", target_os = "macos"))
    }

    pub fn status(&self) -> &BrowserStatus {
        &self.status
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn can_go_back(&self) -> bool {
        self.can_go_back
    }

    pub fn can_go_forward(&self) -> bool {
        self.can_go_forward
    }

    pub fn navigate(&mut self, url: String, data_dir: Option<PathBuf>, window: &Window) {
        self.url = url.clone();
        self.loading = true;
        self.detected_media = None;
        self.detected_streams.clear();

        #[cfg(any(target_os = "windows", target_os = "macos"))]
        match self.status {
            BrowserStatus::Ready => {
                platform::load_url(&url);
                self.refresh_history();
            }
            BrowserStatus::Idle | BrowserStatus::Failed(_) => {
                self.status = BrowserStatus::Starting;
                if let Err(err) = platform::schedule_init(
                    window,
                    data_dir,
                    self.sender.clone(),
                    self.adblock_enabled.clone(),
                    self.blocked_count.clone(),
                    self.seed_cookies.clone(),
                ) {
                    self.loading = false;
                    self.status = BrowserStatus::Failed(err);
                }
            }
            BrowserStatus::Starting => {
                // `url` is stored above and loaded as soon as `BrowserEvent::Ready(Ok(()))` arrives.
            }
        }

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let _ = (data_dir, window);
            self.loading = false;
            self.status = BrowserStatus::Failed("Embedded browser is supported on Windows and macOS".to_owned());
        }
    }

    pub fn handle_event(&mut self, event: BrowserEvent) -> Option<String> {
        match event {
            BrowserEvent::Ready(Ok(())) => {
                self.status = BrowserStatus::Ready;
                #[cfg(any(target_os = "windows", target_os = "macos"))]
                {
                    if !self.url.is_empty() {
                        platform::load_url(&self.url);
                    }
                    if let Some((x, y, w, h)) = self.last_physical_bounds {
                        platform::set_bounds(x, y, w, h);
                    }
                    platform::set_visible(self.visible);
                    self.refresh_history();
                }
                None
            }
            BrowserEvent::Ready(Err(err)) => {
                self.loading = false;
                self.status = BrowserStatus::Failed(err);
                None
            }
            BrowserEvent::LoadStarted(url) => {
                if self.url != url {
                    self.detected_media = None;
                    self.detected_streams.clear();
                }
                self.url = url.clone();
                self.loading = true;
                self.sync_adblock_in_page();
                self.refresh_history();
                Some(url)
            }
            BrowserEvent::LoadFinished(url) => {
                self.url = url.clone();
                self.loading = false;
                self.sync_adblock_in_page();
                self.try_inject_gemini_prompt(&url);
                self.probe_media();
                self.sync_cookies_if_auth_site(&url);
                self.refresh_history();
                Some(url)
            }
            BrowserEvent::TitleChanged(title) => {
                self.title = title;
                None
            }
            BrowserEvent::UrlChanged(url) => {
                self.url = url.clone();
                self.sync_adblock_in_page();
                self.refresh_history();
                Some(url)
            }
            BrowserEvent::NewWindow(url) => {
                self.detected_media = None;
                self.detected_streams.clear();
                self.url = url.clone();
                self.loading = true;
                #[cfg(any(target_os = "windows", target_os = "macos"))]
                platform::load_url(&url);
                Some(url)
            }
            BrowserEvent::AdBlocked => None,
            BrowserEvent::MediaDetected(streams) => {
                self.detected_media = streams.first().cloned();
                self.detected_streams = streams;
                None
            }
            BrowserEvent::CookiesCaptured(_) => None,
        }
    }

    fn sync_adblock_in_page(&self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            let enabled = self.adblock_enabled.load(Ordering::Relaxed);
            platform::eval_script(&format!(
                "window.__ymAdBlockSet && window.__ymAdBlockSet({enabled});"
            ));
        }
    }

    fn try_inject_gemini_prompt(&mut self, url: &str) {
        let Ok(parsed) = url::Url::parse(url) else {
            return;
        };
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        if host != "gemini.google.com" {
            return;
        }
        let Some(prompt) = self.pending_gemini_prompt.take() else {
            return;
        };
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            let encoded = serde_json::to_string(&prompt).unwrap_or_else(|_| "\"\"".to_owned());
            let script = format!(
                r#"(() => {{
  const text = {encoded};
  if (!text) return;
  let tries = 0;
  const timer = setInterval(() => {{
    tries++;
    const editor = document.querySelector('rich-textarea div[contenteditable="true"], div.ql-editor[contenteditable="true"], div[role="textbox"][contenteditable="true"], textarea');
    if (editor) {{
      clearInterval(timer);
      try {{
        editor.focus();
        if (editor.tagName === 'TEXTAREA') {{
          const setter = Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, 'value')?.set;
          if (setter) setter.call(editor, text);
          else editor.value = text;
          editor.dispatchEvent(new Event('input', {{ bubbles: true }}));
        }} else {{
          const sel = window.getSelection();
          const range = document.createRange();
          range.selectNodeContents(editor);
          sel.removeAllRanges();
          sel.addRange(range);
          if (!document.execCommand('insertText', false, text)) {{
            editor.textContent = text;
            editor.dispatchEvent(new InputEvent('input', {{ bubbles: true, inputType: 'insertText', data: text }}));
          }}
        }}
        setTimeout(() => {{
          const sendBtn = document.querySelector('button.send-button:not([disabled]), button[aria-label*="Send"]:not([disabled]), button[aria-label*="Gửi"]:not([disabled]), button[data-mat-icon-name="send"]:not([disabled])');
          if (sendBtn && sendBtn.getAttribute('aria-disabled') !== 'true') {{
            sendBtn.click();
          }}
        }}, 180);
      }} catch (_) {{}}
    }} else if (tries >= 24) {{
      clearInterval(timer);
    }}
  }}, 250);
}})();"#
            );
            platform::eval_script(&script);
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let _ = prompt;
    }

    pub fn place(&mut self, bounds: Bounds<Pixels>, scale_factor: f32, visible: bool) {
        let physical = (
            (f32::from(bounds.origin.x) * scale_factor).round() as i32,
            (f32::from(bounds.origin.y) * scale_factor).round() as i32,
            (f32::from(bounds.size.width) * scale_factor).round().max(1.) as u32,
            (f32::from(bounds.size.height) * scale_factor).round().max(1.) as u32,
        );
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            if self.status == BrowserStatus::Ready {
                if self.last_physical_bounds != Some(physical) {
                    platform::set_bounds(physical.0, physical.1, physical.2, physical.3);
                }
                if self.visible != visible {
                    platform::set_visible(visible);
                }
            }
        }
        self.last_physical_bounds = Some(physical);
        self.visible = visible;
    }

    pub fn hide(&mut self) {
        if !self.visible {
            return;
        }
        self.visible = false;
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            platform::set_visible(false);
        }
    }

    pub fn reload(&mut self) {
        self.loading = true;
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            platform::reload();
        }
    }

    pub fn go_back(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            platform::go_back();
            self.refresh_history();
        }
    }

    pub fn go_forward(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            platform::go_forward();
            self.refresh_history();
        }
    }

    fn refresh_history(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            let (back, forward) = platform::history_flags();
            self.can_go_back = back;
            self.can_go_forward = forward;
        }
    }
}

impl Drop for BrowserHost {
    fn drop(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        platform::clear_webview();
    }
}

fn is_google_or_youtube_cookie_domain(raw: &str) -> bool {
    let dom = raw.trim().trim_start_matches('.').to_ascii_lowercase();
    dom == "youtube.com"
        || dom.ends_with(".youtube.com")
        || dom == "youtu.be"
        || dom == "google.com"
        || dom.ends_with(".google.com")
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn is_google_or_youtube_site(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtu.be"
        || host == "google.com"
        || host.ends_with(".google.com")
        || host.starts_with("www.google.")
        || host.starts_with("accounts.google.")
}
