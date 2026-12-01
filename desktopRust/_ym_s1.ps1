. .\_ym_r.ps1
$p="crates/ymusic/src/adblock.rs";$c=[IO.File]::ReadAllText($p,$u)
$c=$c.Replace("`r`n    `"ads.youtube.com`",","").Replace("`n    `"ads.youtube.com`",","").Replace("'ads.youtube.com', ","").Replace("'ads.youtube.com',","")
$c=R $c @("//! Built-in ad","/// Hosts that must never be blocked") @("/// Known global") (@'
//! Built-in ad & tracker blocker for the embedded browser (navigation filter, popup guard,
//! network request interception, cosmetic CSS hiding, and YouTube web ad stripping/skipping).

/// Hosts that must never be blocked (Google auth, reCAPTCHA, fonts, YouTube core/media).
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
];


'@)
$c=R $c @("const AD_PATH_MARKERS") @("pub fn is_ad_url") (@'
const AD_PATH_MARKERS: &[&str] = &[
    "/ads/ga-audiences",
    "/adservice/",
    "/doubleclick/",
];


'@)
$c=R $c @("  const isYtHost","  const SAFE_HOSTS") @("  const AD_DOMAINS") (@'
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
    'grok.com', 'copilot.com', 'copilot.microsoft.com'
  ];


'@)
[IO.File]::WriteAllText($p,$c,$u);Write-Host "OK 1/6"
