import React from 'react';
import { DspMode, DspSettings } from '../types/dsp';

interface ChannelMatrixViewProps {
  settings: DspSettings;
  onChange: (patch: Partial<DspSettings>) => void;
}

export const ChannelMatrixView: React.FC<ChannelMatrixViewProps> = ({ settings, onChange }) => {
  const isSwapped =
    settings.mode === DspMode.SWAP ||
    ((settings.mode === DspMode.AUTOPAN || settings.mode === DspMode.SPATIAL_8D) &&
      settings.swapStatic);

  return (
    <div className="flex flex-col gap-4">
      {/* Interactive SVG Patch Bay Routing Diagram */}
      <div className="bg-[#11161F] border border-[#1F293A] rounded-lg p-5">
        <div className="flex flex-wrap items-center justify-between gap-3 mb-4">
          <div>
            <h2 className="text-base font-semibold text-slate-100">Sơ đồ định tuyến kênh L / R</h2>
            <p className="text-xs text-slate-400 mt-0.5">
              Minh họa trực quan đường đi tín hiệu từ đầu vào đến đầu ra tai nghe.
            </p>
          </div>
          <button
            type="button"
            onClick={() =>
              onChange({
                mode: settings.mode === DspMode.SWAP ? DspMode.BYPASS : DspMode.SWAP,
              })
            }
            className="px-4 py-2 rounded-md bg-cyan-500 text-[#071018] text-xs font-semibold hover:bg-cyan-400 transition-colors cursor-pointer whitespace-nowrap shrink-0"
          >
            {isSwapped ? 'Trả về L → L / R → R' : 'Đảo nhanh L ↔ R'}
          </button>
        </div>

        <div className="w-full h-44 bg-[#0B0F17] border border-[#1C2536] rounded-md overflow-hidden px-4 py-2">
          <svg viewBox="0 0 640 160" className="w-full h-full">
            {/* Input Labels */}
            <text x="20" y="45" fill="#06B6D4" fontFamily="IBM Plex Mono, monospace" fontSize="13" fontWeight="600">
              IN L
            </text>
            <text x="20" y="122" fill="#F59E0B" fontFamily="IBM Plex Mono, monospace" fontSize="13" fontWeight="600">
              IN R
            </text>

            {/* Input Nodes */}
            <circle cx="80" cy="40" r="6" fill="#06B6D4" />
            <circle cx="80" cy="117" r="6" fill="#F59E0B" />

            {/* Routing Paths */}
            {isSwapped ? (
              <>
                <path
                  d="M 86 40 C 230 40, 290 117, 454 117"
                  fill="none"
                  stroke="#06B6D4"
                  strokeWidth="3"
                  opacity={settings.muteLeft ? 0.2 : 0.95}
                />
                <path
                  d="M 86 117 C 230 117, 290 40, 454 40"
                  fill="none"
                  stroke="#F59E0B"
                  strokeWidth="3"
                  opacity={settings.muteRight ? 0.2 : 0.95}
                />
              </>
            ) : (
              <>
                <path
                  d="M 86 40 L 454 40"
                  fill="none"
                  stroke="#06B6D4"
                  strokeWidth="3"
                  opacity={settings.muteLeft ? 0.2 : 0.95}
                />
                <path
                  d="M 86 117 L 454 117"
                  fill="none"
                  stroke="#F59E0B"
                  strokeWidth="3"
                  opacity={settings.muteRight ? 0.2 : 0.95}
                />
              </>
            )}

            {/* Center DSP Matrix Box */}
            <rect x="210" y="18" width="120" height="122" rx="6" fill="#11161F" stroke="#2D3C55" strokeWidth="1.5" />
            <text x="270" y="74" textAnchor="middle" fill="#F1F5F9" fontFamily="Plus Jakarta Sans, sans-serif" fontSize="12" fontWeight="600">
              {isSwapped ? 'Đảo chéo' : 'Đi thẳng'}
            </text>
            <text x="270" y="94" textAnchor="middle" fill="#94A3B8" fontFamily="IBM Plex Mono, monospace" fontSize="11">
              M/S {settings.stereoWidth}%
            </text>

            {/* Phase badges */}
            {settings.invertPhaseLeft && (
              <text x="415" y="31" fill="#F87171" fontFamily="IBM Plex Mono, monospace" fontSize="11">
                Ø -1
              </text>
            )}
            {settings.invertPhaseRight && (
              <text x="415" y="108" fill="#F87171" fontFamily="IBM Plex Mono, monospace" fontSize="11">
                Ø -1
              </text>
            )}

            {/* Output Nodes */}
            <circle cx="460" cy="40" r="6" fill={isSwapped ? '#F59E0B' : '#06B6D4'} />
            <circle cx="460" cy="117" r="6" fill={isSwapped ? '#06B6D4' : '#F59E0B'} />

            {/* Output Labels */}
            <text x="480" y="45" fill="#F1F5F9" fontFamily="IBM Plex Mono, monospace" fontSize="13" fontWeight="600">
              OUT L ({settings.gainLeftDb > 0 ? `+${settings.gainLeftDb}` : settings.gainLeftDb} dB)
            </text>
            <text x="480" y="122" fill="#F1F5F9" fontFamily="IBM Plex Mono, monospace" fontSize="13" fontWeight="600">
              OUT R ({settings.gainRightDb > 0 ? `+${settings.gainRightDb}` : settings.gainRightDb} dB)
            </text>
          </svg>
        </div>
      </div>

      {/* Independent Channel Strips + EQ */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {/* Left & Right Independent Controls */}
        <div className="bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col gap-5">
          <h3 className="text-sm font-semibold text-slate-100">Tinh chỉnh từng kênh Trái / Phải</h3>

          {/* Left Channel */}
          <div className="flex flex-col gap-2.5 pb-4 border-b border-[#1C2536]">
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-semibold text-cyan-400">Kênh Trái (Left)</span>
              <span className="font-mono text-xs text-slate-200 tabular-nums">
                {settings.gainLeftDb > 0 ? `+${settings.gainLeftDb.toFixed(1)}` : settings.gainLeftDb.toFixed(1)} dB
              </span>
            </div>
            <input
              type="range"
              min={-24}
              max={6}
              step={0.5}
              value={settings.gainLeftDb}
              onChange={(e) => onChange({ gainLeftDb: parseFloat(e.target.value) })}
              className="dsp-slider"
            />
            <div className="flex items-center gap-2 pt-1">
              <button
                type="button"
                onClick={() => onChange({ muteLeft: !settings.muteLeft })}
                className={`px-3 py-1.5 text-xs font-medium rounded border transition-colors cursor-pointer ${
                  settings.muteLeft
                    ? 'bg-rose-500/20 border-rose-500/50 text-rose-300'
                    : 'bg-[#0B0F17] border-[#263244] text-slate-300 hover:text-white'
                }`}
              >
                {settings.muteLeft ? 'Đang tắt tiếng' : 'Tắt tiếng (Mute)'}
              </button>
              <button
                type="button"
                onClick={() => onChange({ invertPhaseLeft: !settings.invertPhaseLeft })}
                className={`px-3 py-1.5 text-xs font-medium rounded border transition-colors cursor-pointer ${
                  settings.invertPhaseLeft
                    ? 'bg-amber-500/20 border-amber-500/50 text-amber-300'
                    : 'bg-[#0B0F17] border-[#263244] text-slate-300 hover:text-white'
                }`}
              >
                Đảo pha 180° (Ø)
              </button>
            </div>
          </div>

          {/* Right Channel */}
          <div className="flex flex-col gap-2.5">
            <div className="flex items-center justify-between gap-2">
              <span className="text-xs font-semibold text-amber-400">Kênh Phải (Right)</span>
              <span className="font-mono text-xs text-slate-200 tabular-nums">
                {settings.gainRightDb > 0 ? `+${settings.gainRightDb.toFixed(1)}` : settings.gainRightDb.toFixed(1)} dB
              </span>
            </div>
            <input
              type="range"
              min={-24}
              max={6}
              step={0.5}
              value={settings.gainRightDb}
              onChange={(e) => onChange({ gainRightDb: parseFloat(e.target.value) })}
              className="dsp-slider amber-thumb"
            />
            <div className="flex items-center gap-2 pt-1">
              <button
                type="button"
                onClick={() => onChange({ muteRight: !settings.muteRight })}
                className={`px-3 py-1.5 text-xs font-medium rounded border transition-colors cursor-pointer ${
                  settings.muteRight
                    ? 'bg-rose-500/20 border-rose-500/50 text-rose-300'
                    : 'bg-[#0B0F17] border-[#263244] text-slate-300 hover:text-white'
                }`}
              >
                {settings.muteRight ? 'Đang tắt tiếng' : 'Tắt tiếng (Mute)'}
              </button>
              <button
                type="button"
                onClick={() => onChange({ invertPhaseRight: !settings.invertPhaseRight })}
                className={`px-3 py-1.5 text-xs font-medium rounded border transition-colors cursor-pointer ${
                  settings.invertPhaseRight
                    ? 'bg-amber-500/20 border-amber-500/50 text-amber-300'
                    : 'bg-[#0B0F17] border-[#263244] text-slate-300 hover:text-white'
                }`}
              >
                Đảo pha 180° (Ø)
              </button>
            </div>
          </div>
        </div>

        {/* Stereo Width, 3-Band EQ & Limiter */}
        <div className="bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col gap-4">
          <h3 className="text-sm font-semibold text-slate-100">Cân bằng EQ 3 dải & Bảo vệ đỉnh</h3>

          <EqRow
            label="Âm trầm (Low Shelf 120 Hz)"
            value={settings.eqLowDb}
            onChange={(v) => onChange({ eqLowDb: v })}
          />
          <EqRow
            label="Âm trung (Mid Peak 1.2 kHz)"
            value={settings.eqMidDb}
            onChange={(v) => onChange({ eqMidDb: v })}
          />
          <EqRow
            label="Âm cao (High Shelf 7.5 kHz)"
            value={settings.eqHighDb}
            onChange={(v) => onChange({ eqHighDb: v })}
          />

          <div className="pt-3 border-t border-[#1C2536] flex items-center justify-between gap-4">
            <div>
              <div className="text-xs font-medium text-slate-200">Giới hạn đỉnh (Limiter -1.5 dB)</div>
              <div className="text-[11px] text-slate-400 mt-0.5">Chống rè méo tiếng khi tăng EQ hoặc mở rộng stereo.</div>
            </div>
            <button
              type="button"
              onClick={() => onChange({ limiterEnabled: !settings.limiterEnabled })}
              className={`px-3 py-1.5 text-xs font-medium rounded border transition-colors shrink-0 cursor-pointer ${
                settings.limiterEnabled
                  ? 'bg-cyan-500/15 border-cyan-500/50 text-cyan-300'
                  : 'bg-[#0B0F17] border-[#263244] text-slate-400'
              }`}
            >
              {settings.limiterEnabled ? 'Đang bật' : 'Đã tắt'}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};

const EqRow: React.FC<{ label: string; value: number; onChange: (v: number) => void }> = ({
  label,
  value,
  onChange,
}) => (
  <label className="flex flex-col gap-1.5">
    <div className="flex items-baseline justify-between gap-2 text-xs">
      <span className="text-slate-300">{label}</span>
      <span className="font-mono text-slate-100 tabular-nums">
        {value > 0 ? `+${value.toFixed(1)}` : value.toFixed(1)} dB
      </span>
    </div>
    <input
      type="range"
      min={-12}
      max={12}
      step={0.5}
      value={value}
      onChange={(e) => onChange(parseFloat(e.target.value))}
      className="dsp-slider"
    />
  </label>
);
