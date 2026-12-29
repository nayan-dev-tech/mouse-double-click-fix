# Legacy C# Edition (Portable, No Installer)

This is the original single-file C# (.NET Framework 4.x) implementation of **Mouse Debouncer**.

It is kept intentionally **portable with no installer**: just run `MouseDebouncer.exe` directly from any folder.

> Looking for the smaller, faster, actively maintained version with a native installer and uninstaller? Use the **[Rust Edition](../rust/)** instead.

## Features
- Single-file zero-dependency Windows Forms tray app (`~16.5 KB` exe)
- Low-level left-click debounce hook (`WH_MOUSE_LL`), default **500 ms (0.5 s)**
- Post-drag release bounce protection
- Tray menu presets (`80 ms` – `750 ms`), pause/resume, blocked counter, **Start with Windows** toggle
- Settings persisted next to the executable in `config.txt`

## Download
Download `MouseDebouncer-Legacy-CS.exe` from the [GitHub Releases](../../releases/latest) page and run it directly.

## Build from Source (Windows)
No Visual Studio or SDK required — uses the built-in .NET Framework 4.x `csc.exe`:

```powershell
cd legacy-csharp
.\build.ps1
```

## Self-Test
```powershell
.\MouseDebouncer.exe --self-test
```
