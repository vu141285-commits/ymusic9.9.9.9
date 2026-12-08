//! The download service over the app's YouTube session, ffmpeg and stores.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::future::BoxFuture;
use gpui_kit::component::WindowExt;
use gpui_kit::{App, AppContext, Window};
use serde_json::Value;
use ym_common::log::Logger;
use ym_download::spec::ResolvedVideo;
use ym_download::streams::{SpecRemint, SpecResolver};
use ym_download::{DownloadConfig, DownloadError, DownloadService};
use ym_engine::CookieJar;
use ym_engine::player::ContentPoRemint;
use ym_i18n::{Str, t, tf};
use ym_settings::SettingsStore;
use ym_store::MediaStore;
use ym_ytmedia::sabr::SabrHttp;

use crate::elevated_dialog::ConfirmDialog;
use crate::graph::{AppGraph, on_core};
use crate::youtube_session::YoutubeSessions;

/// Where finished downloads go: a `file://` folder URI, shared with the JVM app's key.
pub const DOWNLOAD_LOCATION_KEY: &str = "download.location";
pub const BROWSER_DSP_KEY: &str = "browser.dsp";
pub const DOWNLOAD_DSP_ENABLED_KEY: &str = "download.bakeDsp";
const MAX_CONCURRENT: usize = 3;

pub fn load_browser_dsp(settings: &dyn SettingsStore) -> ym_download::DspSettings {
    settings
        .get_raw(BROWSER_DSP_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<ym_download::DspSettings>(&raw).ok())
        .map(ym_download::DspSettings::clamped)
        .unwrap_or_default()
}

pub fn save_browser_dsp(settings: &dyn SettingsStore, dsp: ym_download::DspSettings, log: &Logger) {
    let raw = serde_json::to_string(&dsp.clamped()).unwrap_or_else(|_| "{}".to_owned());
    if let Err(error) = settings.put_raw(BROWSER_DSP_KEY, raw) {
        log.warn(&format!("DSP settings could not be saved: {error}"), None);
    }
}

pub fn download_dsp_enabled(settings: &dyn SettingsStore) -> bool {
    settings
        .get_raw(DOWNLOAD_DSP_ENABLED_KEY)
        .ok()
        .flatten()
        .is_none_or(|raw| raw != "0" && raw != "false")
}

pub fn set_download_dsp_enabled_async(enabled: bool, cx: &App) {
    let graph = cx.global::<AppGraph>();
    let (settings, log) = (graph.settings.clone(), graph.log.fork("downloads"));
    let raw = if enabled { "1" } else { "0" };
    graph.tokio.spawn_blocking(move || {
        if let Err(error) = settings.put_raw(DOWNLOAD_DSP_ENABLED_KEY, raw.to_owned()) {
            log.warn(&format!("DSP download flag could not be saved: {error}"), None);
        }
    });
}

pub fn active_download_dsp(settings: &dyn SettingsStore) -> Option<ym_download::DspSettings> {
    if !download_dsp_enabled(settings) {
        return None;
    }
    let dsp = load_browser_dsp(settings);
    dsp.is_active().then_some(dsp)
}

struct EngineResolver {
    sessions: Arc<YoutubeSessions>,
    log: Logger,
}

impl SpecResolver for EngineResolver {
    fn resolve<'a>(&'a self, video_id: &'a str) -> BoxFuture<'a, Result<ResolvedVideo, DownloadError>> {
        Box::pin(async move {
            let engine = self.sessions.get().await?.engine.clone();
            let response = engine.player_response(video_id, &self.log).await?;
            let po_token = engine.mint_content_po_token(video_id, &self.log).await?;
            ym_download::spec::resolve(video_id, &response, Some(&po_token))
        })
    }

    fn player_response<'a>(&'a self, video_id: &'a str) -> BoxFuture<'a, Result<Value, DownloadError>> {
        Box::pin(async move {
            let engine = self.sessions.get().await?.engine.clone();
            Ok(engine.player_response(video_id, &self.log).await?)
        })
    }

    fn remint<'a>(&'a self, video_id: &'a str) -> BoxFuture<'a, Result<SpecRemint, DownloadError>> {
        Box::pin(async move {
            let engine = self.sessions.get().await?.engine.clone();
            Ok(match engine.remint_content_po_token(video_id, &self.log).await? {
                ContentPoRemint::Minted(token) => {
                    let response = engine.player_response(video_id, &self.log).await?;
                    SpecRemint::Minted(Box::new(ym_download::spec::resolve(video_id, &response, Some(&token))?))
                }
                ContentPoRemint::PlayerAccepted => SpecRemint::PlayerAccepted,
                ContentPoRemint::Unavailable => SpecRemint::Unavailable,
            })
        })
    }
}

pub struct DownloadInputs {
    pub tokio: tokio::runtime::Handle,
    pub data_dir: PathBuf,
    pub http: ym_common::http::HttpClients,
    pub cookies: Arc<dyn CookieJar>,
    pub settings: Arc<dyn SettingsStore>,
    pub media: Arc<MediaStore>,
    pub sessions: Arc<YoutubeSessions>,
    pub player_cache: Option<Arc<ym_ytmedia::cache::MediaCache>>,
    pub log: Logger,
}

/// Blocking (opens SQLite): call from a worker.
pub fn open(inputs: DownloadInputs) -> Result<DownloadService, String> {
    let log = inputs.log;
    let data_log = log.fork("data-dir");
    let store = crate::data_files::open_database(&inputs.data_dir.join("downloads.db"), &data_log, |path| {
        ym_download::store::DownloadStore::open(path, log.clone())
    })
    .map_err(|error| format!("downloads.db: {error}"))?;
    let index = crate::data_files::open_database(
        &inputs.data_dir.join("download-segments.db"),
        &data_log,
        ym_ytmedia::segment_index::SegmentIndex::open,
    )
    .map_err(|error| format!("download-segments.db: {error}"))?;
    if let Err(error) = index.cleanup() {
        log.warn("old download segments could not be pruned", Some(&error));
    }
    let ffmpeg = ym_ffmpeg::find_binary();
    if ffmpeg.is_none() {
        log.warn("no ffmpeg binary: downloads offer M4A only", None);
    }
    let cookies = inputs.cookies;
    let settings = inputs.settings;
    let (folder_settings, dsp_settings, completion_settings) = (settings.clone(), settings.clone(), settings.clone());
    let media = inputs.media;
    let completion_log = log.fork("download-library");
    Ok(DownloadService::new(DownloadConfig {
        tokio: inputs.tokio,
        store: Arc::new(store),
        storage: Arc::new(ym_download::storage::DownloadStorage::new(inputs.data_dir.join("download-work"))),
        resolver: Arc::new(EngineResolver { sessions: inputs.sessions, log: log.fork("download-resolver") }),
        sabr: SabrHttp {
            client: inputs.http.not_following.clone(),
            user_agent: ym_ytmedia::YOUTUBE_USER_AGENT.to_owned(),
            cookies: Some(Arc::new(move |url| {
                let pairs = cookies.load_for_request(url).ok()?;
                (!pairs.is_empty())
                    .then(|| pairs.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; "))
            })),
        },
        client: inputs.http.following.clone(),
        ffmpeg: ffmpeg.map(ym_download::ffmpeg::Ffmpeg::new),
        segment_index: Some(Arc::new(index)),
        player_cache: inputs.player_cache,
        max_concurrent: MAX_CONCURRENT,
        folder: Arc::new(move || download_folder(folder_settings.as_ref())),
        dsp: Some(Arc::new(move || active_download_dsp(dsp_settings.as_ref()))),
        on_completed: Some(Arc::new(move |_, result| {
            let Some(file) = url::Url::parse(&result.uri).ok().and_then(|uri| uri.to_file_path().ok()) else {
                completion_log.warn(&format!("a finished download has no file path: {}", result.uri), None);
                return Box::pin(async {});
            };
            let (media, settings, log) = (media.clone(), completion_settings.clone(), completion_log.clone());
            Box::pin(async move {
                let blocking_log = log.clone();
                let registered = tokio::task::spawn_blocking(move || {
                    add_to_library(&media, settings.as_ref(), &file, &blocking_log)
                })
                .await;
                if let Err(error) = registered {
                    log.capture_error("registering a finished download in the library failed", &error);
                }
            })
        })),
        log,
    }))
}

/// The chosen download folder; none until the user picks one.
pub fn download_folder(settings: &dyn SettingsStore) -> Option<PathBuf> {
    let uri = settings.get_raw(DOWNLOAD_LOCATION_KEY).ok().flatten().filter(|uri| !uri.is_empty())?;
    // Rebuilt from components: a URI saved with a trailing slash still names the folder's Library entry.
    Some(url::Url::parse(&uri).ok()?.to_file_path().ok()?.components().collect())
}

/// The download location as the JVM app keeps it: the folder's `file://` URI, no trailing slash.
pub fn folder_uri(folder: &Path) -> String {
    ym_common::file_uri::to_file_uri(&folder.to_string_lossy())
}

/// Saves `folder` as the download location, off the UI thread.
pub fn save_download_folder(folder: &Path, cx: &App) {
    let graph = cx.global::<AppGraph>();
    let (settings, log, uri) = (graph.settings.clone(), graph.log.fork("downloads"), folder_uri(folder));
    graph.tokio.spawn_blocking(move || {
        if let Err(error) = settings.put_raw(DOWNLOAD_LOCATION_KEY, uri) {
            log.warn(&format!("the download folder could not be saved: {error}"), None);
        }
    });
}

/// Why a folder cannot take downloads, from a test write.
pub fn probe_download_folder(folder: &Path) -> Result<(), Str> {
    if !folder.is_dir() {
        return Err(Str::DownloadLocationMissing);
    }
    let probe = folder.join(".ymusic-write-test");
    match std::fs::write(&probe, b"") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => Err(Str::DownloadLocationReadOnly),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(Str::DownloadLocationMissing),
        Err(_) => Err(Str::DownloadLocationCannotCreate),
    }
}

/// Blocking: makes `folder` a Library folder (a new one becomes a root, an excluded one is included
/// again), the JVM app's `pickAndRegisterFolder`. Finished downloads are filed under its bucket.
pub fn register_download_folder(media: &MediaStore, folder: &Path) -> Result<(), ym_store::StoreError> {
    let path = folder.to_string_lossy();
    match media.find_bucket_by_uri(&path)? {
        Some(bucket) if bucket.excluded => media.set_bucket_excluded(bucket.id, false),
        Some(_) => Ok(()),
        None => {
            let name = folder
                .file_name()
                .map_or_else(|| path.clone().into_owned(), |name| name.to_string_lossy().into_owned());
            media.upsert_bucket(&path, &name, None).map(|_| ())
        }
    }
}

/// Blocking and long: what is already in the download folder shows up in the Library.
pub fn scan_download_folder(media: &MediaStore, history: &ym_history::PlayHistory, folder: &Path, log: &Logger) {
    match ym_store::scan_folder(media, ym_ffmpeg::FfmpegMetadataGetter::shared(), folder, &crate::QUITTING) {
        Ok(report) => {
            crate::library::follow_recoded(history, &report.recoded, log);
            for error in &report.errors {
                log.warn(&format!("scan skipped {}: {}", error.path.display(), error.message), None);
            }
        }
        Err(error) => log.warn("scanning the download folder failed", Some(&error)),
    }
}

/// After a test write, registers `folder` in the Library and saves it as the download location;
/// the folder's scan then runs on its own. The error is the message to show.
pub fn assign_download_folder(folder: PathBuf, cx: &App) -> impl Future<Output = Result<(), String>> + use<> {
    let graph = cx.global::<AppGraph>();
    let (media, settings, log) = (graph.media.clone(), graph.settings.clone(), graph.log.fork("download-folder"));
    let history = graph.history.clone();
    let assign = on_core(cx, async move {
        tokio::task::spawn_blocking(move || {
            probe_download_folder(&folder).map_err(|problem| t(problem).to_owned())?;
            if let Err(error) = register_download_folder(&media, &folder) {
                log.warn("R90600 the download folder could not be added to the Library", Some(&error));
                return Err(tf(Str::ErrorGeneric, &[&"R90600"]));
            }
            if let Err(error) = settings.put_raw(DOWNLOAD_LOCATION_KEY, folder_uri(&folder)) {
                log.warn(&format!("the download folder could not be saved: {error}"), None);
            }
            tokio::task::spawn_blocking(move || scan_download_folder(&media, &history, &folder, &log));
            Ok(())
        })
        .await
    });
    async move {
        match assign.await {
            Some(Ok(result)) => result,
            _ => Err(tf(Str::ErrorGeneric, &[&"R90600"])),
        }
    }
}

/// The OS folder picker; a pick that can hold downloads becomes the download location (and a
/// Library folder). None when canceled or refused, the reason shown in `window`.
pub fn pick_download_folder(window: &mut Window, cx: &mut App) -> impl Future<Output = Option<PathBuf>> + use<> {
    let pick =
        crate::desktop::file_dialog(rfd::AsyncFileDialog::new().set_title(t(Str::FolderPickerTitle)).pick_folder(), cx);
    let (handle, mut async_cx) = (window.window_handle(), cx.to_async());
    async move {
        let folder = pick.await?.path().to_path_buf();
        let assign = async_cx.update(|cx| assign_download_folder(folder.clone(), cx));
        match assign.await {
            Ok(()) => Some(folder),
            Err(problem) => {
                let _ = async_cx.update_window(handle, |_, window, cx| window.push_notification(problem, cx));
                None
            }
        }
    }
}

/// Blocking: the download folder while it still exists as a Library folder that is not excluded.
fn usable_folder(settings: &dyn SettingsStore, media: &MediaStore, log: &Logger) -> Option<PathBuf> {
    let folder = download_folder(settings).filter(|folder| folder.is_dir())?;
    match media.find_bucket_by_uri(&folder.to_string_lossy()) {
        // The JVM hasUsableDownloadLocation also needs the folder writable (canWriteFolder).
        Ok(Some(bucket)) if !bucket.excluded && probe_download_folder(&folder).is_ok() => Some(folder),
        Ok(_) => None,
        Err(error) => {
            log.warn("the download folder's Library entry could not be read", Some(&error));
            None
        }
    }
}

/// The download folder while it is usable, else the picker first (a cancel gives none): the JVM
/// app's start-time gate, so a removed or excluded Library folder is picked again.
pub fn usable_download_folder(window: &mut Window, cx: &mut App) -> impl Future<Output = Option<PathBuf>> + use<> {
    let graph = cx.global::<AppGraph>();
    let (settings, media, log) = (graph.settings.clone(), graph.media.clone(), graph.log.fork("downloads"));
    let check = on_core(cx, async move {
        tokio::task::spawn_blocking(move || usable_folder(settings.as_ref(), &media, &log)).await
    });
    let (handle, mut async_cx) = (window.window_handle(), cx.to_async());
    async move {
        if let Some(Ok(Some(folder))) = check.await {
            return Some(folder);
        }
        async_cx.update_window(handle, |_, window, cx| pick_download_folder(window, cx)).ok()?.await
    }
}

/// The Library's first folder, when it can hold downloads (a test write); blocking.
pub fn location_offer(media: &MediaStore, log: &Logger) -> Result<Option<ym_store::Bucket>, ym_store::StoreError> {
    let Some(root) = media.root_buckets()?.into_iter().next() else { return Ok(None) };
    let probe = Path::new(&root.uri).join(".ymusic-write-test");
    let writable = std::fs::write(&probe, b"").is_ok();
    if writable && let Err(error) = std::fs::remove_file(&probe) {
        log.warn("the download folder write test file could not be removed", Some(&error));
    }
    Ok(writable.then_some(root))
}

/// Offers `folder`, just added as the first Library folder, as the download location.
pub fn offer_download_location(folder: ym_store::Bucket, window: &mut Window, cx: &mut App) {
    let message = tf(Str::DownloadLocationPromptMessage, &[&folder.alias_name.clone().unwrap_or(folder.name.clone())]);
    let path = PathBuf::from(&folder.uri);
    ConfirmDialog::new(t(Str::MenuDownloadLocation), message, t(Str::DownloadLocationPromptSetDefault))
        .cancel(t(Str::DownloadLocationPromptNotNow))
        .open(window, cx, move |_, cx| save_download_folder(&path, cx));
}

/// Video ids already saved: Library files tagged with their YouTube id (the JVM
/// `rememberAvailableOffline`, `store.youtubeVideoIds()`).
pub fn offline_ids(cx: &App) -> impl Future<Output = HashSet<String>> + use<> {
    let graph = cx.global::<AppGraph>();
    let (media, log) = (graph.media.clone(), graph.log.fork("available-offline"));
    let load = on_core(cx, async move {
        let mut ids = HashSet::new();
        match tokio::task::spawn_blocking(move || media.youtube_video_ids()).await {
            Ok(Ok(library)) => ids.extend(library),
            Ok(Err(error)) => log.warn("library video ids could not be read", Some(&error)),
            Err(error) => log.warn("library video ids could not be read", Some(&error)),
        }
        ids
    });
    async move { load.await.unwrap_or_default() }
}

/// Files a finished download under the download location's Library bucket, probed like a scanned
/// file; no download location or no bucket for it adds nothing (the JVM app's
/// `registerCompletedDownload`).
fn add_to_library(media: &MediaStore, settings: &dyn SettingsStore, file: &Path, log: &Logger) {
    let Some(folder) = download_folder(settings) else { return };
    let bucket = match media.find_bucket_by_uri(&folder.to_string_lossy()) {
        Ok(Some(bucket)) => bucket,
        Ok(None) => return,
        Err(error) => {
            log.capture_error("registering a finished download in the library failed", &error);
            return;
        }
    };
    match ym_store::scan_file(media, ym_ffmpeg::FfmpegMetadataGetter::shared(), file, bucket.id) {
        Ok(report) => {
            for error in &report.errors {
                log.warn(&format!("a finished download was not indexed: {}", error.message), None);
            }
        }
        Err(error) => log.capture_error("registering a finished download in the library failed", &error),
    }
}

/// Media payload captured in the in-app browser for downloading.
#[derive(Clone)]
pub struct BrowserMediaRequest {
    pub url: String,
    pub audio_url: Option<String>,
    pub title: String,
    pub kind: crate::browser_view::DetectedMediaKind,
    pub referer: Option<String>,
    pub cookies: Option<String>,
}

/// One selectable stream / quality variant exposed to the browser download picker.
#[derive(Clone, Debug)]
pub struct StreamVariantOption {
    pub label: String,
    pub url: String,
    pub audio_url: Option<String>,
    pub kind: crate::browser_view::DetectedMediaKind,
}

/// Metadata returned when inspecting a captured browser stream before downloading.
#[derive(Clone, Debug)]
pub struct StreamProbeResult {
    pub drm_blocked: bool,
    pub aes_encrypted: bool,
    pub variants: Vec<StreamVariantOption>,
}

/// Probes a captured HLS/DASH/Direct stream to list available quality variants and check DRM.
pub fn probe_browser_stream(
    req: BrowserMediaRequest,
    cx: &App,
) -> impl std::future::Future<Output = Option<Result<StreamProbeResult, String>>> + use<> {
    let client = cx.global::<AppGraph>().http.following.clone();
    let vi = ym_i18n::current_locale().starts_with("vi");
    on_core(cx, async move {
        match req.kind {
            crate::browser_view::DetectedMediaKind::Hls => {
                let (base, body) = fetch_text_with_final_url(
                    &client,
                    &req.url,
                    req.referer.as_deref(),
                    req.cookies.as_deref(),
                )
                .await?;
                if has_hls_drm(&body) {
                    return Ok(StreamProbeResult { drm_blocked: true, aes_encrypted: false, variants: Vec::new() });
                }
                if body.contains("#EXT-X-STREAM-INF:") {
                    let variants = list_hls_variants(&base, &body);
                    if !variants.is_empty() {
                        return Ok(StreamProbeResult { drm_blocked: false, aes_encrypted: false, variants });
                    }
                }
                let aes_encrypted = body.lines().any(|l| {
                    let t = l.trim();
                    t.starts_with("#EXT-X-KEY:")
                        && parse_attribute(t, "METHOD").is_some_and(|m| m.eq_ignore_ascii_case("AES-128"))
                });
                let label = if vi { "HLS · Chất lượng mặc định" } else { "HLS · Default quality" }.to_owned();
                Ok(StreamProbeResult {
                    drm_blocked: false,
                    aes_encrypted,
                    variants: vec![StreamVariantOption {
                        label,
                        url: base.to_string(),
                        audio_url: None,
                        kind: crate::browser_view::DetectedMediaKind::Hls,
                    }],
                })
            }
            crate::browser_view::DetectedMediaKind::Dash => {
                let (base, body) = fetch_text_with_final_url(
                    &client,
                    &req.url,
                    req.referer.as_deref(),
                    req.cookies.as_deref(),
                )
                .await?;
                if has_dash_drm(&body) {
                    return Ok(StreamProbeResult { drm_blocked: true, aes_encrypted: false, variants: Vec::new() });
                }
                Ok(StreamProbeResult {
                    drm_blocked: false,
                    aes_encrypted: false,
                    variants: vec![StreamVariantOption {
                        label: "DASH · MP4".to_owned(),
                        url: base.to_string(),
                        audio_url: None,
                        kind: crate::browser_view::DetectedMediaKind::Dash,
                    }],
                })
            }
            crate::browser_view::DetectedMediaKind::Direct | crate::browser_view::DetectedMediaKind::YouTube => {
                Ok(StreamProbeResult {
                    drm_blocked: false,
                    aes_encrypted: false,
                    variants: vec![StreamVariantOption {
                        label: if vi { "Tệp video/nhạc gốc" } else { "Direct media file" }.to_owned(),
                        url: req.url,
                        audio_url: None,
                        kind: req.kind,
                    }],
                })
            }
        }
    })
}

/// Downloads a non-YouTube video/audio URL or stream manifest detected in the in-app browser
/// into the user's download folder and registers it in the Library.
pub fn download_browser_media(req: BrowserMediaRequest, window: &mut Window, cx: &mut App) {
    let folder_future = usable_download_folder(window, cx);
    let vi = ym_i18n::current_locale().starts_with("vi");
    window
        .spawn(cx, async move |cx| {
            let Some(folder) = folder_future.await else { return };
            let stem = {
                let cleaned = ym_download::names::from_title(&req.title);
                if cleaned.is_empty() { "video".to_owned() } else { cleaned }
            };
            let _ = cx.update(|window, cx| {
                let msg = if vi { format!("Đang tải video: {stem}...") } else { format!("Downloading: {stem}...") };
                window.push_notification(msg, cx);
            });

            let Ok((task, log)) = cx.update(|_, cx| {
                let graph = cx.global::<AppGraph>();
                let client = graph.http.following.clone();
                let media = graph.media.clone();
                let settings = graph.settings.clone();
                let log = graph.log.fork("browser-download");
                let run_log = log.clone();
                let task = on_core(cx, async move {
                    let result = match req.kind {
                        crate::browser_view::DetectedMediaKind::Hls => {
                            download_hls_media(
                                &client,
                                &req.url,
                                req.audio_url.as_deref(),
                                req.referer.as_deref(),
                                req.cookies.as_deref(),
                                &folder,
                                &stem,
                                vi,
                            )
                            .await
                        }
                        crate::browser_view::DetectedMediaKind::Dash => {
                            download_dash_media(
                                &client,
                                &req.url,
                                req.referer.as_deref(),
                                req.cookies.as_deref(),
                                &folder,
                                &stem,
                                vi,
                            )
                            .await
                        }
                        crate::browser_view::DetectedMediaKind::Direct
                        | crate::browser_view::DetectedMediaKind::YouTube => {
                            download_direct_file(
                                &client,
                                &req.url,
                                req.referer.as_deref(),
                                req.cookies.as_deref(),
                                &folder,
                                &stem,
                            )
                            .await
                        }
                    }?;

                    if let Some(dsp) = active_download_dsp(settings.as_ref())
                        && let Some(ffmpeg_bin) = ym_ffmpeg::find_binary()
                    {
                        maybe_apply_browser_dsp(ffmpeg_bin, &result.1, dsp, &run_log).await;
                    }

                    let index_path = result.1.clone();
                    let index_log = run_log.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        add_to_library(&media, settings.as_ref(), &index_path, &index_log);
                    })
                    .await;
                    Ok::<String, String>(result.0)
                });
                (task, log)
            }) else {
                return;
            };

            let Some(outcome) = task.await else { return };
            let _ = cx.update(|window, cx| match outcome {
                Ok(file_name) => {
                    let msg = if vi { format!("Đã tải xong: {file_name}") } else { format!("Downloaded: {file_name}") };
                    window.push_notification(msg, cx);
                }
                Err(err) => {
                    log.warn(&format!("browser media download failed: {err}"), None);
                    let msg = if vi { format!("Tải video thất bại: {err}") } else { format!("Download failed: {err}") };
                    window.push_notification(msg, cx);
                }
            });
        })
        .detach();
}

async fn maybe_apply_browser_dsp(
    ffmpeg_bin: PathBuf,
    target_path: &Path,
    dsp: ym_download::DspSettings,
    log: &Logger,
) {
    let Some(parent) = target_path.parent() else {
        return;
    };
    let extension = target_path.extension().and_then(|ext| ext.to_str()).unwrap_or("mp4");
    let work_dir = parent.join(format!(".ym-dsp-{}", uuid::Uuid::new_v4()));
    if tokio::fs::create_dir_all(&work_dir).await.is_err() {
        return;
    }
    let processed_path = work_dir.join(format!("processed.{extension}"));
    let ffmpeg = ym_download::ffmpeg::Ffmpeg::new(ffmpeg_bin);
    match ym_download::ffmpeg::apply_dsp_to_media_file(
        &ffmpeg,
        target_path,
        &processed_path,
        &work_dir,
        extension,
        dsp,
    )
    .await
    {
        Ok(true) => {
            let backup_path = work_dir.join("orig.bak");
            if tokio::fs::rename(target_path, &backup_path).await.is_ok() {
                if tokio::fs::rename(&processed_path, target_path).await.is_err() {
                    let _ = tokio::fs::rename(&backup_path, target_path).await;
                    log.warn("browser DSP replace failed; kept original file", None);
                }
            } else {
                log.warn("browser DSP backup move failed; kept original file", None);
            }
        }
        Ok(false) => {}
        Err(error) => {
            log.warn("browser DSP pass failed; kept original file", Some(&error));
        }
    }
    let _ = tokio::fs::remove_dir_all(&work_dir).await;
}

const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const CONCURRENT_SEGMENTS: usize = 5;

fn drm_error_message(vi: bool) -> String {
    if vi {
        "Video này được mã hóa bản quyền (DRM), không thể tải về".to_owned()
    } else {
        "This video is DRM-protected and cannot be downloaded".to_owned()
    }
}

fn shares_site_host(target: &url::Url, referer: &url::Url) -> bool {
    let (Some(th), Some(rh)) = (target.host_str(), referer.host_str()) else {
        return false;
    };
    let th = th.to_ascii_lowercase();
    let rh = rh.to_ascii_lowercase();
    if th == rh {
        return true;
    }
    let t_parts: Vec<&str> = th.split('.').collect();
    let r_parts: Vec<&str> = rh.split('.').collect();
    if t_parts.len() >= 2 && r_parts.len() >= 2 {
        return t_parts[t_parts.len() - 2..] == r_parts[r_parts.len() - 2..];
    }
    false
}

fn build_browser_request(
    client: &reqwest::Client,
    url: &str,
    referer: Option<&str>,
    cookies: Option<&str>,
) -> reqwest::RequestBuilder {
    let mut request = client.get(url).header(reqwest::header::USER_AGENT, BROWSER_USER_AGENT);
    let parsed_target = url::Url::parse(url).ok();
    let parsed_referer = referer.and_then(|r| if r.is_empty() { None } else { url::Url::parse(r).ok() });
    if let Some(referer_url) = referer.filter(|r| !r.is_empty()) {
        request = request.header(reqwest::header::REFERER, referer_url);
    }
    if let Some(ref_url) = &parsed_referer {
        if let Some(origin) = origin_header(ref_url) {
            request = request.header(reqwest::header::ORIGIN, origin);
        }
        if let (Some(target), Some(cookie_hdr)) = (&parsed_target, cookies.filter(|c| !c.trim().is_empty()))
            && shares_site_host(target, ref_url)
        {
            request = request.header(reqwest::header::COOKIE, cookie_hdr);
        }
    }
    request
}

fn origin_header(parsed: &url::Url) -> Option<String> {
    let host = parsed.host_str()?;
    match parsed.port() {
        Some(port) => Some(format!("{}://{host}:{port}", parsed.scheme())),
        None => Some(format!("{}://{host}", parsed.scheme())),
    }
}

async fn download_direct_file(
    client: &reqwest::Client,
    url: &str,
    referer: Option<&str>,
    cookies: Option<&str>,
    folder: &Path,
    stem: &str,
) -> Result<(String, PathBuf), String> {
    use tokio::io::AsyncWriteExt;

    let mut response = build_browser_request(client, url, referer, cookies)
        .send()
        .await
        .map_err(|err| err.to_string())?
        .error_for_status()
        .map_err(|err| err.to_string())?;
    let ext = infer_media_extension(url, response.headers().get(reqwest::header::CONTENT_TYPE));
    let file_name = ym_download::names::free_name(&format!("{stem}.{ext}"), |candidate| {
        folder.join(candidate).exists()
    });
    let dest_path = folder.join(&file_name);
    let tmp_path = folder.join(format!(".{file_name}.part"));
    let write_result: Result<(), String> = async {
        let mut file = tokio::fs::File::create(&tmp_path).await.map_err(|err| err.to_string())?;
        while let Some(chunk) = response.chunk().await.map_err(|err| err.to_string())? {
            file.write_all(&chunk).await.map_err(|err| err.to_string())?;
        }
        file.flush().await.map_err(|err| err.to_string())?;
        Ok(())
    }
    .await;
    if let Err(err) = write_result {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err);
    }
    if let Err(err) = tokio::fs::rename(&tmp_path, &dest_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err.to_string());
    }
    Ok((file_name, dest_path))
}

async fn fetch_text_with_final_url(
    client: &reqwest::Client,
    url: &str,
    referer: Option<&str>,
    cookies: Option<&str>,
) -> Result<(url::Url, String), String> {
    let response = build_browser_request(client, url, referer, cookies)
        .send()
        .await
        .map_err(|err| err.to_string())?
        .error_for_status()
        .map_err(|err| err.to_string())?;
    let final_url = response.url().clone();
    let body = response.text().await.map_err(|err| err.to_string())?;
    Ok((final_url, body))
}

async fn fetch_bytes(
    client: &reqwest::Client,
    url: &str,
    referer: Option<&str>,
    cookies: Option<&str>,
) -> Result<Vec<u8>, String> {
    let response = build_browser_request(client, url, referer, cookies)
        .send()
        .await
        .map_err(|err| err.to_string())?
        .error_for_status()
        .map_err(|err| err.to_string())?;
    response.bytes().await.map(|b| b.to_vec()).map_err(|err| err.to_string())
}

fn has_hls_drm(manifest: &str) -> bool {
    let upper = manifest.to_ascii_uppercase();
    upper.contains("METHOD=SAMPLE-AES")
        || upper.contains("COM.WIDEVINE")
        || upper.contains("EDEF8BA9")
        || upper.contains("SKD://")
        || upper.contains("COM.APPLE.FPS")
}

fn has_dash_drm(manifest: &str) -> bool {
    let upper = manifest.to_ascii_uppercase();
    upper.contains("CONTENTPROTECTION") || upper.contains("CENC:DEFAULT_KID") || upper.contains("EDEF8BA9")
}

fn parse_attribute<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=");
    let pos = line.find(&needle)?;
    let rest = &line[pos + needle.len()..];
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        Some(&quoted[..end])
    } else {
        let end = rest.find(',').unwrap_or(rest.len());
        Some(rest[..end].trim())
    }
}

#[derive(Clone)]
struct HlsKeySpec {
    uri: String,
    explicit_iv: Option<[u8; 16]>,
    sequence: u64,
}

#[derive(Clone)]
struct HlsSegment {
    url: String,
    key: Option<HlsKeySpec>,
}

struct HlsSegments {
    has_init_map: bool,
    items: Vec<HlsSegment>,
}

fn parse_hex_iv(raw: &str) -> Option<[u8; 16]> {
    let hex = raw.trim().strip_prefix("0x").or_else(|| raw.trim().strip_prefix("0X"))?;
    let padded = format!("{hex:0>32}");
    if padded.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (idx, chunk) in padded.as_bytes().chunks_exact(2).enumerate() {
        let s = std::str::from_utf8(chunk).ok()?;
        out[idx] = u8::from_str_radix(s, 16).ok()?;
    }
    Some(out)
}

fn sequence_iv(seq: u64) -> [u8; 16] {
    let mut iv = [0u8; 16];
    iv[8..16].copy_from_slice(&seq.to_be_bytes());
    iv
}

fn parse_hls_segments(base: &url::Url, manifest: &str, vi: bool) -> Result<HlsSegments, String> {
    if has_hls_drm(manifest) {
        return Err(drm_error_message(vi));
    }
    let mut items = Vec::new();
    let mut has_init_map = false;
    let mut init_added = false;
    let mut media_seq: u64 = 0;
    let mut active_key: Option<(String, Option<[u8; 16]>)> = None;

    for raw_line in manifest.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(seq_str) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            if let Ok(parsed) = seq_str.trim().parse::<u64>() {
                media_seq = parsed;
            }
            continue;
        }
        if line.starts_with("#EXT-X-KEY:") {
            let method = parse_attribute(line, "METHOD").unwrap_or("NONE").to_ascii_uppercase();
            if method == "NONE" {
                active_key = None;
                continue;
            }
            if method == "AES-128" {
                let key_uri = parse_attribute(line, "URI")
                    .and_then(|u| base.join(u).ok())
                    .map(|u| u.to_string())
                    .ok_or_else(|| {
                        if vi {
                            "Thiếu đường dẫn khóa giải mã AES-128 trong playlist".to_owned()
                        } else {
                            "Missing AES-128 key URI in playlist".to_owned()
                        }
                    })?;
                let explicit_iv = parse_attribute(line, "IV").and_then(parse_hex_iv);
                active_key = Some((key_uri, explicit_iv));
                continue;
            }
            if method.contains("SAMPLE-AES") {
                return Err(drm_error_message(vi));
            }
            return Err(if vi {
                format!("Stream HLS được mã hóa ({method}), hiện chưa hỗ trợ tải")
            } else {
                format!("Encrypted HLS stream ({method}) is not supported")
            });
        }
        if line.starts_with("#EXT-X-MAP:") {
            has_init_map = true;
            if !init_added
                && let Some(uri) = parse_attribute(line, "URI")
                && let Ok(resolved) = base.join(uri)
            {
                let key = active_key.as_ref().map(|(uri, explicit_iv)| HlsKeySpec {
                    uri: uri.clone(),
                    explicit_iv: *explicit_iv,
                    sequence: media_seq,
                });
                items.push(HlsSegment { url: resolved.to_string(), key });
                init_added = true;
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Ok(resolved) = base.join(line) {
            let key = active_key.as_ref().map(|(uri, explicit_iv)| HlsKeySpec {
                uri: uri.clone(),
                explicit_iv: *explicit_iv,
                sequence: media_seq,
            });
            items.push(HlsSegment { url: resolved.to_string(), key });
            media_seq = media_seq.saturating_add(1);
        }
    }
    if items.is_empty() {
        return Err(if vi {
            "Không tìm thấy phân đoạn video trong danh sách phát HLS".to_owned()
        } else {
            "No segments found in HLS playlist".to_owned()
        });
    }
    Ok(HlsSegments { has_init_map, items })
}

struct ParsedVariant {
    height: u32,
    bandwidth: u64,
    label: String,
    video_url: String,
    audio_url: Option<String>,
}

fn parse_hls_master(base: &url::Url, master: &str) -> Vec<ParsedVariant> {
    let mut audio_groups: Vec<(Option<String>, bool, String)> = Vec::new();
    for raw_line in master.lines() {
        let line = raw_line.trim();
        if line.starts_with("#EXT-X-MEDIA:") && line.contains("TYPE=AUDIO")
            && let Some(uri) = parse_attribute(line, "URI")
            && let Ok(resolved) = base.join(uri)
        {
            let group_id = parse_attribute(line, "GROUP-ID").map(str::to_owned);
            let is_default = parse_attribute(line, "DEFAULT")
                .is_some_and(|v| v.eq_ignore_ascii_case("YES"));
            audio_groups.push((group_id, is_default, resolved.to_string()));
        }
    }

    let mut variants = Vec::new();
    let mut lines = master.lines();
    loop {
        let Some(raw_line) = lines.next() else {
            break;
        };
        let line = raw_line.trim();
        if !line.starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        let bw = parse_attribute(line, "BANDWIDTH")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let resolution = parse_attribute(line, "RESOLUTION").map(str::to_owned);
        let height = resolution
            .as_deref()
            .and_then(|r| r.split('x').nth(1))
            .and_then(|h| h.parse::<u32>().ok())
            .unwrap_or(0);
        let audio_group = parse_attribute(line, "AUDIO").map(str::to_owned);
        let uri_line = lines.find_map(|next| {
            let trimmed = next.trim();
            (!trimmed.is_empty() && !trimmed.starts_with('#')).then_some(trimmed)
        });
        if let Some(uri) = uri_line
            && let Ok(resolved) = base.join(uri)
        {
            let video_url = resolved.to_string();
            let audio_url = audio_group.as_deref().and_then(|group| {
                audio_groups
                    .iter()
                    .find(|(gid, is_def, _)| gid.as_deref() == Some(group) && *is_def)
                    .or_else(|| audio_groups.iter().find(|(gid, _, _)| gid.as_deref() == Some(group)))
                    .map(|(_, _, url)| url.clone())
            });
            let label = match (height, bw) {
                (h, b) if h > 0 && b > 0 => format!("{h}p · {:.1} Mbps", b as f64 / 1_000_000.0),
                (h, _) if h > 0 => format!("{h}p"),
                (_, b) if b > 0 => format!("{:.1} Mbps", b as f64 / 1_000_000.0),
                _ => "HLS".to_owned(),
            };
            if !variants.iter().any(|existing: &ParsedVariant| existing.video_url == video_url) {
                variants.push(ParsedVariant { height, bandwidth: bw, label, video_url, audio_url });
            }
        }
    }

    variants.sort_by(|a, b| b.height.cmp(&a.height).then_with(|| b.bandwidth.cmp(&a.bandwidth)));
    variants
}

fn list_hls_variants(base: &url::Url, master: &str) -> Vec<StreamVariantOption> {
    parse_hls_master(base, master)
        .into_iter()
        .map(|v| StreamVariantOption {
            label: v.label,
            url: v.video_url,
            audio_url: v.audio_url,
            kind: crate::browser_view::DetectedMediaKind::Hls,
        })
        .collect()
}

fn pick_best_hls_variants(base: &url::Url, master: &str) -> (Option<String>, Option<String>) {
    let variants = parse_hls_master(base, master);
    match variants.into_iter().next() {
        Some(best) => (Some(best.video_url), best.audio_url),
        None => (None, None),
    }
}

// --- Pure-Rust AES-128-CBC (FIPS 197) for standard #EXT-X-KEY:METHOD=AES-128 HLS streams ---

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1b;
        }
        b >>= 1;
    }
    p
}

fn gf_inv(a: u8) -> u8 {
    if a == 0 {
        return 0;
    }
    // Fermat's little theorem in GF(2^8): a^(-1) = a^254.
    let mut res = 1u8;
    let mut base = a;
    let mut exp = 254u8;
    while exp > 0 {
        if (exp & 1) != 0 {
            res = gf_mul(res, base);
        }
        base = gf_mul(base, base);
        exp >>= 1;
    }
    res
}

fn aes_tables() -> &'static ([u8; 256], [u8; 256]) {
    static TABLES: std::sync::OnceLock<([u8; 256], [u8; 256])> = std::sync::OnceLock::new();
    TABLES.get_or_init(|| {
        let mut sbox = [0u8; 256];
        let mut inv = [0u8; 256];
        for i in 0..=255u8 {
            let b = gf_inv(i);
            let s = b ^ b.rotate_left(1) ^ b.rotate_left(2) ^ b.rotate_left(3) ^ b.rotate_left(4) ^ 0x63;
            sbox[i as usize] = s;
            inv[s as usize] = i;
        }
        (sbox, inv)
    })
}

fn aes128_round_keys(key: &[u8; 16]) -> [[u8; 16]; 11] {
    const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];
    let (sbox, _) = aes_tables();
    let mut w = [0u8; 176];
    w[..16].copy_from_slice(key);
    for word_idx in 4..44 {
        let prev = word_idx * 4;
        let mut t = [w[prev - 4], w[prev - 3], w[prev - 2], w[prev - 1]];
        if word_idx % 4 == 0 {
            t = [sbox[t[1] as usize], sbox[t[2] as usize], sbox[t[3] as usize], sbox[t[0] as usize]];
            t[0] ^= RCON[word_idx / 4 - 1];
        }
        for i in 0..4 {
            w[prev + i] = w[prev - 16 + i] ^ t[i];
        }
    }
    let mut rk = [[0u8; 16]; 11];
    for (round, slot) in rk.iter_mut().enumerate() {
        slot.copy_from_slice(&w[round * 16..(round + 1) * 16]);
    }
    rk
}

fn aes128_decrypt_block(rk: &[[u8; 16]; 11], block: &[u8]) -> [u8; 16] {
    let (_, inv_sbox) = aes_tables();
    let mut s = [0u8; 16];
    s.copy_from_slice(block);

    for (dst, k) in s.iter_mut().zip(rk[10].iter()) {
        *dst ^= *k;
    }

    for round in (1..=9).rev() {
        // InvShiftRows
        let t1 = s[13];
        s[13] = s[9];
        s[9] = s[5];
        s[5] = s[1];
        s[1] = t1;
        s.swap(2, 10);
        s.swap(6, 14);
        let t3 = s[3];
        s[3] = s[7];
        s[7] = s[11];
        s[11] = s[15];
        s[15] = t3;

        // InvSubBytes + AddRoundKey
        for (idx, byte) in s.iter_mut().enumerate() {
            *byte = inv_sbox[*byte as usize] ^ rk[round][idx];
        }

        // InvMixColumns
        for col in 0..4 {
            let i = col * 4;
            let (s0, s1, s2, s3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
            s[i] = gf_mul(0x0e, s0) ^ gf_mul(0x0b, s1) ^ gf_mul(0x0d, s2) ^ gf_mul(0x09, s3);
            s[i + 1] = gf_mul(0x09, s0) ^ gf_mul(0x0e, s1) ^ gf_mul(0x0b, s2) ^ gf_mul(0x0d, s3);
            s[i + 2] = gf_mul(0x0d, s0) ^ gf_mul(0x09, s1) ^ gf_mul(0x0e, s2) ^ gf_mul(0x0b, s3);
            s[i + 3] = gf_mul(0x0b, s0) ^ gf_mul(0x0d, s1) ^ gf_mul(0x09, s2) ^ gf_mul(0x0e, s3);
        }
    }

    // Final round
    let t1 = s[13];
    s[13] = s[9];
    s[9] = s[5];
    s[5] = s[1];
    s[1] = t1;
    s.swap(2, 10);
    s.swap(6, 14);
    let t3 = s[3];
    s[3] = s[7];
    s[7] = s[11];
    s[11] = s[15];
    s[15] = t3;

    for (idx, byte) in s.iter_mut().enumerate() {
        *byte = inv_sbox[*byte as usize] ^ rk[0][idx];
    }
    s
}

fn aes128_cbc_decrypt(key: &[u8; 16], iv: &[u8; 16], data: &[u8]) -> Result<Vec<u8>, String> {
    if data.is_empty() || data.len() % 16 != 0 {
        return Err("invalid AES-128 segment length".to_owned());
    }
    let rk = aes128_round_keys(key);
    let mut out = Vec::with_capacity(data.len());
    let mut prev = *iv;
    for chunk in data.chunks_exact(16) {
        let mut plain = aes128_decrypt_block(&rk, chunk);
        for (dst, p) in plain.iter_mut().zip(prev.iter()) {
            *dst ^= *p;
        }
        out.extend_from_slice(&plain);
        prev.copy_from_slice(chunk);
    }
    if let Some(&pad) = out.last() {
        let pad_len = pad as usize;
        if (1..=16).contains(&pad_len)
            && out[out.len() - pad_len..].iter().all(|&b| b == pad)
        {
            out.truncate(out.len() - pad_len);
        }
    }
    Ok(out)
}

async fn download_hls_segments_to_file(
    client: &reqwest::Client,
    segments: &[HlsSegment],
    referer: Option<&str>,
    cookies: Option<&str>,
    dest_file: &Path,
) -> Result<(), String> {
    use futures::StreamExt;
    use tokio::io::AsyncWriteExt;

    let mut key_cache: std::collections::HashMap<String, [u8; 16]> = std::collections::HashMap::new();
    for seg in segments {
        if let Some(ref key_spec) = seg.key
            && !key_cache.contains_key(&key_spec.uri)
        {
            let bytes = fetch_bytes(client, &key_spec.uri, referer, cookies).await?;
            let key: [u8; 16] = bytes
                .try_into()
                .map_err(|_| "invalid AES-128 key size (expected 16 bytes)".to_owned())?;
            key_cache.insert(key_spec.uri.clone(), key);
        }
    }

    let key_map = Arc::new(key_cache);
    let jobs = segments.iter().cloned().map(|seg| {
        let client = client.clone();
        let ref_owned = referer.map(str::to_owned);
        let ck_owned = cookies.map(str::to_owned);
        let key_map = Arc::clone(&key_map);
        async move {
            let raw = fetch_bytes(&client, &seg.url, ref_owned.as_deref(), ck_owned.as_deref()).await?;
            if let Some(ref key_spec) = seg.key {
                let key = key_map.get(&key_spec.uri).ok_or_else(|| "missing AES-128 key".to_owned())?;
                let iv = key_spec.explicit_iv.unwrap_or_else(|| sequence_iv(key_spec.sequence));
                aes128_cbc_decrypt(key, &iv, &raw)
            } else {
                Ok(raw)
            }
        }
    });

    let mut stream = futures::stream::iter(jobs).buffered(CONCURRENT_SEGMENTS);
    let mut file = tokio::fs::File::create(dest_file).await.map_err(|err| err.to_string())?;
    while let Some(res) = stream.next().await {
        let bytes = res?;
        file.write_all(&bytes).await.map_err(|err| err.to_string())?;
    }
    file.flush().await.map_err(|err| err.to_string())?;
    Ok(())
}

async fn download_urls_to_file(
    client: &reqwest::Client,
    urls: &[String],
    referer: Option<&str>,
    cookies: Option<&str>,
    dest_file: &Path,
) -> Result<(), String> {
    let wrapped: Vec<HlsSegment> = urls.iter().map(|u| HlsSegment { url: u.clone(), key: None }).collect();
    download_hls_segments_to_file(client, &wrapped, referer, cookies, dest_file).await
}

async fn download_hls_media(
    client: &reqwest::Client,
    url: &str,
    audio_override: Option<&str>,
    referer: Option<&str>,
    cookies: Option<&str>,
    folder: &Path,
    stem: &str,
    vi: bool,
) -> Result<(String, PathBuf), String> {
    let (playlist_base, playlist_body) = fetch_text_with_final_url(client, url, referer, cookies).await?;
    if has_hls_drm(&playlist_body) {
        return Err(drm_error_message(vi));
    }

    let (video_base, video_body, audio_playlist) = if playlist_body.contains("#EXT-X-STREAM-INF:") {
        let (Some(video_variant_url), picked_audio_url) = pick_best_hls_variants(&playlist_base, &playlist_body) else {
            return Err(if vi {
                "Không đọc được danh sách luồng phát HLS".to_owned()
            } else {
                "Could not resolve HLS master playlist variants".to_owned()
            });
        };
        let audio_variant_url = audio_override.map(str::to_owned).or(picked_audio_url);
        let (vb, vbody) = fetch_text_with_final_url(client, &video_variant_url, referer, cookies).await?;
        let audio = match audio_variant_url {
            Some(audio_url) if audio_url != video_variant_url => {
                Some(fetch_text_with_final_url(client, &audio_url, referer, cookies).await?)
            }
            _ => None,
        };
        (vb, vbody, audio)
    } else {
        let audio = match audio_override {
            Some(audio_url) if audio_url != playlist_base.as_str() => {
                Some(fetch_text_with_final_url(client, audio_url, referer, cookies).await?)
            }
            _ => None,
        };
        (playlist_base, playlist_body, audio)
    };

    let video_segments = parse_hls_segments(&video_base, &video_body, vi)?;
    let audio_segments = match audio_playlist {
        Some((ab, abody)) => Some(parse_hls_segments(&ab, &abody, vi)?),
        None => None,
    };

    let temp_dir = folder.join(format!(".ym-hls-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(&temp_dir).await.map_err(|err| err.to_string())?;

    let outcome = async {
        let video_part = temp_dir.join("video.part");
        download_hls_segments_to_file(client, &video_segments.items, referer, cookies, &video_part).await?;

        let audio_part = if let Some(ref a_segs) = audio_segments {
            let path = temp_dir.join("audio.part");
            download_hls_segments_to_file(client, &a_segs.items, referer, cookies, &path).await?;
            Some(path)
        } else {
            None
        };

        mux_parts_to_folder(
            folder,
            stem,
            &temp_dir,
            &video_part,
            audio_part.as_deref(),
            video_segments.has_init_map,
            vi,
        )
        .await
    }
    .await;

    let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    outcome
}

async fn mux_parts_to_folder(
    folder: &Path,
    stem: &str,
    temp_dir: &Path,
    video_part: &Path,
    audio_part: Option<&Path>,
    has_init_map: bool,
    vi: bool,
) -> Result<(String, PathBuf), String> {
    if let Some(ffmpeg_bin) = ym_ffmpeg::find_binary() {
        let ffmpeg = ym_download::ffmpeg::Ffmpeg::new(ffmpeg_bin);
        let tmp_mp4 = temp_dir.join("out.mp4");
        let file_name = ym_download::names::free_name(&format!("{stem}.mp4"), |candidate| {
            folder.join(candidate).exists()
        });
        let dest_path = folder.join(&file_name);

        let mux_res = if let Some(a_path) = audio_part {
            let empty_meta = Vec::new();
            let args = ym_download::ffmpeg::mux_args(video_part, a_path, &tmp_mp4, &[], &empty_meta, false);
            ffmpeg.run(args, None).await
        } else {
            let remux_args = |adtstoasc: bool| -> Vec<String> {
                let mut args = vec![
                    "-i".to_owned(),
                    format!("file:{}", video_part.display()),
                    "-c".to_owned(),
                    "copy".to_owned(),
                ];
                if adtstoasc {
                    args.extend(["-bsf:a".to_owned(), "aac_adtstoasc".to_owned()]);
                }
                args.extend([
                    "-movflags".to_owned(),
                    "+faststart".to_owned(),
                    "-f".to_owned(),
                    "mp4".to_owned(),
                    format!("file:{}", tmp_mp4.display()),
                ]);
                args
            };
            let first = ffmpeg.run(remux_args(false), None).await;
            if first.is_err() && !has_init_map {
                ffmpeg.run(remux_args(true), None).await
            } else {
                first
            }
        };

        if mux_res.is_ok() && tmp_mp4.is_file() {
            tokio::fs::rename(&tmp_mp4, &dest_path).await.map_err(|err| err.to_string())?;
            return Ok((file_name, dest_path));
        }
        if audio_part.is_none() {
            let ext = if has_init_map { "mp4" } else { "ts" };
            let fallback_name = ym_download::names::free_name(&format!("{stem}.{ext}"), |candidate| {
                folder.join(candidate).exists()
            });
            let fallback_dest = folder.join(&fallback_name);
            tokio::fs::rename(video_part, &fallback_dest).await.map_err(|err| err.to_string())?;
            return Ok((fallback_name, fallback_dest));
        }
        return Err(mux_res.err().map_or_else(|| "ffmpeg mux produced no output".to_owned(), |err| err.to_string()));
    }

    if audio_part.is_some() {
        return Err(if vi {
            "Không tìm thấy FFmpeg để ghép âm thanh và hình ảnh".to_owned()
        } else {
            "FFmpeg binary not found to mux video and audio streams".to_owned()
        });
    }
    let ext = if has_init_map { "mp4" } else { "ts" };
    let file_name = ym_download::names::free_name(&format!("{stem}.{ext}"), |candidate| {
        folder.join(candidate).exists()
    });
    let dest_path = folder.join(&file_name);
    tokio::fs::rename(video_part, &dest_path).await.map_err(|err| err.to_string())?;
    Ok((file_name, dest_path))
}

fn xml_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    for quote in ['"', '\''] {
        let needle = format!("{name}={quote}");
        if let Some(pos) = tag.find(&needle) {
            let rest = &tag[pos + needle.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(&rest[..end]);
            }
        }
    }
    None
}

fn parse_iso8601_duration_secs(raw: &str) -> Option<f64> {
    let s = raw.trim().strip_prefix("PT").or_else(|| raw.trim().strip_prefix("P"))?;
    let mut num = String::new();
    let mut total = 0.0f64;
    for ch in s.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            num.push(ch);
        } else if let Ok(v) = num.parse::<f64>() {
            match ch {
                'H' => total += v * 3600.0,
                'M' => total += v * 60.0,
                'S' => total += v,
                _ => {}
            }
            num.clear();
        }
    }
    (total > 0.0).then_some(total)
}

fn expand_dash_template(template: &str, rep_id: &str, number: u64, time: u64) -> String {
    let mut out = template.replace("$RepresentationID$", rep_id).replace("$$", "$");
    out = out.replace("$Number$", &number.to_string());
    out = out.replace("$Time$", &time.to_string());
    while let Some(start) = out.find("$Number%0") {
        if let Some(end_rel) = out[start + 9..].find("d$")
            && let Ok(width) = out[start + 9..start + 9 + end_rel].parse::<usize>()
        {
            let formatted = format!("{number:0width$}");
            out.replace_range(start..start + 9 + end_rel + 2, &formatted);
            continue;
        }
        break;
    }
    out
}

fn extract_dash_track_urls(base_url: &url::Url, body: &str, want_video: bool) -> Option<Vec<String>> {
    let duration_secs = body
        .find("<MPD")
        .and_then(|pos| body[pos..].find('>').map(|e| &body[pos..pos + e]))
        .and_then(|tag| xml_attr(tag, "mediaPresentationDuration"))
        .and_then(parse_iso8601_duration_secs);

    let mut search_from = 0usize;
    let mut best_track: Option<(u64, Vec<String>)> = None;

    while let Some(rel_start) = body[search_from..].find("<AdaptationSet") {
        let start = search_from + rel_start;
        let Some(rel_end) = body[start..].find("</AdaptationSet>") else { break };
        let set_xml = &body[start..start + rel_end];
        search_from = start + rel_end + "</AdaptationSet>".len();

        let set_open = set_xml.split('>').next().unwrap_or("");
        let set_mime = xml_attr(set_open, "mimeType").unwrap_or("").to_ascii_lowercase();
        let set_kind = xml_attr(set_open, "contentType").unwrap_or("").to_ascii_lowercase();
        let is_video = set_mime.starts_with("video/") || set_kind == "video";
        let is_audio = set_mime.starts_with("audio/") || set_kind == "audio";
        if (want_video && !is_video) || (!want_video && !is_audio) {
            // Check inner Representation mimeType if AdaptationSet omits it.
            let has_inner = if want_video {
                set_xml.contains("mimeType=\"video/") || set_xml.contains("mimeType='video/")
            } else {
                set_xml.contains("mimeType=\"audio/") || set_xml.contains("mimeType='audio/")
            };
            if !has_inner {
                continue;
            }
        }

        let set_template = set_xml
            .find("<SegmentTemplate")
            .and_then(|pos| set_xml[pos..].find("</SegmentTemplate>").or_else(|| set_xml[pos..].find('>')))
            .map(|end_rel| {
                let p = set_xml.find("<SegmentTemplate").unwrap();
                &set_xml[p..p + end_rel]
            });

        let mut rep_pos = 0usize;
        while let Some(r_rel) = set_xml[rep_pos..].find("<Representation") {
            let r_start = rep_pos + r_rel;
            let r_end = set_xml[r_start..]
                .find("</Representation>")
                .map(|e| r_start + e)
                .unwrap_or(set_xml.len());
            let rep_xml = &set_xml[r_start..r_end];
            rep_pos = r_end.min(set_xml.len());

            let rep_open = rep_xml.split('>').next().unwrap_or("");
            let rep_id = xml_attr(rep_open, "id").unwrap_or("0");
            let bw = xml_attr(rep_open, "bandwidth").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            let tpl = rep_xml
                .find("<SegmentTemplate")
                .map(|p| {
                    let tail = &rep_xml[p..];
                    let e = tail.find("</SegmentTemplate>").unwrap_or_else(|| tail.find('>').unwrap_or(tail.len()));
                    &tail[..e]
                })
                .or(set_template);
            let Some(tpl_xml) = tpl else { continue };
            let tpl_open = tpl_xml.split('>').next().unwrap_or("");
            let Some(media_tpl) = xml_attr(tpl_open, "media") else { continue };
            let start_num = xml_attr(tpl_open, "startNumber").and_then(|v| v.parse::<u64>().ok()).unwrap_or(1);

            let mut urls = Vec::new();
            if let Some(init_tpl) = xml_attr(tpl_open, "initialization") {
                let init_rel = expand_dash_template(init_tpl, rep_id, start_num, 0);
                if let Ok(u) = base_url.join(&init_rel) {
                    urls.push(u.to_string());
                }
            }

            if let Some(tl_pos) = tpl_xml.find("<SegmentTimeline>") {
                let tl_body = &tpl_xml[tl_pos..];
                let mut cur_time = 0u64;
                let mut cur_num = start_num;
                let mut s_scan = 0usize;
                while let Some(s_rel) = tl_body[s_scan..].find("<S ") {
                    let s_start = s_scan + s_rel;
                    let Some(s_end_rel) = tl_body[s_start..].find('>') else { break };
                    let s_tag = &tl_body[s_start..s_start + s_end_rel];
                    s_scan = s_start + s_end_rel + 1;
                    if let Some(t) = xml_attr(s_tag, "t").and_then(|v| v.parse::<u64>().ok()) {
                        cur_time = t;
                    }
                    let Some(d) = xml_attr(s_tag, "d").and_then(|v| v.parse::<u64>().ok()) else { continue };
                    let repeat = xml_attr(s_tag, "r").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                    if repeat < 0 {
                        continue;
                    }
                    for _ in 0..=repeat {
                        let rel = expand_dash_template(media_tpl, rep_id, cur_num, cur_time);
                        if let Ok(u) = base_url.join(&rel) {
                            urls.push(u.to_string());
                        }
                        cur_time = cur_time.saturating_add(d);
                        cur_num = cur_num.saturating_add(1);
                    }
                }
            } else if let (Some(dur), Some(total_secs)) =
                (xml_attr(tpl_open, "duration").and_then(|v| v.parse::<f64>().ok()), duration_secs)
            {
                let scale = xml_attr(tpl_open, "timescale")
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|s| *s > 0.0)
                    .unwrap_or(1.0);
                let seg_secs = dur / scale;
                if seg_secs > 0.0 {
                    let count = (total_secs / seg_secs).ceil().max(1.0).min(10_000.0) as u64;
                    for idx in 0..count {
                        let num = start_num + idx;
                        let rel = expand_dash_template(media_tpl, rep_id, num, idx.saturating_mul(dur as u64));
                        if let Ok(u) = base_url.join(&rel) {
                            urls.push(u.to_string());
                        }
                    }
                }
            }

            if !urls.is_empty() && best_track.as_ref().is_none_or(|(best_bw, _)| bw >= *best_bw) {
                best_track = Some((bw, urls));
            }
        }
    }

    best_track.map(|(_, urls)| urls)
}

async fn download_dash_media(
    client: &reqwest::Client,
    url: &str,
    referer: Option<&str>,
    cookies: Option<&str>,
    folder: &Path,
    stem: &str,
    vi: bool,
) -> Result<(String, PathBuf), String> {
    let (base_url, body) = fetch_text_with_final_url(client, url, referer, cookies).await?;
    if has_dash_drm(&body) {
        return Err(drm_error_message(vi));
    }

    if !body.contains("<SegmentTemplate")
        && let Some(start) = body.find("<BaseURL>")
        && let Some(end_rel) = body[start + 9..].find("</BaseURL>")
    {
        let raw_inner = body[start + 9..start + 9 + end_rel].trim();
        if !raw_inner.is_empty()
            && let Ok(resolved) = base_url.join(raw_inner)
        {
            return download_direct_file(client, resolved.as_str(), referer, cookies, folder, stem).await;
        }
    }

    let video_urls = extract_dash_track_urls(&base_url, &body, true);
    let audio_urls = extract_dash_track_urls(&base_url, &body, false);
    let Some(v_urls) = video_urls.or_else(|| audio_urls.clone()) else {
        return Err(if vi {
            "Luồng video DASH này không hỗ trợ hoặc thiếu danh sách phân đoạn".to_owned()
        } else {
            "Unsupported DASH manifest without BaseURL or SegmentTemplate".to_owned()
        });
    };
    let a_urls = if video_urls_present(&body) { audio_urls } else { None };

    let temp_dir = folder.join(format!(".ym-dash-{}", uuid::Uuid::new_v4()));
    tokio::fs::create_dir_all(&temp_dir).await.map_err(|err| err.to_string())?;

    let outcome = async {
        let video_part = temp_dir.join("video.part");
        download_urls_to_file(client, &v_urls, referer, cookies, &video_part).await?;
        let audio_part = if let Some(ref a_list) = a_urls {
            let path = temp_dir.join("audio.part");
            download_urls_to_file(client, a_list, referer, cookies, &path).await?;
            Some(path)
        } else {
            None
        };
        mux_parts_to_folder(folder, stem, &temp_dir, &video_part, audio_part.as_deref(), true, vi).await
    }
    .await;

    let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    outcome
}

fn video_urls_present(body: &str) -> bool {
    body.contains("mimeType=\"video/") || body.contains("mimeType='video/") || body.contains("contentType=\"video\"")
}

fn infer_media_extension(url: &str, content_type: Option<&reqwest::header::HeaderValue>) -> &'static str {
    if let Some(mime) = content_type.and_then(|value| value.to_str().ok()) {
        let base = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        match base.as_str() {
            "video/mp4" => return "mp4",
            "video/webm" => return "webm",
            "video/quicktime" => return "mov",
            "video/x-matroska" => return "mkv",
            "audio/mpeg" => return "mp3",
            "audio/mp4" | "audio/x-m4a" => return "m4a",
            "audio/aac" => return "aac",
            "audio/ogg" => return "ogg",
            "audio/opus" => return "opus",
            "audio/wav" | "audio/x-wav" => return "wav",
            "audio/x-ms-wma" | "audio/wma" => return "wma",
            _ => {}
        }
    }
    if let Ok(parsed) = url::Url::parse(url)
        && let Some(ext) = parsed
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            .and_then(|name| name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()))
    {
        return match ext.as_str() {
            "mp4" => "mp4",
            "webm" => "webm",
            "mov" => "mov",
            "mkv" => "mkv",
            "mp3" => "mp3",
            "m4a" => "m4a",
            "aac" => "aac",
            "ogg" => "ogg",
            "opus" => "opus",
            "wav" => "wav",
            "wma" => "wma",
            _ => "mp4",
        };
    }
    "mp4"
}


