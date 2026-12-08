//! Built-in AdGuard-grade ad & tracker blocker for the embedded browser
//! (AdGuard Base + Tracking + Mobile + URL Tracking + Popups + Annoyances + ABPVN Vietnamese,
//! navigation & popup guard, fetch/XHR/sendBeacon/DOM interception, cosmetic CSS hiding,
//! and official AdGuard YouTube stealth scriptlets).

use std::collections::HashSet;
use std::sync::OnceLock;

/// Hosts that must never be blocked as domains (Google auth, reCAPTCHA, fonts, YouTube core/media, OAuth).
const SAFE_HOSTS: &[&str] = &[
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
    "youtu.be",
    "youtube-nocookie.com",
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
    "zalo.me",
    "facebook.com",
    "instagram.com",
    "tiktok.com",
];

const AD_PATH_MARKERS: &[&str] = &[
    "/ads/ga-audiences",
    "/adservice/",
    "/doubleclick/",
    "/pagead/js/",
    "/pagead/id",
    "/gpt/pubads",
    "/pubads_impl",
    "/prebid",
    "/vast.xml",
    "/vmap.xml",
    "/popunder",
    "/popunder7.",
    "/adserver/",
    "/banner_ads/",
    "/banner-ads.",
    "/ads/popup_",
    "/admicro",
    "/eclick/",
    "/adtima",
    "/blueserving.",
    "/polyad.",
    "/quangcao.",
    "/script/oneads.js",
    "/storage.adpia.vn",
    "/siropu/am/core.min.js",
    "/assets/js/vast.js",
    "/jwplayer/vast.js",
    "/player/vast.js",
    "/disable-devtool.min.js",
];

const ADGUARD_UNIVERSAL_DOMAINS_RAW: &str = include_str!("adguard_domains.txt");
const ADGUARD_FAST_DOMAINS_RAW: &str = include_str!("adguard_fast_domains.txt");
const ADGUARD_THIRD_PARTY_DOMAINS_RAW: &str = include_str!("adguard_third_party_domains.txt");

static ADGUARD_DOMAIN_SET: OnceLock<HashSet<&'static str>> = OnceLock::new();

fn adguard_domains() -> &'static HashSet<&'static str> {
    ADGUARD_DOMAIN_SET.get_or_init(|| {
        ADGUARD_UNIVERSAL_DOMAINS_RAW
            .lines()
            .chain(ADGUARD_THIRD_PARTY_DOMAINS_RAW.lines())
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect()
    })
}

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
    if host.is_empty() {
        return false;
    }
    // AdGuard YouTube anti-adblock bait rule: allow `static.doubleclick.net/instream/ad_status.js`.
    if host == "static.doubleclick.net" && path_and_query.starts_with("/instream/ad_status.js") {
        return false;
    }
    if matches_any_domain(host, SAFE_HOSTS) {
        return false;
    }
    if host.starts_with("adservice.google.") || matches_domain_set(host, adguard_domains()) {
        return true;
    }
    AD_PATH_MARKERS.iter().any(|marker| path_and_query.contains(marker))
}

fn matches_domain_set(host: &str, set: &HashSet<&str>) -> bool {
    let mut candidate = host;
    loop {
        if set.contains(candidate) {
            return true;
        }
        let Some((_, rest)) = candidate.split_once('.') else {
            return false;
        };
        candidate = rest;
    }
}

fn matches_any_domain(host: &str, list: &[&str]) -> bool {
    list.iter().any(|domain| {
        host == *domain
            || host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

fn encode_js_string_array(items: &[&str]) -> String {
    serde_json::to_string(items).unwrap_or_else(|_| "[]".to_owned())
}

fn encode_js_string(raw: &str) -> String {
    serde_json::to_string(raw).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Generates the document-start JavaScript payload initialized with `enabled`.
pub fn build_init_script(enabled: bool) -> String {
    let safe_hosts_js = encode_js_string_array(SAFE_HOSTS);
    let fast_domains_js = encode_js_string(ADGUARD_FAST_DOMAINS_RAW);
    let third_party_domains_js = encode_js_string(ADGUARD_THIRD_PARTY_DOMAINS_RAW);
    let ad_paths_js = encode_js_string_array(AD_PATH_MARKERS);
    ADBLOCK_SCRIPT_TEMPLATE
        .replace("__YM_ADBLOCK_ENABLED__", if enabled { "true" } else { "false" })
        .replace("__YM_SAFE_HOSTS__", &safe_hosts_js)
        .replace("__YM_FAST_DOMAINS_STR__", &fast_domains_js)
        .replace("__YM_THIRD_PARTY_STR__", &third_party_domains_js)
        .replace("__YM_AD_PATHS__", &ad_paths_js)
}

const ADBLOCK_SCRIPT_TEMPLATE: &str = r####"(() => {
  if (window.__ymAdBlockInstalled) return;
  window.__ymAdBlockInstalled = true;

  window.__ymAdBlockEnabled = __YM_ADBLOCK_ENABLED__;

  const topHost = (window.location.hostname || '').toLowerCase();
  const isYtHost = /(^|\.)youtube\.com$|(^|\.)youtu\.be$|(^|\.)youtube-nocookie\.com$/i.test(topHost);
  const SAFE_HOSTS = __YM_SAFE_HOSTS__;
  const FAST_DOMAIN_SET = new Set((__YM_FAST_DOMAINS_STR__).split('\n').filter(Boolean));
  const THIRD_PARTY_DOMAIN_SET = new Set((__YM_THIRD_PARTY_STR__).split('\n').filter(Boolean));
  const AD_PATHS = __YM_AD_PATHS__;
  const YT_AD_PATHS = [
    '/api/stats/ads',
    '/pagead/interaction',
    '/pagead/adview',
    '/pagead/conversion',
    '/ptracking',
    '/get_midroll_info',
    '/youtubei/v1/player/ad_break'
  ];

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
    .admzone,
    .adm-ads,
    .adm-banner,
    .eclick-ads,
    [id^="eclick"],
    .ants-ads,
    [id^="ants-"],
    .adtima-ads,
    .polyad-banner,
    [data-ad-slot],
    [data-ad-unit],
    [data-google-query-id],
    [id*="AdSense"],
    .ad-banner,
    .ad-container,
    .ad-wrapper,
    .ads-wrapper,
    .banner-ads,
    .floating-ad,
    .sticky-ad,
    .popup-ads,
    .sponsored-content,
    amp-ad,
    amp-embed[type="taboola"],
    iframe[src*="doubleclick"],
    iframe[src*="googlesyndication"],
    iframe[src*="admicro"],
    iframe[src*="eclick"],
    iframe[src*="adtima"],
    iframe[src*="mgid"],
    iframe[src*="taboola"],
    iframe[src*="outbrain"],
    [aria-label="Advertisement"],
    [aria-label="Qu\u1ea3ng c\u00e1o"] {
      display: none !important;
      visibility: hidden !important;
      height: 0 !important;
      min-height: 0 !important;
      pointer-events: none !important;
    }
  `;

  const YT_CSS_RULES = `
    ytd-ad-slot-renderer,
    ytd-in-feed-ad-layout-renderer,
    ytd-banner-promo-renderer,
    ytd-statement-banner-renderer,
    ytd-video-masthead-ad-v3-renderer,
    ytd-primetime-promo-renderer,
    ytd-player-legacy-desktop-watch-ads-renderer,
    ytd-promoted-video-renderer,
    ytd-rich-item-renderer:has(> #content > ytd-ad-slot-renderer),
    ytd-rich-section-renderer:has(ytd-ad-slot-renderer),
    ytd-item-section-renderer:has(> #contents > ytd-ad-slot-renderer),
    #masthead-ad,
    #player-ads,
    #companion,
    #offer-module,
    ytd-action-companion-ad-renderer,
    ytd-companion-slot-renderer,
    ytd-promoted-sparkles-web-renderer,
    ytd-promoted-sparkles-text-search-renderer,
    ytd-display-ad-renderer,
    ytd-compact-promoted-video-renderer,
    ytd-merch-shelf-renderer,
    ytmusic-mealbar-promo-renderer,
    yt-mealbar-promo-renderer,
    ytm-promoted-sparkles-web-renderer,
    ytm-companion-ad-renderer,
    ad-slot-renderer,
    ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"],
    .ytp-ad-module,
    .ytp-ad-overlay-slot,
    .ytp-ad-overlay-container,
    .ytp-ad-image-overlay,
    .ytp-ad-text-overlay,
    .ytp-ad-action-interstitial,
    .ytp-ad-player-overlay,
    .ytp-ad-player-overlay-layout,
    ytd-enforcement-message-view-model,
    tp-yt-paper-dialog:has(ytd-enforcement-message-view-model) {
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
    if (now - lastReportAt < 180) return;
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

  function hostInSet(host, set) {
    let cur = host;
    while (cur) {
      if (set.has(cur)) return true;
      const dot = cur.indexOf('.');
      if (dot < 0) break;
      cur = cur.slice(dot + 1);
    }
    return false;
  }

  function isThirdPartyHost(host) {
    if (!topHost || !host) return false;
    return host !== topHost && !host.endsWith('.' + topHost) && !topHost.endsWith('.' + host);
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

  function isYtAdNetworkUrl(u) {
    const host = u.hostname.toLowerCase();
    const path = (u.pathname + u.search).toLowerCase();
    // Bait rule from AdGuard Base filter: never block ad_status.js on YouTube.
    if (host === 'static.doubleclick.net' && path.startsWith('/instream/ad_status.js')) {
      return false;
    }
    if (
      host.endsWith('.doubleclick.net') ||
      host === 'doubleclick.net' ||
      host.endsWith('.googlesyndication.com') ||
      host === 'googlesyndication.com' ||
      host.endsWith('.googleadservices.com') ||
      host === 'googleadservices.com' ||
      host.startsWith('adservice.google.')
    ) {
      return true;
    }
    if (host === 'youtube.com' || host.endsWith('.youtube.com')) {
      for (let i = 0; i < YT_AD_PATHS.length; i++) {
        if (path.includes(YT_AD_PATHS[i])) return true;
      }
    }
    return false;
  }

  function isAdUrl(raw) {
    if (!raw || typeof raw !== 'string') return false;
    try {
      const u = new URL(raw, window.location.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return false;
      const host = u.hostname.toLowerCase();
      const fullPath = (u.pathname + u.search).toLowerCase();
      if (host === 'static.doubleclick.net' && fullPath.startsWith('/instream/ad_status.js')) {
        return false;
      }
      if (!host || hostMatches(host, SAFE_HOSTS)) return false;
      if (host.startsWith('adservice.google.') || hostInSet(host, FAST_DOMAIN_SET)) return true;
      if (isThirdPartyHost(host) && hostInSet(host, THIRD_PARTY_DOMAIN_SET)) return true;
      for (let i = 0; i < AD_PATHS.length; i++) {
        if (fullPath.includes(AD_PATHS[i])) return true;
      }
    } catch (_) {}
    return false;
  }

  let styleEl = null;
  function syncStyle() {
    const parent = document.head || document.documentElement;
    if (!parent) return;
    if (!styleEl || !styleEl.isConnected) {
      styleEl = document.getElementById('__ym_adblock_css') || document.createElement('style');
      styleEl.id = '__ym_adblock_css';
      styleEl.textContent = isYtHost ? YT_CSS_RULES : CSS_RULES;
      parent.appendChild(styleEl);
    }
    styleEl.disabled = !window.__ymAdBlockEnabled;
  }

  window.__ymAdBlockSet = function(enabled) {
    window.__ymAdBlockEnabled = !!enabled;
    syncStyle();
  };

  if (document.head || document.documentElement) {
    syncStyle();
  }
  document.addEventListener('DOMContentLoaded', syncStyle, { once: true });

  if (!isYtHost) {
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

    // Intercept navigator.sendBeacon tracking calls.
    try {
      if (navigator && typeof navigator.sendBeacon === 'function') {
        const origBeacon = navigator.sendBeacon.bind(navigator);
        navigator.sendBeacon = function(url, data) {
          if (window.__ymAdBlockEnabled && isAdUrl(String(url || ''))) {
            reportBlocked();
            return true;
          }
          return origBeacon(url, data);
        };
      }
    } catch (_) {}

    for (const Ctor of [window.HTMLScriptElement, window.HTMLIFrameElement, window.HTMLImageElement]) {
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

    try {
      const origSetAttr = Element.prototype.setAttribute;
      Element.prototype.setAttribute = function(name, value) {
        if (window.__ymAdBlockEnabled && typeof name === 'string') {
          const attr = name.toLowerCase();
          if (attr === 'src' || attr === 'data-src') {
            const tag = this.tagName;
            if ((tag === 'SCRIPT' || tag === 'IFRAME' || tag === 'IMG' || tag === 'SOURCE') && isAdUrl(String(value || ''))) {
              reportBlocked();
              return;
            }
          } else if (attr === 'href' && this.tagName === 'LINK') {
            const rel = (this.getAttribute('rel') || '').toLowerCase();
            if ((rel.includes('preload') || rel.includes('prefetch') || rel.includes('stylesheet')) && isAdUrl(String(value || ''))) {
              reportBlocked();
              return;
            }
          }
        }
        return origSetAttr.apply(this, arguments);
      };
    } catch (_) {}

    // Block click-hijacking links pointing directly to ad/popunder domains.
    try {
      document.addEventListener('click', (ev) => {
        if (!window.__ymAdBlockEnabled) return;
        const anchor = ev.target && ev.target.closest ? ev.target.closest('a[href]') : null;
        if (!anchor) return;
        const href = anchor.getAttribute('href') || '';
        if (href && isAdUrl(href)) {
          ev.preventDefault();
          ev.stopPropagation();
          reportBlocked();
        }
      }, true);
    } catch (_) {}

    const observer = new MutationObserver((mutations) => {
      if (!window.__ymAdBlockEnabled) return;
      syncStyle();
      for (let i = 0; i < mutations.length; i++) {
        const added = mutations[i].addedNodes;
        for (let j = 0; j < added.length; j++) {
          const node = added[j];
          if (!node || node.nodeType !== 1) continue;
          const tag = node.tagName;
          if ((tag === 'SCRIPT' || tag === 'IFRAME' || tag === 'IMG') && node.src && isAdUrl(node.src)) {
            node.removeAttribute('src');
            if (tag !== 'IMG') node.remove();
            reportBlocked();
          } else if (tag === 'INS' && node.classList && node.classList.contains('adsbygoogle')) {
            node.remove();
            reportBlocked();
          } else if (node.id && (node.id.startsWith('admzone') || node.id.startsWith('div-gpt-ad'))) {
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

  // Intercept popups on all pages while always allowing OAuth / login popups.
  try {
    const origWindowOpen = window.open;
    window.open = function(url, name, features) {
      if (window.__ymAdBlockEnabled) {
        const target = url ? String(url) : '';
        const isSizedPopup = typeof features === 'string' && /(width|height|left|top|popup)/i.test(features);
        if (isAuthPopupUrl(target)) {
          return origWindowOpen.apply(this, arguments);
        }
        if (((!target || target === 'about:blank') && !isSizedPopup) || isAdUrl(target)) {
          reportBlocked();
          return null;
        }
      }
      return origWindowOpen.apply(this, arguments);
    };
  } catch (_) {}

  // Official AdGuard YouTube stealth ad blocker + JSON pruner + SSAP/in-player skipper.
  if (isYtHost) {
    // 1. Propagate fetch/Request hooks into about:blank player iframes (AdGuard Rule 1).
    try {
      const iframeHook = {
        apply(target, thisArg, args) {
          const node = Reflect.apply(target, thisArg, args);
          try {
            if (node instanceof HTMLIFrameElement && node.src === 'about:blank' && node.contentWindow) {
              node.contentWindow.fetch = window.fetch;
              node.contentWindow.Request = window.Request;
            }
          } catch (_) {}
          return node;
        }
      };
      Node.prototype.appendChild = new Proxy(Node.prototype.appendChild, iframeHook);
    } catch (_) {}

    // 2. Neutralize anti-adblock abnormality promises & strip streaming playerResponse ads (AdGuard Rules 0, 8, 9).
    try {
      const stripStrHandler = {
        apply(target, thisArg, args) {
          const item = args[0];
          if (window.__ymAdBlockEnabled && typeof item?.value === 'string' && item.value.includes('playerResponse')) {
            try {
              const orig = item.value;
              let v = orig;
              if ((location.href.includes('/watch') || (v.includes('cards') && !v.includes('"miniplayer"'))) && v.includes('"muteOnStart":true')) {
                v = v.replace('"muteOnStart":true', '"muteOnStart":false');
              }
              if (v.includes('"youThereRenderer":')) {
                v = v.replace('"youThereRenderer":', '"no_youThereRenderer":');
              }
              v = v.replace(/"(adSlots|playerAds|adPlacements)":/g, '"no_ads":');
              if (v !== orig) {
                item.value = v;
                args[0] = item;
                reportBlocked();
              }
            } catch (_) {}
          }
          return Reflect.apply(target, thisArg, args);
        }
      };
      const jspbHandler = {
        apply(target, thisArg, args) {
          const res = Reflect.apply(target, thisArg, args);
          if (window.__ymAdBlockEnabled && res && res.responseContext) {
            try {
              let removed = false;
              if (res.adSlots) { delete res.adSlots; removed = true; }
              if (res.playerAds) { delete res.playerAds; removed = true; }
              if (res.adPlacements) { delete res.adPlacements; removed = true; }
              if (res.playerConfig?.audioConfig?.muteOnStart && (location.href.includes('/watch') || (res.cards && !res.playabilityStatus?.miniplayer))) {
                delete res.playerConfig.audioConfig.muteOnStart;
              }
              if (res.messages?.[0]?.youThereRenderer) {
                delete res.messages[0].youThereRenderer;
              }
              if (removed) reportBlocked();
            } catch (_) {}
          }
          return res;
        }
      };
      const promiseThenHandler = {
        apply(target, thisArg, args) {
          const fn = args[0];
          if (window.__ymAdBlockEnabled && typeof fn === 'function') {
            const src = fn.toString();
            if (src.includes('onAbnormalityDetected')) {
              args[0] = function() {};
            } else if (src.includes('.next(')) {
              args[0] = new Proxy(fn, stripStrHandler);
            } else if (src.includes('jspbResponseCtor')) {
              args[0] = new Proxy(fn, jspbHandler);
            }
          }
          return Reflect.apply(target, thisArg, args);
        }
      };
      window.Promise.prototype.then = new Proxy(window.Promise.prototype.then, promiseThenHandler);
    } catch (_) {}

    // 3. Prune YouTube ad endpoints & player JSON responses synchronously on initial load + fetch/XHR/sendBeacon.
    function cleanYtObj(obj) {
      if (!obj || typeof obj !== 'object') return false;
      let changed = false;
      for (const k of ['adSlots', 'playerAds', 'adPlacements', 'adBreakHeartbeatParams']) {
        if (k in obj) {
          delete obj[k];
          changed = true;
        }
      }
      if (obj.playerResponse && typeof obj.playerResponse === 'object') {
        if (cleanYtObj(obj.playerResponse)) changed = true;
      }
      return changed;
    }

    try {
      let cachedPlayerResp = window.ytInitialPlayerResponse;
      if (window.__ymAdBlockEnabled && cachedPlayerResp && cleanYtObj(cachedPlayerResp)) {
        reportBlocked();
      }
      Object.defineProperty(window, 'ytInitialPlayerResponse', {
        configurable: true,
        enumerable: true,
        get() {
          return cachedPlayerResp;
        },
        set(val) {
          if (window.__ymAdBlockEnabled && val && cleanYtObj(val)) {
            reportBlocked();
          }
          cachedPlayerResp = val;
        }
      });
    } catch (_) {}

    try {
      const origYtFetch = window.fetch;
      if (typeof origYtFetch === 'function') {
        window.fetch = async function(input, init) {
          if (window.__ymAdBlockEnabled) {
            const rawUrl = typeof input === 'string' ? input : (input && input.url ? input.url : '');
            try {
              const u = new URL(rawUrl, window.location.href);
              if (isYtAdNetworkUrl(u)) {
                reportBlocked();
                return new Response('{}', {
                  status: 200,
                  headers: { 'Content-Type': 'application/json' }
                });
              }
              const resp = await origYtFetch.call(this, input, init);
              if (
                resp &&
                resp.ok &&
                (u.pathname.includes('/youtubei/v1/player') || u.pathname.includes('/youtubei/v1/next'))
              ) {
                const clone = resp.clone();
                try {
                  const text = await clone.text();
                  if (text.includes('"adPlacements"') || text.includes('"playerAds"') || text.includes('"adSlots"')) {
                    const data = JSON.parse(text);
                    if (cleanYtObj(data)) reportBlocked();
                    return new Response(JSON.stringify(data), {
                      status: resp.status,
                      statusText: resp.statusText,
                      headers: resp.headers
                    });
                  }
                } catch (_) {}
              }
              return resp;
            } catch (_) {}
          }
          return origYtFetch.call(this, input, init);
        };
      }
    } catch (_) {}

    try {
      const origOpen = XMLHttpRequest.prototype.open;
      const origSend = XMLHttpRequest.prototype.send;
      XMLHttpRequest.prototype.open = function(method, url) {
        let block = false;
        if (window.__ymAdBlockEnabled && url) {
          try {
            block = isYtAdNetworkUrl(new URL(String(url), window.location.href));
          } catch (_) {}
        }
        this.__ymYtAdBlocked = block;
        return origOpen.apply(this, arguments);
      };
      XMLHttpRequest.prototype.send = function() {
        if (this.__ymYtAdBlocked) {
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

    try {
      if (navigator && typeof navigator.sendBeacon === 'function') {
        const origYtBeacon = navigator.sendBeacon.bind(navigator);
        navigator.sendBeacon = function(url, data) {
          if (window.__ymAdBlockEnabled && url) {
            try {
              if (isYtAdNetworkUrl(new URL(String(url), window.location.href))) {
                reportBlocked();
                return true;
              }
            } catch (_) {}
          }
          return origYtBeacon(url, data);
        };
      }
    } catch (_) {}

    // 5. AdGuard Rule 2: Server-Side Ad Insertion (SSAP) cue skipper.
    try {
      let ssapHref = document.location.href;
      let ssapCues = [];
      let ssapIds = [];
      let ssapDone = '';
      let ssapActive = false;
      const arrPush = Array.prototype.push;
      window.Array.prototype.push = new Proxy(arrPush, {
        apply(target, thisArg, args) {
          if (
            window.__ymAdBlockEnabled &&
            window.yt?.config_?.EXPERIMENT_FLAGS?.html5_enable_ssap_entity_id &&
            args[0] &&
            args[0] !== window &&
            typeof args[0].start === 'number' &&
            args[0].end &&
            args[0].namespace === 'ssap' &&
            args[0].id
          ) {
            if (!ssapActive && args[0].start === 0 && !ssapIds.includes(args[0].id)) {
              ssapCues.length = 0;
              ssapIds.length = 0;
              ssapActive = true;
              arrPush.call(ssapCues, args[0]);
              arrPush.call(ssapIds, args[0].id);
            } else if (ssapActive && args[0].start !== 0 && !ssapIds.includes(args[0].id)) {
              arrPush.call(ssapCues, args[0]);
              arrPush.call(ssapIds, args[0].id);
            }
          }
          return Reflect.apply(target, thisArg, args);
        }
      });
      document.addEventListener('DOMContentLoaded', () => {
        if (!window.yt?.config_?.EXPERIMENT_FLAGS?.html5_enable_ssap_entity_id) return;
        const skipSsap = () => {
          if (!window.__ymAdBlockEnabled) return;
          const v = document.querySelector('video');
          if (v && ssapCues.length) {
            const dur = Math.round(v.duration);
            const endSec = Math.round(ssapCues[ssapCues.length - 1].end / 1000);
            const sig = ssapIds.join(',');
            if (dur && dur === endSec && (v.loop || ssapDone !== sig)) {
              const targetSec = ssapCues[ssapCues.length - 1].start / 1000;
              if (v.currentTime < targetSec) {
                v.currentTime = targetSec;
                ssapActive = false;
                ssapDone = sig;
                reportBlocked();
              }
            }
          }
        };
        skipSsap();
        new MutationObserver(() => {
          if (ssapHref !== document.location.href) {
            ssapHref = document.location.href;
            ssapCues.length = 0;
            ssapIds.length = 0;
            ssapActive = false;
          }
          skipSsap();
        }).observe(document, { childList: true, subtree: true });
      });
    } catch (_) {}

    // 6. AdGuard Rule 11 (mobile YouTube lactMilliseconds) & ytInitialPlayerResponse sanitizer.
    try {
      if (topHost === 'm.youtube.com') {
        window.JSON.stringify = new Proxy(window.JSON.stringify, {
          apply(target, thisArg, args) {
            if (window.__ymAdBlockEnabled && !location.href.includes('/shorts/') && !location.href.includes('youtube.com/embed/')) {
              try {
                const payload = args[0];
                if (payload?.context?.client) {
                  const now = String(Date.now());
                  if (payload.playbackContext && payload.playbackContext.adPlaybackContext === undefined && payload.playbackContext.contentPlaybackContext) {
                    payload.playbackContext.contentPlaybackContext.lactMilliseconds = now;
                  }
                  if (payload.playerRequest && payload.playerRequest.playbackContext?.adPlaybackContext === undefined && payload.playerRequest.playbackContext?.contentPlaybackContext) {
                    payload.playerRequest.playbackContext.contentPlaybackContext.lactMilliseconds = now;
                  }
                  args[0] = payload;
                }
              } catch (_) {}
            }
            return Reflect.apply(target, thisArg, args);
          }
        });
      }
    } catch (_) {}

    // 7. In-player fallback ad skipper + feed ad cleanup.
    let savedMuteState = null;
    let savedRate = null;
    let countedCurrentAd = false;
    function tickYouTubeAds() {
      syncStyle();
      if (!window.__ymAdBlockEnabled) return;
      try {
        if (window.ytInitialPlayerResponse && cleanYtObj(window.ytInitialPlayerResponse)) {
          reportBlocked();
        }
      } catch (_) {}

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
        try {
          if (Number.isFinite(video.duration) && video.duration > 0.5 && video.currentTime < video.duration - 0.15) {
            video.currentTime = video.duration - 0.1;
          }
        } catch (_) {}
        const skipBtn = document.querySelector(
          '.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern, button.ytp-ad-skip-button-modern, .ytp-skip-ad-button__text, button[id^="skip-button"], .ytp-ad-overlay-close-button'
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

      const enforcement = document.querySelector('ytd-enforcement-message-view-model');
      if (enforcement) {
        const dialog = enforcement.closest('tp-yt-paper-dialog');
        if (dialog) dialog.remove();
        else enforcement.remove();
        const dismiss = document.querySelector('button[aria-label="Close"], #dismiss-button button');
        if (dismiss) dismiss.click();
        if (video && video.paused) {
          try { video.play(); } catch (_) {}
        }
        reportBlocked();
      }
    }

    setInterval(tickYouTubeAds, 150);
  }
})();
"####;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_adguard_base_and_abpvn_domains() {
        assert!(is_ad_url("https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"));
        assert!(is_ad_url("https://media1.admicro.vn/core/adm_tracking.js"));
        assert!(is_ad_url("https://static.eclick.vn/uploads/banner.js"));
        assert!(is_ad_url("https://vnexpress.net/banner-ads.js"));
    }

    #[test]
    fn preserves_youtube_core_and_bait_allowlist() {
        assert!(!is_ad_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"));
        assert!(!is_ad_url("https://music.youtube.com/"));
        assert!(!is_ad_url("https://accounts.google.com/ServiceLogin"));
        assert!(!is_ad_url("https://static.doubleclick.net/instream/ad_status.js"));
    }
}
