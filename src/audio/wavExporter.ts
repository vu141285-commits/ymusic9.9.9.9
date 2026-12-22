import { DspMode, DspSettings, LfoWaveform, TestSignalType } from '../types/dsp';
import { createImpulseResponse, dbToGain, evalLfoWave } from './dspEngine';

export interface WavExportOptions {
  sampleRate: 44100 | 48000;
  bitDepth: 16 | 24;
  testDurationSec?: number;
  testSignalType?: TestSignalType;
  onProgress?: (pct: number, label: string) => void;
}

function generateTestBuffer(
  sampleRate: number,
  durationSec: number,
  signalType: TestSignalType
): AudioBuffer {
  const ctx = new OfflineAudioContext(2, Math.floor(sampleRate * durationSec), sampleRate);
  const buffer = ctx.createBuffer(2, Math.floor(sampleRate * durationSec), sampleRate);
  const left = buffer.getChannelData(0);
  const right = buffer.getChannelData(1);

  if (signalType === TestSignalType.LR_CHECK) {
    const stepSamples = Math.floor(sampleRate * 0.95);
    for (let i = 0; i < buffer.length; i++) {
      const step = Math.floor(i / stepSamples);
      const local = (i % stepSamples) / sampleRate;
      const isLeft = step % 2 === 0;
      const freq = isLeft ? 440 : 659.25;
      let s = 0;
      if (local < 0.34) {
        const env = Math.min(1, local / 0.015) * Math.exp(-local * 7);
        s = Math.sin(2 * Math.PI * freq * local) * env * 0.35;
      }
      if (!isLeft && local >= 0.22 && local < 0.48) {
        const l2 = local - 0.22;
        const env = Math.min(1, l2 / 0.015) * Math.exp(-l2 * 8);
        s += Math.sin(2 * Math.PI * (freq * 1.12) * l2) * env * 0.3;
      }
      if (isLeft) left[i] = s;
      else right[i] = s;
    }
  } else if (signalType === TestSignalType.DUAL_TONE) {
    for (let i = 0; i < buffer.length; i++) {
      const t = i / sampleRate;
      left[i] = Math.sin(2 * Math.PI * 330 * t) * 0.25;
      right[i] = Math.sin(2 * Math.PI * 554.37 * t) * 0.25;
    }
  } else if (signalType === TestSignalType.PINK_NOISE) {
    for (let ch = 0; ch < 2; ch++) {
      const out = ch === 0 ? left : right;
      let b0 = 0, b1 = 0, b2 = 0, b3 = 0, b4 = 0, b5 = 0, b6 = 0;
      for (let i = 0; i < buffer.length; i++) {
        const w = Math.random() * 2 - 1;
        b0 = 0.99886 * b0 + w * 0.0555179;
        b1 = 0.99332 * b1 + w * 0.0750759;
        b2 = 0.96900 * b2 + w * 0.1538520;
        b3 = 0.86650 * b3 + w * 0.3104856;
        b4 = 0.55000 * b4 + w * 0.5329522;
        b5 = -0.7616 * b5 - w * 0.0168980;
        out[i] = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + w * 0.5362) * 0.045;
        b6 = w * 0.115926;
      }
    }
  } else {
    // Stereo chord pad
    const chords = [
      [220, 261.63, 329.63, 392.0],
      [174.61, 220, 261.63, 329.63],
      [196.0, 246.94, 293.66, 392.0],
      [164.81, 196.0, 246.94, 329.63],
    ];
    const chordDur = 2.1;
    for (let i = 0; i < buffer.length; i++) {
      const t = i / sampleRate;
      const chordIdx = Math.floor(t / chordDur) % chords.length;
      const lt = t % chordDur;
      const env = Math.min(1, lt / 0.18) * Math.exp(-lt * 1.15);
      const chord = chords[chordIdx];
      let lSum = 0;
      let rSum = 0;
      for (let n = 0; n < chord.length; n++) {
        const pan = (n / (chord.length - 1)) * 0.8 + 0.1;
        const val = Math.sin(2 * Math.PI * chord[n] * t) * 0.14 * env;
        lSum += val * (1 - pan * 0.65);
        rSum += val * (0.35 + pan * 0.65);
      }
      left[i] = lSum;
      right[i] = rSum;
    }
  }
  return buffer;
}

function encodeWav(buffer: AudioBuffer, bitDepth: 16 | 24): Blob {
  const numChannels = 2;
  const sampleRate = buffer.sampleRate;
  const bytesPerSample = bitDepth / 8;
  const numFrames = buffer.length;
  const dataSize = numFrames * numChannels * bytesPerSample;
  const arrayBuffer = new ArrayBuffer(44 + dataSize);
  const view = new DataView(arrayBuffer);

  const writeString = (offset: number, str: string) => {
    for (let i = 0; i < str.length; i++) {
      view.setUint8(offset + i, str.charCodeAt(i));
    }
  };

  writeString(0, 'RIFF');
  view.setUint32(4, 36 + dataSize, true);
  writeString(8, 'WAVE');
  writeString(12, 'fmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // PCM
  view.setUint16(22, numChannels, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * numChannels * bytesPerSample, true);
  view.setUint16(32, numChannels * bytesPerSample, true);
  view.setUint16(34, bitDepth, true);
  writeString(36, 'data');
  view.setUint32(40, dataSize, true);

  const ch0 = buffer.getChannelData(0);
  const ch1 = buffer.getChannelData(1);
  let offset = 44;

  for (let i = 0; i < numFrames; i++) {
    const samples = [ch0[i], ch1[i]];
    for (let c = 0; c < 2; c++) {
      const clamped = Math.max(-1, Math.min(1, samples[c]));
      if (bitDepth === 16) {
        const val = clamped < 0 ? clamped * 0x8000 : clamped * 0x7fff;
        view.setInt16(offset, Math.round(val), true);
        offset += 2;
      } else {
        const val = Math.round(clamped < 0 ? clamped * 0x800000 : clamped * 0x7fffff);
        view.setUint8(offset, val & 0xff);
        view.setUint8(offset + 1, (val >> 8) & 0xff);
        view.setUint8(offset + 2, (val >> 16) & 0xff);
        offset += 3;
      }
    }
  }

  return new Blob([arrayBuffer], { type: 'audio/wav' });
}

export async function renderProcessedWav(
  sourceBuffer: AudioBuffer | null,
  settings: DspSettings,
  options: WavExportOptions
): Promise<{ blob: Blob; duration: number; sizeBytes: number }> {
  const { sampleRate, bitDepth, testDurationSec = 10, testSignalType = TestSignalType.LR_CHECK, onProgress } = options;

  onProgress?.(10, 'Đang chuẩn bị dữ liệu âm thanh đầu vào...');
  const inputBuffer = sourceBuffer ?? generateTestBuffer(sampleRate, testDurationSec, testSignalType);
  const duration = inputBuffer.duration;
  const totalFrames = Math.ceil(duration * sampleRate);

  const offline = new OfflineAudioContext(2, totalFrames, sampleRate);
  const src = offline.createBufferSource();
  src.buffer = inputBuffer;

  const inputBus = offline.createGain();
  inputBus.channelCount = 2;
  inputBus.channelCountMode = 'explicit';
  src.connect(inputBus);

  // Swap / Crossfeed Matrix
  const preSplitter = offline.createChannelSplitter(2);
  const mLL = offline.createGain();
  const mLR = offline.createGain();
  const mRL = offline.createGain();
  const mRR = offline.createGain();
  const postSwapMerger = offline.createChannelMerger(2);

  inputBus.connect(preSplitter);
  preSplitter.connect(mLL, 0);
  preSplitter.connect(mLR, 0);
  preSplitter.connect(mRL, 1);
  preSplitter.connect(mRR, 1);
  mLL.connect(postSwapMerger, 0, 0);
  mRL.connect(postSwapMerger, 0, 0);
  mLR.connect(postSwapMerger, 0, 1);
  mRR.connect(postSwapMerger, 0, 1);

  const isBypass = settings.mode === DspMode.BYPASS;
  const staticSwap = settings.mode === DspMode.SWAP || ((settings.mode === DspMode.AUTOPAN || settings.mode === DspMode.SPATIAL_8D) && settings.swapStatic);

  if (settings.mode === DspMode.PINGPONG) {
    const interval = Math.max(0.25, settings.swapIntervalSec);
    const fadeSec = Math.min(interval * 0.45, settings.swapSmoothMs / 1000);
    let swapped = false;
    mLL.gain.setValueAtTime(1, 0);
    mRR.gain.setValueAtTime(1, 0);
    mLR.gain.setValueAtTime(0, 0);
    mRL.gain.setValueAtTime(0, 0);

    for (let t = interval; t < duration; t += interval) {
      swapped = !swapped;
      const straight = swapped ? 0 : 1;
      const crossed = swapped ? 1 : 0;
      const prevStraight = swapped ? 1 : 0;
      const prevCrossed = swapped ? 0 : 1;
      const tStart = Math.max(0, t - fadeSec * 0.5);
      const tEnd = Math.min(duration, t + fadeSec * 0.5);
      mLL.gain.setValueAtTime(prevStraight, tStart);
      mRR.gain.setValueAtTime(prevStraight, tStart);
      mLR.gain.setValueAtTime(prevCrossed, tStart);
      mRL.gain.setValueAtTime(prevCrossed, tStart);

      mLL.gain.linearRampToValueAtTime(straight, tEnd);
      mRR.gain.linearRampToValueAtTime(straight, tEnd);
      mLR.gain.linearRampToValueAtTime(crossed, tEnd);
      mRL.gain.linearRampToValueAtTime(crossed, tEnd);
    }
  } else {
    const s = staticSwap && !isBypass ? 1 : 0;
    const straight = s === 1 ? 0 : 1;
    mLL.gain.setValueAtTime(straight, 0);
    mRR.gain.setValueAtTime(straight, 0);
    mLR.gain.setValueAtTime(s, 0);
    mRL.gain.setValueAtTime(s, 0);
  }

  // Mid/Side width matrix
  const msSplitter = offline.createChannelSplitter(2);
  const msMidL = offline.createGain();
  const msMidR = offline.createGain();
  msMidL.gain.value = 0.5;
  msMidR.gain.value = 0.5;
  const msSideL = offline.createGain();
  const msSideR = offline.createGain();
  msSideL.gain.value = 0.5;
  msSideR.gain.value = -0.5;
  const msMidSum = offline.createGain();
  const msSideSum = offline.createGain();
  const msSideGain = offline.createGain();
  msSideGain.gain.value = isBypass ? 1.0 : settings.stereoWidth / 100;

  const msMidOutL = offline.createGain();
  const msMidOutR = offline.createGain();
  const msSideOutL = offline.createGain();
  const msSideOutR = offline.createGain();
  msSideOutR.gain.value = -1;
  const msMerger = offline.createChannelMerger(2);

  postSwapMerger.connect(msSplitter);
  msSplitter.connect(msMidL, 0);
  msSplitter.connect(msMidR, 1);
  msSplitter.connect(msSideL, 0);
  msSplitter.connect(msSideR, 1);
  msMidL.connect(msMidSum);
  msMidR.connect(msMidSum);
  msSideL.connect(msSideSum);
  msSideR.connect(msSideSum);
  msSideSum.connect(msSideGain);
  msMidSum.connect(msMidOutL);
  msMidSum.connect(msMidOutR);
  msSideGain.connect(msSideOutL);
  msSideGain.connect(msSideOutR);
  msMidOutL.connect(msMerger, 0, 0);
  msSideOutL.connect(msMerger, 0, 0);
  msMidOutR.connect(msMerger, 0, 1);
  msSideOutR.connect(msMerger, 0, 1);

  // EQ & head shadow
  const eqLow = offline.createBiquadFilter();
  eqLow.type = 'lowshelf';
  eqLow.frequency.value = 120;
  eqLow.gain.value = isBypass ? 0 : settings.eqLowDb;

  const eqMid = offline.createBiquadFilter();
  eqMid.type = 'peaking';
  eqMid.frequency.value = 1200;
  eqMid.Q.value = 1.0;
  eqMid.gain.value = isBypass ? 0 : settings.eqMidDb;

  const eqHigh = offline.createBiquadFilter();
  eqHigh.type = 'highshelf';
  eqHigh.frequency.value = 7500;
  eqHigh.gain.value = isBypass ? 0 : settings.eqHighDb;

  const headShadow = offline.createBiquadFilter();
  headShadow.type = 'lowpass';
  headShadow.frequency.value = 20000;
  headShadow.Q.value = 0.7;

  msMerger.connect(eqLow);
  eqLow.connect(eqMid);
  eqMid.connect(eqHigh);
  eqHigh.connect(headShadow);

  // Automated Stereo Panner
  const panner = offline.createStereoPanner();
  headShadow.connect(panner);

  if (settings.mode === DspMode.AUTOPAN || settings.mode === DspMode.SPATIAL_8D) {
    const stepSec = 0.025;
    const depth = settings.lfoDepth / 100;
    for (let t = 0; t <= duration; t += stepSec) {
      const phase = (t * settings.lfoRateHz) % 1;
      const wave =
        settings.mode === DspMode.SPATIAL_8D
          ? Math.sin(phase * Math.PI * 2)
          : evalLfoWave(phase, settings.lfoWaveform);
      const panVal = wave * depth;
      if (t === 0 || (settings.mode === DspMode.AUTOPAN && settings.lfoWaveform === LfoWaveform.SQUARE)) {
        panner.pan.setValueAtTime(panVal, t);
      } else {
        panner.pan.linearRampToValueAtTime(panVal, t);
      }
      if (settings.mode === DspMode.SPATIAL_8D) {
        const frontBack = Math.cos(phase * Math.PI * 2);
        const rear = Math.max(0, -frontBack) * (settings.headShadow / 100);
        const cutoff = 20000 * Math.pow(2400 / 20000, rear);
        if (t === 0) headShadow.frequency.setValueAtTime(cutoff, 0);
        else headShadow.frequency.linearRampToValueAtTime(cutoff, t);
      }
    }
  }

  // Per-channel gain/mute/phase/balance
  const chSplitter = offline.createChannelSplitter(2);
  const chGainL = offline.createGain();
  const chGainR = offline.createGain();
  const chMerger = offline.createChannelMerger(2);

  const bal = settings.balance / 100;
  const balL = bal > 0 ? Math.cos((bal * Math.PI) / 2) : 1;
  const balR = bal < 0 ? Math.cos((-bal * Math.PI) / 2) : 1;

  chGainL.gain.value = settings.muteLeft
    ? 0
    : dbToGain(settings.gainLeftDb) * balL * (settings.invertPhaseLeft ? -1 : 1);
  chGainR.gain.value = settings.muteRight
    ? 0
    : dbToGain(settings.gainRightDb) * balR * (settings.invertPhaseRight ? -1 : 1);

  panner.connect(chSplitter);
  chSplitter.connect(chGainL, 0);
  chSplitter.connect(chGainR, 1);
  chGainL.connect(chMerger, 0, 0);
  chGainR.connect(chMerger, 0, 1);

  // Reverb send for 8D
  const dry = offline.createGain();
  const wet = offline.createGain();
  const mixBus = offline.createGain();
  const wetLevel = settings.mode === DspMode.SPATIAL_8D ? settings.reverbMix / 100 : 0;
  dry.gain.value = 1 - wetLevel * 0.4;
  wet.gain.value = wetLevel;

  chMerger.connect(dry);
  dry.connect(mixBus);
  if (wetLevel > 0) {
    const conv = offline.createConvolver();
    conv.buffer = createImpulseResponse(offline, 1.5, 2.5);
    chMerger.connect(conv);
    conv.connect(wet);
    wet.connect(mixBus);
  }

  // Limiter & master gain
  const limiter = offline.createDynamicsCompressor();
  limiter.threshold.value = settings.limiterEnabled ? -1.5 : 0;
  limiter.knee.value = 6;
  limiter.ratio.value = settings.limiterEnabled ? 12 : 1;
  limiter.attack.value = 0.003;
  limiter.release.value = 0.12;

  const master = offline.createGain();
  master.gain.value = settings.masterVolume / 100;

  mixBus.connect(limiter);
  limiter.connect(master);
  master.connect(offline.destination);

  src.start(0);
  onProgress?.(45, 'Đang xử lý DSP trên toàn bộ thời lượng...');
  const rendered = await offline.startRendering();

  onProgress?.(85, `Đang mã hóa chuẩn WAV PCM ${bitDepth}-bit...`);
  const blob = encodeWav(rendered, bitDepth);
  onProgress?.(100, 'Hoàn tất xuất file WAV.');

  return {
    blob,
    duration,
    sizeBytes: blob.size,
  };
}
