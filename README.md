# Harbor

A desktop environment for Windows 11, written in Rust. Harbor covers the taskbar, Start menu and desktop with its own dock, top bar, launcher and widgets, and puts everything back when you quit.

## What it does

- **Dock and top bar** with your apps, tray icons, volume, network and clock
- **Launcher** for apps, files, settings and workspaces
- **Window overview** with live previews
- **Workspaces** that open a set of apps, folders and links with one click and change the colours to match
- **Quick settings** for Wi-Fi, Bluetooth, sound output and volume, with a slider for each app, plus a calendar
- **Widgets** for the time, the song that's playing, the weather, how busy your PC is, and notes
- **Six themes**: Harbor, Liquid Glass, Mac-style, Linux-style, Neon and Retro. Any of the nine colour sets works with any theme.

| Shortcut | Opens |
| --- | --- |
| Windows, or Windows + S | Launcher |
| Windows + A | Quick settings |
| Windows + N | Calendar |
| Windows + Tab | All windows |

They also work over fullscreen games, and closing the launcher takes you back to the game. A game that runs as administrator keeps the keyboard to itself, so there Windows opens its own Start menu.

The dock and top bar show on every screen, and the launcher, quick settings and menus open on the one you are using. To keep them on your main screen only, turn off **Show on every screen** in Harbor settings, under Dock and bar. The same page has a dock size for each screen.

You can give these back to Windows in Harbor settings, under Shortcuts.

## Install

Download [HarborRust-Setup.exe](https://github.com/Cayson716/HarborRust/releases/latest/download/HarborRust-Setup.exe) from the latest release and run it. It installs for your Windows account only, needs no administrator rights, and puts Harbor in `%LOCALAPPDATA%\Programs\Harbor` with a Start menu entry. If a copy of Harbor is already running from somewhere else, its settings come along the first time. Running a newer setup file updates the installed copy and keeps your settings.

The setup file isn't signed, so Windows may show "Windows protected your PC".

To remove Harbor, use **Installed apps** in Windows Settings. It asks whether to keep your settings and notes.

For scripts: `HarborRust-Setup.exe --quiet` installs without a window (add `--login` to start with Windows). Removing it silently returns at once and finishes a few seconds later.

To leave Harbor for now, click the anchor in the top bar and choose Quit Harbor.

## Starting with Windows

Harbor settings, General, **Start with Windows**. It is off until you turn it on.

## Updates

Copies that come from a release ask GitHub for a new version a few times a day and show an Update button when there is one. Nothing installs until you press it. The download is checked against the SHA-256 fingerprint GitHub lists for it, and if the new version doesn't start, the old one comes back. A copy you build yourself doesn't look for updates.

## Privacy

- Harbor contacts GitHub to look for updates.
- The weather comes from [Open-Meteo](https://open-meteo.com). Harbor asks only after you choose a city, and sends that city's location, not your PC's. What you type in the city search goes there too.
- Album art, PC stats and notes stay on your PC.
- While a song is playing, the music bars listen to your PC's sound output, never the microphone. Nothing is recorded.
- The Windows key shortcuts use a keyboard hook that only acts on the Windows key and what you press with it. Nothing is stored.
- Your settings stay in `%LOCALAPPDATA%\Programs\Harbor\data`, or in `data` beside the program if you run it without installing.

## Good to know

- Harbor is young. It has been tested on one PC with Windows 11 (build 26200) and two 1080p screens. Other resolutions and scalings, also mixed ones, have only been tried on simulated screens. The window overview still uses the main screen's scaling everywhere.
- Harbor keeps your Windows wallpaper, and its glass bends it. If your screens have different wallpapers, the glass uses the same one on all of them.
- Windows running as administrator may refuse to be moved or closed by Harbor.
- It hides the taskbar rather than removing it. A small helper brings it back even if Harbor crashes.

## Build

You need Rust (stable, MSVC), the linker from Visual Studio's C++ tools and the Windows SDK library files. `env.sh` says where it looks for them. Then, in Git Bash:

```
bash build.sh
```

The app lands in `app\HarborRust.exe`. For a release, `pack.ps1` builds the setup file and the update file, with their version and the repo they update from:

```
source ./env.sh && powershell -File pack.ps1 -Version 0.2.0 -Repo owner/name
```

## Release a new version

Push a tag such as `v0.2.0`. GitHub builds that version and publishes it, and running copies offer it as an update.

## Credits

Weather data by [Open-Meteo.com](https://open-meteo.com), under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Its free service is for non-commercial use, so anyone selling a version of Harbor needs their own plan.

## License

[MIT](LICENSE). Use it, change it and share it, as long as you keep the license notice.
