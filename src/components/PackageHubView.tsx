import React, { useState } from 'react';
import { Check, Copy, Download, Monitor, Smartphone } from 'lucide-react';
import { usePWAInstall } from '../hooks/usePWAInstall';
import {
  downloadAndroidApkPack,
  downloadWindowsExePack,
  KOTLIN_DSP_SNIPPET,
  PYTHON_EXE_SCRIPT,
} from '../utils/packagingBundles';

export const PackageHubView: React.FC = () => {
  const { isInstallable, isInstalled, isIOS, install } = usePWAInstall();
  const [showIOSGuide, setShowIOSGuide] = useState(false);
  const [activeCodeTab, setActiveCodeTab] = useState<'python' | 'kotlin' | 'twa'>('python');
  const [copied, setCopied] = useState(false);
  const [downloading, setDownloading] = useState<'exe' | 'apk' | null>(null);

  const originUrl = typeof window !== 'undefined' ? window.location.origin : 'https://your-app-url';
  const twaCommand = `npm i -g @bubblewrap/cli\nbubblewrap init --manifest ${originUrl}/manifest.webmanifest\nbubblewrap build`;

  const currentCode =
    activeCodeTab === 'python'
      ? PYTHON_EXE_SCRIPT
      : activeCodeTab === 'kotlin'
      ? KOTLIN_DSP_SNIPPET
      : twaCommand;

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(currentCode);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard fallback ignored safely
    }
  };

  const handleDownloadExe = async () => {
    setDownloading('exe');
    try {
      await downloadWindowsExePack();
    } finally {
      setDownloading(null);
    }
  };

  const handleDownloadApk = async () => {
    setDownloading('apk');
    try {
      await downloadAndroidApkPack(originUrl);
    } finally {
      setDownloading(null);
    }
  };

  return (
    <div className="flex flex-col gap-4">
      {/* Honest note + Quick Install Row */}
      <div className="bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col md:flex-row md:items-center justify-between gap-4">
        <div className="max-w-2xl">
          <h2 className="text-base font-semibold text-slate-100">
            Đóng gói ứng dụng Windows (.exe) & Android (.apk)
          </h2>
          <p className="text-xs text-slate-400 mt-1 leading-relaxed">
            Trình duyệt không thể tự biên dịch file nhị phân <span className="font-mono text-slate-300">.exe</span> hoặc <span className="font-mono text-slate-300">.apk</span> đã ký số ngay trên web. Bạn có thể cài đặt ngay thành ứng dụng độc lập (PWA), hoặc tải bộ mã nguồn & script 1-click bên dưới để đóng gói ra <span className="font-mono text-slate-300">StereoLabDSP.exe</span> và <span className="font-mono text-slate-300">StereoLabDSP.apk</span>.
          </p>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {isInstalled ? (
            <span className="text-xs font-medium text-cyan-300 px-3 py-2 border border-cyan-500/40 rounded-md bg-cyan-500/10">
              Đã cài đặt trên thiết bị
            </span>
          ) : isInstallable ? (
            <button
              type="button"
              onClick={install}
              className="inline-flex items-center gap-2 px-4 py-2 rounded-md bg-cyan-500 text-[#071018] text-xs font-semibold hover:bg-cyan-400 transition-colors cursor-pointer whitespace-nowrap"
            >
              <Download className="w-3.5 h-3.5" />
              Cài đặt App ngay
            </button>
          ) : isIOS ? (
            <button
              type="button"
              onClick={() => setShowIOSGuide(true)}
              className="inline-flex items-center gap-2 px-4 py-2 rounded-md border border-[#2E3B52] text-xs font-medium text-slate-200 hover:bg-[#192231] transition-colors cursor-pointer whitespace-nowrap"
            >
              Hướng dẫn cài trên iOS
            </button>
          ) : (
            <span className="text-xs text-slate-400">
              Mở bằng Chrome / Edge để cài nhanh PWA
            </span>
          )}
        </div>
      </div>

      {/* EXE & APK Download Cards */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        {/* Windows EXE Pack */}
        <div className="bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col justify-between gap-4">
          <div className="flex flex-col gap-3">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2.5">
                <Monitor className="w-5 h-5 text-cyan-400" />
                <h3 className="text-sm font-semibold text-slate-100">Gói đóng gói Windows (.EXE)</h3>
              </div>
              <span className="font-mono text-[11px] text-slate-400">ZIP · PyInstaller + Electron</span>
            </div>
            <p className="text-xs text-slate-400 leading-relaxed">
              Gồm 2 tùy chọn hoàn chỉnh: ứng dụng desktop Python gốc (<span className="font-mono text-slate-300">dsp_windows_exe.py</span> + <span className="font-mono text-slate-300">build_pyinstaller_exe.bat</span>) và bộ đóng gói Electron portable giữ nguyên giao diện web DSP.
            </p>
            <ul className="text-xs text-slate-300 space-y-1.5 list-disc pl-4">
              <li>Hỗ trợ đảo cố định L ↔ R, Auto-Pan LFO, Ping-Pong và độ rộng Mid/Side</li>
              <li>Chạy lệnh <span className="font-mono text-cyan-300">build_pyinstaller_exe.bat</span> để tạo <span className="font-mono text-slate-200">dist\StereoLabDSP.exe</span></li>
            </ul>
          </div>

          <button
            type="button"
            onClick={handleDownloadExe}
            disabled={downloading === 'exe'}
            className="inline-flex items-center justify-center gap-2 px-4 py-2.5 rounded-md bg-cyan-500 text-[#071018] text-xs font-semibold hover:bg-cyan-400 disabled:opacity-60 transition-colors cursor-pointer"
          >
            <Download className="w-4 h-4" />
            {downloading === 'exe' ? 'Đang tạo gói ZIP...' : 'Tải gói build Windows (.EXE)'}
          </button>
        </div>

        {/* Android APK Pack */}
        <div className="bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col justify-between gap-4">
          <div className="flex flex-col gap-3">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2.5">
                <Smartphone className="w-5 h-5 text-amber-400" />
                <h3 className="text-sm font-semibold text-slate-100">Gói đóng gói Android (.APK)</h3>
              </div>
              <span className="font-mono text-[11px] text-slate-400">ZIP · Capacitor + Kotlin DSP</span>
            </div>
            <p className="text-xs text-slate-400 leading-relaxed">
              Bao gồm cấu hình Capacitor (<span className="font-mono text-slate-300">capacitor.config.json</span>), script xuất <span className="font-mono text-slate-300">app-debug.apk</span>, lệnh Bubblewrap TWA, và lớp DSP Kotlin gốc (<span className="font-mono text-slate-300">StereoSwapProcessor.kt</span>).
            </p>
            <ul className="text-xs text-slate-300 space-y-1.5 list-disc pl-4">
              <li>Chạy <span className="font-mono text-amber-300">build_apk.bat</span> (Windows) hoặc <span className="font-mono text-amber-300">build_apk.sh</span> (macOS/Linux)</li>
              <li>Hoặc tích hợp trực tiếp lớp Kotlin vào <span className="font-mono text-slate-200">AudioTrack</span> / ExoPlayer</li>
            </ul>
          </div>

          <button
            type="button"
            onClick={handleDownloadApk}
            disabled={downloading === 'apk'}
            className="inline-flex items-center justify-center gap-2 px-4 py-2.5 rounded-md bg-amber-500 text-[#0A0D12] text-xs font-semibold hover:bg-amber-400 disabled:opacity-60 transition-colors cursor-pointer"
          >
            <Download className="w-4 h-4" />
            {downloading === 'apk' ? 'Đang tạo gói ZIP...' : 'Tải gói build Android (.APK)'}
          </button>
        </div>
      </div>

      {/* Live Source Code Preview */}
      <div className="bg-[#11161F] border border-[#1F293A] rounded-lg p-5 flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-1 p-1 bg-[#0B0F17] border border-[#1C2536] rounded-md">
            <button
              type="button"
              onClick={() => setActiveCodeTab('python')}
              className={`px-3 py-1.5 text-xs font-medium rounded transition-colors cursor-pointer ${
                activeCodeTab === 'python'
                  ? 'bg-[#223047] text-cyan-300'
                  : 'text-slate-400 hover:text-slate-200'
              }`}
            >
              Python (.exe)
            </button>
            <button
              type="button"
              onClick={() => setActiveCodeTab('kotlin')}
              className={`px-3 py-1.5 text-xs font-medium rounded transition-colors cursor-pointer ${
                activeCodeTab === 'kotlin'
                  ? 'bg-[#223047] text-amber-300'
                  : 'text-slate-400 hover:text-slate-200'
              }`}
            >
              Kotlin DSP (.apk)
            </button>
            <button
              type="button"
              onClick={() => setActiveCodeTab('twa')}
              className={`px-3 py-1.5 text-xs font-medium rounded transition-colors cursor-pointer ${
                activeCodeTab === 'twa'
                  ? 'bg-[#223047] text-slate-100'
                  : 'text-slate-400 hover:text-slate-200'
              }`}
            >
              Lệnh Bubblewrap TWA
            </button>
          </div>

          <button
            type="button"
            onClick={handleCopy}
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md border border-[#2A374E] text-xs font-medium text-slate-300 hover:bg-[#192231] hover:text-white transition-colors cursor-pointer"
          >
            {copied ? <Check className="w-3.5 h-3.5 text-cyan-400" /> : <Copy className="w-3.5 h-3.5" />}
            {copied ? 'Đã sao chép' : 'Sao chép mã'}
          </button>
        </div>

        <pre className="bg-[#0B0F17] border border-[#1C2536] rounded-md p-4 overflow-x-auto max-h-80 text-[11.5px] leading-relaxed font-mono text-slate-300">
          <code>{currentCode}</code>
        </pre>
      </div>

      {/* iOS Safari Install Guide Modal */}
      {showIOSGuide && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4">
          <div className="w-full max-w-sm rounded-lg bg-[#11161F] border border-[#2E3B52] p-6">
            <h3 className="text-base font-semibold text-slate-100">Cài đặt trên iPhone / iPad</h3>
            <p className="mt-2.5 text-xs text-slate-300 leading-relaxed">
              1. Nhấn nút <strong>Chia sẻ (Share)</strong> trên thanh công cụ Safari.<br />
              2. Cuộn xuống và chọn <strong>Thêm vào màn hình chính (Add to Home Screen)</strong>.
            </p>
            <button
              type="button"
              onClick={() => setShowIOSGuide(false)}
              className="mt-4 w-full rounded-md bg-cyan-500 py-2 text-xs font-semibold text-[#071018] hover:bg-cyan-400 transition-colors cursor-pointer"
            >
              Đóng
            </button>
          </div>
        </div>
      )}
    </div>
  );
};
