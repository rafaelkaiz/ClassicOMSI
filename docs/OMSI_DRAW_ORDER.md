# How Omsi.exe draws a frame, and where ClassicOMSI differs

Many map glitches in ClassicOMSI have one root: a surface that Omsi.exe hides by the order it
draws things in, or by its depth test, shows here (or the other way round). Layers of roads a
few millimetres apart, a red bus lane that comes and goes, a pavement that changes texture
with the distance, grass between tram rails. This page sets down Omsi.exe's order and depth
state as read from the executable (Steam build, 8 503 440 bytes), compares it with
ClassicOMSI's renderer point by point, and lists the fixes that follow.

Addresses are virtual addresses in that build. Omsi.exe is a Delphi program: its render
states all go through one cached wrapper, `SetRenderState(state = edx, value = ecx)` at
0x800d80 (and `SetTextureStageState` at 0x800d10), so every state change can be listed from
the calls to it. The frame's passes carry their own names: each is timed under a label such as
`RS.mR.Surf`, which is where the names below come from.

## 1. Omsi.exe: the passes of a frame

`BeginScene` → 0x6f2bf4 (clears, stencil for the view out of the cab) → 0x6f15fc, the scene,
in this order → `EndScene`:

| # | Label | Call | What it draws |
|---|---|---|---|
| 1 | `RS.SkyLights` | 0x6ef7c8 | Sky, sun, moon |
| 2 | `RS.mR.preSurf` | 0x78ee90 (0) | Map, priority `TMRP_PreSurfaces` |
| 3 | `RS.mR.Surf` | 0x78ee90 (1) | Map, priority `TMRP_Surfaces`: **terrain, painted ground, splines**, then surface objects (§2) |
| 4 | `RS.mR.OnSurf8B` | 0x78ee90 (2) | Map, priority `TMRP_OnSurfaces` |
| 5 | `RS.WetGroundRefl` | 0x6ef8c8 | Reflections on wet ground |
| 6 | `RS.VehShadows` | 0x6ef9b4 | Vehicles' shadow blobs |
| 7 | `RS.HumansOutside` | 0x6ef9e4 | People outside the bus |
| 8 | `RS.TMRP_1` | 0x78ee90 (3) | Map, priority `TMRP_1` (`[rendertype] 1`), and the water |
| 9 | `RS.TMRP_2` | 0x78ee90 (4) | Map, priority `TMRP_2`: **every object without `[rendertype]`** |
| 10 | `RS.TMRP_3` | 0x78ee90 (5) | Map, priority `TMRP_3` (`[rendertype] 3`) |
| 11 | `RS.RenderAIVeh` | 0x6f04a0 | AI vehicles |
| 12 | `RS.RenderOtherUserVeh` | 0x6f04c4 | Other players' vehicles |
| 13 | `RS.DrawAllParticles` | 0x5a4230 | Smoke, spray |
| 14 | `RS.maps.RenderLights` | 0x78e860 | The map's lamp flares |
| 15 | `RS.RenderAIVehLights` | 0x6f04dc | AI vehicles' flares |
| 16 | `RS.RenderOtherUserVehLights` | 0x6f04f4 | Other players' flares |
| 17 | `RS.TMRP_4` | 0x78ee90 (6) | Map, priority `TMRP_4` (`[rendertype] 4`) |
| 18 | `RS.Precip` | 0x7557d8 | Rain and snow |
| 19 | `RS.HumansInMyBus` | 0x6f050c | Passengers in the player's bus |
| 20 | `RS.RenderMyUserVehs` | 0x6f0b08 | The player's own vehicles, last |
| 21 | — | 0x78ee90 (6), 0x7557d8 | `TMRP_4` and the rain again (the view through the cab's glass) |
| 22 | `RS.CheckSunVisible` | 0x6f0f20 | Sun occlusion query |

`[rendertype]` (read and written by the editor at 0x7b24fc, field `+0x1e9` of the object
type) maps to the priority: `presurface` 0, `surface` 1, `on_surface` 2, `1` → 3,
none → 4, `3` → 5, `4` → 6. ClassicOMSI's `RenderType` already has these seven.

## 2. Omsi.exe: inside one map pass (0x78ee90)

For priority 1 (`TMRP_Surfaces`) only, before the objects:

1. **Terrain, tile by tile**, in the map's tile list (`map+0x118`). For each tile the base
   terrain is drawn with blending off (`ALPHABLENDENABLE` 0, 0x78f74e). Then **each painted
   ground layer draws the same terrain mesh again**, blended (`ALPHABLENDENABLE` 1,
   `SRCBLEND` `SRCALPHA`, `DESTBLEND` `INVSRCALPHA`, 0x78f7a1–0x78f7cd) with the layer's
   texture and mask in the texture stages. The vertices are the same, so the depth is the
   same to the bit, and with `LESSEQUAL` **a painted layer always covers the terrain under
   it**, and the layer painted last covers the earlier ones.
2. A per-tile mesh at `tile+0x70`, for each tile (0x78fb64, 0x78fb85), drawn only when it is
   set, with the tile's matrix (`tile+0xf8`). The tile's constructor clears it (0x791a53) and
   its destructor frees it (0x791d77); no code was found that sets it, so it is most likely
   never drawn (an indirect write is not ruled out). It is not the tile's forest, which is
   `tile+0x84` (0x78fd90).
3. **Splines, tile by tile, each tile's splines in its list order** (`tile+0x7c`, drawn by
   0x5b27dc). Splines have no priority of their own: all of them are drawn here, after the
   whole terrain and its paint, and before any surface object. A spline's mesh is drawn by
   the common mesh routine (0x7c33dc), which goes through the material slots in their order
   and draws each subset as it comes (`DrawSubset`), blended or not: **a spline's blended
   parts are drawn in its own turn**, not after the opaque parts of the splines that follow.

Then, for every priority (0x78eaec): **objects tile by tile, each tile's objects in its list
order**, those whose type has this priority, each by its own `Render` (virtual `+0x0c`).
There is **no sorting by distance** of map objects or splines, opaque or blended.

## 3. Omsi.exe: depth and alpha state

| Item | Value | Where |
|---|---|---|
| Depth function | `LESSEQUAL` everywhere: `ZFUNC` is never set, so Direct3D's default holds | no call with state 0x17 |
| Depth buffer | 24 bits | — |
| Projection | `D3DXMatrixPerspectiveFovLH`, near **0.1 m**, far **100 km** (main camera, 0x6ffcd1; another view 500 m, 0x67d113) | 0x7edbe2, 0x7edefa |
| Depth resolution that gives | 0.1 mm at 10 m, 0.6 mm at 32 m, **6 mm at 100 m, 6 cm at 316 m** | computed |
| Depth write | Per material, from `[matl_noZwrite]` alone | 0x7fd6c4 |
| `[matl_alpha] 1` | Alpha test `ALPHAREF` 0x80, `ALPHAFUNC` `GREATER` (5) | 0x80006b, 0x80008f |
| `[matl_alpha] 2` | Blended, alpha test off, depth written | 0x7fd6c4 |
| A slot faded out by `[alphascale]` | Drawn like any other, so its depth is written although nothing is seen: the slots are drawn in a loop that looks at no alpha | 0x7c33dc |
| `[matl_alpha]`, any other number | Opaque: the draw only tells 1 and 2 apart | 0x800040, 0x800099 |
| `[matl_noZcheck]` | Nothing in the draw: the flag is read into the material (0x7fbfbc) and no draw state follows from it; it only marks panes for the raindrops | 0x7fd6c4 |
| `[matl_Zbias] n` | `DEPTHBIAS` set to the material's value, back to 0 after | 0x8001e1, 0x800c55 |
| Culling | Counter-clockwise (`CULLMODE` 3) for the world; none (1) while the sky and the stencil are drawn | 0x6f2f61, 0x6f306e |
| Splines | No state of their own: every line of a `.sli` goes to the reader of a model's materials first (0x5ac55b to 0x7fbee0), so a texture there takes the same commands, and they are drawn by the rules above (0x7c33dc, as objects) | 0x5b27dc |

Three consequences matter for maps:
- A blended road part hides what is drawn behind it later. ClassicOMSI once kept the depth of
  all blended ground out until the ground was done, so the carriageway of `4Schnellstr_4Spur.sli`
  (`[matl_alpha] 2`, listed after the barrier) was painted over the barrier in its middle.
- Ties of equal depth are decided by the order of §1 and §2: later wins.
- Two surfaces a few millimetres apart are **not** reliably ordered in Omsi.exe either past
  some 100 m: the 24-bit buffer cannot tell 5 mm apart there. Maps are built to look right up
  close; far away OMSI 2 shimmers too.

## 4. ClassicOMSI: how it draws the same frame

ClassicOMSI draws the ground in the map's order, as Omsi.exe does (§7, F1): the terrain, then
the splines, then the surface objects, each kind tile by tile in the order of `global.cfg`
(`omsi_cfg::tile_order`) and within a tile in the order its file lists them. Everything
else is **batched** by material and sorted by distance, with these depth tricks:

| Trick | What it does | Where |
|---|---|---|
| Reversed-Z float depth, near 0.1 m | Far more precision than 24 bits far away | `view.rs` |
| Level ground | Of two ground surfaces at exactly one height the later one of section 2 is seen: the terrain and its paint are put a depth step further from the eye, objects before the terrain two; surface objects come one step nearer than the splines, those on surfaces two; a spline exactly level with an earlier one of its tile over at least 0.05 m² comes a step nearer than that one (`spline_ties.rs`), its paint one more. A step is about 0.3 mm of height at 10 m from the driver's seat, and 2 mm at 100 m | `03_vertex.wgsl` (`scene_clip`), `frame_plan.rs`, `place_step.rs` |
| Shadow blobs | Pulled towards the eye along the line of sight, by 0.46 % of the distance and 1.8 cm | same |
| Draw order depth step | Of two surfaces of one model in one plane, the later one is brought nearer by up to 3 steps | `upload.rs` (`draw_order_level`) |
| Blended draws | Sorted by distance, those of the ground in the map's order; the player's vehicle last | `passes/batch.rs` |

A vehicle's slot that is faded out, such as the rain film on a dry day, puts only its depth in its turn of
the model's order; so does a wet film, whose drops are drawn over the finished picture. With
`[matl_noZwrite]` neither hides anything.

**Blending.** Omsi.exe never sets `D3DRS_SRGBWRITEENABLE` (0xC2), so Direct3D 9 mixes the encoded
colours: grey 200 under black at half is 100. ClassicOMSI draws the scene through a view of its
picture that is not sRGB (`picture_format`) and its shaders write encoded colours
(`picture_colour` in `colour.wgsl`), so every blend, the lamps' glow and the multisampling mix the same
numbers; what reads the picture afterwards still gets linear light. Mixed in linear light the same
grey came out 146. Effects OMSI 2 does not have - falling rain, drops, mirrored streets - keep
the look of light through `picture_alpha`. OpenGL has no such view: it blends linear light, with an
estimate of what lies behind for the materials where that shows most (`encoded_blend_alpha`,
`encoded_pane_alpha`).

## 5. Differences, and what each shows on screen

| # | Omsi.exe | ClassicOMSI | Seen on screen |
|---|---|---|---|
| D1 | Splines of a tile in list order after the whole terrain; later wins ties | The same; short segments of one material within 48 m still share a draw | Nothing known |
| D2 | Roads and terrain at their true depth | The same, but for the steps of §4 | Nothing known |
| D3 | Painted ground is the terrain mesh drawn again, same depth, always wins | Painted ground is a separate mesh pass at the terrain's depth, not pulled | Where the paint and the terrain do not coincide to the bit, the base texture can win (not seen yet on a map) |
| D4 | No distance sort at all for map objects and splines, also blended ones | Blended draws sorted by distance | Blended map layers (glass, foliage cards, decals with `[matl_alpha] 2`) can overlap in another order than in OMSI 2 |
| D5 | A spline draws all its subsets in its own turn, blended ones too | A spline's blended parts wait until the opaque parts of every spline are drawn | A later spline that covers an earlier one's blended part is covered by it instead (not seen yet on a map) |
| D5 | Order: terrain → splines → surface objects → on-surface objects | The same, but the blended painted lines of splines come after the surface objects | A blended line over a junction object blends with its asphalt, where OMSI 2 blends it with what lies below |
| D6 | 24-bit fixed depth: 5 mm apart fight past ~100 m | Float depth, far finer | Far away ClassicOMSI is steadier than OMSI 2; up close the pull can push a lower layer over a higher one |

## 6. Case: GE-Buerer Straße (Ruhrgebiet)

Tile `-12_11`, the tram stop around local x 115–130, y 170–290 (world about −3480, 3480).
OMSI 2 shows asphalt between the tram rails and light slabs on the platform at every distance.
ClassicOMSI showed a green strip between the rails and, from afar, a herringbone pavement.

**The green strip was not a matter of draw order.** Found by leaving out one spline type at a
time in a local debug build:
- It comes from `Splines\ADDON_RUHR_NF6D\Meterspur_normal.sli`. The track defines one
  `[texture]` (index 0), but its last `[profile]`, a plane between the rails at about +0.16 m
  (over the street's +0.09 m), asks for texture **2**.
- ClassicOMSI's renderer gave a mesh range with no material of its own the scene's material 0
  (`inst.materials.get(slot).unwrap_or(0)`), the terrain's grass: the plane was drawn as grass,
  over the street. Omsi.exe does not draw such a profile. Fixed by leaving those ranges out of
  the drawn spline mesh (#76). 335 of the 39,393 splines of a full install have such a profile,
  among them every `Meterspur_*` track of Düsseldorf, Wuppertal and the Ruhr.
- The street there is not painted ground: the tile's asphalt paint (`str_asphdrk.bmp`, 26 %)
  lies in another part of the tile. An earlier reading of this section that put the paint over
  the track was wrong.
- Drawing the ground in Omsi.exe's order (F1) does not touch the strip: with the profile
  drawn again the strip is back in either order.

Related, read from Omsi.exe: a `[terrainmapping]` texture sets a flag on the texture record
(+0x62, +0x63 for `_alpha`, read at 0x7fe402); the face is then drawn with blending and alpha
test off and with **groundtex 0's texture** on stage 1 (0x7fcc78; `map+0x38`, stride 0x94).
The painted layers are not drawn on terrain-mapped faces, as in ClassicOMSI.

The herringbone pavement from afar: `Terrain-Spline_Innenstadt8` at 0.148 m with
`Terrain-Spline_Innenstadt2` 5 mm above it, just outside the 4 mm of `SAME_HEIGHT` (D1).

## 7. Fixes this suggests

| Fix | What it changes | Maps it would change (known) |
|---|---|---|
| F1. In the ground pass, draw as Omsi.exe does: terrain and paint, then each tile's splines in list order, then surface objects, then on-surface objects, ties to the later draw; drop the 4 mm / 80 % heuristic | D1, D5 | Ruhrgebiet (the Buerer Straße pavement), London red bus lanes (#2853), any map with stacked terrain splines |
| F2. Draw each painted ground layer on exactly the terrain mesh it paints, after it, with an equal-depth test, so that it always covers the base | D3 | Any map with painted ground over terrain with splines under it (none measured yet) |
| F3. No surface pull for a spline part that lies under the terrain or painted ground at that point | D2 | Any track laid under the terrain or painted ground (none measured yet) |
| F4. Map objects and splines with `[matl_alpha] 2` in list order, not by distance | D4 | To be measured |

F1 is done. Without rain it changed under 0.1 % of the pixels of one view each of Spandau,
Grundorf, Köln, London, Hamburg, Numazu, Beijing, Düsseldorf, Novi Sad and the Ruhr, and the
frame rate of Spandau and the Ruhr stayed (77 to 87 and 86 to 87 fps over the same 80 s); the
red bus lanes of Crystal Palace Parade, which the 4 mm heuristic was made for, hold by the
order alone. F2 and F3 wait for a map that shows their
difference. Each fix needs before/after screenshots of the maps above and of Spandau and
Grundorf, which must not change.

The tile list (`map+0x118`) is filled in the order of `global.cfg`'s `[map]` entries
(0x77b6e0).

The passes before a slot's draw (0x7fc878, for a texture with flag `+0x5e`, twice with `+0x5f`,
and only with two settings on, 0x859e9c and `+0x148` of 0x859448) change no order: they draw the
slot with `SRCBLEND` `ZERO` and `DESTBLEND` `ONE`, so no colour, with `ZWRITEENABLE` 0, so no
depth, and with `STENCILPASS` `REPLACE` and a reference of 2 or 3: they only mark the pixels of
that surface in the stencil. The mesh of a tile (`tile+0x70`, section 2) is written nowhere in
the map's code (0x770000 to 0x7b0000) but by the tile's constructor and destructor.

## 8. What ClassicOMSI still does of its own, checked

One view of each of nine maps (Beijing, Berlin-Spandau, Düsseldorf, Grundorf, Hamburg, Köln,
London, Project Numazu, Ruhrgebiet), noon, 1600x900, against main at `155119c`, counting the
pixels that differ by more than 12 of 255 in a channel:

| Change | Pixels that differ |
|---|---|
| No draw order depth step (`OMSI_NO_DRAW_ORDER_DEPTH=1`) | 0 in the nine |
| No merging of short spline segments (`OMSI_NO_SPLINE_BATCHING=1`) | 0 in the nine |
| A spline's blended parts drawn in its own turn, as in section 2 | 0 in eight, 3 in Project Numazu |

The first two stay: the merging only saves draws, and the step is how the later of two
surfaces of one object in one plane wins here, where objects are not drawn in list order.
The third is not in the game: no map at hand shows the difference it would make.
