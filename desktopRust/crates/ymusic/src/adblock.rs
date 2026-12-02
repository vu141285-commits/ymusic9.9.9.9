//! Built-in ad & tracker blocker for the embedded browser (navigation filter, popup guard,
//! network request interception, AdGuard-style cosmetic CSS hiding, URL tracking cleanup,
//! and stealth YouTube ad skipping).

/// Hosts that must never be blocked (Google auth, reCAPTCHA, fonts, YouTube core/media, AdGuard).
const SAFE_HOSTS: &[&str] = &[
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtu.be",
    "google.com",
    "www.google.com",
    "accounts.google.com",
    "apis.google.com",
    "play.google.com",
    "gemini.google.com",
    "aistudio.google.com",
    "generativelanguage.googleapis.com",
    "lh3.googleusercontent.com",
    "ogs.google.com",
    "ssl.gstatic.com",
    "www.gstatic.com",
    "fonts.googleapis.com",
    "fonts.gstatic.com",
    "ajax.googleapis.com",
    "www.recaptcha.net",
    "googlevideo.com",
    "i.ytimg.com",
    "yt3.ggpht.com",
    "github.com",
    "gist.github.com",
    "raw.githubusercontent.com",
    "avatars.githubusercontent.com",
    "github.githubassets.com",
    "login.microsoftonline.com",
    "login.live.com",
    "appleid.apple.com",
    "pinterest.com",
    "www.pinterest.com",
    "pinimg.com",
    "grok.com",
    "copilot.com",
    "copilot.microsoft.com",
    "adguard.com",
    "www.adguard.com",
    "agrd.io",
];

/// Known global & Vietnamese ad / tracker / analytics / popunder domains
/// (applied outside YouTube to avoid ToS walls).
const AD_DOMAINS: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "adservice.google.com",
    "2mdn.net",
    "amazon-adsystem.com",
    "taboola.com",
    "outbrain.com",
    "mgid.com",
    "criteo.com",
    "criteo.net",
    "pubmatic.com",
    "rubiconproject.com",
    "openx.net",
    "adnxs.com",
    "casalemedia.com",
    "adsafeprotected.com",
    "moatads.com",
    "scorecardresearch.com",
    "quantserve.com",
    "popads.net",
    "popcash.net",
    "propellerads.com",
    "propellerclick.com",
    "adsterra.com",
    "highperformanceformat.com",
    "profitablecpmrate.com",
    "exoclick.com",
    "juicyads.com",
    "trafficjunky.net",
    "trafficjunky.com",
    "revcontent.com",
    "smartadserver.com",
    "adform.net",
    "bidswitch.net",
    "sharethrough.com",
    "teads.tv",
    "spotxchange.com",
    "springserve.com",
    "indexww.com",
    "lijit.com",
    "mediavine.com",
    "adthrive.com",
    "ezoic.net",
    "monumetric.com",
    "carbonads.net",
    "buysellads.com",
    "zedo.com",
    "adroll.com",
    "advertising.com",
    "yandexadexchange.net",
    "mc.yandex.ru",
    "yieldmo.com",
    "connatix.com",
    "gumgum.com",
    "triplelift.com",
    "33across.com",
    "smaato.com",
    "smaato.net",
    "inmobi.com",
    "vungle.com",
    "chartbeat.com",
    "hotjar.com",
    "clarity.ms",
    "mixpanel.com",
    "amplitude.com",
    "segment.com",
    "branch.io",
    "appsflyer.com",
    "adjust.com",
    "admicro.vn",
    "eclick.vn",
    "ants.vn",
    "ambient-platform.com",
    "polyad.net",
    "adnetwork.vn",
    "blueserving.com",
    "novanet.vn",
    "ureport.vn",
    "adx.kul.vn",
];

const AD_PATH_MARKERS: &[&str] = &[
    "/ads/ga-audiences",
    "/adservice/",
    "/doubleclick/",
    "/pagead/",
    "/gampad/",
    "/pcs/activeview",
    "/ptracking",
    "/ad_status",
    "/get_midroll_info",
];

pub fn is_ad_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let after_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .or_else(|| lower.strip_prefix("//"));
    let Some(rest) = after_scheme else {
        return false;
    };
    let (host_port, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let host = host_port.split(':').next().unwrap_or("");
    if host.is_empty() || matches_any_domain(host, SAFE_HOSTS) {
        return false;
    }
    if host.starts_with("adservice.google.") || matches_any_domain(host, AD_DOMAINS) {
        return true;
    }
    AD_PATH_MARKERS.iter().any(|marker| path_and_query.contains(marker))
}

fn matches_any_domain(host: &str, list: &[&str]) -> bool {
    list.iter().any(|domain| {
        host == *domain
            || host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

/// Generates the document-start JavaScript payload initialized with `enabled`.
pub fn build_init_script(enabled: bool) -> String {
    format!(
        "window.__ymAdBlockEnabled = {};\n{}",
        if enabled { "true" } else { "false" },
        ADBLOCK_SCRIPT
    )
}

const ADBLOCK_SCRIPT: &str = r##"(() => {
  if (window.__ymAdBlockInstalled) return;
  window.__ymAdBlockInstalled = true;

  if (typeof window.__ymAdBlockEnabled !== 'boolean') {
    window.__ymAdBlockEnabled = true;
  }

  const isYtHost = /(^|\.)youtube\.com$|(^|\.)youtu\.be$/i.test(window.location.hostname || '');

  const SAFE_HOSTS = [
    'youtube.com', 'www.youtube.com', 'm.youtube.com', 'music.youtube.com', 'youtu.be',
    'google.com', 'www.google.com',
    'accounts.google.com', 'apis.google.com', 'play.google.com',
    'gemini.google.com', 'aistudio.google.com', 'generativelanguage.googleapis.com',
    'lh3.googleusercontent.com', 'ogs.google.com',
    'ssl.gstatic.com', 'www.gstatic.com',
    'fonts.googleapis.com', 'fonts.gstatic.com', 'ajax.googleapis.com',
    'www.recaptcha.net', 'googlevideo.com', 'i.ytimg.com', 'yt3.ggpht.com',
    'github.com', 'gist.github.com', 'raw.githubusercontent.com',
    'avatars.githubusercontent.com', 'github.githubassets.com',
    'login.microsoftonline.com', 'login.live.com', 'appleid.apple.com',
    'pinterest.com', 'www.pinterest.com', 'pinimg.com',
    'grok.com', 'copilot.com', 'copilot.microsoft.com',
    'adguard.com', 'www.adguard.com', 'agrd.io'
  ];

  const AD_DOMAINS = [
    'doubleclick.net', 'googlesyndication.com', 'googleadservices.com', 'adservice.google.com',
    '2mdn.net', 'amazon-adsystem.com', 'taboola.com', 'outbrain.com',
    'mgid.com', 'criteo.com', 'criteo.net', 'pubmatic.com', 'rubiconproject.com',
    'openx.net', 'adnxs.com', 'casalemedia.com', 'adsafeprotected.com', 'moatads.com',
    'scorecardresearch.com', 'quantserve.com', 'popads.net', 'popcash.net',
    'propellerads.com', 'propellerclick.com', 'adsterra.com', 'highperformanceformat.com',
    'profitablecpmrate.com', 'exoclick.com', 'juicyads.com', 'trafficjunky.net',
    'trafficjunky.com', 'revcontent.com', 'smartadserver.com', 'adform.net',
    'bidswitch.net', 'sharethrough.com', 'teads.tv', 'spotxchange.com', 'springserve.com',
    'indexww.com', 'lijit.com', 'mediavine.com', 'adthrive.com', 'ezoic.net',
    'monumetric.com', 'carbonads.net', 'buysellads.com', 'zedo.com', 'adroll.com',
    'advertising.com', 'yandexadexchange.net', 'mc.yandex.ru',
    'yieldmo.com', 'connatix.com', 'gumgum.com', 'triplelift.com', '33across.com',
    'smaato.com', 'smaato.net', 'inmobi.com', 'vungle.com',
    'chartbeat.com', 'hotjar.com', 'clarity.ms', 'mixpanel.com', 'amplitude.com',
    'segment.com', 'branch.io', 'appsflyer.com', 'adjust.com',
    'admicro.vn', 'eclick.vn', 'ants.vn', 'ambient-platform.com', 'polyad.net',
    'adnetwork.vn', 'blueserving.com', 'novanet.vn', 'ureport.vn', 'adx.kul.vn'
  ];

  const AD_PATHS = [
    '/ads/ga-audiences', '/adservice/', '/doubleclick/',
    '/pagead/', '/gampad/', '/pcs/activeview', '/ptracking', '/ad_status', '/get_midroll_info'
  ];

  const TRACKING_PARAMS = new Set([
    'fbclid', 'gclid', 'gclsrc', 'dclid', 'wbraid', 'gbraid',
    'msclkid', 'yclid', 'twclid', 'igshid', 'mc_cid', 'mc_eid',
    '_hsenc', '_hsmi', 'mkt_tok', 'vero_id', 'ref_src', 'ref_url'
  ]);

  const CSS_RULES = `
    ins.adsbygoogle,
    [id^="google_ads_iframe"],
    [id^="div-gpt-ad"],
    .adsbygoogle,
    [id^="taboola-"],
    .trc_rbox_outer,
    .OUTBRAIN,
    .ob-widget,
    .mgbox,
    [id^="admzone"],
    .adm-ads,
    .eclick-ads,
    .adfox,
    .ad-banner,
    .ad_banner,
    .ads-box,
    .ads_box,
    [data-ad-slot],
    [data-ad-client],
    [data-google-query-id],
    [aria-label="Advertisement"],
    [aria-label="Qu\u1ea3ng c\u00e1o"],
    [aria-label="T\u00e0i tr\u1ee3"],
    [aria-label="Sponsored"] {
      display: none !important;
      visibility: hidden !important;
      height: 0 !important;
      min-height: 0 !important;
      pointer-events: none !important;
    }
  `;

  let lastReportAt = 0;
  function reportBlocked() {
    const now = Date.now();
    if (now - lastReportAt < 250) return;
    lastReportAt = now;
    try {
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        window.ipc.postMessage('adblocked');
      }
    } catch (_) {}
  }

  function hostMatches(host, list) {
    for (let i = 0; i < list.length; i++) {
      const d = list[i];
      if (host === d || host.endsWith('.' + d)) return true;
    }
    return false;
  }

  function stripTrackingParams(raw) {
    if (!raw || typeof raw !== 'string') return raw;
    try {
      const u = new URL(raw, window.location.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return raw;
      if (hostMatches(u.hostname.toLowerCase(), SAFE_HOSTS)) return raw;
      let changed = false;
      for (const key of Array.from(u.searchParams.keys())) {
        const lower = key.toLowerCase();
        if (lower.startsWith('utm_') || TRACKING_PARAMS.has(lower)) {
          u.searchParams.delete(key);
          changed = true;
        }
      }
      return changed ? u.toString() : raw;
    } catch (_) {
      return raw;
    }
  }

  function isAuthPopupUrl(raw) {
    if (!raw || typeof raw !== 'string') return false;
    try {
      const u = new URL(raw, window.location.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
      const host = u.hostname.toLowerCase();
      const path = (u.pathname + u.search).toLowerCase();
      if (
        host === 'accounts.google.com' ||
        host.startsWith('accounts.google.') ||
        host === 'accounts.youtube.com' ||
        host === 'appleid.apple.com' ||
        host === 'login.microsoftonline.com' ||
        host === 'login.live.com' ||
        host === 'accounts.x.ai' ||
        host.endsWith('.auth0.com') ||
        (host === 'github.com' && (path.startsWith('/login') || path.startsWith('/sessions')))
      ) {
        return true;
      }
      return (
        path.includes('/oauth') ||
        path.includes('/gsi/') ||
        path.includes('/signin') ||
        path.includes('/login')
      );
    } catch (_) {
      return false;
    }
  }

  function isAdUrl(raw) {
    if (!raw || typeof raw !== 'string') return false;
    try {
      const u = new URL(raw, window.location.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
      const host = u.hostname.toLowerCase();
      if (!host || hostMatches(host, SAFE_HOSTS)) return false;
      if (host.startsWith('adservice.google.') || hostMatches(host, AD_DOMAINS)) return true;
      const fullPath = (u.pathname + u.search).toLowerCase();
      for (let i = 0; i < AD_PATHS.length; i++) {
        if (fullPath.includes(AD_PATHS[i])) return true;
      }
    } catch (_) {}
    return false;
  }

  let styleEl = null;
  function syncStyle() {
    if (isYtHost) return;
    if (!document.documentElement) return;
    if (!styleEl) {
      styleEl = document.createElement('style');
      styleEl.id = '__ym_adblock_css';
      styleEl.textContent = CSS_RULES;
      (document.head || document.documentElement).appendChild(styleEl);
    }
    styleEl.disabled = !window.__ymAdBlockEnabled;
  }

  window.__ymAdBlockSet = function(enabled) {
    window.__ymAdBlockEnabled = !!enabled;
    syncStyle();
  };

  if (!isYtHost) {
    if (document.head || document.documentElement) {
      syncStyle();
    } else {
      document.addEventListener('DOMContentLoaded', syncStyle, { once: true });
    }

    // Intercept fetch requests to ad networks & tracking endpoints on non-YouTube pages.
    try {
      const origFetch = window.fetch;
      if (typeof origFetch === 'function') {
        window.fetch = function(input, init) {
          if (window.__ymAdBlockEnabled) {
            const url = typeof input === 'string' ? input : (input && input.url ? input.url : '');
            if (isAdUrl(url)) {
              reportBlocked();
              return Promise.resolve(new Response('{}', {
                status: 200,
                headers: { 'Content-Type': 'application/json' }
              }));
            }
          }
          return origFetch.call(this, input, init);
        };
      }
    } catch (_) {}

    // Intercept XMLHttpRequest calls to ad domains on non-YouTube pages.
    try {
      const origOpen = XMLHttpRequest.prototype.open;
      const origSend = XMLHttpRequest.prototype.send;
      XMLHttpRequest.prototype.open = function(method, url) {
        this.__ymAdBlocked = window.__ymAdBlockEnabled && isAdUrl(String(url || ''));
        return origOpen.apply(this, arguments);
      };
      XMLHttpRequest.prototype.send = function() {
        if (this.__ymAdBlocked) {
          reportBlocked();
          try {
            Object.defineProperty(this, 'readyState', { value: 4, configurable: true });
            Object.defineProperty(this, 'status', { value: 200, configurable: true });
            Object.defineProperty(this, 'responseText', { value: '{}', configurable: true });
            Object.defineProperty(this, 'response', { value: '{}', configurable: true });
          } catch (_) {}
          setTimeout(() => {
            try {
              this.dispatchEvent(new Event('readystatechange'));
              this.dispatchEvent(new Event('load'));
              this.dispatchEvent(new Event('loadend'));
            } catch (_) {}
          }, 0);
          return;
        }
        return origSend.apply(this, arguments);
      };
    } catch (_) {}

    for (const Ctor of [window.HTMLScriptElement, window.HTMLIFrameElement]) {
      try {
        if (!Ctor) continue;
        const desc = Object.getOwnPropertyDescriptor(Ctor.prototype, 'src');
        if (desc && desc.set) {
          Object.defineProperty(Ctor.prototype, 'src', {
            configurable: true,
            enumerable: true,
            get: desc.get,
            set(val) {
              if (window.__ymAdBlockEnabled && isAdUrl(String(val || ''))) {
                reportBlocked();
                return;
              }
              desc.set.call(this, val);
            }
          });
        }
      } catch (_) {}
    }

    const observer = new MutationObserver((mutations) => {
      if (!window.__ymAdBlockEnabled) return;
      syncStyle();
      for (let i = 0; i < mutations.length; i++) {
        const added = mutations[i].addedNodes;
        for (let j = 0; j < added.length; j++) {
          const node = added[j];
          if (!node || node.nodeType !== 1) continue;
          const tag = node.tagName;
          if ((tag === 'SCRIPT' || tag === 'IFRAME') && node.src && isAdUrl(node.src)) {
            node.removeAttribute('src');
            node.remove();
            reportBlocked();
          }
        }
      }
    });

    if (document.documentElement) {
      observer.observe(document.documentElement, { childList: true, subtree: true });
    } else {
      document.addEventListener('DOMContentLoaded', () => {
        syncStyle();
        if (document.documentElement) {
          observer.observe(document.documentElement, { childList: true, subtree: true });
        }
      }, { once: true });
    }
  }

  // Intercept popups on all pages while always allowing OAuth / login popups and cleaning tracking params.
  try {
    const origWindowOpen = window.open;
    window.open = function(url, name, features) {
      if (window.__ymAdBlockEnabled) {
        const target = url ? stripTrackingParams(String(url)) : '';
        const isSizedPopup = typeof features === 'string' && /(width|height|left|top|popup)/i.test(features);
        if (isAuthPopupUrl(target)) {
          return origWindowOpen.call(this, target, name, features);
        }
        if (((!target || target === 'about:blank') && !isSizedPopup) || (!isYtHost && isAdUrl(target))) {
          reportBlocked();
          return null;
        }
        return origWindowOpen.call(this, target, name, features);
      }
      return origWindowOpen.apply(this, arguments);
    };
  } catch (_) {}

  // AdGuard-stealth YouTube playback ad skipper: never blocks bait/telemetry network calls or hides bait DOM.
  let savedMuteState = null;
  let savedRate = null;
  let countedCurrentAd = false;
  function tickYouTubeAds() {
    if (!window.__ymAdBlockEnabled || !isYtHost) return;
    const player = document.querySelector('#movie_player');
    if (!player) return;
    const video = player.querySelector('video');
    const showing = player.classList.contains('ad-showing') || player.classList.contains('ad-interrupting');
    if (showing && video) {
      if (savedMuteState === null) savedMuteState = video.muted;
      if (savedRate === null) {
        savedRate = video.playbackRate > 0 && video.playbackRate < 4 ? video.playbackRate : 1;
      }
      video.muted = true;
      try { video.playbackRate = 16; } catch (_) {}
      const skipBtn = document.querySelector(
        '.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern, button.ytp-ad-skip-button-modern, .ytp-ad-overlay-close-button'
      );
      if (skipBtn) skipBtn.click();
      if (!countedCurrentAd) {
        countedCurrentAd = true;
        reportBlocked();
      }
    } else if (!showing) {
      countedCurrentAd = false;
      if (video && savedMuteState !== null) {
        video.muted = savedMuteState;
        savedMuteState = null;
      }
      if (video && savedRate !== null) {
        try { video.playbackRate = savedRate; } catch (_) {}
        savedRate = null;
      }
    }
  }

  if (isYtHost) {
    setInterval(tickYouTubeAds, 250);
  }
})();
"##;