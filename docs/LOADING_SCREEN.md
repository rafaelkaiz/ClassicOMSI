# Loading screen

The game uses an operation-scoped 2D canvas in `omsi-loading`. The CPU canvas
draws at the window's physical resolution up to 3840 × 2160 and filters transparent
sprite edges when scaling. A separate presenter module displays the canvas without
a game scene, its shaders or the render scale used for gameplay.

On Windows and Linux the screen can appear before the graphics adapter
has been selected. While Vulkan or Direct3D 12 compiles shaders on Windows, the
window uses its software presenter. The game hands the drawable back to WGPU
after the worker finishes. Compatible desktop backends also build fixed map
scenery and prepare the bus, audio, passengers, traffic and timetable off the
window thread. On Windows these workers can temporarily release the game swap
chain so the loading window keeps drawing even if the graphics queue is busy.

The progress bar reports completed pipeline groups, streamed map tiles and
session preparation steps. The active operation names what the percentage counts.
Adapter discovery, indexing and other work without a reliable total use the
indeterminate bar. Graphics confirmation presents a loading frame before work
starts and saves the draft only after the rebuild finishes.

The original nine gameplay tips appear above the status row in the interface
language. A random first tip changes every six seconds with a short fade. The text
wraps to two lines on narrow windows. Tip layout is cached until the tip or window
size changes and is released with the loading canvas.

## Background

The background is a dark grey, a little lighter behind the wordmark, drawn once for each window
size and dithered so that its few greys show no bands. The screen shows no photos and fetches
nothing from the internet.

## Runtime artwork

The loading screen uses the ClassicOMSI identity from the existing application
assets. Its horizontal wordmark is rasterized from
`assets/logos/classicomsi-wordmark-light.svg` at 2400 pixels wide. The status row shows a grey ring with a green
arc going round, one turn in 1.1 seconds, drawn by the canvas at up to 30 FPS. The central wordmark uses
the original logo. The ring and the progress bar are time-based.

The HTML V3 stylesheet supplies the central wordmark placement, bottom status
row, rounded track and graphics/phase labels. The software canvas follows its
windowed and fullscreen proportions. The startup and development-build headings
are omitted. The reference ZIP, HTML and source animation stay outside the runtime
build.

The launcher and game menus use their original logos. Application and window icons,
Apple asset catalogs and Windows/macOS installer artwork
also use the original assets.

## Validation still needed

Platform checks still include first paint, graphics rollback, room/map changes and
native suspension. ANGLE, macOS surface creation, VR and upscaler/frame-generation
paths can still require work on the window thread. The asynchronous desktop path
does not move those operations onto a generic worker.
