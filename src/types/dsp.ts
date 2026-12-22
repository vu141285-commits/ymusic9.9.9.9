export enum DspMode {
  BYPASS = 'bypass',
  SWAP = 'swap',
  AUTOPAN = 'autopan',
  PINGPONG = 'pingpong',
  SPATIAL_8D = 'spatial8d',
}

export enum LfoWaveform {
  SINE = 'sine',
  TRIANGLE = 'triangle',
  SQUARE = 'square',
  SAWTOOTH = 'sawtooth',
}

export enum TestSignalType {
  LR_CHECK = 'lr-check',
  STEREO_CHORD = 'stereo-chord',
  DUAL_TONE = 'dual-tone',
  PINK_NOISE = 'pink-noise',
}

export enum ActiveTab {
  DSP = 'dsp',
  MATRIX = 'matrix',
  EXPORT = 'export',
  PACKAGE = 'package',
}

export interface DspSettings {
  mode: DspMode;
  // Auto-Pan & 8D parameters
  lfoWaveform: LfoWaveform;
  lfoRateHz: number; // 0.05 to 4.0 Hz
  lfoDepth: number; // 0 to 100 %
  // Ping-Pong periodic swap
  swapIntervalSec: number; // 0.25 to 8.0 seconds
  swapSmoothMs: number; // 10 to 500 ms crossfade
  // 8D spatial extra
  reverbMix: number; // 0 to 60 %
  headShadow: number; // 0 to 100 %
  // Channel matrix
  swapStatic: boolean; // additional hard L/R swap in autopan/8d/bypass override
  gainLeftDb: number; // -24 to +6 dB
  gainRightDb: number; // -24 to +6 dB
  muteLeft: boolean;
  muteRight: boolean;
  invertPhaseLeft: boolean;
  invertPhaseRight: boolean;
  balance: number; // -100 (Left) to +100 (Right)
  stereoWidth: number; // 0 (Mono) to 200 (Wide)
  // 3-band EQ
  eqLowDb: number; // -12 to +12 dB
  eqMidDb: number; // -12 to +12 dB
  eqHighDb: number; // -12 to +12 dB
  // Master
  limiterEnabled: boolean;
  masterVolume: number; // 0 to 120 %
}

export interface DspPreset {
  id: string;
  name: string;
  description: string;
  builtIn?: boolean;
  settings: DspSettings;
}

export interface AudioMeterSnapshot {
  peakLeftDb: number;
  peakRightDb: number;
  rmsLeftDb: number;
  rmsRightDb: number;
  holdLeftDb: number;
  holdRightDb: number;
  correlation: number; // -1 to +1
  panPosition: number; // -1 (L) to +1 (R)
  isSwappedNow: boolean;
  leftWave: Float32Array;
  rightWave: Float32Array;
}

export interface LoadedTrackInfo {
  name: string;
  duration: number;
  sampleRate: number;
  channels: number;
  fileSizeBytes: number;
  peaksLeft: Float32Array;
  peaksRight: Float32Array;
}

export const DEFAULT_DSP_SETTINGS: DspSettings = {
  mode: DspMode.SWAP,
  lfoWaveform: LfoWaveform.SINE,
  lfoRateHz: 0.25,
  lfoDepth: 92,
  swapIntervalSec: 2.0,
  swapSmoothMs: 80,
  reverbMix: 26,
  headShadow: 55,
  swapStatic: false,
  gainLeftDb: 0,
  gainRightDb: 0,
  muteLeft: false,
  muteRight: false,
  invertPhaseLeft: false,
  invertPhaseRight: false,
  balance: 0,
  stereoWidth: 100,
  eqLowDb: 0,
  eqMidDb: 0,
  eqHighDb: 0,
  limiterEnabled: true,
  masterVolume: 85,
};

export const BUILTIN_PRESETS: DspPreset[] = [
  {
    id: 'swap-standard',
    name: 'Đảo kênh L ↔ R chuẩn',
    description: 'Hoán đổi trực tiếp kênh trái sang phải và ngược lại, giữ nguyên âm sắc.',
    builtIn: true,
    settings: {
      ...DEFAULT_DSP_SETTINGS,
      mode: DspMode.SWAP,
    },
  },
  {
    id: 'autopan-smooth',
    name: 'Auto-Pan mượt 4 giây',
    description: 'Âm thanh lượn êm giữa hai tai trái và phải theo sóng sin 0.25 Hz.',
    builtIn: true,
    settings: {
      ...DEFAULT_DSP_SETTINGS,
      mode: DspMode.AUTOPAN,
      lfoWaveform: LfoWaveform.SINE,
      lfoRateHz: 0.25,
      lfoDepth: 95,
    },
  },
  {
    id: 'pingpong-2s',
    name: 'Đảo luân phiên 2 giây',
    description: 'Cứ mỗi 2 giây lại đảo ngược vị trí L↔R với chuyển tiếp êm 80 ms.',
    builtIn: true,
    settings: {
      ...DEFAULT_DSP_SETTINGS,
      mode: DspMode.PINGPONG,
      swapIntervalSec: 2.0,
      swapSmoothMs: 80,
    },
  },
  {
    id: 'spatial-8d-club',
    name: '8D không gian tai nghe',
    description: 'Xoay vòng quanh đầu kết hợp mở rộng stereo và âm vang phòng nhẹ.',
    builtIn: true,
    settings: {
      ...DEFAULT_DSP_SETTINGS,
      mode: DspMode.SPATIAL_8D,
      lfoWaveform: LfoWaveform.SINE,
      lfoRateHz: 0.14,
      lfoDepth: 100,
      stereoWidth: 135,
      reverbMix: 34,
      headShadow: 65,
      eqLowDb: 1.5,
    },
  },
  {
    id: 'hard-flip-fast',
    name: 'Nhảy trái/phải nhanh',
    description: 'Đảo kênh tức thời bằng sóng vuông 1.2 Hz để kiểm tra tai nghe hoặc remix.',
    builtIn: true,
    settings: {
      ...DEFAULT_DSP_SETTINGS,
      mode: DspMode.AUTOPAN,
      lfoWaveform: LfoWaveform.SQUARE,
      lfoRateHz: 1.2,
      lfoDepth: 100,
    },
  },
  {
    id: 'mono-check',
    name: 'Gộp Mono kiểm pha',
    description: 'Đưa độ rộng stereo về 0% để kiểm tra hiện tượng triệt pha âm thanh.',
    builtIn: true,
    settings: {
      ...DEFAULT_DSP_SETTINGS,
      mode: DspMode.BYPASS,
      stereoWidth: 0,
    },
  },
];

export const MODE_LABELS: Record<DspMode, { short: string; full: string; desc: string }> = {
  [DspMode.SWAP]: {
    short: 'Đảo L ↔ R',
    full: 'Đảo kênh cố định (L ↔ R)',
    desc: 'Hoán đổi toàn bộ kênh trái sang tai phải và kênh phải sang tai trái.',
  },
  [DspMode.AUTOPAN]: {
    short: 'Auto-Pan',
    full: 'Đảo tự động theo sóng LFO',
    desc: 'Di chuyển âm thanh trái phải theo chu kỳ tần số và biên độ tùy chỉnh.',
  },
  [DspMode.PINGPONG]: {
    short: 'Luân phiên',
    full: 'Đảo chiều luân phiên (Ping-Pong)',
    desc: 'Tự động đảo ngược L↔R định kỳ theo số giây với crossfade chống nổ tiếng.',
  },
  [DspMode.SPATIAL_8D]: {
    short: '8D Không gian',
    full: 'Xoay không gian 8D',
    desc: 'Đảo trái phải kèm lọc bóng âm đầu (head-shadow), mở rộng stereo và âm vang.',
  },
  [DspMode.BYPASS]: {
    short: 'Gốc (A/B)',
    full: 'Âm thanh gốc (Bypass)',
    desc: 'Tắt bộ xử lý đảo kênh để so sánh trực tiếp trước và sau DSP.',
  },
};
