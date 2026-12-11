# LumaTray

A lightweight, native Rust Windows DDC/CI brightness tray controller with a Windows 11 Acrylic Direct2D UI, global hotkeys, CLI support, and automatic per-monitor firmware quirk correction.

一个基于纯 Rust + Win32 Direct2D 编写的轻量级 Windows DDC/CI 外接显示器亮度控制托盘应用：支持 Win11 原生圆角毛玻璃界面、全局快捷键、命令行调用，以及**按显示器硬件 ID 自动纠正厂商固件亮度偏移/回绕 Bug**（同时完全兼容其它正常显示器）。

---

## Why LumaTray? / 为什么写它？

Some monitors (for example Realtek scaler-based displays such as **`DISPLAY#RTK1600#`**) ship with a DDC/CI `VCP 0x10` wraparound bug in their factory firmware:

* Sending `84` sets minimum brightness (`0%`)
* `84 → 100` increases through `~16%`
* `100` wraps around to `0 / 1 → 83` up to maximum brightness (`100%`)

Standard DDC tools assume `0 → 100` is monotonic, causing a sudden jump from brightest (`83`) straight to dimmest (`84`).

**LumaTray** solves this cleanly by matching each physical monitor's EDID / Win32 device interface ID:
* Known quirky monitors (`DISPLAY#RTK1600#` built-in, plus user-configurable rules in `config.json`) automatically use exact bijective wraparound mapping (`0%..100%` ↔ `84..100, 0..83`).
* Any other standard DDC/CI monitor automatically uses standard linear mapping (`0..max`) with zero side effects.
* Virtual / non-DDC displays are safely ignored.

---

## Features / 特性

* **Tiny & Native**: Pure Rust + Win32 (`windows` crate) + Direct2D/DirectWrite — zero Electron, zero WebView2, zero runtime dependencies, ~500 KB single `.exe`, ~3–5 MB idle RAM.
* **Win11 Fluent Acrylic UI**: Native rounded corners, Acrylic translucent backdrop, smooth capsule slider (click, drag, mouse wheel), and quick presets (`10%`, `40%`, `75%`, `100%`).
* **Global Hotkeys & HUD Toast**: Default `Ctrl + Win + ↑` / `Ctrl + Win + ↓` (`±5%`), supports press-and-hold continuous adjustment, customizable shortcuts (`自定义快捷键与步长...` UI or `config.json`), and a non-activating bottom-center OSD bar.
* **I²C Bus Protection**: Asynchronous single-slot coalescing DDC worker with rate-limited write-only updates (`~85ms` I²C cooldown) prevents display I²C bus congestion and overshoot lag while holding keys or dragging sliders.
* **Multi-Monitor Safe**: Per-monitor curve resolution — quirky monitors get offset/wraparound compensation while normal monitors stay standard.
* **CLI Friendly**:
  ```powershell
  LumaTray.exe --list
  LumaTray.exe --set 60
  LumaTray.exe --set 40 --monitor 0
  LumaTray.exe --delta +5
  ```

---

## Custom Monitor Rules (`%APPDATA%\LumaTray\config.json`)

Right-click the tray sun icon → **打开配置目录 (`config.json`)** to generate and edit a custom rule for other monitors with firmware quirks:

```json
{
  "step_percent": 5,
  "hotkey_enabled": true,
  "hotkey_up": "Ctrl+Win+Up",
  "hotkey_down": "Ctrl+Win+Down",
  "rules": [
    {
      "id_match": "DISPLAY#RTK1600#",
      "label": "RTK1600 (偏移校正)",
      "curve": {
        "mode": "wrap_around",
        "modulus": 101,
        "zero_raw": 84
      }
    },
    {
      "id_match": "DISPLAY#OTHER123#",
      "label": "Custom Clamped",
      "curve": {
        "mode": "standard",
        "min_raw": 10,
        "max_raw": 90
      }
    }
  ]
}
```

---

## Build / 编译

### Run Unit Tests (any OS)
```bash
cargo test
```

### Native Windows Build
```powershell
cargo build --release
# Output: target\release\LumaTray.exe
```

### Cross-Compile from macOS / Linux
```bash
rustup target add x86_64-pc-windows-gnu
# macOS: brew install mingw-w64
cargo build --release --target x86_64-pc-windows-gnu
# Output: target/x86_64-pc-windows-gnu/release/LumaTray.exe
```

## License

MIT
