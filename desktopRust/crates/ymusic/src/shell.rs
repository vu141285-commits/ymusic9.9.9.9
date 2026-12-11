//! The app shell, laid out like the JVM desktop app: a navigation rail (72 collapsed, 280
//! expanded) from 750 wide, a modal drawer below that; a top bar per section (title, Discover's
//! icon tabs, search); pushed layers (search, results, detail pages) that bring their own back bar;
//! and the mini player along the bottom.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, SelectAll};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, StyledExt, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ym_i18n::{Str, t, tf};

use crate::a11y::{DragRow, FocusList, focusable};
use crate::account::{AccountController, Accounts};
use crate::account_view::AccountView;
use crate::action_icon::{HIT, action_icon, auto_mirrored, sized_action_icon};
use crate::assets::MaterialIcon;
use crate::browser_view::{BrowserEvent, BrowserHost, BrowserStatus};
use crate::download_dialog::{DownloadPicker, DownloadTarget};
use crate::downloads_view::{DownloadsView, RevealInLibrary, SelectionModeChanged};
use crate::feed::{FeedAction, FeedSource, FeedView, ItemAction, Navigate, Play, RequestSearch};
use crate::feedback_view::FeedbackView;
use crate::graph::{AppGraph, on_core};
use crate::library::{GroupKind, LibraryView, PlayLocal, QueueLocal};
use crate::library_search::{LibrarySearchEvent, LibrarySearchView};
use crate::media_session::MediaSession;
use crate::mini_player::{MiniPlayer, ToggleNowPlaying};
use crate::now_playing::{NowPlaying, NowPlayingEvent};
use crate::play_again::{PlayAgainView, ResumeQueue};
use crate::play_history::HistoryRecorder;
use crate::playback::{Playback, PlaybackState, QueueItem};
use crate::playlist_download::{OpenPlaylistDownload, PlaylistDownload, PlaylistDownloadDone};
use crate::search_view::{SearchEvent, SearchMode, SearchView};
use crate::settings_view::HOVER_ALPHA;
use crate::settings_view::{LocaleChanged, SettingsView};
use crate::signin::AccountChanged;
use crate::signin_dialog::{SignInEvent, SignInView};
use crate::spinner::Spinner;
use crate::sponsor_block::SponsorBlock;
use crate::spring::Spring;
use crate::tab_row::tab_row;

mod incoming;
mod tray;

const RAIL_COLLAPSED: f32 = 72.;
const DRAWER_ICON_START: f32 = 20.;
const DRAWER_ICON: f32 = 24.;
/// Centres the expanded rail's section icons on the collapsed rail's centre line.
const RAIL_ICON_START: f32 = RAIL_COLLAPSED / 2. - DRAWER_ICON / 2.;
/// Outside the rail's width (the JVM app's `VerticalDivider`), or it pulls the collapsed icons off the toggle's line.
const RAIL_DIVIDER: f32 = 1.;
const RAIL_EXPANDED: f32 = 280.;
/// The rail's logo, larger than the JVM rail's 24 so the mark reads at a glance.
const RAIL_LOGO: f32 = 32.;
const DRAWER_WIDTH: f32 = 300.;
const WEBSITE: &str = "https://ymusic.io";
/// The bars' and the rail's buttons, as arrow stops.
const CHROME_RAIL_TOGGLE: usize = 0;
const CHROME_BACK: usize = 1;
const CHROME_FILTER: usize = 2;
const CHROME_LAYER_SEARCH: usize = 3;
const CHROME_DRAWER: usize = 4;
const CHROME_SEARCH: usize = 5;
const CHROME_BROWSER_BACK: usize = 6;
const CHROME_BROWSER_HOME: usize = 7;
const CHROME_BROWSER_REFRESH: usize = 8;
const CHROME_OMNIBOX_ENGINE: usize = 9;
const CHROME_OMNIBOX_INPUT: usize = 10;
const CHROME_OMNIBOX_ALT: usize = 11;
const CHROME_OMNIBOX_SUBMIT: usize = 12;
const CHROME_BROWSER_GOOGLE: usize = 13;
const CHROME_BROWSER_BING: usize = 14;
const CHROME_BROWSER_YOUTUBE: usize = 15;
const CHROME_BROWSER_GEMINI: usize = 16;
const CHROME_BROWSER_AISTUDIO: usize = 17;
const CHROME_BROWSER_GITHUB: usize = 18;
const CHROME_BROWSER_GROK: usize = 19;
const CHROME_BROWSER_GITHUB_COPILOT: usize = 20;
const CHROME_BROWSER_COPILOT: usize = 21;
const CHROME_BROWSER_PINTEREST: usize = 22;
const CHROME_BROWSER_YTMUSIC_WEB: usize = 23;
const CHROME_BROWSER_FORWARD: usize = 24;

#[derive(Clone, Debug)]
struct BrowserTab {
    id: u64,
    url: String,
    title: String,
    loading: bool,
}

const OMNIBOX_ENGINE_KEY: &str = "browser.omniboxEngine";
const ADBLOCK_ENABLED_KEY: &str = "browser.adblockEnabled";
const OMNIBOX_HISTORY_KEY: &str = "search.history";
const OMNIBOX_HISTORY_LIMIT: usize = 500;
const OMNIBOX_SUGGEST_DEBOUNCE: Duration = Duration::from_millis(220);
const YOUTUBE_HOME_URL: &str = "https://www.youtube.com";
const GOOGLE_HOME_URL: &str = "https://www.google.com";
const BING_HOME_URL: &str = "https://www.bing.com";
const GEMINI_HOME_URL: &str = "https://gemini.google.com/app";
const AI_STUDIO_HOME_URL: &str = "https://aistudio.google.com";
const GITHUB_HOME_URL: &str = "https://github.com";
const GROK_HOME_URL: &str = "https://grok.com/";
const GITHUB_COPILOT_HOME_URL: &str = "https://github.com/copilot";
const COPILOT_HOME_URL: &str = "https://copilot.com/";
const PINTEREST_HOME_URL: &str = "https://www.pinterest.com/";
const YTMUSIC_WEB_HOME_URL: &str = "https://music.youtube.com/";
const GMAIL_HOME_URL: &str = "https://mail.google.com";

/// The visible page's scroll container: the bars lift while it is scrolled from its top (the JVM
/// app's `ScrollHost`).
#[derive(Default)]
pub struct ScrollHost {
    active: RefCell<Option<ScrollHandle>>,
    lifted: Cell<bool>,
}

impl Global for ScrollHost {}

/// Called by a page as it renders: the bars follow `scroll`.
pub fn track_scroll(scroll: &ScrollHandle, cx: &App) {
    *cx.global::<ScrollHost>().active.borrow_mut() = Some(scroll.clone());
}

/// The bars' ground: the elevated tone while the page under them is scrolled.
pub fn chrome_tone(cx: &App) -> Hsla {
    let tones = cx.global::<crate::settings_view::ChromeTones>();
    if cx.global::<ScrollHost>().lifted.get() { tones.lifted } else { tones.flat }
}

/// A section's top bar: icon buttons and the page title in a row on the chrome tone.
pub fn top_bar(cx: &App) -> Div {
    h_flex()
        .gap_2()
        .px_2()
        .pt(px(BAR_PAD_TOP))
        .pb(px(BAR_PAD_BOTTOM))
        // A bar without icon buttons (Settings in rail mode) keeps their height.
        .min_h(px(BAR_PAD_TOP + HIT + BAR_PAD_BOTTOM))
        .items_center()
        .bg(chrome_tone(cx))
}

/// The shadow a lifted bar casts on the page below it, laid over the page's top edge.
pub fn bar_shadow(cx: &App) -> Option<Div> {
    cx.global::<ScrollHost>().lifted.get().then(|| elevation_shadow(false))
}

/// The JVM app's painted elevation falloff, darkest at the casting edge: along its parent's top,
/// or `upward` from its bottom.
pub fn elevation_shadow(upward: bool) -> Div {
    let (near, mid) = (black().opacity(0.20), black().opacity(0.07));
    let angle = if upward { 0. } else { 180. };
    let band = |height: f32, from: Hsla, to: Hsla| {
        div().h(px(height)).bg(linear_gradient(angle, linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
    };
    let (edge, tail) = (band(SHADOW_REACH * 0.4, near, mid), band(SHADOW_REACH * 0.6, mid, transparent_black()));
    let layer = v_flex().absolute().left_0().right_0();
    if upward { layer.bottom_0().child(tail).child(edge) } else { layer.top_0().child(edge).child(tail) }
}

const SHADOW_REACH: f32 = 12.;
const BAR_PAD_TOP: f32 = 2.;
const BAR_PAD_BOTTOM: f32 = 3.;

/// Shared with the JVM app: the section and Discover tab a restart resumes, by their keys.
const LAST_SECTION_KEY: &str = "nav.lastSection";
const LAST_DISCOVER_TAB_KEY: &str = "discover.lastTab";
/// Shared with the JVM app: the rail's state as the user last toggled it, `true` = expanded; absent = never toggled.
const RAIL_EXPANDED_KEY: &str = "nav.railExpanded";
/// The sections a restart resumes; any other resumes the last of these (the JVM `ResumableSections`).
const RESUMABLE_SECTIONS: [Section; 3] = [Section::Discover, Section::Library, Section::YtMusic];
/// Shared with the JVM app: the YT Music tab a restart resumes, by [MusicTab::key].
const LAST_YTMUSIC_TAB_KEY: &str = "ytmusic.lastTab";
const SEEK_STEP_MS: i64 = 10_000;
const VOLUME_STEP: f32 = 0.05;
const DOUBLE_ESCAPE: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Section {
    Discover,
    YtMusic,
    Library,
    PlayAgain,
    Downloads,
    Settings,
    Donate,
    Bing,
    Gmail,
    Gemini,
    AiStudio,
    GitHub,
    Grok,
    GitHubCopilot,
    Copilot,
    Pinterest,
    YtMusicWeb,
    YouTube,
    Feedback,
}

impl Section {
    const GROUPS: [&'static [Section]; 3] = [
        &[Section::Discover, Section::YtMusic, Section::Library],
        &[Section::PlayAgain, Section::Downloads, Section::Settings],
        &[
            Section::YouTube,
            Section::YtMusicWeb,
            Section::Pinterest,
            Section::Bing,
            Section::Gmail,
            Section::Gemini,
            Section::AiStudio,
            Section::GitHub,
            Section::Grok,
            Section::GitHubCopilot,
            Section::Copilot,
            Section::Feedback,
        ],
    ];

    const ALL: [Section; 19] = [
        Section::Discover,
        Section::YtMusic,
        Section::Library,
        Section::PlayAgain,
        Section::Downloads,
        Section::Settings,
        Section::Donate,
        Section::YouTube,
        Section::YtMusicWeb,
        Section::Pinterest,
        Section::Bing,
        Section::Gmail,
        Section::Gemini,
        Section::AiStudio,
        Section::GitHub,
        Section::Grok,
        Section::GitHubCopilot,
        Section::Copilot,
        Section::Feedback,
    ];

    /// A guest keeps no YouTube play history, so it has no Play again.
    fn groups(guest: bool) -> Vec<Vec<Section>> {
        Self::GROUPS
            .iter()
            .map(|group| group.iter().copied().filter(|section| !guest || *section != Section::PlayAgain).collect())
            .collect()
    }

    fn id(self) -> i32 {
        Self::ALL.iter().position(|section| *section == self).unwrap_or(0) as i32 + 1
    }

    /// Fixed and shared with the JVM app's AppSection.key: never renamed.
    fn key(self) -> &'static str {
        match self {
            Section::Discover => "discover",
            Section::YtMusic => "ytmusic",
            Section::Library => "library",
            Section::PlayAgain => "play_again",
            Section::Downloads => "downloads",
            Section::Settings => "settings",
            Section::Donate => "donate",
            Section::YouTube => "youtube",
            Section::YtMusicWeb => "ytmusic_web",
            Section::Pinterest => "pinterest",
            Section::Bing => "bing",
            Section::Gmail => "gmail",
            Section::Gemini => "gemini",
            Section::AiStudio => "aistudio",
            Section::GitHub => "github",
            Section::Grok => "grok",
            Section::GitHubCopilot => "github_copilot",
            Section::Copilot => "copilot",
            Section::Feedback => "feedback",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.key() == key)
    }

    fn label(self) -> &'static str {
        match self {
            Section::YouTube => "YouTube",
            Section::YtMusicWeb => "YT Music Web",
            Section::Pinterest => "Pinterest",
            Section::Bing => "Bing",
            Section::Gmail => "vu141285@gmail.com",
            Section::Gemini => "Gemini AI",
            Section::AiStudio => "AI Studio",
            Section::GitHub => "GitHub",
            Section::Grok => "Grok",
            Section::GitHubCopilot => "GitHub Copilot",
            Section::Copilot => "Copilot",
            other => t(match other {
                Section::Discover => Str::SectionDiscover,
                Section::YtMusic => Str::SectionYtMusic,
                Section::Library => Str::SectionLibrary,
                Section::PlayAgain => Str::SectionPlayAgain,
                Section::Downloads => Str::SectionDownloads,
                Section::Settings => Str::SectionSettings,
                Section::Donate => Str::SectionDonate,
                Section::Feedback => Str::SectionFeedback,
                Section::YouTube
                | Section::YtMusicWeb
                | Section::Pinterest
                | Section::Bing
                | Section::Gmail
                | Section::Gemini
                | Section::AiStudio
                | Section::GitHub
                | Section::Grok
                | Section::GitHubCopilot
                | Section::Copilot => {
                    unreachable!()
                }
            }),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Section::Discover => Icon::new(MaterialIcon::OndemandVideoOutlined),
            Section::YtMusic => Icon::new(MaterialIcon::PlayCircleOutline),
            Section::Library => Icon::new(MaterialIcon::LibraryMusicOutlined),
            Section::PlayAgain => Icon::new(MaterialIcon::HistoryOutlined),
            Section::Downloads => Icon::new(MaterialIcon::FileDownloadOutlined),
            Section::Settings => Icon::new(MaterialIcon::SettingsOutlined),
            Section::Donate => Icon::new(MaterialIcon::FavoriteBorderOutlined),
            Section::YouTube => Icon::empty().path(crate::assets::YOUTUBE_ICON),
            Section::YtMusicWeb => Icon::empty().path(crate::assets::YTMUSIC_WEB_ICON),
            Section::Pinterest => Icon::empty().path(crate::assets::PINTEREST_ICON),
            Section::Bing => Icon::empty().path(crate::assets::BING_ICON),
            Section::Gmail => Icon::new(MaterialIcon::EmailOutlined),
            Section::Gemini => Icon::empty().path(crate::assets::GEMINI_ICON),
            Section::AiStudio => Icon::empty().path(crate::assets::AI_STUDIO_ICON),
            Section::GitHub => Icon::empty().path(crate::assets::GITHUB_ICON),
            Section::Grok => Icon::empty().path(crate::assets::GROK_ICON),
            Section::GitHubCopilot => Icon::empty().path(crate::assets::GITHUB_COPILOT_ICON),
            Section::Copilot => Icon::empty().path(crate::assets::COPILOT_ICON),
            Section::Feedback => auto_mirrored(MaterialIcon::ChatOutlined),
        }
    }
}

/// YT Music's text tabs.
#[derive(Clone, Copy, PartialEq)]
enum MusicTab {
    Home,
    Explore,
    NewReleases,
    Charts,
    Library,
}

impl MusicTab {
    const ALL: [MusicTab; 5] =
        [MusicTab::Home, MusicTab::Explore, MusicTab::NewReleases, MusicTab::Charts, MusicTab::Library];

    /// Fixed and shared with the JVM app's YtMusicTab.key: never renamed.
    fn key(self) -> &'static str {
        match self {
            MusicTab::Home => "home",
            MusicTab::Explore => "explore",
            MusicTab::NewReleases => "new_releases",
            MusicTab::Charts => "charts",
            MusicTab::Library => "library",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.key() == key)
    }

    /// A guest has no account library.
    fn listed(guest: bool) -> Vec<MusicTab> {
        Self::ALL.into_iter().filter(|tab| !guest || *tab != MusicTab::Library).collect()
    }

    fn label(self) -> &'static str {
        t(match self {
            MusicTab::Home => Str::YtmusicTabHome,
            MusicTab::Explore => Str::YtmusicTabExplore,
            MusicTab::NewReleases => Str::YtmusicTabNewReleases,
            MusicTab::Charts => Str::YtmusicTabCharts,
            MusicTab::Library => Str::YtmusicTabLibrary,
        })
    }

    fn source(self) -> FeedSource {
        match self {
            MusicTab::Home => FeedSource::MusicHome,
            MusicTab::Explore => FeedSource::MusicExplore,
            MusicTab::NewReleases => FeedSource::MusicNewReleases,
            MusicTab::Charts => FeedSource::MusicCharts,
            MusicTab::Library => FeedSource::MusicLibrary,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum DiscoverTab {
    Home,
    Trending,
    Recommended,
    TopTracks,
    Account,
}

impl DiscoverTab {
    const ALL: [DiscoverTab; 5] = [
        DiscoverTab::Home,
        DiscoverTab::Trending,
        DiscoverTab::Recommended,
        DiscoverTab::TopTracks,
        DiscoverTab::Account,
    ];

    /// A guest has no account and keeps no YouTube play history: no Account, no Top tracks.
    fn listed(guest: bool) -> Vec<DiscoverTab> {
        Self::ALL
            .into_iter()
            .filter(|tab| !guest || !matches!(tab, DiscoverTab::Account | DiscoverTab::TopTracks))
            .collect()
    }

    fn id(self) -> i32 {
        match self {
            DiscoverTab::Home => 1,
            DiscoverTab::Trending => 2,
            DiscoverTab::Recommended => 3,
            DiscoverTab::TopTracks => 4,
            DiscoverTab::Account => 5,
        }
    }

    fn icon(self) -> Icon {
        match self {
            DiscoverTab::Home => Icon::new(MaterialIcon::HomeOutlined),
            DiscoverTab::Trending => Icon::new(MaterialIcon::MusicNoteOutlined),
            DiscoverTab::Recommended => Icon::new(MaterialIcon::StarBorder),
            DiscoverTab::TopTracks => auto_mirrored(MaterialIcon::TrendingUpOutlined),
            DiscoverTab::Account => Icon::new(MaterialIcon::PersonOutlined),
        }
    }

    /// Fixed and shared with the JVM app's DiscoverTab.key: never renamed.
    fn key(self) -> &'static str {
        match self {
            DiscoverTab::Home => "home",
            DiscoverTab::Trending => "music",
            DiscoverTab::Recommended => "recommended",
            DiscoverTab::TopTracks => "top_tracks",
            DiscoverTab::Account => "account",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.key() == key)
    }

    fn label(self) -> &'static str {
        t(match self {
            DiscoverTab::Home => Str::TabHome,
            DiscoverTab::Trending => Str::TabMusic,
            DiscoverTab::Recommended => Str::TabRecommended,
            DiscoverTab::TopTracks => Str::TabTopTracks,
            DiscoverTab::Account => Str::TabAccountLibrary,
        })
    }

    fn source(self) -> FeedSource {
        match self {
            DiscoverTab::Home => FeedSource::Home,
            DiscoverTab::Trending => FeedSource::Trending,
            DiscoverTab::Recommended => FeedSource::Recommended,
            DiscoverTab::TopTracks => FeedSource::TopTracks,
            DiscoverTab::Account => FeedSource::Account,
        }
    }
}

/// Debug: `YMUSIC_DEV_KEYS=secondary-n,escape` presses those keys 4 s apart, through the window's
/// own key dispatch (down, then up: a focused button clicks on the release), to check shortcuts
/// without driving the real keyboard. Once per launch, from
/// whichever root comes up first.
pub fn dev_keys(window: &mut Window, cx: &mut App) {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Ok(keys) = std::env::var("YMUSIC_DEV_KEYS") else { return };
    if !cfg!(debug_assertions) || STARTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let keys: Vec<&'static str> =
        keys.split(',').map(|key| &*Box::leak(key.trim().to_owned().into_boxed_str())).collect();
    let executor = cx.background_executor().clone();
    window
        .spawn(cx, async move |cx| {
            for key in keys {
                executor.timer(Duration::from_secs(4)).await;
                cx.update(|window, cx| match Keystroke::parse(key) {
                    Ok(keystroke) => {
                        window.dispatch_keystroke(keystroke.clone(), cx);
                        window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
                    }
                    Err(error) => eprintln!("YMUSIC_DEV_KEYS: {key}: {error}"),
                })
                .ok();
            }
        })
        .detach();
}

/// A sound dialog to open on the next frame (opening needs the window).
#[derive(Clone, Copy)]
enum SoundDialog {
    SpeedPitch,
    Equalizer,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OmniboxEngine {
    Google,
    Bing,
    Gemini,
    YouTube,
    Music,
}

impl OmniboxEngine {
    fn key(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Bing => "bing",
            Self::Gemini => "gemini",
            Self::YouTube => "youtube",
            Self::Music => "music",
        }
    }

    fn from_key(key: &str) -> Self {
        match key {
            "bing" => Self::Bing,
            "gemini" => Self::Gemini,
            "youtube" => Self::YouTube,
            "music" => Self::Music,
            _ => Self::Google,
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Google => Self::Bing,
            Self::Bing => Self::Gemini,
            Self::Gemini => Self::YouTube,
            Self::YouTube => Self::Music,
            Self::Music => Self::Google,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Bing => "Bing",
            Self::Gemini => "Gemini",
            Self::YouTube => "YouTube",
            Self::Music => "YT Music",
        }
    }

    fn placeholder(self) -> SharedString {
        let vi = ym_i18n::current_locale().starts_with("vi");
        match self {
            Self::Google => {
                if vi { "Tìm kiếm trên Google hoặc nhập URL" } else { "Search Google or type a URL" }.into()
            }
            Self::Bing => {
                if vi { "Tìm kiếm trên Bing hoặc nhập URL" } else { "Search Bing or type a URL" }.into()
            }
            Self::Gemini => {
                if vi { "Hỏi Gemini AI hoặc nhập URL" } else { "Ask Gemini AI or type a URL" }.into()
            }
            Self::YouTube => t(Str::SearchYoutube).into(),
            Self::Music => t(Str::YtmusicSearchHint).into(),
        }
    }
}

/// A surface pushed over a section's root; each draws its own back bar. A stack holds at most one
/// search layer: opening search again raises it.
enum Layer {
    Feed { view: Entity<FeedView>, title: SharedString },
    Search(Entity<SearchView>),
    LibrarySearch(Entity<LibrarySearchView>),
    SignIn(Entity<SignInView>),
    PlaylistDownload(Entity<PlaylistDownload>),
}

/// What a pushed page's search button does.
enum LayerSearch {
    /// The search layer's results bar: back to its input.
    Edit(Entity<SearchView>),
    Open(SearchMode),
}

#[derive(Default)]
struct Stack {
    pushed: Vec<Layer>,
}

/// The shell, for app-level callbacks (the Dock's reopen) that have no window context.
pub struct ShellHandle(pub WeakEntity<Shell>);

impl Global for ShellHandle {}

pub struct Shell {
    section: Section,
    discover_tab: DiscoverTab,
    music_tab: MusicTab,
    roots: HashMap<FeedSource, Entity<FeedView>>,
    stacks: HashMap<Section, Stack>,
    /// The rail's state the user chose, restored at start; cleared when the expanded-by-width breakpoint flips.
    rail_toggled: Option<bool>,
    /// Whether the window was wide enough to start the rail expanded, when last laid out.
    rail_starts_open_seen: Option<bool>,
    /// The rail panel's width easing to its state's; none while the rail is not shown.
    rail_width: Option<Spring>,
    drawer_open: bool,
    /// Holds keyboard focus when nothing else does, so the shortcuts always reach the Shell.
    focus: FocusHandle,
    nav_focus: FocusList,
    tab_focus: FocusList,
    music_tab_focus: FocusList,
    chrome_focus: FocusList,
    music_tab_drag: DragRow,
    /// The last Esc that had nothing to close; a second one soon after goes back.
    idle_escape_at: Option<Instant>,
    playback: Entity<Playback>,
    mini_player: Entity<MiniPlayer>,
    now_playing: Entity<NowPlaying>,
    now_playing_open: bool,
    /// Now Playing as last drawn, and what held focus when it opened, which gets it back on close.
    now_playing_shown: bool,
    now_playing_opener: Option<WeakFocusHandle>,
    /// The page last drawn, by section, depth and tab: a new one drops the old page's scroll.
    shown_page: (i32, usize, i32, &'static str),
    library: Option<Entity<LibraryView>>,
    account: Option<Entity<AccountView>>,
    music_library: Option<Entity<AccountView>>,
    play_again: Option<Entity<PlayAgainView>>,
    downloads: Option<Entity<DownloadsView>>,
    settings: Option<Entity<SettingsView>>,
    feedback: Option<Entity<FeedbackView>>,
    /// Debug: open the sign-in dialog on the next frame.
    pending_signin: bool,
    /// The empty Home asked for the search field, which opens with the window at the next render.
    pending_search: bool,
    /// The graph's guest launch: no sign-in, account or YouTube play history surfaces.
    guest: bool,
    /// A sound dialog to open on the next frame.
    pending_sound: Option<SoundDialog>,
    /// A download dialog to open on the next frame (opening needs the window).
    pending_download: Option<DownloadTarget>,
    /// The video whose details dialog opens on the next frame.
    pending_details: Option<String>,
    tray: Option<crate::desktop::Tray>,
    /// The window's device pixels per logical pixel, as of the last frame.
    scale_factor: f32,
    window: AnyWindowHandle,
    dock_menu: crate::desktop::DockMenu,
    /// Where the Dock menu and the tray popup send their commands.
    commands: futures::channel::mpsc::UnboundedSender<crate::desktop::TrayCommand>,
    tray_popup: Option<WindowHandle<gpui_kit::base::Root>>,
    /// When the popup last closed itself: the tray click that took its focus must not reopen it.
    tray_popup_closed_at: Option<Instant>,
    /// The window was closed with a queue: only the tray icon is left.
    hidden_to_tray: bool,
    /// The pending write of the window's bounds; replaced on every resize or move.
    _save_bounds: Option<Task<()>>,
    _media_session: Entity<MediaSession>,
    _history: Entity<HistoryRecorder>,
    _sponsor_block: Entity<SponsorBlock>,
    omnibox: Entity<InputState>,
    omnibox_engine: OmniboxEngine,
    omnibox_open: bool,
    omnibox_suggestions: Vec<String>,
    omnibox_history: Vec<String>,
    omnibox_gen: u64,
    omnibox_bounds: std::rc::Rc<Cell<Bounds<Pixels>>>,
    _omnibox_sub: Subscription,
    browser_open: bool,
    browser_fullscreen: bool,
    browser_sidebar_shown: bool,
    browser_tabs: Vec<BrowserTab>,
    active_browser_tab: Option<u64>,
    next_browser_tab_id: u64,
    browser: BrowserHost,
    browser_bounds: std::rc::Rc<Cell<Bounds<Pixels>>>,
    browser_cookie_sync_in_flight: bool,
    browser_cookie_sig: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let accounts = cx.new(AccountController::new);
        cx.set_global(Accounts(accounts.clone()));
        let account_changed = cx.subscribe(&accounts, |shell, _, _: &AccountChanged, cx| shell.account_changed(cx));
        let playback = cx.new(|cx| {
            let playback = Playback::new(cx);
            Playback::warm_up_later(cx);
            playback
        });
        let mini_player = cx.new(|cx| MiniPlayer::new(playback.clone(), window, cx));
        let sponsor_block = cx.new(|cx| SponsorBlock::new(playback.clone(), cx));
        let now_playing = cx.new(|cx| NowPlaying::new(playback.clone(), sponsor_block.clone(), window, cx));
        let media_session = cx.new(|cx| MediaSession::new(playback.clone(), cx));
        let history = cx.new(|cx| HistoryRecorder::new(playback.clone(), cx));
        let toggle = cx.subscribe(&mini_player, |shell, _, _: &ToggleNowPlaying, cx| {
            shell.now_playing_open = !shell.now_playing_open;
            cx.notify();
        });
        let now_playing_events = cx.subscribe(&now_playing, |shell, _, event: &NowPlayingEvent, cx| {
            match event {
                NowPlayingEvent::Close => shell.now_playing_open = false,
                NowPlayingEvent::Download(target) => shell.pending_download = Some(target.clone()),
                NowPlayingEvent::OpenSpeedPitch => shell.pending_sound = Some(SoundDialog::SpeedPitch),
                NowPlayingEvent::OpenEqualizer => shell.pending_sound = Some(SoundDialog::Equalizer),
                NowPlayingEvent::Details(video_id) => shell.pending_details = Some(video_id.clone()),
                NowPlayingEvent::OpenChannel { url, title } => {
                    let source = FeedSource::from_link(url).unwrap_or_else(|| FeedSource::Channel(url.clone()));
                    shell.push(source, Some(SharedString::from(title.clone())), cx);
                }
                NowPlayingEvent::LibraryGroup { album, name } => {
                    shell.stacks.entry(Section::Library).or_default().pushed.clear();
                    shell.select_section(Section::Library, cx);
                    let view = shell.library_view(cx);
                    let (album, name) = (*album, name.clone());
                    view.update(cx, |library, cx| match name {
                        Some(name) => {
                            let kind = if album { GroupKind::Album } else { GroupKind::Artist };
                            library.reveal_group(kind, name, cx)
                        }
                        None => {
                            library.abandon_selection(cx);
                            library.select_tab_index(if album { 4 } else { 3 }, cx)
                        }
                    });
                }
                NowPlayingEvent::SignIn => {
                    shell.now_playing_open = false;
                    shell.pending_signin = true;
                }
            }
            cx.notify();
        });
        let bounds = cx.observe_window_bounds(window, |shell, window, cx| {
            let log = cx.global::<AppGraph>().log.fork("window");
            let executor = cx.background_executor().clone();
            shell._save_bounds = Some(cx.spawn_in(window, async move |_, cx| {
                executor.timer(crate::desktop::BOUNDS_SAVE_DELAY).await;
                cx.update(|window, cx| crate::desktop::save_bounds(window, log, cx)).ok();
            }));
        });
        let shell_handle = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(shell) = shell_handle.upgrade() else { return true };
            shell.update(cx, |shell, cx| shell.close_requested(window, cx))
        });
        cx.set_global(ShellHandle(cx.entity().downgrade()));
        let graph = cx.global::<AppGraph>();
        let tray = match crate::desktop::Tray::new(&graph.tokio, graph.log.fork("tray")) {
            Ok((tray, mut commands)) => {
                cx.spawn_in(window, async move |this, cx| {
                    use futures::StreamExt;
                    while let Some(command) = commands.next().await {
                        if this.update_in(cx, |shell, window, cx| shell.tray_command(command, window, cx)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
                Some(tray)
            }
            Err(error) => {
                cx.global::<AppGraph>().log.warn("tray icon could not be created", Some(error.as_ref()));
                None
            }
        };
        let (dock_commands, mut dock_receiver) = futures::channel::mpsc::unbounded();
        let dock_menu = crate::desktop::DockMenu::new(dock_commands.clone(), cx);
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt;
            while let Some(command) = dock_receiver.next().await {
                if this.update_in(cx, |shell, window, cx| shell.tray_command(command, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let tray_state = cx.observe(&playback, |shell, _, cx| shell.update_tray(cx));
        Self::listen_incoming(window, cx);
        crate::app_update::start(window, cx);
        window.defer(cx, crate::app_update::show_upgrade_notice);
        crate::video_layer::forward_accessibility_focus(window);
        window.on_next_frame(|window, _| crate::video_layer::sync_accessibility_focus(window));
        // A window minimized to the tray can come back from the dock too.
        let activation = cx.observe_window_activation(window, |shell, window, cx| {
            if shell.hidden_to_tray && window.is_window_active() {
                shell.window_shown(cx);
            }
        });
        let visibility = cx.observe_window_visibility(window, |shell, visibility, window, cx| {
            let hidden = !visibility.is_visible() && crate::video_layer::window_out_of_sight(window);
            shell.playback.update(cx, |playback, cx| playback.set_window_hidden(hidden, cx));
        });
        let (settings, guest) = (cx.global::<AppGraph>().settings.clone(), cx.global::<AppGraph>().guest);
        let section = settings
            .get_raw(LAST_SECTION_KEY)
            .ok()
            .flatten()
            .as_deref()
            .and_then(Section::from_key)
            .filter(|section| RESUMABLE_SECTIONS.contains(section))
            .unwrap_or(Section::Discover);
        let discover_tab = settings
            .get_raw(LAST_DISCOVER_TAB_KEY)
            .ok()
            .flatten()
            .as_deref()
            .and_then(DiscoverTab::from_key)
            .filter(|tab| DiscoverTab::listed(guest).contains(tab))
            // Trending music on a fresh install: Home stays empty until YouTube has watch history.
            .unwrap_or(DiscoverTab::Trending);
        let music_tab = settings
            .get_raw(LAST_YTMUSIC_TAB_KEY)
            .ok()
            .flatten()
            .as_deref()
            .and_then(MusicTab::from_key)
            .filter(|tab| MusicTab::listed(guest).contains(tab))
            .unwrap_or(MusicTab::Home);
        let rail_toggled = settings.get_raw(RAIL_EXPANDED_KEY).ok().flatten().and_then(|raw| raw.parse().ok());
        let focus = cx.focus_handle();
        crate::a11y::track_root(&focus, cx);
        cx.set_global(ScrollHost::default());
        // Focus on a control that left the screen would leave shortcuts, Tab and the arrows nowhere to go.
        let focus_lost = cx.on_focus_lost(window, |shell, window, cx| shell.focus.focus(window, cx));
        let omnibox_engine = settings
            .get_raw(OMNIBOX_ENGINE_KEY)
            .ok()
            .flatten()
            .as_deref()
            .map_or(OmniboxEngine::Google, OmniboxEngine::from_key);
        let omnibox_history = match settings.string(OMNIBOX_HISTORY_KEY, "") {
            Ok(raw) => raw.split('\n').filter(|entry| !entry.trim().is_empty()).map(str::to_owned).collect(),
            Err(_) => Vec::new(),
        };
        let omnibox = cx.new(|cx| InputState::new(window, cx).placeholder(omnibox_engine.placeholder()));
        let omnibox_sub = Self::subscribe_omnibox(&omnibox, window, cx);
        let adblock_enabled = settings
            .get_raw(ADBLOCK_ENABLED_KEY)
            .ok()
            .flatten()
            .and_then(|raw| raw.parse::<bool>().ok())
            .unwrap_or(true);
        let mut browser = BrowserHost::new();
        browser.set_adblock_enabled(adblock_enabled);
        if let Ok(cookies) = cx.global::<AppGraph>().cookies.export_all()
            && !cookies.is_empty()
        {
            browser.set_seed_cookies(cookies);
        }
        if let Some(mut browser_events) = browser.take_receiver() {
            cx.spawn_in(window, async move |this, cx| {
                use futures::StreamExt;
                while let Some(event) = browser_events.next().await {
                    if this
                        .update_in(cx, |shell, window, cx| shell.on_browser_event(event, window, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        Self {
            playback,
            mini_player,
            now_playing,
            now_playing_open: false,
            now_playing_shown: false,
            now_playing_opener: None,
            shown_page: (0, 0, 0, ""),
            library: None,
            account: None,
            music_library: None,
            play_again: None,
            downloads: None,
            settings: None,
            feedback: None,
            pending_signin: false,
            pending_search: false,
            guest,
            pending_sound: None,
            pending_download: None,
            pending_details: None,
            _media_session: media_session,
            _history: history,
            _sponsor_block: sponsor_block,
            omnibox,
            omnibox_engine,
            omnibox_open: false,
            omnibox_suggestions: Vec::new(),
            omnibox_history,
            omnibox_gen: 0,
            omnibox_bounds: std::rc::Rc::new(Cell::new(Bounds::default())),
            _omnibox_sub: omnibox_sub,
            browser_open: false,
            browser_fullscreen: false,
            browser_sidebar_shown: false,
            browser_tabs: Vec::new(),
            active_browser_tab: None,
            next_browser_tab_id: 1,
            browser,
            browser_bounds: std::rc::Rc::new(Cell::new(Bounds::default())),
            browser_cookie_sync_in_flight: false,
            browser_cookie_sig: None,
            section,
            discover_tab,
            music_tab,
            roots: HashMap::new(),
            stacks: HashMap::new(),
            rail_toggled,
            rail_starts_open_seen: None,
            rail_width: None,
            drawer_open: false,
            focus,
            nav_focus: FocusList::new(None),
            tab_focus: FocusList::new(None),
            music_tab_focus: FocusList::new(None),
            chrome_focus: FocusList::new(None),
            music_tab_drag: DragRow::default(),
            idle_escape_at: None,
            tray,
            scale_factor: window.scale_factor(),
            window: window.window_handle(),
            dock_menu,
            commands: dock_commands,
            tray_popup: None,
            tray_popup_closed_at: None,
            hidden_to_tray: false,
            _save_bounds: None,
            _subscriptions: vec![
                toggle,
                now_playing_events,
                visibility,
                activation,
                bounds,
                tray_state,
                focus_lost,
                account_changed,
            ],
        }
    }

    /// The close button: with music queued and a tray icon up the window goes to the tray, else the
    /// app quits. True when the window may close.
    pub(crate) fn close_requested(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Without a tray icon a hidden window could never come back.
        let tray_up = self.tray.as_ref().is_some_and(|tray| tray.available());
        if !tray_up || self.playback.read(cx).queue.is_empty() {
            Self::quit(window, cx);
            return true;
        }
        self.hide_to_tray(window, cx);
        false
    }

    /// The window was closed with music still queued: it goes away, playback and the tray icon stay.
    fn hide_to_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hidden_to_tray = true;
        crate::desktop::set_dock_visible(false);
        // gpui cannot hide a window on Linux (`hide` is a no-op there), only minimize it.
        if cfg!(target_os = "linux") {
            window.minimize_window();
        } else {
            crate::desktop::hide_main_window(cx);
        }
        self.update_tray(cx);
    }

    pub fn show_window(&mut self, cx: &mut Context<Self>) {
        self.show_window_with_token(None, cx);
    }

    /// `activation_token`: the XDG activation token of the user action, minted by the client it
    /// happened in (the tray host).
    fn show_window_with_token(&mut self, activation_token: Option<String>, cx: &mut Context<Self>) {
        if cfg!(target_os = "linux") {
            // The compositor may refuse to raise the minimized window (GNOME on Wayland without an
            // activation token), so it counts as back only once it is active.
            let window = self.window;
            // The caller may be inside this window's update; activating it has to wait for that.
            cx.defer(move |cx| {
                window
                    .update(cx, |_, window, _| match activation_token {
                        Some(token) => window.activate_window_with_token(token),
                        None => window.activate_window(),
                    })
                    .ok();
            });
            return;
        }
        // Back to a regular app before activating: AppKit can drop an activation made as an accessory app.
        self.window_shown(cx);
        crate::desktop::show_main_window();
        crate::desktop::activate_app(cx);
    }

    fn window_shown(&mut self, cx: &mut Context<Self>) {
        if self.hidden_to_tray {
            self.hidden_to_tray = false;
            crate::desktop::set_dock_visible(true);
        }
        self.update_tray(cx);
    }

    fn update_tray(&mut self, cx: &mut Context<Self>) {
        let playback = self.playback.read(cx);
        let (has_queue, playing) = (!playback.queue.is_empty(), playback.is_playing());
        self.dock_menu.update(has_queue, playing, cx);
        let Some(tray) = self.tray.as_mut() else { return };
        if let Err(error) = tray.update(has_queue, playing, self.hidden_to_tray) {
            cx.global::<AppGraph>().log.warn("tray icon could not be updated", Some(error.as_ref()));
        }
    }

    /// F8, K, or Space in Now Playing: play/pause, and an open Now Playing shows its controls with
    /// Play focused.
    fn toggle_play_from_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.playback.update(cx, |playback, cx| playback.toggle(cx));
        if self.now_playing_open {
            self.now_playing.update(cx, |now_playing, cx| now_playing.take_focus(window, cx));
        }
    }

    fn quit(window: &Window, cx: &mut App) {
        let log = cx.global::<AppGraph>().log.fork("window");
        crate::desktop::save_bounds(window, log, cx);
        cx.quit();
    }

    fn tray_command(&mut self, command: crate::desktop::TrayCommand, window: &mut Window, cx: &mut Context<Self>) {
        use crate::desktop::TrayCommand;
        match command {
            TrayCommand::Popup(anchor) => self.toggle_tray_popup(anchor, cx),
            TrayCommand::Open(activation_token) => {
                self.close_tray_popup(cx);
                self.show_window_with_token(activation_token, cx);
            }
            TrayCommand::TogglePlay => self.playback.update(cx, |playback, cx| playback.toggle(cx)),
            TrayCommand::Stop => {
                self.close_tray_popup(cx);
                self.playback.update(cx, |playback, cx| playback.clear_queue(cx));
                // Nothing left to play and no window: the listening session is over.
                if self.hidden_to_tray {
                    Self::quit(window, cx);
                }
            }
            TrayCommand::Quit => Self::quit(window, cx),
            TrayCommand::CompleteActivation(token) => window.complete_activation_token(token),
            TrayCommand::Lost => {
                if self.hidden_to_tray {
                    self.show_window(cx);
                }
            }
        }
    }

    /// Debug builds only: `YMUSIC_DEV_ROUTE` opens a surface at start (`trending`, `music`,
    /// `search:<query>`, `searchfilter:<n>:<query>` (the filter dialog once the results land; `n` > 0 first applies that option, counted across groups from 1), `open:<app link>`, `musictab:<n>`, `play:<youtube url>`, `nowplaying:<url>`, `library:<dir>`, `localplay:<dir>`, `localnowplaying:<dir>` (with Now Playing open), `libraryact:<a;b>` (`LibraryView::dev_action`), `details:<videoId>`, `addtoplaylist:<videoId>`, `feedback:message|send:<text>` (with `YMUSIC_DEV_FEEDBACK_ENVELOPE=<file>` the report is written there, not sent), `sleeptimer`, `signin-paste:<file>`, `devicelink`, `signout`, `protect` (the password step after a sign-in), `signin:paste`,
    /// `download:<FORMAT>:<videoId>` into `YMUSIC_DEV_DOWNLOAD_DIR` or the chosen folder), for
    /// screenshots and checks without driving the UI. `YMUSIC_DEV_CAPTIONS=1|<vssId>` turns captions on (with that track), `YMUSIC_DEV_QUALITY=<token>` picks a quality, `YMUSIC_DEV_TRAY_POPUP=1|hidden` opens the tray popup.
    pub fn apply_dev_route(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !cfg!(debug_assertions) {
            return;
        }
        match std::env::var("YMUSIC_DEV_CAPTIONS").ok().filter(|value| !value.is_empty()) {
            Some(track) if track != "1" => self.playback.update(cx, |playback, cx| playback.select_caption(track, cx)),
            Some(_) => self.playback.update(cx, |playback, cx| playback.set_captions(true, cx)),
            None => {}
        }
        if let Ok(quality) = std::env::var("YMUSIC_DEV_QUALITY") {
            self.playback.update(cx, |playback, cx| playback.set_quality(quality, cx));
        }
        if let Some(seconds) = std::env::var("YMUSIC_DEV_QUIT_AFTER").ok().and_then(|value| value.parse().ok()) {
            let executor = cx.background_executor().clone();
            cx.spawn(async move |_, cx| {
                executor.timer(std::time::Duration::from_secs(seconds)).await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
        // `YMUSIC_DEV_CLOSE_AFTER=<s>` presses the window's close button then.
        if let Some(seconds) = std::env::var("YMUSIC_DEV_CLOSE_AFTER").ok().and_then(|value| value.parse().ok()) {
            let executor = cx.background_executor().clone();
            cx.spawn_in(window, async move |this, cx| {
                executor.timer(std::time::Duration::from_secs(seconds)).await;
                let close = this.update_in(cx, |shell, window, cx| shell.close_requested(window, cx));
                if close.unwrap_or(false) {
                    cx.update(|window, _| window.remove_window()).ok();
                }
            })
            .detach();
        }
        dev_keys(window, cx);
        crate::a11y::dev_dump_tree(window, cx);
        // `YMUSIC_DEV_DRAG=x0,y,x1` presses at (x0, y) after 8 s and drags to x1 (`x0,y0,x1,y1`: to
        // (x1, y1)) and releases a second later, to check dragging without driving the real mouse.
        if let Some((from, y, to, to_y)) = std::env::var("YMUSIC_DEV_DRAG").ok().and_then(|spec| {
            let values: Vec<f32> = spec.split(',').filter_map(|value| value.trim().parse().ok()).collect();
            match values[..] {
                [from, y, to] => Some((from, y, to, y)),
                [from, y, to, to_y] => Some((from, y, to, to_y)),
                _ => None,
            }
        }) {
            let executor = cx.background_executor().clone();
            cx.spawn_in(window, async move |_, cx| {
                executor.timer(Duration::from_secs(8)).await;
                let press = MouseDownEvent {
                    button: MouseButton::Left,
                    position: point(px(from), px(y)),
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                };
                cx.update(|window, cx| window.dispatch_event(PlatformInput::MouseDown(press), cx)).ok();
                for step in 1..=20 {
                    executor.timer(Duration::from_millis(16)).await;
                    let motion = MouseMoveEvent {
                        position: point(
                            px(from + (to - from) * step as f32 / 20.),
                            px(y + (to_y - y) * step as f32 / 20.),
                        ),
                        pressed_button: Some(MouseButton::Left),
                        modifiers: Modifiers::default(),
                    };
                    cx.update(|window, cx| window.dispatch_event(PlatformInput::MouseMove(motion), cx)).ok();
                }
                // Held a moment before the release, so edge autoscroll has time to run.
                executor.timer(Duration::from_secs(1)).await;
                let release = MouseUpEvent {
                    button: MouseButton::Left,
                    position: point(px(to), px(to_y)),
                    modifiers: Modifiers::default(),
                    click_count: 1,
                };
                cx.update(|window, cx| window.dispatch_event(PlatformInput::MouseUp(release), cx)).ok();
            })
            .detach();
        }
        if let Ok(mode) = std::env::var("YMUSIC_DEV_TRAY_POPUP") {
            self.dev_tray_popup(mode, window, cx);
        }
        if let Ok(spec) = std::env::var("YMUSIC_DEV_PLAYER") {
            self.dev_player(&spec, cx);
        }
        let Ok(route) = std::env::var("YMUSIC_DEV_ROUTE") else { return };
        match route.split_once(':') {
            Some(("search", query)) => self.dev_search(query.to_owned(), window, cx),
            Some(("searchfilter", spec)) => self.dev_search_filter(spec, window, cx),
            Some(("musictab", index)) => {
                self.section = Section::YtMusic;
                let tabs = MusicTab::listed(self.guest);
                self.music_tab = tabs[index.parse::<usize>().unwrap_or(0).min(tabs.len() - 1)];
            }
            Some(("open", link)) => {
                if let Some(source) = FeedSource::from_link(link) {
                    self.push(source, None, cx);
                }
            }
            Some(("play", url)) => self.play_link(url.to_owned(), cx),
            Some((route @ ("library" | "localplay" | "localnowplaying"), path)) => {
                self.section = Section::Library;
                self.now_playing_open = route == "localnowplaying";
                let view = self.library_view(cx);
                let play_first = route != "library";
                view.update(cx, |library, cx| library.scan_path(path.into(), play_first, cx));
            }
            Some(("librarytab", index)) => {
                self.section = Section::Library;
                let view = self.library_view(cx);
                let index = index.parse().unwrap_or(0);
                view.update(cx, |library, cx| library.select_tab_index(index, cx));
            }
            Some(("libraryact", actions)) => {
                self.section = Section::Library;
                let view = self.library_view(cx);
                view.update(cx, |library, cx| library.queue_dev_actions(actions, cx));
            }
            Some(("signin-paste", path)) => self.dev_sign_in_paste(path.into(), cx),
            Some(("playlistdialog", spec)) => {
                let (dialog, link) = spec.split_once(':').unwrap_or(("download", spec));
                if let Some(source) = FeedSource::from_link(link) {
                    let view = self.feed_view(source, None, cx);
                    self.push_layer(Layer::Feed { view: view.clone(), title: t(Str::A11yKindPlaylist).into() }, cx);
                    let (local, executor) = (dialog == "local", cx.background_executor().clone());
                    cx.spawn_in(window, async move |_, cx| {
                        for _ in 0..60 {
                            executor.timer(Duration::from_millis(500)).await;
                            let opened =
                                view.update_in(cx, |view, window, cx| view.open_playlist_dialog(local, window, cx));
                            if opened.unwrap_or(true) {
                                return;
                            }
                        }
                    })
                    .detach();
                }
            }
            Some(("downloadsaction", spec)) => {
                self.section = Section::Downloads;
                let (action, video_id) = spec.split_once(':').unwrap_or((spec, ""));
                let (action, video_id) = (action.to_owned(), video_id.to_owned());
                let (view, executor) = (self.downloads_view(cx), cx.background_executor().clone());
                cx.spawn_in(window, async move |_, cx| {
                    for _ in 0..20 {
                        executor.timer(Duration::from_millis(500)).await;
                        let done =
                            view.update_in(cx, |view, window, cx| view.dev_action(&action, &video_id, window, cx));
                        if done.unwrap_or(true) {
                            return;
                        }
                    }
                })
                .detach();
            }
            Some(("quickdownload", video_id)) => {
                self.section = Section::Downloads;
                let target =
                    DownloadTarget { video_id: video_id.to_owned(), title: video_id.to_owned(), thumbnail_url: None };
                window.defer(cx, move |window, cx| crate::quick_download::launch(target, window, cx));
            }
            _ if route == "quickpreset" => {
                self.section = Section::Settings;
                window.defer(cx, crate::quick_download::QuickPresetEditor::open);
            }
            Some(("downloaddialog", video_id)) => {
                self.pending_download = Some(DownloadTarget {
                    video_id: video_id.to_owned(),
                    title: video_id.to_owned(),
                    thumbnail_url: Some(format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg")),
                });
            }
            Some(("download", spec)) => {
                // `YMUSIC_DEV_DOWNLOAD_LIBRARY_TAB=<n>` watches that Library tab instead of the queue.
                match std::env::var("YMUSIC_DEV_DOWNLOAD_LIBRARY_TAB").ok().and_then(|tab| tab.parse().ok()) {
                    Some(index) => {
                        self.section = Section::Library;
                        let view = self.library_view(cx);
                        view.update(cx, |library, cx| library.select_tab_index(index, cx));
                    }
                    None => self.section = Section::Downloads,
                }
                self.dev_download(spec, cx);
            }
            _ if route == "devicelink" => self.dev_device_link(cx),
            _ if route == "signout" => self.dev_sign_out(cx),
            Some(("nowplaying", url)) => {
                self.now_playing_open = true;
                self.play_link(url.to_owned(), cx);
            }
            _ if route == "trending" => self.discover_tab = DiscoverTab::Trending,
            Some(("details", video_id)) => self.pending_details = Some(video_id.to_owned()),
            Some(("addtoplaylist", video_id)) => {
                let video_id = video_id.to_owned();
                window.defer(cx, move |window, cx| crate::yt_playlist::AddToPlaylist::open(video_id, window, cx));
            }
            Some(("discovertab", index)) => {
                self.section = Section::Discover;
                let tabs = DiscoverTab::listed(self.guest);
                self.discover_tab = tabs[index.parse::<usize>().unwrap_or(0).min(tabs.len() - 1)];
            }
            _ if route == "searchinput" => self.section_search(window, cx),
            _ if route == "drawer" => self.drawer_open = true,
            _ if route == "music" => self.section = Section::YtMusic,
            _ if route == "playagain" => self.section = Section::PlayAgain,
            _ if route == "downloads" => self.section = Section::Downloads,
            _ if route == "settings" => self.section = Section::Settings,
            Some(("settings", dialog)) => {
                self.section = Section::Settings;
                let view = self.settings_view(cx);
                let dialog = dialog.to_owned();
                window.defer(cx, move |window, cx| match dialog.as_str() {
                    "accent" => crate::accent::AccentPicker::open("", |_, _| {}, window, cx),
                    "captions" => crate::caption_style::CaptionStyleDialog::open(window, cx),
                    "region" => crate::settings_lists::RegionPicker::open(view, window, cx),
                    "licenses" => crate::settings_lists::Licenses::open(window, cx),
                    other => match other.strip_prefix("playercache=").and_then(|mb| mb.parse().ok()) {
                        Some(max_mb) => view.update(cx, |view, cx| view.set_cache_max(max_mb, cx)),
                        None => view.read(cx).scroll_to_end(),
                    },
                });
            }
            _ if route == "shortcuts" => window.defer(cx, crate::shortcuts_help::ShortcutsHelp::open),
            _ if route == "checkupdate" => window.defer(cx, crate::app_update::CheckUpdateDialog::open),
            _ if route == "feedback" => self.section = Section::Feedback,
            Some(("feedback", spec)) => {
                self.section = Section::Feedback;
                let (mode, text) = spec.split_once(':').unwrap_or((spec, ""));
                let (send, text) = (mode == "send", text.to_owned());
                let view = self.feedback.get_or_insert_with(|| cx.new(|_| FeedbackView::new())).clone();
                window.defer(cx, move |window, cx| {
                    view.update(cx, |view, cx| view.dev_message(text, send, window, cx));
                });
            }
            _ if route == "speedpitch" => self.pending_sound = Some(SoundDialog::SpeedPitch),
            _ if route == "equalizer" => self.pending_sound = Some(SoundDialog::Equalizer),
            _ if route == "sleeptimer" => {
                let playback = self.playback.clone();
                window.defer(cx, move |window, cx| crate::sleep_timer::SleepTimerDialog::open(playback, window, cx));
            }
            _ if route == "signin" => {
                self.section = Section::Settings;
                self.pending_signin = true;
            }
            _ if route == "protect" || route == "signin:paste" => {
                self.section = Section::Settings;
                self.open_sign_in(window, cx);
                if let Some(Layer::SignIn(view)) = self.stacks.get(&self.section).and_then(|stack| stack.pushed.last())
                {
                    let protect = route == "protect";
                    view.update(cx, |view, _| if protect { view.dev_protect() } else { view.dev_paste() });
                }
            }
            Some(("playagain", "resume")) => {
                self.section = Section::PlayAgain;
                let view = self.play_again_view(cx);
                view.update(cx, |view, cx| view.resume_newest(cx));
            }
            _ => {}
        }
    }

    fn settings_view(&mut self, cx: &mut Context<Self>) -> Entity<SettingsView> {
        if let Some(view) = &self.settings {
            return view.clone();
        }
        let playback = self.playback.clone();
        let view = cx.new(|cx| SettingsView::new(playback, cx));
        let locale = cx.subscribe(&view, |shell, _, _: &LocaleChanged, cx| {
            for root in shell.roots.values() {
                root.update(cx, |root, cx| root.reload(cx));
            }
        });
        self._subscriptions.push(locale);
        self.settings = Some(view.clone());
        view
    }

    fn downloads_view(&mut self, cx: &mut Context<Self>) -> Entity<DownloadsView> {
        if let Some(view) = &self.downloads {
            return view.clone();
        }
        let service = cx.global::<AppGraph>().downloads.clone();
        let view = cx.new(|cx| DownloadsView::new(service, cx));
        let play = cx.subscribe(&view, |shell, _, event: &PlayLocal, cx| {
            let (items, index, shuffle) = (event.items.clone(), event.index, event.shuffle);
            shell.playback.update(cx, |playback, cx| playback.play_queue(items, index, shuffle, cx));
        });
        let reveal = cx.subscribe(&view, |shell, _, event: &RevealInLibrary, cx| {
            shell.stacks.entry(Section::Library).or_default().pushed.clear();
            shell.select_section(Section::Library, cx);
            let library = shell.library_view(cx);
            let file = event.file.clone();
            library.update(cx, |library, cx| library.reveal_file(file, cx));
        });
        let selection = cx.subscribe(&view, |_, _, _: &SelectionModeChanged, cx| cx.notify());
        self._subscriptions.extend([play, reveal, selection]);
        self.downloads = Some(view.clone());
        view
    }

    fn play_again_view(&mut self, cx: &mut Context<Self>) -> Entity<PlayAgainView> {
        if let Some(view) = &self.play_again {
            return view.clone();
        }
        let history = cx.global::<AppGraph>().history.clone();
        let view = cx.new(|cx| PlayAgainView::new(history, cx));
        let resume = cx.subscribe(&view, |shell, _, event: &ResumeQueue, cx| {
            let (queue_id, items, index, start_ms) =
                (event.queue_id.clone(), event.items.clone(), event.index, event.start_ms);
            let source_token = event.source_token.clone();
            shell
                .playback
                .update(cx, |playback, cx| playback.resume_queue(queue_id, items, index, start_ms, source_token, cx));
        });
        self._subscriptions.push(resume);
        self.play_again = Some(view.clone());
        view
    }

    fn library_view(&mut self, cx: &mut Context<Self>) -> Entity<LibraryView> {
        if let Some(view) = &self.library {
            return view.clone();
        }
        let store = cx.global::<AppGraph>().media.clone();
        let view = cx.new(|cx| LibraryView::new(store, cx));
        let play = cx.subscribe(&view, |shell, _, event: &PlayLocal, cx| {
            let (items, index, shuffle) = (event.items.clone(), event.index, event.shuffle);
            shell.playback.update(cx, |playback, cx| playback.play_queue(items, index, shuffle, cx));
        });
        let queue = cx.subscribe(&view, |shell, _, event: &QueueLocal, cx| {
            let (items, next) = (event.items.clone(), event.next);
            shell.playback.update(cx, |playback, cx| {
                if next { playback.queue_next(items, cx) } else { playback.queue_last(items, cx) }
            });
        });
        self._subscriptions.extend([play, queue]);
        self.library = Some(view.clone());
        view
    }

    /// Debug route: signs in with a cookie paste read from a file; the outcome goes to the log.
    fn dev_sign_in_paste(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let graph = cx.global::<AppGraph>();
        let (jar, engines, log) = (graph.cookies.clone(), graph.engines.clone(), graph.log.fork("signin"));
        let done = on_core(cx, async move {
            let text = tokio::fs::read_to_string(&path).await.unwrap_or_default();
            let cookies = ym_signin::parse_cookie_paste(&text);
            log.info(&format!("paste parsed {} cookies", cookies.len()));
            let result = crate::signin::sign_in_with_cookies(cookies, jar, engines, &log).await;
            if let Err(error) = &result {
                log.warn("sign-in failed", Some(error));
            }
            result.is_ok()
        });
        cx.spawn(async move |_, cx| {
            if done.await == Some(true) {
                cx.update(|cx| {
                    AccountController::global(cx).update(cx, |controller, cx| controller.on_login_complete(cx))
                });
            }
        })
        .detach();
    }

    /// Debug: `speed=2,pitch=1,preset=1,loop=One,shuffle=1,sleep=<seconds>,video=0,boot=1` applied at start;
    /// `seek=<after s>@<to s>` (repeatable) seeks once that many seconds have passed;
    /// `speedpitch=<s>` / `equalizer=<s>` open that dialog after `s` seconds.
    fn dev_player(&mut self, spec: &str, cx: &mut Context<Self>) {
        let mut effects = self.playback.read(cx).effects;
        for (key, value) in spec.split(',').filter_map(|pair| pair.split_once('=')) {
            let number = value.parse::<f32>().ok();
            match key {
                "speed" => effects.speed = number.unwrap_or(effects.speed),
                "pitch" => effects.pitch = number.unwrap_or(effects.pitch),
                "preset" => {
                    if let Some((_, bands)) =
                        value.parse::<usize>().ok().and_then(|index| crate::audio_effects::EQ_PRESETS.get(index))
                    {
                        effects.tone.eq_db = *bands;
                    }
                }
                "loop" => {
                    let mode = crate::queue_nav::LoopMode::from_name(value);
                    self.playback.update(cx, |playback, cx| playback.set_loop_mode(mode, cx));
                }
                "shuffle" => self.playback.update(cx, |playback, cx| playback.set_shuffle(value == "1", cx)),
                "video" => self.playback.update(cx, |playback, cx| playback.set_video(value != "0", cx)),
                "speedpitch" | "equalizer" => {
                    let dialog = if key == "equalizer" { SoundDialog::Equalizer } else { SoundDialog::SpeedPitch };
                    let seconds = value.parse().unwrap_or(0);
                    let executor = cx.background_executor().clone();
                    cx.spawn(async move |shell, cx| {
                        executor.timer(std::time::Duration::from_secs(seconds)).await;
                        shell
                            .update(cx, |shell, cx| {
                                shell.pending_sound = Some(dialog);
                                cx.notify();
                            })
                            .ok();
                    })
                    .detach();
                }
                "boot" => {
                    let graph = cx.global::<AppGraph>();
                    let (sessions, log) = (graph.youtube.clone(), graph.log.fork("dev-player"));
                    graph.tokio.spawn(async move {
                        match sessions.get().await {
                            Ok(_) => log.info("youtube session booted"),
                            Err(error) => log.warn("youtube session boot failed", Some(&error)),
                        }
                    });
                }
                "reload" => {
                    let seconds = value.parse().unwrap_or(0);
                    let executor = cx.background_executor().clone();
                    cx.spawn(async move |shell, cx| {
                        executor.timer(std::time::Duration::from_secs(seconds)).await;
                        shell
                            .update(cx, |shell, cx| shell.playback.update(cx, |playback, cx| playback.reload(cx)))
                            .ok();
                    })
                    .detach();
                }
                "seek" => {
                    let Some((after, to)) = value.split_once('@') else { continue };
                    let (after, to) = (after.parse().unwrap_or(0), to.parse::<i64>().unwrap_or(0));
                    let executor = cx.background_executor().clone();
                    cx.spawn(async move |shell, cx| {
                        executor.timer(std::time::Duration::from_secs(after)).await;
                        shell
                            .update(cx, |shell, cx| {
                                shell.playback.update(cx, |playback, cx| playback.seek(to * 1000, cx))
                            })
                            .ok();
                    })
                    .detach();
                }
                "sleep" => {
                    let duration = value.parse().ok().map(std::time::Duration::from_secs);
                    self.playback.update(cx, |playback, cx| playback.set_sleep_timer(duration, cx));
                }
                _ => {}
            }
        }
        self.playback.update(cx, |playback, cx| playback.set_effects(effects, cx));
    }

    /// Debug route: probes and downloads one video, logging every queue change. A
    /// `YMUSIC_DEV_DOWNLOAD_DIR` is added to the Library as a picked download folder is.
    fn dev_download(&mut self, spec: &str, cx: &mut Context<Self>) {
        let graph = cx.global::<AppGraph>();
        let (downloads, settings, media, log) =
            (graph.downloads.clone(), graph.settings.clone(), graph.media.clone(), graph.log.fork("dev-download"));
        let history = graph.history.clone();
        let (format, video_id) = spec.split_once(':').unwrap_or(("M4A", spec));
        let Some(format) = ym_download::DownloadFormat::from_name(format) else {
            log.warn(&format!("unknown download format {format}"), None);
            return;
        };
        let video_id = video_id.to_owned();
        graph.tokio.spawn(async move {
            if let Some(dir) = std::env::var_os("YMUSIC_DEV_DOWNLOAD_DIR")
                && let Err(error) = settings.put_raw(
                    crate::downloads::DOWNLOAD_LOCATION_KEY,
                    crate::downloads::folder_uri(std::path::Path::new(&dir)),
                )
            {
                log.warn(&format!("the dev download folder could not be saved: {error}"), None);
            }
            if let Some(dir) = std::env::var_os("YMUSIC_DEV_DOWNLOAD_DIR").map(std::path::PathBuf::from) {
                let (media, history, register_log) = (media.clone(), history.clone(), log.clone());
                let registered =
                    tokio::task::spawn_blocking(move || {
                        match crate::downloads::register_download_folder(&media, &dir) {
                            Ok(()) => crate::downloads::scan_download_folder(&media, &history, &dir, &register_log),
                            Err(error) => register_log
                                .warn("the dev download folder could not be added to the Library", Some(&error)),
                        }
                    });
                if let Err(error) = registered.await {
                    log.warn("the dev download folder could not be added to the Library", Some(&error));
                }
            }
            let mut changes = downloads.subscribe();
            match downloads.probe(&video_id).await {
                Ok(options) => log.info(&format!(
                    "options: {}ms, {} video heights, audio {:?}, {} captions",
                    options.duration_ms,
                    options.video.len(),
                    options.audio.iter().map(|option| option.format).collect::<Vec<_>>(),
                    options.captions.len()
                )),
                Err(error) => log.warn("download probe failed", Some(&error)),
            }
            let id = downloads.enqueue(ym_download::DownloadRequest {
                video_id: video_id.clone(),
                title: video_id.clone(),
                artist: None,
                thumbnail_url: None,
                format,
                requested_height: format.is_video().then_some(360),
                file_name: None,
                audio_track_id: None,
                captions: None,
                audio_language: None,
                caption_language: None,
                audio_quality: ym_download::AudioQuality::Best,
            });
            while let Ok(change) = changes.recv().await {
                match change {
                    ym_download::DownloadChange::ProgressChanged { .. } => {}
                    ym_download::DownloadChange::Completed { id: done, file_uri, bytes } if done == id => {
                        log.info(&format!("download completed: {file_uri} ({bytes} bytes)"));
                        return;
                    }
                    ym_download::DownloadChange::StateChanged { id: changed, state, error } if changed == id => {
                        log.info(&format!("download {state:?} {error:?}"));
                        if state == ym_download::DownloadState::Failed {
                            return;
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    /// Debug route: opens a device link and logs the QR payload and code, then waits for the phone.
    fn dev_device_link(&mut self, cx: &mut Context<Self>) {
        let graph = cx.global::<AppGraph>();
        let (service, jar, engines, log) =
            (graph.remote.clone(), graph.cookies.clone(), graph.engines.clone(), graph.log.fork("devicelink"));
        graph.tokio.spawn(async move {
            match crate::signin::start_device_link(&service).await {
                Ok(offer) => {
                    log.info(&format!("scan {} and confirm {}", offer.qr_payload(), offer.confirmation_code()));
                    match crate::signin::await_device_link(service, offer, jar, engines, &log).await {
                        Ok(()) => log.info("signed in"),
                        Err(error) => log.warn("device link failed", Some(&error)),
                    }
                }
                Err(error) => log.warn("device link unavailable", Some(&error)),
            }
        });
    }

    fn dev_sign_out(&mut self, cx: &mut Context<Self>) {
        AccountController::global(cx).update(cx, |controller, cx| controller.sign_out(cx));
    }

    /// Resolves a shared YouTube link and plays it when it names a video.
    fn play_link(&mut self, url: String, cx: &mut Context<Self>) {
        let graph = cx.global::<AppGraph>();
        let (engine, log) = (graph.engine(), graph.log.fork("link"));
        let resolve = on_core(cx, async move { engine.resolve_link(&url, &log).await });
        cx.spawn(async move |this, cx| {
            if let Some(Ok(Some(ym_engine::yt::YtLinkTarget::Video { item, .. }))) = resolve.await {
                this.update(cx, |shell, cx| {
                    shell.playback.update(cx, |playback, cx| playback.play_feed(*item, None, cx))
                })
                .ok();
            }
        })
        .detach();
    }

    fn feed_view(
        &mut self,
        source: FeedSource,
        title: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Entity<FeedView> {
        let view = cx.new(|cx| FeedView::new(source, title, cx));
        let navigate = cx.subscribe(&view, |shell, _, event: &Navigate, cx| {
            shell.push(event.source.clone(), event.title.clone(), cx);
        });
        let search = cx.subscribe(&view, |shell, _, _: &RequestSearch, cx| {
            shell.pending_search = true;
            cx.notify();
        });
        let play = cx.subscribe(&view, |shell, _, event: &Play, cx| {
            let (item, queue, shuffle) = (event.item.clone(), event.queue.clone(), event.shuffle);
            let (playlist, playlist_total) = (event.playlist.clone(), event.playlist_total);
            shell.playback.update(cx, |playback, cx| {
                // The JVM playAll sets the shuffle mode before the queue starts.
                if shuffle {
                    playback.set_shuffle(true, cx);
                }
                match (playlist, queue) {
                    (Some(url), Some(items)) => playback.play_playlist(item, items, url, playlist_total, cx),
                    (_, queue) => playback.play_feed(item, queue, cx),
                }
            });
        });
        let action = cx.subscribe(&view, |shell, _, event: &ItemAction, cx| {
            let item = event.item.clone();
            match event.action {
                FeedAction::QueueNext => {
                    shell.playback.update(cx, |playback, cx| playback.queue_next(vec![QueueItem::from_feed(&item)], cx))
                }
                FeedAction::QueueLast => {
                    shell.playback.update(cx, |playback, cx| playback.queue_last(vec![QueueItem::from_feed(&item)], cx))
                }
                FeedAction::Radio => shell.playback.update(cx, |playback, cx| playback.play_feed(item, None, cx)),
                FeedAction::Download => {
                    shell.pending_download = Some(DownloadTarget {
                        video_id: item.id.clone(),
                        title: item.title.clone(),
                        thumbnail_url: item.thumbs.last().map(|thumb| {
                            if thumb.url.starts_with("//") { format!("https:{}", thumb.url) } else { thumb.url.clone() }
                        }),
                    });
                    cx.notify();
                }
            }
        });
        let download = cx.subscribe(&view, |shell, _, event: &OpenPlaylistDownload, cx| {
            shell.open_playlist_download(event.0.clone(), cx);
        });
        self._subscriptions.extend([navigate, search, play, action, download]);
        view
    }

    fn open_playlist_download(&mut self, view: Entity<PlaylistDownload>, cx: &mut Context<Self>) {
        let done = cx.subscribe(&view, |shell, view, _: &PlaylistDownloadDone, cx| {
            for stack in shell.stacks.values_mut() {
                stack.pushed.retain(|layer| !matches!(layer, Layer::PlaylistDownload(open) if *open == view));
            }
            cx.notify();
        });
        self._subscriptions.push(done);
        self.push_layer(Layer::PlaylistDownload(view), cx);
    }

    fn root(&mut self, source: FeedSource, cx: &mut Context<Self>) -> Entity<FeedView> {
        if let Some(view) = self.roots.get(&source) {
            return view.clone();
        }
        let view = self.feed_view(source.clone(), None, cx);
        self.roots.insert(source, view.clone());
        view
    }

    /// The feed on screen: the top layer's, else the section root's.
    fn visible_feed(&self, cx: &App) -> Option<Entity<FeedView>> {
        match self.stacks.get(&self.section).and_then(|stack| stack.pushed.last()) {
            Some(Layer::Feed { view, .. }) => Some(view.clone()),
            Some(Layer::Search(view)) => {
                let search = view.read(cx);
                if search.editing() { None } else { search.results().cloned() }
            }
            Some(_) => None,
            None => match self.section {
                Section::Discover => self.roots.get(&self.discover_tab.source()).cloned(),
                Section::YtMusic => self.roots.get(&self.music_tab.source()).cloned(),
                _ => None,
            },
        }
    }

    fn push_layer(&mut self, layer: Layer, cx: &mut Context<Self>) {
        self.close_browser(cx);
        self.now_playing_open = false;
        if self.section == Section::Library
            && let Some(view) = &self.library
        {
            view.update(cx, |view, cx| view.abandon_selection(cx));
        }
        self.stacks.entry(self.section).or_default().pushed.push(layer);
        cx.notify();
    }

    fn push(&mut self, source: FeedSource, title: Option<SharedString>, cx: &mut Context<Self>) {
        let title = title.unwrap_or_else(|| match source {
            FeedSource::Playlist(_) | FeedSource::MusicBrowse(_) => t(Str::A11yKindPlaylist).into(),
            _ => SharedString::default(),
        });
        let view = self.feed_view(source, None, cx);
        self.push_layer(Layer::Feed { view, title }, cx);
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.browser_open {
            if self.browser.can_go_back() {
                self.browser.go_back();
                cx.notify();
            } else {
                self.close_browser(cx);
            }
            return;
        }
        if let Some(Layer::LibrarySearch(view)) = self.stacks.get(&self.section).and_then(|stack| stack.pushed.last())
            && view.clone().update(cx, |view, cx| view.back(cx))
        {
            return;
        }
        if let Some(Layer::Search(view)) = self.stacks.get(&self.section).and_then(|stack| stack.pushed.last()) {
            let search = view.read(cx);
            if search.editing() && search.submitted().is_some() {
                view.clone().update(cx, |view, cx| view.back(cx));
                cx.notify();
                return;
            }
        }
        if self.stacks.entry(self.section).or_default().pushed.pop().is_some() {
            self.rebuild_local_discover(cx);
            cx.notify();
            return;
        }
        if self.section == Section::Library
            && let Some(library) = self.library.clone()
            && library.update(cx, |library, cx| library.back(cx))
        {
            return;
        }
        // The JVM onBack's last step: any other section goes back to Discover.
        if self.section != Section::Discover {
            self.select_section(Section::Discover, cx);
        }
    }

    fn open_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.stacks.get(&self.section).and_then(|stack| stack.pushed.last()), Some(Layer::SignIn(_))) {
            return;
        }
        let view = cx.new(|cx| SignInView::new(window, cx));
        let events = cx.subscribe(&view, |shell, view, event: &SignInEvent, cx| {
            for stack in shell.stacks.values_mut() {
                stack.pushed.retain(|layer| !matches!(layer, Layer::SignIn(open) if *open == view));
            }
            if matches!(event, SignInEvent::Done) {
                AccountController::global(cx).update(cx, |controller, cx| controller.on_login_complete(cx));
            }
            cx.notify();
        });
        self._subscriptions.push(events);
        self.push_layer(Layer::SignIn(view), cx);
    }

    /// Every feed reloads under the new identity (the Account and YT Music Library feeds through
    /// their views, which follow the account controller).
    fn account_changed(&mut self, cx: &mut Context<Self>) {
        let signed_in = AccountController::global(cx).read(cx).signed_in;
        // The JVM AccountController: the next YouTube load re-inits under the new identity, and after a
        // sign-in an item that failed for want of one (or a captcha) plays again.
        self.playback.update(cx, |playback, cx| {
            playback.refresh_on_next();
            let blocked = matches!(&playback.state, PlaybackState::Error(failure) if failure.needs_sign_in() || failure.code == "captcha");
            if signed_in && blocked {
                playback.play(cx);
            }
        });
        for (source, root) in &self.roots {
            if !matches!(source, FeedSource::Account | FeedSource::MusicLibrary) {
                root.update(cx, |root, cx| root.reload(cx));
            }
        }
        if signed_in {
            if let Ok(cookies) = cx.global::<AppGraph>().cookies.export_all() {
                self.browser.set_seed_cookies(cookies);
            }
            if let Some(downloads) = &self.downloads {
                downloads.update(cx, |downloads, _| downloads.signed_in());
            }
        } else {
            self.browser_cookie_sig = None;
            self.browser.clear_google_cookies();
        }
    }

    /// The section's own search: YouTube on Discover, YouTube Music on YT Music, local files on Library.
    fn section_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.section {
            Section::Library => self.open_library_search(window, cx),
            Section::YtMusic => self.open_search(SearchMode::Music, window, cx),
            Section::Discover => self.open_search(SearchMode::YouTube, window, cx),
            _ => {}
        }
    }

    /// Moves the stack's first layer that `find` picks to the top; false when there is none.
    fn raise_layer(&mut self, find: impl Fn(&Layer) -> bool, cx: &mut Context<Self>) -> bool {
        let stack = self.stacks.entry(self.section).or_default();
        let Some(index) = stack.pushed.iter().position(find) else { return false };
        if index + 1 < stack.pushed.len() {
            let layer = stack.pushed.remove(index);
            if let Layer::Search(view) = &layer {
                view.update(cx, |view, cx| view.raised(cx));
            }
            stack.pushed.push(layer);
        }
        self.now_playing_open = false;
        cx.notify();
        true
    }

    /// Raises the stack's search layer with its query and results, or pushes a new one in `mode`.
    fn open_search(&mut self, mode: SearchMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.raise_layer(|layer| matches!(layer, Layer::Search(_)), cx) {
            return;
        }
        let view = cx.new(|cx| SearchView::new(mode, window, cx));
        let events = cx.subscribe_in(&view, window, |shell, view, event: &SearchEvent, window, cx| match event {
            SearchEvent::Submit(query) => shell.run_search(view, query.clone(), window, cx),
            SearchEvent::Back => shell.back(cx),
        });
        self._subscriptions.push(events);
        self.push_layer(Layer::Search(view), cx);
    }

    /// Shows `query`'s results in the search layer, in the service it searches.
    fn run_search(&mut self, view: &Entity<SearchView>, query: String, window: &mut Window, cx: &mut Context<Self>) {
        let source = match view.read(cx).mode() {
            SearchMode::Music => FeedSource::MusicSearch(query.clone(), None),
            SearchMode::YouTube => FeedSource::Search(query.clone(), None),
        };
        let results = self.feed_view(source, None, cx);
        view.update(cx, |view, cx| view.show_results(query, results, window, cx));
        cx.notify();
    }

    fn top_search(&self) -> Option<Entity<SearchView>> {
        match self.stacks.get(&self.section).and_then(|stack| stack.pushed.last()) {
            Some(Layer::Search(view)) => Some(view.clone()),
            _ => None,
        }
    }

    /// Runs `query` in Discover's search layer, as the JVM searchOnline does.
    fn search_online(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.select_section(Section::Discover, cx);
        self.open_search(SearchMode::YouTube, window, cx);
        if let Some(view) = self.top_search() {
            self.run_search(&view, query, window, cx);
        }
    }

    fn search_music(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.select_section(Section::YtMusic, cx);
        self.open_search(SearchMode::Music, window, cx);
        if let Some(view) = self.top_search() {
            self.run_search(&view, query, window, cx);
        }
    }

    fn subscribe_omnibox(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) -> Subscription {
        cx.subscribe_in(input, window, |shell, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                shell.omnibox_open = true;
                shell.omnibox_query_changed(input.read(cx).value().to_string(), cx);
            }
            InputEvent::PressEnter { secondary, .. } => {
                let engine = if *secondary { OmniboxEngine::Google } else { shell.omnibox_engine };
                let value = input.read(cx).value().to_string();
                shell.omnibox_submit(value, engine, window, cx);
            }
            _ => {}
        })
    }

    fn focus_omnibox(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.omnibox_open = true;
        let handle = self.omnibox.focus_handle(cx);
        self.omnibox.update(cx, |state, cx| state.focus(window, cx));
        if !self.omnibox.read(cx).value().is_empty() {
            handle.dispatch_action(&SelectAll, window, cx);
        }
        cx.notify();
    }

    fn set_omnibox_engine(&mut self, engine: OmniboxEngine, window: &mut Window, cx: &mut Context<Self>) {
        self.omnibox_engine = engine;
        persist_setting(cx, OMNIBOX_ENGINE_KEY, engine.key().to_owned());
        let text = self.omnibox.read(cx).value().to_string();
        let was_focused = self.omnibox.focus_handle(cx).is_focused(window);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(engine.placeholder()).default_value(text));
        self._omnibox_sub = Self::subscribe_omnibox(&input, window, cx);
        if was_focused {
            input.update(cx, |state, cx| state.focus(window, cx));
        }
        self.omnibox = input;
        cx.notify();
    }

    fn omnibox_query_changed(&mut self, query: String, cx: &mut Context<Self>) {
        self.omnibox_gen += 1;
        let generation = self.omnibox_gen;
        cx.notify();
        let trimmed = query.trim().to_owned();
        if trimmed.is_empty() || parse_web_url(&trimmed).is_some() {
            self.omnibox_suggestions.clear();
            return;
        }
        let graph = cx.global::<AppGraph>();
        let (engine, log, mode) = (graph.engine(), graph.log.fork("omnibox"), self.omnibox_engine);
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            executor.timer(OMNIBOX_SUGGEST_DEBOUNCE).await;
            if this.read_with(cx, |shell, _| shell.omnibox_gen != generation).unwrap_or(true) {
                return;
            }
            let fetch = cx.update(|cx| {
                on_core(cx, async move {
                    match mode {
                        OmniboxEngine::Gemini => Ok(Vec::new()),
                        OmniboxEngine::Music => engine.music_search_suggestions(&trimmed, &log).await,
                        OmniboxEngine::Google | OmniboxEngine::Bing | OmniboxEngine::YouTube => {
                            engine.search_suggestions(&trimmed, &log).await
                        }
                    }
                })
            });
            let result = fetch.await;
            this.update(cx, |shell, cx| {
                if shell.omnibox_gen != generation {
                    return;
                }
                shell.omnibox_suggestions = match result {
                    Some(Ok(suggestions)) => suggestions,
                    _ => Vec::new(),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save_omnibox_history(&mut self, mut history: Vec<String>, cx: &mut Context<Self>) {
        history.truncate(OMNIBOX_HISTORY_LIMIT);
        let raw = history.join("\n");
        self.omnibox_history = history;
        cx.notify();
        persist_setting(cx, OMNIBOX_HISTORY_KEY, raw);
    }

    fn remove_omnibox_history(&mut self, entry: &str, cx: &mut Context<Self>) {
        let history = self.omnibox_history.iter().filter(|kept| *kept != entry).cloned().collect();
        self.save_omnibox_history(history, cx);
    }

    fn browser_data_dir(cx: &App) -> Option<PathBuf> {
        cx.try_global::<crate::desktop::WindowPrefs>()
            .and_then(|prefs| prefs.0.parent().map(|dir| dir.join("webview2")))
            .or_else(|| Some(crate::data_files::release_data_dir().join("webview2")))
    }

    fn navigate_browser_now(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if !BrowserHost::is_supported() {
            cx.open_url(&url);
            return;
        }
        self.browser_open = true;
        self.omnibox_open = false;
        self.drawer_open = false;
        self.now_playing_open = false;
        if !self.omnibox.focus_handle(cx).is_focused(window) {
            self.omnibox.update(cx, |state, cx| state.set_value(url.clone(), window, cx));
        }
        if let Ok(cookies) = cx.global::<AppGraph>().cookies.export_all()
            && !cookies.is_empty()
        {
            self.browser.set_seed_cookies(cookies);
        }
        self.browser.navigate(url, Self::browser_data_dir(cx), window);
        cx.notify();
    }

    fn open_in_browser(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if !BrowserHost::is_supported() {
            cx.open_url(&url);
            return;
        }
        if self.browser_open
            && let Some(active_id) = self.active_browser_tab
            && let Some(tab) = self.browser_tabs.iter_mut().find(|t| t.id == active_id)
        {
            tab.url = url.clone();
            tab.loading = true;
            self.navigate_browser_now(url, window, cx);
            return;
        }
        self.open_url_in_new_tab(url, window, cx);
    }

    fn open_url_in_new_tab(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if !BrowserHost::is_supported() {
            cx.open_url(&url);
            return;
        }
        let id = self.next_browser_tab_id;
        self.next_browser_tab_id += 1;
        self.browser_tabs.push(BrowserTab {
            id,
            url: url.clone(),
            title: String::new(),
            loading: true,
        });
        self.active_browser_tab = Some(id);
        self.navigate_browser_now(url, window, cx);
    }

    fn open_new_browser_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_url_in_new_tab(GOOGLE_HOME_URL.to_owned(), window, cx);
        let handle = self.omnibox.focus_handle(cx);
        self.omnibox.update(cx, |state, cx| state.focus(window, cx));
        if !self.omnibox.read(cx).value().is_empty() {
            handle.dispatch_action(&SelectAll, window, cx);
        }
        cx.notify();
    }

    fn switch_browser_tab(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab_url) = self.browser_tabs.iter().find(|t| t.id == id).map(|t| t.url.clone()) else {
            return;
        };
        self.active_browser_tab = Some(id);
        self.browser_open = true;
        self.omnibox_open = false;
        self.drawer_open = false;
        self.now_playing_open = false;
        if !self.omnibox.focus_handle(cx).is_focused(window) {
            self.omnibox.update(cx, |state, cx| state.set_value(tab_url.clone(), window, cx));
        }
        if self.browser.url() != tab_url {
            self.navigate_browser_now(tab_url, window, cx);
        } else {
            cx.notify();
        }
    }

    fn close_browser_tab(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(idx) = self.browser_tabs.iter().position(|t| t.id == id) else {
            return;
        };
        self.browser_tabs.remove(idx);
        if self.active_browser_tab == Some(id) {
            if self.browser_tabs.is_empty() {
                self.active_browser_tab = None;
                self.close_browser(cx);
                return;
            }
            let next_idx = idx.min(self.browser_tabs.len() - 1);
            let next_id = self.browser_tabs[next_idx].id;
            self.switch_browser_tab(next_id, window, cx);
            return;
        }
        cx.notify();
    }

    fn close_all_browser_tabs(&mut self, cx: &mut Context<Self>) {
        self.browser_tabs.clear();
        self.active_browser_tab = None;
        self.close_browser(cx);
    }

    fn ask_gemini(&mut self, prompt: String, window: &mut Window, cx: &mut Context<Self>) {
        let trimmed = prompt.trim().to_owned();
        if !trimmed.is_empty() {
            self.browser.set_pending_gemini_prompt(trimmed);
        }
        self.open_in_browser(GEMINI_HOME_URL.to_owned(), window, cx);
    }

    fn ask_gemini_about_current_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vi = ym_i18n::current_locale().starts_with("vi");
        let current_url = unwrap_google_redirect(self.browser.url());
        let title = self.browser.title().trim().to_owned();
        let prompt = if is_youtube_url(&current_url) {
            if vi {
                if title.is_empty() {
                    format!("Hãy tóm tắt nội dung video YouTube này bằng tiếng Việt: {current_url}")
                } else {
                    format!("Hãy tóm tắt nội dung video YouTube \"{title}\" ({current_url}) bằng tiếng Việt.")
                }
            } else if title.is_empty() {
                format!("Summarize this YouTube video: {current_url}")
            } else {
                format!("Summarize this YouTube video \"{title}\" ({current_url}).")
            }
        } else if !current_url.is_empty() {
            if vi {
                if title.is_empty() {
                    format!("Hãy tóm tắt và giải thích nội dung trang này bằng tiếng Việt: {current_url}")
                } else {
                    format!("Hãy tóm tắt và giải thích trang \"{title}\" ({current_url}) bằng tiếng Việt.")
                }
            } else if title.is_empty() {
                format!("Summarize and explain this page: {current_url}")
            } else {
                format!("Summarize and explain \"{title}\" ({current_url}).")
            }
        } else {
            String::new()
        };
        self.ask_gemini(prompt, window, cx);
    }

    fn on_browser_event(&mut self, event: BrowserEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let BrowserEvent::CookiesCaptured(cookies) = event {
            self.sync_cookies_from_browser(cookies, cx);
            return;
        }
        if let BrowserEvent::CaptureLinkRequested = event {
            self.download_from_browser(window, cx);
            return;
        }
        if let BrowserEvent::NewDownloadRequested = event {
            self.open_new_download_dialog_from_browser(window, cx);
            return;
        }
        if let BrowserEvent::DspChanged(dsp) = event {
            let graph = cx.global::<AppGraph>();
            let (settings, log) = (graph.settings.clone(), graph.log.fork("dsp"));
            graph.tokio.spawn_blocking(move || crate::downloads::save_browser_dsp(settings.as_ref(), dsp, &log));
            return;
        }
        if let BrowserEvent::RecordingFinished(ref outcome) = event {
            let vi = ym_i18n::current_locale().starts_with("vi");
            let msg = match outcome {
                Ok(path) => {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("video.webm");
                    if vi {
                        format!("FetchV: Đã lưu video {name}")
                    } else {
                        format!("FetchV: Saved recording {name}")
                    }
                }
                Err(err) => {
                    if vi {
                        format!("FetchV: Ghi hình thất bại ({err})")
                    } else {
                        format!("FetchV: Recording failed ({err})")
                    }
                }
            };
            window.push_notification(msg, cx);
        }
        if let BrowserEvent::NewWindow(ref popup_url) = event
            && !popup_url.trim().is_empty()
        {
            let id = self.next_browser_tab_id;
            self.next_browser_tab_id += 1;
            self.browser_tabs.push(BrowserTab {
                id,
                url: popup_url.clone(),
                title: String::new(),
                loading: true,
            });
            self.active_browser_tab = Some(id);
            self.browser_open = true;
        }
        let nav_url = self.browser.handle_event(event);
        if let Some(active_id) = self.active_browser_tab
            && let Some(tab) = self.browser_tabs.iter_mut().find(|t| t.id == active_id)
        {
            if !self.browser.url().is_empty() {
                tab.url = self.browser.url().to_owned();
            }
            if !self.browser.title().trim().is_empty() {
                tab.title = self.browser.title().to_owned();
            }
            tab.loading = self.browser.is_loading();
        }
        if let Some(url) = nav_url
            && self.browser_open
            && !self.omnibox_open
            && !self.omnibox.focus_handle(cx).is_focused(window)
        {
            self.omnibox.update(cx, |state, cx| state.set_value(url, window, cx));
        }
        cx.notify();
    }

    fn sync_cookies_from_browser(&mut self, captured: Vec<ym_signin::SessionCookie>, cx: &mut Context<Self>) {
        if self.guest || self.browser_cookie_sync_in_flight {
            return;
        }
        let cookies = with_mirrored_gaia_cookies(captured);
        if !ym_signin::looks_signed_in(&cookies) {
            return;
        }
        let sig = browser_cookie_signature(&cookies);
        if self.browser_cookie_sig == Some(sig) {
            return;
        }
        self.browser_cookie_sync_in_flight = true;
        let signed_in = AccountController::global(cx).read(cx).signed_in;
        let graph = cx.global::<AppGraph>();
        let (jar, engines, log) = (graph.cookies.clone(), graph.engines.clone(), graph.log.fork("browser-cookies"));
        let task = on_core(cx, async move {
            let existing = tokio::task::spawn_blocking({
                let jar = jar.clone();
                move || jar.export_all().unwrap_or_default()
            })
            .await
            .unwrap_or_default();

            if signed_in && same_auth_identity(&existing, &cookies) {
                let mut to_save = Vec::new();
                for cookie in &cookies {
                    let domain = ym_signin::import_domain(cookie);
                    let already_matches = existing.iter().any(|old| {
                        old.name == cookie.name
                            && old.value == cookie.value
                            && old.domain.trim_start_matches('.').eq_ignore_ascii_case(domain)
                    });
                    if !already_matches {
                        to_save.push(cookie.clone());
                    }
                }
                if !to_save.is_empty() {
                    let jar_write = jar.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        for cookie in &to_save {
                            if let Ok(url) = url::Url::parse(&format!("https://{}/", ym_signin::import_domain(cookie))) {
                                let _ = jar_write.save_from_response(&url, &[ym_signin::to_set_cookie(cookie)]);
                            }
                        }
                    })
                    .await;
                }
                let updated = tokio::task::spawn_blocking(move || jar.export_all().unwrap_or_default())
                    .await
                    .unwrap_or_default();
                return (false, Some(sig), updated);
            }

            let ok = crate::signin::sign_in_with_cookies(cookies, jar.clone(), engines, &log).await.is_ok();
            let updated = tokio::task::spawn_blocking(move || jar.export_all().unwrap_or_default())
                .await
                .unwrap_or_default();
            (ok, ok.then_some(sig), updated)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |shell, cx| {
                shell.browser_cookie_sync_in_flight = false;
                if let Some((trigger_login, saved_sig, updated_cookies)) = result {
                    if let Some(s) = saved_sig {
                        shell.browser_cookie_sig = Some(s);
                    }
                    if !updated_cookies.is_empty() {
                        shell.browser.set_seed_cookies(updated_cookies);
                    }
                    if trigger_login {
                        AccountController::global(cx).update(cx, |controller, cx| controller.on_login_complete(cx));
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn apply_imported_browser_cookies(
        &mut self,
        stored_cookies: Vec<ym_engine::StoredCookie>,
        sig: u64,
        refresh_account: bool,
        cx: &mut Context<Self>,
    ) {
        self.browser_cookie_sig = Some(sig);
        self.browser.import_cookies(stored_cookies);
        if refresh_account {
            AccountController::global(cx).update(cx, |controller, cx| controller.on_login_complete(cx));
        }
        if self.browser_open {
            self.browser.reload();
        }
        cx.notify();
    }

    fn open_cookie_import_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current_url = self.browser.url().to_owned();
        crate::browser_cookie_dialog::BrowserCookieImportDialog::open(current_url, window, cx);
    }

    pub(super) fn close_browser(&mut self, cx: &mut Context<Self>) {
        if !self.browser_open {
            return;
        }
        self.browser_open = false;
        self.browser_fullscreen = false;
        self.browser_bounds.set(Bounds::default());
        self.browser.hide();
        cx.notify();
    }

    fn fetchv_blob_hook(&self, cx: &Context<Self>) -> crate::browser_download_dialog::FetchvBlobHook {
        let shell = cx.entity().downgrade();
        crate::browser_download_dialog::FetchvBlobHook {
            can_record: self.browser.can_record_blob(),
            is_recording: self.browser.is_recording(),
            on_toggle: std::sync::Arc::new(move |window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.toggle_fetchv_recording(window, cx));
            }),
        }
    }

    fn toggle_fetchv_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vi = ym_i18n::current_locale().starts_with("vi");
        if self.browser.is_recording() {
            self.browser.stop_recording();
            window.push_notification(
                if vi {
                    "FetchV: Đang hoàn tất và lưu video..."
                } else {
                    "FetchV: Finishing and saving recording..."
                },
                cx,
            );
            cx.notify();
            return;
        }
        let stem = clean_browser_media_title(self.browser.title(), "fetchv-video");
        let folder = crate::downloads::usable_download_folder(window, cx);
        let shell = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| {
                let Some(folder) = folder.await else {
                    return;
                };
                let _ = cx.update(|window, cx| {
                    let _ = shell.update(cx, |shell, cx| {
                        shell.browser.start_recording(folder, stem);
                        window.push_notification(
                            if vi {
                                "FetchV: Đang ghi video đang phát — nhấn lại REC để lưu"
                            } else {
                                "FetchV: Recording playing video — click REC again to save"
                            },
                            cx,
                        );
                        cx.notify();
                    });
                });
            })
            .detach();
    }

    fn open_new_download_dialog_from_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.browser.probe_media();
        let current_url = unwrap_google_redirect(self.browser.url());
        let browser_title = self.browser.title().to_owned();
        let non_yt_streams: Vec<crate::downloads::BrowserMediaRequest> = self
            .browser
            .detected_streams()
            .iter()
            .filter(|media| !media.is_youtube())
            .map(|media| {
                let title = clean_browser_media_title(
                    if media.title.trim().is_empty() { &browser_title } else { &media.title },
                    "video",
                );
                let referer = (!current_url.is_empty()).then(|| current_url.clone());
                let cookies = (!media.cookies.trim().is_empty()).then(|| media.cookies.clone());
                crate::downloads::BrowserMediaRequest {
                    url: media.url.clone(),
                    audio_url: None,
                    title,
                    kind: media.kind,
                    referer,
                    cookies,
                }
            })
            .collect();
        let referer = (!current_url.is_empty()).then_some(current_url);
        let default_title = non_yt_streams
            .first()
            .map(|s| s.title.clone())
            .unwrap_or_else(|| clean_browser_media_title(&browser_title, "video"));
        let blob_hook = Some(self.fetchv_blob_hook(cx));
        crate::browser_download_dialog::BrowserStreamPicker::open_with_fetchv(
            non_yt_streams,
            default_title,
            referer,
            blob_hook,
            window,
            cx,
        );
    }

    fn download_from_browser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let vi = ym_i18n::current_locale().starts_with("vi");
        let current_url = unwrap_google_redirect(self.browser.url());
        let browser_title = self.browser.title().to_owned();
        let detected = self.browser.detected_media().cloned();

        let url_video_id = extract_youtube_video_id(&current_url);
        let detected_video_id = detected.as_ref().and_then(|media| extract_youtube_video_id(&media.url));

        if let Some(video_id) = url_video_id.clone().or(detected_video_id.clone()) {
            let title_candidate = detected
                .as_ref()
                .filter(|_| url_video_id.is_none() || detected_video_id.as_deref() == Some(video_id.as_str()))
                .map(|media| media.title.as_str())
                .filter(|title| !title.trim().is_empty())
                .unwrap_or(&browser_title);
            let title = clean_browser_media_title(title_candidate, &video_id);
            self.pending_download = Some(DownloadTarget {
                video_id: video_id.clone(),
                title,
                thumbnail_url: Some(format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg")),
            });
            cx.notify();
            return;
        }

        let non_yt_streams: Vec<crate::downloads::BrowserMediaRequest> = self
            .browser
            .detected_streams()
            .iter()
            .filter(|media| !media.is_youtube())
            .map(|media| {
                let title = clean_browser_media_title(
                    if media.title.trim().is_empty() { &browser_title } else { &media.title },
                    "video",
                );
                let referer = (!current_url.is_empty()).then(|| current_url.clone());
                let cookies = (!media.cookies.trim().is_empty()).then(|| media.cookies.clone());
                crate::downloads::BrowserMediaRequest {
                    url: media.url.clone(),
                    audio_url: None,
                    title,
                    kind: media.kind,
                    referer,
                    cookies,
                }
            })
            .collect();
        if !non_yt_streams.is_empty() {
            let referer = (!current_url.is_empty()).then_some(current_url);
            let default_title = non_yt_streams
                .first()
                .map(|s| s.title.clone())
                .unwrap_or_else(|| clean_browser_media_title(&browser_title, "video"));
            let blob_hook = Some(self.fetchv_blob_hook(cx));
            crate::browser_download_dialog::BrowserStreamPicker::open_with_fetchv(
                non_yt_streams,
                default_title,
                referer,
                blob_hook,
                window,
                cx,
            );
            return;
        }

        if is_youtube_url(&current_url) {
            let graph = cx.global::<AppGraph>();
            let (engine, log) = (graph.engine(), graph.log.fork("BrowserDownload"));
            let resolve_log = log.clone();
            let target_url = current_url.clone();
            let resolve = on_core(cx, async move { engine.resolve_link(&target_url, &resolve_log).await });
            cx.spawn_in(window, async move |this, cx| {
                let Some(result) = resolve.await else { return };
                let resolved = match result {
                    Ok(Some(target)) => target,
                    Ok(None) => {
                        let _ = cx.update(|window, cx| {
                            let msg = if vi {
                                "Hãy mở hoặc phát một video/bài hát để tải về"
                            } else {
                                "Open or play a video or track to download"
                            };
                            window.push_notification(msg, cx);
                        });
                        return;
                    }
                    Err(error) => {
                        log.warn("resolve link for browser download failed", Some(&error));
                        let _ = cx.update(|window, cx| window.push_notification(crate::feed::error_text(&error), cx));
                        return;
                    }
                };
                match resolved {
                    ym_engine::yt::YtLinkTarget::Video { item, .. } => {
                        let _ = this.update(cx, |shell, cx| {
                            shell.pending_download = Some(DownloadTarget::from_feed(&item));
                            cx.notify();
                        });
                    }
                    ym_engine::yt::YtLinkTarget::Playlist(app_url) => {
                        let Some(source) = FeedSource::from_link(&app_url) else {
                            let _ = cx.update(|window, cx| window.push_notification(t(Str::LinkUnsupported), cx));
                            return;
                        };
                        let Ok(load) = cx.update(|_, cx| {
                            let graph = cx.global::<AppGraph>();
                            let (engine, history, log) =
                                (graph.engine(), graph.history.clone(), graph.log.fork("BrowserPlaylist"));
                            let load_source = source.clone();
                            on_core(cx, async move { load_source.load(engine, history, None, log).await })
                        }) else {
                            return;
                        };
                        match load.await {
                            Some(Ok(page)) => {
                                let _ = this.update(cx, |shell, cx| {
                                    let title = page
                                        .page_header
                                        .as_ref()
                                        .and_then(|header| header.title.clone())
                                        .filter(|heading| !heading.trim().is_empty())
                                        .unwrap_or_else(|| clean_browser_media_title(&browser_title, ""));
                                    let view = cx.new(|cx| PlaylistDownload::new(source, title, &page, cx));
                                    shell.close_browser(cx);
                                    shell.open_playlist_download(view, cx);
                                });
                            }
                            Some(Err(error)) => {
                                let _ = cx.update(|window, cx| {
                                    window.push_notification(crate::feed::error_text(&error), cx);
                                });
                            }
                            None => {}
                        }
                    }
                    _ => {
                        let _ = cx.update(|window, cx| {
                            let msg = if vi {
                                "Hãy mở hoặc phát một video/bài hát để tải về"
                            } else {
                                "Open or play a video or track to download"
                            };
                            window.push_notification(msg, cx);
                        });
                    }
                }
            })
            .detach();
            return;
        }

        self.browser.probe_media();
        let referer = (!current_url.is_empty()).then_some(current_url);
        let default_title = clean_browser_media_title(&browser_title, "video");
        let blob_hook = Some(self.fetchv_blob_hook(cx));
        crate::browser_download_dialog::BrowserStreamPicker::open_with_fetchv(
            Vec::new(),
            default_title,
            referer,
            blob_hook,
            window,
            cx,
        );
    }

    fn omnibox_submit(&mut self, raw: String, engine: OmniboxEngine, window: &mut Window, cx: &mut Context<Self>) {
        let query = raw.trim().replace('\n', " ");
        self.omnibox_open = false;
        self.focus.focus(window, cx);
        if query.is_empty() {
            if engine == OmniboxEngine::Google {
                self.open_in_browser(GOOGLE_HOME_URL.to_owned(), window, cx);
                return;
            }
            if engine == OmniboxEngine::Bing {
                self.open_in_browser(BING_HOME_URL.to_owned(), window, cx);
                return;
            }
            if engine == OmniboxEngine::Gemini {
                self.open_in_browser(GEMINI_HOME_URL.to_owned(), window, cx);
                return;
            }
            cx.notify();
            return;
        }
        let mut history = vec![query.clone()];
        history.extend(self.omnibox_history.iter().filter(|entry| **entry != query).cloned());
        self.save_omnibox_history(history, cx);
        self.omnibox.update(cx, |state, cx| state.set_value(query.clone(), window, cx));
        if let Some(url) = parse_web_url(&query) {
            if !matches!(engine, OmniboxEngine::Google | OmniboxEngine::Bing | OmniboxEngine::Gemini)
                && is_youtube_url(&url)
            {
                self.open_link(url, window, cx);
            } else {
                self.open_in_browser(url, window, cx);
            }
            return;
        }
        match engine {
            OmniboxEngine::Google => {
                let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
                self.open_in_browser(format!("https://www.google.com/search?q={encoded}"), window, cx);
                return;
            }
            OmniboxEngine::Bing => {
                let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
                self.open_in_browser(format!("https://www.bing.com/search?q={encoded}"), window, cx);
                return;
            }
            OmniboxEngine::Gemini => {
                self.ask_gemini(query, window, cx);
                return;
            }
            OmniboxEngine::YouTube => self.search_online(query, window, cx),
            OmniboxEngine::Music => self.search_music(query, window, cx),
        }
        cx.notify();
    }

    fn go_home(&mut self, cx: &mut Context<Self>) {
        self.omnibox_open = false;
        self.close_browser(cx);
        self.stacks.entry(Section::Discover).or_default().pushed.clear();
        self.select_section(Section::Discover, cx);
    }

    fn dev_search(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.section_search(window, cx);
        if let Some(view) = self.top_search() {
            self.run_search(&view, query, window, cx);
        }
    }

    fn open_library_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.raise_layer(|layer| matches!(layer, Layer::LibrarySearch(_)), cx) {
            return;
        }
        let store = cx.global::<AppGraph>().media.clone();
        let view = cx.new(|cx| LibrarySearchView::new(store, window, cx));
        let events = cx.subscribe_in(&view, window, |shell, _, event: &LibrarySearchEvent, window, cx| match event {
            LibrarySearchEvent::Back => shell.back(cx),
            LibrarySearchEvent::SearchOnline(query) => shell.search_online(query.clone(), window, cx),
            LibrarySearchEvent::GoTo(kind, name) => {
                shell.back(cx);
                let (kind, name) = (*kind, name.clone());
                shell.library_view(cx).update(cx, |library, cx| library.reveal_group(kind, name, cx));
            }
            LibrarySearchEvent::ShowInFolder(bucket_id) => {
                shell.back(cx);
                let bucket_id = *bucket_id;
                shell.library_view(cx).update(cx, |library, cx| library.reveal_folder(bucket_id, cx));
            }
        });
        let play = cx.subscribe(&view, |shell, _, event: &PlayLocal, cx| {
            let (items, index, shuffle) = (event.items.clone(), event.index, event.shuffle);
            shell.playback.update(cx, |playback, cx| playback.play_queue(items, index, shuffle, cx));
        });
        let queue = cx.subscribe(&view, |shell, _, event: &QueueLocal, cx| {
            let (items, next) = (event.items.clone(), event.next);
            shell.playback.update(cx, |playback, cx| {
                if next { playback.queue_next(items, cx) } else { playback.queue_last(items, cx) }
            });
        });
        self._subscriptions.extend([events, play, queue]);
        self.push_layer(Layer::LibrarySearch(view), cx);
    }

    fn dev_search_filter(&mut self, spec: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (option, query) = spec.split_once(':').unwrap_or(("0", spec));
        let option = option.parse::<usize>().unwrap_or(0);
        self.dev_search(query.to_owned(), window, cx);
        let Some(view) = self.top_search().and_then(|search| search.read(cx).results().cloned()) else {
            return;
        };
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |_, cx| {
            let wait_for_groups = async |cx: &mut AsyncWindowContext| {
                for _ in 0..60 {
                    executor.timer(Duration::from_millis(500)).await;
                    if view.read_with(cx, |view, _| !view.filter_groups().is_empty()) {
                        return;
                    }
                }
            };
            wait_for_groups(cx).await;
            if option > 0 {
                let params = view.read_with(cx, |view, _| {
                    view.filter_groups().iter().flat_map(|group| &group.options).nth(option - 1)?.params.clone()
                });
                if let Some(params) = params {
                    view.update(cx, |view, cx| view.apply_filter(params, cx));
                    executor.timer(Duration::from_millis(500)).await;
                    wait_for_groups(cx).await;
                }
            }
            cx.update(|window, cx| open_search_filter(&view, window, cx)).ok();
        })
        .detach();
    }

    fn select_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.browser_open = false;
        self.browser_fullscreen = false;
        self.browser_bounds.set(Bounds::default());
        self.browser.hide();
        self.now_playing_open = false;
        self.drawer_open = false;
        let previous = self.section;
        self.section = section;
        if section == Section::PlayAgain
            && let Some(view) = &self.play_again
        {
            view.update(cx, |view, cx| view.refresh(cx));
        }
        if RESUMABLE_SECTIONS.contains(&section) {
            persist_setting(cx, LAST_SECTION_KEY, section.key().to_owned());
        }
        if previous != section {
            self.rebuild_local_discover(cx);
        }
        if previous == Section::Downloads
            && section != Section::Downloads
            && let Some(view) = &self.downloads
        {
            view.update(cx, |view, cx| view.abandon_selection(cx));
        }
        if previous == Section::Library
            && section != Section::Library
            && let Some(view) = &self.library
        {
            view.update(cx, |view, cx| view.abandon_selection(cx));
        }
        cx.notify();
    }

    /// The section's root surface (below its top bar).
    fn root_content(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match self.section {
            Section::Discover if self.discover_tab == DiscoverTab::Account => page(self.account_view(cx), window),
            Section::Discover => page(self.root(self.discover_tab.source(), cx), window),
            Section::YtMusic if self.music_tab == MusicTab::Library => page(self.music_library_view(cx), window),
            Section::YtMusic => page(self.root(self.music_tab.source(), cx), window),
            Section::Library => page(self.library_view(cx), window),
            Section::PlayAgain => page(self.play_again_view(cx), window),
            Section::Downloads => page(self.downloads_view(cx), window),
            Section::Feedback => {
                page(self.feedback.get_or_insert_with(|| cx.new(|_| FeedbackView::new())).clone(), window)
            }
            Section::Settings => page(self.settings_view(cx), window),
            Section::Donate
            | Section::YouTube
            | Section::Gmail
            | Section::Bing
            | Section::Gemini
            | Section::AiStudio
            | Section::GitHub
            | Section::Grok
            | Section::GitHubCopilot
            | Section::Copilot
            | Section::Pinterest
            | Section::YtMusicWeb => div().into_any_element(),
        }
    }

    /// The top layer with its own bar, or the section's bar over its root.
    fn render_main(
        &mut self,
        rail_mode: bool,
        wide: bool,
        overlay_open: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.browser_open {
            let browser_pane = self.render_browser_pane(overlay_open, cx);
            if self.browser_fullscreen {
                return div().size_full().child(browser_pane).into_any_element();
            }
            let tab_strip = self.render_browser_tab_strip(rail_mode, cx);
            let browser_bar = self.render_browser_bar(wide, window, cx);
            let bookmarks_bar = self.render_bookmarks_bar(cx);
            return v_flex()
                .size_full()
                .child(tab_strip)
                .child(browser_bar)
                .child(bookmarks_bar)
                .child(div().flex_1().min_h_0().child(browser_pane))
                .into_any_element();
        }
        let top = self.stacks.get(&self.section).and_then(|stack| stack.pushed.last());
        let show_browser_bar = match top {
            Some(Layer::SignIn(_)) | Some(Layer::LibrarySearch(_)) => false,
            Some(Layer::Search(search)) => !search.read(cx).editing(),
            _ => true,
        };
        let top_chrome = show_browser_bar.then(|| {
            v_flex()
                .w_full()
                .child(self.render_browser_tab_strip(rail_mode, cx))
                .child(self.render_browser_bar(wide, window, cx))
                .child(self.render_bookmarks_bar(cx))
        });
        let body = match top {
            Some(Layer::Search(search)) => {
                let search = search.clone();
                let state = search.read(cx);
                let shown =
                    (!state.editing()).then(|| state.submitted().map(str::to_owned).zip(state.results().cloned()));
                let Some((query, view)) = shown.flatten() else { return page(search, window) };
                let filter = (!view.read(cx).filter_groups().is_empty()).then(|| view.clone());
                v_flex()
                    .size_full()
                    .child(self.detail_bar(query.into(), Some(LayerSearch::Edit(search)), filter, cx))
                    .child(div().flex_1().min_h_0().relative().child(page(view, window)).children(bar_shadow(cx)))
                    .into_any_element()
            }
            Some(Layer::LibrarySearch(view)) => return page(view.clone(), window),
            Some(Layer::SignIn(view)) => return page(view.clone(), window),
            Some(Layer::PlaylistDownload(view)) => {
                let view = view.clone();
                v_flex()
                    .size_full()
                    .child(self.detail_bar(t(Str::PlaylistDownloadTitle).into(), None, None, cx))
                    .child(div().flex_1().min_h_0().relative().child(page(view, window)).children(bar_shadow(cx)))
                    .into_any_element()
            }
            Some(Layer::Feed { view, title }) => {
                let view = view.clone();
                // A channel's name arrives with its page header.
                let title = if view.read(cx).is_playlist_page() {
                    t(Str::DetailPlaylist).into()
                } else if title.is_empty() {
                    view.read(cx).title().unwrap_or_default()
                } else {
                    title.clone()
                };
                let mode = if view.read(cx).is_music_page() { SearchMode::Music } else { SearchMode::YouTube };
                v_flex()
                    .size_full()
                    .child(self.detail_bar(title, Some(LayerSearch::Open(mode)), None, cx))
                    .child(div().flex_1().min_h_0().relative().child(page(view, window)).children(bar_shadow(cx)))
                    .into_any_element()
            }
            None => {
                let content = self.root_content(window, cx);
                // Selecting downloads, their selection bar stands in for this bar and casts the shadow.
                let downloads_selecting = self.section == Section::Downloads
                    && self.downloads.as_ref().is_some_and(|view| view.read(cx).selecting());
                let tab_row = match self.section {
                    Section::Discover if !wide => Some(self.discover_tabs(false, cx)),
                    Section::YtMusic => Some(self.music_tabs(cx)),
                    _ => None,
                };
                // Library's own tab row, under this bar, casts the shadow.
                let shadow = (self.section != Section::Library && !downloads_selecting).then(|| bar_shadow(cx)).flatten();
                v_flex()
                    .size_full()
                    .when(!downloads_selecting, |main| main.child(self.root_bar(rail_mode, wide, cx)))
                    .children(tab_row)
                    .child(div().flex_1().min_h_0().relative().child(content).children(shadow))
                    .into_any_element()
            }
        };
        v_flex()
            .size_full()
            .children(top_chrome)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    fn render_browser_pane(&self, overlay_open: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let vi = ym_i18n::current_locale().starts_with("vi");
        let current_url = self.browser.url().to_owned();

        let stored_bounds = self.browser_bounds.clone();
        let tracker = canvas(
            move |bounds, window, _| {
                if stored_bounds.get() != bounds {
                    stored_bounds.set(bounds);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();

        let viewport_content = if let BrowserStatus::Failed(err) = self.browser.status() {
            let retry_url = current_url.clone();
            let fallback_url = current_url.clone();
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_3()
                .p_6()
                .child(Icon::new(MaterialIcon::PublicOutlined).size(px(36.)).text_color(theme.muted_foreground))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .child(if vi { "Không thể mở trình duyệt trong ứng dụng" } else { "Could not open in-app browser" }),
                )
                .child(div().max_w(px(460.)).text_xs().text_color(theme.muted_foreground).child(err.clone()))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("wv-retry")
                                .primary()
                                .small()
                                .label(if vi { "Thử lại" } else { "Retry" })
                                .on_click(cx.listener(move |shell, _, window, cx| {
                                    shell.open_in_browser(retry_url.clone(), window, cx);
                                })),
                        )
                        .child(
                            Button::new("wv-open-sys")
                                .outline()
                                .small()
                                .label(if vi { "Mở bằng trình duyệt hệ thống" } else { "Open external browser" })
                                .on_click(move |_, _, cx| cx.open_url(&fallback_url)),
                        ),
                )
                .into_any_element()
        } else if overlay_open {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .p_6()
                .child(Icon::new(MaterialIcon::PublicOutlined).size(px(28.)).text_color(theme.muted_foreground))
                .child(
                    div().text_xs().text_color(theme.muted_foreground).child(if vi {
                        "Trình duyệt tạm ẩn khi mở menu hoặc hộp thoại"
                    } else {
                        "Browser hidden while overlay is open"
                    }),
                )
                .into_any_element()
        } else if matches!(self.browser.status(), BrowserStatus::Idle | BrowserStatus::Starting) {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .child(Spinner::new())
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(if vi { "Đang khởi động trình duyệt..." } else { "Starting browser..." }),
                )
                .into_any_element()
        } else {
            div().size_full().into_any_element()
        };

        div()
            .size_full()
            .relative()
            .bg(theme.background)
            .child(tracker)
            .child(viewport_content)
            .into_any_element()
    }

    fn render_browser_tab_strip(&self, rail_mode: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let vi = ym_i18n::current_locale().starts_with("vi");

        let sidebar_btn = sized_action_icon(
            "wv-toggle-sidebar",
            MaterialIcon::Menu,
            if vi { "Hiện / ẩn thanh bên YouTube" } else { "Toggle sidebar" },
            17.,
            28.,
        )
        .on_click(cx.listener(move |shell, _, window, cx| {
            if !rail_mode {
                shell.drawer_open = !shell.drawer_open;
            } else if shell.browser_open {
                shell.browser_sidebar_shown = !shell.browser_sidebar_shown;
            } else {
                let rail_starts_open = f32::from(window.viewport_size().width) >= 1200.;
                let expanded = shell.rail_toggled.unwrap_or(rail_starts_open);
                shell.toggle_rail(expanded, cx);
                return;
            }
            cx.notify();
        }));

        let chrome_px = (15. * self.scale_factor).round() as u32;
        let chrome_logo_img = crate::assets::chrome_logo(chrome_px, cx);
        let chrome_tip: SharedString = if vi {
            "Trình duyệt Chrome — Mở tab mới (Ctrl+T)"
        } else {
            "Chrome Browser — New tab (Ctrl+T)"
        }
        .into();
        let chrome_badge_btn = Button::new("browser-chrome-badge")
            .outline()
            .h(px(26.))
            .px(px(8.))
            .rounded(ButtonRounded::Size(px(999.)))
            .tooltip(chrome_tip.clone())
            .accessibility_label(chrome_tip)
            .on_click(cx.listener(|shell, _, window, cx| {
                shell.open_new_browser_tab(window, cx);
            }))
            .child(
                h_flex()
                    .gap(px(5.))
                    .items_center()
                    .children(chrome_logo_img.map(|img| img.size(px(15.)).flex_shrink_0()))
                    .child(div().text_xs().font_semibold().text_color(theme.foreground).child("Chrome")),
            );

        let yt_tab_active = !self.browser_open;
        let yt_app_tab = h_flex()
            .id("browser-tab-yt-app")
            .h(px(32.))
            .px(px(10.))
            .gap(px(6.))
            .rounded_t(px(10.))
            .flex_shrink_0()
            .items_center()
            .cursor_pointer()
            .when(yt_tab_active, |tab| {
                tab.bg(theme.background)
                    .border_t_1()
                    .border_l_1()
                    .border_r_1()
                    .border_color(theme.border.opacity(0.75))
            })
            .when(!yt_tab_active, |tab| {
                tab.bg(theme.secondary.opacity(0.35))
                    .hover(|s| s.bg(theme.secondary.opacity(0.75)))
            })
            .on_click(cx.listener(|shell, _, _, cx| {
                shell.close_browser(cx);
            }))
            .child(youtube_play_badge(18., 12.))
            .child(
                div()
                    .text_xs()
                    .map(|d| if yt_tab_active { d.font_semibold().text_color(theme.foreground) } else { d.font_medium().text_color(theme.muted_foreground) })
                    .child("YouTube"),
            );

        let mut tabs_row = h_flex()
            .id("browser-tabs-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(4.))
            .items_end()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .child(yt_app_tab);

        for tab in &self.browser_tabs {
            let tab_id = tab.id;
            let is_active = self.browser_open && self.active_browser_tab == Some(tab_id);
            let title = tab_display_title(tab);
            let favicon = if tab.loading {
                Spinner::new().small().into_any_element()
            } else {
                site_icon_for_url(&tab.url, &theme)
            };

            let tab_el = h_flex()
                .id(("browser-tab", tab_id as usize))
                .h(px(32.))
                .min_w(px(116.))
                .max_w(px(210.))
                .pl(px(10.))
                .pr(px(6.))
                .gap(px(6.))
                .rounded_t(px(10.))
                .flex_shrink_0()
                .items_center()
                .cursor_pointer()
                .when(is_active, |el| {
                    el.bg(theme.background)
                        .border_t_1()
                        .border_l_1()
                        .border_r_1()
                        .border_color(theme.border.opacity(0.75))
                })
                .when(!is_active, |el| {
                    el.bg(theme.secondary.opacity(0.35))
                        .hover(|s| s.bg(theme.secondary.opacity(0.75)))
                })
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.switch_browser_tab(tab_id, window, cx);
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |shell, _, window, cx| {
                        cx.stop_propagation();
                        shell.close_browser_tab(tab_id, window, cx);
                    }),
                )
                .child(favicon)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .map(|d| {
                            if is_active {
                                d.font_semibold().text_color(theme.foreground)
                            } else {
                                d.font_medium().text_color(theme.muted_foreground)
                            }
                        })
                        .child(title),
                )
                .child(
                    Button::new(("browser-tab-close", tab_id as usize))
                        .ghost()
                        .size(px(18.))
                        .p_0()
                        .rounded(ButtonRounded::Size(px(999.)))
                        .tooltip(if vi { "Đóng tab (Ctrl+W)" } else { "Close tab (Ctrl+W)" })
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            cx.stop_propagation();
                            shell.close_browser_tab(tab_id, window, cx);
                        }))
                        .child(Icon::new(MaterialIcon::Close).size(px(12.)).text_color(theme.muted_foreground)),
                );
            tabs_row = tabs_row.child(tab_el);
        }

        let new_tab_btn = sized_action_icon(
            "browser-new-tab",
            MaterialIcon::Add,
            if vi { "Tab mới (Ctrl+T)" } else { "New tab (Ctrl+T)" },
            18.,
            28.,
        )
        .on_click(cx.listener(|shell, _, window, cx| {
            shell.open_new_browser_tab(window, cx);
        }));

        tabs_row = tabs_row.child(div().pb(px(2.)).child(new_tab_btn));

        h_flex()
            .id("browser-tab-strip")
            .w_full()
            .h(px(38.))
            .px_2()
            .pt(px(4.))
            .gap(px(6.))
            .items_center()
            .bg(chrome_tone(cx))
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .child(sidebar_btn)
            .child(chrome_badge_btn)
            .child(tabs_row)
            .when(self.browser_open, |strip| {
                strip.child(
                    sized_action_icon(
                        "wv-fullscreen",
                        MaterialIcon::Fullscreen,
                        if vi { "Toàn màn hình trình duyệt (F11 / Esc)" } else { "Browser fullscreen" },
                        17.,
                        28.,
                    )
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.browser_fullscreen = true;
                        cx.notify();
                    })),
                )
            })
            .when(!self.browser_tabs.is_empty(), |strip| {
                strip.child(
                    sized_action_icon(
                        "wv-close-all",
                        MaterialIcon::Close,
                        if vi { "Đóng tất cả tab web" } else { "Close all web tabs" },
                        16.,
                        28.,
                    )
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.close_all_browser_tabs(cx);
                    })),
                )
            })
            .into_any_element()
    }

    /// Chrome-style unified navigation, omnibox, and browser action toolbar.
    fn render_browser_bar(&self, wide: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let vi = ym_i18n::current_locale().starts_with("vi");
        let focused = self.omnibox.focus_handle(cx).is_focused(window);
        let typed = self.omnibox.read(cx).value().trim().to_owned();
        let can_back = if self.browser_open {
            self.browser.can_go_back()
        } else {
            self.stacks.get(&self.section).is_some_and(|stack| !stack.pushed.is_empty())
                || self.section != Section::Discover
        };
        let can_forward = self.browser_open && self.browser.can_go_forward();
        let can_refresh = self.browser_open || self.visible_feed(cx).is_some();

        let nav_back = sized_action_icon("browser-back", auto_mirrored(MaterialIcon::ArrowBack), t(Str::CdBack), 18., 30.)
            .disabled(!can_back)
            .on_click(cx.listener(|shell, _, _, cx| shell.back(cx)));
        let forward_icon = Icon::new(MaterialIcon::ArrowBack)
            .transform(Transformation::scale(size(if ym_i18n::is_rtl() { 1. } else { -1. }, 1.)));
        let nav_forward = sized_action_icon(
            "browser-forward",
            forward_icon,
            if vi { "Trang sau" } else { "Forward" },
            18.,
            30.,
        )
        .disabled(!can_forward)
        .on_click(cx.listener(|shell, _, _, cx| {
            if shell.browser_open {
                shell.browser.go_forward();
                cx.notify();
            }
        }));
        let nav_refresh = sized_action_icon("browser-refresh", MaterialIcon::RefreshOutlined, t(Str::Reload), 18., 30.)
            .disabled(!can_refresh)
            .on_click(cx.listener(|shell, _, window, cx| {
                if shell.browser_open {
                    shell.browser.reload();
                    cx.notify();
                } else if let Some(feed) = shell.visible_feed(cx) {
                    feed.update(cx, |feed, cx| feed.refresh(window, cx));
                }
            }));
        let nav_home = sized_action_icon("browser-home", MaterialIcon::HomeOutlined, t(Str::SectionDiscover), 18., 30.)
            .on_click(cx.listener(|shell, _, _, cx| shell.go_home(cx)));

        let engine = self.omnibox_engine;
        let engine_tip: SharedString = if vi {
            format!("Công cụ tìm kiếm: {} (bấm để đổi)", engine.label())
        } else {
            format!("Search engine: {} (click to switch)", engine.label())
        }
        .into();
        let engine_btn = Button::new("omnibox-engine")
            .ghost()
            .h(px(24.))
            .px(px(6.))
            .rounded(ButtonRounded::Size(px(999.)))
            .tab_stop(true)
            .tooltip(engine_tip.clone())
            .accessibility_label(engine_tip)
            .on_click(cx.listener(|shell, _, window, cx| {
                let next = shell.omnibox_engine.next();
                shell.set_omnibox_engine(next, window, cx);
            }))
            .child(
                h_flex()
                    .gap(px(4.))
                    .items_center()
                    .child(omnibox_engine_badge(engine, &theme))
                    .when(wide && !self.browser_open, |row| {
                        row.child(match engine {
                            OmniboxEngine::Google => google_wordmark().into_any_element(),
                            OmniboxEngine::Bing => bing_wordmark().into_any_element(),
                            OmniboxEngine::Gemini => gemini_wordmark().into_any_element(),
                            OmniboxEngine::YouTube | OmniboxEngine::Music => div()
                                .text_xs()
                                .font_medium()
                                .text_color(theme.foreground)
                                .child(engine.label())
                                .into_any_element(),
                        })
                    })
                    .child(Icon::new(MaterialIcon::KeyboardArrowDown).size(px(14.)).text_color(theme.muted_foreground)),
            );

        let alt_engine = if matches!(engine, OmniboxEngine::Google | OmniboxEngine::Bing | OmniboxEngine::Gemini) {
            OmniboxEngine::YouTube
        } else {
            OmniboxEngine::Google
        };
        let alt_label: SharedString = if alt_engine == OmniboxEngine::Google {
            if vi { "Tìm trên Google (trình duyệt)" } else { "Search on Google (browser)" }
        } else if vi {
            "Tìm trên YouTube"
        } else {
            "Search on YouTube"
        }
        .into();
        let alt_btn = Button::new("omnibox-alt")
            .ghost()
            .size(px(24.))
            .p_0()
            .rounded(ButtonRounded::Size(px(999.)))
            .tooltip(alt_label.clone())
            .accessibility_label(alt_label)
            .on_click(cx.listener(move |shell, _, window, cx| {
                let value = shell.omnibox.read(cx).value().to_string();
                shell.omnibox_submit(value, alt_engine, window, cx);
            }))
            .child(if alt_engine == OmniboxEngine::Google {
                google_g_badge(17., &theme).into_any_element()
            } else {
                Icon::new(MaterialIcon::PlayCircleOutline).size(px(16.)).text_color(theme.primary).into_any_element()
            });

        let submit_icon = if parse_web_url(&typed).is_some() {
            MaterialIcon::OpenInNewOutlined
        } else {
            MaterialIcon::Search
        };
        let submit_btn = sized_action_icon("omnibox-submit", submit_icon, t(Str::CdSearch), 16., 24.)
            .on_click(cx.listener(|shell, _, window, cx| {
                let value = shell.omnibox.read(cx).value().to_string();
                let active = shell.omnibox_engine;
                shell.omnibox_submit(value, active, window, cx);
            }));

        let pill_bg = if focused { theme.background } else { theme.secondary.opacity(0.65) };
        let stored_bounds = self.omnibox_bounds.clone();
        let tracker = canvas(
            move |bounds, _, _| stored_bounds.set(bounds),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();

        let pill = h_flex()
            .id("browser-omnibox-pill")
            .relative()
            .flex_1()
            .min_w(px(180.))
            .max_w(px(920.))
            .h(px(34.))
            .px(px(6.))
            .gap(px(4.))
            .items_center()
            .rounded_full()
            .bg(pill_bg)
            .border_1()
            .border_color(if focused || self.omnibox_open { theme.ring } else { theme.border })
            .when(!(focused || self.omnibox_open), |pill| {
                pill.hover(|style| style.bg(theme.background).border_color(theme.muted_foreground.opacity(0.5)))
            })
            .when(focused || self.omnibox_open, |pill| {
                pill.shadow(vec![BoxShadow {
                    color: theme.ring.opacity(0.20),
                    offset: point(px(0.), px(2.)),
                    blur_radius: px(8.),
                    spread_radius: px(0.),
                    inset: false,
                }])
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, _, window, cx| {
                    shell.omnibox_open = true;
                    shell.omnibox.update(cx, |state, cx| state.focus(window, cx));
                    cx.notify();
                }),
            )
            .child(tracker)
            .child(self.chrome_focus.button(CHROME_OMNIBOX_ENGINE, engine_btn, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .capture_any_mouse_down(cx.listener(|shell, event: &MouseDownEvent, _, cx| {
                        if event.button == MouseButton::Left && !shell.omnibox_open {
                            shell.omnibox_open = true;
                            cx.notify();
                        }
                    }))
                    .child(
                        self.chrome_focus.field(
                            CHROME_OMNIBOX_INPUT,
                            &self.omnibox.focus_handle(cx),
                            Input::new(&self.omnibox)
                                .id("browser-omnibox-input")
                                .appearance(false)
                                .cleanable(true)
                                .small()
                                .text_size(px(13.))
                                .aria_label(engine.placeholder()),
                            cx,
                        ),
                    ),
            )
            .child(self.chrome_focus.button(CHROME_OMNIBOX_ALT, alt_btn, cx))
            .child(self.chrome_focus.button(CHROME_OMNIBOX_SUBMIT, submit_btn, cx));

        let dropdown = (self.omnibox_open && self.omnibox_bounds.get().size.width > px(0.))
            .then(|| self.render_omnibox_dropdown(&typed, cx));

        let current_url = self.browser.url().to_owned();
        let unwrapped_url = unwrap_google_redirect(&current_url);
        let is_gemini_page = unwrapped_url.to_ascii_lowercase().contains("gemini.google.com");
        let detected = self.browser.detected_media().cloned();
        let yt_action_url = if is_youtube_url(&unwrapped_url) {
            Some(unwrapped_url)
        } else {
            detected.as_ref().filter(|media| media.is_youtube()).map(|media| media.url.clone())
        };
        let is_yt = yt_action_url.is_some();
        let can_download = is_yt || detected.is_some();
        let yt_url = yt_action_url.unwrap_or_default();

        let right_tools = self.browser_open.then(|| {
            let stream_count = self
                .browser
                .detected_streams()
                .iter()
                .filter(|media| !media.is_youtube())
                .count();
            let dl_label = if !is_yt && stream_count > 0 {
                if vi { format!("Tải ({stream_count})") } else { format!("DL ({stream_count})") }
            } else if vi {
                "Tải video".to_owned()
            } else {
                "Download".to_owned()
            };
            let dl_tip: SharedString = if can_download {
                if vi {
                    "Chọn chất lượng và tải video/nhạc (M3U8 / HLS / MP4)"
                } else {
                    "Choose quality and download video or audio"
                }
            } else if vi {
                "Bắt luồng hoặc dán link M3U8 / HLS / MP4 để tải"
            } else {
                "Detect streams or paste M3U8 / HLS / MP4 URL"
            }
            .into();
            let dl_btn = {
                let btn = Button::new("wv-download")
                    .small()
                    .rounded(ButtonRounded::Size(px(999.)))
                    .tooltip(dl_tip.clone())
                    .accessibility_label(dl_tip)
                    .icon(Icon::new(MaterialIcon::Download))
                    .label(dl_label)
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.download_from_browser(window, cx);
                    }));
                if can_download { btn.primary() } else { btn.outline() }
            };

            let fetchv_recording = self.browser.is_recording();
            let fetchv_blob_ready = self.browser.can_record_blob();
            let fetchv_active = fetchv_recording || stream_count > 0 || fetchv_blob_ready;
            let fetchv_btn = if fetchv_recording {
                let secs = self.browser.recording_secs();
                let mb = self.browser.recording_bytes() as f64 / (1024.0 * 1024.0);
                let rec_label: SharedString = format!("REC · {:02}:{:02}", secs / 60, secs % 60).into();
                let rec_tip: SharedString = if vi {
                    format!("FetchV đang ghi video ({mb:.1} MB) — nhấn để dừng và lưu")
                } else {
                    format!("FetchV recording ({mb:.1} MB) — click to stop and save")
                }
                .into();
                Button::new("wv-fetchv")
                    .danger()
                    .small()
                    .rounded(ButtonRounded::Size(px(999.)))
                    .tooltip(rec_tip.clone())
                    .accessibility_label(rec_tip)
                    .icon(Icon::empty().path(crate::assets::FETCHV_ICON))
                    .label(rec_label)
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.toggle_fetchv_recording(window, cx);
                    }))
                    .into_any_element()
            } else {
                let fv_label: SharedString = if stream_count > 0 {
                    format!("FetchV · {stream_count}")
                } else {
                    "FetchV".to_owned()
                }
                .into();
                let fv_tip: SharedString = if stream_count > 0 {
                    if vi {
                        format!("FetchV phát hiện {stream_count} luồng HLS/DASH/MP4 — nhấn để tải hoặc ghi hình")
                    } else {
                        format!("FetchV captured {stream_count} streams — click to download or record")
                    }
                } else if fetchv_blob_ready {
                    if vi {
                        "FetchV: Trang đang phát video Blob/MSE — nhấn để ghi hình hoặc tải".to_owned()
                    } else {
                        "FetchV: Blob/MSE video detected — click to record or download".to_owned()
                    }
                } else if vi {
                    "FetchV: Bắt luồng M3U8 / HLS / MP4 & ghi video Blob".to_owned()
                } else {
                    "FetchV: Sniff M3U8 / HLS / MP4 streams & record Blob video".to_owned()
                }
                .into();
                let fv_icon = Icon::empty().path(crate::assets::FETCHV_ICON).size(px(14.));
                let fv_icon = if fetchv_active {
                    fv_icon.text_color(rgb(0x3B82F6))
                } else {
                    fv_icon.text_color(theme.muted_foreground)
                };
                Button::new("wv-fetchv")
                    .outline()
                    .small()
                    .rounded(ButtonRounded::Size(px(999.)))
                    .tooltip(fv_tip.clone())
                    .accessibility_label(fv_tip)
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.open_new_download_dialog_from_browser(window, cx);
                    }))
                    .child(
                        h_flex()
                            .gap(px(4.))
                            .items_center()
                            .child(fv_icon)
                            .child(
                                div()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(if fetchv_active {
                                        theme.foreground
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .child(fv_label),
                            ),
                    )
                    .into_any_element()
            };

            let adguard_active = self.browser.adblock_enabled();
            let blocked_total = self.browser.blocked_count();
            let adblock_label: SharedString = if !adguard_active {
                if vi { "AdGuard (Tắt)".to_owned() } else { "AdGuard (Off)".to_owned() }
            } else if blocked_total > 0 {
                format!("AdGuard · {blocked_total}")
            } else {
                "AdGuard".to_owned()
            }
            .into();
            let adblock_tip: SharedString = if !adguard_active {
                if vi {
                    "AdGuard đang tạm tắt — nhấn để bật lại chặn quảng cáo".to_owned()
                } else {
                    "AdGuard paused — click to enable ad blocking".to_owned()
                }
            } else if vi {
                format!("AdGuard đang bật & chặn quảng cáo (đã chặn {blocked_total} mục) — nhấn để tắt")
            } else {
                format!("AdGuard protection active ({blocked_total} blocked) — click to pause")
            }
            .into();
            let adguard_icon = Icon::empty().path(crate::assets::ADGUARD_ICON).size(px(14.));
            let adguard_icon = if adguard_active {
                adguard_icon.text_color(rgb(0x68BC71))
            } else {
                adguard_icon.text_color(theme.muted_foreground)
            };
            let adblock_btn = Button::new("wv-adblock")
                .outline()
                .small()
                .rounded(ButtonRounded::Size(px(999.)))
                .tooltip(adblock_tip.clone())
                .accessibility_label(adblock_tip)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    let next = !shell.browser.adblock_enabled();
                    shell.browser.set_adblock_enabled(next);
                    persist_setting(cx, ADBLOCK_ENABLED_KEY, next.to_string());
                    let msg = if next {
                        if vi {
                            "AdGuard: Đã bật chặn quảng cáo"
                        } else {
                            "AdGuard: Ad blocking enabled"
                        }
                    } else if vi {
                        "AdGuard: Đã tạm tắt chặn quảng cáo"
                    } else {
                        "AdGuard: Ad blocking paused"
                    };
                    window.push_notification(msg, cx);
                    cx.notify();
                }))
                .child(
                    h_flex()
                        .gap(px(4.))
                        .items_center()
                        .child(adguard_icon)
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(if adguard_active {
                                    theme.foreground
                                } else {
                                    theme.muted_foreground
                                })
                                .child(adblock_label),
                        ),
                );

            let dns_active = cx.global::<AppGraph>().http.cloudflare_dns_enabled();
            let dns_label: SharedString = if dns_active {
                "1.1.1.1".to_owned()
            } else if vi {
                "1.1.1.1 (Tắt)".to_owned()
            } else {
                "1.1.1.1 (Off)".to_owned()
            }
            .into();
            let dns_tip: SharedString = if dns_active {
                if vi {
                    "DNS 1.1.1.1 (Cloudflare DoH) đang bật — nhấn để tắt"
                } else {
                    "Cloudflare 1.1.1.1 DoH active — click to disable"
                }
            } else if vi {
                "DNS 1.1.1.1 đang tắt — nhấn để bật"
            } else {
                "Cloudflare 1.1.1.1 DoH disabled — click to enable"
            }
            .into();
            let dns_icon = Icon::empty().path(crate::assets::DNS_ICON).size(px(14.));
            let dns_icon = if dns_active {
                dns_icon.text_color(rgb(0xF38020))
            } else {
                dns_icon.text_color(theme.muted_foreground)
            };
            let dns_btn = Button::new("wv-cloudflare-dns")
                .outline()
                .small()
                .rounded(ButtonRounded::Size(px(999.)))
                .tooltip(dns_tip.clone())
                .accessibility_label(dns_tip)
                .on_click(cx.listener(move |_, _, window, cx| {
                    let next = !cx.global::<AppGraph>().http.cloudflare_dns_enabled();
                    cx.global::<AppGraph>().http.set_cloudflare_dns_enabled(next);
                    let webview_dir = cx
                        .try_global::<crate::desktop::WindowPrefs>()
                        .and_then(|prefs| prefs.0.parent().map(|dir| dir.join("webview2")))
                        .unwrap_or_else(|| crate::data_files::release_data_dir().join("webview2"));
                    crate::browser_view::set_cloudflare_dns_enabled(next, Some(&webview_dir));
                    persist_setting(cx, ym_common::http::CLOUDFLARE_DNS_KEY, next.to_string());
                    let msg = if next {
                        if vi {
                            "DNS 1.1.1.1: Đã bật Cloudflare DoH (mở lại app để trình duyệt áp dụng)"
                        } else {
                            "DNS 1.1.1.1: Cloudflare DoH enabled (restart app for WebView)"
                        }
                    } else if vi {
                        "DNS 1.1.1.1: Đã tắt (dùng DNS mặc định)"
                    } else {
                        "DNS 1.1.1.1: Disabled (using system DNS)"
                    };
                    window.push_notification(msg, cx);
                    cx.notify();
                }))
                .child(
                    h_flex()
                        .gap(px(4.))
                        .items_center()
                        .child(dns_icon)
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(if dns_active {
                                    theme.foreground
                                } else {
                                    theme.muted_foreground
                                })
                                .child(dns_label),
                        ),
                );

            let ext_url = current_url.clone();
            let open_ext_btn = sized_action_icon(
                "wv-open-external",
                MaterialIcon::OpenInNewOutlined,
                if vi { "Mở bằng trình duyệt ngoài" } else { "Open in external browser" },
                16.,
                28.,
            )
            .on_click(move |_, _, cx| cx.open_url(&ext_url));

            h_flex()
                .gap(px(4.))
                .items_center()
                .flex_shrink_0()
                .child(dl_btn)
                .child(fetchv_btn)
                .when(is_yt, |bar| {
                    bar.child(
                        Button::new("wv-open-ymusic")
                            .outline()
                            .small()
                            .rounded(ButtonRounded::Size(px(999.)))
                            .icon(Icon::new(MaterialIcon::PlayCircleOutline))
                            .label(if vi { "Mở YT App" } else { "YT App" })
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.open_link(yt_url.clone(), window, cx);
                            })),
                    )
                })
                .when(!is_gemini_page, |bar| {
                    let gemini_tip: SharedString = if vi {
                        "Hỏi hoặc tóm tắt trang/video này bằng Gemini AI"
                    } else {
                        "Ask or summarize this page/video with Gemini AI"
                    }
                    .into();
                    bar.child(
                        Button::new("wv-ask-gemini")
                            .outline()
                            .small()
                            .rounded(ButtonRounded::Size(px(999.)))
                            .tooltip(gemini_tip.clone())
                            .accessibility_label(gemini_tip)
                            .icon(Icon::empty().path(crate::assets::GEMINI_ICON))
                            .label(if vi { "Gemini" } else { "Gemini" })
                            .on_click(cx.listener(|shell, _, window, cx| {
                                shell.ask_gemini_about_current_page(window, cx);
                            })),
                    )
                })
                .child(
                    Button::new("wv-import-cookie")
                        .outline()
                        .small()
                        .rounded(ButtonRounded::Size(px(999.)))
                        .tooltip(if vi {
                            "Import cookie vào trình duyệt (JSON, Netscape cookies.txt, Header, cURL)"
                        } else {
                            "Import cookies into browser (JSON, Netscape, Header, cURL)"
                        })
                        .icon(Icon::empty().path(crate::assets::COOKIE_ICON))
                        .label("Cookie")
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.open_cookie_import_dialog(window, cx);
                        })),
                )
                .child(
                    sized_action_icon(
                        "wv-clear-site-cookies",
                        MaterialIcon::DeleteOutlined,
                        if vi {
                            "Xóa cookie & tải lại trang này (sửa lỗi CSRF / đăng nhập)"
                        } else {
                            "Clear site cookies & reload (fixes CSRF / login errors)"
                        },
                        16.,
                        28.,
                    )
                    .on_click(cx.listener(|shell, _, _, cx| {
                        shell.browser.clear_site_cookies();
                        cx.notify();
                    })),
                )
                .child(adblock_btn)
                .child(dns_btn)
                .child(open_ext_btn)
        });

        h_flex()
            .id("browser-bar")
            .w_full()
            .px_3()
            .py(px(5.))
            .gap_2()
            .items_center()
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.border.opacity(0.45))
            .child(
                h_flex()
                    .gap(px(2.))
                    .items_center()
                    .flex_shrink_0()
                    .child(self.chrome_focus.button(CHROME_BROWSER_BACK, nav_back, cx))
                    .child(self.chrome_focus.button(CHROME_BROWSER_FORWARD, nav_forward, cx))
                    .child(self.chrome_focus.button(CHROME_BROWSER_REFRESH, nav_refresh, cx))
                    .child(self.chrome_focus.button(CHROME_BROWSER_HOME, nav_home, cx)),
            )
            .child(div().flex_1().min_w_0().flex().justify_center().child(pill))
            .children(right_tools)
            .children(dropdown)
            .into_any_element()
    }

    fn bookmark_chip(
        &self,
        focus_idx: usize,
        id: &'static str,
        url: &'static str,
        tip: &'static str,
        icon: Div,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let tip: SharedString = tip.into();
        let btn = Button::new(id)
            .ghost()
            .h(px(24.))
            .px(px(7.))
            .rounded(ButtonRounded::Size(px(999.)))
            .tooltip(tip.clone())
            .accessibility_label(tip)
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.open_in_browser(url.to_owned(), window, cx);
            }))
            .child(
                h_flex()
                    .gap(px(5.))
                    .items_center()
                    .child(icon)
                    .child(div().text_xs().font_medium().text_color(theme.foreground).child(label)),
            );
        self.chrome_focus.button(focus_idx, btn, cx).on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |shell, _, window, cx| {
                cx.stop_propagation();
                shell.open_url_in_new_tab(url.to_owned(), window, cx);
            }),
        )
    }

    fn render_bookmarks_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let vi = ym_i18n::current_locale().starts_with("vi");

        let youtube_home = self.bookmark_chip(
            CHROME_BROWSER_YOUTUBE,
            "browser-youtube-home",
            YOUTUBE_HOME_URL,
            if vi { "Mở YouTube.com (cuộn giữa để mở tab mới)" } else { "Open YouTube.com (middle-click for new tab)" },
            youtube_play_badge(18., 12.),
            "YouTube",
            cx,
        );
        let ytmusic_web_home = self.bookmark_chip(
            CHROME_BROWSER_YTMUSIC_WEB,
            "browser-ytmusic-web-home",
            YTMUSIC_WEB_HOME_URL,
            if vi { "Mở YouTube Music Web" } else { "Open YouTube Music Web" },
            ytmusic_web_badge(15., &theme),
            "YT Music",
            cx,
        );
        let pinterest_home = self.bookmark_chip(
            CHROME_BROWSER_PINTEREST,
            "browser-pinterest-home",
            PINTEREST_HOME_URL,
            if vi { "Mở Pinterest.com" } else { "Open Pinterest.com" },
            pinterest_badge(15., &theme),
            "Pinterest",
            cx,
        );
        let google_home = self.bookmark_chip(
            CHROME_BROWSER_GOOGLE,
            "browser-google-home",
            GOOGLE_HOME_URL,
            if vi { "Mở Google.com" } else { "Open Google.com" },
            google_g_badge(15., &theme),
            "Google",
            cx,
        );
        let bing_home = self.bookmark_chip(
            CHROME_BROWSER_BING,
            "browser-bing-home",
            BING_HOME_URL,
            if vi { "Mở Bing.com" } else { "Open Bing.com" },
            bing_b_badge(15., &theme),
            "Bing",
            cx,
        );
        let gemini_home = self.bookmark_chip(
            CHROME_BROWSER_GEMINI,
            "browser-gemini-home",
            GEMINI_HOME_URL,
            if vi { "Mở Gemini AI" } else { "Open Gemini AI" },
            gemini_badge(15., &theme),
            "Gemini",
            cx,
        );
        let aistudio_home = self.bookmark_chip(
            CHROME_BROWSER_AISTUDIO,
            "browser-aistudio-home",
            AI_STUDIO_HOME_URL,
            if vi { "Mở Google AI Studio" } else { "Open Google AI Studio" },
            aistudio_badge(15., &theme),
            "AI Studio",
            cx,
        );
        let github_home = self.bookmark_chip(
            CHROME_BROWSER_GITHUB,
            "browser-github-home",
            GITHUB_HOME_URL,
            if vi { "Mở GitHub.com" } else { "Open GitHub.com" },
            github_badge(15., &theme),
            "GitHub",
            cx,
        );
        let grok_home = self.bookmark_chip(
            CHROME_BROWSER_GROK,
            "browser-grok-home",
            GROK_HOME_URL,
            if vi { "Mở Grok.com" } else { "Open Grok.com" },
            grok_badge(15., &theme),
            "Grok",
            cx,
        );
        let github_copilot_home = self.bookmark_chip(
            CHROME_BROWSER_GITHUB_COPILOT,
            "browser-github-copilot-home",
            GITHUB_COPILOT_HOME_URL,
            if vi { "Mở GitHub Copilot" } else { "Open GitHub Copilot" },
            github_copilot_badge(15., &theme),
            "GH Copilot",
            cx,
        );
        let copilot_home = self.bookmark_chip(
            CHROME_BROWSER_COPILOT,
            "browser-copilot-home",
            COPILOT_HOME_URL,
            if vi { "Mở Copilot.com" } else { "Open Copilot.com" },
            copilot_badge(15., &theme),
            "Copilot",
            cx,
        );

        h_flex()
            .id("browser-bookmarks-bar")
            .w_full()
            .h(px(30.))
            .px_3()
            .gap(px(2.))
            .items_center()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .bg(theme.background)
            .border_b_1()
            .border_color(theme.border.opacity(0.6))
            .child(youtube_home)
            .child(ytmusic_web_home)
            .child(pinterest_home)
            .child(google_home)
            .child(bing_home)
            .child(gemini_home)
            .child(aistudio_home)
            .child(github_home)
            .child(grok_home)
            .child(github_copilot_home)
            .child(copilot_home)
            .into_any_element()
    }

    fn render_omnibox_dropdown(&self, typed: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let vi = ym_i18n::current_locale().starts_with("vi");
        let bounds = self.omnibox_bounds.get();
        let width = bounds.size.width.max(px(280.));

        let mut list = v_flex().w_full().py(px(6.));
        let mut row_idx = 0usize;

        if !typed.is_empty() {
            if let Some(url) = parse_web_url(typed) {
                let open_label: SharedString =
                    if vi { format!("Mở trang web: {url}") } else { format!("Open URL: {url}") }.into();
                let open_url = url.clone();
                list = list.child(omnibox_action_row(
                    row_idx,
                    open_label,
                    if vi { "Trong ứng dụng" } else { "In-app" },
                    matches!(self.omnibox_engine, OmniboxEngine::Google | OmniboxEngine::Bing | OmniboxEngine::Gemini),
                    Icon::new(MaterialIcon::PublicOutlined).size(px(18.)).text_color(rgb(0x4285F4)).into_any_element(),
                    cx.listener(move |shell, _, window, cx| {
                        shell.open_in_browser(open_url.clone(), window, cx);
                    }),
                    &theme,
                ));
                row_idx += 1;

                if is_youtube_url(&url) {
                    let yt_label: SharedString =
                        if vi { format!("Mở trong YouTube: {url}") } else { format!("Open in YouTube: {url}") }.into();
                    let yt_url = url.clone();
                    list = list.child(omnibox_action_row(
                        row_idx,
                        yt_label,
                        "YouTube",
                        !matches!(self.omnibox_engine, OmniboxEngine::Google | OmniboxEngine::Bing | OmniboxEngine::Gemini),
                        Icon::new(MaterialIcon::PlayCircleOutline).size(px(18.)).text_color(theme.primary).into_any_element(),
                        cx.listener(move |shell, _, window, cx| {
                            shell.omnibox_open = false;
                            shell.open_link(yt_url.clone(), window, cx);
                            cx.notify();
                        }),
                        &theme,
                    ));
                    row_idx += 1;

                    if let Some(video_id) = extract_youtube_video_id(&url) {
                        let dl_label: SharedString =
                            if vi { format!("Tải video / nhạc: {url}") } else { format!("Download video: {url}") }.into();
                        let dl_id = video_id.clone();
                        list = list.child(omnibox_action_row(
                            row_idx,
                            dl_label,
                            if vi { "Tải về" } else { "Download" },
                            false,
                            Icon::new(MaterialIcon::Download).size(px(18.)).text_color(theme.primary).into_any_element(),
                            cx.listener(move |shell, _, _, cx| {
                                shell.omnibox_open = false;
                                shell.pending_download = Some(DownloadTarget {
                                    video_id: dl_id.clone(),
                                    title: dl_id.clone(),
                                    thumbnail_url: Some(format!("https://i.ytimg.com/vi/{dl_id}/hqdefault.jpg")),
                                });
                                cx.notify();
                            }),
                            &theme,
                        ));
                        row_idx += 1;
                    }
                }
            }

            let q_google = typed.to_owned();
            let google_text: SharedString =
                if vi { format!("{q_google}  —  Tìm với Google") } else { format!("{q_google}  —  Search with Google") }.into();
            list = list.child(omnibox_action_row(
                row_idx,
                google_text,
                "Google",
                self.omnibox_engine == OmniboxEngine::Google && parse_web_url(typed).is_none(),
                google_g_badge(18., &theme).into_any_element(),
                cx.listener(move |shell, _, window, cx| {
                    shell.omnibox_submit(q_google.clone(), OmniboxEngine::Google, window, cx);
                }),
                &theme,
            ));
            row_idx += 1;

            let q_bing = typed.to_owned();
            let bing_text: SharedString =
                if vi { format!("{q_bing}  —  Tìm với Bing") } else { format!("{q_bing}  —  Search with Bing") }.into();
            list = list.child(omnibox_action_row(
                row_idx,
                bing_text,
                "Bing",
                self.omnibox_engine == OmniboxEngine::Bing && parse_web_url(typed).is_none(),
                bing_b_badge(18., &theme).into_any_element(),
                cx.listener(move |shell, _, window, cx| {
                    shell.omnibox_submit(q_bing.clone(), OmniboxEngine::Bing, window, cx);
                }),
                &theme,
            ));
            row_idx += 1;

            let q_gemini = typed.to_owned();
            let gemini_text: SharedString =
                if vi { format!("{q_gemini}  —  Hỏi Gemini AI") } else { format!("{q_gemini}  —  Ask Gemini AI") }.into();
            list = list.child(omnibox_action_row(
                row_idx,
                gemini_text,
                "Gemini",
                self.omnibox_engine == OmniboxEngine::Gemini && parse_web_url(typed).is_none(),
                gemini_badge(18., &theme).into_any_element(),
                cx.listener(move |shell, _, window, cx| {
                    shell.omnibox_submit(q_gemini.clone(), OmniboxEngine::Gemini, window, cx);
                }),
                &theme,
            ));
            row_idx += 1;

            let q_github = typed.to_owned();
            let github_text: SharedString =
                if vi { format!("{q_github}  —  Tìm trên GitHub") } else { format!("{q_github}  —  Search GitHub") }.into();
            list = list.child(omnibox_action_row(
                row_idx,
                github_text,
                "GitHub",
                false,
                github_badge(18., &theme).into_any_element(),
                cx.listener(move |shell, _, window, cx| {
                    let encoded: String = url::form_urlencoded::byte_serialize(q_github.as_bytes()).collect();
                    shell.omnibox_open = false;
                    shell.open_in_browser(format!("https://github.com/search?q={encoded}"), window, cx);
                }),
                &theme,
            ));
            row_idx += 1;

            let q_yt = typed.to_owned();
            let yt_text: SharedString =
                if vi { format!("{q_yt}  —  Tìm trên YouTube") } else { format!("{q_yt}  —  Search YouTube") }.into();
            list = list.child(omnibox_action_row(
                row_idx,
                yt_text,
                "YouTube",
                self.omnibox_engine == OmniboxEngine::YouTube,
                Icon::new(MaterialIcon::PlayArrow).size(px(18.)).text_color(theme.primary).into_any_element(),
                cx.listener(move |shell, _, window, cx| {
                    shell.omnibox_submit(q_yt.clone(), OmniboxEngine::YouTube, window, cx);
                }),
                &theme,
            ));
            row_idx += 1;

            let q_music = typed.to_owned();
            let music_text: SharedString =
                if vi { format!("{q_music}  —  Tìm trên YT Music") } else { format!("{q_music}  —  Search YT Music") }.into();
            list = list.child(omnibox_action_row(
                row_idx,
                music_text,
                "YT Music",
                self.omnibox_engine == OmniboxEngine::Music,
                Icon::new(MaterialIcon::MusicNote).size(px(18.)).text_color(theme.primary).into_any_element(),
                cx.listener(move |shell, _, window, cx| {
                    shell.omnibox_submit(q_music.clone(), OmniboxEngine::Music, window, cx);
                }),
                &theme,
            ));
            row_idx += 1;
        }

        let needle = typed.to_lowercase();
        let history: Vec<String> = if typed.is_empty() {
            self.omnibox_history.iter().take(6).cloned().collect()
        } else {
            self.omnibox_history
                .iter()
                .filter(|entry| entry.to_lowercase().contains(&needle) && entry.trim() != typed)
                .take(4)
                .cloned()
                .collect()
        };
        let suggestions: Vec<String> = if typed.is_empty() {
            Vec::new()
        } else {
            self.omnibox_suggestions
                .iter()
                .filter(|s| s.trim() != typed && !history.iter().any(|h| h.eq_ignore_ascii_case(s)))
                .take(5)
                .cloned()
                .collect()
        };

        if (!history.is_empty() || !suggestions.is_empty()) && row_idx > 0 {
            list = list.child(div().my_1().mx_3().h(px(1.)).bg(theme.border));
        }

        for entry in history {
            let submit_q = entry.clone();
            let remove_q = entry.clone();
            let insert_q = entry.clone();
            let active_engine = self.omnibox_engine;
            list = list.child(
                h_flex()
                    .id(("omnibox-row", row_idx))
                    .w_full()
                    .h(px(36.))
                    .px_3()
                    .gap_3()
                    .items_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.primary.opacity(HOVER_ALPHA)))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.omnibox_submit(submit_q.clone(), active_engine, window, cx);
                    }))
                    .child(Icon::new(MaterialIcon::History).size(px(18.)).text_color(theme.muted_foreground))
                    .child(div().flex_1().min_w_0().truncate().text_sm().child(entry))
                    .child(
                        Button::new(("omnibox-remove", row_idx))
                            .ghost()
                            .size(px(26.))
                            .p_0()
                            .rounded(ButtonRounded::Size(px(999.)))
                            .tooltip(t(Str::CdRemoveFromHistory))
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                cx.stop_propagation();
                                shell.remove_omnibox_history(&remove_q, cx);
                            }))
                            .child(Icon::new(MaterialIcon::Close).size(px(15.)).text_color(theme.muted_foreground)),
                    )
                    .child(
                        Button::new(("omnibox-insert-hist", row_idx))
                            .ghost()
                            .size(px(26.))
                            .p_0()
                            .rounded(ButtonRounded::Size(px(999.)))
                            .tooltip(t(Str::CdInsertQuery))
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                cx.stop_propagation();
                                shell.omnibox.update(cx, |state, cx| state.set_value(insert_q.clone(), window, cx));
                                shell.omnibox_query_changed(insert_q.clone(), cx);
                            }))
                            .child(Icon::new(MaterialIcon::NorthWest).size(px(15.)).text_color(theme.muted_foreground)),
                    ),
            );
            row_idx += 1;
        }

        for suggestion in suggestions {
            let submit_q = suggestion.clone();
            let insert_q = suggestion.clone();
            let active_engine = self.omnibox_engine;
            list = list.child(
                h_flex()
                    .id(("omnibox-row", row_idx))
                    .w_full()
                    .h(px(36.))
                    .px_3()
                    .gap_3()
                    .items_center()
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.primary.opacity(HOVER_ALPHA)))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.omnibox_submit(submit_q.clone(), active_engine, window, cx);
                    }))
                    .child(Icon::new(MaterialIcon::Search).size(px(18.)).text_color(theme.muted_foreground))
                    .child(div().flex_1().min_w_0().truncate().text_sm().child(suggestion))
                    .child(
                        Button::new(("omnibox-insert-sug", row_idx))
                            .ghost()
                            .size(px(26.))
                            .p_0()
                            .rounded(ButtonRounded::Size(px(999.)))
                            .tooltip(t(Str::CdInsertQuery))
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                cx.stop_propagation();
                                shell.omnibox.update(cx, |state, cx| state.set_value(insert_q.clone(), window, cx));
                                shell.omnibox_query_changed(insert_q.clone(), cx);
                            }))
                            .child(Icon::new(MaterialIcon::NorthWest).size(px(15.)).text_color(theme.muted_foreground)),
                    ),
            );
            row_idx += 1;
        }

        if row_idx == 0 {
            let hint = match self.omnibox_engine {
                OmniboxEngine::Bing => {
                    if vi { "Nhập từ khóa để tìm trên Bing hoặc dán đường dẫn" } else { "Type to search Bing or paste a URL" }
                }
                OmniboxEngine::Gemini => {
                    if vi { "Nhập câu hỏi cho Gemini AI hoặc dán đường dẫn" } else { "Type a question for Gemini AI or paste a URL" }
                }
                _ => {
                    if vi { "Nhập từ khóa để tìm trên Google hoặc dán đường dẫn" } else { "Type to search Google or paste a URL" }
                }
            };
            list = list.child(
                div().px_4().py_3().text_xs().text_color(theme.muted_foreground).child(hint),
            );
        }

        let panel = div()
            .id("omnibox-dropdown")
            .occlude()
            .w(width)
            .max_h(px(380.))
            .overflow_hidden()
            .rounded(px(18.))
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .shadow(vec![BoxShadow {
                color: black().opacity(0.28),
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            }])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|shell, event: &MouseDownEvent, window, cx| {
                if !shell.omnibox_bounds.get().contains(&event.position) {
                    shell.omnibox_open = false;
                    if shell.omnibox.focus_handle(cx).is_focused(window) {
                        shell.focus.focus(window, cx);
                    }
                    cx.notify();
                }
            }))
            .child(list);

        deferred(
            anchored()
                .attach(bounds, Anchor::BottomLeft)
                .anchor(Anchor::TopLeft)
                .offset(point(px(0.), px(6.)))
                .snap_to_window_with_margin(Edges::all(px(8.)))
                .child(panel),
        )
        .with_priority(1)
        .into_any_element()
    }

    /// Back, title and search (when the page has it), for a pushed page. `filter` adds the search
    /// filter button for those results.
    fn detail_bar(
        &self,
        title: SharedString,
        search: Option<LayerSearch>,
        filter: Option<Entity<FeedView>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        h_flex()
            .gap_2()
            .px_2()
            .pt(px(2.))
            .pb(px(3.))
            .bg(chrome_tone(cx))
            .child(
                self.chrome_focus.button(
                    CHROME_BACK,
                    action_icon("layer-back", auto_mirrored(MaterialIcon::ArrowBack), t(Str::CdBack))
                        .on_click(cx.listener(|shell, _, _, cx| shell.back(cx))),
                    cx,
                ),
            )
            .child(
                crate::a11y::heading("layer-title", 1, title).flex_1().min_w_0().truncate().text_lg().font_semibold(),
            )
            .when_some(filter, |bar, view| {
                bar.child(
                    self.chrome_focus.button(
                        CHROME_FILTER,
                        action_icon("layer-filter", MaterialIcon::FilterAltOutlined, t(Str::CdFilter))
                            .on_click(move |_, window, cx| open_search_filter(&view, window, cx)),
                        cx,
                    ),
                )
            })
            .when_some(search, |bar, search| {
                bar.child(self.chrome_focus.button(
                    CHROME_LAYER_SEARCH,
                    action_icon("layer-search", MaterialIcon::Search, t(Str::CdSearch)).on_click(cx.listener(
                        move |shell, _, window, cx| match &search {
                            LayerSearch::Edit(view) => {
                                view.update(cx, |view, cx| view.edit(cx));
                                cx.notify();
                            }
                            LayerSearch::Open(mode) => shell.open_search(*mode, window, cx),
                        },
                    )),
                    cx,
                ))
            })
            .into_any_element()
    }

    /// Hamburger (drawer mode), the section title, Discover's inline tabs when wide, search.
    fn root_bar(&self, rail_mode: bool, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let discover = self.section == Section::Discover;
        let title = if discover { self.discover_tab.label() } else { self.section.label() };
        let searchable = matches!(self.section, Section::Discover | Section::YtMusic | Section::Library);
        // The title slot keeps the widest tab label's room, so the inline tabs never shift.
        let reserve = DiscoverTab::ALL.iter().map(|tab| tab.label().chars().count()).max().unwrap_or(0) as f32 * 9.5;
        top_bar(cx)
            .when(!rail_mode, |bar| {
                bar.child(self.chrome_focus.button(
                    CHROME_DRAWER,
                    action_icon("open-drawer", MaterialIcon::Menu, t(Str::CdMenu)).on_click(cx.listener(
                        |shell, _, _, cx| {
                            shell.drawer_open = true;
                            cx.notify();
                        },
                    )),
                    cx,
                ))
            })
            .when(rail_mode, |bar| bar.child(div().w(px(8.))))
            .when(discover, |bar| bar.child(youtube_play_badge(26., 18.)))
            .child(
                crate::a11y::heading("page-title", 1, title)
                    .text_lg()
                    .font_bold()
                    .truncate()
                    .when(discover && wide, |slot| slot.min_w(px(reserve)))
                    .when(!(discover && wide), |slot| slot.flex_1().min_w_0()),
            )
            .when(discover && wide, |bar| {
                let slot = div().pl_3().flex_1().min_w_0().flex().items_center();
                bar.child(slot.child(self.discover_tabs(true, cx)))
            })
            .when(searchable, |bar| {
                bar.child(
                    self.chrome_focus.button(
                        CHROME_SEARCH,
                        action_icon("open-search", MaterialIcon::Search, t(Str::CdSearch))
                            .on_click(cx.listener(|shell, _, window, cx| shell.section_search(window, cx))),
                        cx,
                    ),
                )
            })
            .into_any_element()
    }

    /// Discover's icon + label tabs: sleek pill highlights inline in the bar or a full-width row under it.
    fn discover_tabs(&self, inline: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let mut row = h_flex()
            .id("discover-tabs")
            .role(Role::TabList)
            .aria_label(t(Str::SectionDiscover))
            .gap(px(6.))
            .overflow_x_scroll()
            .restrict_scroll_to_axis();
        row = if inline {
            row.items_center()
        } else {
            row.w_full().px_3().py(px(6.)).bg(chrome_tone(cx)).border_b_1().border_color(theme.border)
        };
        let tabs = DiscoverTab::listed(self.guest);
        for (index, tab) in tabs.iter().copied().enumerate() {
            let selected = tab == self.discover_tab;
            let tint = if selected { theme.primary } else { theme.muted_foreground };
            let cell = h_flex()
                .id(("discover-tab", index))
                .role(Role::Tab)
                .aria_label(tab.label())
                .aria_selected(selected)
                .h(px(34.))
                .px_3()
                .gap(px(6.))
                .rounded_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .border_1()
                .border_color(if selected {
                    theme.primary.opacity(0.45)
                } else {
                    theme.border.opacity(0.45)
                })
                .bg(if selected {
                    theme.primary.opacity(0.16)
                } else {
                    theme.secondary.opacity(0.45)
                })
                .hover(|style| {
                    style.bg(if selected {
                        theme.primary.opacity(0.22)
                    } else {
                        theme.secondary
                    })
                })
                .child(tab.icon().size(px(18.)).text_color(tint))
                .child(
                    div()
                        .text_xs()
                        .map(|label| if selected { label.font_semibold() } else { label.font_medium() })
                        .text_color(if selected { theme.foreground } else { theme.muted_foreground })
                        .child(tab.label()),
                )
                .on_click(cx.listener(move |shell, _, _, cx| shell.set_discover_tab(tab, cx)));
            let cell = self.tab_focus.item(index, cell, cx);
            row = row.child(cell);
        }
        self.tab_focus.container(row, 0..tabs.len(), cx).into_any_element()
    }

    /// YT Music's text tabs as sleek pills, pinned under the section bar.
    fn music_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let tabs = MusicTab::listed(self.guest);
        let selected = tabs.iter().position(|tab| *tab == self.music_tab).unwrap_or(0);
        let shell = cx.entity().downgrade();
        div()
            .w_full()
            .px_3()
            .bg(chrome_tone(cx))
            .border_b_1()
            .border_color(theme.border)
            .child(tab_row(
                "music-tabs",
                tabs.iter().map(|tab| SharedString::from(tab.label())).collect(),
                selected,
                &self.music_tab_focus,
                &self.music_tab_drag,
                move |index, _, cx| {
                    if let Some(tab) = tabs.get(index).copied() {
                        shell
                            .update(cx, |shell, cx| {
                                shell.set_music_tab(tab, cx);
                                cx.notify();
                            })
                            .ok();
                    }
                },
                cx,
            ))
            .into_any_element()
    }

    fn toggle_rail(&mut self, expanded: bool, cx: &mut Context<Self>) {
        self.rail_toggled = Some(!expanded);
        persist_setting(cx, RAIL_EXPANDED_KEY, (!expanded).to_string());
        cx.notify();
    }

    /// The app mark, name and version, beside the rail toggle or atop the drawer.
    fn brand(&self, logo: f32, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        h_flex()
            .gap_2()
            .items_center()
            .child(
                div().size(px(logo)).flex_shrink_0().children(
                    crate::assets::logo((logo * self.scale_factor).round() as u32, cx)
                        .map(|logo| logo.size_full()),
                ),
            )
            .child(
                v_flex().min_w_0().child(div().font_semibold().child(t(Str::AppName))).child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!("v{}", crate::graph::APP_VERSION_NAME)),
                ),
            )
    }

    /// One section entry: an icon-only 48 square collapsed, else a rounded pill row whose icon
    /// stays aligned with the collapsed rail's centre line.
    fn section_entry(&self, section: Section, labelled: bool, icon_start: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let selected = self.section == section;
        let container = *cx.global::<crate::settings_view::AccentTones>();
        let hover = theme.primary.opacity(HOVER_ALPHA);
        let entry = div()
            .id(("section", section.id() as usize))
            .role(Role::Tab)
            .aria_label(section.label())
            .aria_selected(selected)
            .cursor_pointer()
            .relative()
            .when(selected, |entry| entry.bg(container.ground))
            .hover(move |style| style.bg(if selected { container.ground.blend(hover) } else { hover }))
            .on_click(cx.listener(move |shell, _, window, cx| {
                if section == Section::YouTube {
                    shell.open_in_browser(YOUTUBE_HOME_URL.to_owned(), window, cx);
                } else if section == Section::Bing {
                    shell.open_in_browser(BING_HOME_URL.to_owned(), window, cx);
                } else if section == Section::Gmail {
                    shell.open_in_browser(GMAIL_HOME_URL.to_owned(), window, cx);
                } else if section == Section::Gemini {
                    shell.open_in_browser(GEMINI_HOME_URL.to_owned(), window, cx);
                } else if section == Section::AiStudio {
                    shell.open_in_browser(AI_STUDIO_HOME_URL.to_owned(), window, cx);
                } else if section == Section::GitHub {
                    shell.open_in_browser(GITHUB_HOME_URL.to_owned(), window, cx);
                } else if section == Section::Grok {
                    shell.open_in_browser(GROK_HOME_URL.to_owned(), window, cx);
                } else if section == Section::GitHubCopilot {
                    shell.open_in_browser(GITHUB_COPILOT_HOME_URL.to_owned(), window, cx);
                } else if section == Section::Copilot {
                    shell.open_in_browser(COPILOT_HOME_URL.to_owned(), window, cx);
                } else if section == Section::Pinterest {
                    shell.open_in_browser(PINTEREST_HOME_URL.to_owned(), window, cx);
                } else if section == Section::YtMusicWeb {
                    shell.open_in_browser(YTMUSIC_WEB_HOME_URL.to_owned(), window, cx);
                } else {
                    shell.select_section(section, cx);
                }
            }));
        let position = Section::groups(self.guest).iter().flatten().position(|entry| *entry == section);
        let entry = self.nav_focus.item(position.unwrap_or(0), entry, cx);
        let tint = if selected { container.ink } else { theme.foreground };
        if !labelled {
            return entry
                .size(px(48.))
                .rounded(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .child(section.icon().size(px(24.)).text_color(tint))
                .into_any_element();
        }
        div()
            .w_full()
            .px_2()
            .child(
                entry
                    .w_full()
                    .rounded(px(10.))
                    .child(
                        h_flex()
                            .gap_4()
                            .pl(px((icon_start - 8.).max(8.)))
                            .pr(px((DRAWER_ICON_START - 8.).max(8.)))
                            .py(px(10.))
                            .items_center()
                            .child(section.icon().size(px(DRAWER_ICON)).text_color(tint))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(tint)
                                    .when(selected, |label| label.font_extrabold())
                                    .child(section.label()),
                            ),
                    )
                    .when(selected, |entry| {
                        entry.child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(div().w(px(3.)).h(px(22.)).rounded_r(px(3.)).bg(theme.primary)),
                        )
                    }),
            )
            .into_any_element()
    }

    fn section_groups(&self, labelled: bool, icon_start: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let mut list = v_flex().gap_1().items_center().w_full();
        let groups = Section::groups(self.guest);
        for (index, group) in groups.iter().enumerate() {
            if index > 0 {
                list = list.child(
                    div()
                        .w_full()
                        .py_1()
                        .when(!labelled, |divider| divider.px_2())
                        .child(div().h(px(1.)).w_full().bg(theme.border)),
                );
            }
            for section in group.iter().copied() {
                list = list.child(self.section_entry(section, labelled, icon_start, cx));
            }
        }
        let count = groups.iter().map(|group| group.len()).sum();
        let list = self.nav_focus.container(list, 0..count, cx);
        list.into_any_element()
    }

    /// The rail laid out `expanded` or not, in a panel `width` wide on its way there.
    fn render_rail(&self, expanded: bool, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let update_waiting = !expanded
            && cx.try_global::<crate::app_update::UpdatesHandle>().is_some_and(|handle| handle.0.read(cx).waiting());
        let toggle = action_icon("rail-toggle", MaterialIcon::Menu, t(Str::CdMenu))
            .when(update_waiting, |toggle| toggle.tooltip(t(Str::UpdateAvailableTitle)))
            .on_click(cx.listener(move |shell, _, _, cx| shell.toggle_rail(expanded, cx)));
        let toggle = self.chrome_focus.button(CHROME_RAIL_TOGGLE, toggle, cx).when(update_waiting, |toggle| {
            toggle.child(div().absolute().top(px(4.)).right(px(4.)).size(px(8.)).rounded_full().bg(theme.primary))
        });
        // The toggle and every section icon share the collapsed rail's centre line, so expanding moves
        // none of them.
        let toggle = div().w(px(RAIL_COLLAPSED)).flex_shrink_0().flex().justify_center().child(toggle);
        let header = h_flex()
            .min_h(px(48.))
            .items_center()
            .child(toggle)
            .when(expanded, |header| header.pr_4().child(self.brand(RAIL_LOGO, cx)))
            .into_any_element();
        let website = expanded.then(|| {
            focusable(div().id("website").role(Role::Link).aria_label("ymusic.io"), cx)
                .ml(px(RAIL_ICON_START - 4.))
                .p_1()
                .text_xs()
                .text_color(theme.muted_foreground)
                .cursor_pointer()
                .child("ymusic.io")
                .on_click(|_, _, cx| cx.open_url(WEBSITE))
        });
        let check_update = expanded
            .then(|| crate::app_update::check_link("rail-check-update", cx))
            .flatten()
            .map(|link| div().ml(px(RAIL_ICON_START - 4.)).child(link));
        // Laid out at the final width and clipped by the panel as it eases there: the labels never reflow.
        let contents = v_flex()
            .w(px(if expanded { RAIL_EXPANDED } else { RAIL_COLLAPSED }))
            .h_full()
            .flex_shrink_0()
            .child(div().pt_1().child(header))
            .child(
                div()
                    .id("rail-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(!expanded, |list| list.px_2())
                    .py_1()
                    .child(self.section_groups(expanded, RAIL_ICON_START, cx))
                    .children(check_update)
                    .children(website),
            );
        div()
            .id("rail")
            .role(Role::Navigation)
            .w(px(width + RAIL_DIVIDER))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .bg(chrome_tone(cx))
            .border_r(px(RAIL_DIVIDER))
            .border_color(theme.border)
            .child(contents)
            .into_any_element()
    }

    fn render_drawer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let panel = v_flex()
            .id("drawer")
            .role(Role::Navigation)
            .w(px(DRAWER_WIDTH))
            .h_full()
            .bg(theme.background)
            .border_r_1()
            .border_color(theme.border)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .pl(px(18.))
                    .pr(px(18.))
                    .pt_4()
                    .pb(px(13.))
                    .child(self.brand(46., cx))
                    .children(crate::app_update::check_link("drawer-check-update", cx)),
            )
            .child(div().h(px(1.)).w_full().bg(theme.border))
            .child(div().id("drawer-scroll").flex_1().overflow_y_scroll().py_2().child(self.section_groups(
                true,
                DRAWER_ICON_START,
                cx,
            )));
        div()
            .absolute()
            .inset_0()
            .bg(black().opacity(0.4))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, _, _, cx| {
                    shell.drawer_open = false;
                    cx.notify();
                }),
            )
            .child(panel)
            .into_any_element()
    }
}

impl Shell {
    fn step_volume(&mut self, steps: f32, window: &mut Window, cx: &mut Context<Self>) {
        let volume = self.playback.read(cx).volume;
        let snapped = (((volume / VOLUME_STEP).round() + steps) * VOLUME_STEP).clamp(0., 1.);
        self.playback.update(cx, |playback, cx| playback.set_volume(snapped, cx));
        window.push_notification(tf(Str::SoundVolume, &[&((snapped * 100.).round() as i32)]), cx);
    }

    fn account_view(&mut self, cx: &mut Context<Self>) -> Entity<AccountView> {
        if let Some(view) = &self.account {
            return view.clone();
        }
        let feed = self.root(FeedSource::Account, cx);
        let view = cx.new(|cx| AccountView::new(feed, true, cx));
        self.account = Some(view.clone());
        view
    }

    fn music_library_view(&mut self, cx: &mut Context<Self>) -> Entity<AccountView> {
        if let Some(view) = &self.music_library {
            return view.clone();
        }
        let feed = self.root(FeedSource::MusicLibrary, cx);
        let view = cx.new(|cx| AccountView::new(feed, false, cx));
        self.music_library = Some(view.clone());
        view
    }

    fn set_music_tab(&mut self, tab: MusicTab, cx: &mut Context<Self>) {
        self.music_tab = tab;
        persist_setting(cx, LAST_YTMUSIC_TAB_KEY, tab.key().to_owned());
    }

    /// Recommended and Top tracks are built from local play, so they rebuild on every visit.
    fn set_discover_tab(&mut self, tab: DiscoverTab, cx: &mut Context<Self>) {
        self.discover_tab = tab;
        persist_setting(cx, LAST_DISCOVER_TAB_KEY, tab.key().to_owned());
        self.rebuild_local_discover(cx);
        cx.notify();
    }

    /// Recommended and Top tracks rebuild whenever they come into view: a tab switch, a return to
    /// Discover, or the page above them closing (the JVM DiscoverFeed's fresh local session).
    fn rebuild_local_discover(&mut self, cx: &mut Context<Self>) {
        let showing = self.section == Section::Discover
            && self.stacks.get(&Section::Discover).is_none_or(|stack| stack.pushed.is_empty());
        if showing
            && matches!(self.discover_tab, DiscoverTab::Recommended | DiscoverTab::TopTracks)
            && let Some(view) = self.roots.get(&self.discover_tab.source())
        {
            view.update(cx, |view, cx| view.reload(cx));
        }
    }

    /// Ctrl/Cmd+digit, for the tab row on screen only: a channel page's own tabs, else the section
    /// root's; nothing under Now Playing or any other pushed page.
    fn select_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.now_playing_open && self.playback.read(cx).current().is_some() {
            return;
        }
        match self.stacks.get(&self.section).and_then(|stack| stack.pushed.last()) {
            Some(Layer::Feed { view, .. }) => {
                view.clone().update(cx, |view, cx| view.select_page_tab(index, cx));
                return;
            }
            Some(_) => return,
            None => {}
        }
        match self.section {
            Section::Discover => {
                if let Some(tab) = DiscoverTab::listed(self.guest).get(index).copied() {
                    self.set_discover_tab(tab, cx);
                }
            }
            Section::YtMusic => {
                if let Some(tab) = MusicTab::listed(self.guest).get(index).copied() {
                    self.set_music_tab(tab, cx);
                }
            }
            Section::Library => {
                let view = self.library_view(cx);
                view.update(cx, |library, cx| library.select_tab_index(index, cx));
            }
            _ => return,
        }
        cx.notify();
    }

    /// Peels back full screen, Now Playing, the drawer, the omnibox dropdown, then the downloads
    /// or Library songs selection; with none open, a second Esc within the double-click window goes back.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.browser_fullscreen {
            self.browser_fullscreen = false;
        } else if window.is_fullscreen() {
            window.toggle_fullscreen();
        } else if self.now_playing_open {
            self.now_playing_open = false;
        } else if self.drawer_open {
            self.drawer_open = false;
        } else if self.omnibox_open || self.omnibox.focus_handle(cx).is_focused(window) {
            self.omnibox_open = false;
            self.focus.focus(window, cx);
        } else if self.section == Section::Downloads
            && let Some(view) = self.downloads.clone().filter(|view| view.read(cx).selecting())
        {
            view.update(cx, |view, cx| view.clear_selection(cx));
        } else if self.section == Section::Library
            && let Some(view) = self.library.clone().filter(|view| view.read(cx).selecting())
        {
            view.update(cx, |view, cx| view.clear_selection(cx));
        } else if let Some(Layer::SignIn(view)) = self.stacks.get(&self.section).and_then(|stack| stack.pushed.last()) {
            view.clone().update(cx, |view, cx| view.back(cx));
            return;
        } else if self.idle_escape_at.take().is_some_and(|at| at.elapsed() <= DOUBLE_ESCAPE) {
            self.back(cx);
            return;
        } else {
            self.idle_escape_at = Some(Instant::now());
            return;
        }
        cx.notify();
    }

    fn shortcut_listeners(&self, root: Div, cx: &mut Context<Self>) -> Div {
        use crate::shortcuts::*;
        crate::a11y::root_arrows(root.track_focus(&self.focus), self.focus.clone())
            .key_context(CONTEXT)
            .capture_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                let primary_mod =
                    if cfg!(target_os = "macos") { keystroke.modifiers.platform } else { keystroke.modifiers.control };
                let sign_in = matches!(
                    shell.stacks.get(&shell.section).and_then(|stack| stack.pushed.last()),
                    Some(Layer::SignIn(_))
                );
                if primary_mod
                    && !keystroke.modifiers.alt
                    && !keystroke.modifiers.shift
                    && !event.is_held
                    && !shell.now_playing_open
                    && !sign_in
                {
                    match keystroke.key.as_str() {
                        "l" | "k" => {
                            shell.focus_omnibox(window, cx);
                            cx.stop_propagation();
                        }
                        "t" => {
                            shell.open_new_browser_tab(window, cx);
                            cx.stop_propagation();
                        }
                        "w" if shell.browser_open => {
                            if let Some(tab_id) = shell.active_browser_tab {
                                shell.close_browser_tab(tab_id, window, cx);
                                cx.stop_propagation();
                            }
                        }
                        _ => {}
                    }
                } else if !primary_mod
                    && keystroke.modifiers.alt
                    && !keystroke.modifiers.shift
                    && !event.is_held
                    && shell.browser_open
                    && !shell.now_playing_open
                    && !sign_in
                {
                    match keystroke.key.as_str() {
                        "left" if shell.browser.can_go_back() => {
                            shell.browser.go_back();
                            cx.notify();
                            cx.stop_propagation();
                        }
                        "right" if shell.browser.can_go_forward() => {
                            shell.browser.go_forward();
                            cx.notify();
                            cx.stop_propagation();
                        }
                        _ => {}
                    }
                }
            }))
            .on_action(cx.listener(|shell, _: &TogglePlay, window, cx| shell.toggle_play_from_key(window, cx)))
            .on_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
                let keystroke = &event.keystroke;
                let nothing_focused = shell.focus.is_focused(window) || window.focused(cx).is_none();
                if keystroke.key == "space"
                    && !keystroke.modifiers.modified()
                    && !event.is_held
                    && shell.now_playing_open
                    && nothing_focused
                {
                    shell.toggle_play_from_key(window, cx);
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|shell, _: &SeekBackward, _, cx| {
                shell.playback.update(cx, |p, cx| p.seek_by(-SEEK_STEP_MS, cx))
            }))
            .on_action(cx.listener(|shell, _: &SeekForward, _, cx| {
                shell.playback.update(cx, |p, cx| p.seek_by(SEEK_STEP_MS, cx))
            }))
            .on_action(cx.listener(|shell, _: &PreviousTrack, _, cx| shell.playback.update(cx, |p, cx| p.previous(cx))))
            .on_action(cx.listener(|shell, _: &NextTrack, _, cx| shell.playback.update(cx, |p, cx| p.next(cx))))
            .on_action(cx.listener(|shell, _: &VolumeUp, window, cx| shell.step_volume(1., window, cx)))
            .on_action(cx.listener(|shell, _: &VolumeDown, window, cx| shell.step_volume(-1., window, cx)))
            .on_action(cx.listener(|shell, _: &ToggleNowPlaying, _, cx| {
                if shell.playback.read(cx).current().is_some() {
                    shell.now_playing_open = !shell.now_playing_open;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|shell, _: &ToggleDrawer, window, cx| {
                let viewport = window.viewport_size();
                let rail_mode = f32::from(viewport.width) >= 750. && f32::from(viewport.height) >= 480.;
                if !rail_mode {
                    shell.drawer_open = !shell.drawer_open;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|shell, _: &Refresh, window, cx| {
                if shell.browser_open {
                    shell.browser.reload();
                    cx.notify();
                } else if let Some(feed) = shell.visible_feed(cx) {
                    feed.update(cx, |feed, cx| feed.refresh(window, cx));
                }
            }))
            .on_action(cx.listener(|shell, _: &OpenSearch, window, cx| {
                // The input even over submitted results, holding their query.
                shell.section_search(window, cx);
                if let Some(view) = shell.top_search() {
                    view.update(cx, |view, cx| view.edit(cx));
                }
            }))
            .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| window.toggle_fullscreen()))
            .on_action(cx.listener(|shell, _: &Escape, window, cx| shell.escape(window, cx)))
            .on_action(cx.listener(|shell, _: &OpenSignIn, window, cx| shell.open_sign_in(window, cx)))
            .on_action(cx.listener(|_, _: &Quit, window, cx| Self::quit(window, cx)))
            .on_action(
                cx.listener(|_, _: &ShowShortcuts, window, cx| crate::shortcuts_help::ShortcutsHelp::open(window, cx)),
            )
            .on_action(cx.listener(|shell, _: &SelectTab1, _, cx| shell.select_tab(0, cx)))
            .on_action(cx.listener(|shell, _: &SelectTab2, _, cx| shell.select_tab(1, cx)))
            .on_action(cx.listener(|shell, _: &SelectTab3, _, cx| shell.select_tab(2, cx)))
            .on_action(cx.listener(|shell, _: &SelectTab4, _, cx| shell.select_tab(3, cx)))
            .on_action(cx.listener(|shell, _: &SelectTab5, _, cx| shell.select_tab(4, cx)))
            .on_action(cx.listener(|shell, _: &SelectTab6, _, cx| shell.select_tab(5, cx)))
            .on_action(cx.listener(|shell, _: &SelectTab7, _, cx| shell.select_tab(6, cx)))
            .on_action(cx.listener(|shell, _: &SelectTab8, _, cx| shell.select_tab(7, cx)))
            .on_action(cx.listener(|shell, _: &SelectTab9, _, cx| shell.select_tab(8, cx)))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.scale_factor = window.scale_factor();
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        if let Some(target) = self.pending_download.take() {
            DownloadPicker::open(target, window, cx);
        }
        match self.pending_sound.take() {
            Some(SoundDialog::SpeedPitch) => {
                crate::speed_pitch::SpeedPitchDialog::open(self.playback.clone(), window, cx)
            }
            Some(SoundDialog::Equalizer) => crate::equalizer::EqualizerDialog::open(self.playback.clone(), window, cx),
            None => {}
        }
        if std::mem::take(&mut self.pending_signin) {
            self.open_sign_in(window, cx);
        }
        if std::mem::take(&mut self.pending_search) {
            self.open_search(SearchMode::YouTube, window, cx);
        }
        if let Some(video_id) = self.pending_details.take() {
            let view = crate::video_details::VideoDetailsView::open(video_id, window, cx);
            let navigate = cx.subscribe(&view, |shell, _, event: &Navigate, cx| {
                shell.now_playing_open = false;
                shell.push(event.source.clone(), event.title.clone(), cx);
            });
            self._subscriptions.push(navigate);
        }
        crate::app_update::sync_prompt(window, cx);
        let viewport = window.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        let rail_mode = width >= 750. && height >= 480.;
        let rail_starts_open = width >= 1200.;
        if self.rail_starts_open_seen.replace(rail_starts_open).is_some_and(|seen| seen != rail_starts_open) {
            self.rail_toggled = None;
        }
        if rail_mode {
            self.drawer_open = false;
        }
        let expanded = self.rail_toggled.unwrap_or(rail_starts_open);
        let rail_target = if expanded { RAIL_EXPANDED } else { RAIL_COLLAPSED };
        let rail_width = if rail_mode && !crate::reorder::reduce_motion(cx) {
            let now = Instant::now();
            let spring = self.rail_width.get_or_insert_with(|| Spring::at_rest(rail_target, now));
            spring.retarget(rail_target, now);
            if !spring.settled(now) {
                window.request_animation_frame();
            }
            spring.value(now)
        } else {
            self.rail_width = None;
            rail_target
        };
        // Measured as if the rail were expanded, so toggling it never moves the tabs.
        let shell_width = if rail_mode { width - RAIL_EXPANDED } else { width };
        let wide = (shell_width > height && shell_width >= 600.) || shell_width >= 650.;

        let now_playing = self.now_playing_open && self.playback.read(cx).current().is_some();
        if !now_playing {
            self.now_playing.read(cx).hide_video();
        }
        let depth = self.stacks.get(&self.section).map_or(0, |stack| stack.pushed.len());
        let shown_page = (self.section.id(), depth, self.discover_tab.id(), self.music_tab.label());
        if shown_page != self.shown_page {
            self.shown_page = shown_page;
            cx.global::<ScrollHost>().active.borrow_mut().take();
        }
        let host = cx.global::<ScrollHost>();
        let lifted = !now_playing && host.active.borrow().as_ref().is_some_and(|scroll| scroll.offset().y < px(0.));
        host.lifted.set(lifted);
        if now_playing != self.now_playing_shown {
            self.now_playing_shown = now_playing;
            if now_playing {
                self.now_playing_opener = window.focused(cx).map(|opener| opener.downgrade());
                self.now_playing.update(cx, |view, cx| view.take_focus(window, cx));
            } else if let Some(opener) = self.now_playing_opener.take().and_then(|opener| opener.upgrade()) {
                window.focus(&opener, cx);
            }
        }
        self.playback.update(cx, |playback, cx| playback.set_video_hidden(!now_playing, cx));
        // Sign-in covers the whole window, rail and player bar included.
        let signing_in = match self.stacks.get(&self.section).and_then(|stack| stack.pushed.last()) {
            Some(Layer::SignIn(view)) if !now_playing => Some(view.clone()),
            _ => None,
        };
        let covered = now_playing || signing_in.is_some();
        let browser_full = self.browser_open && self.browser_fullscreen && !covered;
        let overlay_open = covered
            || self.drawer_open
            || self.omnibox_open
            || window.has_active_dialog(cx)
            || window.has_active_sheet(cx);
        let body = if now_playing {
            self.now_playing.clone().into_any_element()
        } else if let Some(view) = signing_in {
            view.into_any_element()
        } else {
            let main = self.render_main(rail_mode, wide, overlay_open, window, cx);
            let show_rail = rail_mode && !browser_full && (!self.browser_open || self.browser_sidebar_shown);
            h_flex()
                .size_full()
                .when(show_rail, |row| row.child(self.render_rail(expanded, rail_width, cx)))
                .child(div().flex_1().min_w_0().h_full().child(main))
                .into_any_element()
        };
        if self.browser_open && !overlay_open {
            let bounds = self.browser_bounds.get();
            if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
                self.browser.place(bounds, self.scale_factor, true);
            }
        } else {
            self.browser.hide();
        }
        let drawer = (self.drawer_open && !covered).then(|| self.render_drawer(cx));
        let root = self.shortcut_listeners(v_flex(), cx);
        root.relative()
            .size_full()
            .when(!now_playing, |shell| shell.bg(cx.theme().background))
            .child(crate::a11y::frame_marker())
            .child(div().flex_1().min_h_0().w_full().child(body))
            .map(|shell| {
                if covered || browser_full {
                    place_notifications(px(0.), window, cx);
                    shell
                } else {
                    shell.child(
                        div().relative().w_full().child(self.mini_player.clone()).child(
                            canvas(
                                |bounds, window, cx| place_notifications(bounds.size.height, window, cx),
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .size_full(),
                        ),
                    )
                }
            })
            .children(drawer)
    }
}

/// Material's snackbar margin, which the JVM app's `SnackbarHost` keeps from the window's edges.
const SNACKBAR_MARGIN: f32 = 12.;
/// Material's snackbar `ContainerMaxWidth`.
const NOTIFICATION_WIDTH: f32 = 600.;

/// Notifications sit where the JVM app's snackbar does: bottom centre, `lift` above the window's
/// bottom edge (the player bar's height while it shows).
fn place_notifications(lift: Pixels, window: &mut Window, cx: &mut App) {
    let bottom = px(SNACKBAR_MARGIN) + lift;
    let width = px(NOTIFICATION_WIDTH).min(window.viewport_size().width - px(2. * SNACKBAR_MARGIN));
    let settings = &cx.theme().notification;
    if settings.placement == Anchor::BottomCenter && settings.margins.bottom == bottom && settings.width == width {
        return;
    }
    let settings = &mut gpui_kit::component::Theme::global_mut(cx).notification;
    settings.placement = Anchor::BottomCenter;
    settings.margins.bottom = bottom;
    settings.width = width;
    window.refresh();
}

/// A page view drawn from its last frame until it notifies: the player bar's progress ticks redraw
/// the shell around it four times a second.
fn page<V: Render>(view: Entity<V>, window: &Window) -> AnyElement {
    let mut style = StyleRefinement::default();
    style.size.width = Some(relative(1.).into());
    style.size.height = Some(relative(1.).into());
    crate::a11y::cached_view(view, style, window)
}

/// Writes a setting off the UI thread, the last call's value winning; a failed write is logged, the
/// UI state stands.
pub(crate) fn persist_setting(cx: &App, key: &'static str, value: String) {
    let graph = cx.global::<AppGraph>();
    let (settings, log) = (graph.settings.clone(), graph.log.clone());
    settings.stage_raw(key, value);
    graph.tokio.spawn_blocking(move || {
        if let Err(error) = settings.commit(key) {
            log.warn(&format!("R90006 setting {key} not saved"), Some(error.as_ref()));
        }
    });
}

impl std::hash::Hash for FeedSource {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        format!("{self:?}").hash(state);
    }
}

impl Eq for FeedSource {}

fn open_search_filter(view: &Entity<FeedView>, window: &mut Window, cx: &mut App) {
    let groups = view.read(cx).filter_groups().to_vec();
    let target = view.downgrade();
    crate::search_filter::SearchFilter::open(
        groups,
        move |params, _, cx| {
            target.update(cx, |view, cx| view.apply_filter(params, cx)).ok();
        },
        window,
        cx,
    );
}

fn youtube_play_badge(width: f32, height: f32) -> Div {
    div()
        .w(px(width))
        .h(px(height))
        .rounded(px((height * 0.32).round()))
        .bg(rgb(0xFF0033))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::new(MaterialIcon::PlayArrow).size(px((height * 0.78).round())).text_color(white()))
}

fn google_g_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(white())
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size * 0.62).round()))
        .font_extrabold()
        .text_color(rgb(0x4285F4))
        .child("G")
}

fn google_wordmark() -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .child(div().text_color(rgb(0x4285F4)).child("G"))
        .child(div().text_color(rgb(0xEA4335)).child("o"))
        .child(div().text_color(rgb(0xFBBC05)).child("o"))
        .child(div().text_color(rgb(0x4285F4)).child("g"))
        .child(div().text_color(rgb(0x34A853)).child("l"))
        .child(div().text_color(rgb(0xEA4335)).child("e"))
}

fn bing_b_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(rgb(0x00809D))
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size * 0.62).round()))
        .font_extrabold()
        .text_color(white())
        .child("b")
}

fn bing_wordmark() -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .text_color(rgb(0x00809D))
        .child("Bing")
}

fn gemini_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(0x4285F4), 0.),
            linear_color_stop(rgb(0x9B72CB), 1.),
        ))
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::empty().path(crate::assets::GEMINI_ICON).size(px((size * 0.68).round())).text_color(white()))
}

fn gemini_wordmark() -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .text_color(rgb(0x6C8EEF))
        .child("Gemini")
}

fn aistudio_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(0x1A73E8), 0.),
            linear_color_stop(rgb(0x00BFA5), 1.),
        ))
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::empty().path(crate::assets::AI_STUDIO_ICON).size(px((size * 0.68).round())).text_color(white()))
}

fn aistudio_wordmark() -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .text_color(rgb(0x3B9EFF))
        .child("AI Studio")
}

fn github_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(rgb(0x24292F))
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::empty().path(crate::assets::GITHUB_ICON).size(px((size * 0.72).round())).text_color(white()))
}

fn github_wordmark(theme: &gpui_kit::component::Theme) -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .text_color(theme.foreground)
        .child("GitHub")
}

fn grok_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(rgb(0x111111))
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::empty().path(crate::assets::GROK_ICON).size(px((size * 0.72).round())).text_color(white()))
}

fn grok_wordmark(theme: &gpui_kit::component::Theme) -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .text_color(theme.foreground)
        .child("Grok")
}

fn github_copilot_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(rgb(0x6E40C9))
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            Icon::empty()
                .path(crate::assets::GITHUB_COPILOT_ICON)
                .size(px((size * 0.72).round()))
                .text_color(white()),
        )
}

fn github_copilot_wordmark(theme: &gpui_kit::component::Theme) -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .text_color(theme.foreground)
        .child("GH Copilot")
}

fn copilot_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(0x2563EB), 0.),
            linear_color_stop(rgb(0x10B981), 1.),
        ))
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::empty().path(crate::assets::COPILOT_ICON).size(px((size * 0.72).round())).text_color(white()))
}

fn copilot_wordmark() -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .text_color(rgb(0x38BDF8))
        .child("Copilot")
}

fn ytmusic_web_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(rgb(0xFF0033))
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::empty().path(crate::assets::YTMUSIC_WEB_ICON).size(px((size * 0.72).round())).text_color(white()))
}

fn ytmusic_web_wordmark(theme: &gpui_kit::component::Theme) -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .text_color(theme.foreground)
        .child("YT Music")
}

fn pinterest_badge(size: f32, theme: &gpui_kit::component::Theme) -> Div {
    div()
        .size(px(size))
        .rounded_full()
        .bg(rgb(0xE60023))
        .border_1()
        .border_color(theme.border)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(Icon::empty().path(crate::assets::PINTEREST_ICON).size(px((size * 0.72).round())).text_color(white()))
}

fn pinterest_wordmark() -> Div {
    h_flex()
        .items_center()
        .text_xs()
        .font_semibold()
        .text_color(rgb(0xE60023))
        .child("Pinterest")
}

fn tab_display_title(tab: &BrowserTab) -> String {
    let trimmed = tab.title.trim();
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    if let Ok(parsed) = url::Url::parse(&tab.url)
        && let Some(host) = parsed.host_str()
    {
        return host.strip_prefix("www.").unwrap_or(host).to_owned();
    }
    if ym_i18n::current_locale().starts_with("vi") {
        "Chrome · Tab mới".to_owned()
    } else {
        "Chrome · New Tab".to_owned()
    }
}

fn site_icon_for_url(url: &str, theme: &gpui_kit::component::Theme) -> AnyElement {
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .unwrap_or_default();
    if host == "music.youtube.com" {
        ytmusic_web_badge(15., theme).into_any_element()
    } else if host == "youtube.com" || host.ends_with(".youtube.com") || host == "youtu.be" {
        youtube_play_badge(16., 11.).into_any_element()
    } else if host.contains("pinterest.") {
        pinterest_badge(15., theme).into_any_element()
    } else if host == "gemini.google.com" {
        gemini_badge(15., theme).into_any_element()
    } else if host == "aistudio.google.com" {
        aistudio_badge(15., theme).into_any_element()
    } else if host == "google.com" || host.ends_with(".google.com") {
        google_g_badge(15., theme).into_any_element()
    } else if host.contains("bing.com") {
        bing_b_badge(15., theme).into_any_element()
    } else if host.contains("github.com") {
        if url.contains("/copilot") {
            github_copilot_badge(15., theme).into_any_element()
        } else {
            github_badge(15., theme).into_any_element()
        }
    } else if host.contains("grok.com") || host == "x.ai" {
        grok_badge(15., theme).into_any_element()
    } else if host.contains("copilot.com") {
        copilot_badge(15., theme).into_any_element()
    } else if host.is_empty() {
        Icon::empty()
            .path(crate::assets::CHROME_ICON)
            .size(px(14.))
            .text_color(rgb(0x4285F4))
            .into_any_element()
    } else {
        Icon::new(MaterialIcon::PublicOutlined)
            .size(px(14.))
            .text_color(theme.muted_foreground)
            .into_any_element()
    }
}

fn omnibox_engine_badge(engine: OmniboxEngine, theme: &gpui_kit::component::Theme) -> AnyElement {
    match engine {
        OmniboxEngine::Google => google_g_badge(20., theme).into_any_element(),
        OmniboxEngine::Bing => bing_b_badge(20., theme).into_any_element(),
        OmniboxEngine::Gemini => gemini_badge(20., theme).into_any_element(),
        OmniboxEngine::YouTube => div()
            .size(px(20.))
            .rounded_full()
            .bg(rgb(0xFF0033))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(MaterialIcon::PlayArrow).size(px(13.)).text_color(white()))
            .into_any_element(),
        OmniboxEngine::Music => div()
            .size(px(20.))
            .rounded_full()
            .bg(theme.primary)
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::new(MaterialIcon::MusicNote).size(px(13.)).text_color(theme.primary_foreground))
            .into_any_element(),
    }
}

fn omnibox_action_row(
    index: usize,
    label: SharedString,
    badge: &'static str,
    highlighted: bool,
    icon: AnyElement,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    theme: &gpui_kit::component::Theme,
) -> Stateful<Div> {
    h_flex()
        .id(("omnibox-action", index))
        .w_full()
        .h(px(38.))
        .px_3()
        .gap_3()
        .items_center()
        .cursor_pointer()
        .when(highlighted, |row| row.bg(theme.primary.opacity(0.10)))
        .hover(|style| style.bg(theme.primary.opacity(HOVER_ALPHA)))
        .on_click(on_click)
        .child(icon)
        .child(div().flex_1().min_w_0().truncate().text_sm().font_medium().child(label))
        .child(
            div()
                .px_2()
                .py(px(2.))
                .rounded_full()
                .bg(theme.secondary)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(badge),
        )
}

fn parse_web_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(trimmed.to_owned());
    }
    if lower == "localhost" || lower.starts_with("localhost:") || lower.starts_with("localhost/") {
        return Some(format!("http://{trimmed}"));
    }
    let host_port = trimmed.split(['/', '?', '#']).next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("");
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') || !host.contains('.') {
        return None;
    }
    let last = host.rsplit('.').next().unwrap_or("");
    let valid_tld = (2..=24).contains(&last.len()) && last.bytes().all(|b| b.is_ascii_alphabetic());
    let valid_ipv4 = host.split('.').count() == 4 && host.split('.').all(|part| part.parse::<u8>().is_ok());
    (valid_tld || valid_ipv4).then(|| format!("https://{trimmed}"))
}

fn is_youtube_url(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("HTTPS://"))
        .or_else(|| url.strip_prefix("HTTP://"))
        .unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    host == "youtube.com" || host == "youtu.be" || host.ends_with(".youtube.com")
}

fn unwrap_google_redirect(raw: &str) -> String {
    let trimmed = raw.trim();
    let Ok(parsed) = url::Url::parse(trimmed) else {
        return trimmed.to_owned();
    };
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let is_google = host == "google.com" || host.starts_with("www.google.") || host.ends_with(".google.com");
    if is_google && parsed.path() == "/url" {
        for (key, value) in parsed.query_pairs() {
            if (key == "q" || key == "url")
                && (value.starts_with("http://") || value.starts_with("https://"))
            {
                return value.into_owned();
            }
        }
    }
    trimmed.to_owned()
}

fn is_valid_yt_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn extract_youtube_video_id(raw: &str) -> Option<String> {
    let unwrapped = unwrap_google_redirect(raw);
    let parsed = url::Url::parse(&unwrapped).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let segments: Vec<&str> = parsed.path_segments()?.filter(|segment| !segment.is_empty()).collect();
    let candidate = if host == "youtu.be" {
        segments.first().copied().map(str::to_owned)
    } else if host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com")
    {
        match segments.first().copied() {
            Some("watch") => parsed
                .query_pairs()
                .find(|(key, _)| key == "v")
                .map(|(_, value)| value.into_owned()),
            Some("shorts" | "live" | "embed" | "v") => segments.get(1).copied().map(str::to_owned),
            _ => None,
        }
    } else {
        None
    };
    candidate.filter(|id| is_valid_yt_video_id(id))
}

fn clean_browser_media_title(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_suffix(" - YouTube Music")
        .or_else(|| trimmed.strip_suffix(" - YouTube"))
        .unwrap_or(trimmed)
        .trim();
    if stripped.is_empty() { fallback.to_owned() } else { stripped.to_owned() }
}

pub(crate) fn with_mirrored_gaia_cookies(mut cookies: Vec<ym_signin::SessionCookie>) -> Vec<ym_signin::SessionCookie> {
    const GAIA_SHARED: &[&str] = &[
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
    let mut yt_names = std::collections::HashSet::<String>::new();
    let mut google_names = std::collections::HashSet::<String>::new();
    for c in &cookies {
        let dom = c.domain.trim().trim_start_matches('.').to_ascii_lowercase();
        if dom == "youtube.com" || dom.ends_with(".youtube.com") {
            yt_names.insert(c.name.clone());
        } else if dom == "google.com" || dom.ends_with(".google.com") {
            google_names.insert(c.name.clone());
        }
    }
    let mut additions = Vec::new();
    let mut mirrored = std::collections::HashSet::<(String, &'static str)>::new();
    for c in &cookies {
        if c.value.is_empty() || !GAIA_SHARED.contains(&c.name.as_str()) {
            continue;
        }
        let dom = c.domain.trim().trim_start_matches('.').to_ascii_lowercase();
        let target = if (dom == "google.com" || dom.ends_with(".google.com")) && !yt_names.contains(&c.name) {
            Some("youtube.com")
        } else if (dom == "youtube.com" || dom.ends_with(".youtube.com")) && !google_names.contains(&c.name) {
            Some("google.com")
        } else {
            None
        };
        if let Some(target_domain) = target && mirrored.insert((c.name.clone(), target_domain)) {
            additions.push(ym_signin::SessionCookie {
                name: c.name.clone(),
                value: c.value.clone(),
                domain: target_domain.to_owned(),
                path: "/".to_owned(),
                secure: c.secure || c.name.starts_with("__Secure-"),
                http_only: c.http_only,
                expires_at: c.expires_at,
            });
        }
    }
    cookies.extend(additions);
    cookies
}

pub(crate) fn browser_cookie_signature(cookies: &[ym_signin::SessionCookie]) -> u64 {
    use std::hash::{Hash, Hasher};

    let mut entries: Vec<(&str, &str, &str)> = cookies
        .iter()
        .map(|c| (c.domain.trim_start_matches('.'), c.name.as_str(), c.value.as_str()))
        .collect();
    entries.sort_unstable();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    entries.hash(&mut hasher);
    hasher.finish()
}

fn same_auth_identity(existing: &[ym_engine::StoredCookie], captured: &[ym_signin::SessionCookie]) -> bool {
    for key in ["SAPISID", "SID", "__Secure-1PAPISID", "__Secure-3PAPISID", "LOGIN_INFO"] {
        let old = existing.iter().find(|c| c.name == key && !c.value.is_empty()).map(|c| c.value.as_str());
        let new = captured.iter().find(|c| c.name == key && !c.value.is_empty()).map(|c| c.value.as_str());
        if let (Some(a), Some(b)) = (old, new) {
            return a == b;
        }
    }
    true
}
