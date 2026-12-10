# Notepad Lite

<!-- release-manager:download -->
[![Download Notepad 1.0.1](https://img.shields.io/badge/Download-v1.0.1-005FB8?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/jean-knapp/notepad/releases/download/v1.0.1/Notepad-win-Setup.exe)

[Notepad-win-Setup.exe](https://github.com/jean-knapp/notepad/releases/download/v1.0.1/Notepad-win-Setup.exe) · Windows installer, version 1.0.1
<!-- /release-manager:download -->

**Notepad Lite is a tiny clone of the Windows 11 Notepad, without the AI features.** It looks and
works like the original, in a single 162 KB executable written in Rust directly against Win32, with
no C runtime and no UI framework.

![Notepad Lite with the File menu open](docs/screenshot.png)

- **Tiny.** One 162 KB `.exe` that needs only what ships with Windows.
- **Light on memory.** About 3 MB of private memory with a small file open, against about 104 MB
  for Windows Notepad. A 10 MB file takes about 30 MB.
- **Familiar.** Tabs, Mica title bar, animated menus, light and dark themes.
- **No AI.** No Copilot, rewrite, summarize or sign-in.

## Star History

<a href="https://www.star-history.com/?repos=jean-knapp%2Fnotepad-lite&type=date&legend=bottom-right">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=jean-knapp/notepad-lite&type=date&theme=dark&legend=bottom-right" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=jean-knapp/notepad-lite&type=date&legend=bottom-right" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=jean-knapp/notepad-lite&type=date&legend=bottom-right" />
 </picture>
</a>

## Features

- Tabs, with the session and unsaved text restored on the next start
- Find and replace, go to line, zoom, word wrap, status bar
- UTF-8, UTF-8 with BOM, UTF-16 and ANSI, with Windows, Unix and Mac line endings
- Markdown editing with a formatting toolbar and a formatted view
- Spell check, printing and page setup
- Settings for theme, font, startup behaviour and more
- Installs with a setup program and updates itself from GitHub releases

## Build from source

You need Windows, Rust with the MSVC toolchain and the Windows SDK.

```powershell
cargo build --release
```

The program is `target\release\Notepad.exe`. Settings and the saved session live in
`%LOCALAPPDATA%\NotepadLite`.

## Tests

The tests drive a special build with window messages, so they never touch the real mouse or
keyboard. They need Python with Pillow.

```powershell
cargo build --release --features testhooks --target-dir target-test
```

```powershell
python tests/features.py
```

## Differences from Windows Notepad

- Spell check underlines words as you type, not text already in an opened file.
- Formatted Markdown view keeps list markers as `- ` and shows tables and images as source.
- No "What's new", feedback or legal links, "Edit table" submenu, "Show Unicode control characters"
  or tooltips.
- The tabs, menus and toolbar are custom drawn and not exposed to screen readers.
- Page setup is the classic Windows dialog. The icon and About text are our own.
- "New window" starts a second process.

Notepad Lite is an independent project and is not affiliated with Microsoft.
