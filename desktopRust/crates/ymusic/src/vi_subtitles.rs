//! Auto-generate and translate Vietnamese (.vi.srt) subtitles for videos/streams/files
//! that lack a Vietnamese subtitle track:
//! 1. Translates existing SRT/VTT subtitles into Vietnamese (`vi`).
//! 2. If no subtitle track exists, extracts mono 16kHz WAV with `ffmpeg` and transcribes + translates
//!    to Vietnamese `.vi.srt` (using local `whisper` / `whisper-cli` if installed, or Groq/OpenAI Whisper
//!    if `GROQ_API_KEY` / `OPENAI_API_KEY` is set in the environment).

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct SubtitleCue {
    pub index: usize,
    pub start: String,
    pub end: String,
    pub text: String,
}

#[derive(Clone, Debug)]
pub enum ViSubSource {
    /// Translate an existing `.srt` or `.vtt` file or raw subtitle content into `.vi.srt`.
    ExistingSubContent { content: String, label: String },
    /// Extract audio with `ffmpeg`, transcribe speech, and translate to `.vi.srt`.
    MediaFile { path: PathBuf, source_lang: Option<String> },
}

pub fn find_ffmpeg_exe() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let local = dir.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });
        if local.exists() {
            return Some(local);
        }
    }
    let fallback = PathBuf::from("tools/windows/ffmpeg.exe");
    if fallback.exists() {
        return Some(fallback);
    }
    let cmd = if cfg!(windows) { "where" } else { "which" };
    Command::new(cmd)
        .arg("ffmpeg")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(|s| PathBuf::from(s.trim())))
        .filter(|p| p.exists())
}

pub fn output_vi_srt_path(media_or_base: &Path) -> PathBuf {
    let parent = media_or_base.parent().unwrap_or_else(|| Path::new("."));
    let stem = media_or_base
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.strip_suffix(".vi").or_else(|| s.strip_suffix(".en")).unwrap_or(s))
        .filter(|s| !s.is_empty())
        .unwrap_or("subtitle");
    parent.join(format!("{stem}.vi.srt"))
}

fn normalize_timestamp(ts: &str) -> String {
    let clean = ts.split_whitespace().next().unwrap_or(ts).trim().replace('.', ",");
    let parts: Vec<&str> = clean.split(':').collect();
    match parts.len() {
        2 => format!("00:{:0>2}:{}", parts[0], parts[1]),
        3 => format!("{:0>2}:{:0>2}:{}", parts[0], parts[1], parts[2]),
        _ => clean,
    }
}

pub fn parse_subtitles(raw: &str) -> Vec<SubtitleCue> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    let mut lines = normalized.lines().peekable();
    let mut idx_counter = 1usize;

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("WEBVTT") || trimmed.starts_with("NOTE") {
            continue;
        }
        let timing_line = if trimmed.contains("-->") {
            Some(trimmed.to_owned())
        } else if trimmed.chars().all(|c| c.is_ascii_digit()) {
            lines.next().map(|l| l.trim().to_owned()).filter(|l| l.contains("-->"))
        } else {
            None
        };

        let Some(timing) = timing_line else { continue };
        let Some((start_raw, end_raw)) = timing.split_once("-->") else { continue };
        let start = normalize_timestamp(start_raw);
        let end = normalize_timestamp(end_raw);

        let mut text_lines = Vec::new();
        while let Some(&peek) = lines.peek() {
            if peek.trim().is_empty() {
                lines.next();
                break;
            }
            let l = lines.next().unwrap_or("").trim();
            let mut stripped = String::with_capacity(l.len());
            let mut in_tag = false;
            for ch in l.chars() {
                match ch {
                    '<' => in_tag = true,
                    '>' => in_tag = false,
                    _ if !in_tag => stripped.push(ch),
                    _ => {}
                }
            }
            let cleaned = stripped.trim();
            if !cleaned.is_empty() {
                text_lines.push(cleaned.to_owned());
            }
        }

        let text = text_lines.join(" ").trim().to_owned();
        if !text.is_empty() {
            cues.push(SubtitleCue { index: idx_counter, start, end, text });
            idx_counter += 1;
        }
    }
    cues
}

pub fn format_srt(cues: &[SubtitleCue]) -> String {
    let mut out = String::new();
    for (i, cue) in cues.iter().enumerate() {
        out.push_str(&format!("{}\n{} --> {}\n{}\n\n", i + 1, cue.start, cue.end, cue.text.trim()));
    }
    out
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn translate_chunk_online(chunk: &str, source_lang: &str) -> String {
    let trimmed = chunk.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let sl = if source_lang.trim().is_empty() { "auto" } else { source_lang.trim() };
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl={}&tl=vi&dt=t&q={}",
        url_encode(sl),
        url_encode(trimmed)
    );
    if let Ok(output) = Command::new("curl")
        .args(["-fsSL", "--max-time", "15", &url])
        .output()
        && output.status.success()
        && let Ok(body) = String::from_utf8(output.stdout)
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&body)
        && let Some(arr) = val.get(0).and_then(|v| v.as_array())
    {
        let mut translated = String::new();
        for seg in arr {
            if let Some(piece) = seg.get(0).and_then(|s| s.as_str()) {
                translated.push_str(piece);
            }
        }
        if !translated.trim().is_empty() {
            return translated.trim().to_owned();
        }
    }
    trimmed.to_owned()
}

pub fn translate_cues_to_vi(mut cues: Vec<SubtitleCue>, source_lang: &str) -> Vec<SubtitleCue> {
    const SEP: &str = "\n<<<YM_SEP>>>\n";
    let mut start = 0usize;
    while start < cues.len() {
        let mut end = start;
        let mut batch_len = 0usize;
        while end < cues.len() && (end - start) < 25 && batch_len + cues[end].text.len() < 1800 {
            batch_len += cues[end].text.len() + SEP.len();
            end += 1;
        }
        if end == start {
            end = (start + 1).min(cues.len());
        }
        let joined = cues[start..end]
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join(SEP);
        let translated = translate_chunk_online(&joined, source_lang);
        let parts: Vec<&str> = translated.split("<<<YM_SEP>>>").map(str::trim).collect();
        if parts.len() == (end - start) {
            for (i, part) in parts.into_iter().enumerate() {
                if !part.is_empty() {
                    cues[start + i].text = part.to_owned();
                }
            }
        } else {
            for cue in &mut cues[start..end] {
                let single = translate_chunk_online(&cue.text, source_lang);
                if !single.is_empty() {
                    cue.text = single;
                }
            }
        }
        start = end;
    }
    cues
}

fn extract_wav_16k_mono(media_path: &Path, wav_path: &Path) -> Result<(), String> {
    let ffmpeg = find_ffmpeg_exe().ok_or_else(|| "ffmpeg not found".to_owned())?;
    let status = Command::new(ffmpeg)
        .args([
            "-y",
            "-i",
            &media_path.to_string_lossy(),
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "pcm_s16le",
            &wav_path.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("failed to run ffmpeg: {e}"))?;
    if !status.status.success() {
        return Err(format!(
            "ffmpeg audio extraction failed: {}",
            String::from_utf8_lossy(&status.stderr).trim()
        ));
    }
    Ok(())
}

fn transcribe_wav_to_srt(wav_path: &Path, source_lang: Option<&str>) -> Result<String, String> {
    for bin in ["whisper-cli", "whisper"] {
        let mut cmd = Command::new(bin);
        cmd.args(["-f", &wav_path.to_string_lossy(), "-osrt"]);
        if let Some(lang) = source_lang.filter(|l| !l.trim().is_empty() && *l != "auto") {
            cmd.args(["-l", lang]);
        }
        if let Ok(out) = cmd.output()
            && out.status.success()
        {
            let srt_candidate = wav_path.with_extension("wav.srt");
            if srt_candidate.exists()
                && let Ok(txt) = std::fs::read_to_string(&srt_candidate)
            {
                let _ = std::fs::remove_file(&srt_candidate);
                if !txt.trim().is_empty() {
                    return Ok(txt);
                }
            }
            let stdout_str = String::from_utf8_lossy(&out.stdout).to_string();
            if stdout_str.contains("-->") {
                return Ok(stdout_str);
            }
        }
    }

    let (api_key, _endpoint, model) = if let Ok(k) = std::env::var("GROQ_API_KEY")
        && !k.trim().is_empty()
    {
        (k, "https://api.groq.com/openai/v1/audio/transcriptions", "whisper-large-v3-turbo")
    } else if let Ok(k) = std::env::var("OPENAI_API_KEY")
        && !k.trim().is_empty()
    {
        (k, "https://api.openai.com/v1/audio/transcriptions", "whisper-1")
    } else {
        return Err("No local whisper binary or GROQ_API_KEY / OPENAI_API_KEY found for speech-to-text".to_owned());
    };

    let mut args = vec![
        "-fsS".to_owned(),
        "--max-time".to_owned(),
        "120".to_owned(),
        "-H".to_owned(),
        format!("Authorization: Bearer {}", api_key.trim()),
        "-F".to_owned(),
        format!("file=@{}", wav_path.to_string_lossy()),
        "-F".to_owned(),
        format!("model={model}"),
        "-F".to_owned(),
        "response_format=srt".to_owned(),
    ];
    if let Some(lang) = source_lang.filter(|l| !l.trim().is_empty() && *l != "auto") {
        args.push("-F".to_owned());
        args.push(format!("language={lang}"));
    }

    let out = Command::new("curl")
        .args(args)
        .output()
        .map_err(|e| format!("curl whisper request failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("Whisper API error: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let srt = String::from_utf8_lossy(&out.stdout).to_string();
    if srt.trim().is_empty() {
        return Err("Empty transcript returned from Whisper".to_owned());
    }
    Ok(srt)
}

pub fn mux_srt_into_video(video_path: &Path, srt_path: &Path, out_path: &Path) -> Result<(), String> {
    let ffmpeg = find_ffmpeg_exe().ok_or_else(|| "ffmpeg not found".to_owned())?;
    let is_mkv = out_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mkv"));
    let sub_codec = if is_mkv { "srt" } else { "mov_text" };
    let status = Command::new(ffmpeg)
        .args([
            "-y",
            "-i",
            &video_path.to_string_lossy(),
            "-i",
            &srt_path.to_string_lossy(),
            "-map",
            "0:v?",
            "-map",
            "0:a?",
            "-map",
            "1:0",
            "-c:v",
            "copy",
            "-c:a",
            "copy",
            "-c:s",
            sub_codec,
            "-metadata:s:s:0",
            "language=vie",
            &out_path.to_string_lossy(),
        ])
        .output()
        .map_err(|e| format!("ffmpeg mux failed: {e}"))?;
    if !status.status.success() {
        return Err(format!("ffmpeg subtitle mux failed: {}", String::from_utf8_lossy(&status.stderr).trim()));
    }
    Ok(())
}

pub fn generate_vi_srt(source: ViSubSource, dest_srt: &Path) -> Result<PathBuf, String> {
    let (raw_srt_or_vtt, lang_str) = match source {
        ViSubSource::ExistingSubContent { content, .. } => (content, "auto".to_owned()),
        ViSubSource::MediaFile { path, source_lang } => {
            let temp_wav = std::env::temp_dir().join(format!("ym_vi_sub_{}.wav", std::process::id()));
            let res = extract_wav_16k_mono(&path, &temp_wav)
                .and_then(|_| transcribe_wav_to_srt(&temp_wav, source_lang.as_deref()));
            let _ = std::fs::remove_file(&temp_wav);
            let srt_text = res?;
            (srt_text, source_lang.unwrap_or_else(|| "auto".to_owned()))
        }
    };
    let cues = parse_subtitles(&raw_srt_or_vtt);
    if cues.is_empty() {
        return Err("No valid subtitle cues found or transcribed".to_owned());
    }
    let vi_cues = translate_cues_to_vi(cues, &lang_str);
    let srt_content = format_srt(&vi_cues);
    if let Some(parent) = dest_srt.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(dest_srt, srt_content).map_err(|e| format!("failed to write {}: {e}", dest_srt.display()))?;
    Ok(dest_srt.to_path_buf())
}
