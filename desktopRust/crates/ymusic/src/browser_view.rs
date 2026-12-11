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

static CLOUDFLARE_DNS_ENABLED: AtomicBool = AtomicBool::new(true);

pub fn set_cloudflare_dns_enabled(enabled: bool, data_dir: Option<&std::path::Path>) {
    CLOUDFLARE_DNS_ENABLED.store(enabled, Ordering::Relaxed);
    #[cfg(target_os = "windows")]
    if let Some(dir) = data_dir {
        platform::configure_dns_in_local_state(dir, enabled);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = data_dir;
}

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
    CaptureLinkRequested,
    NewDownloadRequested,
    DspChanged(ym_download::DspSettings),
    MediaDetected(Vec<DetectedMedia>),
    BlobAvailabilityChanged(bool),
    RecordingTick { elapsed_secs: u64, bytes: u64 },
    RecordingFinished(Result<PathBuf, String>),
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

    struct PendingRecordingTarget {
        folder: PathBuf,
        stem: String,
    }

    struct ActiveRecording {
        tmp_path: PathBuf,
        dest_path: PathBuf,
        file: std::io::BufWriter<std::fs::File>,
        bytes_written: u64,
        started_at: std::time::Instant,
    }

    static RECORDING_TARGET: Mutex<Option<PendingRecordingTarget>> = Mutex::new(None);
    static ACTIVE_RECORDING: Mutex<Option<ActiveRecording>> = Mutex::new(None);

    pub(super) fn set_recording_target(folder: PathBuf, stem: String) {
        if let Ok(mut slot) = RECORDING_TARGET.lock() {
            *slot = Some(PendingRecordingTarget { folder, stem });
        }
        if let Ok(mut active) = ACTIVE_RECORDING.lock()
            && let Some(prev) = active.take()
        {
            drop(prev.file);
            let _ = std::fs::remove_file(&prev.tmp_path);
        }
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

    #[cfg(target_os = "windows")]
    pub(super) fn configure_dns_in_local_state(data_dir: &std::path::Path, use_cloudflare_dns: bool) {
        let eb_dir = data_dir.join("EBWebView");
        let state_path = eb_dir.join("Local State");
        let mut root = std::fs::read_to_string(&state_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .filter(|val| val.is_object())
            .unwrap_or_else(|| serde_json::Value::Object(serde_json::Map::new()));
        let Some(root_obj) = root.as_object_mut() else {
            return;
        };
        let doh_obj = if use_cloudflare_dns {
            serde_json::json!({
                "mode": "secure",
                "templates": "https://1.1.1.1/dns-query{?dns} https://1.0.0.1/dns-query{?dns}"
            })
        } else {
            serde_json::json!({
                "mode": "automatic"
            })
        };
        let async_dns_obj = serde_json::json!({
            "enabled": use_cloudflare_dns
        });
        if root_obj.get("dns_over_https") == Some(&doh_obj) && root_obj.get("async_dns") == Some(&async_dns_obj) {
            return;
        }
        root_obj.insert("dns_over_https".to_owned(), doh_obj);
        root_obj.insert("async_dns".to_owned(), async_dns_obj);
        if std::fs::create_dir_all(&eb_dir).is_ok()
            && let Ok(updated) = serde_json::to_string(&root)
        {
            let _ = std::fs::write(&state_path, updated);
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
            {
                disable_fedcm_in_preferences(dir);
                configure_dns_in_local_state(dir, super::CLOUDFLARE_DNS_ENABLED.load(Ordering::Relaxed));
            }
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
            "{}\n{}\n{}\n{}",
            FEDCM_DISABLE_SCRIPT,
            crate::adblock::build_init_script(adblock.load(Ordering::Relaxed)),
            MEDIA_TRACKER_SCRIPT,
            YOUTUBE_ENHANCE_SCRIPT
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
                } else if body == "ym:capture_link" {
                    let _ = ipc_ev.unbounded_send(BrowserEvent::CaptureLinkRequested);
                } else if body == "ym:new_download" {
                    let _ = ipc_ev.unbounded_send(BrowserEvent::NewDownloadRequested);
                } else if body == "fvblob:1" || body == "fvblob:0" {
                    let _ = ipc_ev.unbounded_send(BrowserEvent::BlobAvailabilityChanged(body == "fvblob:1"));
                } else if let Some(ext) = body.strip_prefix("fvrec:start:") {
                    let ext_clean = if ext.eq_ignore_ascii_case("mp4") { "mp4" } else { "webm" };
                    let target = RECORDING_TARGET.lock().ok().and_then(|mut slot| slot.take());
                    if let Some(target) = target {
                        let base_stem = if target.stem.trim().is_empty() {
                            "fetchv-video".to_owned()
                        } else {
                            target.stem
                        };
                        let file_name = ym_download::names::free_name(&format!("{base_stem}.{ext_clean}"), |cand| {
                            target.folder.join(cand).exists()
                        });
                        let dest_path = target.folder.join(&file_name);
                        let tmp_path = target.folder.join(format!(".ym-fv-{}.part", uuid::Uuid::new_v4()));
                        match std::fs::File::create(&tmp_path) {
                            Ok(file) => {
                                if let Ok(mut active) = ACTIVE_RECORDING.lock() {
                                    *active = Some(ActiveRecording {
                                        tmp_path,
                                        dest_path,
                                        file: std::io::BufWriter::new(file),
                                        bytes_written: 0,
                                        started_at: std::time::Instant::now(),
                                    });
                                }
                                let _ = ipc_ev.unbounded_send(BrowserEvent::RecordingTick { elapsed_secs: 0, bytes: 0 });
                            }
                            Err(err) => {
                                let _ = ipc_ev.unbounded_send(BrowserEvent::RecordingFinished(Err(err.to_string())));
                            }
                        }
                    }
                } else if let Some(b64) = body.strip_prefix("fvrec:chunk:") {
                    if let Some(chunk) = super::decode_base64(b64)
                        && let Ok(mut active) = ACTIVE_RECORDING.lock()
                        && let Some(rec) = active.as_mut()
                    {
                        use std::io::Write;
                        if let Err(err) = rec.file.write_all(&chunk) {
                            let failed = active.take();
                            if let Some(failed) = failed {
                                drop(failed.file);
                                let _ = std::fs::remove_file(&failed.tmp_path);
                            }
                            let _ = ipc_ev.unbounded_send(BrowserEvent::RecordingFinished(Err(err.to_string())));
                        } else {
                            rec.bytes_written = rec.bytes_written.saturating_add(chunk.len() as u64);
                            let _ = ipc_ev.unbounded_send(BrowserEvent::RecordingTick {
                                elapsed_secs: rec.started_at.elapsed().as_secs(),
                                bytes: rec.bytes_written,
                            });
                        }
                    }
                } else if body == "fvrec:stop" {
                    let finished = ACTIVE_RECORDING.lock().ok().and_then(|mut active| active.take());
                    if let Some(mut rec) = finished {
                        use std::io::Write;
                        let flush_res = rec.file.flush();
                        let bytes = rec.bytes_written;
                        let tmp = rec.tmp_path.clone();
                        let dest = rec.dest_path.clone();
                        drop(rec.file);
                        if let Err(err) = flush_res {
                            let _ = std::fs::remove_file(&tmp);
                            let _ = ipc_ev.unbounded_send(BrowserEvent::RecordingFinished(Err(err.to_string())));
                        } else if bytes == 0 {
                            let _ = std::fs::remove_file(&tmp);
                            let _ = ipc_ev.unbounded_send(BrowserEvent::RecordingFinished(Err(
                                "Recorded video stream was empty".to_owned(),
                            )));
                        } else if let Err(err) = std::fs::rename(&tmp, &dest) {
                            let _ = std::fs::remove_file(&tmp);
                            let _ = ipc_ev.unbounded_send(BrowserEvent::RecordingFinished(Err(err.to_string())));
                        } else {
                            let _ = ipc_ev.unbounded_send(BrowserEvent::RecordingFinished(Ok(dest)));
                        }
                    }
                } else if let Some(err) = body.strip_prefix("fvrec:error:") {
                    if let Ok(mut active) = ACTIVE_RECORDING.lock()
                        && let Some(rec) = active.take()
                    {
                        drop(rec.file);
                        let _ = std::fs::remove_file(&rec.tmp_path);
                    }
                    let _ = ipc_ev.unbounded_send(BrowserEvent::RecordingFinished(Err(err.to_owned())));
                } else if let Some(json) = body.strip_prefix("ym:dsp:") {
                    if let Ok(dsp) = serde_json::from_str::<ym_download::DspSettings>(json) {
                        let _ = ipc_ev.unbounded_send(BrowserEvent::DspChanged(dsp.clamped()));
                    }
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
            let args = if super::CLOUDFLARE_DNS_ENABLED.load(Ordering::Relaxed) {
                "--enable-features=DnsOverHttps --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,FedCm,FedCmWithoutWellKnownEnforcement,FedCmAuthz,TrackingProtection3pcd --autoplay-policy=no-user-gesture-required"
            } else {
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,FedCm,FedCmWithoutWellKnownEnforcement,FedCmAuthz,TrackingProtection3pcd --autoplay-policy=no-user-gesture-required"
            };
            builder.with_additional_browser_args(args)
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

  function stripRangeQueryParams(u) {
    let stripped = false;
    for (const k of ['bytes', 'range', 'byte_range']) {
      if (u.searchParams.has(k)) {
        const val = u.searchParams.get(k) || '';
        if (/^\d+-\d*$/.test(val)) {
          u.searchParams.delete(k);
          stripped = true;
        }
      }
    }
    for (const k of ['bytestart', 'byteend']) {
      if (u.searchParams.has(k)) {
        const val = u.searchParams.get(k) || '';
        if (/^\d*$/.test(val)) {
          u.searchParams.delete(k);
          stripped = true;
        }
      }
    }
    return stripped;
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
        host.includes('googlesyndication.') ||
        host.endsWith('growcdnssedge.com') ||
        host.endsWith('bkcdn.net') ||
        host.endsWith('bxcdn.net')
      ) {
        return null;
      }
      const lowerPath = u.pathname.toLowerCase();
      const lowerHref = u.href.toLowerCase();
      const ct = (contentType || '').toLowerCase();

      // FetchV special masked stream patterns.
      if (
        lowerPath.endsWith('master.txt') ||
        lowerPath.endsWith('playlist.txt') ||
        lowerPath.endsWith('items1.shtml') ||
        /^https:\/\/[^/?#]+(?:\/[A-Za-z0-9._-]+)*\/pl\/[A-Za-z0-9_-]+\?token=.+$/i.test(u.href) ||
        /^https:\/\/[^/]+\/streamsvr\/[^/]+\/[^?]+\?e=.+$/i.test(u.href)
      ) {
        return { url: u.href, kind: 'hls', score: 115 };
      }
      if (/^https:\/\/[a-z0-9-]+\.mypikpak\.com\/download\/\?fid=/i.test(u.href)) {
        return { url: u.href, kind: 'direct', score: 95 };
      }

      if (/\.(ts|cmfv|cmfa|vtt|srt|key|png|jpe?g|webp|gif|svg|woff2?|css|js)(\?|$)/i.test(lowerPath) &&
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

      if (ct.startsWith('video/') || /\.(mp4|m4v|m4s|webm|mov|mkv|flv)($|[?#&])/i.test(lowerPath)) {
        stripRangeQueryParams(u);
        if (lowerPath.endsWith('.m4s')) {
          return { url: u.href, kind: 'direct', score: 45 };
        }
        return { url: u.href, kind: 'direct', score: 85 };
      }

      if (ct.startsWith('audio/') || /\.(mp3|m4a|aac|ogg|wav|flac|opus)($|[?#&])/i.test(lowerPath)) {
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
    const fetchUrlMap = new WeakMap();
    const prevFetch = window.fetch;
    if (typeof prevFetch === 'function') {
      window.fetch = function(input, init) {
        const reqUrl = typeof input === 'string' ? input : (input && input.url ? input.url : '');
        const p = prevFetch.apply(this, arguments);
        try {
          p.then((res) => {
            if (res && res.ok) {
              const finalUrl = res.url || reqUrl;
              try { fetchUrlMap.set(res, finalUrl); } catch (_) {}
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
    const origRespText = Response.prototype.text;
    if (typeof origRespText === 'function') {
      Response.prototype.text = function() {
        const resUrl = fetchUrlMap.get(this) || this.url || '';
        return origRespText.apply(this, arguments).then((txt) => {
          try {
            if (resUrl && typeof txt === 'string') {
              const magic = sniffBodyMagic(resUrl, txt);
              if (magic) {
                addCandidate(magic, '');
                setTimeout(scanMedia, 40);
              }
            }
          } catch (_) {}
          return txt;
        });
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

  function pickRecordableVideo() {
    const mediaEls = [];
    collectMediaElements(document, mediaEls);
    const candidates = mediaEls.filter((el) => {
      if (!el || el.tagName !== 'VIDEO' || el.readyState < 1 || el.error) return false;
      const src = el.currentSrc || el.src || '';
      const isBlobOrLive = src.startsWith('blob:') || !!el.srcObject;
      const rect = el.getBoundingClientRect();
      return (isBlobOrLive || rect.width >= 160) && rect.height >= 90;
    });
    candidates.sort((a, b) => {
      const aPlaying = !a.paused && !a.ended ? 1 : 0;
      const bPlaying = !b.paused && !b.ended ? 1 : 0;
      if (aPlaying !== bPlaying) return bPlaying - aPlaying;
      const aBlob = (a.currentSrc || '').startsWith('blob:') || a.srcObject ? 1 : 0;
      const bBlob = (b.currentSrc || '').startsWith('blob:') || b.srcObject ? 1 : 0;
      if (aBlob !== bBlob) return bBlob - aBlob;
      const ar = a.getBoundingClientRect();
      const br = b.getBoundingClientRect();
      return br.width * br.height - ar.width * ar.height;
    });
    return candidates[0] || null;
  }

  let activeRecorder = null;
  let recordQueue = Promise.resolve();
  let lastBlobSig = '';

  function pickRecorderMime() {
    const options = [
      'video/webm; codecs="vp9, opus"',
      'video/webm; codecs="vp8, opus"',
      'video/webm',
      'video/mp4; codecs="avc1.42E01E, mp4a.40.2"',
      'video/mp4'
    ];
    for (let i = 0; i < options.length; i++) {
      if (typeof MediaRecorder !== 'undefined' && MediaRecorder.isTypeSupported(options[i])) {
        return options[i];
      }
    }
    return '';
  }

  function blobToBase64(blob) {
    return new Promise((resolve, reject) => {
      try {
        const reader = new FileReader();
        reader.onloadend = () => {
          const res = typeof reader.result === 'string' ? reader.result : '';
          const comma = res.indexOf(',');
          resolve(comma >= 0 ? res.slice(comma + 1) : '');
        };
        reader.onerror = () => reject(reader.error || new Error('FileReader failed'));
        reader.readAsDataURL(blob);
      } catch (err) {
        reject(err);
      }
    });
  }

  window.__ymFetchVStartRecord = function() {
    try {
      if (activeRecorder && activeRecorder.state !== 'inactive') {
        return true;
      }
      const video = pickRecordableVideo();
      if (!video) {
        send('fvrec:error:No playable video element found on this page');
        return false;
      }
      const cap = video.captureStream || video.mozCaptureStream;
      if (typeof cap !== 'function') {
        send('fvrec:error:Browser does not support video.captureStream()');
        return false;
      }
      const stream = cap.call(video);
      const mimeType = pickRecorderMime();
      const recOpts = mimeType ? { mimeType } : undefined;
      const recorder = new MediaRecorder(stream, recOpts);
      const ext = mimeType.includes('mp4') ? 'mp4' : 'webm';
      activeRecorder = recorder;
      recordQueue = Promise.resolve();
      send('fvrec:start:' + ext);

      recorder.ondataavailable = (ev) => {
        if (!ev || !ev.data || ev.data.size === 0) return;
        const blob = ev.data;
        recordQueue = recordQueue.then(() => blobToBase64(blob)).then((b64) => {
          if (b64) send('fvrec:chunk:' + b64);
        }).catch(() => {});
      };
      recorder.onerror = (ev) => {
        const msg = (ev && ev.error && ev.error.message) || 'MediaRecorder error';
        activeRecorder = null;
        recordQueue.finally(() => send('fvrec:error:' + msg));
      };
      recorder.onstop = () => {
        activeRecorder = null;
        recordQueue.finally(() => send('fvrec:stop'));
      };
      if (video.paused) {
        try { video.play().catch(() => {}); } catch (_) {}
      }
      recorder.start(1500);
      return true;
    } catch (err) {
      activeRecorder = null;
      send('fvrec:error:' + ((err && err.message) || 'Failed to start recording'));
      return false;
    }
  };

  window.__ymFetchVStopRecord = function() {
    try {
      if (activeRecorder && activeRecorder.state !== 'inactive') {
        activeRecorder.stop();
        return true;
      }
    } catch (_) {}
    send('fvrec:stop');
    return false;
  };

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
    const blobSig = pickRecordableVideo() ? '1' : '0';
    if (blobSig !== lastBlobSig) {
      lastBlobSig = blobSig;
      send('fvblob:' + blobSig);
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

    const YOUTUBE_ENHANCE_SCRIPT: &str = r#"(() => {
  if (window !== window.top) return;
  if (window.__ymYtEnhanceInstalled) return;
  const host = (window.location.hostname || '').toLowerCase();
  if (host !== 'www.youtube.com' && host !== 'youtube.com' && host !== 'm.youtube.com') return;
  window.__ymYtEnhanceInstalled = true;

  const STORAGE_KEY = '__ym_dsp_eq_v1';
  const OPEN_KEY = '__ym_dsp_open_v1';
  const CHANNELS = [
    { key: 'clarity', label: 'Clarity — Độ trong / Treble (6kHz):', def: 100 },
    { key: 'ambience', label: 'Ambience — Độ vang không gian (Echo):', def: 0 },
    { key: 'surround', label: 'Surround Sound — Âm thanh vòm 3D (Extrastereo):', def: 10 },
    { key: 'stereo', label: 'Stereo Motion — Chạy trái-phải 3D (Pulsator):', def: 100 },
    { key: 'dynamic', label: 'Dynamic Boost — Nén / Tăng độ động (Compressor):', def: 100 },
    { key: 'bass', label: 'Bass Boost — Tăng dải trầm Sub-Bass (80Hz):', def: 0 }
  ];

  const PRESETS = [
    {
      id: 'event',
      name: 'Test Loa Sự Kiện (Mặc định)',
      icon: 'M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02zM14 3.23v2.06c2.89.86 5 3.54 5 6.71s-2.11 5.85-5 6.71v2.06c4.01-.91 7-4.49 7-8.77s-2.99-7.86-7-8.77z',
      vals: { clarity: 100, ambience: 0, surround: 10, stereo: 100, dynamic: 100, bass: 0 }
    },
    {
      id: 'bass',
      name: 'Siêu Trầm Bass Boost',
      icon: 'M12 3a9 9 0 1 0 9 9 9 9 0 0 0-9-9zm0 14a5 5 0 1 1 5-5 5 5 0 0 1-5 5zm0-7a2 2 0 1 0 2 2 2 2 0 0 0-2-2z',
      vals: { clarity: 65, ambience: 10, surround: 25, stereo: 35, dynamic: 90, bass: 100 }
    },
    {
      id: 'bolero',
      name: 'Bolero / Vocal Trong Trẻo',
      icon: 'M12 14c1.66 0 3-1.34 3-3V5c0-1.66-1.34-3-3-3S9 3.34 9 5v6c0 1.66 1.34 3 3 3zm5.3-3c0 3-2.54 5.1-5.3 5.1S6.7 14 6.7 11H5c0 3.41 2.72 6.23 6 6.72V21h2v-3.28c3.28-.48 6-3.3 6-6.72h-1.7z',
      vals: { clarity: 85, ambience: 35, surround: 20, stereo: 15, dynamic: 75, bass: 25 }
    },
    {
      id: 'stage',
      name: 'Sân Khấu Vòm 3D Rộng',
      icon: 'M4 6h16v12H4V6zm2 2v8h12V8H6zm2 2h3v4H8v-4zm5 0h3v4h-3v-4z',
      vals: { clarity: 80, ambience: 55, surround: 100, stereo: 80, dynamic: 85, bass: 40 }
    },
    {
      id: 'flat',
      name: 'Mặc định phẳng (Flat 0%)',
      icon: 'M12 5V1L7 6l5 5V7c3.31 0 6 2.69 6 6s-2.69 6-6 6-6-2.69-6-6H4c0 4.42 3.58 8 8 8s8-3.58 8-8-3.58-8-8-8z',
      vals: { clarity: 0, ambience: 0, surround: 0, stereo: 0, dynamic: 0, bass: 0 }
    }
  ];

  function loadState() {
    const state = { enabled: true };
    for (const ch of CHANNELS) state[ch.key] = ch.def;
    try {
      const raw = localStorage.getItem(STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (parsed && typeof parsed.enabled === 'boolean') state.enabled = parsed.enabled;
        for (const ch of CHANNELS) {
          const val = Number(parsed && parsed[ch.key]);
          if (Number.isFinite(val)) state[ch.key] = Math.max(0, Math.min(100, Math.round(val)));
        }
      }
    } catch (_) {}
    return state;
  }

  function saveState(state) {
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(state)); } catch (_) {}
  }

  function isPanelOpen() {
    try {
      const val = localStorage.getItem(OPEN_KEY);
      return val === null ? true : val === '1';
    } catch (_) {
      return true;
    }
  }

  function setPanelOpen(open) {
    try { localStorage.setItem(OPEN_KEY, open ? '1' : '0'); } catch (_) {}
  }

  const dspState = loadState();
  let panelOpen = isPanelOpen();
  const hookedVideos = new WeakSet();
  let audioCtx = null;
  let audioNodes = null;
  const sliderRefs = {};
  const presetButtons = [];

  function sendDsp() {
    sendIpc('ym:dsp:' + JSON.stringify(dspState));
  }

  function applyAudioParams() {
    if (!audioCtx || !audioNodes) return;
    const now = audioCtx.currentTime;
    try {
      const on = dspState.enabled !== false;
      const clarityNorm = on ? dspState.clarity / 100 : 0;
      const ambienceNorm = on ? dspState.ambience / 100 : 0;
      const surroundNorm = on ? dspState.surround / 100 : 0;
      const stereoNorm = on ? dspState.stereo / 100 : 0;
      const dynamicNorm = on ? dspState.dynamic / 100 : 0;
      const bassNorm = on ? dspState.bass / 100 : 0;

      audioNodes.clarity.gain.setTargetAtTime(clarityNorm * 7.5, now, 0.03);
      audioNodes.air.gain.setTargetAtTime(clarityNorm * 3.0, now, 0.03);
      audioNodes.bass.gain.setTargetAtTime(bassNorm * 11.0, now, 0.03);
      audioNodes.wetGain.gain.setTargetAtTime(ambienceNorm * 0.34, now, 0.03);
      audioNodes.sideGain.gain.setTargetAtTime(surroundNorm * 0.85, now, 0.03);
      audioNodes.lfoGain.gain.setTargetAtTime(stereoNorm * 0.92, now, 0.03);
      audioNodes.comp.threshold.setTargetAtTime(on ? -8 - dynamicNorm * 16 : 0, now, 0.03);
      audioNodes.comp.ratio.setTargetAtTime(on ? 1 + dynamicNorm * 2.8 : 1, now, 0.03);
      audioNodes.makeup.gain.setTargetAtTime(on ? 1 + dynamicNorm * 0.32 : 1, now, 0.03);
    } catch (_) {}
  }

  function ensureAudioGraph(video) {
    if (!video || hookedVideos.has(video)) {
      if (audioCtx && audioCtx.state === 'suspended') {
        audioCtx.resume().catch(() => {});
      }
      return;
    }
    try {
      const Ctx = window.AudioContext || window.webkitAudioContext;
      if (!Ctx) return;
      if (!audioCtx) audioCtx = new Ctx();
      if (audioCtx.state === 'suspended') {
        audioCtx.resume().catch(() => {});
      }
      const source = audioCtx.createMediaElementSource(video);
      hookedVideos.add(video);

      const bass = audioCtx.createBiquadFilter();
      bass.type = 'lowshelf';
      bass.frequency.value = 80;

      const clarity = audioCtx.createBiquadFilter();
      clarity.type = 'peaking';
      clarity.frequency.value = 6000;
      clarity.Q.value = 1.05;

      const air = audioCtx.createBiquadFilter();
      air.type = 'highshelf';
      air.frequency.value = 11500;

      const comp = audioCtx.createDynamicsCompressor();
      comp.knee.value = 18;
      comp.attack.value = 0.006;
      comp.release.value = 0.18;

      const makeup = audioCtx.createGain();
      makeup.gain.value = 1.0;

      const panner = audioCtx.createStereoPanner();
      const lfo = audioCtx.createOscillator();
      lfo.type = 'sine';
      lfo.frequency.value = 0.35;
      const lfoGain = audioCtx.createGain();
      lfoGain.gain.value = 0;
      lfo.connect(lfoGain);
      lfoGain.connect(panner.pan);
      lfo.start();

      // True Extrastereo Mid/Side widening: side = 0.5 * (L - R)
      const splitter = audioCtx.createChannelSplitter(2);
      const merger = audioCtx.createChannelMerger(2);
      const halfLeft = audioCtx.createGain();
      halfLeft.gain.value = 0.5;
      const negHalfRight = audioCtx.createGain();
      negHalfRight.gain.value = -0.5;
      const sideGain = audioCtx.createGain();
      sideGain.gain.value = 0;
      const invSide = audioCtx.createGain();
      invSide.gain.value = -1;

      // Ambience warm room Echo with feedback
      const delay = audioCtx.createDelay(0.5);
      delay.delayTime.value = 0.055;
      const roomTone = audioCtx.createBiquadFilter();
      roomTone.type = 'lowpass';
      roomTone.frequency.value = 3600;
      const echoFb = audioCtx.createGain();
      echoFb.gain.value = 0.28;
      const wetGain = audioCtx.createGain();
      wetGain.gain.value = 0;

      source.connect(bass);
      bass.connect(clarity);
      clarity.connect(air);
      air.connect(comp);
      comp.connect(makeup);
      makeup.connect(panner);

      // Direct stereo path
      panner.connect(audioCtx.destination);

      // Extrastereo path (+side -> L, -side -> R)
      panner.connect(splitter);
      splitter.connect(halfLeft, 0);
      splitter.connect(negHalfRight, 1);
      halfLeft.connect(sideGain);
      negHalfRight.connect(sideGain);
      sideGain.connect(merger, 0, 0);
      sideGain.connect(invSide);
      invSide.connect(merger, 0, 1);
      merger.connect(audioCtx.destination);

      // Ambience Echo path
      panner.connect(delay);
      delay.connect(roomTone);
      roomTone.connect(echoFb);
      echoFb.connect(delay);
      roomTone.connect(wetGain);
      wetGain.connect(audioCtx.destination);

      audioNodes = { bass, clarity, air, comp, makeup, wetGain, sideGain, lfoGain };
      applyAudioParams();
    } catch (_) {}
  }

  function injectStyles() {
    if (document.getElementById('__ym_yt_enhance_css')) return;
    const target = document.head || document.documentElement;
    if (!target) return;
    const style = document.createElement('style');
    style.id = '__ym_yt_enhance_css';
    style.textContent = `
      #__ym_hdr_actions {
        display: inline-flex;
        align-items: center;
        gap: 8px;
        margin-right: 10px;
        flex-shrink: 0;
      }
      .ym-hdr-btn {
        display: inline-flex;
        align-items: center;
        justify-content: center;
        gap: 6px;
        height: 32px;
        padding: 0 13px;
        border-radius: 999px;
        font-family: "Roboto", "Segoe UI", Arial, sans-serif;
        font-size: 13px;
        font-weight: 600;
        line-height: 1;
        white-space: nowrap;
        cursor: pointer;
        transition: filter 0.14s ease, transform 0.1s ease, border-color 0.14s ease;
      }
      .ym-hdr-btn:hover { filter: brightness(1.12); }
      .ym-hdr-btn:active { transform: scale(0.97); }
      .ym-hdr-btn-red {
        background: linear-gradient(180deg, #ff1e1e 0%, #d80027 100%);
        color: #ffffff;
        border: 1px solid rgba(255, 110, 110, 0.35);
        box-shadow: 0 2px 8px rgba(220, 38, 38, 0.32);
      }
      .ym-hdr-btn-dark {
        background: #1c1c20;
        color: #f4f4f5;
        border: 1px solid #35353d;
      }
      .ym-hdr-btn-dark.ym-active {
        background: #271519;
        border-color: #ef4444;
        color: #ffffff;
      }
      #__ym_dsp_panel {
        box-sizing: border-box;
        width: calc(100% - 28px);
        max-width: 1580px;
        margin: 10px 14px 16px 14px;
        padding: 16px 20px 16px 20px;
        background: #0d0d10;
        border: 1px solid #26262c;
        border-radius: 10px;
        font-family: "Roboto", "Segoe UI", Arial, sans-serif;
        z-index: 20;
        position: relative;
      }
      #__ym_dsp_panel.ym-hidden {
        display: none !important;
      }
      .ym-dsp-header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 12px;
        flex-wrap: wrap;
        margin-bottom: 14px;
      }
      .ym-dsp-title-wrap {
        display: inline-flex;
        align-items: center;
        gap: 10px;
        color: #ef4444;
      }
      .ym-dsp-title {
        color: #ef4444;
        font-size: 14.5px;
        font-weight: 800;
        letter-spacing: 0.3px;
        text-transform: uppercase;
      }
      .ym-dsp-toggle-lbl {
        display: inline-flex;
        align-items: center;
        gap: 8px;
        color: #f4f4f5;
        font-size: 13px;
        font-weight: 600;
        cursor: pointer;
        user-select: none;
      }
      .ym-dsp-toggle-lbl input {
        width: 16px;
        height: 16px;
        accent-color: #ef4444;
        cursor: pointer;
      }
      .ym-dsp-presets {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 8px;
        margin-bottom: 14px;
      }
      .ym-dsp-presets-lbl {
        color: #a1a1aa;
        font-size: 12.5px;
        font-weight: 600;
        margin-right: 4px;
      }
      .ym-dsp-preset-btn {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        background: #18181d;
        color: #e4e4e7;
        border: 1px solid #2c2c34;
        border-radius: 6px;
        padding: 7px 13px;
        font-size: 12.5px;
        font-weight: 600;
        cursor: pointer;
        transition: background 0.14s ease, border-color 0.14s ease, color 0.14s ease;
      }
      .ym-dsp-preset-btn:hover {
        background: #222229;
        border-color: #464652;
      }
      .ym-dsp-preset-btn.ym-preset-active {
        background: #271317;
        border-color: #ef4444;
        color: #ffffff;
      }
      .ym-dsp-rows {
        display: flex;
        flex-direction: column;
        gap: 8px;
      }
      .ym-dsp-row {
        display: grid;
        grid-template-columns: minmax(345px, max-content) 1fr 48px;
        align-items: center;
        gap: 14px;
        background: #141418;
        border: 1px solid #23232a;
        border-radius: 6px;
        padding: 9px 14px;
      }
      @media (max-width: 760px) {
        .ym-dsp-row {
          grid-template-columns: 1fr 48px;
          gap: 8px;
        }
        .ym-dsp-row-slider {
          grid-column: 1 / 2;
        }
      }
      .ym-dsp-row-label {
        color: #e4e4e7;
        font-size: 12.5px;
        font-weight: 600;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
      }
      .ym-dsp-slider {
        -webkit-appearance: none;
        appearance: none;
        width: 100%;
        height: 6px;
        border-radius: 3px;
        outline: none;
        cursor: pointer;
      }
      .ym-dsp-slider::-webkit-slider-thumb {
        -webkit-appearance: none;
        appearance: none;
        width: 14px;
        height: 16px;
        border-radius: 3px;
        background: #ef4444;
        border: 1px solid #fca5a5;
        box-shadow: 0 0 4px rgba(239, 68, 68, 0.55);
        cursor: pointer;
      }
      .ym-dsp-val {
        color: #ef4444;
        font-size: 12.5px;
        font-weight: 700;
        text-align: right;
      }
      .ym-dsp-val.ym-muted {
        color: #71717a;
      }
      .ym-dsp-tip {
        margin-top: 12px;
        color: #9ca3af;
        font-size: 12px;
      }
    `;
    target.appendChild(style);
  }

  function makeSvg(paths, size = '14') {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('width', size);
    svg.setAttribute('height', size);
    svg.style.flexShrink = '0';
    for (const d of paths) {
      const p = document.createElementNS('http://www.w3.org/2000/svg', 'path');
      p.setAttribute('fill', 'currentColor');
      p.setAttribute('d', d);
      svg.appendChild(p);
    }
    return svg;
  }

  function sendIpc(msg) {
    try {
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        window.ipc.postMessage(msg);
      }
    } catch (_) {}
  }

  function updateEqBtnStyle(btn) {
    if (!btn) return;
    if (panelOpen) btn.classList.add('ym-active');
    else btn.classList.remove('ym-active');
  }

  function syncSliderBackground(input, val, enabled) {
    const fill = enabled ? '#e11d48' : '#52525b';
    input.style.background =
      'linear-gradient(to right, ' + fill + ' 0%, ' + fill + ' ' + val + '%, #27272e ' + val + '%, #27272e 100%)';
  }

  function syncPanelUi() {
    const on = dspState.enabled !== false;
    for (const ch of CHANNELS) {
      const ref = sliderRefs[ch.key];
      if (!ref) continue;
      const val = dspState[ch.key];
      ref.slider.value = String(val);
      ref.readout.textContent = val + '%';
      if (on) ref.readout.classList.remove('ym-muted');
      else ref.readout.classList.add('ym-muted');
      syncSliderBackground(ref.slider, val, on);
    }
    for (const item of presetButtons) {
      const matches = CHANNELS.every((ch) => dspState[ch.key] === item.preset.vals[ch.key]);
      if (matches) item.btn.classList.add('ym-preset-active');
      else item.btn.classList.remove('ym-preset-active');
    }
  }

  function commitDspChange() {
    saveState(dspState);
    sendDsp();
    const video = document.querySelector('#movie_player video') || document.querySelector('video');
    if (video) ensureAudioGraph(video);
    applyAudioParams();
  }

  function buildPanel() {
    let panel = document.getElementById('__ym_dsp_panel');
    if (panel) return panel;
    panel = document.createElement('div');
    panel.id = '__ym_dsp_panel';
    if (!panelOpen) panel.classList.add('ym-hidden');

    const header = document.createElement('div');
    header.className = 'ym-dsp-header';

    const titleWrap = document.createElement('div');
    titleWrap.className = 'ym-dsp-title-wrap';
    titleWrap.appendChild(makeSvg([
      'M3 17v2h6v-2H3zM3 5v2h10V5H3zm10 16v-2h8v-2h-8v-2h-2v6h2zM7 9v2H3v2h4v2h2V9H7zm14 4v-2H11v2h10zm-6-4h2V7h4V5h-4V3h-2v6z'
    ], '18'));
    const title = document.createElement('div');
    title.className = 'ym-dsp-title';
    title.textContent = 'BỘ TỰ CHỈNH HIỆU ỨNG ÂM THANH DSP (FFMPEG REAL-TIME & EXPORT)';
    titleWrap.appendChild(title);

    const toggleLbl = document.createElement('label');
    toggleLbl.className = 'ym-dsp-toggle-lbl';
    const toggleBox = document.createElement('input');
    toggleBox.type = 'checkbox';
    toggleBox.checked = dspState.enabled !== false;
    toggleBox.addEventListener('change', () => {
      dspState.enabled = Boolean(toggleBox.checked);
      syncPanelUi();
      commitDspChange();
    });
    const toggleTxt = document.createElement('span');
    toggleTxt.textContent = 'Kích hoạt bộ lọc DSP';
    toggleLbl.appendChild(toggleBox);
    toggleLbl.appendChild(toggleTxt);

    header.appendChild(titleWrap);
    header.appendChild(toggleLbl);
    panel.appendChild(header);

    const presetRow = document.createElement('div');
    presetRow.className = 'ym-dsp-presets';
    const presetLbl = document.createElement('span');
    presetLbl.className = 'ym-dsp-presets-lbl';
    presetLbl.textContent = 'Cấu hình mẫu (Presets):';
    presetRow.appendChild(presetLbl);

    presetButtons.length = 0;
    for (const preset of PRESETS) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'ym-dsp-preset-btn';
      btn.appendChild(makeSvg([preset.icon], '13'));
      const btnSpan = document.createElement('span');
      btnSpan.textContent = preset.name;
      btn.appendChild(btnSpan);
      btn.addEventListener('click', () => {
        dspState.enabled = true;
        toggleBox.checked = true;
        for (const ch of CHANNELS) {
          dspState[ch.key] = preset.vals[ch.key];
        }
        syncPanelUi();
        commitDspChange();
      });
      presetButtons.push({ btn, preset });
      presetRow.appendChild(btn);
    }
    panel.appendChild(presetRow);

    const rows = document.createElement('div');
    rows.className = 'ym-dsp-rows';

    for (const ch of CHANNELS) {
      const row = document.createElement('div');
      row.className = 'ym-dsp-row';

      const lbl = document.createElement('div');
      lbl.className = 'ym-dsp-row-label';
      lbl.textContent = ch.label;
      lbl.title = ch.label;

      const slider = document.createElement('input');
      slider.type = 'range';
      slider.min = '0';
      slider.max = '100';
      slider.value = String(dspState[ch.key]);
      slider.className = 'ym-dsp-slider ym-dsp-row-slider';

      const readout = document.createElement('div');
      readout.className = 'ym-dsp-val';

      slider.addEventListener('input', () => {
        const val = Math.max(0, Math.min(100, Number(slider.value) || 0));
        dspState[ch.key] = val;
        syncPanelUi();
        commitDspChange();
      });

      sliderRefs[ch.key] = { slider, readout };
      row.appendChild(lbl);
      row.appendChild(slider);
      row.appendChild(readout);
      rows.appendChild(row);
    }

    panel.appendChild(rows);

    const tip = document.createElement('div');
    tip.className = 'ym-dsp-tip';
    tip.textContent = 'Mẹo: Kéo thanh trượt hoặc chọn Preset để cập nhật hiệu ứng EQ ngay lập tức và tự động áp dụng khi tải về.';
    panel.appendChild(tip);

    syncPanelUi();
    return panel;
  }

  function ensureHeaderButtons() {
    const end =
      document.querySelector('ytd-masthead #end') ||
      document.querySelector('header.ytmusic-nav-bar .right-content') ||
      document.querySelector('#masthead-container #end');
    if (!end) return;

    let wrap = document.getElementById('__ym_hdr_actions');
    if (!wrap) {
      wrap = document.createElement('div');
      wrap.id = '__ym_hdr_actions';

      const captureBtn = document.createElement('button');
      captureBtn.type = 'button';
      captureBtn.className = 'ym-hdr-btn ym-hdr-btn-red';
      captureBtn.appendChild(makeSvg([
        'M3.9 12c0-1.71 1.39-3.1 3.1-3.1h4V7H7c-2.76 0-5 2.24-5 5s2.24 5 5 5h4v-1.9H7c-1.71 0-3.1-1.39-3.1-3.1zM8 13h8v-2H8v2zm9-6h-4v1.9h4c1.71 0 3.1 1.39 3.1 3.1s-1.39 3.1-3.1 3.1h-4V17h4c2.76 0 5-2.24 5-5s-2.24-5-5-5z'
      ]));
      const capSpan = document.createElement('span');
      capSpan.textContent = 'Bắt link';
      captureBtn.appendChild(capSpan);
      captureBtn.addEventListener('click', (e) => {
        e.preventDefault();
        e.stopPropagation();
        if (window.__ymScanMedia) window.__ymScanMedia();
        sendIpc('ym:capture_link');
      });

      const newBtn = document.createElement('button');
      newBtn.type = 'button';
      newBtn.className = 'ym-hdr-btn ym-hdr-btn-dark';
      newBtn.textContent = '+ Tạo tải';
      newBtn.addEventListener('click', (e) => {
        e.preventDefault();
        e.stopPropagation();
        sendIpc('ym:new_download');
      });

      const eqBtn = document.createElement('button');
      eqBtn.id = '__ym_dsp_toggle_btn';
      eqBtn.type = 'button';
      eqBtn.className = 'ym-hdr-btn ym-hdr-btn-dark';
      eqBtn.appendChild(makeSvg([
        'M4 10h4v4H4v-4zm0-6h4v4H4V4zm0 12h4v4H4v-4zm6-6h4v4h-4v-4zm0-6h4v4h-4V4zm0 12h4v4h-4v-4zm6-6h4v4h-4v-4zm0-6h4v4h-4V4zm0 12h4v4h-4v-4z'
      ]));
      const eqSpan = document.createElement('span');
      eqSpan.textContent = 'DSP EQ';
      eqBtn.appendChild(eqSpan);
      updateEqBtnStyle(eqBtn);
      eqBtn.addEventListener('click', (e) => {
        e.preventDefault();
        e.stopPropagation();
        panelOpen = !panelOpen;
        setPanelOpen(panelOpen);
        updateEqBtnStyle(eqBtn);
        const panel = document.getElementById('__ym_dsp_panel') || buildPanel();
        if (panelOpen) panel.classList.remove('ym-hidden');
        else panel.classList.add('ym-hidden');
        ensurePanelMounted();
      });

      wrap.appendChild(captureBtn);
      wrap.appendChild(newBtn);
      wrap.appendChild(eqBtn);
    }

    if (wrap.parentElement !== end) {
      const buttons = end.querySelector('#buttons');
      if (buttons && buttons.parentElement === end) {
        end.insertBefore(wrap, buttons);
      } else {
        end.insertBefore(wrap, end.firstChild);
      }
    }
  }

  function ensurePanelMounted() {
    const panel = buildPanel();
    const isWatch = window.location.pathname.startsWith('/watch');
    let anchorParent = null;
    let anchorBefore = null;

    if (isWatch) {
      const below = document.querySelector('ytd-watch-flexy #below');
      if (below && below.parentElement) {
        anchorParent = below.parentElement;
        anchorBefore = below;
      }
    }
    if (!anchorParent) {
      const browseContents =
        document.querySelector('ytd-browse:not([hidden]) ytd-rich-grid-renderer #contents') ||
        document.querySelector('ytd-search:not([hidden]) #primary #contents') ||
        document.querySelector('ytd-browse:not([hidden]) #primary #contents');
      if (browseContents && browseContents.parentElement) {
        anchorParent = browseContents.parentElement;
        anchorBefore = browseContents;
      }
    }

    if (anchorParent) {
      if (panel.parentElement !== anchorParent || panel.nextElementSibling !== anchorBefore) {
        anchorParent.insertBefore(panel, anchorBefore);
      }
    }
  }

  function tickEnhance() {
    injectStyles();
    ensureHeaderButtons();
    ensurePanelMounted();
    const video = document.querySelector('#movie_player video') || document.querySelector('video');
    if (video && !video.paused && !hookedVideos.has(video)) {
      ensureAudioGraph(video);
    }
  }

  document.addEventListener('play', (ev) => {
    const target = ev && ev.target;
    if (target && target.tagName === 'VIDEO') {
      ensureAudioGraph(target);
    }
  }, true);
  window.addEventListener('yt-navigate-finish', () => setTimeout(tickEnhance, 150));
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', () => setTimeout(tickEnhance, 200), { once: true });
  } else {
    setTimeout(tickEnhance, 200);
  }
  sendDsp();
  setInterval(tickEnhance, 900);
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
    can_record_blob: bool,
    recording: bool,
    recording_secs: u64,
    recording_bytes: u64,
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
            can_record_blob: false,
            recording: false,
            recording_secs: 0,
            recording_bytes: 0,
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

    pub fn can_record_blob(&self) -> bool {
        self.can_record_blob
    }

    pub fn is_recording(&self) -> bool {
        self.recording
    }

    pub fn recording_secs(&self) -> u64 {
        self.recording_secs
    }

    pub fn recording_bytes(&self) -> u64 {
        self.recording_bytes
    }

    pub fn start_recording(&mut self, folder: PathBuf, stem: String) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready {
            self.recording = true;
            self.recording_secs = 0;
            self.recording_bytes = 0;
            platform::set_recording_target(folder, stem);
            platform::eval_script("window.__ymFetchVStartRecord && window.__ymFetchVStartRecord();");
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let _ = (folder, stem);
    }

    pub fn stop_recording(&mut self) {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if self.status == BrowserStatus::Ready && self.recording {
            platform::eval_script("window.__ymFetchVStopRecord && window.__ymFetchVStopRecord();");
        }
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
                    self.can_record_blob = false;
                    self.stop_recording();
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
                self.can_record_blob = false;
                self.url = url.clone();
                self.loading = true;
                #[cfg(any(target_os = "windows", target_os = "macos"))]
                platform::load_url(&url);
                Some(url)
            }
            BrowserEvent::AdBlocked
            | BrowserEvent::CaptureLinkRequested
            | BrowserEvent::NewDownloadRequested
            | BrowserEvent::DspChanged(_) => None,
            BrowserEvent::MediaDetected(streams) => {
                self.detected_media = streams.first().cloned();
                self.detected_streams = streams;
                None
            }
            BrowserEvent::BlobAvailabilityChanged(available) => {
                self.can_record_blob = available;
                None
            }
            BrowserEvent::RecordingTick { elapsed_secs, bytes } => {
                self.recording = true;
                self.recording_secs = elapsed_secs;
                self.recording_bytes = bytes;
                None
            }
            BrowserEvent::RecordingFinished(_) => {
                self.recording = false;
                self.recording_secs = 0;
                self.recording_bytes = 0;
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

#[cfg(any(target_os = "windows", target_os = "macos", test))]
fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let clean = input.trim();
    if clean.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in clean.bytes() {
        if b == b'=' || b.is_ascii_whitespace() {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::decode_base64;

    #[test]
    fn decodes_base64_recording_chunks() {
        assert_eq!(decode_base64("SGVsbG8=").as_deref(), Some(b"Hello".as_slice()));
        assert_eq!(decode_base64("RmV0Y2hW").as_deref(), Some(b"FetchV".as_slice()));
        assert_eq!(decode_base64("").as_deref(), Some(b"".as_slice()));
        assert!(decode_base64("not*valid").is_none());
    }
}

