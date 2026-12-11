//! The default component assets, the JVM app's Material glyphs and drawables, and the app logo.

use std::borrow::Cow;
use std::sync::{Arc, Mutex};

use gpui_kit::component::IconNamed;
use gpui_kit::{App, AssetSource, Img, RenderImage, Result, SharedString, img};

/// SponsorBlock's mark (the JVM app's ic_sponsor_block), a monochrome icon tinted by its text color.
pub const SPONSOR_BLOCK_ICON: &str = "brand/sponsor-block.svg";

/// The Telegram mark the JVM app's drawer shows (its `TelegramIcon`), monochrome, tinted by its text color.
pub const TELEGRAM_ICON: &str = "brand/telegram.svg";

/// Monochrome Bing ribbon mark, tinted by its text color.
pub const BING_ICON: &str = "brand/bing.svg";

const BING_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M5.71 2.02L9.5 3.35v12.82l5.74-3.32-2.78-1.3-.99-3.09 8.15 2.86v4.14L9.5 21.3l-3.79-2.12V2.02z"/></svg>"#;

/// Monochrome Gemini four-point sparkle mark, tinted by its text color.
pub const GEMINI_ICON: &str = "brand/gemini.svg";

const GEMINI_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M12 2C12 7.52 16.48 12 22 12C16.48 12 12 16.48 12 22C12 16.48 7.52 12 2 12C7.52 12 12 7.52 12 2Z"/></svg>"#;

/// Monochrome Google AI Studio dual-sparkle mark, tinted by its text color.
pub const AI_STUDIO_ICON: &str = "brand/ai-studio.svg";

const AI_STUDIO_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M11 2l2.1 5.9L19 10l-5.9 2.1L11 18l-2.1-5.9L3 10l5.9-2.1L11 2zm8 12l.9 2.1L22 17l-2.1.9L19 20l-.9-2.1L16 17l2.1-.9L19 14z"/></svg>"#;

/// Monochrome GitHub mark, tinted by its text color.
pub const GITHUB_ICON: &str = "brand/github.svg";

const GITHUB_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M12 2A10 10 0 0 0 2 12c0 4.42 2.87 8.17 6.84 9.5.5.08.66-.23.66-.5v-1.69c-2.77.6-3.36-1.34-3.36-1.34-.46-1.16-1.11-1.47-1.11-1.47-.91-.62.07-.6.07-.6 1 .07 1.53 1.03 1.53 1.03.87 1.52 2.34 1.07 2.91.83.09-.65.35-1.09.63-1.34-2.22-.25-4.55-1.11-4.55-4.92 0-1.11.38-2 1.03-2.71-.1-.25-.45-1.29.1-2.64 0 0 .84-.27 2.75 1.02.79-.22 1.65-.33 2.5-.33.85 0 1.71.11 2.5.33 1.91-1.29 2.75-1.02 2.75-1.02.55 1.35.2 2.39.1 2.64.65.71 1.03 1.6 1.03 2.71 0 3.82-2.34 4.66-4.57 4.91.36.31.69.92.69 1.85V21.5c0 .27.16.59.67.5C19.14 20.16 22 16.42 22 12A10 10 0 0 0 12 2Z"/></svg>"#;

/// Monochrome Grok mark, tinted by its text color.
pub const GROK_ICON: &str = "brand/grok.svg";

const GROK_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M12 3a9 9 0 1 0 9 9h-2.5a6.5 6.5 0 1 1-6.5-6.5c1.5 0 2.9.5 4 1.4l-9.2 11.4 1.9 1.5 11.2-13.9-1.9-1.5-1.1 1.4A8.96 8.96 0 0 0 12 3Z"/></svg>"#;

/// Monochrome GitHub Copilot visor mark, tinted by its text color.
pub const GITHUB_COPILOT_ICON: &str = "brand/github-copilot.svg";

const GITHUB_COPILOT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M12 4C7.8 4 5.2 6.3 4.6 9.6c-1.5.5-2.6 1.9-2.6 3.6v2.1c0 1.4.9 2.6 2.2 3 1.9 1.1 4.7 1.7 7.8 1.7s5.9-.6 7.8-1.7c1.3-.4 2.2-1.6 2.2-3v-2.1c0-1.7-1.1-3.1-2.6-3.6C18.8 6.3 16.2 4 12 4Zm-3.2 7.2c1.2 0 2.2 1 2.2 2.3s-1 2.3-2.2 2.3-2.2-1-2.2-2.3 1-2.3 2.2-2.3Zm6.4 0c1.2 0 2.2 1 2.2 2.3s-1 2.3-2.2 2.3-2.2-1-2.2-2.3 1-2.3 2.2-2.3Z"/></svg>"#;

/// Monochrome Microsoft Copilot ribbon mark, tinted by its text color.
pub const COPILOT_ICON: &str = "brand/copilot.svg";

const COPILOT_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M7.5 6C4.5 6 2 8.7 2 12s2.5 6 5.5 6c2 0 3.7-1.1 4.5-2.8.8 1.7 2.5 2.8 4.5 2.8 3 0 5.5-2.7 5.5-6s-2.5-6-5.5-6c-2 0-3.7 1.1-4.5 2.8C11.2 7.1 9.5 6 7.5 6Zm0 3c1.4 0 2.5 1.3 2.5 3s-1.1 3-2.5 3S5 13.7 5 12s1.1-3 2.5-3Zm9 0c1.4 0 2.5 1.3 2.5 3s-1.1 3-2.5 3S14 13.7 14 12s1.1-3 2.5-3Z"/></svg>"#;

/// Monochrome Pinterest P mark, tinted by its text color.
pub const PINTEREST_ICON: &str = "brand/pinterest.svg";

const PINTEREST_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M12 2C6.48 2 2 6.48 2 12c0 4.24 2.65 7.86 6.39 9.29-.09-.79-.17-2 .04-2.86.18-.78 1.18-5.02 1.18-5.02s-.3-.6-.3-1.49c0-1.4.81-2.44 1.82-2.44.86 0 1.27.64 1.27 1.41 0 .86-.55 2.15-.83 3.34-.24 1 .5 1.81 1.48 1.81 1.78 0 3.15-1.88 3.15-4.59 0-2.4-1.72-4.08-4.18-4.08-2.85 0-4.52 2.14-4.52 4.35 0 .86.33 1.78.75 2.28.08.1.09.19.07.29-.08.32-.25 1-.28 1.14-.04.18-.15.22-.34.13-1.25-.58-2.03-2.41-2.03-3.88 0-3.16 2.3-6.06 6.62-6.06 3.48 0 6.18 2.48 6.18 5.79 0 3.46-2.18 6.24-5.21 6.24-1.02 0-1.97-.53-2.3-1.15l-.63 2.39c-.23.87-.84 1.97-1.25 2.64.94.29 1.94.45 2.98.45 5.52 0 10-4.48 10-10S17.52 2 12 2Z"/></svg>"#;

/// Monochrome YouTube Music disc mark, tinted by its text color.
pub const YTMUSIC_WEB_ICON: &str = "brand/ytmusic-web.svg";

const YTMUSIC_WEB_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M12 2a10 10 0 1 0 10 10A10 10 0 0 0 12 2Zm0 15.6A5.6 5.6 0 1 1 17.6 12 5.6 5.6 0 0 1 12 17.6Zm-1.8-8.2v5.2L15 12l-4.8-2.6Z"/></svg>"#;

/// Monochrome YouTube play mark, tinted by its text color.
pub const YOUTUBE_ICON: &str = "brand/youtube.svg";

const YOUTUBE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" fill-rule="evenodd" d="M23.5 6.2a3 3 0 0 0-2.1-2.1C19.5 3.6 12 3.6 12 3.6s-7.5 0-9.4.5A3 3 0 0 0 .5 6.2 31.4 31.4 0 0 0 0 12a31.4 31.4 0 0 0 .5 5.8 3 3 0 0 0 2.1 2.1c1.9.5 9.4.5 9.4.5s7.5 0 9.4-.5a3 3 0 0 0 2.1-2.1A31.4 31.4 0 0 0 24 12a31.4 31.4 0 0 0-.5-5.8ZM9.6 15.6V8.4l6.3 3.6-6.3 3.6Z"/></svg>"#;

/// Monochrome cookie mark, tinted by its text color.
pub const COOKIE_ICON: &str = "brand/cookie.svg";

const COOKIE_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M21.95 10.99c-1.79-.03-3.7-1.95-2.68-4.22-2.97 1-5.78-1.59-5.19-4.56C7.11.74 2 6.41 2 12c0 5.52 4.48 10 10 10 5.89 0 10.54-5.08 9.95-11.01M8.5 15c-.83 0-1.5-.67-1.5-1.5S7.67 12 8.5 12s1.5.67 1.5 1.5S9.33 15 8.5 15m2-5C9.67 10 9 9.33 9 8.5S9.67 7 10.5 7s1.5.67 1.5 1.5-.67 1.5-1.5 1.5m4.5 6c-.55 0-1-.45-1-1s.45-1 1-1 1 .45 1 1-.45 1-1 1"/></svg>"#;

/// Monochrome Chrome wheel mark, tinted by its text color.
pub const CHROME_ICON: &str = "brand/chrome.svg";

const CHROME_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M12 2a10 10 0 0 0-8.66 5l4.33 7.5a5 5 0 0 1-.67-2.5 5 5 0 0 1 5-5h9.17A10 10 0 0 0 12 2Zm0 7a3 3 0 1 0 0 6 3 3 0 0 0 0-6Zm4.33 0A5 5 0 0 1 17 12a5 5 0 0 1-.67 2.5L12 22a10 10 0 0 0 9.66-13H16.33ZM7.67 16.5A5 5 0 0 1 7 12c0-.91.25-1.76.67-2.5L3.34 7A10 10 0 0 0 12 22l4.33-7.5A5 5 0 0 1 7.67 16.5Z"/></svg>"#;

/// Full-color Google Chrome wheel mark (48x48 viewBox).
const CHROME_COLOR_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" width="48" height="48"><circle cx="24" cy="24" r="22" fill="#FFFFFF"/><path fill="#EA4335" d="M5.542 12.029A22 22 0 0 1 43.596 14H24a10 10 0 0 0-8.66 15L5.542 12.029Z"/><path fill="#FBBC05" d="M43.596 14A22 22 0 0 1 22.862 45.971L32.66 29A10 10 0 0 0 24 14h19.596Z"/><path fill="#34A853" d="M22.862 45.971A22 22 0 0 1 5.542 12.029L15.34 29a10 10 0 0 0 17.32 0L22.862 45.971Z"/><circle cx="24" cy="24" r="10.2" fill="#FFFFFF"/><circle cx="24" cy="24" r="7.8" fill="#4285F4"/></svg>"##;

/// Monochrome AdGuard shield mark, tinted by its text color.
pub const ADGUARD_ICON: &str = "brand/adguard.svg";

const ADGUARD_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M12 2L4 5.2v5.9c0 5.1 3.4 9.8 8 10.9 4.6-1.1 8-5.8 8-10.9V5.2L12 2Zm-1.1 13.4L7.4 12l1.4-1.4 2.1 2.1 4.4-4.4 1.4 1.4-5.8 5.7Z"/></svg>"#;

/// Monochrome DNS 1.1.1.1 cloud mark, tinted by its text color.
pub const DNS_ICON: &str = "brand/dns-1111.svg";

const DNS_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M19.35 10.04A7.49 7.49 0 0 0 12 4C9.11 4 6.6 5.64 5.35 8.04A5.994 5.994 0 0 0 0 14c0 3.31 2.69 6 6 6h13c2.76 0 5-2.24 5-5 0-2.64-2.05-4.78-4.65-4.96ZM11.5 17v-3H9l4.5-6v3H16l-4.5 6Z"/></svg>"#;

/// Monochrome FetchV download-bolt mark, tinted by its text color.
pub const FETCHV_ICON: &str = "brand/fetchv.svg";

const FETCHV_SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path fill="currentColor" d="M12 2a10 10 0 1 0 10 10A10 10 0 0 0 12 2Zm1.1 3.5-3.4 6h2.6l-1.4 7 4.4-6.5h-2.7l3.5-6.5Z"/></svg>"#;

/// The JVM cookie guide's pointer (its `drawCursor` path), with the tip 5 across and 1 down in its 20 box.
pub const GUIDE_CURSOR_ICON: &str = "guide/cursor.svg";

macro_rules! material_icons {
    ($($(#[$doc:meta])* $name:ident => $file:literal,)*) => {
        /// The JVM app's Material glyphs (Apache-2.0), path data from Compose's material-icons 1.7.3,
        /// monochrome and tinted by their text color. An AutoMirrored one goes through
        /// `action_icon::auto_mirrored` where the JVM app's would mirror.
        #[derive(Clone, Copy)]
        pub enum MaterialIcon {
            $($(#[$doc])* $name,)*
        }

        impl MaterialIcon {
            const ALL: &[MaterialIcon] = &[$(MaterialIcon::$name,)*];

            fn asset_path(self) -> &'static str {
                match self {
                    $(MaterialIcon::$name => concat!("material/", $file, ".svg"),)*
                }
            }

            fn svg(self) -> &'static [u8] {
                match self {
                    $(MaterialIcon::$name => include_bytes!(concat!("../assets/material/", $file, ".svg")),)*
                }
            }
        }
    };
}

material_icons! {
    /// `Icons.Default.Menu`.
    Menu => "filled/menu",
    /// `Icons.Default.PlayArrow`.
    PlayArrow => "filled/play_arrow",
    /// `Icons.Default.Pause`.
    Pause => "filled/pause",
    /// `Icons.Default.SkipNext`.
    SkipNext => "filled/skip_next",
    /// `Icons.Default.SkipPrevious`.
    SkipPrevious => "filled/skip_previous",
    /// `Icons.Default.FastRewind`.
    FastRewind => "filled/fast_rewind",
    /// `Icons.Default.FastForward`.
    FastForward => "filled/fast_forward",
    /// `Icons.Default.Shuffle`.
    Shuffle => "filled/shuffle",
    /// `Icons.Default.Repeat`.
    Repeat => "filled/repeat",
    /// `Icons.Default.RepeatOne`.
    RepeatOne => "filled/repeat_one",
    /// `Icons.Default.Tune`.
    Tune => "filled/tune",
    /// `Icons.Default.Search`.
    Search => "filled/search",
    /// `Icons.Default.Close`.
    Close => "filled/close",
    /// `Icons.Default.Cancel`.
    Cancel => "filled/cancel",
    /// `Icons.Default.Check`.
    Check => "filled/check",
    /// `Icons.Default.Add`.
    Add => "filled/add",
    /// `Icons.Default.MoreVert`.
    MoreVert => "filled/more_vert",
    /// `Icons.Default.KeyboardArrowDown`.
    KeyboardArrowDown => "filled/keyboard_arrow_down",
    /// `Icons.Default.Fullscreen`.
    Fullscreen => "filled/fullscreen",
    /// `Icons.Default.FullscreenExit`.
    FullscreenExit => "filled/fullscreen_exit",
    /// `Icons.Default.FitScreen`.
    FitScreen => "filled/fit_screen",
    /// `Icons.Default.CropFree`.
    CropFree => "filled/crop_free",
    /// `Icons.Default.ClosedCaption`.
    ClosedCaption => "filled/closed_caption",
    /// `Icons.Default.DragHandle`.
    DragHandle => "filled/drag_handle",
    /// `Icons.Default.MusicNote`.
    MusicNote => "filled/music_note",
    /// `Icons.Default.Person`.
    Person => "filled/person",
    /// `Icons.Default.Album`.
    Album => "filled/album",
    /// `Icons.Default.Category`.
    Category => "filled/category",
    /// `Icons.Default.Folder`.
    Folder => "filled/folder",
    /// `Icons.Default.History`.
    History => "filled/history",
    /// `Icons.Default.Whatshot`.
    Whatshot => "filled/whatshot",
    /// `Icons.Default.Download`.
    Download => "filled/download",
    /// `Icons.Default.Refresh`.
    Refresh => "filled/refresh",
    /// `Icons.Default.ArrowUpward`.
    ArrowUpward => "filled/arrow_upward",
    /// `Icons.Default.ArrowDownward`.
    ArrowDownward => "filled/arrow_downward",
    /// `Icons.Default.VerticalAlignTop`.
    VerticalAlignTop => "filled/vertical_align_top",
    /// `Icons.Default.PlayCircleOutline`.
    PlayCircleOutline => "filled/play_circle_outline",
    /// `Icons.Default.StarBorder`.
    StarBorder => "filled/star_border",
    /// `Icons.Default.NorthWest`.
    NorthWest => "filled/north_west",
    /// `Icons.Default.ThumbUp`.
    ThumbUp => "filled/thumb_up",
    /// `Icons.Default.ThumbDown`.
    ThumbDown => "filled/thumb_down",
    /// `Icons.Default.Favorite`.
    Favorite => "filled/favorite",
    /// `Icons.Default.SelectAll`.
    SelectAll => "filled/select_all",
    /// `Icons.Default.GpsFixed`.
    GpsFixed => "filled/gps_fixed",
    /// `Icons.Outlined.OndemandVideo`.
    OndemandVideoOutlined => "outlined/ondemand_video",
    /// `Icons.Outlined.LibraryMusic`.
    LibraryMusicOutlined => "outlined/library_music",
    /// `Icons.Outlined.History`.
    HistoryOutlined => "outlined/history",
    /// `Icons.Outlined.FileDownload`.
    FileDownloadOutlined => "outlined/file_download",
    /// `Icons.Outlined.Settings`.
    SettingsOutlined => "outlined/settings",
    /// `Icons.Outlined.FavoriteBorder`.
    FavoriteBorderOutlined => "outlined/favorite_border",
    /// `Icons.Outlined.Home`.
    HomeOutlined => "outlined/home",
    /// `Icons.Outlined.MusicNote`.
    MusicNoteOutlined => "outlined/music_note",
    /// `Icons.Outlined.Person`.
    PersonOutlined => "outlined/person",
    /// `Icons.Outlined.Inbox`.
    InboxOutlined => "outlined/inbox",
    /// `Icons.Outlined.FilterAlt`.
    FilterAltOutlined => "outlined/filter_alt",
    /// `Icons.Outlined.Speed`.
    SpeedOutlined => "outlined/speed",
    /// `Icons.Outlined.Equalizer`.
    EqualizerOutlined => "outlined/equalizer",
    /// `Icons.Outlined.Info`.
    InfoOutlined => "outlined/info",
    /// `Icons.Outlined.Share`.
    ShareOutlined => "outlined/share",
    /// `Icons.Outlined.Lyrics`.
    LyricsOutlined => "outlined/lyrics",
    /// `Icons.Outlined.GraphicEq`.
    GraphicEqOutlined => "outlined/graphic_eq",
    /// `Icons.Outlined.Refresh`.
    RefreshOutlined => "outlined/refresh",
    /// `Icons.Outlined.ClosedCaptionOff`.
    ClosedCaptionOffOutlined => "outlined/closed_caption_off",
    /// `Icons.Outlined.Image`.
    ImageOutlined => "outlined/image",
    /// `Icons.Outlined.Folder`.
    FolderOutlined => "outlined/folder",
    /// `Icons.Outlined.InsertDriveFile`.
    InsertDriveFileOutlined => "outlined/insert_drive_file",
    /// `Icons.Outlined.HighQuality`.
    HighQualityOutlined => "outlined/high_quality",
    /// `Icons.Outlined.VolumeUp`.
    VolumeUpOutlined => "outlined/volume_up",
    /// `Icons.Outlined.Subtitles`.
    SubtitlesOutlined => "outlined/subtitles",
    /// `Icons.Outlined.ViewAgenda`.
    ViewAgendaOutlined => "outlined/view_agenda",
    /// `Icons.Outlined.RecordVoiceOver`.
    RecordVoiceOverOutlined => "outlined/record_voice_over",
    /// `Icons.Outlined.Edit`.
    EditOutlined => "outlined/edit",
    /// `Icons.Outlined.Headphones`.
    HeadphonesOutlined => "outlined/headphones",
    /// `Icons.Outlined.Videocam`.
    VideocamOutlined => "outlined/videocam",
    /// `Icons.Outlined.Delete`.
    DeleteOutlined => "outlined/delete",
    /// `Icons.Outlined.Schedule`.
    ScheduleOutlined => "outlined/schedule",
    /// `Icons.Outlined.ThumbUp`.
    ThumbUpOutlined => "outlined/thumb_up",
    /// `Icons.Outlined.ThumbDown`.
    ThumbDownOutlined => "outlined/thumb_down",
    /// `Icons.Outlined.PushPin`.
    PushPinOutlined => "outlined/push_pin",
    /// `Icons.Outlined.AccountCircle`.
    AccountCircleOutlined => "outlined/account_circle",
    /// `Icons.Outlined.Subscriptions`.
    SubscriptionsOutlined => "outlined/subscriptions",
    /// `Icons.Outlined.LibraryAdd`.
    LibraryAddOutlined => "outlined/library_add",
    /// `Icons.Outlined.RemoveCircleOutline`.
    RemoveCircleOutlineOutlined => "outlined/remove_circle_outline",
    /// `Icons.Outlined.Public`.
    PublicOutlined => "outlined/public",
    /// `Icons.Outlined.Email`.
    EmailOutlined => "outlined/email",
    /// `Icons.Rounded.CheckCircle`.
    CheckCircleRounded => "rounded/check_circle",
    /// `Icons.AutoMirrored.Filled.ArrowBack`.
    ArrowBack => "automirrored_filled/arrow_back",
    /// `Icons.AutoMirrored.Filled.KeyboardArrowRight`.
    KeyboardArrowRight => "automirrored_filled/keyboard_arrow_right",
    /// `Icons.AutoMirrored.Filled.PlaylistPlay`.
    PlaylistPlay => "automirrored_filled/playlist_play",
    /// `Icons.AutoMirrored.Filled.PlaylistAdd`.
    PlaylistAdd => "automirrored_filled/playlist_add",
    /// `Icons.AutoMirrored.Filled.PlaylistAddCheck`.
    PlaylistAddCheck => "automirrored_filled/playlist_add_check",
    /// `Icons.Default.PlaylistRemove`.
    PlaylistRemove => "filled/playlist_remove",
    /// `Icons.AutoMirrored.Filled.Sort`.
    Sort => "automirrored_filled/sort",
    /// `Icons.AutoMirrored.Filled.VolumeUp`.
    VolumeUp => "automirrored_filled/volume_up",
    /// `Icons.AutoMirrored.Filled.VolumeDown`.
    VolumeDown => "automirrored_filled/volume_down",
    /// `Icons.AutoMirrored.Filled.VolumeOff`.
    VolumeOff => "automirrored_filled/volume_off",
    /// `Icons.AutoMirrored.Filled.OpenInNew`.
    OpenInNew => "automirrored_filled/open_in_new",
    /// `Icons.AutoMirrored.Filled.Send`.
    Send => "automirrored_filled/send",
    /// `Icons.AutoMirrored.Outlined.Chat`.
    ChatOutlined => "automirrored_outlined/chat",
    /// `Icons.AutoMirrored.Outlined.TrendingUp`.
    TrendingUpOutlined => "automirrored_outlined/trending_up",
    /// `Icons.AutoMirrored.Outlined.PlaylistAdd`.
    PlaylistAddOutlined => "automirrored_outlined/playlist_add",
    /// `Icons.AutoMirrored.Outlined.QueueMusic`.
    QueueMusicOutlined => "automirrored_outlined/queue_music",
    /// `Icons.AutoMirrored.Outlined.OpenInNew`.
    OpenInNewOutlined => "automirrored_outlined/open_in_new",
    /// The JVM app's `ic_sleep_timer`: Material Symbols "snooze", rounded.
    SleepTimer => "symbols_rounded/snooze",
}

impl IconNamed for MaterialIcon {
    fn path(self) -> SharedString {
        self.asset_path().into()
    }
}

pub const LOGO_SVG: &str = include_str!("../assets/ymusic-logo.svg");

/// One rasterized logo per device-pixel size shown (a window shows one or two).
static LOGOS: Mutex<Vec<(u32, Arc<RenderImage>)>> = Mutex::new(Vec::new());
static CHROME_LOGOS: Mutex<Vec<(u32, Arc<RenderImage>)>> = Mutex::new(Vec::new());

/// The app logo, full color, as an image `device_px` square: gpui minifies an image unfiltered, so it
/// must arrive at the size it is shown. Rasterized here rather than through the asset map.
pub fn logo(device_px: u32, cx: &App) -> Option<Img> {
    match rasterize_svg_cached(LOGO_SVG, &LOGOS, device_px.max(1)) {
        Ok(image) => Some(img(image)),
        Err(error) => {
            let message = "app logo not rasterized";
            match cx.try_global::<crate::graph::AppGraph>() {
                Some(graph) => graph.log.warn(message, Some(error.as_ref())),
                None => ym_common::log::stderr_line(format_args!("{message}: {error:#}")),
            }
            None
        }
    }
}

/// Full-color Chrome badge rasterized at `device_px` square.
pub fn chrome_logo(device_px: u32, cx: &App) -> Option<Img> {
    match rasterize_svg_cached(CHROME_COLOR_SVG, &CHROME_LOGOS, device_px.max(1)) {
        Ok(image) => Some(img(image)),
        Err(error) => {
            let message = "chrome logo not rasterized";
            match cx.try_global::<crate::graph::AppGraph>() {
                Some(graph) => graph.log.warn(message, Some(error.as_ref())),
                None => ym_common::log::stderr_line(format_args!("{message}: {error:#}")),
            }
            None
        }
    }
}

fn rasterize_svg_cached(
    svg_src: &str,
    cache: &Mutex<Vec<(u32, Arc<RenderImage>)>>,
    side: u32,
) -> anyhow::Result<Arc<RenderImage>> {
    let mut logos = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((_, image)) = logos.iter().find(|(size, _)| *size == side) {
        return Ok(image.clone());
    }
    let tree = resvg::usvg::Tree::from_str(svg_src, &resvg::usvg::Options::default())?;
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(side, side).ok_or_else(|| anyhow::anyhow!("no {side} px logo pixmap"))?;
    let scale = side as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // gpui images are straight BGRA.
    let pixels = pixmap.pixels().iter().flat_map(|pixel| {
        let color = pixel.demultiply();
        [color.blue(), color.green(), color.red(), color.alpha()]
    });
    let bgra = image::RgbaImage::from_raw(side, side, pixels.collect())
        .ok_or_else(|| anyhow::anyhow!("logo buffer does not match its size"))?;
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(bgra)]));
    logos.push((side, image.clone()));
    Ok(image)
}

/// The gpui-kit component glyphs the app shows, drawn as the JVM app's Material 3 counterparts draw
/// them: the checkbox tick and a checked menu item, a submenu's arrow, a dropdown button's caret, and
/// the clear button of a search field and a toast's close.
const COMPONENT_ICONS: [(&str, MaterialIcon); 4] = [
    ("icons/check.svg", MaterialIcon::Check),
    ("icons/chevron-right.svg", MaterialIcon::KeyboardArrowRight),
    ("icons/chevron-down.svg", MaterialIcon::KeyboardArrowDown),
    ("icons/close.svg", MaterialIcon::Close),
];

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == SPONSOR_BLOCK_ICON {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/sponsor-block.svg"))));
        }
        if path == TELEGRAM_ICON {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/telegram.svg"))));
        }
        if path == BING_ICON {
            return Ok(Some(Cow::Borrowed(BING_SVG)));
        }
        if path == GEMINI_ICON {
            return Ok(Some(Cow::Borrowed(GEMINI_SVG)));
        }
        if path == AI_STUDIO_ICON {
            return Ok(Some(Cow::Borrowed(AI_STUDIO_SVG)));
        }
        if path == GITHUB_ICON {
            return Ok(Some(Cow::Borrowed(GITHUB_SVG)));
        }
        if path == GROK_ICON {
            return Ok(Some(Cow::Borrowed(GROK_SVG)));
        }
        if path == GITHUB_COPILOT_ICON {
            return Ok(Some(Cow::Borrowed(GITHUB_COPILOT_SVG)));
        }
        if path == COPILOT_ICON {
            return Ok(Some(Cow::Borrowed(COPILOT_SVG)));
        }
        if path == PINTEREST_ICON {
            return Ok(Some(Cow::Borrowed(PINTEREST_SVG)));
        }
        if path == YTMUSIC_WEB_ICON {
            return Ok(Some(Cow::Borrowed(YTMUSIC_WEB_SVG)));
        }
        if path == YOUTUBE_ICON {
            return Ok(Some(Cow::Borrowed(YOUTUBE_SVG)));
        }
        if path == COOKIE_ICON {
            return Ok(Some(Cow::Borrowed(COOKIE_SVG)));
        }
        if path == CHROME_ICON {
            return Ok(Some(Cow::Borrowed(CHROME_SVG)));
        }
        if path == ADGUARD_ICON {
            return Ok(Some(Cow::Borrowed(ADGUARD_SVG)));
        }
        if path == DNS_ICON {
            return Ok(Some(Cow::Borrowed(DNS_SVG)));
        }
        if path == FETCHV_ICON {
            return Ok(Some(Cow::Borrowed(FETCHV_SVG)));
        }
        if path == GUIDE_CURSOR_ICON {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/guide-cursor.svg"))));
        }
        if let Some(icon) = MaterialIcon::ALL.iter().find(|icon| icon.asset_path() == path) {
            return Ok(Some(Cow::Borrowed(icon.svg())));
        }
        if let Some((_, icon)) = COMPONENT_ICONS.iter().find(|(component_path, _)| *component_path == path) {
            return Ok(Some(Cow::Borrowed(icon.svg())));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}
