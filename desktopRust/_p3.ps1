$enc = [System.Text.UTF8Encoding]::new($false)
function Patch($path, $pairs) {
  $t = [IO.File]::ReadAllText($path, $enc).Replace("`r`n","`n")
  $orig = $t
  foreach ($p in $pairs) {
    if ($t.Contains($p[1])) { continue }
    if (-not $t.Contains($p[0])) { Write-Host "MISS in $path"; exit 1 }
    $t = $t.Replace($p[0], $p[1])
  }
  if ($t -ne $orig) { [IO.File]::WriteAllText($path, $t, $enc); Write-Host "PATCHED $path" } else { Write-Host "OK $path" }
}

Patch "H:\ymusic9.9.9.9\desktopRust\crates\ym-download\src\dsp.rs" @(
  @("lfo_depth: stereo_norm * 0.42,`n            lfo_phase: 0.0,`n            lfo_step: TAU * 0.22 / SAMPLE_RATE,",
    "lfo_depth: stereo_norm * 0.92,`n            lfo_phase: 0.0,`n            lfo_step: TAU * 0.35 / SAMPLE_RATE;")
)
Patch "H:\ymusic9.9.9.9\desktopRust\crates\ymusic\src\browser_view.rs" @(
  @("audioNodes.lfoGain.gain.setTargetAtTime(stereoNorm * 0.42, now, 0.03);",
    "audioNodes.lfoGain.gain.setTargetAtTime(stereoNorm * 0.92, now, 0.03);"),
  @("lfo.frequency.value = 0.22;", "lfo.frequency.value = 0.35;")
)
Patch "H:\ymusic9.9.9.9\desktopRust\crates\ymusic\src\audio_effects.rs" @(
  @("            if let Some(preamp) = saved.get(12) {`n                effects.tone.preamp_db = gain(*preamp);`n            }`n        }",
    "            if let Some(preamp) = saved.get(12) {`n                effects.tone.preamp_db = gain(*preamp);`n            }`n            if let Some(stereo) = saved.get(13) {`n                effects.tone.stereo_motion = stereo.clamp(0.0, 1.0);`n            } else {`n                let dsp = crate::downloads::load_browser_dsp(settings);`n                effects.tone.stereo_motion = if dsp.enabled { f32::from(dsp.stereo) / 100.0 } else { 0.0 };`n            }`n        } else {`n            effects.tone = crate::equalizer::dsp_to_tone(crate::downloads::load_browser_dsp(settings));`n        }"),
  @("format!(`"{},{},{bands},{}`", float(tone.bass_db), float(tone.virtualizer), float(tone.preamp_db))",
    "format!(`"{},{},{bands},{},{}`", float(tone.bass_db), float(tone.virtualizer), float(tone.preamp_db), float(tone.stereo_motion))")
)
Patch "H:\ymusic9.9.9.9\desktopRust\crates\ymusic\src\equalizer.rs" @(
  @("fn dsp_to_tone(dsp: DspSettings) -> Tone {", "pub(crate) fn dsp_to_tone(dsp: DspSettings) -> Tone {"),
  @("        virtualizer: (1.0 + surround * 0.70 + ambience * 0.25 + stereo * 0.05)`n            .clamp(VIRTUALIZER_RANGE.0, VIRTUALIZER_RANGE.1),`n        preamp_db: (dynamic * 5.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1),`n    }",
    "        virtualizer: (1.0 + surround * 0.70 + ambience * 0.25)`n            .clamp(VIRTUALIZER_RANGE.0, VIRTUALIZER_RANGE.1),`n        preamp_db: (dynamic * 5.0).clamp(GAIN_RANGE.0, GAIN_RANGE.1),`n        stereo_motion: stereo.clamp(0.0, 1.0),`n    }")
)
