import {
  AudioMeterSnapshot,
  DEFAULT_DSP_SETTINGS,
  DspMode,
  DspSettings,
  LfoWaveform,
  LoadedTrackInfo,
  TestSignalType,
} from '../types/dsp';

export function dbToGain(db: number): number {
  return Math.pow(10, db / 20);
}

export function gainToDb(gain: number): number {
  if (gain <= 0.00001) return -90;
  return Math.max(-90, 20 * Math.log10(gain));
}

export function evalLfoWave(phase01: number, waveform: LfoWaveform): number {
  const p = ((phase01 % 1) + 1) % 1;
  switch (waveform) {
    case LfoWaveform.SINE:
      return Math.sin(p * Math.PI * 2);
    case LfoWaveform.TRIANGLE:
      return p < 0.25 ? p * 4 : p < 0.75 ? 2 - p * 4 : p * 4 - 4;
    case LfoWaveform.SQUARE:
      return p < 0.5 ? -1 : 1;
    case LfoWaveform.SAWTOOTH:
      return p * 2 - 1;
    default:
      return Math.sin(p * Math.PI * 2);
  }
}

export function createImpulseResponse(
  ctx: BaseAudioContext,
  durationSec = 1.6,
  decay = 2.4
): AudioBuffer {
  const rate = ctx.sampleRate;
  const length = Math.max(1, Math.floor(rate * durationSec));
  const impulse = ctx.createBuffer(2, length, rate);
  for (let ch = 0; ch < 2; ch++) {
    const data = impulse.getChannelData(ch);
    let last = 0;
    for (let i = 0; i < length; i++) {
      const white = Math.random() * 2 - 1;
      // Gentle low-pass damping for natural room tail
      last = last * 0.45 + white * 0.55;
      data[i] = last * Math.pow(1 - i / length, decay) * 0.45;
    }
  }
  return impulse;
}

export class StereoDspEngine {
  private ctx: AudioContext | null = null;
  private settings: DspSettings = { ...DEFAULT_DSP_SETTINGS };

  // Source management
  private audioBuffer: AudioBuffer | null = null;
  private bufferSource: AudioBufferSourceNode | null = null;
  private sourceType: 'file' | 'test' = 'test';
  private testSignalType: TestSignalType = TestSignalType.LR_CHECK;
  private testTimer: number | null = null;
  private testStep = 0;
  private pinkNoiseNode: AudioBufferSourceNode | null = null;
  private dualOscNodes: { oscL: OscillatorNode; oscR: OscillatorNode; gL: GainNode; gR: GainNode } | null = null;

  // Playback state
  private isPlaying = false;
  private loop = true;
  private startOffset = 0;
  private startedAtCtxTime = 0;

  // DSP nodes
  private inputBus: GainNode | null = null;
  private preSplitter: ChannelSplitterNode | null = null;
  private mLL: GainNode | null = null;
  private mLR: GainNode | null = null;
  private mRL: GainNode | null = null;
  private mRR: GainNode | null = null;
  private postSwapMerger: ChannelMergerNode | null = null;

  // Mid/Side width matrix
  private msSplitter: ChannelSplitterNode | null = null;
  private msMidL: GainNode | null = null;
  private msMidR: GainNode | null = null;
  private msSideL: GainNode | null = null;
  private msSideR: GainNode | null = null;
  private msMidSum: GainNode | null = null;
  private msSideSum: GainNode | null = null;
  private msSideGain: GainNode | null = null;
  private msMidOutL: GainNode | null = null;
  private msMidOutR: GainNode | null = null;
  private msSideOutL: GainNode | null = null;
  private msSideOutR: GainNode | null = null;
  private msMerger: ChannelMergerNode | null = null;

  // EQ & Head shadow
  private headShadowFilter: BiquadFilterNode | null = null;
  private eqLow: BiquadFilterNode | null = null;
  private eqMid: BiquadFilterNode | null = null;
  private eqHigh: BiquadFilterNode | null = null;

  // Pan & Reverb
  private pannerNode: StereoPannerNode | null = null;
  private dryGain: GainNode | null = null;
  private wetGain: GainNode | null = null;
  private convolver: ConvolverNode | null = null;

  // Channel gain, phase, mute, balance
  private chSplitter: ChannelSplitterNode | null = null;
  private chGainL: GainNode | null = null;
  private chGainR: GainNode | null = null;
  private chMerger: ChannelMergerNode | null = null;

  // Master & limiter
  private limiter: DynamicsCompressorNode | null = null;
  private masterGain: GainNode | null = null;

  // Metering analysers
  private meterSplitter: ChannelSplitterNode | null = null;
  private analyserL: AnalyserNode | null = null;
  private analyserR: AnalyserNode | null = null;
  private leftWaveBuf = new Float32Array(512);
  private rightWaveBuf = new Float32Array(512);
  private holdLeftDb = -90;
  private holdRightDb = -90;
  private holdResetAt = 0;

  // Modulation loop
  private modInterval: number | null = null;
  private modPhase = 0;
  private lastModTime = 0;
  private currentPan = 0;
  private currentSwapped = false;
  private pingPongElapsed = 0;
  private pingPongState = false;

  private ensureContext(): AudioContext {
    if (!this.ctx) {
      const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      this.ctx = new AudioCtx();
      this.buildGraph(this.ctx);
      this.applyStaticParams();
      this.startModulationLoop();
    }
    return this.ctx;
  }

  private buildGraph(ctx: AudioContext): void {
    this.inputBus = ctx.createGain();
    this.inputBus.channelCount = 2;
    this.inputBus.channelCountMode = 'explicit';

    // 2x2 Stereo Swap / Crossfeed Matrix:
    // outL = inL * mLL + inR * mRL
    // outR = inL * mLR + inR * mRR
    this.preSplitter = ctx.createChannelSplitter(2);
    this.mLL = ctx.createGain();
    this.mLR = ctx.createGain();
    this.mRL = ctx.createGain();
    this.mRR = ctx.createGain();
    this.postSwapMerger = ctx.createChannelMerger(2);

    this.inputBus.connect(this.preSplitter);
    this.preSplitter.connect(this.mLL, 0);
    this.preSplitter.connect(this.mLR, 0);
    this.preSplitter.connect(this.mRL, 1);
    this.preSplitter.connect(this.mRR, 1);
    this.mLL.connect(this.postSwapMerger, 0, 0);
    this.mRL.connect(this.postSwapMerger, 0, 0);
    this.mLR.connect(this.postSwapMerger, 0, 1);
    this.mRR.connect(this.postSwapMerger, 0, 1);

    // Mid/Side Stereo Width Matrix
    this.msSplitter = ctx.createChannelSplitter(2);
    this.msMidL = ctx.createGain();
    this.msMidR = ctx.createGain();
    this.msMidL.gain.value = 0.5;
    this.msMidR.gain.value = 0.5;

    this.msSideL = ctx.createGain();
    this.msSideR = ctx.createGain();
    this.msSideL.gain.value = 0.5;
    this.msSideR.gain.value = -0.5;

    this.msMidSum = ctx.createGain();
    this.msSideSum = ctx.createGain();
    this.msSideGain = ctx.createGain();
    this.msSideGain.gain.value = 1.0;

    this.msMidOutL = ctx.createGain();
    this.msMidOutR = ctx.createGain();
    this.msSideOutL = ctx.createGain();
    this.msSideOutR = ctx.createGain();
    this.msMidOutL.gain.value = 1.0;
    this.msMidOutR.gain.value = 1.0;
    this.msSideOutL.gain.value = 1.0;
    this.msSideOutR.gain.value = -1.0;

    this.msMerger = ctx.createChannelMerger(2);

    this.postSwapMerger.connect(this.msSplitter);
    this.msSplitter.connect(this.msMidL, 0);
    this.msSplitter.connect(this.msMidR, 1);
    this.msSplitter.connect(this.msSideL, 0);
    this.msSplitter.connect(this.msSideR, 1);

    this.msMidL.connect(this.msMidSum);
    this.msMidR.connect(this.msMidSum);
    this.msSideL.connect(this.msSideSum);
    this.msSideR.connect(this.msSideSum);
    this.msSideSum.connect(this.msSideGain);

    this.msMidSum.connect(this.msMidOutL);
    this.msMidSum.connect(this.msMidOutR);
    this.msSideGain.connect(this.msSideOutL);
    this.msSideGain.connect(this.msSideOutR);

    this.msMidOutL.connect(this.msMerger, 0, 0);
    this.msSideOutL.connect(this.msMerger, 0, 0);
    this.msMidOutR.connect(this.msMerger, 0, 1);
    this.msSideOutR.connect(this.msMerger, 0, 1);

    // 3-band EQ + Head shadow filter (for 8D)
    this.headShadowFilter = ctx.createBiquadFilter();
    this.headShadowFilter.type = 'lowpass';
    this.headShadowFilter.frequency.value = 20000;
    this.headShadowFilter.Q.value = 0.7;

    this.eqLow = ctx.createBiquadFilter();
    this.eqLow.type = 'lowshelf';
    this.eqLow.frequency.value = 120;

    this.eqMid = ctx.createBiquadFilter();
    this.eqMid.type = 'peaking';
    this.eqMid.frequency.value = 1200;
    this.eqMid.Q.value = 1.0;

    this.eqHigh = ctx.createBiquadFilter();
    this.eqHigh.type = 'highshelf';
    this.eqHigh.frequency.value = 7500;

    this.msMerger.connect(this.eqLow);
    this.eqLow.connect(this.eqMid);
    this.eqMid.connect(this.eqHigh);
    this.eqHigh.connect(this.headShadowFilter);

    // Stereo panner for Auto-Pan / 8D
    this.pannerNode = ctx.createStereoPanner();
    this.headShadowFilter.connect(this.pannerNode);

    // Per-channel gain, phase invert, mute, balance
    this.chSplitter = ctx.createChannelSplitter(2);
    this.chGainL = ctx.createGain();
    this.chGainR = ctx.createGain();
    this.chMerger = ctx.createChannelMerger(2);

    this.pannerNode.connect(this.chSplitter);
    this.chSplitter.connect(this.chGainL, 0);
    this.chSplitter.connect(this.chGainR, 1);
    this.chGainL.connect(this.chMerger, 0, 0);
    this.chGainR.connect(this.chMerger, 0, 1);

    // Dry / Reverb parallel mix (for 8D mode)
    this.dryGain = ctx.createGain();
    this.wetGain = ctx.createGain();
    this.convolver = ctx.createConvolver();
    this.convolver.buffer = createImpulseResponse(ctx, 1.5, 2.5);

    this.dryGain.gain.value = 1.0;
    this.wetGain.gain.value = 0.0;

    const mixBus = ctx.createGain();
    this.chMerger.connect(this.dryGain);
    this.chMerger.connect(this.convolver);
    this.convolver.connect(this.wetGain);
    this.dryGain.connect(mixBus);
    this.wetGain.connect(mixBus);

    // Limiter & Master Gain
    this.limiter = ctx.createDynamicsCompressor();
    this.limiter.threshold.value = -1.5;
    this.limiter.knee.value = 6;
    this.limiter.ratio.value = 12;
    this.limiter.attack.value = 0.003;
    this.limiter.release.value = 0.12;

    this.masterGain = ctx.createGain();
    mixBus.connect(this.limiter);
    this.limiter.connect(this.masterGain);
    this.masterGain.connect(ctx.destination);

    // Metering analysers on post-DSP stereo signal
    this.meterSplitter = ctx.createChannelSplitter(2);
    this.analyserL = ctx.createAnalyser();
    this.analyserR = ctx.createAnalyser();
    this.analyserL.fftSize = 1024;
    this.analyserR.fftSize = 1024;
    this.analyserL.smoothingTimeConstant = 0.65;
    this.analyserR.smoothingTimeConstant = 0.65;

    this.masterGain.connect(this.meterSplitter);
    this.meterSplitter.connect(this.analyserL, 0);
    this.meterSplitter.connect(this.analyserR, 1);
  }

  public updateSettings(next: DspSettings): void {
    this.settings = { ...next };
    if (this.ctx) {
      this.applyStaticParams();
    }
  }

  private applyStaticParams(): void {
    if (!this.ctx || !this.msSideGain || !this.eqLow || !this.eqMid || !this.eqHigh || !this.masterGain || !this.limiter) {
      return;
    }
    const now = this.ctx.currentTime;
    const s = this.settings;
    const isBypass = s.mode === DspMode.BYPASS;

    // Width (0% mono -> 200% wide)
    const widthFactor = isBypass ? 1.0 : s.stereoWidth / 100;
    this.msSideGain.gain.setTargetAtTime(widthFactor, now, 0.025);

    // EQ
    this.eqLow.gain.setTargetAtTime(isBypass ? 0 : s.eqLowDb, now, 0.025);
    this.eqMid.gain.setTargetAtTime(isBypass ? 0 : s.eqMidDb, now, 0.025);
    this.eqHigh.gain.setTargetAtTime(isBypass ? 0 : s.eqHighDb, now, 0.025);

    // Balance & per-channel gain/mute/phase
    const bal = s.balance / 100; // -1 to +1
    const balL = bal > 0 ? Math.cos((bal * Math.PI) / 2) : 1;
    const balR = bal < 0 ? Math.cos((-bal * Math.PI) / 2) : 1;

    const gL = s.muteLeft ? 0 : dbToGain(s.gainLeftDb) * balL * (s.invertPhaseLeft ? -1 : 1);
    const gR = s.muteRight ? 0 : dbToGain(s.gainRightDb) * balR * (s.invertPhaseRight ? -1 : 1);

    this.chGainL?.gain.setTargetAtTime(gL, now, 0.02);
    this.chGainR?.gain.setTargetAtTime(gR, now, 0.02);

    // Limiter
    if (s.limiterEnabled) {
      this.limiter.ratio.setTargetAtTime(12, now, 0.02);
      this.limiter.threshold.setTargetAtTime(-1.5, now, 0.02);
    } else {
      this.limiter.ratio.setTargetAtTime(1, now, 0.02);
      this.limiter.threshold.setTargetAtTime(0, now, 0.02);
    }

    // Master volume
    this.masterGain.gain.setTargetAtTime(s.masterVolume / 100, now, 0.02);

    // Static reverb mix
    const wet = s.mode === DspMode.SPATIAL_8D ? s.reverbMix / 100 : 0;
    this.wetGain?.gain.setTargetAtTime(wet, now, 0.05);
    this.dryGain?.gain.setTargetAtTime(1 - wet * 0.4, now, 0.05);

    // Immediate swap matrix update for non-pingpong modes
    if (s.mode === DspMode.SWAP) {
      this.setSwapCrossfade(1, 0.025);
      this.pannerNode?.pan.setTargetAtTime(0, now, 0.03);
      this.headShadowFilter?.frequency.setTargetAtTime(20000, now, 0.05);
      this.currentPan = 0;
      this.currentSwapped = true;
    } else if (s.mode === DspMode.BYPASS) {
      this.setSwapCrossfade(0, 0.025);
      this.pannerNode?.pan.setTargetAtTime(0, now, 0.03);
      this.headShadowFilter?.frequency.setTargetAtTime(20000, now, 0.05);
      this.currentPan = 0;
      this.currentSwapped = false;
    } else if (s.mode === DspMode.AUTOPAN || s.mode === DspMode.SPATIAL_8D) {
      this.setSwapCrossfade(s.swapStatic ? 1 : 0, 0.025);
      this.currentSwapped = s.swapStatic;
    }
  }

  private setSwapCrossfade(swapAmount01: number, timeConst: number): void {
    if (!this.ctx || !this.mLL || !this.mLR || !this.mRL || !this.mRR) return;
    const now = this.ctx.currentTime;
    const a = Math.max(0, Math.min(1, swapAmount01));
    const straight = Math.cos(a * Math.PI * 0.5);
    const crossed = Math.sin(a * Math.PI * 0.5);
    this.mLL.gain.setTargetAtTime(straight, now, timeConst);
    this.mRR.gain.setTargetAtTime(straight, now, timeConst);
    this.mLR.gain.setTargetAtTime(crossed, now, timeConst);
    this.mRL.gain.setTargetAtTime(crossed, now, timeConst);
  }

  private startModulationLoop(): void {
    if (this.modInterval !== null) return;
    this.lastModTime = performance.now();
    this.modInterval = window.setInterval(() => {
      const nowPerf = performance.now();
      const dt = Math.min(0.1, (nowPerf - this.lastModTime) / 1000);
      this.lastModTime = nowPerf;
      if (!this.ctx || !this.pannerNode || !this.headShadowFilter) return;

      const s = this.settings;
      const nowCtx = this.ctx.currentTime;

      if (this.isPlaying) {
        this.modPhase = (this.modPhase + dt * s.lfoRateHz) % 1;
        this.pingPongElapsed += dt;
      }

      if (s.mode === DspMode.AUTOPAN) {
        const wave = evalLfoWave(this.modPhase, s.lfoWaveform);
        const pan = wave * (s.lfoDepth / 100);
        this.pannerNode.pan.setTargetAtTime(pan, nowCtx, s.lfoWaveform === LfoWaveform.SQUARE ? 0.008 : 0.02);
        this.headShadowFilter.frequency.setTargetAtTime(20000, nowCtx, 0.05);
        this.currentPan = pan;
        this.currentSwapped = s.swapStatic;
      } else if (s.mode === DspMode.SPATIAL_8D) {
        const pan = Math.sin(this.modPhase * Math.PI * 2) * (s.lfoDepth / 100);
        // Simulate listener's head orbiting behind/front via subtle cosine lowpass sweep
        const frontBack = Math.cos(this.modPhase * Math.PI * 2); // +1 front, -1 back
        const rearAmount = Math.max(0, -frontBack) * (s.headShadow / 100);
        const cutoff = 20000 * Math.pow(2400 / 20000, rearAmount);
        this.pannerNode.pan.setTargetAtTime(pan, nowCtx, 0.025);
        this.headShadowFilter.frequency.setTargetAtTime(cutoff, nowCtx, 0.04);
        this.currentPan = pan;
        this.currentSwapped = s.swapStatic;
      } else if (s.mode === DspMode.PINGPONG) {
        if (this.isPlaying && this.pingPongElapsed >= s.swapIntervalSec) {
          this.pingPongElapsed = this.pingPongElapsed % s.swapIntervalSec;
          this.pingPongState = !this.pingPongState;
        }
        const tau = Math.max(0.008, s.swapSmoothMs / 1000 / 3);
        this.setSwapCrossfade(this.pingPongState ? 1 : 0, tau);
        this.pannerNode.pan.setTargetAtTime(0, nowCtx, 0.03);
        this.headShadowFilter.frequency.setTargetAtTime(20000, nowCtx, 0.05);
        this.currentSwapped = this.pingPongState;
        this.currentPan = this.pingPongState ? 0.85 : -0.85;
      }
    }, 20);
  }

  public async loadFile(file: File): Promise<LoadedTrackInfo> {
    const ctx = this.ensureContext();
    const arrayBuffer = await file.arrayBuffer();
    const decoded = await ctx.decodeAudioData(arrayBuffer);
    this.stopSources();
    this.audioBuffer = decoded;
    this.sourceType = 'file';
    this.startOffset = 0;

    const peaksCount = 240;
    const peaksLeft = this.extractPeaks(decoded, 0, peaksCount);
    const peaksRight = decoded.numberOfChannels > 1 ? this.extractPeaks(decoded, 1, peaksCount) : peaksLeft.slice();

    if (this.isPlaying) {
      this.startBufferSource(0);
    }

    return {
      name: file.name,
      duration: decoded.duration,
      sampleRate: decoded.sampleRate,
      channels: decoded.numberOfChannels,
      fileSizeBytes: file.size,
      peaksLeft,
      peaksRight,
    };
  }

  private extractPeaks(buffer: AudioBuffer, channel: number, count: number): Float32Array {
    const data = buffer.getChannelData(Math.min(channel, buffer.numberOfChannels - 1));
    const block = Math.max(1, Math.floor(data.length / count));
    const peaks = new Float32Array(count);
    for (let i = 0; i < count; i++) {
      let max = 0;
      const start = i * block;
      const end = Math.min(data.length, start + block);
      const step = Math.max(1, Math.floor((end - start) / 128));
      for (let j = start; j < end; j += step) {
        const v = Math.abs(data[j]);
        if (v > max) max = v;
      }
      peaks[i] = max;
    }
    return peaks;
  }

  public getAudioBuffer(): AudioBuffer | null {
    return this.audioBuffer;
  }

  public setSourceType(type: 'file' | 'test', testType?: TestSignalType): void {
    const wasPlaying = this.isPlaying;
    this.stopSources();
    this.sourceType = type;
    if (testType) this.testSignalType = testType;
    if (wasPlaying) {
      this.play();
    }
  }

  public setTestSignalType(type: TestSignalType): void {
    this.testSignalType = type;
    if (this.isPlaying && this.sourceType === 'test') {
      this.stopSources();
      this.startTestSignal();
    }
  }

  public setLoop(loop: boolean): void {
    this.loop = loop;
    if (this.bufferSource) {
      this.bufferSource.loop = loop;
    }
  }

  public async play(): Promise<void> {
    const ctx = this.ensureContext();
    if (ctx.state === 'suspended') {
      await ctx.resume();
    }
    this.stopSources();
    this.isPlaying = true;
    this.pingPongElapsed = 0;

    if (this.sourceType === 'file' && this.audioBuffer) {
      this.startBufferSource(this.startOffset);
    } else {
      this.sourceType = 'test';
      this.startTestSignal();
    }
  }

  public pause(): void {
    if (!this.isPlaying) return;
    if (this.sourceType === 'file' && this.ctx && this.audioBuffer) {
      const elapsed = this.ctx.currentTime - this.startedAtCtxTime;
      const pos = this.startOffset + elapsed;
      this.startOffset = this.loop ? pos % this.audioBuffer.duration : Math.min(pos, this.audioBuffer.duration);
    }
    this.isPlaying = false;
    this.stopSources();
  }

  public seek(timeSec: number): void {
    if (!this.audioBuffer) return;
    const clamped = Math.max(0, Math.min(timeSec, this.audioBuffer.duration));
    this.startOffset = clamped;
    if (this.isPlaying && this.sourceType === 'file') {
      this.stopSources();
      this.startBufferSource(clamped);
    }
  }

  public getCurrentTime(): number {
    if (!this.ctx || !this.audioBuffer || this.sourceType !== 'file') return 0;
    if (!this.isPlaying) return this.startOffset;
    const pos = this.startOffset + (this.ctx.currentTime - this.startedAtCtxTime);
    return this.loop ? pos % this.audioBuffer.duration : Math.min(pos, this.audioBuffer.duration);
  }

  private startBufferSource(offset: number): void {
    if (!this.ctx || !this.inputBus || !this.audioBuffer) return;
    const src = this.ctx.createBufferSource();
    src.buffer = this.audioBuffer;
    src.loop = this.loop;
    src.connect(this.inputBus);
    src.onended = () => {
      if (this.bufferSource === src && !this.loop) {
        this.isPlaying = false;
        this.startOffset = 0;
      }
    };
    this.startedAtCtxTime = this.ctx.currentTime;
    src.start(0, offset);
    this.bufferSource = src;
  }

  private stopSources(): void {
    if (this.bufferSource) {
      try {
        this.bufferSource.onended = null;
        this.bufferSource.stop();
        this.bufferSource.disconnect();
      } catch {
        // Ignore already stopped source
      }
      this.bufferSource = null;
    }
    if (this.testTimer !== null) {
      window.clearInterval(this.testTimer);
      this.testTimer = null;
    }
    if (this.pinkNoiseNode) {
      try {
        this.pinkNoiseNode.stop();
        this.pinkNoiseNode.disconnect();
      } catch {
        // Ignore
      }
      this.pinkNoiseNode = null;
    }
    if (this.dualOscNodes) {
      try {
        this.dualOscNodes.oscL.stop();
        this.dualOscNodes.oscR.stop();
        this.dualOscNodes.gL.disconnect();
        this.dualOscNodes.gR.disconnect();
      } catch {
        // Ignore
      }
      this.dualOscNodes = null;
    }
  }

  private startTestSignal(): void {
    if (!this.ctx || !this.inputBus) return;
    const ctx = this.ctx;
    this.testStep = 0;

    if (this.testSignalType === TestSignalType.LR_CHECK) {
      const triggerPulse = () => {
        if (!this.ctx || !this.inputBus || !this.isPlaying) return;
        const now = this.ctx.currentTime;
        const isLeft = this.testStep % 2 === 0;
        const freq = isLeft ? 440 : 659.25; // A4 Left, E5 Right
        const doubleBeat = this.testStep % 2 === 1; // Double beep for Right!

        const merger = this.ctx.createChannelMerger(2);
        merger.connect(this.inputBus);

        const playBlip = (startTime: number, dur: number, pitch: number) => {
          const osc = this.ctx!.createOscillator();
          const gain = this.ctx!.createGain();
          osc.type = 'triangle';
          osc.frequency.setValueAtTime(pitch, startTime);
          osc.frequency.exponentialRampToValueAtTime(pitch * 0.985, startTime + dur);

          gain.gain.setValueAtTime(0.0001, startTime);
          gain.gain.linearRampToValueAtTime(0.32, startTime + 0.015);
          gain.gain.exponentialRampToValueAtTime(0.0001, startTime + dur);

          osc.connect(gain);
          gain.connect(merger, 0, isLeft ? 0 : 1);
          osc.start(startTime);
          osc.stop(startTime + dur + 0.02);
        };

        playBlip(now, 0.34, freq);
        if (doubleBeat) {
          playBlip(now + 0.22, 0.26, freq * 1.12);
        }
        this.testStep++;
      };

      triggerPulse();
      this.testTimer = window.setInterval(triggerPulse, 950);
    } else if (this.testSignalType === TestSignalType.STEREO_CHORD) {
      const chords = [
        [220, 261.63, 329.63, 392.0], // Am7
        [174.61, 220, 261.63, 329.63], // Fmaj7
        [196.0, 246.94, 293.66, 392.0], // G
        [164.81, 196.0, 246.94, 329.63], // Em7
      ];
      const triggerChord = () => {
        if (!this.ctx || !this.inputBus || !this.isPlaying) return;
        const now = this.ctx.currentTime;
        const chord = chords[this.testStep % chords.length];
        chord.forEach((f, idx) => {
          const osc = this.ctx!.createOscillator();
          const pan = this.ctx!.createStereoPanner();
          const g = this.ctx!.createGain();
          const filter = this.ctx!.createBiquadFilter();
          osc.type = idx % 2 === 0 ? 'sawtooth' : 'triangle';
          osc.frequency.value = f;
          filter.type = 'lowpass';
          filter.frequency.setValueAtTime(900 + idx * 350, now);
          pan.pan.value = (idx / (chord.length - 1) - 0.5) * 1.1;

          g.gain.setValueAtTime(0.0001, now);
          g.gain.linearRampToValueAtTime(0.085, now + 0.25);
          g.gain.exponentialRampToValueAtTime(0.0001, now + 2.3);

          osc.connect(filter);
          filter.connect(g);
          g.connect(pan);
          pan.connect(this.inputBus!);
          osc.start(now);
          osc.stop(now + 2.35);
        });
        this.testStep++;
      };
      triggerChord();
      this.testTimer = window.setInterval(triggerChord, 2100);
    } else if (this.testSignalType === TestSignalType.DUAL_TONE) {
      const merger = ctx.createChannelMerger(2);
      const oscL = ctx.createOscillator();
      const oscR = ctx.createOscillator();
      const gL = ctx.createGain();
      const gR = ctx.createGain();
      oscL.type = 'sine';
      oscR.type = 'sine';
      oscL.frequency.value = 330; // E4 Left
      oscR.frequency.value = 554.37; // C#5 Right
      gL.gain.value = 0.22;
      gR.gain.value = 0.22;
      oscL.connect(gL);
      oscR.connect(gR);
      gL.connect(merger, 0, 0);
      gR.connect(merger, 0, 1);
      merger.connect(this.inputBus);
      oscL.start();
      oscR.start();
      this.dualOscNodes = { oscL, oscR, gL, gR };
    } else if (this.testSignalType === TestSignalType.PINK_NOISE) {
      const len = ctx.sampleRate * 3;
      const buf = ctx.createBuffer(2, len, ctx.sampleRate);
      for (let ch = 0; ch < 2; ch++) {
        const out = buf.getChannelData(ch);
        let b0 = 0, b1 = 0, b2 = 0, b3 = 0, b4 = 0, b5 = 0, b6 = 0;
        for (let i = 0; i < len; i++) {
          const white = Math.random() * 2 - 1;
          b0 = 0.99886 * b0 + white * 0.0555179;
          b1 = 0.99332 * b1 + white * 0.0750759;
          b2 = 0.96900 * b2 + white * 0.1538520;
          b3 = 0.86650 * b3 + white * 0.3104856;
          b4 = 0.55000 * b4 + white * 0.5329522;
          b5 = -0.7616 * b5 - white * 0.0168980;
          out[i] = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362) * 0.045;
          b6 = white * 0.115926;
        }
      }
      const src = ctx.createBufferSource();
      src.buffer = buf;
      src.loop = true;
      src.connect(this.inputBus);
      src.start();
      this.pinkNoiseNode = src;
    }
  }

  public getMeterSnapshot(): AudioMeterSnapshot {
    if (!this.analyserL || !this.analyserR) {
      return {
        peakLeftDb: -90,
        peakRightDb: -90,
        rmsLeftDb: -90,
        rmsRightDb: -90,
        holdLeftDb: -90,
        holdRightDb: -90,
        correlation: 1,
        panPosition: this.currentPan,
        isSwappedNow: this.currentSwapped,
        leftWave: this.leftWaveBuf,
        rightWave: this.rightWaveBuf,
      };
    }

    this.analyserL.getFloatTimeDomainData(this.leftWaveBuf);
    this.analyserR.getFloatTimeDomainData(this.rightWaveBuf);

    let peakL = 0, peakR = 0;
    let sumL = 0, sumR = 0, sumLR = 0;
    const len = this.leftWaveBuf.length;
    for (let i = 0; i < len; i++) {
      const l = this.leftWaveBuf[i];
      const r = this.rightWaveBuf[i];
      const al = Math.abs(l);
      const ar = Math.abs(r);
      if (al > peakL) peakL = al;
      if (ar > peakR) peakR = ar;
      sumL += l * l;
      sumR += r * r;
      sumLR += l * r;
    }

    const peakLeftDb = gainToDb(peakL);
    const peakRightDb = gainToDb(peakR);
    const rmsLeftDb = gainToDb(Math.sqrt(sumL / len));
    const rmsRightDb = gainToDb(Math.sqrt(sumR / len));
    const denom = Math.sqrt(sumL * sumR);
    const correlation = denom > 1e-8 ? Math.max(-1, Math.min(1, sumLR / denom)) : 0;

    const now = performance.now();
    if (peakLeftDb > this.holdLeftDb || now > this.holdResetAt) {
      this.holdLeftDb = peakLeftDb;
    }
    if (peakRightDb > this.holdRightDb || now > this.holdResetAt) {
      this.holdRightDb = peakRightDb;
    }
    if (now > this.holdResetAt) {
      this.holdResetAt = now + 1800;
    }

    return {
      peakLeftDb,
      peakRightDb,
      rmsLeftDb,
      rmsRightDb,
      holdLeftDb: this.holdLeftDb,
      holdRightDb: this.holdRightDb,
      correlation,
      panPosition: this.currentPan,
      isSwappedNow: this.currentSwapped,
      leftWave: this.leftWaveBuf,
      rightWave: this.rightWaveBuf,
    };
  }

  public getIsPlaying(): boolean {
    return this.isPlaying;
  }

  public dispose(): void {
    this.stopSources();
    if (this.modInterval !== null) {
      window.clearInterval(this.modInterval);
      this.modInterval = null;
    }
    if (this.ctx) {
      this.ctx.close().catch(() => {});
      this.ctx = null;
    }
  }
}
