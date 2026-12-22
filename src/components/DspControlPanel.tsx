import React, { useState } from 'react';
import { RotateCcw, Save, Trash2 } from 'lucide-react';
import {
  DEFAULT_DSP_SETTINGS,
  DspMode,
  DspPreset,
  DspSettings,
  LfoWaveform,
  MODE_LABELS,
} from '../types/dsp';

interface DspControlPanelProps {
  settings: DspSettings;
  onChange: (patch: Partial<DspSettings>) => void;
  presets: DspPreset[];
  onApplyPreset: (preset: DspPreset) => void;
  onSavePreset: (name: string) => void;
  onDeletePreset: (id: string) => void;
}

const WAVEFORM_OPTIONS: { value: LfoWaveform; label: string }[] = [
  { value: LfoWaveform.SINE, label: 'Sin mượt' },
  { value: LfoWaveform.TRIANGLE, label: 'Tam giác' },
  { value: LfoWaveform.SQUARE, label: 'Vuông (nhảy)' },
  { value: LfoWaveform.SAWTOOTH, label: 'Răng cưa' },
];

export const DspControlPanel: React.FC<DspControlPanelProps> = ({
  settings,
  onChange,
  presets,
  onApplyPreset,
  onSavePreset,
  onDeletePreset,
}) => {
  const [presetName, setPresetName] = useState('');
  const [showSaveInput, setShowSaveInput] = useState(false);

  const handleSave = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = presetName.trim();
    if (!trimmed) return;
    onSavePreset(trimmed);
    setPresetName('');
    setShowSaveInput(false);
  };

  return (
    <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
      {/* Main DSP Mode & Parameters */}
      <div className="xl:col-span-8 bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col gap-5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-base font-semibold text-slate-100">Chế độ đảo âm thanh DSP</h2>
            <p className="text-xs text-slate-400 mt-0.5">{MODE_LABELS[settings.mode].desc}</p>
          </div>
          <button
            type="button"
            onClick={() => onChange(DEFAULT_DSP_SETTINGS)}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-[#2A374E] text-xs font-medium text-slate-300 hover:bg-[#192231] hover:text-white transition-colors whitespace-nowrap shrink-0 cursor-pointer"
          >
            <RotateCcw className="w-3.5 h-3.5" />
            Mặc định
          </button>
        </div>

        {/* Mode Segmented Buttons */}
        <div className="grid grid-cols-2 sm:grid-cols-5 gap-1.5 p-1 bg-[#0B0F17] border border-[#1C2536] rounded-lg">
          {Object.values(DspMode).map((mode) => {
            const active = settings.mode === mode;
            return (
              <button
                key={mode}
                type="button"
                onClick={() => onChange({ mode })}
                className={`px-3 py-2 text-xs font-medium rounded-md transition-colors whitespace-nowrap cursor-pointer ${
                  active
                    ? 'bg-cyan-500 text-[#071018]'
                    : 'text-slate-300 hover:bg-[#161E2C] hover:text-white'
                }`}
              >
                {MODE_LABELS[mode].short}
              </button>
            );
          })}
        </div>

        {/* Mode-specific controls */}
        {settings.mode === DspMode.SWAP && (
          <div className="pt-2 border-t border-[#1F293A] flex flex-col gap-3">
            <div className="flex items-center justify-between gap-4">
              <div>
                <div className="text-sm font-medium text-slate-200">Hoán đổi cứng L ↔ R</div>
                <div className="text-xs text-slate-400 mt-0.5">
                  Tín hiệu kênh trái đi ra tai phải và kênh phải đi ra tai trái với độ trễ bằng 0.
                </div>
              </div>
              <div className="font-mono text-xs text-cyan-400 whitespace-nowrap shrink-0">
                L→R · R→L
              </div>
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 pt-1">
              <SliderField
                label="Độ rộng stereo (Mid/Side)"
                value={settings.stereoWidth}
                unit="%"
                min={0}
                max={200}
                step={1}
                onChange={(v) => onChange({ stereoWidth: v })}
              />
              <SliderField
                label="Cân bằng trái / phải"
                value={settings.balance}
                unit="%"
                min={-100}
                max={100}
                step={1}
                amber
                onChange={(v) => onChange({ balance: v })}
              />
            </div>
          </div>
        )}

        {(settings.mode === DspMode.AUTOPAN || settings.mode === DspMode.SPATIAL_8D) && (
          <div className="pt-2 border-t border-[#1F293A] flex flex-col gap-4">
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-5">
              <SliderField
                label="Tốc độ đảo (Tần số LFO)"
                value={settings.lfoRateHz}
                unit="Hz"
                min={0.05}
                max={3.5}
                step={0.05}
                subLabel={`Chu kỳ ${(1 / settings.lfoRateHz).toFixed(1)} s`}
                onChange={(v) => onChange({ lfoRateHz: v })}
              />
              <SliderField
                label="Biên độ đảo trái / phải"
                value={settings.lfoDepth}
                unit="%"
                min={10}
                max={100}
                step={1}
                amber
                onChange={(v) => onChange({ lfoDepth: v })}
              />
            </div>

            {settings.mode === DspMode.AUTOPAN && (
              <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
                <span className="text-xs font-medium text-slate-300">Dạng sóng điều khiển LFO</span>
                <div className="flex flex-wrap items-center gap-1 p-1 bg-[#0B0F17] border border-[#1C2536] rounded-md">
                  {WAVEFORM_OPTIONS.map((w) => (
                    <button
                      key={w.value}
                      type="button"
                      onClick={() => onChange({ lfoWaveform: w.value })}
                      className={`px-2.5 py-1.5 text-xs font-medium rounded transition-colors whitespace-nowrap cursor-pointer ${
                        settings.lfoWaveform === w.value
                          ? 'bg-[#223047] text-cyan-300'
                          : 'text-slate-400 hover:text-slate-200'
                      }`}
                    >
                      {w.label}
                    </button>
                  ))}
                </div>
              </div>
            )}

            {settings.mode === DspMode.SPATIAL_8D && (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-5 pt-1">
                <SliderField
                  label="Độ vang phòng 8D"
                  value={settings.reverbMix}
                  unit="%"
                  min={0}
                  max={60}
                  step={1}
                  onChange={(v) => onChange({ reverbMix: v })}
                />
                <SliderField
                  label="Hiệu ứng bóng âm sau đầu"
                  value={settings.headShadow}
                  unit="%"
                  min={0}
                  max={100}
                  step={1}
                  amber
                  onChange={(v) => onChange({ headShadow: v })}
                />
              </div>
            )}

            <div className="flex items-center justify-between pt-2 border-t border-[#1C2536]">
              <span className="text-xs text-slate-300">Kết hợp đảo gốc L ↔ R trước khi xoay</span>
              <button
                type="button"
                onClick={() => onChange({ swapStatic: !settings.swapStatic })}
                className={`px-3 py-1.5 text-xs font-medium rounded-md border transition-colors cursor-pointer ${
                  settings.swapStatic
                    ? 'bg-cyan-500/15 border-cyan-500/50 text-cyan-300'
                    : 'bg-[#0B0F17] border-[#263244] text-slate-400 hover:text-slate-200'
                }`}
              >
                {settings.swapStatic ? 'Đang bật' : 'Đang tắt'}
              </button>
            </div>
          </div>
        )}

        {settings.mode === DspMode.PINGPONG && (
          <div className="pt-2 border-t border-[#1F293A] grid grid-cols-1 sm:grid-cols-2 gap-5">
            <SliderField
              label="Thời gian giữa mỗi lần đảo"
              value={settings.swapIntervalSec}
              unit="s"
              min={0.25}
              max={8.0}
              step={0.25}
              onChange={(v) => onChange({ swapIntervalSec: v })}
            />
            <SliderField
              label="Độ mượt chuyển kênh (Crossfade)"
              value={settings.swapSmoothMs}
              unit="ms"
              min={10}
              max={450}
              step={10}
              amber
              onChange={(v) => onChange({ swapSmoothMs: v })}
            />
          </div>
        )}

        {settings.mode === DspMode.BYPASS && (
          <div className="pt-2 border-t border-[#1F293A] text-xs text-slate-400 leading-relaxed">
            Chế độ so sánh gốc đang bật — toàn bộ bộ đảo kênh, EQ và mở rộng stereo tạm thời bỏ qua để bạn kiểm chứng sự khác biệt trước và sau xử lý DSP.
          </div>
        )}
      </div>

      {/* Presets Panel */}
      <div className="xl:col-span-4 bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col gap-4">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-base font-semibold text-slate-100">Cấu hình mẫu</h2>
          <button
            type="button"
            onClick={() => setShowSaveInput((v) => !v)}
            className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-md border border-[#2A374E] text-xs font-medium text-cyan-300 hover:bg-[#192231] transition-colors whitespace-nowrap shrink-0 cursor-pointer"
          >
            <Save className="w-3.5 h-3.5" />
            Lưu mới
          </button>
        </div>

        {showSaveInput && (
          <form onSubmit={handleSave} className="flex items-center gap-2">
            <input
              type="text"
              value={presetName}
              onChange={(e) => setPresetName(e.target.value)}
              placeholder="Tên cấu hình..."
              className="flex-1 bg-[#0B0F17] border border-[#2A374E] rounded-md px-3 py-1.5 text-xs text-slate-100 placeholder:text-slate-500 focus:outline-none focus:border-cyan-500"
              autoFocus
            />
            <button
              type="submit"
              className="px-3 py-1.5 rounded-md bg-cyan-500 text-[#071018] text-xs font-semibold hover:bg-cyan-400 transition-colors cursor-pointer"
            >
              Lưu
            </button>
          </form>
        )}

        <div className="flex flex-col gap-2 max-h-64 overflow-y-auto pr-1">
          {presets.map((preset) => (
            <div
              key={preset.id}
              className="group flex items-start justify-between gap-2 p-2.5 rounded-md bg-[#0B0F17] border border-[#1C2536] hover:border-[#334663] transition-colors"
            >
              <button
                type="button"
                onClick={() => onApplyPreset(preset)}
                className="text-left flex-1 min-w-0 cursor-pointer"
              >
                <div className="text-xs font-medium text-slate-100 group-hover:text-cyan-300 transition-colors truncate">
                  {preset.name}
                </div>
                <div className="text-[11px] text-slate-400 mt-0.5 line-clamp-1">
                  {preset.description}
                </div>
              </button>
              {!preset.builtIn && (
                <button
                  type="button"
                  onClick={() => onDeletePreset(preset.id)}
                  aria-label="Xóa cấu hình"
                  className="p-1 text-slate-500 hover:text-rose-400 transition-colors cursor-pointer shrink-0"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              )}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
};

interface SliderFieldProps {
  label: string;
  value: number;
  unit: string;
  min: number;
  max: number;
  step: number;
  subLabel?: string;
  amber?: boolean;
  onChange: (value: number) => void;
}

const SliderField: React.FC<SliderFieldProps> = ({
  label,
  value,
  unit,
  min,
  max,
  step,
  subLabel,
  amber,
  onChange,
}) => (
  <label className="flex flex-col gap-2">
    <div className="flex items-baseline justify-between gap-2">
      <span className="text-xs font-medium text-slate-300">{label}</span>
      <span className="font-mono text-xs text-slate-100 tabular-nums">
        {Number.isInteger(step) ? value : value.toFixed(2)} {unit}
        {subLabel ? <span className="text-slate-500 ml-1.5">· {subLabel}</span> : null}
      </span>
    </div>
    <input
      type="range"
      min={min}
      max={max}
      step={step}
      value={value}
      onChange={(e) => onChange(parseFloat(e.target.value))}
      className={`dsp-slider ${amber ? 'amber-thumb' : ''}`}
    />
  </label>
);
