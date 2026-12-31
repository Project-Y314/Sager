<p align="center">
  <img src="assets/sager-icon.svg" alt="Sager" width="120" height="120">
</p>
<h1 align="center">Sager</h1>
<p align="center">
  A tiny black-and-white Liquid Glass game companion for Windows.<br>
  Steam achievement photos in-game, and save backups to the clouds and drives you choose.
</p>
<p align="center">
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Pure%20Rust-orange.svg" alt="Rust"></a>
  <a href="https://www.microsoft.com/windows"><img src="https://img.shields.io/badge/Windows%2010%20%7C%2011-blue.svg" alt="Windows"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-green.svg" alt="License"></a>
</p>

---

## Download & use

1. Download **[sager.exe](https://github.com/Project-Y314/Sager/releases/latest)** from the latest release.
2. Double-click that one file. The glass popup opens, Sager stays in your Windows tray, and silent startup is enabled on first launch.
3. Close the popup whenever you like—Sager keeps running. Click the tray icon or double-click `sager.exe` again to reopen it.

**Only `sager.exe` is needed.** There is no companion EXE, external DLL, installer framework, browser runtime, or required dependency to download. Ready-to-go single-file binaries are published on the [Releases tab](https://github.com/Project-Y314/Sager/releases).

### Build and install from source

```powershell
git clone https://github.com/Project-Y314/Sager.git
cd Sager
cargo build --release
.\install.ps1
```

The default build creates one `sager.exe` containing both the tray engine and glass UI. The optional `install.ps1` copies it to `%LOCALAPPDATA%\Programs\Sager`, adds Start menu, Desktop and Windows-startup shortcuts, and registers `sager` for Win+R. No administrator rights are required. `.\install.ps1 -Uninstall` removes the app but keeps settings and backups.

For a small tray-only build without the native UI:

```powershell
cargo build --release --no-default-features --bin sager
```

## The glass popup

The main interface uses [rust-glass](https://github.com/MasterKPG/rust-glass), with a minimal borderless layout inspired by compact VPN apps. The taller fixed-size popup uses pagination instead of scrolling, closes when you click outside it, and offers Graphite, Arctic, Azure, Emerald, Violet, and Crimson accent themes with Bahnschrift typography:

- **Home** — one clear backup button, current status, saving sources, game and achievement counts.
- **Backups** — enable or disable sources, back up saves and achievements, restore archives, and add folders.
- **Trophies** — unlock history with the real achievement artwork supplied by Steam.
- **Dual Subtitles** — an **In Progress** section, explicitly marked **not started**. It does not run anything in the background.
- **Settings** — appearance themes and Bahnschrift display font, automatic backups, in-game popups, unlock sound, and Start with Windows.

The browser fallback remains available at `http://127.0.0.1:3939` when the glass UI is not installed.

## Choose where your data goes

Sager can detect and use multiple destinations at the same time:

- **Microsoft OneDrive**
- **Google Drive**
- **USB/removable drives**
- **This PC**
- **Any custom folder**, selected with the folder picker or entered as a path

Each source has its own on/off switch and a separate **Trophies** option. *Back up all* copies changed game saves to every enabled source. *Save* on a source targets only that source. Achievement history is stored as `achievements\sager_achievements.json`, together with cached Steam artwork, and can be restored from the Backups page. Your destinations remain ordinary folders that you can move, sync, or carry yourself.

Backups are incremental: unchanged saves are skipped, and only the ten newest archives per game are kept in each destination. Restoring a save creates a safety copy first.

## Steam achievement photos, mid-game

Sager watches Goldberg, Project Lightning, and configured achievement files. On a new unlock it shows a topmost, focus-safe popup over the running game with:

- the achievement's real **Steam photo**;
- title and game name;
- a second subtitle line for the description;
- the optional Steam unlock chime.

Artwork is resolved from the public Steam community achievement data and Steam's official CDN, then cached under `%APPDATA%\Sager\achievement_icons`. No Steam API key or login is needed. If artwork is unavailable, a monochrome achievement symbol is used instead. Use **Trophies → Preview** or **Settings → Test popup** to verify the overlay.

## Everyday use

| What | How |
|---|---|
| Open Sager | Click the tray icon, search **Sager** in Windows, or use the Desktop shortcut |
| Back up everywhere | Home → **Back up now**, or right-click tray → **Back up all games now** |
| Back up to one source | Backups → **Save** beside that source |
| Add OneDrive, USB, or another folder | Backups → **Browse folder…** / **Scan drives**, or paste a path |
| Restore a save | Backups → choose a source → expand the game → **Restore** |
| Restore achievement history | Backups → **Achievement backup found** → **Restore** |
| Test an in-game achievement popup | Trophies or Settings → **Preview** |
| Quit the tray engine | Right-click tray → **Exit** |

## Where things live

| Thing | Location |
|---|---|
| Save archives | `<chosen destination>\<game name>\` |
| Achievement backup | `<chosen destination>\achievements\` |
| Settings & unlock history | `%APPDATA%\Sager\` |
| Cached Steam artwork | `%APPDATA%\Sager\achievement_icons\` |
| Cached public Steam metadata | `%APPDATA%\Sager\steam_cache\` |
| Debug logs | Run `sager.exe --console` from a terminal |

## Android companion (optional)

A minimal offline trophy vault: [`source project`](android/) + APK on the Releases tab. It talks to your PC only on your home Wi-Fi (`/api/mobile/sync`) — no cloud middleman.

---

Sager is free and open source ([MIT](LICENSE)). No account, login, or telemetry.
