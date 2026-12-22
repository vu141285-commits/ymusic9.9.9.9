package io.ymusic.android

import java.util.Locale

/**
 * Built-in ad & tracker blocker for the Android WebView, ported from
 * desktopRust/crates/ymusic/src/adblock.rs.
 */
object AndroidAdBlock {
    private val SAFE_HOSTS = listOf(
        "accounts.google.com",
        "apis.google.com",
        "ssl.gstatic.com",
        "www.gstatic.com",
        "fonts.googleapis.com",
        "fonts.gstatic.com",
        "ajax.googleapis.com",
        "www.recaptcha.net",
        "googlevideo.com",
        "i.ytimg.com",
        "yt3.ggpht.com",
    )

    private val AD_DOMAINS = listOf(
        "doubleclick.net",
        "googlesyndication.com",
        "googleadservices.com",
        "adservice.google.com",
        "2mdn.net",
        "ads.youtube.com",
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
    )

    private val AD_PATH_MARKERS = listOf(
        "/pagead/",
        "/api/stats/ads",
        "/ptracking",
        "/get_midroll_info",
        "/ads/ga-audiences",
        "/adservice/",
        "/doubleclick/",
    )

    fun isAdUrl(raw: String?): Boolean {
        if (raw.isNullOrBlank()) return false
        val lower = raw.trim().lowercase(Locale.ROOT)
        val rest = when {
            lower.startsWith("https://") -> lower.removePrefix("https://")
            lower.startsWith("http://") -> lower.removePrefix("http://")
            lower.startsWith("//") -> lower.removePrefix("//")
            else -> return false
        }
        val slash = rest.indexOf('/')
        val hostPort = if (slash >= 0) rest.substring(0, slash) else rest
        val pathAndQuery = if (slash >= 0) rest.substring(slash) else "/"
        val host = hostPort.substringBefore(':')
        if (host.isEmpty() || matchesAnyDomain(host, SAFE_HOSTS)) return false
        if (host.startsWith("adservice.google.") || matchesAnyDomain(host, AD_DOMAINS)) return true
        return AD_PATH_MARKERS.any { pathAndQuery.contains(it) }
    }

    private fun matchesAnyDomain(host: String, list: List<String>): Boolean =
        list.any { domain -> host == domain || host.endsWith(".$domain") }

    fun buildInitScript(enabled: Boolean): String =
        "window.__ymAdBlockEnabled = $enabled;\n$ADBLOCK_SCRIPT"

    private const val ADBLOCK_SCRIPT = """(() => {
  if (window.__ymAdBlockInstalled) return;
  window.__ymAdBlockInstalled = true;
  const CSS_RULES = `
    ins.adsbygoogle,
    [id^="google_ads_iframe"],
    [id^="div-gpt-ad"],
    .adsbygoogle,
    #masthead-ad,
    #player-ads,
    ytd-ad-slot-renderer,
    ytd-banner-promo-renderer-background,
    ytd-in-feed-ad-layout-renderer,
    ytd-display-ad-renderer,
    ytd-promoted-sparkles-web-renderer,
    ytd-promoted-video-renderer,
    ytd-player-legacy-desktop-watch-ads-renderer,
    ytd-merch-shelf-renderer,
    ytm-promoted-sparkles-web-renderer,
    ytm-companion-ad-renderer,
    .ytp-ad-module,
    .ytp-ad-overlay-container,
    .ytp-ad-text-overlay,
    .ytp-ad-image-overlay,
    [id^="taboola-"],
    .trc_rbox_outer,
    .OUTBRAIN,
    .ob-widget,
    .mgbox,
    [id^="admzone"],
    .adm-ads,
    .eclick-ads,
    [data-ad-slot],
    [aria-label="Advertisement"],
    [aria-label="Qu\u1ea3ng c\u00e1o"] {
      display: none !important;
      visibility: hidden !important;
      height: 0 !important;
      min-height: 0 !important;
      pointer-events: none !important;
    }
  `;
  function applyCss() {
    if (!window.__ymAdBlockEnabled) {
      const existing = document.getElementById('ym-adblock-style');
      if (existing) existing.remove();
      return;
    }
    if (!document.getElementById('ym-adblock-style')) {
      const style = document.createElement('style');
      style.id = 'ym-adblock-style';
      style.textContent = CSS_RULES;
      (document.head || document.documentElement).appendChild(style);
    }
  }
  applyCss();
  document.addEventListener('DOMContentLoaded', applyCss);
  setInterval(() => {
    if (!window.__ymAdBlockEnabled) return;
    applyCss();
    const skipBtn = document.querySelector('.ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-skip-ad-button');
    if (skipBtn) skipBtn.click();
    const adShowing = document.querySelector('.html5-video-player.ad-showing');
    if (adShowing) {
      const video = adShowing.querySelector('video');
      if (video && isFinite(video.duration) && video.duration > 0) {
        video.currentTime = video.duration;
      }
    }
  }, 600);
})();"""
}
