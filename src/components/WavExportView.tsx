import React, { useState } from 'react';
import { Download, FileAudio } from 'lucide-react';
import { renderProcessedWav } from '../audio/wavExporter';
import { triggerDownload } from '../utils/packagingBundles';
import {
  DspMode,
  DspSettings,
  LoadedTrackInfo,
  MODE_LABELS,
  TestSignalType,
} from '../types/dsp';

interface WavExportViewProps {
  audioBuffer: AudioBuffer | null;
  track: LoadedTrackInfo | null;
  settings: DspSettings;
  testSignalType: TestSignalType;
  onUploadClick: () => void;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export const WavExportView: React.FC<WavExportViewProps> = ({
  audioBuffer,
  track,
  settings,
  testSignalType,
  onUploadClick,
}) => {
  const [sampleRate, setSampleRate] = useState<44100 | 48000>(48000);
  const [bitDepth, setBitDepth] = useState<16 | 24>(16);
  const [testDuration, setTestDuration] = useState<number>(12);
  const [isExporting, setIsExporting] = useState(false);
  const [progress, setProgress] = useState(0);
  const [statusLabel, setStatusLabel] = useState('');
  const [lastExport, setLastExport] = useState<{ name: string; size: number; duration: number } | null>(null);
  const [error, setError] = useState<string | null>(null);

  const effectiveDuration = track ? track.duration : testDuration;
  const estBytes = Math.round(effectiveDuration * sampleRate * 2 * (bitDepth / 8));

  const handleExport = async () => {
    setIsExporting(true);
    setError(null);
    setProgress(5);
    setStatusLabel('Đang khởi tạo bộ xuất âm thanh...');
    try {
      const result = await renderProcessedWav(audioBuffer, settings, {
        sampleRate,
        bitDepth,
        testDurationSec: testDuration,
        testSignalType,
        onProgress: (pct, label) => {
          setProgress(pct);
          setStatusLabel(label);
        },
      });
      const baseName = track
        ? track.name.replace(/\.[^.]+$/, '')
        : `stereolab-test-${testSignalType}`;
      const filename = `${baseName}_dsp_${settings.mode}_${sampleRate}Hz_${bitDepth}bit.wav`;
      triggerDownload(result.blob, filename);
      setLastExport({ name: filename, size: result.sizeBytes, duration: result.duration });
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Không thể xuất file WAV.');
    } finally {
      setIsExporting(false);
    }
  };

  return (
    <div className="grid grid-cols-1 lg:grid-cols-12 gap-4">
      <div className="lg:col-span-7 bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col gap-5">
        <div>
          <h2 className="text-base font-semibold text-slate-100">Xuất file âm thanh đã xử lý (WAV)</h2>
          <p className="text-xs text-slate-400 mt-1">
            Toàn bộ thông số đảo kênh trái phải, Auto-Pan, 8D, độ rộng stereo và EQ sẽ được ghi trực tiếp vào file PCM không nén.
          </p>
        </div>

        {/* Source summary */}
        <div className="p-4 rounded-md bg-[#0B0F17] border border-[#1C2536] flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3 min-w-0">
            <FileAudio className="w-5 h-5 text-cyan-400 shrink-0" />
            <div className="min-w-0">
              <div className="text-xs font-medium text-slate-100 truncate">
                {track ? track.name : 'Chưa tải file — xuất từ tín hiệu mẫu kiểm tra'}
              </div>
              <div className="text-[11px] font-mono text-slate-400 tabular-nums mt-0.5">
                {track
                  ? `${track.duration.toFixed(1)} s · ${track.sampleRate} Hz · ${formatBytes(track.fileSizeBytes)}`
                  : `Thời lượng mẫu: ${testDuration} s · Stereo 2 kênh`}
              </div>
            </div>
          </div>
          <button
            type="button"
            onClick={onUploadClick}
            className="px-3 py-1.5 rounded-md border border-[#2A374E] text-xs font-medium text-slate-200 hover:bg-[#192231] transition-colors whitespace-nowrap shrink-0 cursor-pointer"
          >
            {track ? 'Đổi file khác' : 'Chọn file âm thanh'}
          </button>
        </div>

        {/* Format Options */}
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
          <div className="flex flex-col gap-2">
            <span className="text-xs font-medium text-slate-300">Tần số lấy mẫu (Sample Rate)</span>
            <div className="grid grid-cols-2 gap-1.5 p-1 bg-[#0B0F17] border border-[#1C2536] rounded-md">
              {([44100, 48000] as const).map((sr) => (
                <button
                  key={sr}
                  type="button"
                  onClick={() => setSampleRate(sr)}
                  className={`px-3 py-2 text-xs font-mono rounded transition-colors cursor-pointer ${
                    sampleRate === sr
                      ? 'bg-[#223047] text-cyan-300'
                      : 'text-slate-400 hover:text-slate-200'
                  }`}
                >
                  {sr / 1000} kHz
                </button>
              ))}
            </div>
          </div>

          <div className="flex flex-col gap-2">
            <span className="text-xs font-medium text-slate-300">Độ sâu bit (PCM)</span>
            <div className="grid grid-cols-2 gap-1.5 p-1 bg-[#0B0F17] border border-[#1C2536] rounded-md">
              {([16, 24] as const).map((bd) => (
                <button
                  key={bd}
                  type="button"
                  onClick={() => setBitDepth(bd)}
                  className={`px-3 py-2 text-xs font-mono rounded transition-colors cursor-pointer ${
                    bitDepth === bd
                      ? 'bg-[#223047] text-cyan-300'
                      : 'text-slate-400 hover:text-slate-200'
                  }`}
                >
                  {bd}-bit
                </button>
              ))}
            </div>
          </div>
        </div>

        {!track && (
          <label className="flex flex-col gap-2">
            <div className="flex items-center justify-between text-xs">
              <span className="text-slate-300 font-medium">Thời lượng tín hiệu mẫu</span>
              <span className="font-mono text-slate-100 tabular-nums">{testDuration} giây</span>
            </div>
            <input
              type="range"
              min={4}
              max={40}
              step={2}
              value={testDuration}
              onChange={(e) => setTestDuration(parseInt(e.target.value, 10))}
              className="dsp-slider"
            />
          </label>
        )}

        {/* Export progress */}
        {(isExporting || progress > 0) && (
          <div className="flex flex-col gap-1.5">
            <div className="flex items-center justify-between text-xs">
              <span className="text-slate-300">{statusLabel}</span>
              <span className="font-mono text-cyan-400 tabular-nums">{progress}%</span>
            </div>
            <div className="h-2 bg-[#0B0F17] rounded overflow-hidden border border-[#1C2536]">
              <div
                className="h-full bg-cyan-500 transition-[width] duration-150"
                style={{ width: `${progress}%` }}
              />
            </div>
          </div>
        )}

        {error && (
          <div className="p-3 rounded-md bg-rose-500/10 border border-rose-500/30 text-xs text-rose-300">
            {error}
          </div>
        )}

        {lastExport && (
          <div className="p-3 rounded-md bg-cyan-500/10 border border-cyan-500/30 text-xs text-cyan-200">
            Đã tải xuống <strong>{lastExport.name}</strong> ({formatBytes(lastExport.size)} · {lastExport.duration.toFixed(1)} s).
          </div>
        )}

        <button
          type="button"
          onClick={handleExport}
          disabled={isExporting}
          className="inline-flex items-center justify-center gap-2 px-5 py-2.5 rounded-md bg-cyan-500 text-[#071018] text-sm font-semibold hover:bg-cyan-400 disabled:opacity-60 transition-colors cursor-pointer"
        >
          <Download className="w-4 h-4" />
          {isExporting ? 'Đang kết xuất file WAV...' : 'Kết xuất & Tải file WAV'}
        </button>
      </div>

      {/* DSP Summary Table */}
      <div className="lg:col-span-5 bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col gap-4">
        <h3 className="text-sm font-semibold text-slate-100">Thông số áp dụng khi xuất</h3>
        <dl className="divide-y divide-[#1C2536] text-xs">
          <SummaryRow label="Chế độ DSP" value={MODE_LABELS[settings.mode].full} />
          <SummaryRow label="Độ rộng stereo M/S" value={`${settings.stereoWidth}%`} />
          <SummaryRow
            label="Tốc độ / Chu kỳ"
            value={
              settings.mode === DspMode.PINGPONG
                ? `${settings.swapIntervalSec.toFixed(2)} giây / lần`
                : settings.mode === DspMode.AUTOPAN || settings.mode === DspMode.SPATIAL_8D
                ? `${settings.lfoRateHz.toFixed(2)} Hz`
                : 'Cố định'
            }
          />
          <SummaryRow
            label="Gain kênh L / R"
            value={`${settings.gainLeftDb.toFixed(1)} dB / ${settings.gainRightDb.toFixed(1)} dB`}
          />
          <SummaryRow
            label="Đảo pha 180°"
            value={
              settings.invertPhaseLeft || settings.invertPhaseRight
                ? `${settings.invertPhaseLeft ? 'Trái ' : ''}${settings.invertPhaseRight ? 'Phải' : ''}`
                : 'Không'
            }
          />
          <SummaryRow
            label="EQ (Low / Mid / High)"
            value={`${settings.eqLowDb} / ${settings.eqMidDb} / ${settings.eqHighDb} dB`}
          />
          <SummaryRow label="Limiter bảo vệ đỉnh" value={settings.limiterEnabled ? 'Bật (-1.5 dB)' : 'Tắt'} />
          <SummaryRow label="Dung lượng ước tính" value={formatBytes(estBytes)} />
        </dl>
      </div>
    </div>
  );
};

const SummaryRow: React.FC<{ label: string; value: string }> = ({ label, value }) => (
  <div className="flex items-center justify-between gap-4 py-2.5">
    <dt className="text-slate-400">{label}</dt>
    <dd className="font-mono text-slate-100 text-right tabular-nums">{value}</dd>
  </div>
);
