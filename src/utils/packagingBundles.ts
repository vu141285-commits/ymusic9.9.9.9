import JSZip from 'jszip';

export const PYTHON_EXE_SCRIPT = `#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
StereoLab DSP - Đảo kênh âm thanh Trái/Phải (Windows .EXE source)
Chạy trực tiếp hoặc đóng gói thành file .exe bằng PyInstaller:
    pip install numpy soundfile pyinstaller
    pyinstaller --onefile --windowed --name StereoLabDSP dsp_windows_exe.py
"""

import os
import threading
import tkinter as tk
from tkinter import filedialog, messagebox, ttk
import numpy as np
import soundfile as sf


def process_stereo_dsp(
    input_path: str,
    output_path: str,
    mode: str = "swap",
    lfo_hz: float = 0.25,
    depth: float = 0.95,
    interval_sec: float = 2.0,
    width: float = 1.0,
) -> None:
    data, sr = sf.read(input_path, dtype="float32", always_2d=True)
    if data.shape[1] == 1:
        data = np.repeat(data, 2, axis=1)
    elif data.shape[1] > 2:
        data = data[:, :2]

    left = data[:, 0].copy()
    right = data[:, 1].copy()
    n = len(left)
    t = np.arange(n, dtype=np.float32) / float(sr)

    if mode == "swap":
        out_l, out_r = right, left
    elif mode == "autopan":
        pan = np.sin(2.0 * np.pi * lfo_hz * t) * depth
        angle = (pan + 1.0) * (np.pi * 0.25)
        g_l = np.cos(angle)
        g_r = np.sin(angle)
        mono_mix = 0.5 * (left + right)
        out_l = (left * 0.5 + mono_mix * 0.5) * g_l * np.sqrt(2.0)
        out_r = (right * 0.5 + mono_mix * 0.5) * g_r * np.sqrt(2.0)
    elif mode == "pingpong":
        phase = np.floor(t / max(0.25, interval_sec)) % 2
        # Crossfade 50ms để chống tiếng nổ click
        fade_len = max(1, int(sr * 0.05))
        kernel = np.ones(fade_len, dtype=np.float32) / fade_len
        mix = np.convolve(phase, kernel, mode="same")
        out_l = left * (1.0 - mix) + right * mix
        out_r = right * (1.0 - mix) + left * mix
    else:
        out_l, out_r = left, right

    # Mid/Side Stereo Width
    if abs(width - 1.0) > 1e-3:
        mid = 0.5 * (out_l + out_r)
        side = 0.5 * (out_l - out_r) * width
        out_l = mid + side
        out_r = mid - side

    out = np.stack([out_l, out_r], axis=1)
    peak = float(np.max(np.abs(out)))
    if peak > 0.99:
        out = out * (0.99 / peak)

    sf.write(output_path, out, sr, subtype="PCM_16")


class StereoLabApp(tk.Tk):
    def __init__(self):
        super().__init__()
        self.title("StereoLab DSP — Đảo trái phải (Windows)")
        self.geometry("500x380")
        self.configure(bg="#0A0D12")
        self.resizable(False, False)

        self.input_var = tk.StringVar()
        self.mode_var = tk.StringVar(value="swap")
        self.rate_var = tk.DoubleVar(value=0.25)
        self.interval_var = tk.DoubleVar(value=2.0)
        self.width_var = tk.DoubleVar(value=100.0)
        self.status_var = tk.StringVar(value="Chọn file WAV / FLAC / OGG để bắt đầu.")

        self._build_ui()

    def _build_ui(self):
        fg = "#F1F5F9"
        bg = "#0A0D12"
        panel = "#11161F"

        tk.Label(self, text="StereoLab DSP", font=("Segoe UI", 16, "bold"), fg=fg, bg=bg).pack(pady=(18, 2))
        tk.Label(self, text="Đảo kênh âm thanh Trái ↔ Phải · Auto-Pan · Ping-Pong", font=("Segoe UI", 9), fg="#94A3B8", bg=bg).pack(pady=(0, 14))

        frame = tk.Frame(self, bg=panel, padx=16, pady=14, highlightthickness=1, highlightbackground="#1F293A")
        frame.pack(fill="x", padx=22)

        row_file = tk.Frame(frame, bg=panel)
        row_file.pack(fill="x", pady=(0, 10))
        tk.Entry(row_file, textvariable=self.input_var, bg="#0A0D12", fg=fg, insertbackground=fg, relief="flat").pack(side="left", fill="x", expand=True, ipady=6, padx=(0, 8))
        tk.Button(row_file, text="Chọn file", command=self.pick_file, bg="#06B6D4", fg="#0A0D12", relief="flat", padx=12, pady=4, font=("Segoe UI", 9, "bold")).pack(side="right")

        modes = [
            ("Đảo cố định L ↔ R", "swap"),
            ("Auto-Pan mượt (LFO)", "autopan"),
            ("Đảo luân phiên (Ping-Pong)", "pingpong"),
        ]
        for label, val in modes:
            tk.Radiobutton(
                frame, text=label, value=val, variable=self.mode_var,
                bg=panel, fg=fg, selectcolor="#0A0D12", activebackground=panel, activeforeground=fg
            ).pack(anchor="w", pady=2)

        tk.Label(frame, text="Tốc độ Auto-Pan (Hz):", fg="#94A3B8", bg=panel, font=("Segoe UI", 9)).pack(anchor="w", pady=(10, 0))
        ttk.Scale(frame, from_=0.05, to=3.0, variable=self.rate_var).pack(fill="x")

        tk.Label(frame, text="Chu kỳ đảo Ping-Pong (giây):", fg="#94A3B8", bg=panel, font=("Segoe UI", 9)).pack(anchor="w", pady=(8, 0))
        ttk.Scale(frame, from_=0.5, to=6.0, variable=self.interval_var).pack(fill="x")

        tk.Label(frame, text="Độ rộng Stereo M/S (%):", fg="#94A3B8", bg=panel, font=("Segoe UI", 9)).pack(anchor="w", pady=(8, 0))
        ttk.Scale(frame, from_=0.0, to=200.0, variable=self.width_var).pack(fill="x")

        tk.Button(self, text="Xử lý & Xuất file WAV", command=self.run_export, bg="#06B6D4", fg="#0A0D12", font=("Segoe UI", 10, "bold"), relief="flat", padx=18, pady=8).pack(pady=16)
        tk.Label(self, textvariable=self.status_var, fg="#94A3B8", bg=bg, font=("Segoe UI", 9)).pack()

    def pick_file(self):
        path = filedialog.askopenfilename(filetypes=[("Audio Files", "*.wav *.flac *.ogg *.aiff"), ("All", "*.*")])
        if path:
            self.input_var.set(path)
            self.status_var.set(f"Đã chọn: {os.path.basename(path)}")

    def run_export(self):
        src = self.input_var.get().strip()
        if not src or not os.path.exists(src):
            messagebox.showwarning("Thiếu file", "Vui lòng chọn file âm thanh đầu vào.")
            return
        base, _ = os.path.splitext(src)
        out = filedialog.asksaveasfilename(defaultextension=".wav", initialfile=f"{os.path.basename(base)}_dsp_{self.mode_var.get()}.wav", filetypes=[("WAV Audio", "*.wav")])
        if not out:
            return
        self.status_var.set("Đang xử lý DSP...")

        def worker():
            try:
                process_stereo_dsp(
                    src, out,
                    mode=self.mode_var.get(),
                    lfo_hz=float(self.rate_var.get()),
                    interval_sec=float(self.interval_var.get()),
                    width=float(self.width_var.get()) / 100.0,
                )
                self.status_var.set(f"Hoàn tất: {os.path.basename(out)}")
                messagebox.showinfo("Thành công", f"Đã xuất file:\\n{out}")
            except Exception as err:
                self.status_var.set("Lỗi xử lý file.")
                messagebox.showerror("Lỗi DSP", str(err))

        threading.Thread(target=worker, daemon=True).start()


if __name__ == "__main__":
    app = StereoLabApp()
    app.mainloop()
`;

export const BUILD_PYINSTALLER_BAT = `@echo off
chcp 65001 >nul
echo === Dong goi StereoLabDSP.exe (Windows) ===
pip install --upgrade pip numpy soundfile pyinstaller
pyinstaller --onefile --windowed --name StereoLabDSP dsp_windows_exe.py
echo.
echo Hoan tat! File .exe nam tai thu muc: dist\\StereoLabDSP.exe
pause
`;

export const ELECTRON_MAIN_JS = `const { app, BrowserWindow } = require('electron');
const path = require('path');

function createWindow() {
  const win = new BrowserWindow({
    width: 1280,
    height: 820,
    minWidth: 960,
    minHeight: 680,
    backgroundColor: '#0A0D12',
    autoHideMenuBar: true,
    webPreferences: {
      nodeIntegration: false,
      contextIsolation: true,
    },
  });

  // Thay bang URL ung dung hoac dist/index.html da build tu React
  const targetUrl = process.env.STEREOLAB_URL;
  if (targetUrl) {
    win.loadURL(targetUrl);
  } else {
    win.loadFile(path.join(__dirname, 'dist', 'index.html'));
  }
}

app.whenReady().then(createWindow);
app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') app.quit();
});
`;

export const KOTLIN_DSP_SNIPPET = `package com.stereolab.dsp

import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.sin

/**
 * Bo xu ly DSP dao kenh Trai / Phai cho Android (AudioTrack / ExoPlayer AudioProcessor)
 * Ho tro Stereo 16-bit PCM interleaved [L0, R0, L1, R1, ...]
 */
class StereoSwapProcessor(private val sampleRate: Int = 48000) {

    enum class Mode { BYPASS, SWAP, AUTOPAN, PING_PONG }

    @Volatile var mode: Mode = Mode.SWAP
    @Volatile var lfoRateHz: Float = 0.25f
    @Volatile var lfoDepth: Float = 0.95f
    @Volatile var swapIntervalSec: Float = 2.0f

    private var sampleIndex: Long = 0L

    fun processPcm16Stereo(buffer: ShortArray, frameCount: Int) {
        val sr = sampleRate.toFloat()
        for (i in 0 until frameCount) {
            val idxL = i * 2
            val idxR = idxL + 1
            val inL = buffer[idxL] / 32768f
            val inR = buffer[idxR] / 32768f
            val t = sampleIndex / sr

            val outL: Float
            val outR: Float

            when (mode) {
                Mode.BYPASS -> {
                    outL = inL
                    outR = inR
                }
                Mode.SWAP -> {
                    outL = inR
                    outR = inL
                }
                Mode.AUTOPAN -> {
                    val pan = sin(2.0 * PI * lfoRateHz * t).toFloat() * lfoDepth
                    val angle = (pan + 1f) * (PI.toFloat() * 0.25f)
                    val mono = 0.5f * (inL + inR)
                    outL = (inL * 0.5f + mono * 0.5f) * cos(angle) * 1.414f
                    outR = (inR * 0.5f + mono * 0.5f) * sin(angle) * 1.414f
                }
                Mode.PING_PONG -> {
                    val swapNow = ((t / swapIntervalSec.coerceAtLeast(0.25f)).toInt() % 2) == 1
                    if (swapNow) {
                        outL = inR
                        outR = inL
                    } else {
                        outL = inL
                        outR = inR
                    }
                }
            }

            buffer[idxL] = (outL.coerceIn(-1f, 1f) * 32767f).toInt().toShort()
            buffer[idxR] = (outR.coerceIn(-1f, 1f) * 32767f).toInt().toShort()
            sampleIndex++
        }
    }

    fun reset() {
        sampleIndex = 0L
    }
}
`;

export const CAPACITOR_CONFIG_JSON = JSON.stringify(
  {
    appId: 'com.stereolab.dsp',
    appName: 'StereoLab DSP',
    webDir: 'dist',
    server: {
      androidScheme: 'https',
    },
    android: {
      backgroundColor: '#0A0D12',
    },
  },
  null,
  2
);

export const BUILD_APK_SH = `#!/usr/bin/env bash
set -e
echo "=== Đóng gói StereoLab DSP ra Android APK (Capacitor) ==="
npm install
npm run build
npm install @capacitor/core @capacitor/cli @capacitor/android
npx cap add android || true
npx cap sync android
cd android
./gradlew assembleDebug
echo "Hoàn tất! File APK nằm tại: android/app/build/outputs/apk/debug/app-debug.apk"
`;

export const BUILD_APK_BAT = `@echo off
chcp 65001 >nul
echo === Dong goi StereoLab DSP ra Android APK (Capacitor) ===
call npm install
call npm run build
call npm install @capacitor/core @capacitor/cli @capacitor/android
call npx cap add android
call npx cap sync android
cd android
call gradlew.bat assembleDebug
echo.
echo Hoan tat! File APK nam tai: android\\app\\build\\outputs\\apk\\debug\\app-debug.apk
pause
`;

export async function downloadWindowsExePack(): Promise<void> {
  const zip = new JSZip();
  zip.file('dsp_windows_exe.py', PYTHON_EXE_SCRIPT);
  zip.file('build_pyinstaller_exe.bat', BUILD_PYINSTALLER_BAT);

  const electronFolder = zip.folder('electron-wrapper');
  electronFolder?.file('main.js', ELECTRON_MAIN_JS);
  electronFolder?.file(
    'package.json',
    JSON.stringify(
      {
        name: 'stereolab-dsp-desktop',
        version: '1.0.0',
        description: 'StereoLab DSP Windows Portable EXE wrapper',
        main: 'main.js',
        scripts: {
          start: 'electron .',
          build: 'electron-builder --win portable',
        },
        build: {
          appId: 'com.stereolab.dsp',
          productName: 'StereoLabDSP',
          win: {
            target: ['portable'],
          },
          files: ['main.js', 'dist/**/*'],
        },
        devDependencies: {
          electron: '^33.0.0',
          'electron-builder': '^25.1.8',
        },
      },
      null,
      2
    )
  );
  electronFolder?.file(
    'build_electron_exe.bat',
    `@echo off\nchcp 65001 >nul\ncall npm install\ncall npm run build\necho File .exe nam trong thu muc dist\\\npause\n`
  );

  zip.file(
    'HUONG_DAN_BUILD_EXE.md',
    `# Hướng dẫn đóng gói Windows (.exe) — StereoLab DSP

Có 2 cách đơn giản để tạo file \`StereoLabDSP.exe\`:

## Cách 1: Python + PyInstaller (Nhẹ, độc lập, không cần trình duyệt)
1. Cài Python 3.10+ trên Windows (tick chọn *Add Python to PATH*).
2. Giải nén gói này và chạy file \`build_pyinstaller_exe.bat\`.
3. Chờ vài chục giây, file chạy độc lập sẽ nằm tại:
   \`dist\\StereoLabDSP.exe\`

## Cách 2: Electron Portable (Giữ nguyên 100% giao diện web DSP)
1. Build dự án web bằng lệnh \`npm run build\` để có thư mục \`dist/\`.
2. Copy thư mục \`dist/\` vào bên trong \`electron-wrapper/\`.
3. Chạy \`electron-wrapper\\build_electron_exe.bat\` để xuất file \`.exe\` portable.
`
  );

  const blob = await zip.generateAsync({ type: 'blob' });
  triggerDownload(blob, 'StereoLabDSP-Windows-EXE-Pack.zip');
}

export async function downloadAndroidApkPack(appUrl: string): Promise<void> {
  const zip = new JSZip();
  zip.file('capacitor.config.json', CAPACITOR_CONFIG_JSON);
  zip.file('build_apk.sh', BUILD_APK_SH);
  zip.file('build_apk.bat', BUILD_APK_BAT);
  zip.file('StereoSwapProcessor.kt', KOTLIN_DSP_SNIPPET);
  zip.file(
    'bubblewrap_twa_commands.txt',
    `# Tạo Android .APK trực tiếp từ PWA URL bằng Google Bubblewrap\nnpm i -g @bubblewrap/cli\nbubblewrap init --manifest ${appUrl.replace(/\/$/, '')}/manifest.webmanifest\nbubblewrap build\n`
  );
  zip.file(
    'HUONG_DAN_BUILD_APK.md',
    `# Hướng dẫn đóng gói Android (.apk) — StereoLab DSP

## Cách 1: Cài đặt trực tiếp dạng PWA (Nhanh nhất, không cần máy tính)
Mở StereoLab DSP bằng Chrome trên điện thoại Android → bấm nút **Cài đặt App** hoặc menu ⋮ → **Cài đặt ứng dụng**.

## Cách 2: Build file .APK bằng Capacitor + Android Studio
1. Cài Node.js 18+ và Android Studio (kèm Android SDK).
2. Đặt \`capacitor.config.json\`, \`build_apk.bat\` (hoặc \`build_apk.sh\`) vào thư mục mã nguồn web.
3. Chạy \`build_apk.bat\` (Windows) hoặc \`bash build_apk.sh\` (Linux/macOS).
4. File APK cài đặt nằm tại:
   \`android/app/build/outputs/apk/debug/app-debug.apk\`

## Cách 3: Code Kotlin gốc cho ứng dụng Android DSP
File \`StereoSwapProcessor.kt\` cung cấp sẵn bộ xử lý PCM 16-bit stereo (Đảo L↔R, Auto-Pan LFO, Ping-Pong) để tích hợp trực tiếp vào \`AudioTrack\` hoặc ExoPlayer \`AudioProcessor\`.
`
  );

  const blob = await zip.generateAsync({ type: 'blob' });
  triggerDownload(blob, 'StereoLabDSP-Android-APK-Pack.zip');
}

export function triggerDownload(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  document.body.removeChild(a);
  setTimeout(() => URL.revokeObjectURL(url), 1500);
}
