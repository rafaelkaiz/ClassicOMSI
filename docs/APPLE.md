# The Mac app

ClassicOMSI has a launcher made for the Mac, beside the desktop launcher of the releases. This page covers where files go, how the launcher is laid out, and what is still missing. The developer part at the end explains how the app is built and released.

## Requirements

macOS 15 or newer, and a complete copy of a PC installation of OMSI 2: the folder that holds `Omsi.exe`, `maps` and `Vehicles`. On Steam: right-click OMSI 2, then **Manage → Browse local files**. Choose it in the launcher (**Setup**).

## Files

| What | Where |
|---|---|
| Mods, screenshots | The content folder beside the app, or `~/.classicomsi/content` |
| Settings, profiles, sessions, `game.log`, `crash.log` | `~/.classicomsi` |

See [Environment variables](DEBUG_FLAGS.md) for the `OMSI_*` switches.

## The launcher

The launcher has the look and the pages of the desktop launcher ([Launcher and settings](LAUNCHER.md)). A menu bar with Drive, Depot, Multiplayer, Profile, Mods, Timetable, Settings and Controls; then Running games, Tutorials and Setup; your driver at the foot. Below 1040 points wide, the sidebar shows icons only.

The Drive page has the **Map**, **Bus**, **Duty**, **Time and weather** and **On the road** cards beside the summary (destination sign, **Start the duty**) and **Continue**. The map and bus pickers open as sheets.

## Playing

The app is the launcher. Every drive runs as a separate game program, as on Windows and Linux. Keyboard, mouse and game controllers work as described in [Driving](DRIVING.md).

On Apple silicon Macs, the Graphics settings offer Apple MetalFX upscaling and MetalFX frame generation. See [Graphics](GRAPHICS.md).

## Updates

- **Mac App Store build:** the store updates it.
- **Downloaded from the releases:** **Settings → General → Updates** sets the update check and the channel (Stable or Beta).

## Known gaps

- **Mac App Store build:** it runs in the sandbox, and the game program inherits it. The OMSI 2 folder chosen in the launcher must be passed on to the game program (as a bookmark it resolves itself). This is not done yet.
- **Downloaded build:** the launcher has update settings but no update dialog yet.

## For developers

### How it is put together

- **The game** is the same Rust library as on every system (`crates/omsi-app`, `classicomsi_game`). It is built as a static library (`scripts/build-apple.sh rust`) and linked into a Swift app (`apple/`).
- The app is the launcher (`apple/macOS/ClassicOMSIApp.swift`). The game program `classicomsi` lies beside it in `Contents/MacOS` and runs every drive as its own process. The app's own program is `ClassicOMSI-Mac`, because a Mac's disk does not tell `ClassicOMSI` from `classicomsi`.
- **The launcher** (`apple/Shared`) is SwiftUI in the look and structure of the desktop launcher (`launcher/ui`):
  - neutral graphite surfaces without outlines, one amber accent;
  - Inter for all text (`apple/Resources/Fonts`, with its licence);
  - radius 8 for cards and 6 for controls.
- The Swift launcher is only a view. What it knows and does is the game launcher's own `launcher::state::State`, read and changed through `apple_bridge.rs` (`classicomsi_bridge(cmd, json)`). Its `api` command answers every command of the desktop launcher's page (`omsi-launcher-api`).
- The bus preview is drawn by the game's renderer (the launcher's showroom, off screen). The Drive page's map uses the same data as the game's city map (`mapview::overview`).
- Its texts are translated through the string catalog `apple/Resources/Localizable.xcstrings`.
- The key bindings page (`apple/Shared/Pages/KeysPage.swift`) edits the same `keyboard.cfg` as the other launchers.

### Building

Needs Xcode 26, Rust and XcodeGen (`brew install xcodegen`).

```bash
scripts/build-apple.sh mac                 # dist/apple/ClassicOMSI.app
scripts/build-apple.sh project             # apple/ClassicOMSI.xcodeproj to work in Xcode
CLASSICOMSI_TEAM_ID=XXXXXXXXXX scripts/build-apple.sh mac-store  # Mac App Store
scripts/build-apple.sh shots <dir> 1440x880 drive settings    # the launcher's pages as PNG
```

The Xcode project builds the Rust library itself before the Swift sources, through a build phase that calls `scripts/build-apple.sh rust-for-xcode`.

### Releasing (one-time setup)

1. **Apple Developer:** create the App ID `io.github.turbo-devv.classicomsi`.
2. **App Store Connect:** create the app record (macOS), and an API key for the CI (**Users and Access → Integrations**, role App Manager).
3. **GitHub:** add the secrets `APPLE_TEAM_ID`, `ASC_KEY_ID`, `ASC_ISSUER_ID` and `ASC_KEY_P8_BASE64`.
4. Run the *Apple* workflow (`.github/workflows/apple.yml`, started by hand). It builds the notarised Mac app and the Mac App Store package, and uploads them with `upload`.

App Store builds never look for or install updates (`updater::STORE_BUILD`). The Mac App Store game program uses `classicomsi-game-AppStore.entitlements`.
