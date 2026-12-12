<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logos/classicomsi-wordmark-light.svg">
    <img alt="ClassicOMSI" src="assets/logos/classicomsi-wordmark-dark.svg" width="480">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/openOMSI-org/openOMSI"><img alt="Fork of openOMSI 0.3.60" src="https://img.shields.io/badge/fork%20of-openOMSI%200.3.60-35b960?style=for-the-badge"></a>
  <a href="docs"><img alt="Docs" src="https://img.shields.io/badge/docs-in%20this%20repository-2d3138?style=for-the-badge"></a>
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-2d3138?style=for-the-badge"></a>
</p>

**ClassicOMSI is a fork of [openOMSI](https://github.com/openOMSI-org/openOMSI) focused on
compatibility with native OMSI 2, without graphical enhancements that break the look of the world,
and aiming for stability.**

> **ClassicOMSI es un fork de openOMSI centrado en la compatibilidad con OMSI 2 nativo, sin mejoras
> gráficas que rompan el entorno y buscando la estabilidad.**

> [!WARNING]
> **Early development. Expect bugs.** ClassicOMSI is an independent, unofficial project: please
> report its problems in [its own Issues](https://github.com/rafaelkaiz/ClassicOMSI/issues), not to
> openOMSI.

## Changes over openOMSI

ClassicOMSI starts from openOMSI 0.3.60 and already includes these pull requests of openOMSI:

| Pull request | What it does | Author |
| --- | --- | --- |
| [openOMSI #4769](https://github.com/openOMSI-org/openOMSI/pull/4769) | bus stop signs show their whole text | [@rafaelkaiz](https://github.com/rafaelkaiz) |
| [openOMSI #4763](https://github.com/openOMSI-org/openOMSI/pull/4763) | OMSI 2's road physics drives onto kerbs and bounces off stop kerbs as `Omsi.exe` does | [@flnbrt](https://github.com/flnbrt) |
| [openOMSI #4771](https://github.com/openOMSI-org/openOMSI/pull/4771) | rain drops stay behind the solid screens in the cab | [@rafaelkaiz](https://github.com/rafaelkaiz) |
| [openOMSI #4773](https://github.com/openOMSI-org/openOMSI/pull/4773) | a repaint's `[setvar]` values are applied after `{init}`, as OMSI 2 does | [@rafaelkaiz](https://github.com/rafaelkaiz) |
| [openOMSI #4759](https://github.com/openOMSI-org/openOMSI/pull/4759) | trams raise their pantograph to the wire on Poznan Tram and Golczewo | [@yazouv](https://github.com/yazouv) |
| [openOMSI #4693](https://github.com/openOMSI-org/openOMSI/pull/4693) | a mod installed again while it is switched off is on again with all its files, and can be switched off again | [@yazouv](https://github.com/yazouv) |

It also has its own name, logos and colour, and its own settings folder (`~/.classicomsi`), so it can
be installed beside openOMSI. Mods, saved situations and the formats openOMSI adds to OMSI 2 work in
both.

## What it is

**ClassicOMSI** is a from-scratch recreation of the bus simulator **OMSI 2**, written in Rust:
64-bit, multithreaded, with a modern renderer (Metal / Vulkan / DirectX 12 through wgpu).
It loads the existing OMSI 2 maps, buses, scenery and mods as they are.

> [!IMPORTANT]
> **ClassicOMSI needs an installed copy of OMSI 2.** It contains no game content of its own: it
> plays on the maps, vehicles and other files of your OMSI 2 and **will not start without one**.

## What you get

* **Your OMSI 2 content, unchanged** - maps, buses, AI traffic, scenery, scripts, timetables,
  HOF files, weather and plugins load the way OMSI 2.2.032 loads them. The OMSI 2 folder is
  never written to.
* **A new engine** - 64-bit (no 2 GB limit), tiles and textures loaded on worker threads,
  with *Vanilla*, which looks like OMSI 2. openOMSI's other graphics modes are still there for
  those who want them.
* **A launcher** - pick a map, line, tour, bus and livery on one screen with a route map and a
  live bus preview; mods from a folder or a `.zip`/`.7z`/`.rar`; keys and game controllers
  (wheels, pedals, force feedback); updates on a Stable or Beta channel.
* **Driving as in OMSI 2, and a little more** - timetables, tickets, passengers and AI traffic
  as the original runs them, and a remote cockpit on a phone or tablet.
* **Trams, metros, trains and trolleybuses** - rail vehicles on their own tracks and a real
  overhead wire for trolleybuses ([docs/RAIL.md](docs/RAIL.md),
  [docs/TROLLEYBUS.md](docs/TROLLEYBUS.md)).
* **Multiplayer** - LAN sessions and a dedicated server ([docs/SERVER.md](docs/SERVER.md)).
* **Every platform** - Windows, macOS, Linux and Android; VR through OpenXR on Windows
  ([docs/VR.md](docs/VR.md)).
* **More for modders** - PBR materials, larger textures, more lights, HTML textures, interface
  themes, and plugins in Lua or compiled `.oop` (Lua or WebAssembly), plus OMSI's own plugin
  DLLs on Windows. Plugins can be published in the
  [plugin catalog](https://github.com/openOMSI-org/openOMSI-Plugins).

## Download

Builds are published on the [Releases](https://github.com/rafaelkaiz/ClassicOMSI/releases) page. Until
the first release is out, [build it from source](#building-from-source).

| Platform | File |
| --- | --- |
| Windows x64 / ARM64 | `ClassicOMSI-<version>-windows-x64-setup.exe` / `-windows-arm64-setup.exe` - installs ClassicOMSI for you, no administrator rights (or the `.zip`: run `classicomsi.exe`) |
| macOS (Apple silicon / Intel), macOS 11+ | `ClassicOMSI-<version>-macos-arm64.dmg` / `-macos-x64.dmg` - drag `ClassicOMSI.app` onto Applications (or the `.zip`) |
| Linux x64 / ARM64 | `ClassicOMSI-<version>-linux-x64.zip` / `-linux-arm64.zip` - run `classicomsi` |
| Android 8.0+ (arm64) | `ClassicOMSI-<version>-android-arm64.apk` - see [docs/ANDROID.md](docs/ANDROID.md) |
| Dedicated server | `ClassicOMSI-<version>-server-<linux\|windows>-<x64\|arm64>.zip` - see [docs/SERVER.md](docs/SERVER.md) |

`SHA256SUMS` in each release lists the checksums of all files.

The launcher keeps itself up to date: when a newer version is out it offers it at the start
and installs it with your yes. **Settings → General → Updates** chooses the channel (Stable or
Beta), turns the check off or installs without asking.

## Installation

You need **OMSI 2** installed (Steam or retail) with its stock content.

1. **Install** it. On Windows the `-setup.exe` installs ClassicOMSI into your user folder
   (`%LOCALAPPDATA%\Programs\ClassicOMSI`) with a Start menu entry; on macOS open the `.dmg` and
   drag `ClassicOMSI.app` onto Applications. The `.zip` (Linux, or the portable Windows and macOS
   version) goes into a folder of its own that you can write to (your Documents, a games
   folder, or the OMSI 2 folder itself) - not `Program Files`, where the launcher cannot
   update itself.
2. **Start it.**
   * **Windows:** ClassicOMSI in the Start menu (or `classicomsi.exe`). SmartScreen may warn about
     an unknown app: *More info* → *Run anyway*.
   * **macOS:** `ClassicOMSI.app`. If macOS refuses an app from the internet: right-click →
     *Open* → *Open*, or run `xattr -dr com.apple.quarantine /path/to/ClassicOMSI.app` once.
   * **Linux:** `./classicomsi` (`chmod +x classicomsi` first if needed). It needs a Vulkan or
     OpenGL driver (Mesa: `mesa-vulkan-drivers`, or your GPU vendor's driver), and
     **WebKitGTK 4.1** for the launcher window (`libwebkit2gtk-4.1-0` on Debian/Ubuntu,
     `webkit2gtk4.1` on Fedora, `webkit2gtk-4.1` on Arch; for the Steam Deck see
     [Troubleshooting](docs/TROUBLESHOOTING.md#linux-and-steam-deck)).
   * **Android:** see [docs/ANDROID.md](docs/ANDROID.md) - the OMSI 2 folder is copied onto
     the device first.
3. **Find OMSI 2.** The launcher usually finds the installation by itself (Steam libraries and
   the usual folders). If not, open **Setup**, press **Browse…** beside *OMSI 2 folder*, pick
   the folder with `Omsi.exe`, `maps` and `Vehicles` in it (Steam:
   `…\Steam\steamapps\common\OMSI 2`) and press **Save**.
4. **Drive:** choose a map, line, tour and bus on the **Drive** page and press **Start the duty**.

**Mods** are installed on the **Mods** page (a folder or an archive, or dropped onto the
window) or put into the `Mods` folder next to the game.

### When something goes wrong

* **"OMSI 2 was not found"** - choose the folder under **Setup** (step 3); when it is not
  saved, the message says what the chosen folder lacks.
* **The game closes after a few seconds, or "the graphics device was lost"** - update the
  graphics driver (from NVIDIA, AMD or Intel, not the one Windows installs). On Windows,
  **Settings → Graphics → Graphics API** can switch to DirectX 12, OpenGL or ANGLE (DirectX 11).
* **An older graphics card** - ClassicOMSI falls back to another graphics API by itself; the same
  setting chooses one by hand.
* **Stuck at a bridge or an invisible wall** on a mod map - Esc → Options → *Collisions with
  objects* off (also under **Settings → Gameplay**).
* **Multiplayer: you do not meet the others** - every player needs the host's map. A map
  installed through the Mods page is passed on; one in the OMSI 2 folder is not.
* **Keys do not do what you set** - the **Controls** page shows which driving keys are in
  use (Settings → Driving → *Driving keys*); a key changed there takes effect at once.
* **Anything else** - when the game ends on an error, the launcher shows it with *Copy report*
  and *Report on GitHub*. Logs are in `~/.classicomsi` (Windows: `C:\Users\<you>\.classicomsi`),
  `game.log` for the last game. **Settings → General → Support → Support package** saves a
  support package into `~/.classicomsi` (`classicomsi --export-diagnostics <file.zip>` does the same
  from the command line): system, graphics card, driver, settings, controllers, last map and
  bus, and a record of each game of the last 30 days (`~/.classicomsi/diagnostics`: the day it
  was played, how long and how smoothly, how it ended, the error if it crashed) - no paths,
  names, chat or addresses. Nothing is sent; look inside before you attach it to an issue.

## Goals

1. **1:1 behaviour.** Every content format of the original loads and behaves as in OMSI
   2.2.032. Existing maps and mods work unchanged.
2. **No original code or assets.** Nothing from the original is copied; the formats are
   described in [docs/FORMATS.md](docs/FORMATS.md).
3. **A better engine.** 64-bit, multithreaded, multiplayer, and every platform.

## Documentation

The documentation is in [`docs/`](docs):

| Document | What is in it |
| --- | --- |
| [Getting started](docs/GETTING_STARTED.md) | install, find OMSI 2, drive your first bus |
| [Driving](docs/DRIVING.md) | keys, cameras, service at the stops, photo mode |
| [Launcher and settings](docs/LAUNCHER.md) | every launcher page and every setting |
| [Graphics](docs/GRAPHICS.md) | renderers, presets, DLSS and FSR, mirrors |
| [Mods](docs/MODS.md) | the content folder, installing mods, the object editor |
| [Troubleshooting](docs/TROUBLESHOOTING.md) | performance, failed starts, logs, bug reports |
| [Playing together](docs/MULTIPLAYER.md) | hosting and joining a session |
| [Android](docs/ANDROID.md) | the mobile version: install, touch controls, building the APK |
| [Virtual reality](docs/VR.md) | OpenXR headsets on Windows |
| [Dedicated server](docs/SERVER.md) | hosting a multiplayer session without a window |
| [Modding](docs/MODDING.md) | what ClassicOMSI allows beyond OMSI 2: more lights, larger textures, additions OMSI 2 ignores |
| [PBR materials](docs/PBR.md) | normal, roughness, metalness and occlusion maps |
| [Map packages](docs/MAP_PACKAGE.md) | optional surroundings a map can ship for the navigator and city map |
| [Plugins](docs/PLUGINS.md) | Lua and WebAssembly plugins, `.oop` files, OMSI plugin DLLs ([API reference](docs/PLUGIN_API.md)) |
| [Trams, metros and trains](docs/RAIL.md) | rail vehicles, tracks and stations |
| [Transport modes](docs/TRANSPORT_MODES.md) | how a vehicle and a map say what kind of transport they are for |
| [Trolleybuses](docs/TROLLEYBUS.md) | the overhead wire and the poles |
| [HTML textures](docs/HTMLTEXTURE.md) | web pages as textures in buses and on maps |
| [Interface themes](docs/THEMES.md) | the look of the game's own screens |
| [Voice chat](docs/VOICE.md) | talking to other players |
| [Development Tools](https://github.com/openOMSI-org/openOMSI-Development-Tools) | the plugin workbench: projects, API docs, the `.oop` compiler |
| [Add-ons](docs/ADDONS.md) | the launcher's directory of add-ons, and how to list yours |
| [Content formats](docs/FORMATS.md) | every OMSI 2 file format |
| [Routes](docs/ROUTES.md) | timetables, chrono, HOF files, IBIS |
| [Building](docs/BUILDING.md) | building from source on every platform |
| [Architecture](docs/ARCHITECTURE.md) | crates, threading, renderer |
| [Debug switches](docs/DEBUG_FLAGS.md) | environment variables for testing and bug reports |
| [Versioning & releases](docs/VERSIONING.md) | version numbers, beta and stable releases |
| [Changelog](CHANGELOG.md) | what changed in each version |

## Building from source

```sh
git clone https://github.com/rafaelkaiz/ClassicOMSI.git && cd ClassicOMSI
scripts/build-macos.sh        # macOS   → dist/macos/ClassicOMSI.app
scripts\build-windows.cmd     # Windows → dist\windows\classicomsi.exe
scripts/build-linux.sh        # Linux   → dist/linux/classicomsi
scripts/build-android.sh      # Android → dist/android/ClassicOMSI-<version>.apk
scripts/build-server.sh       # server  → dist/server
```

Needs the latest [Rust stable](https://rustup.rs) and the platform's C toolchain (on Linux
also the WebKitGTK 4.1 headers for the launcher); details in [docs/BUILDING.md](docs/BUILDING.md).

## Repository layout

```
ClassicOMSI/
├── crates/        the game, one crate per subsystem (omsi-app is the program `classicomsi`;
│                  formats, scripts, simulation, renderer, sound, network, plugins, launcher data)
├── launcher/      the launcher window (Tauri; web UI in launcher/ui)
├── android/       the Android app wrapper
├── apple/         the iPhone, iPad and Mac app wrapper (SwiftUI, not released yet)
├── services/      openOMSI's server list and player counter (not run by ClassicOMSI)
├── tools/         omsi-check (format coverage), avatar and ambience pack builders, voice chat plugin
├── scripts/       build scripts for every platform, version.sh, release notes
├── assets/        fonts, icons, logos
├── docker/        container images of the dedicated server
├── docs/          documentation
├── release/       health.json: released versions known to be broken
└── VERSION        MAJOR.MINOR of the next release
```

## Contributing

Issues and pull requests are welcome - see [CONTRIBUTING.md](CONTRIBUTING.md); how the project is
run, reviewed and released is in [GOVERNANCE.md](GOVERNANCE.md).

## Help and community

Questions, bugs and ideas go to the
[Issues of ClassicOMSI](https://github.com/rafaelkaiz/ClassicOMSI/issues), in English or Spanish.

## Acknowledgements

ClassicOMSI exists thanks to [openOMSI](https://github.com/openOMSI-org/openOMSI), created by
`usonskyyyy` and developed by its maintainers and [contributors](CONTRIBUTORS.md). If you want to
support the people behind that work, see
[openOMSI's own page](https://github.com/openOMSI-org/openOMSI#support-openomsi).

Some ideas and fixes in openOMSI date back to the public work of
[neoOMSI](https://github.com/neoOMSI/neoOMSI): their reports and pull requests pointed at
bugs and features that we then implemented in our own code. Thank you.

## License

See [NOTICE.md](NOTICE.md) for the project attribution and third-party notice index, and [CONTRIBUTORS.md](CONTRIBUTORS.md) for contributor recognition.

ClassicOMSI is released under the [GNU Affero General Public License, version 3 only](LICENSE)
(`AGPL-3.0-only`). The historical MIT copyright and permission notice is retained in
`LICENSE`; earlier MIT releases keep their terms. Third-party files keep their own licenses.
The launcher's bus preview encodes its pictures with
[jpeg-encoder](https://crates.io/crates/jpeg-encoder): this software is based in part on the
work of the Independent JPEG Group.
The original openOMSI codebase was created by `usonskyyyy`. For historical attribution, project
identity and use of the names and logos, see [TRADEMARKS.md](TRADEMARKS.md).
OMSI and OMSI 2 are trademarks of their
respective owners. ClassicOMSI is an independent project and is not affiliated with them.
