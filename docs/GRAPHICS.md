# Graphics

How ClassicOMSI draws the picture: the graphics modes, the quality presets, what each option costs,
upscaling with DLSS, FSR and MetalFX, the graphics API, and the mirror panels. Every setting with
its default is listed in [Launcher and settings](LAUNCHER.md#graphics-settings).

## Graphics modes

Choose the mode in **Settings → Graphics → Graphics** (`graphics` in `settings.cfg`).

| Mode | What it draws |
| --- | --- |
| **Classic** (`classic`) | as OMSI 2 draws it by default: sun shadows off, no ambient occlusion, detail grain, snow cover or rain drops of ClassicOMSI's own |
| **Classic Plus** (`classic_plus`, default) | the same renderer with those extras |
| **Modern** (`modern`) | Classic Plus with [dynamic reflections](#dynamic-reflections) |

A settings file or a graphics profile of openOMSI is read too: its Vanilla is Classic, and every other
mode of it is Classic Plus. The options ClassicOMSI does not have are left out.

At night, the roads, the ground, the objects, the people and the vehicles take the light of the street lamps from the map's light
maps in every mode, as in OMSI 2 (see [Night light maps](FORMATS.md#night-light-maps)). Classic Plus and Modern make that light
stronger, and light a vehicle along its length instead of evenly.

Only your own bus lights the road, with the weak beam of OMSI 2, and in Classic a road without lamps is nearly black; Classic Plus
and Modern brighten the night a little. Two switches of theirs, both off by default, go further: each headlamp of your bus lights the
road, stronger and further, and the vehicles near you light it softly too, with one beam each.
Only the 48 nearest within 300 m do, fading in as they come nearer; the headlamps of the others glow, as in OMSI 2.

**Sun shadows** (`shadows`) are a separate switch in every mode: they can be turned on in Classic. The
Low preset starts them off; the other presets start them on, and changing them afterwards leaves the
mode alone.

The bus's own screens (IBIS, ticket and HTML terminals, LCDs) and its gauges are drawn as the bus's
files say. A mod can mark a material as its own light with `[matl_glow]` (see
[Content formats](FORMATS.md)).

## Quality presets

**Quality preset** sets the mode and most options at once. A preset that matches your settings
is shown; anything else reads *Custom*.

| Preset | Mode | Main changes |
| --- | --- | --- |
| **Low** | Classic | no MSAA, 75 % render scale, 512 shadows, sun shadows off, 128 mirrors (economical), 300 m view, few small objects, low rain, no puddles, at most 30 timetable vehicles |
| **Medium** | Classic Plus | the defaults: 2x MSAA, 8x anisotropic, 2048 shadows, 256 mirrors, at most 100 timetable vehicles |
| **High** | Classic Plus | 4x MSAA, 16x anisotropic, 512 mirrors, up to 1000 timetable vehicles |
| **Extra** | Classic Plus | 4096 shadows, far shadow distance, smaller objects |
| **Max** | Classic Plus | 1024 mirrors, all small objects, 2000 m view and 1500 m objects |
| **Ultra** | Modern (Classic Plus where Modern cannot run) | dynamic reflections on High, 8x MSAA, farthest shadow distance, mirrors redrawn every frame |

The video memory is left as it is. **Sun shadows** can be changed after any preset: Low starts
with them off, the others with them on.

**Optimise for my PC** measures your next drive for about a minute and adjusts the graphics to
reach the frame rate you aim at (*Automatic* is the screen's rate, or 60 to 144 fps). Your
settings are saved first; **Restore my previous settings** brings them back.

## Light and shadows

- **Brightness** (`brightness`, 0–150 %): how bright the world's light is, on every map and in
  every weather; 100 % keeps the original look. It is a player preference in Graphics, not a
  property of the weather, so changing maps or loading a saved situation does not change it. An
  old `br=` in custom weather is still read and written, but no longer sets the brightness.
- **Traffic headlight brightness** (`traffic_headlights`, 0–200 %): other vehicles' headlamp
  glow and beams on the road, in every mode. Your bus and street lamps are not changed.
- **Other vehicles light the road** (`traffic_beams` in Modern, `traffic_beams_plus` in
  Classic Plus; off by default): off, the headlamps of the vehicles around you only glow, as in Classic. A vehicle whose file has lights
  of its own for the road (`[spotlight_2]`, `[spotlight_cookie]`) keeps them.
- **Stronger headlights on your bus** (`own_beams`, Classic Plus and Modern, off by default): each headlamp of your bus
  throws a beam of its own, brighter and further than OMSI 2's. The dipped beam ends just below the height of the lamps: it is the `[spotlight]`
  with a range of up to 400, where the model has a longer one or no other. Off, your bus has OMSI 2's one spot light, as in Classic.
- **OMSI's shadow meshes** (`shadow_blobs`): the flat blob under a vehicle (`[isshadow]`), laid
  on the road. Off, only the sun shadow map shades under a vehicle.
- **Shadows cast by** (`shadow_casters`): every solid mesh, or only the `[shadow]` meshes as in
  OMSI 2.
- **Shadow distance** (`shadow_distance`): the detailed shadows reach 140 m round the camera;
  beyond, up to 700 m, the coarse far shadow map takes only what is 6 m across or more
  (*Normal*). *Far* lets everything from 2 m (cars, trees, houses) cast there, *Farthest*
  everything from 0.6 m (posts, people). The far map is drawn every fourth frame, so the cost
  is small, and its shadows are softer, with texels of a third to two thirds of a metre.

## Rain, puddles and snow

### Rain quality

| Rain quality | Drops on the glass | Spray | Falling streaks |
| --- | --- | --- | --- |
| **High** (default) | painted 30 times a second | every vehicle | full |
| **Medium** | 15 times a second | your bus only | half |
| **Low** | OMSI 2's texture rain | none | a quarter |

A change takes effect the next time the game starts.

Rain and snow stay outside your bus's bounding box. Heavy rain darkens the day enough for the
saloon lights to matter.

### Spray

On a wet road every vehicle's tyres throw up spray, in every mode: a fan of water behind each
wheel and a mist that drifts and settles. It grows with the square of the speed and the depth of
the puddle, and a bus throws more than a car. Spray shows within 100 m of the camera, at most
1400 puffs at once, and never inside the bus you are in. Some stock vehicles also spray through
their own `[smoke]` on a road wet through.

### Puddles

Wet roads mirror what stands round them when **Reflective objects reflect** is above 0, and always in Modern
(**Puddles**, `puddles`):

- **High** (default): traced up to 100 m at half the picture's size; your own bus (up to three
  coupled parts) is mirrored as real geometry out to 60 m.
- **Low**: within 40 m, at a quarter of the size, in half the steps.
- **Off**: no puddle reflections. Reflections on paint and glass stay.

From inside the bus they are seen through the windows, dimmed by the glass and the rain on it.
Dry and snowy roads and the mirrors draw none. On OpenGL the puddles show the sky only.

## Dynamic reflections

In Modern the windows of the buses round the camera (within 40 m, seen from outside) mirror what stands
round them: the scene is drawn again from the camera mirrored in the flank and in the end you look at. Four sides
mirror at once, those that fill the most of the picture, whichever bus they belong to; where one takes over from
another they fade. Paint that
has a reflection map mirrors it too, blurred and faint, and a bus of the AI mirrors less than yours
(**Dynamic reflections**, `window_reflections`):

- **High** (default): at the window's size up to 1440p, with everything the picture shows, 1500 m far.
- **Medium**: up to 720p, without the smallest objects, 600 m far.
- **Low**: 360p, the larger objects only, 250 m far.

The bus that fills the most of the picture has the chosen level, the others Low. One side in view is drawn anew each frame (on Low every other frame), by turns,
and the others are moved along with the camera and the bus until their turn comes. They need DirectX 12
or Vulkan on a computer: with OpenGL and on Apple's systems Modern is not offered, and a settings file that asks
for it gets Classic Plus.

From inside your bus its own panes mirror its inside, softly, in the same way (**Interior reflections**,
`interior_reflections`, on by default): the flanks of its sections, the windscreen and the rear
window each have a picture that holds only the bus, its driver and those in it. The windscreen mirrors less than
the other panes, and what is dark inside leaves the glass almost clear, so that by day little of it shows.
**Hide the driver in the reflections** (`hide_driver_reflection`, off by default) leaves the driver out of these pictures only.

The lit interior lamps of that bus light its whole inside in Modern. In the other modes, as in OMSI 2, a lamp lights
only the parts that name it.

The buses that mirror the street, and yours seen from inside, do not show the fixed picture OMSI 2 mirrors in
paint, chrome and glass (`[matl_envmap]`); tinted glass that OMSI 2 covers with it is shown grey and clearer. The
cars and the other buses do show it, so **Reflective objects reflect** (`reflections`) is not offered in Modern.

### Vehicle smoke

**Vehicle smoke** (`vehicle_smoke`): *All vehicles*, *Player only* (your bus and its sections) or
*Off*. It hides the vehicles' non-glowing smoke particles only. Scenery smoke, glowing effects
and spray keep their own settings. It works at once.

### Trees

**Windy trees** makes foliage sway in the weather's wind.

## Upscaling

The picture can be drawn smaller and brought up to the window's size. **Settings → Graphics →
Upscaling** (`upscaler`):

| Upscaler | Where | When it applies |
| --- | --- | --- |
| **Off** (`default`: a Catmull-Rom filter) | everywhere | at once, with the render scale |
| **AMD FSR 1** (`fsr1`) | everywhere | at once; *FSR quality* and *FSR sharpness* |
| **NVIDIA DLSS** (`dlss`) | Windows, NVIDIA RTX, DirectX 12 or Vulkan | next start |
| **AMD FSR** (`fsr`) | Windows, any card, DirectX 12 or Vulkan | next start |
| **Apple MetalFX** (`metalfx`) | Mac with Apple silicon, macOS 13+ | next start |

The temporal upscalers (DLSS, AMD FSR, MetalFX) use the last frames and take the place of the
anti-aliasing and the render scale. Set them with **Upscaling quality** (`upscale_quality`):
*Native* (only smooths edges), *Quality*, *Balanced*, *Performance*, *Ultra performance*. They are
not used with a headset or a triple screen. Where one cannot start, `game.log` says why and the
picture is drawn without it.

### NVIDIA DLSS

DLSS is offered only with an NVIDIA RTX card and NVIDIA's DLLs beside `classicomsi.exe`. They are not part of the
ClassicOMSI download. With another card DLSS is listed greyed, as unavailable, and its download is not shown. On Windows with an RTX card:

1. Open **Settings → Graphics**. Under **NVIDIA DLSS runtime (optional)**, read NVIDIA's licences
   (the buttons open them).
2. Tick the box to accept NVIDIA's Streamline and RTX/NGX terms.
3. Press **Install NVIDIA DLSS**.

The launcher downloads NVIDIA's official Streamline SDK 2.14.1 from NVIDIA's GitHub release,
checks its SHA-256 and each DLL's NVIDIA signature, and installs only `sl.interposer.dll`,
`sl.common.dll`, `sl.dlss.dll`, `nvngx_dlss.dll` and their licences. It then restarts to show
DLSS. NVIDIA's runtime still checks the card and driver when it starts.

### AMD FSR

The Windows x64 package includes AMD's four FidelityFX SDK 2.4.0 DLLs, which AMD's licence lists
as MIT-licensed. FSR is offered on any vendor's card where the runtime supports it.
AMD's library holds several versions and picks one by the card: FSR 4 on a Radeon RX 9000, for
example. Before the first drive with it the menus say which it can be, *AMD FSR 3.1 / 4.1* (*3.1 / 4.0* for frame
generation); after it they show the version that ran, such as *AMD FSR 4.1.2*.
If the card cannot run it, the launcher lists FSR greyed, as unavailable, from then on; with OpenGL or DirectX 11
chosen it does the same.

### Licensing

ClassicOMSI's own source, DLSS and FSR integration included, is AGPLv3. NVIDIA's and AMD's
binaries keep their own licences; installing NVIDIA's DLLs yourself gives you only the rights
NVIDIA grants. Details: [Upscaler licensing](UPSCALER_THIRD_PARTY_LICENSING.md)
and [NVIDIA DLL license scope](NVIDIA_DLL_LICENSE_SCOPE.md). DLSS and AMD FSR still need testing
on more graphics cards; see [Testing DLSS and FSR 3](UPSCALING_TESTS.md).

### Apple MetalFX

MetalFX is part of macOS: nothing to install. It scales up as far as the Mac's chip allows,
twice a side on most, so *Ultra performance* may be drawn at that size (`game.log` says so).
Glass and rain are passed to it as a mask on macOS 14.4 and newer. It is not offered on an Intel
Mac or on macOS 11 and 12.

### Frame generation

**Frame generation** (`frame_generation`) shows generated frames between the drawn ones: smoother
motion for a little more input lag. It needs one of the temporal upscalers on.

| Choice | Where |
| --- | --- |
| **AMD FSR** (`fsr`) | Windows with DirectX 12, any card FSR runs on |
| **NVIDIA DLSS 2x** (`dlss2x`), **3x**, **4x** (`dlss3x`, `dlss4x`) | Windows with DirectX 12 and DLSS upscaling; 3x and 4x on an RTX 50 |
| **Apple MetalFX** (`metalfx`) | macOS 26 or newer with MetalFX upscaling |

With MetalFX there is one generated frame between every two drawn ones, so 45 drawn frames a second
show as 90:

- Motion looks smoother. The controls answer a little later (half a frame) and no faster than
  the drawn frames.
- Generated frames cost the chip time too: about 5 ms per million pixels on an M2. At the Mac's
  full resolution it can show fewer frames than without it.
- With V-sync on, the game draws half the display's rate.
- The HUD, menus and pause screen are not interpolated. Screenshots show drawn frames only.
- After 15 s, when two readings in a row find fewer than 30 drawn frames a second, the game turns
  it off for this drive and says so. Switching it off and on in the menu tries again.
- With the frame rate shown, the corner reads e.g. `90 fps (45 + FG)`.

It is switched in the game's menu without a restart.

## Graphics API

**Settings → Graphics → Graphics API** (`graphics_api`, not on a Mac) names the interface the
game asks for first. The others follow, so a machine without it still starts.

| Platform | Automatic tries |
| --- | --- |
| Windows | DirectX 12, Vulkan, OpenGL, ANGLE (Vulkan first with a discrete AMD Radeon) |
| Linux | Vulkan, then OpenGL |
| Mac | always Metal |

After a lost device on Vulkan, *Automatic* keeps to DirectX 12 on that machine until the next
version, or until `~/.classicomsi/vulkan-lost` is deleted.

**ANGLE (DirectX 11)** (Windows) runs OpenGL ES through Google's ANGLE on the card's DirectX 11
driver. It is for chips whose DirectX 12, Vulkan and OpenGL drivers are missing or broken (Intel
HD Graphics 2000–4000, AMD Radeon HD 5000/6000). It is tried last, and only when `libEGL.dll` and
`libGLESv2.dll` are beside `classicomsi.exe`. The Windows x64 package ships them (there is no ARM64
build). With ANGLE the log names the adapter `ANGLE (…Direct3D11…)`.

## Memory and distances

- **Video memory** (`video_memory`): all the game keeps on the graphics card (textures, models,
  the picture). *Automatic* is nine tenths of a discrete card's memory, never more than the
  driver's budget. Big maps stay within it through compressed textures and tiles that free
  everything when they unload. OMSI's `texmemlimit` is not read.
- **Compress textures on loading**: loose pictures compressed to BC1–BC3.
- **Keep already compressed textures compressed**: off decodes them to RGBA, for a driver that
  mishandles block formats, at four to eight times the memory.
- **Neighbour tiles**: how many tiles round the one you are on stay loaded, as in OMSI 2 (2 by default, 1 to 20).
- **Object distance** and **Small objects**: how far and how small objects are still drawn.

## Mirrors

**Mirrors** (`mirror_size`) sets the resolution of the bus's mirror pictures (0 turns them off).
**Bus mirror refresh** (`mirror_refresh`) sets how often they are drawn: *None* (a frozen
picture), *Economical*, *Full* or *Every frame*. **Shadows in the mirrors** and **Smoke and spray in the mirrors**
add those (both off).

### Mirror panels

Copies of the bus's mirrors can be laid over the picture, so the street behind is in view without
looking at the glass. A panel shows its mirror as the glass in the model does (turned over, or on
its side).

1. In the cab, press **Ctrl+M** to show or hide the panels.
2. Press **Ctrl+Shift+M** to start the editor. Each panel gets a yellow frame.
3. Arrange the panels with the keys below.
4. Press **Esc** (or **Ctrl+Shift+M** again) to end the editor and keep the layout.

| In the editor | What it does |
| --- | --- |
| left drag | move a panel |
| wheel / `Shift+wheel` | taller or shorter / wider or narrower |
| `[` / `]` | narrower / wider (the panel under the cursor) |
| `;` / `'` | shorter / taller |
| arrows | turn that panel's mirror |
| `Alt+arrows`, `Page Up` / `Page Down` | shift the mirror across and up, forward and back |
| `-` / `+` | narrow / widen its field of view |
| `R` / `Shift+R` | put this mirror / every mirror back as the bus has it |
| `Insert` | add a panel (main side mirrors first) |
| `Delete` | remove the panel under the cursor |
| `C` | show another mirror in it |

Outside the editor the panels are only pictures; mouse and keys work as always. The layout is
kept per bus in `~/.classicomsi/mirror_hud.cfg`; mirror turns and fields of view per bus in
`mirrors.cfg`. **Settings → Camera → Mirror panels on the screen** gives a bus without a layout
its first panels.

The panels need the mirrors on (`mirror_size` not 0) and are redrawn at the *Bus mirror refresh*
rate. **Mirror panels every frame** (`mirror_hud_every_frame`) draws the panels' mirrors every
frame instead, at the cost of one mirror picture a frame per panel. Panels are not drawn in VR.

## Triple screen and VR

Three monitors as one wide view: [Triple screen](triple-screen.md). OpenXR headsets on
Windows: [Virtual reality](VR.md). The settings for both are in
[Launcher and settings](LAUNCHER.md#outside-views-head-tracking-triple-screen-vr).
