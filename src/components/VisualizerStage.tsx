import React, { useEffect, useRef } from 'react';
import { StereoDspEngine } from '../audio/dspEngine';
import { DspMode, DspSettings, LoadedTrackInfo } from '../types/dsp';

interface VisualizerStageProps {
  engine: StereoDspEngine;
  settings: DspSettings;
  isPlaying: boolean;
  track: LoadedTrackInfo | null;
  currentTime: number;
  onSeek: (sec: number) => void;
}

function formatTime(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) return '00:00';
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

function dbToPercent(db: number): number {
  const clamped = Math.max(-60, Math.min(0, db));
  return ((clamped + 60) / 60) * 100;
}

export const VisualizerStage: React.FC<VisualizerStageProps> = ({
  engine,
  settings,
  isPlaying,
  track,
  currentTime,
  onSeek,
}) => {
  const scopeCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const vectorCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const panArcCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const barLRef = useRef<HTMLDivElement | null>(null);
  const barRRef = useRef<HTMLDivElement | null>(null);
  const holdLRef = useRef<HTMLDivElement | null>(null);
  const holdRRef = useRef<HTMLDivElement | null>(null);
  const dbLTextRef = useRef<HTMLSpanElement | null>(null);
  const dbRTextRef = useRef<HTMLSpanElement | null>(null);
  const corrTextRef = useRef<HTMLSpanElement | null>(null);
  const panTextRef = useRef<HTMLSpanElement | null>(null);
  const swapStateRef = useRef<HTMLSpanElement | null>(null);

  useEffect(() => {
    let rafId = 0;

    const draw = () => {
      const snap = engine.getMeterSnapshot();

      // Update dBFS bars and readouts directly via refs to avoid React re-render jitter
      const pctL = dbToPercent(snap.rmsLeftDb);
      const pctR = dbToPercent(snap.rmsRightDb);
      const holdPctL = dbToPercent(snap.holdLeftDb);
      const holdPctR = dbToPercent(snap.holdRightDb);

      if (barLRef.current) barLRef.current.style.width = `${pctL}%`;
      if (barRRef.current) barRRef.current.style.width = `${pctR}%`;
      if (holdLRef.current) holdLRef.current.style.left = `${holdPctL}%`;
      if (holdRRef.current) holdRRef.current.style.left = `${holdPctR}%`;

      if (dbLTextRef.current) {
        dbLTextRef.current.textContent =
          snap.peakLeftDb <= -80 ? '-∞ dB' : `${snap.peakLeftDb.toFixed(1)} dB`;
      }
      if (dbRTextRef.current) {
        dbRTextRef.current.textContent =
          snap.peakRightDb <= -80 ? '-∞ dB' : `${snap.peakRightDb.toFixed(1)} dB`;
      }
      if (corrTextRef.current) {
        corrTextRef.current.textContent =
          (snap.correlation >= 0 ? '+' : '') + snap.correlation.toFixed(2);
      }
      if (panTextRef.current) {
        const pct = Math.round(Math.abs(snap.panPosition) * 100);
        if (pct < 3) panTextRef.current.textContent = 'Giữa (C)';
        else if (snap.panPosition < 0) panTextRef.current.textContent = `Trái ${pct}%`;
        else panTextRef.current.textContent = `Phải ${pct}%`;
      }
      if (swapStateRef.current) {
        swapStateRef.current.textContent = snap.isSwappedNow
          ? 'Đang đảo L → R'
          : 'Đường thẳng L → L';
      }

      // 1. Draw Dual-Channel Oscilloscope
      const scopeCanvas = scopeCanvasRef.current;
      if (scopeCanvas) {
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        const w = scopeCanvas.clientWidth;
        const h = scopeCanvas.clientHeight;
        if (w > 0 && h > 0) {
          if (scopeCanvas.width !== Math.round(w * dpr) || scopeCanvas.height !== Math.round(h * dpr)) {
            scopeCanvas.width = Math.round(w * dpr);
            scopeCanvas.height = Math.round(h * dpr);
          }
          const ctx = scopeCanvas.getContext('2d');
          if (ctx) {
            ctx.save();
            ctx.scale(dpr, dpr);
            ctx.fillStyle = '#0B0F17';
            ctx.fillRect(0, 0, w, h);

            // Calibration grid
            ctx.strokeStyle = '#192231';
            ctx.lineWidth = 1;
            for (let g = 1; g < 4; g++) {
              const y = (h / 4) * g;
              ctx.beginPath();
              ctx.moveTo(0, y);
              ctx.lineTo(w, y);
              ctx.stroke();
            }
            for (let g = 1; g < 8; g++) {
              const x = (w / 8) * g;
              ctx.beginPath();
              ctx.moveTo(x, 0);
              ctx.lineTo(x, h);
              ctx.stroke();
            }

            // Center zero line
            ctx.strokeStyle = '#263348';
            ctx.beginPath();
            ctx.moveTo(0, h / 2);
            ctx.lineTo(w, h / 2);
            ctx.stroke();

            const left = snap.leftWave;
            const right = snap.rightWave;
            const step = w / (left.length - 1);

            // Left channel waveform (Cyan)
            ctx.strokeStyle = '#06B6D4';
            ctx.lineWidth = 1.75;
            ctx.beginPath();
            for (let i = 0; i < left.length; i++) {
              const x = i * step;
              const y = h / 2 - left[i] * (h * 0.42);
              if (i === 0) ctx.moveTo(x, y);
              else ctx.lineTo(x, y);
            }
            ctx.stroke();

            // Right channel waveform (Amber)
            ctx.strokeStyle = '#F59E0B';
            ctx.lineWidth = 1.5;
            ctx.beginPath();
            for (let i = 0; i < right.length; i++) {
              const x = i * step;
              const y = h / 2 - right[i] * (h * 0.42);
              if (i === 0) ctx.moveTo(x, y);
              else ctx.lineTo(x, y);
            }
            ctx.stroke();

            ctx.restore();
          }
        }
      }

      // 2. Draw Lissajous Stereo Vectorscope (Goniometer)
      const vecCanvas = vectorCanvasRef.current;
      if (vecCanvas) {
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        const w = vecCanvas.clientWidth;
        const h = vecCanvas.clientHeight;
        if (w > 0 && h > 0) {
          if (vecCanvas.width !== Math.round(w * dpr) || vecCanvas.height !== Math.round(h * dpr)) {
            vecCanvas.width = Math.round(w * dpr);
            vecCanvas.height = Math.round(h * dpr);
          }
          const ctx = vecCanvas.getContext('2d');
          if (ctx) {
            ctx.save();
            ctx.scale(dpr, dpr);
            ctx.fillStyle = '#0B0F17';
            ctx.fillRect(0, 0, w, h);

            const cx = w / 2;
            const cy = h / 2;
            const rad = Math.min(w, h) * 0.41;

            // Crosshair guides (Mid, Side, L, R axes)
            ctx.strokeStyle = '#1B2434';
            ctx.lineWidth = 1;
            ctx.beginPath();
            ctx.arc(cx, cy, rad, 0, Math.PI * 2);
            ctx.stroke();
            ctx.beginPath();
            ctx.moveTo(cx, cy - rad);
            ctx.lineTo(cx, cy + rad);
            ctx.moveTo(cx - rad, cy);
            ctx.lineTo(cx + rad, cy);
            ctx.stroke();

            // 45 degree L / R axes
            ctx.strokeStyle = '#243247';
            ctx.setLineDash([3, 3]);
            const diag = rad * Math.SQRT1_2;
            ctx.beginPath();
            ctx.moveTo(cx - diag, cy - diag);
            ctx.lineTo(cx + diag, cy + diag);
            ctx.moveTo(cx + diag, cy - diag);
            ctx.lineTo(cx - diag, cy + diag);
            ctx.stroke();
            ctx.setLineDash([]);

            // Axis labels
            ctx.font = '10px "IBM Plex Mono", monospace';
            ctx.fillStyle = '#06B6D4';
            ctx.fillText('L', cx - diag - 10, cy - diag - 2);
            ctx.fillStyle = '#F59E0B';
            ctx.fillText('R', cx + diag + 4, cy - diag - 2);
            ctx.fillStyle = '#64748B';
            ctx.fillText('M', cx - 3, cy - rad - 5);

            // Plot rotated L/R samples (M vertical, S horizontal)
            const left = snap.leftWave;
            const right = snap.rightWave;
            ctx.strokeStyle = isPlaying ? 'rgba(6, 182, 212, 0.85)' : 'rgba(100, 116, 139, 0.4)';
            ctx.lineWidth = 1.3;
            ctx.beginPath();
            for (let i = 0; i < left.length; i += 2) {
              const l = left[i];
              const r = right[i];
              const side = (r - l) * 0.707;
              const mid = (r + l) * 0.707;
              const x = cx + side * rad * 1.45;
              const y = cy - mid * rad * 1.45;
              if (i === 0) ctx.moveTo(x, y);
              else ctx.lineTo(x, y);
            }
            ctx.stroke();

            ctx.restore();
          }
        }
      }

      // 3. Draw Stereo Azimuth Pan Arc (Headphone Left <-> Right)
      const panCanvas = panArcCanvasRef.current;
      if (panCanvas) {
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        const w = panCanvas.clientWidth;
        const h = panCanvas.clientHeight;
        if (w > 0 && h > 0) {
          if (panCanvas.width !== Math.round(w * dpr) || panCanvas.height !== Math.round(h * dpr)) {
            panCanvas.width = Math.round(w * dpr);
            panCanvas.height = Math.round(h * dpr);
          }
          const ctx = panCanvas.getContext('2d');
          if (ctx) {
            ctx.save();
            ctx.scale(dpr, dpr);
            ctx.fillStyle = '#0B0F17';
            ctx.fillRect(0, 0, w, h);

            const cx = w / 2;
            const cy = h - 24;
            const r = Math.min(w * 0.4, h - 46);

            // Outer arc track
            ctx.strokeStyle = '#1E293B';
            ctx.lineWidth = 2;
            ctx.beginPath();
            ctx.arc(cx, cy, r, Math.PI, 0, false);
            ctx.stroke();

            // Tick marks
            for (let i = 0; i <= 8; i++) {
              const a = Math.PI + (i / 8) * Math.PI;
              const x1 = cx + Math.cos(a) * (r - 6);
              const y1 = cy + Math.sin(a) * (r - 6);
              const x2 = cx + Math.cos(a) * (r + 4);
              const y2 = cy + Math.sin(a) * (r + 4);
              ctx.strokeStyle = i === 4 ? '#475569' : '#263244';
              ctx.beginPath();
              ctx.moveTo(x1, y1);
              ctx.lineTo(x2, y2);
              ctx.stroke();
            }

            // Head listener silhouette
            ctx.strokeStyle = '#334155';
            ctx.lineWidth = 1.5;
            ctx.beginPath();
            ctx.arc(cx, cy - 8, 16, 0, Math.PI * 2);
            ctx.stroke();
            ctx.fillStyle = '#06B6D4';
            ctx.fillRect(cx - 21, cy - 12, 4, 8);
            ctx.fillStyle = '#F59E0B';
            ctx.fillRect(cx + 17, cy - 12, 4, 8);

            // Active pan beam
            const clampedPan = Math.max(-1, Math.min(1, snap.panPosition));
            const angle = Math.PI + ((clampedPan + 1) / 2) * Math.PI;
            const px = cx + Math.cos(angle) * r;
            const py = cy + Math.sin(angle) * r;

            const activeColor =
              clampedPan < -0.1 ? '#06B6D4' : clampedPan > 0.1 ? '#F59E0B' : '#94A3B8';

            ctx.strokeStyle = activeColor;
            ctx.lineWidth = 1.5;
            ctx.setLineDash([4, 4]);
            ctx.beginPath();
            ctx.moveTo(cx, cy - 8);
            ctx.lineTo(px, py);
            ctx.stroke();
            ctx.setLineDash([]);

            // Sound source marker on arc
            ctx.fillStyle = activeColor;
            ctx.beginPath();
            ctx.arc(px, py, 7, 0, Math.PI * 2);
            ctx.fill();
            ctx.strokeStyle = '#0B0F17';
            ctx.lineWidth = 2;
            ctx.stroke();

            // Labels L / C / R
            ctx.font = '11px "IBM Plex Mono", monospace';
            ctx.fillStyle = '#06B6D4';
            ctx.fillText('TRÁI (L)', cx - r - 12, cy + 16);
            ctx.fillStyle = '#F59E0B';
            ctx.fillText('PHẢI (R)', cx + r - 40, cy + 16);

            ctx.restore();
          }
        }
      }

      rafId = requestAnimationFrame(draw);
    };

    rafId = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(rafId);
  }, [engine, isPlaying]);

  const handleWaveformClick = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!track) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    onSeek(ratio * track.duration);
  };

  const progressPct = track && track.duration > 0 ? (currentTime / track.duration) * 100 : 0;

  return (
    <div className="flex flex-col gap-4">
      {/* Top visual instruments grid */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-4">
        {/* Dual-channel oscilloscope */}
        <div className="lg:col-span-6 bg-[#11161F] border border-[#1F293A] rounded-lg p-4 flex flex-col gap-3">
          <div className="flex items-center justify-between gap-2 text-xs">
            <span className="font-medium text-slate-200">Biểu đồ sóng L / R</span>
            <div className="flex items-center gap-3 font-mono text-[11px] text-slate-400">
              <span className="text-cyan-400">Trái (L)</span>
              <span aria-hidden="true">·</span>
              <span className="text-amber-400">Phải (R)</span>
            </div>
          </div>
          <div className="relative h-44 rounded overflow-hidden border border-[#1C2536]">
            <canvas ref={scopeCanvasRef} className="w-full h-full block" />
          </div>
          <div className="flex items-center justify-between text-xs font-mono text-slate-400 tabular-nums">
            <span ref={swapStateRef}>Đang đảo L → R</span>
            <span>
              Chế độ:{' '}
              <strong className="text-slate-200 font-medium">
                {settings.mode === DspMode.SWAP
                  ? 'Đảo cố định'
                  : settings.mode === DspMode.AUTOPAN
                  ? 'Auto-Pan LFO'
                  : settings.mode === DspMode.PINGPONG
                  ? 'Luân phiên'
                  : settings.mode === DspMode.SPATIAL_8D
                  ? '8D'
                  : 'Gốc (Bypass)'}
              </strong>
            </span>
          </div>
        </div>

        {/* Stereo Azimuth Arc */}
        <div className="lg:col-span-3 bg-[#11161F] border border-[#1F293A] rounded-lg p-4 flex flex-col gap-3">
          <div className="flex items-center justify-between gap-2 text-xs">
            <span className="font-medium text-slate-200">Vị trí âm thanh</span>
            <span ref={panTextRef} className="font-mono text-[11px] text-slate-300 tabular-nums">
              Giữa (C)
            </span>
          </div>
          <div className="relative h-44 rounded overflow-hidden border border-[#1C2536]">
            <canvas ref={panArcCanvasRef} className="w-full h-full block" />
          </div>
          <div className="flex items-center justify-between text-xs font-mono text-slate-400 tabular-nums">
            <span>Độ rộng</span>
            <span className="text-slate-200">{settings.stereoWidth}%</span>
          </div>
        </div>

        {/* Phase Vectorscope (Lissajous) */}
        <div className="lg:col-span-3 bg-[#11161F] border border-[#1F293A] rounded-lg p-4 flex flex-col gap-3">
          <div className="flex items-center justify-between gap-2 text-xs">
            <span className="font-medium text-slate-200">Giản đồ pha Stereo</span>
            <span className="font-mono text-[11px] text-slate-400 tabular-nums">
              Corr: <span ref={corrTextRef} className="text-slate-200">+1.00</span>
            </span>
          </div>
          <div className="relative h-44 rounded overflow-hidden border border-[#1C2536]">
            <canvas ref={vectorCanvasRef} className="w-full h-full block" />
          </div>
          <div className="flex items-center justify-between text-xs font-mono text-slate-400">
            <span>+1 Mono</span>
            <span>0 Stereo</span>
            <span>-1 Ngược</span>
          </div>
        </div>
      </div>

      {/* Calibrated L/R Peak / RMS Meters */}
      <div className="bg-[#11161F] border border-[#1F293A] rounded-lg p-4 flex flex-col gap-3">
        <div className="flex items-center gap-3">
          <span className="w-6 text-xs font-mono font-semibold text-cyan-400">L</span>
          <div className="relative flex-1 h-3 bg-[#0B0F17] rounded overflow-hidden border border-[#1C2536]">
            <div
              ref={barLRef}
              className="h-full bg-gradient-to-r from-cyan-600 via-cyan-400 to-amber-400 transition-[width] duration-75"
              style={{ width: '0%' }}
            />
            <div
              ref={holdLRef}
              className="absolute top-0 bottom-0 w-[2px] bg-slate-100"
              style={{ left: '0%' }}
            />
          </div>
          <span ref={dbLTextRef} className="w-16 text-right text-xs font-mono text-slate-300 tabular-nums">
            -∞ dB
          </span>
        </div>

        <div className="flex items-center gap-3">
          <span className="w-6 text-xs font-mono font-semibold text-amber-400">R</span>
          <div className="relative flex-1 h-3 bg-[#0B0F17] rounded overflow-hidden border border-[#1C2536]">
            <div
              ref={barRRef}
              className="h-full bg-gradient-to-r from-amber-600 via-amber-400 to-rose-500 transition-[width] duration-75"
              style={{ width: '0%' }}
            />
            <div
              ref={holdRRef}
              className="absolute top-0 bottom-0 w-[2px] bg-slate-100"
              style={{ left: '0%' }}
            />
          </div>
          <span ref={dbRTextRef} className="w-16 text-right text-xs font-mono text-slate-300 tabular-nums">
            -∞ dB
          </span>
        </div>

        <div className="flex justify-between pl-9 pr-19 text-[10px] font-mono text-slate-500 tabular-nums select-none">
          <span>-60</span>
          <span>-48</span>
          <span>-36</span>
          <span>-24</span>
          <span>-12</span>
          <span>-6</span>
          <span>0 dBFS</span>
        </div>
      </div>

      {/* Uploaded Track Waveform Scrubber */}
      {track && (
        <div className="bg-[#11161F] border border-[#1F293A] rounded-lg p-4 flex flex-col gap-2">
          <div className="flex items-center justify-between gap-4 text-xs">
            <span className="font-medium text-slate-200 truncate">{track.name}</span>
            <span className="font-mono text-slate-400 tabular-nums shrink-0">
              {formatTime(currentTime)} / {formatTime(track.duration)} · {track.sampleRate} Hz · {track.channels} kênh
            </span>
          </div>
          <div
            onClick={handleWaveformClick}
            role="slider"
            aria-label="Thanh tua âm thanh"
            aria-valuemin={0}
            aria-valuemax={Math.round(track.duration)}
            aria-valuenow={Math.round(currentTime)}
            tabIndex={0}
            className="relative h-16 bg-[#0B0F17] rounded border border-[#1C2536] cursor-pointer overflow-hidden flex items-center"
          >
            <svg viewBox={`0 0 ${track.peaksLeft.length} 100`} preserveAspectRatio="none" className="w-full h-full">
              {Array.from(track.peaksLeft).map((p, i) => {
                const h = Math.max(2, p * 44);
                return (
                  <rect
                    key={`l-${i}`}
                    x={i + 0.1}
                    y={50 - h}
                    width={0.75}
                    height={h}
                    fill="#06B6D4"
                    fillOpacity={0.78}
                  />
                );
              })}
              {Array.from(track.peaksRight).map((p, i) => {
                const h = Math.max(2, p * 44);
                return (
                  <rect
                    key={`r-${i}`}
                    x={i + 0.1}
                    y={50}
                    width={0.75}
                    height={h}
                    fill="#F59E0B"
                    fillOpacity={0.72}
                  />
                );
              })}
            </svg>
            <div
              className="absolute top-0 bottom-0 w-[2px] bg-white pointer-events-none"
              style={{ left: `${progressPct}%` }}
            />
          </div>
        </div>
      )}
    </div>
  );
};
