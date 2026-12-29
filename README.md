<div align="center">

<img src="assets/banner.png" alt="Mouse Double-Click Fix — Windows Software Debounce Utility" width="100%" />

<br />

[![Release](https://img.shields.io/github/v/release/nayan-dev-tech/mouse-double-click-fix?style=flat-square&color=16a34a&label=latest%20release)](https://github.com/nayan-dev-tech/mouse-double-click-fix/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20(x64)-0ea5e9?style=flat-square)](https://github.com/nayan-dev-tech/mouse-double-click-fix/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-100%25%20Pure%20%7C%200%20deps-f97316?style=flat-square&logo=rust&logoColor=white)](./rust)
[![Legacy C#](https://img.shields.io/badge/Legacy%20C%23-Portable%20%7C%20No%20Installer-64748b?style=flat-square)](./legacy-csharp)
[![License: MIT](https://img.shields.io/badge/license-MIT-22c55e?style=flat-square)](./LICENSE)

**Fix a faulty, double-clicking mouse left button with zero hardware repair.**  
A tiny, ultra-fast Windows tray tool that blocks accidental microswitch chatter within your chosen debounce window.

[⬇ Download Installer (Rust)](https://github.com/nayan-dev-tech/mouse-double-click-fix/releases/latest/download/MouseDebouncer-Setup.exe) ·
[⬇ Download Portable Rust Exe](https://github.com/nayan-dev-tech/mouse-double-click-fix/releases/latest/download/MouseDebouncer-Rust.exe) ·
[⬇ Download Legacy C# (Portable)](https://github.com/nayan-dev-tech/mouse-double-click-fix/releases/latest/download/MouseDebouncer-Legacy-CS.exe)

</div>

---

## How It Works

When a mouse microswitch wears out, a single physical click can fire a second "ghost" click a few milliseconds later — even right after releasing a drag. **Mouse Double-Click Fix** sits quietly in your Windows system tray and ignores any extra left click (press + matching release) that arrives inside your debounce window (**default: `500 ms` / `0.5 s`**).

<div align="center">
  <img src="assets/how-it-works.gif" alt="Animated timeline showing how Mouse Double-Click Fix blocks ghost bounce clicks inside a 500 ms window" width="880" />
</div>

- **Left click only** — right click, middle click, and scroll wheel are completely untouched.
- **Post-drag bounce protection** — measures from both press **and** release so dragging a window never triggers an accidental second click when you let go.
- **Zero stuck buttons** — whenever a bounce press is blocked, its matching release is also suppressed cleanly.
- **Zero lag, zero telemetry, zero internet** — runs 100% locally in memory using a lock-free Win32 `WH_MOUSE_LL` hook.

---

## Quick Start (30 Seconds)

1. Download **[`MouseDebouncer-Setup.exe`](https://github.com/nayan-dev-tech/mouse-double-click-fix/releases/latest/download/MouseDebouncer-Setup.exe)** (recommended).
2. Double-click it and press **Install**.
3. Look for the **green mouse icon** near your taskbar clock — your left click is now protected!

> Prefer **no installer**? Download the portable **[`MouseDebouncer-Rust.exe`](https://github.com/nayan-dev-tech/mouse-double-click-fix/releases/latest/download/MouseDebouncer-Rust.exe)** or the original single-file **[`MouseDebouncer-Legacy-CS.exe`](https://github.com/nayan-dev-tech/mouse-double-click-fix/releases/latest/download/MouseDebouncer-Legacy-CS.exe)** and run it directly.

---

## Two Editions Included

Both complete source trees and pre-built Windows binaries are included in this repository:

| Feature | 🦀 Rust Edition *(Recommended)* | 🧩 Legacy C# Edition *(Portable)* |
| :--- | :--- | :--- |
| **Folder** | [`rust/`](./rust) | [`legacy-csharp/`](./legacy-csharp) |
| **Installer / Uninstaller** | Yes — native GUI (`MouseDebouncer-Setup.exe`) | No — portable single `.exe` only |
| **Dependencies** | **None** (100% pure Rust + Win32 FFI) | Built-in .NET Framework 4.x |
| **App Binary Size** | `~172 KB` | `~16.5 KB` |
| **Installer Size** | `~445 KB` (embeds app + uninstaller) | — |
| **Idle Memory (RAM)** | `~9 MB` | `~29 MB` |
| **Windows Installed Apps Entry** | Yes (clean self-deleting uninstall) | No (delete `.exe` to remove) |
| **Start Menu Shortcut** | Yes (pure-Rust COM `IShellLinkW`) | No |
| **Debounce Engine** | Monotonic QPC (`80` – `750 ms`) | Monotonic `Stopwatch` (`80` – `750 ms`) |

---

## Screenshots

### System Tray Controls
Right-click the green mouse icon near your clock to view how many accidental double-clicks were blocked, pause/resume protection, change the debounce window (`80 ms` – `750 ms`), or toggle **Start with Windows**.

<div align="center">
  <img src="assets/tray-menu-preview.png" alt="Mouse Debouncer system tray menu and tooltip preview" width="600" />
</div>

### Native Rust Installer & Uninstaller
Both the installer and uninstaller are built in 100% pure Rust using native DPI-aware Win32 controls — no Inno Setup, NSIS, WiX, or Electron bloat.

<div align="center">
  <table>
    <tr>
      <td align="center"><strong>Setup Wizard</strong><br /><br /><img src="assets/installer-screenshot.png" alt="Mouse Debouncer Setup native Windows installer wizard" width="440" /></td>
      <td align="center"><strong>Uninstaller</strong><br /><br /><img src="assets/uninstaller-screenshot.png" alt="Mouse Debouncer native Windows uninstaller" width="440" /></td>
    </tr>
  </table>
</div>

---

## Configuration & CLI Options

### Settings File (`config.txt`)
Stored automatically next to `MouseDebouncer.exe` (in `%LOCALAPPDATA%\Programs\MouseDebouncer\config.txt` for the installed version):

```ini
debounce_ms=500
enabled=true
```

### Installer Silent Flags
```powershell
# Silent install with custom folder & debounce time
MouseDebouncer-Setup.exe --silent --dir "C:\Tools\MouseDebouncer" --ms 200

# Optional flags: --no-startup  --no-shortcut  --no-launch
MouseDebouncer-Setup.exe --uninstall --silent
```

### App Flags
```powershell
MouseDebouncer.exe --self-test       # Run built-in debounce & struct checks
MouseDebouncer.exe --ms 150          # Override debounce window for this session
```

---

## FAQ & Troubleshooting

<details>
<summary><strong>Why won't my intentional double-clicks open folders/icons at 500 ms?</strong></summary>

Windows' default double-click speed is **500 ms**, so a **500 ms** debounce shield blocks *every* second click inside 0.5 seconds (guaranteed zero unwanted double-clicks). If your hardware bounce only happens in the first `20–120 ms`, open the tray menu and pick **`150 ms`** or **`200 ms`** — you'll get normal double-clicks back while still blocking chatter.

</details>

<details>
<summary><strong>Why does it still double-click inside Task Manager or an Admin app?</strong></summary>

Windows UIPI security prevents a non-elevated hook from blocking input sent to Administrator windows. If you need protection there, exit from the tray icon and run `MouseDebouncer.exe` **as Administrator**.

</details>

<details>
<summary><strong>Does it block software auto-clickers or remote desktop tools?</strong></summary>

No. By default it ignores software-injected mouse events (`LLMHF_INJECTED`) and only filters physical hardware mouse clicks.

</details>

<details>
<summary><strong>How do I uninstall?</strong></summary>

Open **Windows Settings → Apps → Installed apps → Mouse Debouncer → Uninstall**, or run `uninstall.exe` inside `%LOCALAPPDATA%\Programs\MouseDebouncer`. It stops the process, removes the startup key, registry entry, Start Menu shortcut, and cleans up the folder cleanly.

</details>

---

## Build from Source

### Rust Edition (Windows x64)
Requires Rust (`x86_64-pc-windows-msvc`) and MSVC Build Tools (zero crate downloads needed):

```powershell
cd rust
cargo test -p mouse-debouncer-core
cargo build --release -p mouse-debouncer
cargo build --release -p mouse-debouncer-setup
```

Outputs:
- `rust/target/release/MouseDebouncer.exe`
- `rust/target/release/MouseDebouncer-Setup.exe`

### Legacy C# Edition (Windows)
No SDK or Visual Studio required — compiles using Windows' built-in .NET Framework 4.x `csc.exe`:

```powershell
cd legacy-csharp
.\build.ps1
```

---

## License

Released under the [MIT License](./LICENSE).

---

<div align="center">
  <sub>If this saved you from buying a new mouse, consider giving the repo a ⭐ so others searching for a mouse double-click fix can find it easily!</sub>
</div>
