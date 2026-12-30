<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logos/classicomsi-wordmark-light.svg">
    <img alt="ClassicOMSI" src="assets/logos/classicomsi-wordmark-dark.svg" width="480">
  </picture>
</p>

<p align="center">
  <a href="https://discord.gg/e45bqfCNen"><img alt="Join us on Discord" src="https://img.shields.io/badge/Join%20us%20on%20Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white" height="48"></a>
</p>

<p align="center">
  <a href="https://github.com/rafaelkaiz/ClassicOMSI/releases"><img alt="Latest version" src="https://img.shields.io/github/v/release/rafaelkaiz/ClassicOMSI?include_prereleases&style=for-the-badge&label=version&color=35b960"></a>
  <a href="https://rafaelkaiz.github.io/ClassicOMSI/"><img alt="Website" src="https://img.shields.io/badge/website-open-2d3138?style=for-the-badge"></a>
  <a href="https://rafaelkaiz.github.io/ClassicOMSI/docs/"><img alt="Docs" src="https://img.shields.io/badge/docs-read-2d3138?style=for-the-badge"></a>
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-2d3138?style=for-the-badge"></a>
</p>

**ClassicOMSI is an open-source bus simulator, compatible with the add-ons and mods of OMSI 2.**

It is written from scratch in Rust: 64-bit, multithreaded, and drawn with Vulkan, DirectX 12 or
Metal. It loads the maps, buses, scenery and scripts you already have as they are, and works to
behave as OMSI 2 does, down to the traffic, the timetables, the passengers and the weather.

> [!IMPORTANT]
> **ClassicOMSI needs an installed copy of OMSI 2** (Steam or retail). It has no game content of its
> own, and it never writes to your OMSI 2 folder.

## Download

**[Download the latest stable version](https://github.com/rafaelkaiz/ClassicOMSI/releases/latest)**

| Platform | File |
| --- | --- |
| Windows x64 / ARM64 | `ClassicOMSI-<version>-windows-x64-setup.exe` / `-windows-arm64-setup.exe` |
| macOS 11+ (Apple silicon / Intel) | `ClassicOMSI-<version>-macos-arm64.dmg` / `-macos-x64.dmg` |
| Linux x64 / ARM64 | `ClassicOMSI-<version>-linux-x64.zip` / `-linux-arm64.zip` |
| Dedicated server | `ClassicOMSI-<version>-server-<linux\|windows>-<x64\|arm64>.zip` |

Windows and macOS also have a portable `.zip`, and `SHA256SUMS` lists the checksums. The launcher
offers new versions by itself; to test the betas, choose the Beta channel under **Settings →
General → Updates**.

Install it, let the launcher find OMSI 2, pick a map, a line and a bus, and drive:
[Getting started](docs/GETTING_STARTED.md) goes through it step by step. If something does not work,
see [Troubleshooting](docs/TROUBLESHOOTING.md).

## What you get

* **Your OMSI 2 content, unchanged** - maps, buses, scenery, scripts, timetables, HOF files,
  weather and plugins load the way OMSI 2.2.032 loads them.
* **Three looks** - *Classic* looks like OMSI 2; *Classic Plus* adds rain drops, ambient occlusion
  and fine grain; *Modern* adds [dynamic reflections](docs/GRAPHICS.md#dynamic-reflections): the
  windows of the buses mirror the street round them and, at night, the lit saloon.
* **AI traffic and passengers as in the original**, with timetables, tickets and announcements.
* **No 2 GB limit** - tiles and textures load on worker threads.
* **A launcher** - three questions set the game up on the first start; map, line, tour, bus and
  livery on one screen, mods from a folder or an archive, and wheels, pedals and gamepads with
  force feedback.
* **Multiplayer** - LAN sessions and a [dedicated server](docs/SERVER.md).
* **Trams, metros, trains and trolleybuses** ([rail](docs/RAIL.md),
  [trolleybuses](docs/TROLLEYBUS.md)).
* **Virtual reality** through OpenXR on Windows ([VR](docs/VR.md)).
* **More for modders** - PBR materials, larger textures, more lights, HTML textures, interface
  themes and plugins in Lua or WebAssembly, beside OMSI's own plugin DLLs on Windows.

## Screenshots

| | |
|---|---|
| ![Modern graphics: the street mirrored in the windows of a bus](site/img/modern.jpg) | ![Modern graphics: the lit saloon mirrored in the windows at night](site/img/modern-inside.jpg) |
| ![The OMSI 2 information bar (Shift+Y) and the Alt menu in the cab](https://github.com/user-attachments/assets/23e61967-aca8-467b-be33-a8e8492a9c8e) | ![Teleport the vehicle, from the Alt menu](https://github.com/user-attachments/assets/9d158c01-18bf-4a4c-aacf-8e8c96dfa163) |
| ![The launcher, ready to drive](site/img/launcher-en.png) | ![Loading a map](https://github.com/user-attachments/assets/15feefde-9140-4a06-a5a0-72eb79b94e00) |

## Documentation

| Playing | Making content | Developing |
| --- | --- | --- |
| [Getting started](docs/GETTING_STARTED.md) | [Modding](docs/MODDING.md) | [Building](docs/BUILDING.md) |
| [Driving](docs/DRIVING.md) | [Content formats](docs/FORMATS.md) | [Architecture](docs/ARCHITECTURE.md) |
| [Launcher and settings](docs/LAUNCHER.md) | [Routes and timetables](docs/ROUTES.md) | [Debug switches](docs/DEBUG_FLAGS.md) |
| [Graphics](docs/GRAPHICS.md) | [PBR materials](docs/PBR.md) | [Command line](docs/COMMAND_LINE.md) |
| [Mods](docs/MODS.md) | [HTML textures](docs/HTMLTEXTURE.md) | [Versions and releases](docs/VERSIONING.md) |
| [Playing together](docs/MULTIPLAYER.md) | [Plugins](docs/PLUGINS.md) and their [API](docs/PLUGIN_API.md) | [How the AI traffic works](docs/OMSI_TRAFFIC.md) |
| [Dedicated server](docs/SERVER.md) | [Interface themes](docs/THEMES.md) | [How OMSI 2 draws](docs/OMSI_DRAW_ORDER.md) |
| [Virtual reality](docs/VR.md) | [Trams, metros and trains](docs/RAIL.md) | |
| [Voice chat](docs/VOICE.md) | [Trolleybuses](docs/TROLLEYBUS.md) | |
| [Troubleshooting](docs/TROUBLESHOOTING.md) | [Map packages](docs/MAP_PACKAGE.md) | |

What changed in each version is in the [changelog](CHANGELOG.md).

## Building from source

```sh
git clone https://github.com/rafaelkaiz/ClassicOMSI.git && cd ClassicOMSI
scripts/build-macos.sh        # macOS   → dist/macos/ClassicOMSI.app
scripts\build-windows.cmd     # Windows → dist\windows\classicomsi.exe
scripts/build-linux.sh        # Linux   → dist/linux/classicomsi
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
├── apple/         the Mac app wrapper (SwiftUI, not released yet)
├── services/      server list and player counter (not run by ClassicOMSI)
├── tools/         omsi-check (format coverage), ambience pack builder, voice chat plugin
├── scripts/       build scripts for every platform, version.sh, release notes
├── assets/        fonts, icons, logos
├── docker/        container images of the dedicated server
├── docs/          documentation
├── site/          the website, built from these files and docs/ (site/build.sh)
├── release/       health.json: released versions known to be broken
└── VERSION        MAJOR.MINOR of the next release
```

## Contributing

Issues and pull requests are welcome - see [CONTRIBUTING.md](CONTRIBUTING.md); how the project is
run, reviewed and released is in [GOVERNANCE.md](GOVERNANCE.md).

## Help and community

**[Join the ClassicOMSI Discord](https://discord.gg/e45bqfCNen)** for news, help, screenshots and
people to play with. Bugs and ideas can also go to the
[Issues](https://github.com/rafaelkaiz/ClassicOMSI/issues). English and Spanish are welcome in both.

## Credits

ClassicOMSI began from the code of [openOMSI](https://github.com/openOMSI-org/openOMSI), created by
`usonskyyyy` and its [contributors](CONTRIBUTORS.md). Thank you.

## License

[GNU Affero General Public License, version 3 only](LICENSE) (`AGPL-3.0-only`). Copyright and
third-party notices are in [NOTICE.md](NOTICE.md), the use of names and logos in
[TRADEMARKS.md](TRADEMARKS.md).

OMSI and OMSI 2 are trademarks of their respective owners. ClassicOMSI is an independent project and
is not affiliated with them.
