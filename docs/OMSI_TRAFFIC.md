# How Omsi.exe runs its AI traffic, and where ClassicOMSI differs

ClassicOMSI's AI traffic grew from rules of its own and keeps producing behaviour the
original does not have. Before it is written again, this document sets down what Omsi.exe
does, part by part, as read from the executable (Steam build, 8 503 440 bytes):

1. Paths and reservations, pedestrians included
2. Spawning and despawning
3. Driving, following and lane changes
4. Traffic lights
5. Timetable vehicles
6. Pedestrians and passengers
7. Summary for the rewrite

Addresses are virtual addresses in that build. Omsi.exe is a Delphi 2010+ program with
extended RTTI: every class's VMT lists its methods by name with their parameters, and every
class and record lists its fields by name with their offsets. The names below (methods,
fields, parameters) are Omsi.exe's own, read from that RTTI; the method and field tables were
dumped with the `vmt` and `rec` commands of the disassembler used for this document. Older
comments in ClassicOMSI's code cite addresses of another build (for example `FUN_00716970`
for what is 0x716a4c here, `FUN_00710ee0` for 0x710fbc): they are the same functions, shifted.

Statements are read from the code unless marked *(inferred)*.

## 1. Paths and reservations

### 1.1 The objects

The path network lives in two classes and a handful of records. One `TTrafficPathManager`
(global pointer at 0x85912c) owns the whole network; the map (`TMap`, global 0x859d94) keeps,
per tile (`TMapKachel`, `TMap.Kacheln` +0x118), the tile's `PathGroups` (+0x60) and
`PathSegments` (+0x64). A path is addressed by `TPathID = (kachel, path)`, a tile index and an
index into that tile's `PathSegments`; `TTrafficPathManager.PathSegment(TPathID)` (0x713b68)
resolves it and returns nil for an index out of range.

**`TPathSegment`** (VMT 0x70f5bc, size 0x1f4, a `TMapObjInst`): one path, one direction of
travel unless it is two-way.

| Offset | Field | Meaning |
|---|---|---|
| +0x138 | `parent_IDCode` | ID of the spline or object the path belongs to |
| +0x13c | `parent_pathindex` | its index among the parent's paths |
| +0x144 | `typ` | the path type from the definition (`[path]` type, spline path type) |
| +0x150..+0x15c | `startOffsetX/endOffsetX/startOffsetY/endOffsetY` | offsets from the spline's axis (0 for object paths) |
| +0x164 | `width` | |
| +0x168 | `laenge` | length (m) |
| +0x16c | `reverse` | 0 forward, 1 reverse, 2 both ways *(inferred: a mirrored spline swaps 0 and 1 and leaves 2 alone, 0x7a16f6)* |
| +0x170 / +0x174 | `next` / `previous` | `array of TPathLink`: the paths that follow and precede |
| +0x178 / +0x180 | `nextL` / `nextR` | the neighbouring lanes of the same spline (§1.3) |
| +0x188 | `group` | `TPathGroupID = (kachel, pathgroup)` |
| +0x190 | `grouppath` | index of the path inside its group |
| +0x194 | `pathline` | index into `TTrafficPathManager.PathLines` |
| +0x1a0 | `blinker` | the definition's indicator value (signed byte) |
| +0x1a1 | `switchdir` | `[switchdir]` (−1 if none) |
| +0x1a2 | `crossingproblem` | `[crossingproblem]` |
| +0x1a3 | `blockiert` | blocked state written each frame from the traffic light (§1.5) |
| +0x1a4 | `ampelblocking` | pointer to the light's state byte, or nil |
| +0x1a8 | `anforderung` | "request" flag for a demand-actuated light |
| +0x1ac / +0x1b0 / +0x1b4 | `anforderungPnt` / `anforderung_Frame_Pnt` / `approachdist` | pointers into the traffic light group |
| +0x1b8..+0x1c0 | `AIDens`, `AIDensAct`, `AIDensRel` | density per vehicle group (spawning, part 2) |
| +0x1c8 | `rules` | `array of TPathRule` (`[rule]` entries; `TPathRule.priority` at +0x0d) |
| +0x1cc | `parallel` | `array of TPathID` (§1.4) |
| +0x1d0 | `crossings` | `array of TPathCrossing = (other: TPathID, parallel: Boolean)` (§1.4) |
| +0x1d4 / +0x1d8 | `crossing_min` / `crossing_max` | the stretch of this path (m from its start) that some crossing path overlaps |
| +0x1dc | `reservations` | `array of TPathReservation = (PathInfo: PPathInfo, typ: Byte)` (§1.6) |

**`TPathGroup`** (VMT 0x70ef30, size 0x24): the paths of one spline or one object.

| Offset | Field | Meaning |
|---|---|---|
| +0x04 | `paths` | `array of TPathID` |
| +0x08 | `pathblockinglinks` | `array of Integer`, per path the index of its last `[blockpath]` entry, −1 if none |
| +0x0c | `PathBelegung` | `array of TPathBelegung`, the bodies on the group's paths this frame |
| +0x10 | `platztest` | 1 for a spline's group, 3 for an object's group (0x7a11fb, 0x7a1edb) |
| +0x14 | `reservierungen` | `array of TPathGroupReserv` — never filled (§1.8) |
| +0x18 | `pathblockings` | `array of TPathGroupBlocking` from `[blockpath]` |
| +0x1c | `ampel` | |

**`TPathInfo`** (record, size 0x110): a vehicle's (or pedestrian's) place on the network, the
argument of nearly every path call. The fields this part uses:

| Offset | Field | Meaning |
|---|---|---|
| +0x00 | `veh_type` | who drives it: 0 the player, 1 a timetable bus, 2 random traffic (written by `MakeVehicle`, §2.4) |
| +0x01 | `uvg` | vehicle group index (densities) |
| +0x02 | `railroad` | |
| +0x04 | `pathPos` | position relative to the path: x lateral, z along it |
| +0x10 | `path` | current `TPathID` |
| +0x1c | `reverse` | driving against the path's direction |
| +0x20 | `hdg` | heading relative to the path |
| +0x24 | `IDCode` | pointer to the vehicle's ID |
| +0x28 | `vehicle` | the vehicle object |
| +0x2c | `veloc` | speed (m/s) |
| +0x30..+0x3c | `x_L`, `x_R`, `z_B`, `z_F` | the body's box: left, right, back, front |
| +0x48 | `absposition` | pointer to the vehicle's world matrix |
| +0x50 | `reserveGroup` | |
| +0x54 | `blinker` | |
| +0x58 / +0x6c / +0x94 | `nextpath`, `nextpathSeg`, `nextpathID` | the next five paths of its way |
| +0xbc | `reservePaths` | `array of TPathID`: the paths it has reserved (§1.6) |
| +0xc0 | `Spurwechsel` | lane change in progress (sign = side) |
| +0xca | `on_crossing` | its body overlaps its path's crossing stretch (§1.5) |
| +0xdd | `einsatzfahrzeug` | emergency vehicle |
| +0xe0 | `martinshorn` | siren |
| +0xe4 | `getrieben_von_einsatz` | ≥ 0 while it is pushed on by an emergency vehicle behind |

### 1.2 Path definitions in the files

**Objects (`.sco`).** The object loader reads one `TObjectPathInfo` (record, size 0x4c) per
path into the object's list (`+0x254` of the object class), at 0x7b7122..0x7b7a4c:

| Keyword | Read at | What it sets |
|---|---|---|
| `[path]` | 0x7b7122 | a new path: x, y, z (stored as position x, z, y), heading, radius (stored as 1/radius when not 0, 0x7b738c), length, gradient at start and end, type (byte +0x2d), width, reverse (byte +0x34), blinker (byte +0x35). Defaults: `ampel` −1, `switchdir` −1, `crossingproblem` false |
| `[path_2]` | 0x7b7131 | as `[path]`, plus the cant at start and end (`neigung_strt/end`), which `[path]` leaves 0 |
| `[use_traffic_light]` | 0x7b77ba | the last path's `ampel`: index of a light in the object's traffic light group |
| `[switchdir]` | 0x7b7818 | the last path's `switchdir` (signed byte) |
| `[crossingproblem]` | 0x7b788a | the last path's `crossingproblem` = true |
| `[blockpath]` | 0x7b78d3 | appends `(BlockedPath: Integer, param: Byte)` to the last path's `blockings` |

**Splines (`.sli`).** A spline's `[path]` entries (0x5acc77) become `TSplinePathInfo`
(size 0x20): type, offsetX, offsetY, width, reverse, cant, rail data. A spline path has no
blinker, light, blocking or crossing problem.

### 1.3 Building the network: `TMapKachel.RefreshPathSegments` (0x7a0f6c)

Called when a tile's paths are (re)built. It frees the tile's segments and groups, then:

**Splines** (0x7a1074..0x7a1d9b). For each spline segment with paths, a new `TPathGroup`
(`platztest` = 1) whose `paths` has one entry per spline path; the spline remembers its group
(+0x2e0). Per path a `TPathSegment` (`TPathSegment.Create(typ, rules)`, 0x711b88) gets the
parent's ID and path index, offsets from `TSplinePathInfo` (start = end), width, reverse, the
spline's length, and the spline's geometry as its helper. A mirrored spline negates the offsets
and swaps reverse 0↔1. `blinker`, `crossingproblem`, `ampelblocking` and the request pointers
are 0/nil. The initial `AIDens` is a constant times the length (times the `[rule]` density for
the scenario when the path has one). Two consecutive paths of a spline's list with the same
`typ` and the same `reverse` are made neighbours: the later one's `nextL` is the earlier one,
the earlier one's `nextR` the later one (0x7a1c81..0x7a1d85). Nothing checks how far apart
they lie: the order of the paths in the spline file decides.

**Objects** (0x7a1da1..0x7a2efe). For each placed object whose type has paths, a new
`TPathGroup` with `platztest` = 3 and a `pathblockinglinks` entry per path. Per path a
`TPathSegment` whose helper spline is built from the `TObjectPathInfo` (position, heading,
radius, length, gradients, cant), with offsets 0, its width, length, reverse, `switchdir`,
`blinker` and `crossingproblem`. If the path has `ampel` ≥ 0 and the object has a traffic
light group, `ampelblocking`, `anforderungPnt`, `anforderung_Frame_Pnt` and `approachdist`
point into that group's light (0x7a2573..0x7a276d). Then each `[blockpath]` entry of the path
becomes a `TPathGroupBlocking` in the group (0x7a2cd9..0x7a2edf):
`blockingpath` = this path, `blockedpathRel` = the named path's index in the group,
`param` = the entry's second value, `active` = 0, and `pathblockinglinks[this path]` = its
index.

**An object's paths on its height field** ("Path deform", 0x7ba930, called at 0x7b8c84 when
the object type has a `[crossing_heightdeformation]` mesh). The paths in the file are flat;
when the type is loaded each record (76 bytes: position +0x00, heading +0x0c, inverse radius
+0x10, length +0x14, gradient at the start +0x18 and the end +0x1c, cant at the start +0x20
and the end +0x24, height difference +0x28, flag +0x2c) is laid on the mesh with a ray cast
down from 300 m at the path's start and at its end (the end found with `CircleToNorm`). An object path's gradients and cants are
rises per metre, where a spline's are per cent:

- start hit: the start's height += the mesh's height there; with the hit's normal turned
  into the path's direction, gradient at the start −= `n.z / n.y` and cant at the start
  += `n.x / n.y`;
- end hit: height difference = end height + the mesh's height there − the (new) start
  height, and the gradient and cant at the end change the same way; no hit: height
  difference = end height − the (new) start height;
- the flag is set, and the helper spline then takes its end height from the height
  difference instead of from the gradients alone.

So a vehicle on a crossing rides the crossing's own surface. Paths left flat lie up to the
depth of the field under or over the road (0.7 m at Spandau's Juliusturm crossing).

### 1.4 Linking: `TTrafficPathManager.PathSegmentPostCalc` (0x7211e0)

**Ends that meet** (0x721588..0x7218e1, then the link writing that follows). Every path has two
ends; two ends are joined when

- both paths have the same `typ`,
- their tiles are the same or neighbours (tile x and y each differ by at most 1), and both
  tiles are loaded,
- the second end lies within 0.2 m of the first in x and in z in the first end's frame
  (0x72182e, 0x721845 against the 80-bit 0.2 at 0x72297c; a difference of exactly 0.2 still
  joins) and at most 0.2 m away in 3D (0x7218da against the single 0.2 set at 0x72151f; the limit stays 0.2 for
  every candidate, so every end that near is joined, not only the closest),
- the two ends do not point the same way. Each end has a frame pointing *into* its path:
  the start along the path, the end turned by 180° (0x72141f). The join is refused when
  the headings of the two frames differ by **less** than 1.152 rad, 66° (0x7218c5,
  `ja` on 1.152 > |Δ|). A path that carries straight on differs by 180°; two branches
  leaving the same point differ by little and are not joined to each other. So the
  direction of travel may turn by up to 114° at a join: a right-angle corner is one.

The join is written into `next`/`previous` of both as a `TPathLink = (nextpath, nextrev)`;
`nextrev` is set when the two meet start-to-start or end-to-end, so a vehicle carries on
against the next path's direction.

**Parallel paths: `TPathGroup.RefreshParallel` (0x71139c)**, object groups only. For each path
A: through A's first `next` link to the path B that follows, every path that B's other end
links to (B's `next` or `previous`, depending on `nextrev`) is added to A's `parallel` list,
and the same through A's first `previous` link. `parallel` thus lists the paths that leave
from the same point A leaves from or end where A ends: the other branches of a fork, the other
arms of a merge.

**Crossing paths: `TPathGroup.RefreshCrossing` (0x71178c)**, object groups only. Every path's
`crossings` is cleared, `crossing_min` = its length, `crossing_max` = 0. Then for every pair of
paths A, B of the group that are not linked to each other directly:
`TPathSegment.CalcCrossing(A, B, …)` (0x7129bc) builds each path's outline as a polygon (its
helper spline sampled every 10° of turn, 0x71371c, left and right edge at half its width) and
tests every edge of one against every edge of the other; it returns whether any two edges cut
each other and a stretch of each path (details below). The pair is *parallel* when all four heading differences between their starts
and ends are under 90° (0x711b7c, π/2). B is added to A's `crossings` and A to B's
(`TPathCrossing`, with that flag), and each path's `crossing_min`/`crossing_max` grows to take
in its stretch (0x711668). So `crossing_min..crossing_max` is one stretch per path, grown over all the paths of the same
object that cut it.

**What `CalcCrossing` really returns.** A is the path earlier in the group's list.

- *Outlines.* A's is drawn at 0.8 × its width (0x713728), B's at its full width. Both have
  `trunc(|curvature of A| × length / 10°) + 1` pieces a side: B's count uses A's curvature
  too (0x712f00). The corners run up the left edge and back down the right one, each with
  its distance along the path.
- *Edge cuts* (0x7132bd..0x713666). Every edge of A against every edge of B, in the
  horizontal plane. A cut gives a position on A and one on B (interpolated along the edges)
  and marks the first corner of both edges. The result is true when there is at least one.
- *The stretch bookkeeping* (0x712478) grows A's `min..max` with each position, but for B it
  writes `min(l, b)..max(l, b)` where `l` is a local of the caller (the position last
  computed there), not B's stretch so far: **B's stretch is not accumulated**, it is
  whatever the last call left.
- *Two more passes* (0x71258c, first A's edges in B, then B's in A) look for edges that cut
  nothing and lie on the inner side of every edge of the other outline *that cuts nothing
  either*. Where two paths cross cleanly the side edges all cut, so only the end caps are
  left on both sides, and each cap passes as "inside" when it lies between the other
  path's two ends. For each such edge both corners are added, with their own position and
  their projection on the other path (0x5ab384) — and in three of the four calls with the
  two swapped or mixed.

For two straight 20 m paths 3 m wide crossing at right angles in their middles this leaves
A with 0..20, its whole length, and B with 0..11.5. In practice a path that crosses another
has a stretch that starts at its own start, so **traffic waits at the start of the object's
path**, not 2 m before the place where the paths meet.

Spline paths never get these fields written: their `crossing_min` and `crossing_max` stay
0 (no write to +0x1d4/+0x1d8 in `Create` 0x711b88 or `RefreshPathSegments`).

Spline paths get no crossings and no parallels: right of way only exists inside objects.

### 1.5 Each frame: occupancy and light state

Each frame `TProgMan.CalcMovingObjects` (0x700600) first calls
`TTrafficPathManager.ClearAllBelegungenAndDens` (0x71d114, at 0x700c67), which empties every
group's `PathBelegung` (`TMap.ClearAllBelegungen` 0x782588 → per tile 0x791b00) and zeroes the
densities.

**`TTrafficPathManager.AddBelegung(PathInfo, incCounter)` (0x713c74)** is called for every
vehicle from the vehicle update (0x6ff2fa, 0x6ffa56). It checks the vehicle's values (positions
and box within ±limits, logging an error otherwise), appends a `TPathBelegung` to the group of the vehicle's current
path, counts it in the densities when `incCounter`, and fills the entry: the box's four corners
`(x_L|x_R, z_B|z_F)` turned by −`hdg` and moved by `pathPos`, as `xmin, xmax, zmin, zmax` in the
path's frame, plus `PathInfoPntr` and `IDCode`. `hdg` holds π for a body driving against
its path (the move writes it, 0x6130e8), so its box is turned round: it lies from
`pathPos.z − z_F` to `pathPos.z − z_B`. Then 0x710ef4 sets `PathInfo.on_crossing`: true
when the body's span along the path (`pathPos.z + z_B .. pathPos.z + z_F`; driving against
the path `pathPos.z − z_F .. pathPos.z − z_B`) overlaps the path's
`crossing_min..crossing_max` (front > min and back < max).

**`TMap.RefreshBlockings` (0x7a652c)**, called later in the same frame (0x700e4d), calls
`TPathGroup.RefreshBlockings` (0x710fbc) for every group of every tile. For a group with
`platztest` = 3, for each path with a light:

| Light state byte | `blockiert` |
|---|---|
| 0 | 1 |
| 1 | 3 |
| 2 | 4 |
| anything else | 0 |

and if `anforderung` was set (a vehicle came within `approachdist`, §1.6), it writes 1.0 to the
light's request variable and the frame number to its request frame, and clears the flag. A path
without a light is not touched here: its `blockiert` keeps its value (0 from creation, or a
signal's value ≥ 10 on rail paths, written elsewhere).

### 1.6 The look ahead and its reservations: `TTrafficPathManager.GetStreetConditions` (0x716a4c)

```
GetStreetConditions(PathInfo, PathSollwerte, maxDist, kolltype, setblinker,
                    var freedist, reservepaths, ped, _kurven_a_max, realCheck, watchreverse)
```

This is the AI's view of the road ahead: it walks the paths ahead of the vehicle up to
`maxDist` and returns the free distance (to the next reason to stop) and the target values
(`TPathSollwerte`: speed, lateral position, curve offset, braking). It is cut into blocks
labelled `TPM.GSC.A` … `TPM.GSC.AB` (the error messages at 0x71c3e8..0x71cde4). This part
covers what it does with reservations, crossings and lights; speeds, following and lane changes
are part 3.

**Callers.**

| Call | Who | maxDist | reservepaths | ped |
|---|---|---|---|---|
| 0x62a857 | pedestrians | 10 m | yes | yes |
| 0x7d9b08 | road vehicles | per vehicle (below) | yes | no |
| 0x7da373 | road vehicles | per vehicle | when the vehicle's value +0x870 < 100 | no |
| 0x7e5d58 | road vehicles | 500 m | no | no |

The road vehicle's `maxDist` (0x7d97c5) comes from a byte of its settings object (+0x710 →
+0x534): 0 → 500 m, 1 → 20 m, 2 → 1500 m, 3 → 5000 m; a flag at +0x3bd makes it 1000 m. That
byte is `TRoadVehicle.vehtype`, the `[type]` of the vehicle's file (read at 0x7cb8ef), which is
also the path `typ` the vehicle drives on (`TMovingMapObjInst.traffictype` +0x3f4, §2.4).

**Throttle** (0x7169c8). A vehicle with `veh_type` 2 (random traffic) is evaluated only on the frames where
`IDCode and 7 = frame and 7`, every eighth frame, staggered by ID; `realCheck` tells the caller
whether it ran.

**Release.** The first thing it does (0x716b2b → 0x7168d0) is take back every reservation the
vehicle holds: for each path in `PathInfo.reservePaths`,
`TPathSegment.DeleteReservation(PathInfo)` (0x7138ac, finds the entry by pointer and removes
it), then `reservePaths` is emptied. A vehicle's reservations therefore last exactly until its
next look ahead, which makes them all again from scratch. The vehicle code also deletes them
when a vehicle leaves the network (0x7d2496, 0x7d6f6d).

**Walking the paths.** For each path S ahead (the current one first; the flag "first path" at
ebp−0x1ad is set at 0x7170a0 and cleared at 0x71a8d9), `d` is the distance from the vehicle's
front to the start of S (negative on the current path), and `freedist` starts at `maxDist`.

**Lights** (0x717619, block I, and 0x717a85, block L). S is *closed* when `blockiert` is 2, or
when it is 1, 3 or 4 and either `d` > 0 (the front has not reached the path yet) or the
vehicle's `veh_type` is 0. A closed path sets the free distance to `d` (less 20 m for a rail
vehicle's route) and ends the walk, unless the vehicle is an emergency vehicle with its siren
(`einsatzfahrzeug`, or `getrieben_von_einsatz` ≥ 0): then it drives through and sets its own
`martinshorn` to 1.0. When S has an `approachdist` and `d` is below it, or S's `typ` is 2,
S's `anforderung` is set (the light is asked for, §1.5).

**Indicator** (block G, 0x71725f). Not for pedestrians. The copy starts with the indicator
of its lane change (`Spurwechsel` < 0 or `RelPosError` > 0 → 2, the other signs → 3, else 0;
the player's vehicle keeps its own, 0x716e4f..0x716eb5). While that is 0, the first path of
the walk whose `blinker` is positive and whose start is less than 100 m (0x71c530) from the
front (the current path included) gives its value. With `setblinker` the result is written
back (block AB).

**Crossings and reservations** (block N, 0x717d94..0x7186cd). For each path S ahead:

1. *Where the crossing stretch starts*, `entry`: `crossing_min − 2 m` (0x71c448), at least 0;
   when driving against S, `length − crossing_max + 2 m`, at most the length.
2. *Reach*: `reach = max(5 s × veloc, 50 m)` (0x71c684, 0x71c688). `near` = `d + entry < reach`.
   On the vehicle's current path `near` only stays true while the body has not yet passed the
   crossing stretch: `pathPos.z + z_B` ≤ `crossing_max`, or driving against the path
   `pathPos.z − z_F` ≥ `crossing_min` (0x717ef5..0x717f41; against the path that is the
   body's *front*, so it lets go as its front leaves the stretch). A spline path's stretch
   is 0..0, so a body's current spline path is only listed until its rear has passed the
   path's start.
3. `check` = `near` and S's group is an object's group (`platztest` = 3).
4. If `check`: for every path P of the group that crosses S (`S.GetCrossing(P)`, 0x7137a4; a
   pedestrian skips P of `typ` 1), and for every reservation R on P:
   - It counts only if the other vehicle is ahead of this one (its position in this
     vehicle's frame has z > 0) and this vehicle is not behind it (in the other's frame
     `z ≥ −|x|`) — unless S or P has `crossingproblem`, which makes every reservation count
     (0x7180e9).
   - A reservation of `typ` 2 marks S *taken* (and ends the scan of P).
   - For a vehicle with `veh_type` 0 the other's rank is noted: 2 if it is an emergency
     vehicle, 1 if it is being pushed on by one.
   After P's reservations, does this vehicle have the right of way over P (0x71823b)?

   | Case | Right of way |
   |---|---|
   | this vehicle is an emergency vehicle | yes |
   | it is pushed on by one (`getrieben_von_einsatz` ≥ 0) and no emergency vehicle reserved P | yes |
   | rank 0 and both have rules and `S.rules[0].priority` > `P.rules[0].priority` (every path gets its rule objects when the map is loaded, 0x77aad7, with priority 128 until a `[rule]` sets it, 0x5a5e0e; a `[kill_rule]` puts 128 back, 0x5a60ac) | yes |
   | right-hand traffic (`TMap.LHT` +0x35 false): S's `blinker` ≤ 1 and P's `blinker` = 2, unless P is `typ` 2 and S `typ` 0 | yes |
   | left-hand traffic: the same with P's `blinker` = 3 | yes |
   | anything else | **no** |

   If some reservation on P counted and the vehicle has no right of way, it may not go
   (`pass` = false) and `check` becomes false (the loop over the group's paths runs on). If it may go but S is *taken*, `pass` = false as well.
5. If `d + entry` is before the current free distance: when `pass` is false and the vehicle
   is not already standing in the crossing stretch of its current path (`on_crossing` on the
   first path), the free distance becomes `d + entry` — it stops 2 m before the crossing
   stretch — and the walk ends. Otherwise (it may go, or it is `on_crossing` on its
   current path and goes on whatever `pass` says), if `check` or `near`, S is added to
   `PathInfo.reservePaths`, and with `reservepaths` the vehicle reserves S
   (`TPathSegment.AddReservation(PathInfo, typ)`, 0x713830, appends `(PathInfo, typ)`):

   | Reservation `typ` | When |
   |---|---|
   | 2 | object path, and the vehicle is already in its crossing stretch (`on_crossing`, on its current path) |
   | 1 | object path within reach, the vehicle allowed to go |
   | 0 | a spline path within reach (counts for nobody: only object paths are checked) |

What this amounts to:

- **Right of way is decided by reservations, not by arrival time.** Whoever reserves a path
  first holds it; a vehicle that comes to a crossing path's reservation gives way unless one
  of the rows above gives it the right of way. Two vehicles that reach the reach distance in
  the same frame: the one evaluated first reserves, the second sees that and waits (the order
  of the vehicle list decides, *(inferred)*).
- **A vehicle reserves its way as far as 5 s or 50 m ahead**, every path in that stretch, and
  lets go of everything at its next look ahead; what it no longer needs is simply not reserved
  again. Its reservation of a path ends as its rear passes the end of the path's crossing
  stretch, because `near` turns false there.
- **Once in the crossing it holds it hard**: a `typ` 2 reservation stops even a vehicle that
  has the right of way.
- **Priorities.** `[rule]` priority only counts where both paths carry a rule, and only rule 0
  is compared. Without rules the only built-in rule is the indicator one: a vehicle going
  straight (or with indicator ≤ 1) goes before one whose crossing path is marked with the
  indicator value 2 (3 on left-hand maps), except that a road vehicle always gives way to a
  rail path. Which side values 2 and 3 stand for is *(inferred)*: the lane change code
  (0x716e73) gives 2 for one side and 3 for the other, and the symmetric use for right- and
  left-hand traffic suggests 2 is the turn across the oncoming traffic in right-hand traffic.
  There is no right-before-left and no first-come rule beyond the reservations.
- **Paths that are only *parallel* (forks, merges) do not conflict here**: only `crossings`
  are checked, and an overlap of two paths that end in the same lane is a crossing like any
  other: `GetCrossing` is called with `onlynotparallel` = false (0x71800d), so its `parallel`
  flag plays no part here.

### 1.7 Pedestrians on the same network

There is no separate network for people. A footpath is a `TPathSegment` like a road or a
track, told apart only by its `typ` (§1.1): the value a pedestrian skips in its crossing check
is 1 (0x718028), so *(inferred, matching the `.sco` convention)* 0 is road, 1 footpath,
2 rail. What follows from that:

- **Joining.** Ends are only joined between paths of the same `typ` (§1.4), so footpaths link
  only to footpaths and form their own graph inside the shared `PathSegments`.
- **Crossings.** `RefreshCrossing` and `CalcCrossing` do not look at `typ` (no read of +0x144
  in 0x71178c..0x711b78 or in 0x7129bc..0x713740): a footpath and a road path of the same
  object that overlap are recorded as crossing each other, with `crossing_min..max` on both,
  exactly like two road paths. A zebra crossing or a signalled crossing modelled in an object
  is therefore a crossing between a footpath and the road paths. A footpath on a spline (a
  pavement) crosses nothing.
- **Lights.** A footpath with `[use_traffic_light]` gets `ampelblocking` like any other path,
  and the same closed-path rule (§1.6) stops a pedestrian before a red light.
- **Densities.** For `typ` 0 the initial `AIDens` is kept per vehicle group, for `typ` 1 as a
  single value from the path's rule (0x7a1953..0x7a1c36); spawning is part 2.

**Pedestrians reserve like vehicles.** People call the same `GetStreetConditions` (0x62a857)
with `maxDist` 10 m, `reservepaths` = true and `ped` = true. So a pedestrian walking up to a
crossing reserves its footpath in the object's group (reach as in §1.6: max(5 s × v, 50 m),
which for walking speed is 50 m but is cut by the 10 m walk), and checks the reservations on
the paths its footpath crosses. With `ped` = true:

- crossing paths of `typ` 1 (other footpaths) are skipped: people never wait for people at a
  crossing (0x718022);
- the indicator is not set and the lateral checks of a vehicle are skipped (0x716c84,
  0x716e4d, 0x71725f, 0x71732b);
- in the checks of bodies ahead (part 3) a pedestrian only looks at bodies on its path going
  its own way (0x719abc) and drops some by a limit not yet read (0x71a14c, constant 0x71ca48).

**Who waits for whom** is the reservation rule of §1.6 in both directions, with no special
case for people:

- A car's look ahead sees a pedestrian's reservation on a footpath that crosses its road path
  and gives way to it if it counts (the pedestrian ahead of the car, the car not behind it)
  and the car has no right of way. Footpaths in objects usually carry no `[rule]` and no
  blinker, so the rule-priority row does not apply (it needs rules on both paths) and the
  indicator rows need the *footpath's* blinker to be 2/3: in practice a car gives way to a
  pedestrian who reserved first *(inferred from the table; no map data checked)*.
- A pedestrian likewise gives way to a car that has reserved the road path first.
- The rank part (emergency vehicles reserving) is only taken into account by `veh_type` 0;
  an emergency vehicle itself always has the right of way, so it does not wait for
  pedestrians at crossings.
- Once someone is in the crossing stretch its reservation is `typ` 2 and holds the other
  side whatever the right of way.

**For the pedestrian part.** Pedestrians are `THumanBeing` (VMT 0x62370c, size 0x338,
`TComplMapObj`); its RTTI names little but `LoadFromFile` (0x624b40) and the walk animation
fields. The walking code is in 0x624b40..0x62f7d4: the look ahead call 0x62a857, a
`traffictype` = 1 (footpaths) write at 0x625a94, and the log text "walking along street on tile Nr" at
0x62f7d4. Types near the class: `THumanAIMode`, `THumanAIModeEx`, `THumanAISubMode`,
`THumanKollision`, `THumanKollisionFreeSide` (strings at 0x62336e..0x62366a). The traffic
manager's spawning entry points for people are not identified yet.

### 1.8 `[blockpath]`: built, never used

The `[blockpath]` entries become `TPathGroup.pathblockings` (§1.3), and
`TPathGroup.RefreshBlockings` (0x710fbc) would use them: for every entry of
`reservierungen` and every blocking whose `blockingpath` is not the reserving vehicle's path,
whose `blockingpath` has no red light, and whose `param` bits do not exempt the vehicle's
blinker (bit 1: blinker 2, bit 2: blinker 3, bit 4: blinker 1), it would set `active` and the
blocked path's `blockiert` = 1. But `reservierungen` (`TPathGroup` +0x14) is only ever given
length 0, in `TPathGroup.Create` (0x710f93, the only use of its type info 0x70ee70), so the
loop never runs: a `[blockpath]` has no effect in Omsi.exe. `blockiert` of a path without a
light stays 0.

### 1.9 Open questions for later parts

- ~~The meaning of `veh_type` 0/1/2 and of the `maxDist` selector byte~~: answered in §2.4
  (the writes at 0x625a94 and 0x67c6e8/0x67c706 are to `traffictype` +0x3f4, not `veh_type`).
- How the walk picks the paths ahead at a fork (`nextpath*`, `SetNewPath` 0x71dd78,
  `SwitchPath` 0x71ef1c) and how lane changes use `nextL`/`nextR`: part 3.
- How other vehicles' bodies (`PathBelegung`) and their reservations of non-crossing paths
  feed the free distance (blocks N..AB of `GetStreetConditions`): part 3.

### 1.10 Where ClassicOMSI differs

ClassicOMSI's network is `crates/omsi-sim/src/traffic` (`Network`, `Lane`), the right of way
`crates/omsi-sim/src/ai_traffic/junctions.rs` and `deadlock.rs`.

| Topic | Omsi.exe | ClassicOMSI |
|---|---|---|
| Joining path ends | 0.2 m, not pointing the same way within 66°, same `typ`, neighbouring tiles (0x7211e0) | the same test (`Network::meets`), plus any end within 1.5 m (`net.link(1.5)`) at < 40° and < 3 m height difference (`can_link`), plus filtering of direct links (`link_targets`) |
| Neighbouring lanes | consecutive spline paths of the same type and direction, at any distance | spline paths 1.5–6 m apart, sorted by offset (`Network::link`) |
| Conflicts | `CalcCrossing`: edges of the paths' width outlines that cut each other, as a stretch per path that mostly begins at the path's start; one `crossing_min..max` per path | polyline crossing points or near passes, merges by shared ends, a meeting place with extents per pair (`conflicts_from`) |
| Who goes first | reservation first; yield to any counted reservation unless emergency, `[rule]` priority 0 higher, or the indicator rule | `must_yield` by priority, ring and turn across the oncoming lane, then arrival times and "can it still stop" (`goes_first`, `too_close_to_pull_out`), `FIRST_COME_MARGIN` |
| Reservation reach | max(5 s × v, 50 m) | the same (`claim_reach`, `CLAIM_METRES`, `CLAIM_SECONDS`) |
| Reservation life | remade at every look ahead; ends when the rear passes `crossing_max` | claims kept while the driver has decided to go, tail claims until the tail leaves (`ClaimBook`) |
| Counting another's reservation | only if the other is ahead and this vehicle is not behind it (any with `crossingproblem`) | by arrival time at the meeting place |
| Being in the crossing | `typ` 2 reservation, holds even against the right of way | "anyone already in the junction on a crossing path" is given way to |
| Roundabouts | no rule of their own | ring before entry where priorities are equal (`must_yield`) |
| Deadlocks | nothing: two vehicles that see each other's reservations wait | `deadlock.rs` lets the longest waiter go after `YIELD_CYCLE_WAIT` |
| Red light | stop at the light path's start unless the front is past it (`veh_type` ≠ 0); emergency vehicles drive through with the siren on | handled in `lights.rs` (part 4) |
| `[blockpath]` | no effect | no effect (`Lane::blocks`, kept but unused) — matches |
| Pedestrians and cars | footpaths are paths of `typ` 1 in the same network; a footpath crossing a road path in an object is a crossing; both sides reserve and the §1.6 rule decides, people never wait for people | footpaths are `LaneKind::Sidewalk` lanes, kept out of the lane conflicts and listed apart (`Network::walks`); a car stops 2.5 m before a footpath crossing when somebody is within 3 m of it and the crossing is within 30 m (`people_crossing`), whoever came first. How ClassicOMSI's people wait for cars was not compared here |
| `[crossingproblem]` | every reservation on the pair counts, wherever the other vehicle is | the meeting place becomes the whole of both lanes — similar in effect *(not compared in detail)* |

The rewrite should take over the reservation model of §1.6 as it is: reservations on object
paths remade at every look ahead, `typ` 0/1/2, the counting rule by relative position, the
right-of-way table, and stopping 2 m before `crossing_min`.

## 2. Spawning and despawning

This part covers random traffic (`veh_type` 2): cars, lorries and the like that drive without
a timetable. Timetable buses are part 5; they share `MakeVehicle` and the kill list but are
spawned elsewhere (`PlaceRandomBus` 0x708f8c, `AddMissingScheduledAIVehicles` 0x6fdbcc).

### 2.1 The settings

**Options** (`options.cfg`, read at 0x830ab9..0x830d31):

| Keyword | Global | Use |
|---|---|---|
| `[AIMaxCountRandom]` | 9 integers at [0x858a84] | [0]: the most random vehicles at once (§2.3); [1]: the number of pedestrians (§2.7); the rest not traced |
| `[AIUnschedFactor]` | integer at [0x859e3c] | per cent: scales every traffic density (§2.2) |
| `[AIMaxCountParked]` | integer at [0x859354] | per cent: the chance a parked-car spot gets a car (§2.7) |
| `[AIPassFactor]` | [0x859c1c] | the number of people wanted at a stop (§6.5) |
| `[AIMaxCountScheduled]`, `[AIPriorityScheduled]` | [0x859030], [0x859004] | timetable buses, part 5 |
| `[useLowAIList]` | byte at [0x858c94] | load `ailists_#low.cfg` instead of `ailists.cfg` |

The in-game check for a slow PC (`FPSCheckOptions`, 0x6e90cc) treats ≤ 50 random vehicles,
≤ 100 pedestrians, ≤ 25 % parked cars and ≤ 10 % traffic as already low.

**Vehicle groups** (`TMap.UnschedVehGroups` +0x100, `array of TUnschedVehGroup`, size 0x20),
from the map's global file (`TMap.loadGlobalFile` 0x7860b0, `[group]` at 0x78631e):

| Offset | Field | Meaning |
|---|---|---|
| +0x00 | `ailist` | name of the vehicle list (a `[aigroup]`/`[aigroup_2]` of `ailists.cfg`) |
| +0x04 | `ailist_index` | its index in `TMap.AIList.groups` |
| +0x08 | `defaultdensity` | a group (1-based) whose density this one copies when it has no curve of its own |
| +0x0c | `densityfactor` | the second value of the group's `[group]` entry in `unsched_trafficdens.txt` (0x7869e2); 1.0 without one; the map editor's path rules set densities by group with "Set Traffic Density for unsched. vehicle group" (none / extreme low … normal / high, strings 0x8de2e9..0x8de447; the values were not read) |
| +0x10 | `act_trafficdensity` | the density factor now (below) |
| +0x14 / +0x18 / +0x1c | `func_trafficdensity_weekday/saturday/sunday` | curves of the factor over the time of day, from `[set_day_of_week]` (0x7869f7) and `[trafficdensity]` (0x786aef) entries |

The index of a group in this array is the vehicle group index `uvg` of `TPathInfo` and of
`TPathSegment.AIDens`.

**The factor of the time of day: `TProgMan.SetTime` (0x707b94)**, called whenever the clock
is set or moves on. With `t` the time of day:

- `TMap.act_trafficdensity_road` (+0x110) = `func_trafficdensity_road(t)` × `AIUnschedFactor` / 100,
  `act_trafficdensity_passenger` (+0x10c) = `func_trafficdensity_passenger(t)`
  (`[trafficdensity_road]` / `[trafficdensity_passenger]` of the global file).
- For each group (0x7084c7..0x70877b), the first that applies:

  | Case | `act_trafficdensity` |
  |---|---|
  | it has a Sunday curve, and it is a holiday or Sunday | Sunday curve(t) × factor / 100 |
  | it has a Saturday curve, and it is Saturday | Saturday curve(t) × factor / 100 |
  | it has a weekday curve, and it is Monday..Friday | weekday curve(t) × factor / 100 |
  | 1 ≤ `defaultdensity` ≤ its own index | that group's `act_trafficdensity` |
  | otherwise | `act_trafficdensity_road` |

**The density of a path.** `TPathSegment.AIDens[uvg]` is set when the tile's paths are built
(§1.3, 0x7a19f5..0x7a1bfe): 0.02 × length for a road path (0.01 × length for a footpath),
times `TPathRule.GetDensity(uvg)` (0x5a5c1c) of the path's first rule object; every path of
a map tile gets one, with or without a `[rule]` in the file (0x77aad7). It is the number of
vehicles of the group the path should carry at density 1: one per 50 m.

`GetDensity(g)`: a group the rule sets a `trafficdensity` for has that value. Otherwise, with
`d` the group's `defaultdensity`: 0 when `d` is 0; 1 when `d` names the group itself or a
later one (`g ≤ d − 1`); else the answer of group `d − 1` by the same steps. A group index
past the list has 1. So a group with `defaultdensity` 0 (the trucks of the stock
`unsched_vehgroups.txt`) drives only on paths whose rule names it, and a group that points
at an earlier one follows that group's rule on every path.

The density used for spawning (nested in `AddMissingUnscheduledAIVehicles`,
0x6fd240) is

    dens = AIDens[g] × act_trafficdensity[g] × densityfactor[g]

the expected number of vehicles of group `g` on the path right now.

**Path lines** (`TPathLine`, `TTrafficPathManager.PathLines` +0x10; `paths`, `length` +0x04,
`AIDens` +0x08, `AIDensAct` +0x0c, `AIDensRel` +0x10, `AIDensRelMax` +0x14, `LastEmitTime`
+0x18). `PathSegmentPostCalc` sets every path's `pathline` to −1 (0x721e86) and then, for each
path still without a line, makes a new line and lets it grow from that path (0x721f7a..0x7223ac,
the recursive 0x720b50). A path joins the line unless it has one already, adds its length, and
the line goes on through both of its ends:

- through the end traffic leaves it by (`next` for `reverse` 0, `previous` for `reverse` 1) only
  when that end has exactly one link, and then into that path whatever else joins there;
- through the other end into every linked path that has no other link at that joint
  (`previous` of the other path for an end-to-start link, `next` for an end-to-end one);
- a two-way path (`reverse` 2) needs a single link at an end and the other path's single link
  at the joint.

So a line is a stretch of road without forks: it ends where the traffic can choose, and lanes
that merge belong to the line they merge into. The line's `AIDens[g]` is the sum of its paths'
(0x7222b2..0x722361).

**The counts.** Every frame `ClearAllBelegungenAndDens` zeroes `AIDensAct` of all paths and
lines (0x71d048, 0x782610). `AddBelegung` (§1.5; `incCounter` is true at both callers) then
counts each body, under its `uvg`: +1 on the line of its path, +1 on the line of the path it
chose at the first fork ahead (`nextpathSeg[0]`, `TPathInfo` +0x6c) when that is another line
(0x713f62..0x713fbc), and +1 on its path. `CalculateAllDensities` (0x723d10, later in the same
frame) sets for every path `AIDensRel[g]` = `AIDensAct[g]` / (`AIDens[g]` ×
`act_trafficdensity_road` for a road path, `_passenger` for any other), 10000 where `AIDens`
is 0, and calls `CalculatePathLineDensity` (0x7239cc) for every line: the same quotient with
the line's values (the factor by the `typ` of the line's first path: road, passenger for a
footpath, 1 otherwise), and `AIDensRelMax[g]` = the largest `AIDensRel[g]` among its paths
that carry more than one vehicle. Spawning by `AddMissingUnscheduledAIVehicles` reads none of
this; `SetNewPath` (§2.6), the forks (§3.7) and the lane changes (§3.8) do.

### 2.2 Where traffic may appear: near tiles and path starts

**Near tiles.** `TMapKachel.SetPosMat` (0x7a07f0) sets `isnearkachel` (+0xb9) for the tile the
player is on and its eight neighbours: tile offset |dx| ≤ 1 and |dz| ≤ 1 from the centre tile
(0x7a08ac..0x7a08d6). The centre tile is moved by `TProgMan.CheckKachelSprung` (0x7077ac, every
frame from 0x82a871): while the active camera ([0x859c20]) is `TProgMan.MapCam` (+0x14), or
there is no vehicle of the player, it follows `mapcamTargetPos` (+0x18; 0x7077f6..0x707811);
else the player's vehicle (its tile +0x74, 0x707875..0x7078b7). Flying the free camera away
from the bus takes the traffic with it. `TMap.CheckNewNearKacheln` (0x7a63bc) then sets `new_isnearkachel`
(+0xba) = near now and not near before (`prev_isnearkachel` +0xb8), and when any tile is new
calls `CalcAISum` (0x720f74, the summed `AIDens` per group of the new tiles' road paths
without crossings, kept in `TTrafficPathManager.AISum` +0x18) and sets
`TMap.newNearKachelnExist`. Random traffic lives on these 3 × 3 tiles only: it is spawned
there and taken off when it leaves them (§2.5).

`CheckNewNearKacheln` runs every frame (0x700ef4, in `CalcMovingObjects`) and calls `CalcAISum`
when some tile had the flag before the call or has it after (0x7a63e2..0x7a64f3). A tile is
therefore new for exactly one frame; in the frame after, `CalcAISum` runs once more over no
tiles and leaves **`AISum` at 0, which it stays until the next tile becomes near**, while
`newNearKachelnExist` is set for both frames.

**Path starts: `TTrafficPathManager.GeneratePathStarts` (0x722d50)**, called from
`TProgMan.MoveCenterkachel` (0x70751c), when the centre tile changes. It is the only
caller, and it calls a method of the map first (0x782e5c at 0x707510, not traced; taken as
bringing the tiles round the new centre in), so the list is made over the near tiles as
they then are. A program that loads its tiles later has to make the list again when one
arrives, or the starts stay those of a half-loaded neighbourhood. For each path type
0..2 it lists in `PathStarts[typ]` (+0x04, `array of TPathID`) every path of a near tile where traffic can
enter the near area:

1. On maps of version ≤ 10 only, a path whose first `[rule]` has density 0 is skipped.
2. `hasNext` = some `next` link leads to a path on a near tile; `hasPrev` the same for
   `previous`.
3. Both → not a start. Otherwise a start when the path is two-way (`reverse` 2), or forward
   (`reverse` 0) with no `hasPrev`, or reverse (`reverse` 1) with no `hasNext`.

So the starts are the upstream ends of the network inside the 3 × 3 tiles: where a road comes
in from a tile that is not near (the edge of the near area), the map's own edges, and the
first path after any dead end in the driving direction.

### 2.3 Spawning: `TProgMan.AddMissingUnscheduledAIVehicles` (0x6fd2dc)

Called once a frame from `TProgMan.Translate` (0x6f50b8), on maps of version ≥ 11 and unless
two global flags are set: [0x859530] is edit mode (0x862f30, set with the log line "OMSI is
working in edit mode", 0x838941) and [0x8599f8] is the pause (0x861695, written at 0x6ff136 as
the pause flag 0x861718 or the flag 0x861694 that skips the whole frame, 0x6f35e5). It has
two phases. Both stop as soon as the cap is reached: `0x6fd2c4` returns true when the count of
the random-vehicle list ([0x859d88] +0x2c) is ≥ `AIMaxCountRandom[0]`; it is checked after
every vehicle and every loop.

**Phase 1: filling tiles that just became near** (0x6fd382..0x6fd69a). For every tile with
`new_isnearkachel`, every road path (`typ` 0) of it, and every vehicle group `g`:

1. `dens` as in §2.1 (0x6fd240).
2. The group's next emission time on that path is set (0x6fd120, below).
3. If the path has **no crossings** (`crossings` empty, so not inside a junction object):
   `n = Trunc(R₂ + (R₁ + 0.5) × dens)` with R₁, R₂ uniform in [0, 1) (0x6fd5af..0x6fd5e1),
   whose mean is `dens`; then `n` vehicles are placed (0x6fc96c with `random` = true): each at a
   **uniformly random point along the path** (`pathPos.z = R × length`), with no check for
   other vehicles there.

So when the player moves on by a tile, the three tiles that come into the near area are
filled at once with about their share of traffic, spread at random along their paths, junction
paths left empty. Nothing looks at whether the player can see those points: the new tiles are
the ones at 1–2 tile lengths from the player's tile, mostly beyond view *(inferred)*.

**Phase 2: emission at path starts** (0x6fd6a0..0x6fd922), skipped while a flag of the
timetable thread object is set (`ThreadCheckMissingScheduledAIVehicles` +0x41; *(inferred)*
busy). For every path in `PathStarts[0]` (road) and every group `g` whose
`NextEmitTime[g]` (`TPathSegment` +0x1ec, `array of Cardinal`) is non-zero and has passed:

1. One vehicle is placed at the start of the path (0x6fc96c with `random` = false):
   `pathPos.z = 0`, or the path's length for a reverse path (`reverse` 1), lateral offset
   `startOffsetX`.
2. `dens` is computed and the next emission time is set (0x6fd240, 0x6fd120), **whether or not
   the vehicle could be placed**.

**The emission interval** (0x6fd120). With the clock `T` in milliseconds ([0x859ec8], the
simulation clock: it advances by the frame time and stands still in pause, 0x6f3c37):

- `dens` = 0 → `NextEmitTime[g]` = 4 000 000 000 (never).
- otherwise, with `x = max(dens / length, 1e-7)` (vehicles per metre),
  `NextEmitTime[g] = T + Round(R × 2 × 1000 / (14 × x))`, R uniform in [0, 1).

That is a mean gap of 1/(14 x) seconds: the flow of a lane carrying `x` vehicles per metre at
14 m/s (50 km/h). At density 1 (one vehicle per 50 m) a start emits on average every 3.6 s per
group, the gap drawn uniformly between 0 and 7.1 s. A start only emits after the first
phase 1 on its tile has set its time (`NextEmitTime` is 0 until then).

**Clearance at a path start** (0x6fcaa5..0x6fcc98, phase 2 only). The start point's world
position is taken (`GetGlobalPosition` 0x714ee8), and the vehicle is not placed when

- any vehicle of the main list [0x858d28] (the player's bus and the timetable buses) that is
  `visible_logical` and on a tile within 2 of the start's tile (0x7f3c70) is nearer than
  10 m + its `PathInfo.radius` (0x6fc850: 8 + radius + 2), or
- any random vehicle on **the same path** that is `visible_logical` has
  |its `pathPos.z` − the start's| < 8 m + its radius (0x6fc90c).

`radius` is `TPathInfo` +0x40, the vehicle's bounding radius *(inferred from the name and its
use)*. A blocked start simply waits for its next emission time.

**Making the vehicle** (0x6fc96c, after the checks). Under `CS_MakeVehicle` it calls
`TProgMan.MakeVehicle` (0x70a250) with an empty file name, `AIRoadVehicle` = true,
`Scheduled` = false, random colour scheme and registration, `grouphof` = the group's
`ailist_index`, `setdriver` = true and `initcall` = true (pushes at 0x6fccdb..0x6fcd20).
`MakeVehicle` picks the vehicle (§2.4) and may make several (an articulated or coupled set).
Each made vehicle gets the spawn's `path`, `pathPos` (x, y, z) and `uvg` written into its
`PathInfo` (0x6fcdd9..0x6fce43); they are added to the random-vehicle list (0x74a240) and the
sound sets are refreshed (`RefreshSoundpacksAISwitch` 0x6fc810). If `MakeVehicle` made nothing
the log gets "Could not add unscheduled AI vehicle!".

**The direction is not given to the vehicle.** The local `PathInfo.reverse` (set for a
`reverse` 1 path, 0x6fca67) is used for the start's position only; path, `pathPos` and `uvg`
are all that is copied, and nothing else writes the vehicle's `reverse` before it first moves
(its only writers are `SetNewPath` 0x71ecce/0x71ed3f, `SwitchPath` 0x7204ab, the train's
turn-round 0x613b75, the copy to the coupled parts 0x7dd1a3/0x7dd22e and the search of a path
for a body in the world 0x714ecd). The new vehicle so has `reverse` = false. On a `reverse` 0
path that is right. **On a `reverse` 1 path the vehicle is on a one-way path against its
direction: its first move takes its path away (0x612f30..0x612f78, §2.5) and at once asks
`SetNewPath` for another (§2.6)**, which puts it at a path start, or in that one frame on a
path of the tiles that have just become near, with the direction of that path, if the path's
line has room; otherwise the vehicle stays without a path and `KillNotNeededCars` removes it.
Traffic on lanes driven against their path comes onto them this way and through the joints
of the network, never straight from a spawn.

### 2.4 Which vehicle: the AI lists and `MakeVehicle`

**`ailists.cfg`** (or `ailists_#low.cfg`; loader around 0x780c25..0x7814c7) fills
`TMap.AIList` (+0x1a4, `TAIList`: `allVeh` the vehicle files, `groups: array of TAIGroup`).
A `TAIGroup` (size 0x14) has an `ident`, `typentries: array of TAIGroupTyp`, a `hof` and
`fixedlist`; a `TAIGroupTyp` (size 0xc) is `(Veh: index into allVeh, nonused_count,
numbers: array of TAIGroupTypNumber)`. In `[aigroup_2]` (0x780f80) every entry is a vehicle
file and a count; `nonused_count` = that count (1 if none, 0x7811f9/0x781253) and the group's
`nonused_count` (+0x10) is their sum (0x7813c1).

**`MakeVehicle` with no file name** (0x70a43a..0x70a56e): `AILists_Refresh(group)`
(0x782658), then a type index from 0x73d538 (`TTimeTableMan`), then the file
`allVeh[typentries[i].Veh]`.

- `AILists_Refresh` sets `fixedlist` when some type has registration `numbers`. For such a
  group it marks each number used if the timetable reserves it (0x73c71c) or a vehicle of
  either list carries it, and counts the unused ones per type and per group.
- 0x73d538 ends in `AILists_RandomVeh` (0x782ba4) when no fixed vehicle is asked for
  *(the scheduled branches before it were not read)*: `r = Random(group.nonused_count)`, and
  the type whose `nonused_count` range holds `r`. So **a vehicle type is drawn with a
  probability proportional to its count in the list**. For a fixed list it also draws one of
  the type's unused numbers at random.

`MakeVehicle` writes `PathInfo.veh_type` (0x70aafe..0x70ab3d): 2 when `AIRoadVehicle`,
else 1 when `Scheduled`, else 0. These are the values of §1: **0 the player's vehicle, 1 a
timetable bus, 2 random traffic**. A timetable bus taken out of service becomes 2 (0x7dacc8,
0x7da261; §5.9) and from then on is random traffic.
`TMovingMapObjInst.traffictype` (+0x3f4) is something else: the path `typ` the vehicle uses,
copied from its file's `[type]` (`TRoadVehicle.vehtype` +0x534, 0x7cf2d6); pedestrians set it
to 1 (0x625a94).

**The route** is not decided at spawn. The vehicle only gets a path and a position; its way
at forks is chosen as it goes, by `SwitchPath` (0x71ef1c), which the look ahead calls on a copy
of the `PathInfo` (0x71a694, `real` = false) and which stores the choice per fork ahead in
`PathInfo.nextpath[0..4]` (+0x58, indexed by the fork counter `weichencounter`); among the
`next` links it takes the emptiest path line, drawing at random (`Random(count)`, 0x71f7d3) only when none qualifies, with
`CheckIfAIVehTypeFits` (0x71d7f0) filtering by the paths' rules (§3.7).

### 2.5 Taking off: `TProgMan.KillNotNeededCars` (0x6fe85c)

Called once a frame from the main loop (0x82adfc, step 11), on maps of version ≥ 11. For
every vehicle of the random-vehicle list whose `markedForKilling` (+0x25c) is clear and whose
`PathInfo.path.kachel` is −1 it calls `TProgMan.KillVeh(veh, anfang = true, ai = true)`
(0x703c8c, which also kills the vehicles coupled to it), then packs the list (0x74a630).
**A random vehicle is removed exactly when its path is −1 at that moment**, in plain view or not;
there is no distance or visibility test here, and the other callers of `KillVeh` (0x6fe6e9
timetable buses, 0x703e6a the player's bus, 0x70d157 timetable) do not touch random traffic.
The path becomes −1 in these cases:

| Case | Where | Condition |
|---|---|---|
| End of the network | `SwitchPath` 0x7202f9..0x7203c1, from `CheckPath` | the vehicle passes the end of a path with no `next` (or before the start of one with no `previous`, driving against it). Only a two-way footpath turns a pedestrian round instead (0x72035c) |
| Off the near tiles | `CheckPath` 0x720865..0x72089b | its path lies on a tile that is not near (`isnearkachel` false), unless `veh_type` is 1 (timetable) or it is a rail vehicle (`railroad`) |
| Tile unloaded | 0x791ae0 (vehicles), 0x791e40 (pedestrians) | its path is on a tile being unloaded |
| Standing too long | `TRoadVehicleInst.CalculatePAI` 0x7dbaa0..0x7dbb2c | `veh_type` 2 and `PAI_Stop` (+0x85c, *(inferred)* the AI holds the vehicle still, for whatever reason) set: `PAI_waittime` (+0x870) grows by the frame time; above **200 s** the path is set to −1. It is reset to 0 on every frame without `PAI_Stop` |
| Against a one-way path | `TMovingMapObjInst.CalculatePath` 0x612f30..0x612f78 | `reverse` of the path is 0 and the vehicle drives against it, or 1 and it drives with it. Road vehicles go through it: `TRoadVehicleInst.CalculatePath` calls `TVehicleInst.CalculatePath` (0x7df6bc), which calls this method (0x61606d) |
| After an accident | 0x7eaa98 | when the player has an accident settled (0x6e3ada..0x6e3aed, the code of the "police" messages), every vehicle of both lists with `PAI` set (+0x624) that the crash took off its path (`pathfixed` +0x2de clear) is put back on path driving with path −1 and `PAI_crashsum` 0 |

What takes a vehicle off its path in a crash is the contact handler of the physics
(0x7ae280..0x7ae338): for a road vehicle whose type does not forbid it (`+0x154` of the type
clear), every contact sets `bew_crash` (+0x79d), stores the time (+0x2d8), raises
`PAI_crashsum` (+0x87c) to the contact's impulse when that is larger (vehicles with `PAI`
only), and clears `pathfixed` on the vehicle and every vehicle coupled behind it (0x613c4c,
the chain of +0x4dc). Nothing but `ResetCrash` sets `pathfixed` again: the vehicle lies where
the crash left it until the player has the accident settled (`Clearcrash` 0x6e3878, which
sums `PAI_crashsum` over both lists, 0x74a4ec). In ClassicOMSI the hit car slides as a loose
body (`ai_motion/loose.rs`), holds no lane, and is a body off the lanes for the others.

The write at 0x7d61c2 is for the trailing part of a bus whose leading part has no path (the
leading vehicle runs over its train there, §8.6). 0x6fdd5b is in `AddMissingScheduledAIVehicles`
(part 5).

**A vehicle without a path is first offered a new one.** `TVehicleInst.CalculatePath` calls
the base method with its flag set (0x616069), so the base method, before it moves a leading
vehicle, calls `SetNewPath` (§2.6) when the path is −1 on entry (0x612eec) or has just been
taken by the one-way test (0x612f8b), on maps of every version. What that means per case:

- **Standing too long** and **against a one-way path**: the path is lost before the move of
  the same tick (`CalculatePAI` runs first), so `SetNewPath` is tried at once. If it finds a
  place the vehicle is not removed but stands at a path start with speed 0. Its
  `PAI_waittime` is not reset by this: while `PAI_Stop` stays set (it is worked out from the
  free distance of the last look ahead, which random traffic renews every eighth frame, §1.6)
  the path is lost again the next frame, and `SetNewPath` then mostly refuses the same line
  (its emission gap, §2.6).
- **End of the network** and **off the near tiles**: `CheckPath` runs after those calls, the
  path is still −1 at the next `KillNotNeededCars`, and the vehicle is removed.
- **Tile unloaded** and **after an accident**: removed if `KillNotNeededCars` comes before
  the vehicle's next move *(the order of the two in a frame was not read)*.

**`CheckPath` (0x7207c8)** is the vehicle's check after it moves (called from 0x6131cd,
0x7dd2f7, 0x7de2c1): with `z = pathPos.z`,

- `z < 0`: `SwitchPath(next = false)`, unless it drives along the path and `check_direction`;
- `z > length`: `SwitchPath(next = true)`, unless it drives against it and `check_direction`;
- otherwise the near-tile test above.

`SwitchPath` with no successor writes −1 at once (0x72038f, 0x7203c1). **So a car at a dead
end is taken off in the frame its reference point passes the end of the last path**, and
gone at the next `KillNotNeededCars` (the same or the next frame; *(inferred)* from the order
in the main loop). The reference point is the one `pathPos` is measured for:
`GetPosRelPath` (0x7148f4) moves the vehicle's position by `Drehachse` along its own axis
(0x71494f..0x714986) before projecting it on the path, so it is the vehicle's pivot
(`TPathInfo.drehpunkt` +0x44), for a road vehicle its first axle (§3.10). Its front is then
`z_F` past the end: it does not drive on beyond that.

Whether the look ahead slows a car down for the end of the network is part 3. What was seen:
when `SwitchPath` on the look ahead's copy finds nothing (0x71a6aa), the following speed
target stays at its 50 km/h default (0x71a8e0..0x71a8f1; §3.2), so the end itself does not seem to
impose a stop *(inferred)*.

**Stuck vehicles** also stop reserving before they are removed: the look ahead at 0x7da373
reserves only while `PAI_waittime` < 100 s (§1.6). A random car that has stood 100 s lets
others through the junction; at 200 s it loses its path (and is removed unless `SetNewPath`
places it, above).

**No other limit** was found: no distance from the player (beyond the 3 × 3 tiles), no time
alive, no visibility test.

### 2.6 A new path for a vehicle without one: `SetNewPath`, and maps before version 11

**`SetNewPath` for random road traffic** (0x71dd78; `veh_type` 2: 0x71de59..0x71e1d7,
0x71e58f..0x71e6dd, 0x71ec69..0x71eebf), called by the base `CalculatePath` for a leading
vehicle without a path (§2.5), with `typ` = the vehicle's `traffictype`. Pedestrians use the
same code (§6.3).

1. The parameter `onlyStartPnts` is overwritten with `AISum[uvg] = 0` (0x71dd9f): false only
   in the frame tiles have become near (§2.2). If the vehicle still has a path, the line of
   that path counts one vehicle less (0x71de4e). `Spurwechsel` is cleared.
2. **Which path.** With `onlyStartPnts`: one of `PathStarts[typ]`, uniformly
   (`Random(count)`, 0x71df00); none if there are no starts. Otherwise: `r = Random ×
   AISum[uvg]` and 0x7208b0, which walks the paths of the tiles that have just become near, of
   that `typ` and without crossings (on maps of version ≤ 10 also not those whose first rule
   has density 0), adding up `AIDens[uvg]`, and returns the last path walked before the sum
   passed `r` (the last of all when it never does).
3. **Refusals** (the vehicle stays without a path):
   - for `typ` 0, `CheckIfAIVehTypeFits` fails for the path (0x71e076);
   - the path's line already carries its share: line `AIDensAct[uvg]` ≥ `share`, with
     `share` = `act_trafficdensity_road` (`_passenger` for other types) × min(line
     `AIDens[uvg]`, path `AIDens[uvg]`) (0x71dfb6..0x71e0da);
   - with `onlyStartPnts`: the clock is before the line's `LastEmitTime` +
     `Round(1000 × line length / (14 × share))` ms (0x71e0e0..0x71e171), the emission gap of
     §2.3 for the whole line.
   Otherwise `LastEmitTime` becomes the clock.
4. **Where on it.** Lateral `startOffsetX`, speed 0. Direction: the path's own; on a two-way
   path away from an end without links, at random when both ends or neither have links
   (0x71e66e..0x71e6d9). Along the path: at a path start **1 m in** (half the path when it is
   shorter than 2 m) from the end it enters by; on a path of a new near tile at that end
   itself (0x71ec69..0x71ed3f; a random point is drawn at 0x71e631 but overwritten).
5. If a `visible_logical` vehicle of the main or the random list is nearer than its `radius`
   + 2 × this vehicle's `radius`, the path is taken away again (callback 0x71dc9c).
6. The line's `AIDensAct[uvg]` counts one more, also when step 5 took the path away
   (0x71eea2).

No check looks along the path for other vehicles beyond step 5, and none asks where the
player is.

**Maps before version 11.** For `TMap.version` < 11 (`[version]` of the global file) neither
`AddMissingUnscheduledAIVehicles` nor `KillNotNeededCars` runs. `TProgMan.SetAIVehicles`
(0x709350) instead makes all `AIMaxCountRandom[0]` vehicles at map load
(0x70953e..0x7095b7), without a path, from the AI list's `randomgroup` (`TAIList` +0x04, read
at 0x709524). They come onto the road through `SetNewPath` alone, and a vehicle whose path
becomes −1 (end of the network, off the near tiles, 200 s standing) is never killed: it waits
without a path until `SetNewPath` places it again.

### 2.7 Pedestrians and parked cars

**Pedestrians** are not spawned by this code. `SetAIVehicles` makes `AIMaxCountRandom[1]`
people at map load (`THumanBeing`, 0x7093cb..0x7094d3, models drawn from `TMap.humans`), and
they are placed and re-placed on footpaths by `SetNewPath` (0x62a815); the tile unload drops
them from their path (0x791e6b) *(their own cycle is for the pedestrian part)*.

**Parked cars** are scenery. While a tile is loaded, each object of special type 7 gets a car
with probability `AIMaxCountParked` % (`Random(100) < [0x859354]`, 0x79ca0a..0x79ca29). They are
not in the random-vehicle list and take no part in spawning, density or the cap.

### 2.8 Where ClassicOMSI differs

A map with an `extended_trafficdens.txt`, which Omsi.exe does not know, can give a group a curve
for each day of the week and for the holidays; it goes before the factor and the curves of §2.1.

ClassicOMSI's population is `crates/omsi-app/src/traffic/population.rs` (`populate_seen`,
`populate_kind`), with `crates/omsi-sim/src/ai_traffic/admission.rs`, `density.rs`,
`dormant.rs` and `tick/give_up.rs`.

| Topic | Omsi.exe | ClassicOMSI |
|---|---|---|
| Area with traffic | the 3 × 3 tiles around the player's tile | a radius around the player (`spawn_radius` 400 m), and off-range "dormant" cars over the whole map (`DormantCar`, `fill_map`) |
| How many | per path and group: 0.02 × length × `[rule]` density × time-of-day curve × `AIUnschedFactor` % × menu factor; a global cap `AIMaxCountRandom[0]` | a target count around the player, spread over lanes by `lane_cars` / `density`, with a floor `SPAWN_DENSITY_FLOOR`; lanes ending the network just ahead are avoided |
| Where new cars appear | (1) at once at random points of the paths of tiles that just became near, junction paths excluded; (2) at path starts (upstream ends of the network in the near tiles), one at a time | spans of lanes within the radius, out of sight (`populate_kind`) |
| When | phase 1 on a tile change; phase 2 per start and group at random gaps of mean 1/(14 m/s × vehicles per m) | as needed to keep the count, out of view |
| Clearance | phase 2 only: 10 m + radius from the player's and timetable buses, 8 m + radius along the same path from random cars; phase 1 none | `SPAWN_GAP` 14 m, `SPAWN_IN_LINE` 25 m, `spawn_clear` |
| Vehicle choice | weighted by the counts of the AI list group (`AILists_RandomVeh`); fixed lists draw unused registrations | from the street groups (`street_groups`) |
| Route | chosen fork by fork as it drives (emptiest path line among allowed `next`, §3.7) | `choose_after` at every fork (part 3) |
| Dead end | taken off the frame its pivot passes the end of the last path, in view or not | `car.gone` at the end of its route, removed once it has stood 0.5 s at a lane with no `next` (`at_end`): it drives on past the end first — the Köln cars that tilt off the road |
| Leaving the area | taken off the moment it is on a path outside the 3 × 3 tiles (not timetable buses or rail) | beyond 1.6 × the radius and out of sight; out-of-range cars go dormant instead |
| Stuck | standing 200 s (`PAI_Stop`, any reason) → loses its path at once: put at a path start if `SetNewPath` finds room, else removed; stops reserving after 100 s | `GIVE_UP_STOOD` 200 s, never while a light holds it, then removed once out of sight; other rules for jams and phantom waits |
| Visibility | never consulted | removal and spawning wait until nobody sees the car (`out_of_sight`) |
| Parked cars | object spots of type 7, filled with `AIMaxCountParked` % when the tile loads | `parked.rs` (not compared) |

The rewrite should take over: the density formula of §2.1, the two spawning phases and their
clearance rules, the path starts of §2.2, the emission interval, the weighted vehicle choice,
and removal exactly at path = −1 (end of network, off the near tiles, tile unload, 200 s
standing). Whether to keep any of ClassicOMSI's visibility rules on top (Omsi.exe has none) is
a decision for the rewrite, not a matter of copying.

## 3. Driving and lane changes

This part covers how an AI road vehicle drives: the target speed, following the vehicle
ahead, where it keeps across its lane, which way it takes at forks and when it changes lane.
Most of it is the second half of `GetStreetConditions` (0x716a4c, §1.6) and the vehicle's AI
tick `TRoadVehicleInst.CalculatePAI` (0x7d9398..0x7dce44).

**Block letters.** The blocks of `GetStreetConditions` are named by the error text of the
exception handler that *follows* each block (the `jmp 0x407c24` handler right after a block's
body loads the text at 0x71c3e8..0x71cde4). Counted that way:

| Block | Address | What |
|---|---|---|
| G | 0x7171d3..0x7172b8 | indicator from the path ahead (§1.6) |
| H | 0x717310..0x7175b3 | how far the neighbouring lanes go on (§3.8) |
| I, L | 0x717619, 0x717a85 | closed paths (lights, §1.6) |
| N | 0x717d94..0x7186d7 | crossings and reservations (§1.6) |
| O | 0x71873c..0x718abf | curve offset (§3.3) |
| P | 0x718b54..0x71a534 | bodies on the path's group (§3.4) |
| Q, R | 0x71a596..0x71a6ba | end of the path, `SwitchPath` on the copy (§3.7) |
| S | 0x71a712..0x71a873 | timetable track entries on the copy (part 5) |
| T | 0x71a8cd..0x71aa3d | speed limit of the next path (§3.2) |
| U | 0x71aa97..0x71ab1d | end of the network (§3.2) |
| V | 0x71ab98..0x71ac2b | the player's vehicles, by boxes (§3.4) |
| W | 0x71ac85..0x71b01d | scheduled lane change (§3.8) |
| X | 0x71b077..0x71b0f8 | "this lane is not for me" (§3.8) |
| Y | 0x71b160..0x71b5be | lane change decision (§3.8) |
| Z | 0x71b618..0x71b83a | debug text only |
| AA | 0x71b894..0x71be47 | lane change execution (§3.8) |
| AB | 0x71bec4..0x71c095 | outputs (§3.3) |

The walk over the paths ahead (§1.6) is the loop 0x7171d3..0x71ab90: it works on a local copy
`L` of the `TPathInfo` (ebp−0x148) which `SwitchPath` moves on path by path, so
`L.pathPos.z` is the vehicle's position relative to the path being looked at. It goes on while
`|L.pathPos.z| − length(S) < maxDist` (0x71ab75), i.e. while the end of the path S is within
`maxDist` of the vehicle (read exactly at 0x71ab75: with S already the next path and
`L.pathPos.z` relative to it, `|L.pathPos.z| − length(S) < maxDist`, so driving with the paths
the walk reaches one path's length further than `maxDist`). Neither a closed path nor giving
way ends it (§3.11).

### 3.1 The objects

**`TPathSollwerte`** (record, size 0x10), the targets the look ahead writes; the vehicle's
copy is `TMovingMapObjInst.PAI_soll` (+0x414):

| Offset | Field | Meaning |
|---|---|---|
| +0x00 | `v` | target speed, **km/h** |
| +0x04 | `x` | target lateral position on the path (m, x grows to the right, §3.3) |
| +0x08 | `curve_x_offset` | lateral shift in curves (§3.3) |
| +0x0c | `ai_stdbrems` | the deceleration the AI plans with (m/s², §3.5) |

**`TPathInfo` fields** of this part (part 1 lists the rest):

| Offset | Field | Meaning |
|---|---|---|
| +0x4c | `waitmode` | 1 while `PAI_Stop` (§3.5) |
| +0x54 | `blinker` | 0 none, 1 *(not seen set by the AI)*, 2 left, 3 right, 4 both *(read as "2 or 4", "3 or 4")* |
| +0x55 | `einordnen` | −1 keep to the left of the lane, 0 middle, 1 right (§3.3) |
| +0x58 / +0x6c / +0x94 | `nextpath[5]`, `nextpathSeg`, `nextpathID[5]` | the choice made at up to five forks ahead (§3.7) |
| +0xc0 | `Spurwechsel` | lane change asked for: −1 left (to `nextL`), +1 right (to `nextR`), 0 none |
| +0xc4 | `SpurwechselTime` | simulation clock (ms, [0x859ec8]) when it was asked for |
| +0xc8 | `SpurwechselAuto` | may change lane of its own choosing (§3.8) |
| +0xc9 | `NoScheduledSpurwechsel` | no scheduled lane change now (§3.8) |
| +0xcc / +0xd0 | `leftfree` / `rightfree` | room beside (m), reset to 100 by each look ahead (0x71aba7), lowered only for user vehicles beside (§3.4) |
| +0xd4 | `RelPosError` | −1 if the reference point is left of its lane (x < `startOffsetX` − width/2), +1 if right of it, 0 inside; mirrored when driving against the path (block C, 0x716c7a) |
| +0xd8 | `rowdy_factor` | the driver's temper (from `rowdy_factor_min/max` of the vehicle file, `TRoadVehicle` +0x514/+0x518) |
| +0xdc | `eilig` | in a hurry: copied from `einsatzfahrzeug` every tick (0x7d55fb) |
| +0x104 | `normbrakedist` | braking distance at the present speed (§3.5) |
| +0x108 | `allowhupen` | horn allowed (§3.9) |

The "left/right" names: `Spurwechsel` < 0 or `RelPosError` > 0 give `blinker` 2, the other
signs `blinker` 3 (0x716e73); the lane change to `nextL` is `Spurwechsel` −1 (0x71b545) and
`GetXLeftMax` (x − width) is the target for `blinker` 2 (0x7da501). So x grows to the right,
`nextL` is the lane to the left and **2 is left, 3 right** (which settles the *(inferred)* of
§1.6).

**`TPathLine`** (size 0x1c, `TTrafficPathManager` +0x10, index `TPathSegment.pathline`):
a stretch of paths without forks (§2.1), with `AIDens`, `AIDensAct` (vehicles on it now), `AIDensRel`
(+0x10) and `AIDensRelMax`. `CalculatePathLineDensity(n, uvg)` (0x7239cc) sets
`AIDensRel[uvg] = AIDensAct / (AIDens × act_trafficdensity_road)` (or `_passenger` by path
type). The forks (§3.7) and lane changes (§3.8) go by it.

**Vehicle fields** (`TVehicleInst`, `TRoadVehicleInst`; the `TPathInfo` is at +0x2e0):
`PAI_Mode` +0x625, `PAI_Timer` +0x628, `PAI_soll` +0x414, `tacho` +0x424 (km/h),
`throttle` +0x5dc, `bremspedal` +0x5e0, `PAI_hdg_soll/ist` +0x3f8/+0x3fc,
`PAI_invLenkR_ist/soll` +0x40c/+0x860, `PAI_x_diff` +0x864, `PAI_MaxMue` +0x868,
`PAI_lasthorn` +0x86c, `PAI_waittime` +0x870, `PAI_Stop` +0x85c, `freedist` +0x880,
`kolltype` +0x884. From the vehicle file (`TRoadVehicle`, +0x710): `AI_brake_A_std` +0x520,
`AI_brake_A_rowvar` +0x524, `AI_brake_mueExploit` +0x528, `AI_brake_final` +0x52c,
`AI_brake_stoppointoffset` +0x530, `vehtype` +0x534, `inv_min_radius` +0x50c.

### 3.2 The target speed

**Path limit: `TPathSegment.GetMaxSpeed(_kurven_a_max, ignore_speed_limits)` (0x712010)**,
km/h:

1. Base: path `typ` 2 → 160; `typ` 3 → 360; else with `ignore_speed_limits` → 200; else the
   map's `TMap.maxspeed` (+0x1b0).
2. Unless `ignore_speed_limits`: if the path's first `[rule]` is a `TPathRule_Road`
   (class at [0x5a58e4]) with `speedlimit` (+0x10) > 0, its `speedlimit_value` (+0x14)
   replaces the base.
3. Curve: `sqrt(_kurven_a_max) × v_phys_max_factor` (+0x198) if lower. `v_phys_max_factor`
   is set in `PathSegmentPostCalc` (0x72245a..0x722585): `3.6 × sqrt(|radius|)` from the
   helper spline's curvature, 10000 for a straight path. So the curve limit is
   `3.6 × sqrt(a × r)` km/h, the speed with lateral acceleration `a`.
4. `v_temp_max` (+0x19c), if > 0 and lower (set by a signal route, §8.4).

`ignore_speed_limits` is passed for an emergency vehicle (`einsatzfahrzeug`) or one pushed on
by it (`getrieben_von_einsatz` ≥ 0) (0x7170ad, 0x71a8f3).

**In the look ahead.**

- Current path (block E, 0x7170dd): `v = GetMaxSpeed(S) × 1.1 × (1 + 0.2 × rowdy_factor)`.
  So AI vehicles plan 10 % above the limit, up to 30 % for the rowdiest.
- Every further path S (block T, 0x71a8e0..0x71aa31): `v_S` the same way; when S's start is
  ahead (`d` > 0), `v = min(v, 3.6 × sqrt((v_S/3.6)² + 2 × ai_stdbrems × d))` (a braking curve
  down to `v_S` at its start); when it is not, `v = min(v, v_S)`.
- **End of the network** (block U, 0x71aaa3): when `SwitchPath` finds no next path, `v_S` is
  **50 km/h** (0x71a8e0, the default when S is nil): the vehicle slows to 50 km/h at the
  end, no more. The free distance is *not* set to the end ("keine Folgespline", 0x71cb28):
  if the end is ahead and nearer than the free distance, only `kolltype` becomes 0. The
  vehicle drives off the end and is removed there (§2.5).

`_kurven_a_max` is 1.5 m/s² for the standing look ahead (0x7d9ae6) and
`min(0.3 × 9.81 × PAI_MaxMue, 1.5)` for the driving one (0x7da2c3, 2.943 × μ); 1.5 for the
call at 0x7e5d58.

### 3.3 Where it keeps across the lane

**Curve offset** (block O, 0x71873c, road vehicles, not rail). For each path S of the walk,
with `r` the signed radius of S (driving direction included; 0 for a straight path), only
curves to one side count: right-hand traffic keeps `r ≥ 0`, left-hand traffic `r ≤ 0`
(`TMap.LHT`). With the lever `L = 1.5 × z_F` (front of the body):

    offset(S) = sign(r) × (sqrt(r² + L²) − |r|)
    weight(S) = (a − b) × (1 − (a + b)/2),  a = min(dist to end of S / L, 1), b = the same for the previous path
    curve_x_offset += weight(S) × offset(S)

`weight` is the integral of `1 − u` over the part of S within `L` ahead: the curves just in
front count most. `sqrt(r² + L²) − r` is how far the front corner at `L` swings out on the
radius; the vehicle shifts by about that toward one side in curves to one side
*(the physical meaning is inferred)*.

**Lane edges: `GetXLeftMax` (0x71ce00) / `GetXRightMax` (0x71cf2c).** The leftmost (rightmost)
position of the reference point that keeps the body 0.2 m inside the lane:
`startOffsetX − width/2 − x_L + 0.2` (mirrored when driving against the path). When the
body is too wide for that (half the lane < 0.2 m + the body's half), the lane centre.

**`einordnen`** (block AB, 0x71bf39). The bodies check (§3.4) keeps four free distances: at the
present x (`freedist`), at the lane centre, at `GetXLeftMax` and at `GetXRightMax`. Then:
centre freer than present → 0; else left max freer → −1; else right max freer → +1; else 0.

**The target x** (`CalculatePAI` 0x7da4c6..0x7da596): `blinker` 2 → `GetXLeftMax`; 3 →
`GetXRightMax`; else `einordnen` −1/+1 → left/right max; else the lane centre
(`startOffsetX`); then `+ curve_x_offset`. So a vehicle with its indicator on keeps to that
edge of its lane, and **a vehicle blocked ahead moves to the side of its own lane where it
sees further**, never beyond the lane's edge (less 0.2 m).

**Outputs** (block AB): `kolltype`, `blinker` (with `setblinker`), the `nextpath*` choices made
on the copy (§3.7), `freedist` and `einordnen` are written back to the vehicle.

### 3.4 Bodies ahead (block P)

For each path S of the walk, every `TPathBelegung` B of S's group (§1.5) with a live
`PathInfo` on a valid path is looked at. Which:

- **Spline group** (`platztest` 1) seen for the first time in this walk: all bodies, on any
  lane of the spline. The group is then remembered (ebp−0x1ac, 0x71a5a2), so a second path of
  the same spline only sees bodies on the vehicle's own path.
- **Object group**: bodies on the same path as `L`; bodies on paths that cross S go to the
  crossing check below.

**Lateral overlap at four positions** (0x718ece..0x71912a). For x = present position,
`GetXLeftMax`, `GetXRightMax` and the lane centre (`startOffsetX`), "B is in the way" when
B's `xmin..xmax` overlaps the vehicle's `x + x_L .. x + x_R` (mirrored when driving against the
path) and B is not the vehicle itself. The present position is the copy's `pathPos.x`: the
look ahead moves its copy from path to path with `SwitchPath` (block R), which carries the
place across the lane over as §3.7 describes, so on every path of the walk the copy stands
where the vehicle will come onto it. Taken as the vehicle's x on its own path, a vehicle on
a lane 2.5 m off its spline's axis sees nobody on the junction's paths ahead, and one
entering the oncoming lane takes the vehicles of the other lane for standing in its way. Widening: when B goes the same way at less than
20 km/h difference and is changing lane or off its lane (`Spurwechsel` ≠ 0 or `RelPosError` ≠
0, or it is the player), its box is widened by its own width toward its indicator (2 or 4
left, 3 or 4 right); the vehicle's own box is widened likewise toward its own lane change. A
vehicle that changes lane thus fills both lanes for the others, and the vehicle sees what is
in the lane it is moving into.

**Not in the way anywhere** (0x7193af..0x7193d1): a B that is in the way at none of the four
positions is not looked at any further, neither as a body beside nor as one ahead. A vehicle
on the next lane, or an oncoming one on the other half of the spline, that keeps to its own
lane is nothing to the vehicle.

**Beside the vehicle** (0x719426..0x71989e, read again for the rewrite). B is beside when
its span along the path, widened by `z_F` at both ends, contains the vehicle's position
(strictly), **and B's reference point is the one further on** in the vehicle's direction
(`B.pathPos.z` > `L.pathPos.z`, mirrored against the path; at equal positions the higher ID
counts as further on, 0x7194b7..0x71957a). A body alongside whose reference point is behind
goes to the "ahead on the lane" test instead and is ignored there. Then:

- the two boxes as they are (no widening: `x + x_L .. x + x_R` against B's `xmin..xmax`,
  0x71957f..0x71966c) overlap across the path, and the looker is not a pedestrian →
  **"Kollision"**: where B is in the way at the present x (the widened test above),
  `freedist` = 0 and `kolltype` 1; the left and right free distances 0 where B is in the way
  there; the centre one is in fact set when B is in the way at the *right* edge, which is
  tested twice (0x719709, a slip in Omsi.exe);
- otherwise (a body alongside that is in the way at one of the four positions but does not
  overlap the vehicle where it is now): the flag "nothing beside" (ebp−0x1db, used by lane changes, §3.8) is cleared, and
  the target speed becomes
  `max(min(v, max(B.veloc − 10, 5)), (1 − dt × ai_stdbrems/1000) × veloc)` (0x719734..0x719893;
  `v` is in km/h, `veloc` in m/s: the units are mixed as read, which makes the target about
  28 % of the present speed). So **of two vehicles side by side, the one whose reference
  point is behind brakes until its front is behind the other's rear**: this is for a body that
  reaches into the vehicle's lane (changing lane, off its lane, or the widened player), not
  for traffic on the lane beside.

**Ahead on the lane** (0x7198a3..0x719e89). The gap is from the vehicle's front to B's rear
(`B.zmin − z − z_F`, mirrored against the path). For an oncoming B (driving the other way) the
gap is cut by B's length. The gap is then scaled by the closing factor
`TTrafficPathManager` 0x7156e0 (below) and compared with the free distance:

- gap > 0 and B in the way at the present x: `freedist` = gap, `kolltype` 1 (following).
  The other three free distances are set to the gap where B is in the way there; the left one
  also when B is not indicating right (3), the right one when B is not indicating left (2):
  a vehicle ahead blocks moving round it on a side unless it is itself moving away from that
  side.
- −1 < gap ≤ 0 (overlapping already) → **"Parallel … Blockade!"**: `freedist` = −1, and
  `kolltype` 1 if B's ID is lower than the vehicle's, else 0.

**Closing factor `0x7156e0(myrev, otherrev, v_other, v_me)`.** With `s` = +1 for the same
direction, −1 against: `closing = v_me − s × v_other`; `f = v_me / closing`, at most 10
(when `closing ≤ 0.1 × v_me`); below 5 m/s of either speed `f` is blended toward 1
(`f := (1 − v/5) + (v/5) × f`, first for `v_me`, then for `v_other`); `f` = 1 when either
stands. The effective gap `gap × f` is the distance the vehicle covers before it catches B
up: a vehicle ahead going nearly as fast is as good as far away; an oncoming one counts
nearer.

**Bodies on crossing paths** (0x719e8e..0x71a52a). For a body on a path that crosses S
(`GetCrossing`) and is itself in the crossing stretch (`on_crossing`), not the vehicle
itself: from both world matrices the relative position (`D3DX` calls). The gap is the
distance minus B's `radius`, the vehicle's `drehpunkt` and its `z_F`. It is skipped when the
vehicle is ahead of B in B's frame, or when B lies beyond the vehicle's left side + B's
radius + 0.5 m (right side) and the vehicle is not indicating left (right). The gap is scaled
by `0x7156e0` with B's speed toward the vehicle. If B is ahead (z > 0 in the vehicle's frame):
`freedist` = gap and the others at most that, `kolltype` 1. If B is not ahead, the gap is < 0,
B's ID is lower and they move toward each other: `freedist` = −1, `kolltype` 0.

**Emergency vehicles push on** (0x719b84, 0x71a291). When an emergency vehicle is within
50 m behind B, B's `getrieben_von_einsatz` = the gap and its time = now; a vehicle that is
itself pushed passes it on to B within 30 m (`getrieben_von_einsatz` + gap), and sets its own
`martinshorn` to 1. The pushed state lapses 2 s after its time (0x7d55c0). A pushed vehicle
ignores speed limits (§3.2) and the right of way (§1.6) *(how it makes room was not
traced)*.

A vehicle is an emergency vehicle while its script has `TrafficPriority` above 0.5 (read every
frame, 0x7d5591). `martinshorn` is the script variable `TrafficPriorityWarningNeeded`: each look
ahead starts by setting it to 0 (0x7169bd) and sets it again when there is reason to
(0x717c52, 0x719c7e, 0x71a38b).

**User vehicles** (block V, 0x71ab98..0x71ac1c). After the walk, `leftfree` and `rightfree`
are reset to 100 and every vehicle of the main list [0x858d28] goes through the callback
0x7157e0 with pointers to the `TPathInfo`, the four free distances and `kolltype`. The callback
only looks at vehicles with `usertrain` (+0x26c) that are not `pathfixed` (+0x2de) and not the
vehicle itself: **the vehicles the player drives** (free physics, §3.6). They are judged by
boxes, not by path occupancy:

- `hitS` / `hitL`: the looking vehicle's `AI_OBB_Small` / `AI_OBB_Large` (§3.6), put in the
  world, intersects the user vehicle's bounding box (0x569fb4, 0x56a0d8).
- Two passes. Pass 0 uses the four corners of the user vehicle's box (`x_L`, `x_R`, `z_B`,
  `z_F`); pass 1 widens the box by its own width toward its indicator (2 or 4 left, 3 or 4
  right). The corners and the user vehicle's velocity are brought into the looking vehicle's
  frame (x to the right, z ahead; `absposition` × `absposition_inv`, 0x715a63); `v_o` is the
  user vehicle's speed along the looking vehicle's axis, `rel = v_o − veloc`.
- **Room beside** (0x715b08..0x71630b). Conditions: the corners are not all more than 3 m left
  of the vehicle's left side, nor all more than 3 m right of its right side; in pass 1 the
  user vehicle points the same way (front corners ahead of rear corners); and it overlaps a
  window along the axis: its nearest corner is behind `z_F + 5 m` and its furthest corner
  ahead of `z_B − 5 m`, the window stretched by `2 |rel| / 3.6` m at the rear when the user
  vehicle is the faster (`rel ≥ 0`), at the front when it is the slower. Then, if its leftmost
  corner is left of the vehicle's left side, `leftfree = min(leftfree, |rightmost corner −
  x_L|)`; if its rightmost corner is right of the right side, `rightfree = min(rightfree,
  |leftmost corner − x_R|)`.
- **Ahead** (0x716312..0x716828). It counts when the user vehicle overlaps the vehicle's width
  and has a corner ahead of its front, or else when `hitS`. It must point the same way, except
  in pass 0 when `hitL` and the user vehicle is on no path or on an object's path (a user
  vehicle across a junction). `gap = max(min over the corners of (z − z_F), 0)`; with `hitS`
  and `gap` < 2 m, 0; then `gap ×=` the closing factor (0x7156e0 with `veloc` and `v_o`). If
  `gap < freedist` (and in pass 1 only if `gap > 0.7 × normbrakedist`: a user vehicle
  indicating into the lane is given way only when that takes no hard braking): `freedist =
  gap`, the other three free distances at most `gap`, `kolltype` 1 (debug text
  "User-Fahrzeug davor", 0x7168a8).
- Two writes without effect: pass 0 sets `allowhupen`, but in the callback's own copy of the
  `TPathInfo`, which is thrown away (§3.9); and `einordnen` is set away from the user
  vehicle's indicator, which block AB then overwrites (§3.3).

So `leftfree`/`rightfree` only ever reflect the player's vehicles. The AI sees the player
twice: through these boxes, and through the path occupancy and reservations the player's own
look ahead makes (§3.6).

**Pedestrians** (`ped`): only bodies going their own way (0x719abc), and on crossing paths
only bodies they are behind (normalised z < −0.5, 0x71a14c).

### 3.5 From free distance to pedals

**`ai_stdbrems`** (0x7d952a..0x7d978d), the planned deceleration, with `t = |tacho|/20 + 1`
(km/h):

- `eilig` (emergency): `min(9.81 × μ, min(t, 3) × AI_brake_A_std)`;
- else, `r = max(rowdy_factor, 0)`:
  `min(9.81 × μ × (AI_brake_mueExploit + (1 − AI_brake_mueExploit) × r), min(t, 1 + rowdy_factor × AI_brake_A_rowvar) × AI_brake_A_std)`.

So the planned braking grows with speed, from `AI_brake_A_std` at a standstill.

`normbrakedist = (tacho/3.6)² / ai_stdbrems + tacho/3.6` (0x7da277): braking distance plus a
second.

**Speed from the free distance** (driving mode, 0x7da3c8):

    v = min(v, 3.6 × sqrt(max(freedist − 1, 0) × ai_stdbrems))

(`v² = d × a`, not `2 d a`: it aims to stop 1 m short with half its planned deceleration).
With `kolltype` 0 the target is at least 5 km/h (0x7da47e): a vehicle that has the right to
be where it overlaps creeps on.

**Stop** (0x7db6f9): `PAI_Stop` = 1 (and `waitmode` 1) when `freedist` < 2 m and `kolltype` ≥ 1,
or the target is < 1.5 km/h; it is cleared when `freedist` > 3 m and the target > 4 km/h.
While stopped: throttle 0, brake `AI_brake_final`, and for random traffic `PAI_waittime`
counts up (100 s: no more reservations, 200 s: removed, §2.5).

**Slower when askew** (0x7db79e..0x7db8c4). When `PAI_hdg_ist` (the direction of travel
relative to the path, degrees, below) is not 0: `v = min(v, max(200 / |PAI_hdg_ist|, 10))`
km/h, and then `v = max(v, veloc)` (`veloc` in m/s against km/h, as read).

**Pedals** (0x7db8ce..0x7dc57c). The AI works the same `throttle` (+0x5dc) and `bremspedal`
(+0x5e0) the player's inputs set; what they do to the speed is §3.10. With
`q = tacho / v` (`q = tacho` when `v` < 1; negated for `vb_me_reverse`):

- stopped (`PAI_Stop`): `throttle` 0, `bremspedal` = `AI_brake_final`;
- else `bremspedal = clamp(2 (q − 1.05), 0, 0.7)`;
- if `bremspedal` < 0.1: `throttle = min(T, throttle + dt)` (it rises by at most 1 per second and
  falls at once), with `T = clamp(10 (1 − q), 0, T_max)`, `T_max` = 1 for `eilig`, else
  `0.85 × (1 + 0.15 × rowdy_factor)`; otherwise `throttle` 0;
- if `q` > 2: `bremspedal` 1.

So the brake comes on above 105 % of the target and is full (0.7) at 140 %; the throttle is
full below 90 % (minus `T_max`/10) and zero at 100 %.

**Held back sideways** (0x7dbb54..0x7dc0d9). Not driving against the path: if the target lies
more than `leftfree` to the left (`x − soll.x > leftfree`), `soll.x = min(x − leftfree + 1,
soll.x of the last tick)`; if more than `rightfree` to the right, `soll.x = max(x + rightfree −
1, soll.x of the last tick)`. Driving against the path the sides are swapped and the margin is
2 m. If the target is then still more than 0.5 m away: `q = max(q, 0.9)` below 2 m/s,
`q = max(q, 1.1)` above (it brakes down to a crawl while it cannot move across). Since
`leftfree`/`rightfree` only come from user vehicles (§3.4), this only happens beside the
player.

**Steering** (0x7dc0dc..0x7dcb18). All angles in degrees; `s` = −1 driving against the path,
else 1.

1. `SetSoll` (a counter, `TPathInfo` +0xec): while > 0, `pathPos.x = soll.x` at once (used
   after placing a vehicle).
2. `PAI_x_diff = (soll.x − x) − s × sin(PAI_hdg_ist) × front`, `front` the front of the
   type's box measured from the model's origin (`TRoadVehicle` +0xe8, not `TPathInfo.z_F`):
   the error of a point ahead of the reference point (approaching a bus stop just
   `soll.x − x`).
3. `PAI_hdg_soll = sign(PAI_x_diff) × s × min(20 × |PAI_x_diff|, 20, 4000 / max(|veloc|, 1)²)`:
   20° per metre of error, at most 20°, at most 4000/v² (10° at 72 km/h).
4. Vehicle types 2 and 3 (`TRoadVehicle.vehtype`): no steering, `PAI_hdg_ist` = 0.
5. `d = PAI_hdg_soll − PAI_hdg_ist`, limited to ±80°;
   `PAI_invLenkR_soll = ± min(tan(|d|) / (front − rot_pnt_long), K)` (`TRoadVehicle` +0xe8
   and +0x508: from the file's `[rot_pnt_long]` to the front of the box) with
   `K = min(20 / V², inv_min_radius)`, `V = max(tacho, v)` km/h (`tacho` alone approaching a
   bus stop; `inv_min_radius` at a standstill). 20/V² is a lateral acceleration of
   20/12.96 = 1.54 m/s².
6. Plus the path's curvature at the vehicle's offset, `s / (R − x)` (0 on a straight path);
   `PAI_invLenkR_ist = PAI_invLenkR_soll` (no steering lag).
7. Approaching a bus stop, when `PAI_hdg_ist` and `d` are both beyond 10° and of opposite sign,
   `PAI_hdg_ist = PAI_hdg_soll` at once.
8. `PAI_hdg_ist += (PAI_invLenkR_ist − path curvature) × veloc × dt × 180/π`.

The lateral position follows from `PAI_hdg_ist` in the move (§3.10): a vehicle is never
shifted sideways, it steers there, and its sideways speed is `veloc × sin(PAI_hdg_ist)`.

**Light and horn.** Brake light when `bremspedal` > 0.05; lights on when the ambient light
[0x859448]+0xb0 < 0.75. The horn: §3.9.

### 3.6 Modes and the callers

`CalculatePAI` switches on `PAI_Mode` (+0x625, 0x7d9a3f):

| Mode | What | Look ahead |
|---|---|---|
| 0 | off: target speed 0, x = `GetXRightMax`, `AI_Engine` −1 | none |
| 1 | standing (timetable bus at a terminus or stop, engine on/off by the timetable; part 5) | 0x7d9b08: `maxDist`, `setblinker`, `reservepaths`, `_kurven_a_max` 1.5, no `realCheck`; then the target speed is set to 0 |
| 2 | driving | 0x7da373: `maxDist`, `setblinker`, `reservepaths` while `PAI_waittime` < 100 s, `_kurven_a_max` as in §3.2, `realCheck` |

`maxDist` (0x7d97c5) by `vehtype`: 0 → 500 m, 1 → 20 m, 2 → 1500 m, 3 → 5000 m; an
emergency vehicle (`einsatzfahrzeug`, `TPathInfo` +0xdd = vehicle +0x3bd) 1000 m.

**`CalcAICheckBoxes` (0x7dd31c)** runs before the driving look ahead and builds the two boxes
block V tests user vehicles against (§3.4), `AI_OBB_Large` (+0x7e4) and `AI_OBB_Small` (+0x820),
both `TD3DOBB` in the vehicle's frame, ahead of its front:

- length: `len_L = (tacho/3.6)² / (2 × ai_stdbrems) + 1.5` (the braking distance at the planned
  deceleration), `len_S = (tacho/3.6)² / 10 + 1.4` (braking at 5 m/s²);
- driving straight (`inv_lenkradius` = 0): the box starts at the front left corner, is as wide as
  the body and runs `len` straight ahead;
- steering: with `C = (1/inv_lenkradius, 0, drehpunkt)` the centre of the turn and `A` the
  front corner on the outside of the turn, `R_c = |C − A|`; the width is `R_c − |R| +` half the
  body's width (what the outer corner sweeps), the box runs along the tangent at `A`, and both
  lengths grow by `2 × half width × (half length − drehpunkt) / R_c`;
- half extents × 1.1, height that of the body.

**The player's own look ahead** (0x7e5d58, at the end of `TRoadVehicleInst.CalculateFree`,
0x7e2860, the tick of a vehicle on free physics). After the physics the vehicle's script runs,
`GetPathInfo` (0x714cec) finds the path under it from its world matrix (`FreeOrLarge` = 1),
`veloc` is its forward speed, and `blinker` comes from its indicator lamps (`AI_Blinker_L`/`_R`
> 0.5: both → 4, left → 2, right → 3, none → 1). Then `GetStreetConditions` with 500 m, no
`kolltype`, no `setblinker`, `_kurven_a_max` 1.5 and **`reservepaths` = not `AI_Lichthupe`**
(+0x651). So the player's vehicle occupies and reserves paths like an AI vehicle (which is how
the AI gives way to it at crossings, §1.6), its indicator chooses its way at forks (§3.7) and
widens its box (§3.4), and **while the player flashes the headlights it reserves nothing**:
the AI is let through.

**Random traffic is looked at every eighth frame** (the throttle of §1.6): its targets,
lane change decisions and executions only change on those frames.

### 3.7 The way at forks: `SwitchPath` (0x71ef1c)

The look ahead moves its copy on with `SwitchPath(L, next, nil, real = false, &counter, …)`
(block R, 0x71a694) and writes the choices back (block AB), so the fork ahead is decided as
soon as it comes within `maxDist`, and kept: `nextpathID[k]` holds the fork's path and
`nextpath[k]` the chosen link, for the `k`-th fork ahead (`weichencounter`, at most five).
When the vehicle reaches the fork (`CheckPath`, `real` = true) the remembered choice is
taken if the path matches (0x71f169..0x71f236). Otherwise, among the path's `next` (or
`previous`) links:

| `veh_type` | Choice |
|---|---|
| 0 (player) | the link whose `blinker` matches the player's indicator (a link with `blinker` ≤ 1 for an indicator ≤ 1), else the first with `blinker` 0 (0x71f511..0x71f665) |
| 1 (timetable) | the link that is the next entry of its track or station link (part 5); none → no choice (0x71f23b..0x71f50c) |
| 2 (random) | among the links with `AIDens[uvg]` > 0 that `CheckIfAIVehTypeFits`, **the one whose path line has the lowest `AIDensRel[uvg]`** (0x71f66a..0x71f7f1); only if none qualifies, a random link (`Random(count)`, 0x71f7d3) |

Rail paths with a switch (`switchdir`, object +0x260) follow the switch position instead
(0x71f019..0x71f148). A vehicle only ever chooses among the links of the path it is on:
**nothing makes it change lane to reach a turn**. It goes where its lane leads, and changes
lane only for the reasons of §3.8.

**The place across the lane at a change of path** (0x720708..0x72076c, the end of
`SwitchPath`, skipped only for a pedestrian turning round on a two-way footpath).
`pathPos.x` is measured from the axis of the path's helper spline, so a lane of a spline has
its middle at `startOffsetX` and an object's path at 0. On the new path

    pathPos.x = (pathPos.x − old startOffsetX) × s + new startOffsetX      (s = −1 where the
    pathPos.y = new startOffsetY                                            link turns the
                                                                            direction round)

and, when the caller hands in its lateral target (the move does), that target moves by
`new startOffsetX − old startOffsetX`. Without this a vehicle leaving a lane 5 m off its
spline's axis enters the junction's path 5 m beside it.

### 3.8 Lane changes

**How far the neighbouring lanes go** (block H, 0x717310..0x7175a2, road vehicles, not
pedestrians). Walking the paths ahead, `distL` and `distR` are the distance from the front
to the start of the first path S where, on that side, there is no usable lane: `S.nextL`
(`nextR`) has no tile (`kachel` ≤ 0), does not fit the vehicle type, or has
`AIDens[uvg]` ≤ 0 (mirrored when driving against the path). **An object path ends both
sides** (only spline paths have `nextL`/`nextR`, §1.3), so neither distance reaches beyond the
next junction object.

**"This lane is not for me"** (block X, 0x71b083): random traffic (`veh_type` 2) not changing
lane whose current path has `AIDens[uvg]` ≤ 0 or does not fit its type must leave
(`mustLeave`). (A second flag, ebp−0x1f8, is ORed in but only ever written 0.)

**The decision** (block Y, 0x71b1a3..0x71b5ae), road vehicles, when

- `mustLeave`, or `SpurwechselAuto` and no change asked for and more than **30 s** since the
  last one (`SpurwechselTime`), and
- `distL` > 20 m or `distR` > 20 m:

with `D` and `R` the path line's `AIDensRel[uvg]` and the path's `AIDensRel[uvg]` here, and
`DL`, `RL` (`DR`, `RR`) the same for the neighbour on that side (1000 if there is none; `2 D`,
`2 R` if that side is ≤ 20 m long):

- if `DL < DR`: change left (`Spurwechsel` = −1, `SpurwechselTime` = now) when
  (`DL < D/2` and `RL < R`) or `mustLeave`;
- else: change right (+1) when (`DR < D/2` and `RR < R`) or `mustLeave`.

So a vehicle changes lane of its own accord only to a lane whose line is less than half as
full (relative to its expected density) and whose present path is emptier, at most every 30 s.
Neither the speed of the vehicle ahead nor a blocked lane enters the decision.
`SpurwechselAuto` is set for every vehicle made with `AIRoadVehicle` (random traffic,
`MakeVehicle` 0x70b681); timetable buses do not have it, and `mustLeave` is for random traffic
only.

**The execution** (block AA, 0x71b8a0..0x71be38). With `Spurwechsel` −1 and `distL` > 1 m (+1
and `distR` mirrored):

- if less than **1 s** has passed since the decision, or the bodies check saw something
  beside (§3.4): wait. The free distance and the three others are capped at `distL − 5 m`:
  the vehicle stops 5 m before the target lane ends rather than miss it.
- otherwise: the old path line's `AIDensAct[uvg]` −1, the new one's +1 (both recomputed),
  `PathInfo.path` becomes `nextL` (`nextR` when driving against the path), and `Spurwechsel`
  goes back to 0.

The change is a switch of path in one look ahead. The body is then off its new lane:
`RelPosError` gives the indicator (§3.1), the target x is the near edge of the new lane
(`GetXLeftMax`/`GetXRightMax`, §3.3), and the vehicle steers over (§3.5) until its
reference point is inside the lane, then to the centre. There is no fixed duration: it
lasts as long as the steering takes, from a 1 s wait after the decision. What is checked:
the target lane exists for more than 20 m (decision) / 1 m (execution), and nothing is beside
(bodies at the vehicle's position laterally in the way at one of the four positions, §3.4).
Vehicles ahead or behind in the target lane are not checked, other than through the
widened boxes in the next look aheads.

**Scheduled lane change** (block W, 0x71ac91..0x71b013), timetable buses (`veh_type` 1, not
rail) with a track or station link and not `NoScheduledSpurwechsel`: if the next entry of the
track list (`trackEntry + 1`) is the current path's `nextL` or `nextR`, the path becomes that
lane at once and `trackEntry` moves on. No check of anything beside, no wait.
`NoScheduledSpurwechsel` is set when the bus is already on the path of its next stop
(0x7d9437..0x7d9518). So **a timetable bus changes lane exactly where its track list steps to
the neighbouring lane, and nowhere else.**

### 3.9 Overtaking, stopped vehicles, horn

- **Overtaking.** There is none as such. `overtaking_prohib` / `TPRIOvertake`
  (`TPathRule_Road.overtakingprohib` +0x18) is read from the files and set by `SetRule`, but no
  reader was found in the traffic code (searched: every `+0x1c8` rules access followed by
  `+0x18`) *(inferred: it has no effect on the AI)*.
- **Behind a stopped vehicle** (a bus at a stop): the vehicle brakes to stop 1 m behind it
  (§3.5), moves to the side of its own lane that sees further (`einordnen`, §3.3) and passes
  only if both fit in the lane (0.2 m margin). It does not go round through another lane:
  the lane change decision ignores blockages. A random car may change lane later by the
  density rule if the queue fills its own line (*inferred* from the rule), and stops reserving
  after 100 s and is removed after 200 s (§2.5). A timetable bus behind another waits.
- **Horn** (0x7db618..0x7db690): `ev_AI_Horn` when `tacho` > 10 km/h, `freedist /
  normbrakedist` < 0.3, more than 1 s since `PAI_lasthorn`, and `allowhupen`. `allowhupen` is
  cleared at the start of every look ahead (0x716c03); its only write of 1 is in the user
  vehicle callback (0x716688, a user vehicle ahead in pass 0, §3.4), and that goes to a local
  copy of the `TPathInfo` that is never written back. So the horn was meant for the player's
  vehicle in the way, and **the AI never honks** in this build.
- **Patience.** None beyond `PAI_waittime` (§2.5).

### 3.10 Moving: the body on the path

A vehicle on a path (`TPathInfo.path` ≥ 0, AI) is not on the physics the player's vehicle
drives (`CalculateFree`); it is moved along the path by `TRoadVehicleInst.CalculatePath`
(0x7df1f8). In order:

1. `CalculateMuePathFixed` (0x7e0810) gives `PAI_MaxMue`: the grip `CalculateMue` (0x7e0368)
   returns for the present weather (dry, damp, wet, snow, ice) on one fixed surface (code 0x30, puddle depth −3 =
   none, 0x7e0819..0x7e082d), whatever the vehicle stands on: 0.85 dry, 0.73 soaked
   (`omsi_body_mu`, the same table the player's tyres use); then `CalculatePAI` (§3.5) for the
   leading part with `PAI` on (else pedals 0 and `AI_Engine` −1).
2. `CalculatePath_SetRaederFederungSchatten` (0x7dee4c): every axle's two spring deflections and
   `PathVOffset` are set to the vehicle file's `ai_deltaheight` (`TRoadVehicle` +0x510), ground
   contact is set true, and the wheels turn by the speed (`ω = 2 veloc / diameter`). **No wheel
   touches any ground: the body rides at a fixed height over the path.**
3. **Speed** (0x7df2fb..0x7df622), leading part:
   - `physical` = the first part's `PAI_Mode` is 1, or `visible_logical` (+0x2dc: on a tile that is being drawn, below);
   - over all parts of the train: `F_drive` += ± `rad_M_ab` × 2 / wheel diameter (the drive
     torque the vehicle's script computed last tick), `F_brake` += `wider_roll` (`TRoadVehicle`
     +0x290) + `bremskraft` + the positive brake forces of every wheel, `m` += `GetGrossMass`;
   - `F = F_drive − sign(veloc) × F_brake`; at a standstill (0x7df48f..0x7df4dd)
     `F = F_drive − sign(F_drive) × F_brake`, and 0 when that has another sign than
     `F_drive`: the brake only takes from the drive;
   - the drive force is that of the part's own torque over the wheel diameter of **the first
     axle** of the vehicle's type (0x7df3a5, axle record +0x18), whichever axle is driven;
     a part coupled the other way round (+0x4e0) counts negative;
   - a type whose byte +0x534 is 3 keeps its speed (0x7df512; what that type is was not
     traced);
   - `physical`: `veloc += clamp(dv, −9.81 μ, 9.81 μ)` with
     `dv = (T / 1000 × F) / (m × 1000)` (0x7df529..0x7df542; `T` the frame time at
     [0x859054] and `m` `GetGrossMass`, so milliseconds and tonnes *(the units are inferred
     from the two divisions)*); `μ` = `PAI_MaxMue`; the limits are not scaled by the frame
     time, as read. A `dv` that is no number (a script that divided by 0) fails the first
     comparison and comes out as the lower limit, −9.81 μ: such a vehicle brakes to a stop.
     A change of sign stops at 0;
   - not `physical`: **`veloc = soll.v / 3.6`**, the target speed taken over at once;
   - `vehtype` 3: neither (the speed is set in `CalculatePAI`); a trailing part takes the speed
     of the part ahead.
   The wheels' steering angle is `atan((axle z − drehpunkt) × inv_lenkradius)`.
4. **The move**: `TVehicleInst.CalculatePath` (0x616058) → `TMovingMapObjInst.CalculatePath`
   (0x612ec0):
   - a vehicle whose path is −1 gets a new one (`SetNewPath`, §2.4); a vehicle on a path against
     the path's allowed direction (`TPathSegment.reverse` +0x16c: 0 forward only, 1 backward
     only) is taken off it (path −1);
   - `PAI_MovingDistance = veloc × dt / (1 − x × c)`, `c` the path's curvature: the advance
     along the path's axis for a vehicle at offset `x` (shorter on the outside of a curve);
   - `pathPos.z += cos(h) × PAI_MovingDistance`, `pathPos.x += sin(h) × veloc × dt`, with
     `h` = `PAI_hdg_ist` (plus π driving against the path) (0x613150..0x6131a2);
   - `CheckPath` (0x7207c8) moves it onto the next path at the end (§3.7), `real` = true;
   - the body's angle, for a vehicle with `lenkhebel` (+0x268) ≠ 0: with
     `PAI_deltabeta = PAI_MovingDistance × c_x` (how much the path turned; `c_x = 1/(R − x)`,
     negated driving against the path, 0x6130e8..0x6130fd) and
     `PAI_deltaalpha = sin(PAI_hdg_ist + PAI_wagenwinkel + PAI_deltabeta/2) ×
     PAI_MovingDistance / lenkhebel` (how much the body turned), angles in radians,
     `PAI_wagenwinkel += PAI_deltabeta − PAI_deltaalpha`; the body's heading against the path
     is `−PAI_wagenwinkel`, and `PAI_invLenkR_ist = tan(PAI_hdg_ist + PAI_wagenwinkel) /
     lenkhebel`. A single-track model: the point `lenkhebel` ahead of the pivot travels along
     `PAI_hdg_ist`, the body trails it. Without `lenkhebel` the body points along
     `PAI_hdg_ist`;
   - the pose: `CalcBoogies` (0x7dd8b0, only for vehicles with `boogies_avl`, rail) or
     **`GetGlobalPosition` (0x714ee8)**: rotation about the vertical by the heading, roll by
     `−atan(cantOffset)` of the path (+0x160), at `pathPos` raised by `PathVOffset`, carried
     through the path's `CoordSystem` (`CircleToNormMat` 0x5ab57c: curve, gradient and cant, below) and
     the path's own place in the world, the object's origin `drehpunkt` behind that point.
     Position and rotation come from the path alone.

   **Which point follows the path** (`TRoadVehicleInst` set-up, 0x7cf2f4..0x7cf642): for a
   vehicle without `[boogies]` that has axles, `drehpunkt` is the `long` of the file's first
   `[newachse]` (the front axle of the stock cars: 1.237 on the Golf), and the box is measured
   from it: `z_B` = back of the model's box − that `long`, `z_F` = its front − that `long`,
   `x_L`/`x_R` the box's sides widened by 0.1 m. Otherwise the box is the model's own and
   `drehpunkt` is 0. `lenkhebel` = `drehpunkt` − `[rot_pnt_long]` (0x7cd91f), the wheelbase
   of a two-axle car. So the front axle runs on the path and the body trails it about its
   rear axle; a vehicle taken as following the path with its rear axle stands across the
   lane in every bend.
5. Back in 0x7df1f8: `inv_lenkradius = PAI_invLenkR_ist`; accelerations for the view point
   and the scripts; contact shoes against the path's `third_rails`; rail joints for `vehtype` 2;
   odometer and dirt; and, when `physical`, **the vehicle's script runs** (0x5d46d8: sound,
   engine, gearbox, brakes — it turns `throttle` and `bremspedal` into the `rad_M_ab` and brake
   forces of step 3 for the next tick). A vehicle that is not `physical` runs no script.

**Visible** (`visible_logical`, 0x613576..0x6135da, at the end of the move): the model has
`noDistanceCheck` (`TComplObj` +0xad), or the tile of the vehicle's path has `renderMe`
(`TMapKachel` +0xd8: it is one of the tiles being drawn. `SetPosMat` sets it at 0x7a0860..0x7a08a6 for a loaded tile at most the neighbour-tiles option away from the centre tile in x and in y, so with one neighbour tile the outer ring of the 5 × 5 loaded tiles (§5.4) is not drawn and its vehicles are not `physical`). A
trailing part copies the part ahead. The move also sets `tacho` = ±3.6 × `veloc`.

**The path's shape: `TCoordSystem`** (`TPathSegment.CoordSystem` +0x148; fields
`invstartradius` +0x04, `steigungA/B/C` +0x14.., `neigungStart` +0x20, `neigungD` +0x24,
`Neigungshalbbreite` +0x28). For a point (x, y, z) of the path (z along it):

- height `h(z) = A z² + B z` (+ `C z³`) (0x5aafd8); gradient `SteigungAtPoint(z) = 2 A z + B`
  (+ `3 C z²`) (0x5ab084); cant `NeigungAtPoint(z) = neigungStart + z × neigungD` (0x5ab19c),
  which lowers the point by `clamp(x, ±Neigungshalbbreite) × cant` (0x5ab0e8);
- `CircleToNorm` (0x5ab260): on a straight path (x, y + h + cant term, z); on a curve the point
  (x − R, y + h + cant term, 0) turned about the vertical by `z / R` and moved back by R
  (`R = 1/invstartradius`; the radius does not change along a path here);
- `CircleToNormMat` (0x5ab57c), used for the pose: the same point, with the rotation of the
  input turned by the curve's angle `z / R`, pitched by `−atan(SteigungAtPoint(z))` and, while
  `|x| < Neigungshalbbreite`, rolled by `−atan(NeigungAtPoint(z))`.

So the body takes the path's gradient and cant exactly, at its reference point; nothing is
measured at the wheels. These are Direct3D's angles (y up, z ahead): seen from the driver's
seat the nose rises on a rising path, driving against the path it drops by the same
gradient, and the side the cant lowers goes down.

**`CalcBoogies` (0x7dd8b0)**, only for vehicles with `boogies_avl` (`TRoadVehicle` +0x588: rail
vehicles on bogies; summarised). Each of the two bogies (`Boogies` +0x260) has a path position
of its own, advances by `PAI_MovingDistance` and goes through `CheckPath` by itself, so the two
can be on different paths; a bogie that runs off the network takes the vehicle off its path.
On a near tile (`isnearkachel`) each bogie gets a lateral and a vertical offset from the path's
`rail_enh` (+0x1e4: track irregularities `Gleislage_*` from a noise function, 0x7f1fec, faded at
the path's ends) and a damped oscillation (`sinuslauf_omega`, `sinuslauf_d`, pulled outward in
curves by `sinuslauf_ysoll_faktor`). On a drawn tile the body is put on the middle of the two
bogies, headed along the line between them, rolled by the mean cant at the two, with three
damped body motions (`wagenkasten_rotZphys`, `_rotXphys`, `_transZphys`) driven by its
accelerations; else it returns false and `GetGlobalPosition` places the vehicle.


`CalculatePathFollowing` (0x7dea08) places a trailing part (the rear of an articulated bus)
from the part ahead: with `L1` from the leading part's pivot to its coupling and `L2` from the
coupling to this part's pivot, `δ = atan(L1 × invLenkR_ist of the part ahead) − couple_alpha`,
`couple_alpha += PAI_MovingDistance × invLenkR_ist of the part ahead + sin(δ) × sqrt(L1² ×
inv_lenkradius² + 1) × PAI_MovingDistance / L2`, its own `PAI_invLenkR_ist = −tan(δ) / L2`, a
pitch `couple_beta` from the height of its own path position, its speed `cos(couple_alpha)` ×
the speed ahead; position and rotation follow from the two coupling points, and `GetPathInfo`
finds its path.

### 3.11 Corrections to parts 1 and 2

- The block letters in §1.6 were one too early: the light checks are blocks I and L, the
  crossing block is N (table above).
- §2.4/§2.5: a random vehicle's fork is not drawn at random but goes to the emptiest path
  line (§3.7); and the default following speed at the end of the network is 50 **km/h**, not
  50 m/s (§3.2).
- §1.6: **the walk does not end at a closed path or where the vehicle gives way.** `kolltype`
  starts at −1 (0x717096). A closed path sets it to 2 (0x717c3a); that path still gets its
  curve offset and bodies check (the jump at 0x717d87 only skips block N), and on every
  further path, while `kolltype` is still 2, only blocks G, R, S, T and U run (the jump at
  0x717310 goes to 0x71a65f): the indicator, the fork choices and the speed of the paths
  beyond a red light are still worked out. Giving way sets `kolltype` 1 (0x7185ef) and the
  walk goes on with every block; nothing further is reserved because block N only acts on a
  path whose `d + entry` is before the free distance.
- §3.1: `RelPosError` is +1 for x > `startOffsetX` + width/2 (0x716cd1).
- §3.2: block T takes `d` from block Q (0x71a5b6): the distance from the front to the end of
  the path just walked. Block U (0x71aaa3): at the end of the network, with that `d` ≥ 0 and
  below the free distance, `kolltype` becomes 0; the 50 km/h is not multiplied by the 1.1
  factor.
- §3.7, read in `SwitchPath`: a path with one link takes it without any test. With more,
  the fork counter must be below 5, else the result is "no path": **a walk sees at most five
  forks**, the sixth is the end of the network for it (0x71f14d). The remembered choice is
  used when `nextpathID[k]` is this path, `nextpath[k]` is a valid index and `veh_type` is not
  0 (0x71f169..0x71f1cf). Every choice is stored at `[k]` and the counter goes up
  (0x71f7db..0x71f8e4); nothing was seen to shift the five entries when the vehicle passes a
  fork, so the first fork ahead is chosen again once the one before it is behind. Random
  traffic: the first qualifying link, replaced by one whose line is strictly emptier; when
  none qualifies the draw is `Random(High(links))` (0x71f7c9..0x71f7d3), **which never gives
  the last link** (with two links, always the first).
- **`CheckIfAIVehTypeFits(path, vehicle)` (0x71d7f0)**: false unless the vehicle file's
  `[type]` (`vehtype`) equals the path's `typ`. Then, unless the map has `ignore_truckflags`
  (`TMap` +0x24), by the vehicle file's `[ai_veh_type]` (`TRoadVehicle` +0x28c) and the path's
  first rule (`TPathRule_Road`: `cars_prohibited` +0x19, `trucks_allowed` +0x1a,
  `buses_allowed` +0x1b): 0 fits unless `cars_prohibited`; 1 fits unless `cars_prohibited`
  with neither `buses_allowed` nor `trucks_allowed`; 2 fits only with `buses_allowed`; 3 only
  with `trucks_allowed`.
  `ignore_truckflags` is set when the map's `unsched_vehgroups.txt` was read and gave at
  least one group (0x7864d8), and cleared when the one default group is made instead
  (0x786623); a byte of the loader (ebp-0xe1) that skips the file when set was not traced.

### 3.12 Where ClassicOMSI differs

ClassicOMSI's driving is `crates/omsi-sim/src/traffic/ai_state.rs` (speed, `choose_after`,
`start_change`), `crates/omsi-sim/src/ai_traffic/lateral.rs` (every sideways move) and
`horn.rs`.

| Topic | Omsi.exe | ClassicOMSI |
|---|---|---|
| Speed control | pedals from `q = tacho / v` (brake above 1.05), turned into forces by the vehicle's script and integrated (§3.10); out of sight `veloc` = target at once | kinematic IDM/ACC acceleration (`interaction`, `MAX_BRAKE`) |
| Steering | target heading 20° per metre of error (≤ 20°, ≤ 4000/v²), curvature ≤ 1.54 m/s² / v², single-track body model (§3.5, §3.10) | a timed sideways move (`start_change`) |
| Body on the path | pose from the path alone (curve, cant, `ai_deltaheight`), no ground contact | not compared |
| The player seen by the AI | path occupancy and reservations from the player's own look ahead, plus two boxes ahead of each AI vehicle (§3.4, §3.6); flashing the headlights drops the player's reservations | the player's box as an obstacle (`obstacles.rs`), not compared in detail |
| Target speed | path limit × 1.1 × (1 + 0.2 rowdy); braking curves with `ai_stdbrems` to each next path's limit | limits and bends with a deceleration of its own (`BEND_DECEL`) |
| Curves | `3.6 sqrt(a r)`, `a = min(0.3 g μ, 1.5)` | `lat_accel` 2.8 m/s² |
| Following | free distance to the rear of the body ahead × closing factor; `v = 3.6 sqrt((d − 1) a)`; stop 1 m short | IDM gap and headway (`min_gap`, `headway`) |
| End of the network | eases to 50 km/h, drives off the end | stops at the end (`at_end`, part 2) |
| Forks (random traffic) | emptiest path line among allowed links, chosen up to `maxDist` ahead | the same: the least filled chain among allowed lanes (`choose_after`, `chain_load`) |
| Lane choice for a turn | none: a vehicle goes where its lane leads | moves into the turn lane within 150 m (`TURN_LANE_LOOK`), route lane moves (`CHANGE_ROOM`, `LATE_CHANGE_AFTER`) |
| Own lane changes | only by line density (target < half as full, path emptier), every ≥ 30 s; forced when the lane is closed to it | wishes (`WISH_HOLD`, `NO_SWING_BACK`), overtaking slow leaders |
| Executing a change | 1 s wait and nothing beside, then a path switch; the steering carries it over | a timed move, 2–3.5 s and ≥ 12 m (`start_change`) |
| Timetable buses | only scheduled changes where the track list steps to `nextL`/`nextR`, at once | the service's stop logic (`bus_service`) and the same lateral planner |
| Behind a standing vehicle | waits; shifts inside its own lane only | goes round on the lane beside or the other half of the road (`lateral.rs`) |
| Overtaking | none; `overtaking_prohib` unused | overtaking and keeping to its side |
| Horn | dead (`allowhupen` set only in a discarded copy; meant for the player in the way) | sharp stops ahead and patience honks (`horn.rs`) — invented |
| Emergency vehicles | push the vehicles ahead within 50 m / 30 m, which then ignore limits and right of way | `emergency.rs` (`WARN_GAP` 50 m), not compared in detail |

The rewrite should take over §3.2–§3.10 as they are: the speed targets and braking curves,
the bodies check with its four lateral positions and closing factor, the stop rules, the
fork choice by path line density, and lane changes only by the density rule, the closed-lane
rule and the timetable's scheduled changes. The late lane changes seen on several maps and the
bus queues at Rathaus Spandau are therefore not Omsi.exe's behaviour to reproduce in the
form ClassicOMSI has it: in Omsi.exe nothing prepares a turn, and a timetable bus leaves its
lane exactly where its track list says *(the Spandau track lists were not checked)*.

## 4. Traffic lights

A traffic light in Omsi.exe is three things that only meet through pointers:

- a **program** in a junction object's `.sco` (`[traffic_lights_group]`), copied per placed
  object into the tile (`TMapKachel.Ampelgroups`, +0x6c) and run by one clock per object;
- the **paths** of that object that name one of the program's lights
  (`[use_traffic_light]`): each frame the light's state is turned into the path's `blockiert`
  (§1.5), and the look ahead stops at a closed path (§1.6);
- the **lamp objects** (`[trafficlight]`, special type 4, `FOS_Trafficlight`) placed on the map
  and tied to a junction with `[varparent]`: their script variable `TrafficLightPhase` is
  bound to the light's phase. They only show it; the traffic never looks at them.

Railway signals (`blockiert` ≥ 10, `TSignal`, the 20 m margin of a rail route in block I) are
not part of this.

### 4.1 The records

| Record | Size | Fields |
|---|---|---|
| `TAmpelGroup` | 0x14 | +0x00 `Ampeln: array of TAmpel`, +0x04 `Stops: array of TAmpelStop`, +0x08 `zyklus` (cycle length, s), +0x0c `running`, +0x10 `ampeltime` (the clock, s) |
| `TAmpel` | 0x1c | +0x00 `name`, +0x04 `phasen: array of TAmpelPhase`, +0x08 `actphase: Single`, +0x0c `blockingphase: Byte`, +0x10 `anforderung: Single`, +0x14 `anforderung_frame: Cardinal`, +0x18 `approachdist: Single` |
| `TAmpelPhase` | 8 | +0 `time` (a duration, s), +4 `phase: Byte` |
| `TAmpelStop` | 0x10 | +0 `ampel: Integer`, +4 `time`, +8 `jumptime` (−1 = a stop), +0xc `ifAnf: Boolean` |

The program read from the file is `TComplMapObj.Ampelgroup` (+0x230, so `Ampeln` +0x230,
`Stops` +0x234, `zyklus` +0x238). A placed object (`TComplMapScenObjInst`, VMT 0x611154) has
`ampel` (+0x274): the index of its own copy in its tile's `Ampelgroups`, −1 without one.
`TPathGroup.ampel` (+0x1c) is not read by any function of this part.

### 4.2 The program in the `.sco`

Read at 0x7b80ce..0x7b8776 (written back by the editor at 0x7b292c..0x7b2ea3):

| Keyword | Read at | Values | What it sets |
|---|---|---|---|
| `[traffic_lights_group]` | 0x7b80ce | cycle (s) | `zyklus`; `running` = false |
| `[traffic_light]` | 0x7b8136 | name | appends a `TAmpel`: no phases, `actphase` 12.0, `blockingphase` 3, `approachdist` 10.0 |
| `[phase]` | 0x7b828e | phase (integer, a byte), duration (s) | appends a phase to the last light |
| `[approachdist]` | 0x7b8414 | metres | the last light's `approachdist` |
| `[traffic_light_stop]` | 0x7b849e | light index, time, flag | appends a stop: `ifAnf` = (flag ≠ "0"), `jumptime` = −1 |
| `[traffic_light_jump]` | 0x7b85f0 | light index, time, flag, jump time | the same with a `jumptime` |
| `[use_traffic_light]` | 0x7b77ba | light index | the last `[path]`'s `ampel` (§1.2) |

A light's phases are **durations in file order, starting at cycle time 0**; the last phase
has no end (its duration is never read) and lasts until the cycle is over. A stock four-arm
junction, for example, gives its main direction 2 s of phase 3, 11 s of 6, 3 s of 9 and then
0 for the rest of a 38 s cycle, and the side direction the same after 19 s of 0. There is no
offset, no reference to the time of day and no second program in the format: **Omsi.exe has
no switching off at night and no blinking yellow of its own**. A light is dark only where its
program contains a phase ≥ 12, and it blinks only if the lamp's script blinks.

The editor writes `[traffic_lights_group]` only when the cycle is > 0, and `[approachdist]`
only when it is not 10.

### 4.3 The copy per object and the lamps

**`0x6880a8` (tile index)**, called while a tile's objects are built (`RefreshObjectsInt`,
0x77dc60 and 0x77df62, the step logged as "RefreshAmpeln"), empties the tile's `Ampelgroups`
and, for every object of the tile (`TMapKachel.objects` +0x5c) whose class has at least one
light and a cycle > 0, appends a copy of the class's group: `running` = false, `ampeltime` = 0,
each light with `blockingphase` 3, `actphase` 12.0, `anforderung` 0 and its `approachdist`; a
stop whose light index is out of range gets light 0. The object's `ampel` (+0x274) is the new
index. **Every placed junction has its own clock, and it starts at 0 when its tile is built.**

**Paths.** When the tile's path segments are made (§1.3, 0x7a2573..0x7a276d), an object path
with `ampel` ≥ 0 whose object has a group gets four pointers into that light:
`ampelblocking` → `blockingphase`, `anforderungPnt` → `anforderung`, `anforderung_Frame_Pnt`
→ `anforderung_frame`, `approachdist` → `approachdist`. Any other path gets nil (0x7a278e,
splines 0x7a18dc).

**Lamps: `RefreshAmpelParenting` (0x77d9ac, nested worker 0x77d578)**, the step "Refresh
Ampeln <=> Kreuzungen" (0x77e058). For every object entry of the tile's file
(`TMapKachel.objectsFromFile` +0x48, `TFileObject`):

1. two pointers start at a shared dummy variable (0x8619a8, reached through [0x8596f4]: the
   place every script variable points at until it is bound, 0x7d075d..0x7d096e, 0x67c7a6).
   No code writes it by its address, so it reads 0 unless a script writes a variable that
   was never bound;
2. the entry's `[varparent]` (`myvarparent_kachel` +0x5c, `myvarparent_obj` +0x60, resolved
   from the parent's ID when the map loads) gives the parent object; if that has a light
   group (`ampel` ≥ 0) and the entry has a string variable, the **first string variable,
   read as an integer, is the index of the light** (`StrToInt`, 0x77d86b → 0x42237c: text
   that is not a whole number raises an error and the lamp stays untied; a negative number
   is passed over, 0x77d879; the object reader names a string variable `nr_traffic_light`
   at 0x7b5aa1, *inferred* to be this one). The pointers become that light's `actphase` and
   `anforderung`, and the group's **`running` is set to true** (0x77d978). The index is
   range checked against the junction's lights (0x77d8be..0x77d8cf); where that error is
   caught was not traced, and the rewrite leaves such a lamp untied;
3. the object's script variables **`TrafficLightPhase`** and **`TrafficLightApproach`** are
   bound to the two pointers (0x77da17, 0x77da34 → 0x7f67f0 on the instance's `publicvars`
   +0x23c): from then on the script reads the light's memory directly, nothing is copied each
   frame.

So an object without a parent junction reads phase 0 (red) and approach 0, and **a junction
with a program but without a single lamp tied to it never runs**: its lights keep
`blockingphase` 3, which is "open" (§4.5), and its paths are never closed.

`TrafficLightPhase` is the raw phase number of the file, as a float; what the lamps do with it
is up to the script. The stock three-lamp script lights red for 0..5, yellow for 3..5 and
9..11, green for 6..8; `TrafficLightApproach` is 1.0 while the light is being requested
(§4.6), for "signal coming" lamps and the like.

### 4.4 The clock: `CalculateAmpeln` (0x688b04)

Called once a frame from `TProgMan.CalcMovingObjects` (0x700bc9, before the occupancy is
cleared), for every tile that is `loaded` (+0x38) and not `threadloading` (+0x3b), every group
with `running`:

1. `t = ampeltime + dt`. `dt` ([0x858bf4] → 0x8619b4) is the frame's real time in seconds
   (0x6f3c18: the frame's milliseconds / 1000; those are measured by the main loop and
   capped at 200, 0x82b2da..0x82b35e). When OMSI runs in edit mode (0x862f30) or in debug
   mode (0x862f39, "OMSI is working in debug mode", 0x838a1b) and a control of the main form
   (+0x6dc) is ticked, it is `ampeltime + 5 dt` (0x688bee..0x688c62); in the game proper
   neither flag is set. If `t > zyklus`, `t` = 0.
2. **Stops and jumps**, in file order. A stop is *reached* when the clock passes its time this
   frame (`ampeltime < stop.time ≤ t`; on the frame the clock wrapped: `t ≥ stop.time` or
   `ampeltime < stop.time`). A reached stop *fails* when
   `(Ampeln[stop.ampel].anforderung > 0.5) ≠ stop.ifAnf` (0x688efb, 0x688f51):

   | `ifAnf` | the clock passes when | otherwise |
   |---|---|---|
   | 1 | the light is being requested | fails |
   | 0 | the light is not being requested | fails |

   A failed `[traffic_light_jump]` sets `t` = `jumptime` and ends the scan (0x6891a4); a
   failed `[traffic_light_stop]` ends the scan with the clock **not advanced**: `ampeltime`
   keeps its value just before the stop's time, and the test is made again next frame. Stops
   after the failed one are not looked at.
3. Unless a stop held it, `ampeltime` = `t`.
4. For every light with phases (0x689290..0x6899c3): `actphase` = the phase whose span
   contains `ampeltime` (the durations summed from 0; the last phase when none does), then

   | `actphase` | `blockingphase` | Meaning (stock scripts) |
   |---|---|---|
   | < 3 | 0 | red |
   | 3 .. < 6 | 1 | red and yellow |
   | 6 .. < 9 | 3 | green |
   | 9 .. < 12 | 2 | yellow |
   | ≥ 12 | 3 | off |

   and the request is dropped when it is old: if `anforderung_frame + 8 < frame`,
   `anforderung` = 0 (0x689954..0x6899bb). Eight frames is the look-ahead throttle of random
   traffic (§1.6): a request lasts as long as somebody keeps making it. A light without a
   single phase is passed over whole (0x6892ed): it stays dark and open and keeps a request
   for good.

On a frame where `t` is not above `ampeltime` (the clock wrapped, or `dt` was 0) a stop counts
as reached when `t ≥ stop.time` or `ampeltime < stop.time` (0x688f64..0x689049).

The values inside a band (1, 2, 4, 5, 7, 8, 10, 11) mean the same to the traffic as the
band's first; they exist for scripts (a pedestrian lamp, a green arrow, green with yellow).

**The time base is the object's own clock**, counted in frame time from the moment its tile
was built, not the time of day. Two junctions with the same cycle are in step only if their
tiles were built in the same frame and neither has been held by a stop since; a tile that is
unloaded and loaded again starts its junctions at 0 again. **Nothing keeps neighbouring
junctions in step**, and nothing can: the format has no offset. A "green wave" in OMSI exists
only inside one object. **In pause the clocks stand still**: `CalcMovingObjects` passes over
the clock and everything after it down to 0x700ff1 while the pause flag [0x8599f8] is set
(0x700b9f, §2.3). `dt` itself is not zeroed.

Within a frame the order is: the clocks (0x700bc9), the vehicles with their look aheads
(0x700dd7 → 0x6ff9fc), then `RefreshBlockings` (0x700e4d). A look ahead therefore reads the
`blockiert` written the frame before, and its request reaches the light at the end of its own
frame.

### 4.5 From the light to the path: `blockiert`

`TPathGroup.RefreshBlockings` (0x710fbc, §1.5) runs for every object group each frame, later
in the frame than the clock (0x700e4d), so a change of phase reaches the paths in the same
frame. For a path with `ampelblocking`:

| `blockingphase` | `blockiert` | Light | The path is |
|---|---|---|---|
| 0 | 1 | red | closed |
| 1 | 3 | red and yellow | closed |
| 2 | 4 | yellow | closed |
| 3 | 0 | green, or off | open |
| — | 2 | never written by a light | closed even for a vehicle already on it |

All reads and writes of `blockiert` are 0x711022..0x711047 (this table), 0x71126b (the dead
`[blockpath]` code, §1.8), 0x611d57/0x611d79 (rail signals) and the tests in
`GetStreetConditions`. **Value 2 is tested (0x717648) but nothing writes it**, and 1, 3 and 4
are told apart nowhere: to the traffic a light has two states, closed and open.

### 4.6 Requests

A request is the path flag `anforderung` (+0x1a8), set in the look ahead and carried to the
light by `RefreshBlockings`:

- **Set** (block L, 0x717c5c..0x717c9a): for every path S the walk looks at, the vehicle's
  current one included and a closed one before the walk ends there, `S.anforderung` = true when
  S has a light and `d` < the light's `approachdist` (`d` = distance from the vehicle's front to
  the start of S, negative on the path it is on), **or when S's `typ` is 2 (a rail path),
  whatever the distance**.
- **Carried** (0x71104e..0x71107c): if the flag is set and the path has a light, the light's
  `anforderung` = 1.0 and `anforderung_frame` = the frame number; the flag is cleared.
- **Dropped** eight frames after the last time it was carried (§4.4).

Who asks: everything that runs the look ahead. That is AI cars and buses, pedestrians (a
footpath with a light is asked from `approachdist` away, at most the 10 m they look ahead) and
the player's vehicle, whose own look ahead runs every frame over 500 m (§3.6). The request
carries no identity: **there is no bus priority in the engine**. A bus gate or a tram priority
is a path only buses or trams use (a bus lane's own path, a rail path) with its own light,
a long `[approachdist]`, and stops and jumps on that light; any vehicle on that path asks.
Because a rail path asks at any distance, a tram or train asks every lit path within its look
ahead (1500 m for a rail vehicle, §1.6), which is how level crossings close in time.

A request does nothing by itself: it only decides the stops and jumps of §4.4 and shows in
`TrafficLightApproach`. A program without stops is a fixed cycle. The usual patterns:

| Program | Lines | Effect |
|---|---|---|
| rest in green until asked | `[traffic_light_stop]` on the side light, during the main green, flag 1 | the clock waits there until the side light is requested |
| skip a phase nobody wants | `[traffic_light_jump]` on that light at the phase's start, flag 1 | not requested: the clock jumps over it |
| hold while still asked | `[traffic_light_stop]` on a light during its own green, flag 0 | the clock waits as long as the requests keep coming |

### 4.7 What the traffic does

All of it is the closed-path test of the look ahead (block I 0x717619, block L 0x717a85,
§1.6); there is no other code that reads a light.

**Red, red and yellow, yellow (closed).** A path S with `blockiert` 1, 3 or 4 is closed for a
vehicle whose front has not yet reached its start (`d` > 0); once the front is on S it is open
for it. For the player's own look ahead (`veh_type` 0) it stays closed while the player is on
it. A closed path sets the free distance to `d` and `kolltype` to 2 and ends the walk
(0x717b35..0x717c3a; the vehicle's debug text becomes "Rote Ampel auf Pfad Nr. …"), so
nothing behind it is reserved (§1.6).

- **Where it stops**: the stop line is the start of the first path that carries the light.
  The pedals work on that free distance as on any other (§3.5): target speed
  `3.6 sqrt((d − 1) a)`, standing (`PAI_Stop`) when `d` < 2 m with a `kolltype` ≥ 1, so the
  front comes to rest between 1 and 2 m before the path's start.
- **Yellow** is red: a vehicle brakes for it at any distance and speed. One that cannot stop
  any more gets its front over the start of the path while braking, and from that frame the
  path is open to it and it drives on. There is no decision, no "too close to stop" rule and
  no memory of having passed on yellow.
- **Red and yellow** is red too: nobody starts before green.
- Random traffic looks ahead only every eighth frame (§1.6), so it reacts to a change up to
  seven frames late; the player's vehicle and timetable buses react the next frame.
- **Emergency vehicles** (`einsatzfahrzeug`, or pushed on by one) ignore the closed path and
  switch their siren value to 1.0 (0x717c46).
- A light **inside** a junction (a second lit path after the first) holds a vehicle like the
  first one: every lit path is tested on its own, whatever the vehicle passed before.
- A vehicle standing 200 s is removed (§2.5) whatever holds it; a program whose stop never
  lets a light go green loses its waiting vehicles that way.

**Green and off (open).** The path is simply not closed. **Green gives no right of way**: the
crossing check (block N, §1.6) runs on every open path exactly as at a junction without
lights, so a vehicle turning across the oncoming stream on green waits for it by the
reservation and indicator rules, and two streams that have green at the same time sort
themselves out by those rules. With the light **off** (phase ≥ 12, or a junction that never
runs, §4.3) the junction is an unsignalled one: reservations, `[rule]` priorities and the
indicator rule decide (§1.6). Nothing tells a vehicle that a light is off, and no lamp state
changes those rules.

**Pedestrians** run the same look ahead (0x62a857) as `veh_type` 2 (0x6268dd), so the same
rule holds them: a pedestrian stops before the start of a closed footpath and one already on
it walks on. After the call (0x62a85c..0x62a8c5) a pedestrian with a free distance under
0.15 m and `kolltype` 2 is set standing (+0x64c and +0x6a4 = 0, *inferred* to be its speed targets); the rest of
that code is the pedestrian part. Pedestrians request their light like vehicles (§4.6).

### 4.8 Where ClassicOMSI differs

ClassicOMSI's lights are `crates/omsi-sim/src/traffic/lights.rs` (the program and its clock)
and `crates/omsi-sim/src/ai_traffic/lights.rs` (requests, where a car stops). They were
already written against this code (the addresses in their comments are the other build's) and
agree on the phase bands, the closed rule (`light_holds`), yellow as red, the 10 m default
`[approachdist]` and rail paths asking at any distance.

| Topic | Omsi.exe | ClassicOMSI |
|---|---|---|
| Start of the clock | 0 when the object's tile is built; per object, never the time of day | from the time of day plus an offset (`TrafficLightController::start`), so equal cycles run in step |
| Other programs by time of day | none | `[traffic_light_time]`, a line of its own (`TimedProgram`) |
| A junction without lamps | never runs: all its paths open | runs |
| Stops | each stop judged on its own light, in file order; the first failure ends the scan | stops sharing time and jump are judged together (`stop_active`); no hold inside a red-and-yellow changeover (`hold_instant`) |
| Request | `d` < `approachdist`, or a rail path; lasts 8 frames after the last look ahead that made it | the same, plus anyone standing within 3 m of the line asks (`WAITING_AT_LINE`) |
| Lights inside the junction | every lit path holds | a light of the same object already passed, or of another approach, does not hold (`entry_light`, `SECOND_STOP_MIN_GAP`) |
| Reaction | every eighth frame for random traffic | every step |
| Green | no right of way: the crossing rules still apply | to be checked against the new crossing code (part 1) |
| Light off / dark | an unsignalled junction | `allows_go` (dark = go); the same in effect |
| Lamp variables | `TrafficLightPhase` / `TrafficLightApproach` bound by pointer to the parent junction's light; no parent = 0 | `light_vars`, `UNLINKED_PHASE` 0: the same |

For the rewrite: keep the program code, and decide deliberately on the rows where ClassicOMSI
left the original on purpose (clock from the time of day, time programs, `entry_light`,
`WAITING_AT_LINE`): each was added for a map that misbehaved, but with the original crossing
and reservation rules of §1.6 some of those cases may not arise any more. The stop line (the
start of the lit path, 1 to 2 m of margin from the pedal rule) and yellow as red should be
taken over as they are.

## 5. Timetable vehicles

A timetable vehicle (`veh_type` 1) is an ordinary AI road vehicle: it drives with the look
ahead, pedals and steering of part 3 and obeys lights and crossings like any other. What makes
it a bus is a handful of fields (`AI_Scheduled_*`) and four pieces of code:

- a thread that creates the vehicles of the tours running now (§5.2);
- `SetNewPath` (0x71dd78), which puts it on the path of its present track entry (§5.4);
- `TVehicleInst.CalculatePath` (0x616058), which keeps its place in the timetable (§5.5);
- the stop logic inside `TRoadVehicleInst.CalculatePAI` (§5.6, §5.7).

Globals: the timetable `TTimeTableMan` at [0x858ED4] (a second pointer at [0x8614E8]), the
stations `TStationMan` at [0x859594], the main vehicle list [0x858D28] (the player's vehicles
and the timetable vehicles), a temporary list [0x858A08] for vehicles being made, the time of
day in seconds [0x858B50] (a `Single`), the date as a day number [0x859820], the simulation
clock in ms [0x859EC8].

### 5.1 The timetable in memory

`TTimeTableMan` (VMT 0x72686c): `Tracks` +0x08, `Trips` +0x0c, `BusstopList` +0x10,
`StnLinks` +0x14, `Lines` +0x18, `RVFiles` +0x20.

| Record | Fields used here |
|---|---|
| `TTTTrack` (0x10) | `TrackEntrys` +0x08: `array of TTTTrackEntry`; `laenge` +0x0c |
| `TTTTrackEntry` (0x28) | `IDCode` +0x00 and `PathIndexOnObject` +0x04 (the path as saved), `PathIndex: TPathID` +0x08 (resolved), `dist` +0x14 (metres from the start of the track) |
| `TTTTrip` (0x28) | `target` +0x08, `linie` +0x0c, `trainrev` +0x10, `profiles` +0x14, `busstops` +0x18, `Trackindex` +0x20 (−1: the trip runs on station links), `StnLinkList` +0x24 (per stop, the station links leaving it) |
| `TTTBusstop` (0x40) | `IDCode_real` +0x10, `index` +0x14 (the station), `pathindex` +0x24, `trackentry` +0x2c, `x_path` +0x34 (the stop's lateral place on its path), `dist_relpath` +0x38, `dist` +0x3c (metres from the start of the trip) |
| `TTTProfile` (0x14) | `time_all` +0x04 (the trip's running time), `stop_times` +0x08: `array of TTTStopTime`, `TrackEntryTime` +0x0c, `servicetrip` +0x10 |
| `TTTStopTime` (0x0c) | `arr_time` +0x00, `dep_time` +0x04 (seconds from the trip's start), `arr_time_man` +0x08 and `dep_time_man` +0x09 (the time was given in the file), `stopping` +0x0a (`[profile_otherstopping]` of the trip file, §5.6) |
| `TTTStnLink` (0x44) | `TrackEntrys` +0x00, `laenge` +0x04, `x_path_start` +0x10, `x_path_end` +0x14, `busstop_start_trackentry` +0x30, `busstop_end_trackentry` +0x34, `visible` +0x40 |
| `TTTLine` (0x10) | `userallowed` +0x04, `priority` +0x05 (`[priority]`), `tours` +0x08 |
| `TTTTour` (0x30) | `aigroup` +0x04, `aitype` +0x08, `aigroupindex` +0x0c, `vehicle_nr_reservation` +0x10, `vehicle_indizes` +0x14, `hasNormalVeh` +0x18, `TagErledigt` +0x1c, `validOn` +0x20 (`Mon`..`Sun`, `Hol` +0x27, `Hols` +0x28, `NoHols` +0x29), `invalide` +0x2a, `entrys` +0x2c |
| `TTTTourEntry` (0x18) | `TripIndex` +0x04, `Profile` +0x08, `StartTime` +0x0c, `EndTime` +0x10 (seconds of the start day), `SmoothTrans` +0x14 |

A trip follows either one **track** (`Trackindex` ≥ 0: a list of paths from its first to its
last stop and beyond) or a chain of **station links** (`TTTStnLink`: the paths from one stop to
the next). `RefreshAllLines` (0x736d8c) resolves the tours: `EndTime` = `StartTime` +
the profile's `time_all`, and `SmoothTrans` = `HaveSmoothTrans(this trip, next trip)`
(0x73686c): for track trips the last track entry of one is the same path as the first of the
next; for station link trips the last stop of one is the first stop of the next
(`IDCode_real`). **A smooth transition means the next trip starts where this one ends.** An
entry is compared with the one after it; **the last entry of a tour never has the flag**
(0x73799b).

**Stop times.** `RefreshProfile` (0x734374) fills in the stops the trip file gives no time
for. Every stop is first looked at between two anchors: behind it the nearest stop, itself
included, with a time from the file (none: the trip's start, distance 0 at time 0), ahead of
it the nearest such stop, itself included (none: the end of the track, `laenge`, or for a
station link trip the last stop's `dist`, at `time_all`). An anchor with both times counts
with the later one looking back and the earlier one looking ahead (0x7342fc). `t` is the
straight line between the anchors at the stop's `dist` (0x7f0aa0: the mean when both anchors
lie at the same distance; not clamped). Then: both times from the file, kept; arrival only,
`dep_time` = max(arrival, `t`); departure only, `arr_time` = min(departure, `t`); neither,
both are `t`.

The vehicle's fields (`TVehicleInst`): `AI_Scheduled_Info_Valid` +0x65c, `_Line` +0x660,
`_Tour` +0x664, `_TourEntry` +0x668, `_Trip` +0x66c, `_amplifyer` +0x670, `_StartDay` +0x678,
`_Profile` +0x67c, `_NextBusstop` +0x680, `_PrevBusstop` +0x684, `_NextBusstopDist` +0x688,
`_NextBusstopDist_Min` +0x68c, `_NextBusstopRelHDG` +0x690, `_NextBusstopTime` +0x698
(departure), `_NextBusstopArrTime` +0x69c, `_NextBusstop_TimeToDepart` +0x6a4,
`_NextBusstopIndex` +0x6a8 (station), `_NextBusstopIDCode` +0x6b0,
`_aussetzen_before_Tourentry` +0x6b4, `_aussetzen_betriebsfahrt` +0x6b8, `_NewTerminusSet`
+0x6c0, `_AtStation` +0x6c4. In its `TPathInfo`: `track` +0xf0, `trackEntry` +0xf4, `stnlink`
+0xf8, `next_stnlink` +0xfc, `SetPosOnNearTile` +0xd5, `PrevVisible_logical` +0x56.
`AI_Scheduled_Info_Valid_Act` (0x6154d4) sets `Info_Valid` when line, tour, tour entry, trip,
next stop, track and track entry are all inside their arrays; the next stop and the track
entry may be one beyond the last.

Time lookups, all with `now = (date − StartDay) × 86400 + time`:

- `GetTourEntryAtTime` (0x73a804): the last entry whose `StartTime` ≤ `now`.
- `GetTrackEntryAtTime` (0x73b038): the distance run is `laenge / time_all × (now −
  StartTime)`, **the whole track at one even speed, whatever the stop times say**; the result is
  the entry before the first whose `dist` exceeds it. When none does, that is **from the
  start of the last entry on**, it is the last entry when the tour entry has a smooth
  transition and one beyond the last when not: by the clock the last path of a track is
  already past its end.
- `GetNextBusstopFromTime` (0x73a8d8): the first stop whose `dep_time` + 1 s is later than
  `now − StartTime`; when every stop has gone, the last stop if the tour entry has a smooth
  transition, one beyond the last when not.
- `GetStnLinkEntryAtTime` (0x73ab6c), for station link trips, gives the next stop, the
  station link and the entry on it. The next stop is `GetNextBusstopFromTime` (beyond the last
  stop: no link, −1). The link is **the first link** of `StnLinkList` for the stop before it
  (for stop 0, of stop 0, entry 0); a stop with no link gives −1. Between two stops the
  vehicle runs the link at one even speed: distance = link length (`TTTStnLink` +0x04) /
  (`arr_time` of the next stop − `dep_time` of the previous) × (`now` − `StartTime` −
  that `dep_time`), and the entry is the one before the first whose `dist` exceeds it. From
  the arrival time on (or when arrival is not after the previous departure) it is the link's
  `busstop_end_trackentry`, or its last entry when that is not set.
- `GetBusstopTime(.., busstop, departure)` (0x73b578): `StartTime` + the stop's `dep_time` or
  `arr_time`; for the **departure of the last stop of an entry with a smooth transition it is
  the `StartTime` of the next entry**.

### 5.2 Creating them: the thread

`TThreadCheckMissingScheduledAIVehicles.Execute` (0x6fdfd0; the thread is started by
`InitializeScheduledAI` 0x70d160 through 0x6fe4a0) loops for as long as the map is open. Each
pass goes through every line and tour and makes a vehicle for the first tour that passes all
of these (0x6fe0aa..0x6fe385):

| Test | Where |
|---|---|
| the line's `priority` ≤ the option `[AIPriorityScheduled]` ([0x859004]) | 0x6fe0c1 |
| the tour is not `invalide` | 0x6fe132 |
| the main list holds fewer vehicles than `[AIMaxCountScheduled]` ([0x859030]) | 0x6fe13d |
| the tour has no vehicle yet (`hasNormalVeh`: a vehicle of the main list, AI or the player's, with this line and tour that is not an `amplifyer`; `RefreshAllVehicleIndizes` 0x738048) | 0x6fe185 |
| `CheckTourActualValid(line, tour, 0, raum = true)` < 2 | 0x6fe19a |
| `TagErledigt` < the start day (below) | 0x6fe1f7 |
| the tour has an `aitype` and an `aigroupindex` (≥ 0) | 0x6fe28c, 0x6fe2c7 |

**`CheckTourActualValid` (0x73bd04)** answers 0 when `time` lies between the `StartTime` of the
tour's first entry and the `EndTime` of its last, 1 when `time + 86400` does (a tour of
yesterday still running after midnight), 4 otherwise; the start day is today minus that
answer. 2 is added when the start day's weekday is not ticked in `validOn` (on a holiday,
[0x8589E0], only `Hol` counts), and when the school holiday flag [0x8597C0] does not match
`Hols` / `NoHols`. With `raum` ("space") it then looks at **where the vehicle would be now**:
the tour entry at this time, its trip, and the track entry from `GetTrackEntryAtTime` (for a
station link trip the link leaving the previous stop, which must be `visible`). The answer
becomes 5 unless the tile of that path is `loaded` (`TMapKachel` +0x38) and not being loaded
(`threadloading` +0x3b) (0x73c3e8..0x73c494).

So **a tour gets its vehicle once it has begun, at no lead time, and only while the place
where the vehicle should be at this moment lies on a loaded tile**. A tour whose bus is
elsewhere on the map has no vehicle at all; it is made when the player's loaded tiles reach
the bus's timetable position, or the timetable position reaches them. Nothing looks at what
the player can see.

The vehicle is made with `PlaceRandomBus(aityp, group, line, tour, startday, scheduled =
true, _typ = −1, instantcopy = false, thread = true, TTtime)` (0x708f8c), a wrapper that calls
`MakeVehicle` (§2.4, `Scheduled` = true) into the temporary list under `CS_MakeVehicle`.
One vehicle per pass: the thread then sets `readyToCopy` and suspends itself; with nothing
to make it sleeps 500 ms (0x6fe40d). While a situation is loading ([0x858E88] > 0,
`initializing`) a pass makes every missing vehicle at once.

**`TProgMan.AddMissingScheduledAIVehicles` (0x6fdbcc)**, each frame from `Translate`
(0x6f513a), is the main thread's half: when the thread is suspended with `readyToCopy`, it
creates the driver (0x6fdb9c), drops the path of any new vehicle whose tile is no longer
loaded (0x6fdd47), moves the temporary list into the main list (0x74a240), calls
`RefreshAllVehicleIndizes` and `RefreshAllTagErledigt` and resumes the thread. During loading
it waits for the thread instead (`isbuscreating`, +0x41; the same flag holds back the emission
of random traffic, §2.3).

**`TagErledigt`** ("day done"; `RefreshAllTagErledigt` 0x737ec4, callback 0x737e34): the
latest `StartDay` of any vehicle that has been on the tour. A tour that has had its vehicle
for a start day **is never given another for that day**, whatever became of the first.
`ResetAllTagErledigt` (0x737dac) is called when the timetable is initialised.

**After the clock is set** (0x70d160, called right after `SetTime` at 0x6449e8, 0x676ad2,
0x6e3ad5, 0x70dfdd and 0x7576af; it logs "Reset Passengers...", "Initialize Scheduled AI..."
and "Refresh All Vehicle Indices..."): every stop of `TStationMan` gives its waiting people
back (`RemovePassenger`, §6.5) and is no longer active (0x61ee44, 0x61c030), then for every vehicle
of the main list that is not deleted, has `veh_type` 1 and a `PAI` (callback 0x70d0f4):
`AI_Scheduled_Initialize(time)` (§5.3) puts it where its tour is at the new time, and it is
deleted (0x703c8c) if its `AI_Scheduled_Info_Valid` is then false. With the map's flag
[[0x859d94]+0x28]+0xc set, every such vehicle is deleted without that. Then
`ResetAllTagErledigt`, `RefreshAllVehicleIndizes`, `RefreshAllTagErledigt`, the flag is
cleared and the thread that makes the missing vehicles is started (0x6fe4a0). Random
traffic is not touched.

### 5.3 Which vehicle and number

`MakeVehicle` with no file name and `grouphof` = the tour's `aigroupindex` (0x70a43a..0x70a56e)
calls `AILists_Refresh(group)` and `TTimeTableMan.GetAIListVehAndNumberIndex(number_index,
group, line, tour)` (0x73d538):

- if the tour has a `vehicle_nr_reservation` and the AI group is a `fixedlist` (a depot group
  with numbered vehicles, §2.4), the type and number whose `num` equals the reservation
  (0x73d6bb..0x73d753);
- otherwise `AILists_RandomVeh` (§2.4): a type drawn by the counts of the group, and for a
  depot group one of its unused numbers. A number counts as used while a vehicle of either
  list carries it or the timetable reserves it (`IsNumberReserved` 0x73c71c).

So the vehicle comes from the AI list group named in the tour (`aigroup`), by reservation or
by weighted draw. The tour's `aitype` is passed on as `typ`; its one use in `MakeVehicle`
(0x70aec7) is a log message. The line file has `[newtour]`, `[addtrip]`, `[userallowed]`,
`[priority]` (`LoadLine` 0x72bc3c).

**Reservations** come from the vehicle assignment files (`LoadRVFile` 0x72c938: `[valid]`,
`[line]`, `[onlytypes]`, `[types_prefered]`, `[number_tour]`; records `TRVFile`, `TRVNumTour`,
`TRVTypesLine`). `[onlytypes]` and `[types_prefered]` fill the same list of vehicle files
(lower case) of the line; they differ only in the `propability` stored with it: 1 for
`[onlytypes]`, the number read for `[types_prefered]`. `RefreshReservations` (0x73ce54) goes
through every file whose `[valid]` dates include today and whose line exists:

1. each `[number_tour]` (number, tour name): a tour that has no reservation yet gets the
   number, unless "group:number" is in the list of numbers not to reserve (`noRVnumbers`);
2. then every tour of the line still without one: skipped when `Random` > `propability`;
   otherwise the free numbers of its AI group whose vehicle file is in the line's list are
   collected, and one is drawn with `Random(count)`.

So the type lists never narrow the weighted draw itself: they only make reservations, and a
reservation counts only in a depot group (`fixedlist`).

`MakeVehicle` then sets, for a `Scheduled` vehicle: `veh_type` 1, `PAI` on, `PAI_Mode` 2
(driving), `_Line`, `_Tour`, `_StartDay` (0x70ac9a, 0x70b62a), and calls
**`AI_Scheduled_Initialize(time)`** (0x7e6f88, from 0x70a240): `_TourEntry` =
`GetTourEntryAtTime`, its trip and profile, the train turned round if the trip's `trainrev`
asks for it, `track` and `trackEntry` = `GetTrackEntryAtTime` (or the station link and its
entry), `_NextBusstop` = the first stop whose `trackentry` ≥ `trackEntry` (0x7e73c0),
`_AtStation` = −1, the stop distances 1 000 000, then `SetNewPath`, the destination display
(`target`, `linie`), `Info_Valid_Act` and `Refresh_SetPosOnNearTile`. **The vehicle starts in
the middle of its tour, on the path where the timetable has it now.**

After the clock was set, a vehicle with `AI_Scheduled_Info_Valid` that is no rail vehicle (`vehtype`
other than 2) is left where it is, with its mode and its stop, when the tour entry, the link and
the track entry come out as they were (0x7e71de..0x7e7292, 0x7e7362..0x7e73ba); so is one on
station links that stands (`_AtStation` 1) at the last stop of the entry before.

### 5.4 On and off the map: `SetNewPath` for `veh_type` 1

A timetable vehicle is either on a path or it has none (`path.kachel` = −1). Without a path
it is not moved and not `visible_logical` (the move clears the flag first, 0x612edd): it
exists only as a place in the timetable. Each frame `TMovingMapObjInst.CalculatePath`
(0x612eec) calls `SetNewPath` for a leading vehicle without a path. For `veh_type` 1
(0x71e1e6..0x71e4cb, then 0x71e6dd..0x71ee61):

1. The path is that of `Tracks[track].TrackEntrys[trackEntry]` (or of the station link's
   entry, which must be `visible`); an index out of range gives no path.
2. **If that path's tile is a near tile** (`isnearkachel`, the 3 × 3 tiles round the player,
   §2.2) the vehicle gets no path, unless `SetPosOnNearTile` is set, or it was
   `visible_logical` in the frame before (`PrevVisible_logical`) (0x71e3fd..0x71e42e; a third
   exception, the integer [0x8614E4] > 0, is never written anywhere).
3. `SetPosOnNearTile` is copied and cleared. The tile must be `loaded` and not
   `threadloading`, else no path.
4. Position: lateral `startOffsetX`, `veloc` 0, and **the start of the path**: `pathPos.z` 0
   driving along it, or its length driving against it. For a two-way path the direction is
   the one in which the next track entry lies among the path's links (0x71e6f9..). On the last
   entry of its track (and not the first) it is the one away from the entry before: against
   the path when that entry is among the path's `next` links (0x71e867..0x71e9a4).
5. Unless `SetPosOnNearTile` was set: for every vehicle of the main list and of the random
   list that is `visible_logical`, if its distance to the new position is less than its own
   `radius` + 2 × the new vehicle's `radius`, the path is taken away again (callback 0x71dc9c).
   Rail vehicles on the same path are first shifted clear of each other (callback 0x71dafc,
   §8.6).
6. `SetSoll` = 5.

**`Refresh_SetPosOnNearTile` (0x616c74)** sets the flag when the vehicle is at the very
beginning of a trip that does not continue smoothly from the one before: `trackEntry` = 0,
`_NextBusstop` ≤ 1, and it is the tour's first entry or `HaveSmoothTrans` of the previous
entry is false. It is called by `AI_Scheduled_Initialize` (after its own `SetNewPath`) and at
every change of tour entry (§5.5).

So a timetable vehicle **appears at the start of a path, standing, on a loaded tile outside
the 3 × 3 tiles round the player, clear of other vehicles**; only the start of a trip may put
it inside the 3 × 3 tiles, and then without the clearance test. It loses its path when its
tile is unloaded (§2.5) or when it runs off the end of its track (§5.5); the rule that takes
random traffic off outside the near tiles exempts it (`CheckPath`, §2.5).

**Which tiles are loaded.** The tile thread (`TThreadTileLoadAndRefresh.Execute` 0x77c0f8,
woken by `SetNewCenterkachel` 0x782e5c when the player's tile changes) loads every tile whose
offset from the centre tile is at most `R` in x and in y (0x77c210..0x77c250), and
`CheckKachelUnloading` (0x77d1d4) unloads those more than `R + 1` away in either. `R`
(0x77bb38) is **max(2, the current number of neighbour tiles)** (`TMap.FDynTileIst` +0x1c;
the whole map with `loadAllKacheln`). That number is the tile option, and
`Dyn_Tile_Reduce_SetSoll` (0x7a6724) lowers it by one (not below 1) when the frame time is
above 1000 / [0x8589DC] ms and raises it by one (not above [0x859458]) when it is below
1000 / [0x859588] ms *(inferred: the minimum and target frame rates and the maximum tile
count of the options; the names were not looked up)*. So **timetable vehicles live on a square
of at least 5 × 5 tiles round the player, of which the inner 3 × 3 is closed to new
arrivals**: they come in on the outer ring, one or more tiles away, and drive in. A tile
counts once it is `loaded` and no longer `threadloading`.

### 5.5 Following the track and keeping the timetable

**At forks** `SwitchPath` (0x71f23b..0x71f50c) takes the link that leads to the path of the
next entry (`trackEntry + 1`) of its station link or track and stores it as the choice; a
link that is not in the list gives no choice. **Where a path has one link only, the vehicle
takes it whatever its list says** (0x720604; `trackEntry` moves on only if that path is the
next entry). Whenever the move finds no way on, the list used up or no link fitting it, **the
path becomes −1 and `trackEntry` goes up by one** (0x71f4ed, 0x7203be). So a vehicle past the
last entry of its track drives on, still at its last entry, for as long as the road does not
fork, and loses its path at the next fork or dead end, one past the end. The look ahead does
the same on its copy (block S, §3) and the scheduled lane change steps `trackEntry` where the
list moves to the neighbouring lane (§3.8). A vehicle never looks for its track: it is on it
from the start and can only leave it at its end.

**`TVehicleInst.CalculatePath` (0x616058)**, after the move, for `veh_type` 1 with valid
data:

1. **Without a path** (0x61608c..0x616248): `trackEntry` = max(itself,
   `GetTrackEntryAtTime(now)`), and `_NextBusstop` moves on to the first stop at or beyond it;
   for station link trips the link, entry and stop from `GetStnLinkEntryAtTime`. **A vehicle
   off the map advances along its track by the clock**, and `SetNewPath` tries its new place
   every frame.
2. A 10 s timer after each change of stop refreshes the stop display (0x61624d).
3. **Change of tour entry** (0x61629b..0x616890). The next entry is `_TourEntry + 1`, or **0
   after the last** (0x616453). It is taken:
   - at once, when the vehicle is on a path at the last track entry, has passed all its stops
     (`_NextBusstop` beyond the last) and the entry has a smooth transition (0x6162d8..0x61636a,
     0x616541); on a path at the last track entry otherwise, never;
   - for a station link trip: when `_NextBusstop` is the last stop or beyond (and, on a path,
     the transition is smooth) and `now` ≥ the next entry's `StartTime` (0x6163a9..0x616502);
   - when `trackEntry` is past the end of the track, or at the last entry without a path:
     when `now` lies between the next entry's `StartTime` and `EndTime` (0x61654e..0x616604).

   Because the entry after the last is the first, **a vehicle on a tour of one trip that is
   past the end of its track while that trip still runs by the clock starts the trip again**:
   it is put back at the start of the track, late (with `SetPosOnNearTile`, §5.4). That
   happens to a vehicle that ran off its track before the trip's `EndTime`, and to every
   vehicle without a path when the clock reaches the last track entry (§5.1). It is removed
   (§5.8) only when it is past the end after `EndTime`. On a tour of several trips the first
   entry is long over by then and the vehicle is removed. A station link vehicle without a
   path on the last entry of its tour goes back to the first entry as soon as the clock has
   it bound for its last stop.

   The change (0x61660a..0x616890): `_TourEntry`, `_Trip`, `_Profile`, `_NextBusstop` 0,
   `_PrevBusstop` −1, the train reversed if `trainrev` differs, the first station link,
   `track` and `trackEntry` 0, the new destination and line, `Info_Valid_Act`, `SetDepTime`,
   `Refresh_SetPosOnNearTile`.
4. **Passing a stop's place** (0x616895..0x61698b, track trips): once `trackEntry` is beyond
   the next stop's `trackentry`, `_NextBusstop` moves on.

`AI_Scheduled_SetDepTime` (0x616bac) stores the next stop's departure and arrival times and
the previous stop's departure, and its station index, code and name
(`GetBusstopIndex` 0x73b330). `TStationMan.StationsSearchBus` (callback 0x61f64c) gives each
bus, each frame, `_NextBusstopDist` = **the straight distance from the vehicle to the
station object** and `_NextBusstopRelHDG` = the stop's heading minus the vehicle's.
`AI_Scheduled_Delay` (+0x6bc, written at 0x7d765c) is for scripts and displays; nothing in the
AI reads it.

### 5.6 Approaching a stop (driving, `PAI_Mode` 2)

`CalculatePAI` first works out (0x7d9826..0x7d9a39):

- `TimeToDepart` = `_NextBusstopTime` − `now`;
- `NoScheduledSpurwechsel` = the vehicle is on the path of its next stop (0x7d9437);
- **`holds`** (ebp−0x165), "this stop is held to the timetable": the data are valid, the
  vehicle is not being taken out of service (§5.9), and one of: it is not `visible_logical`;
  it is at the last stop of an entry with a smooth transition; the stop's `stopping` ≥ 3.

The stop block (0x7da64b..0x7db2c6) runs after the look ahead. `stopping` is the stop's mode
in the profile, as the code uses it: **0** stop on demand, **1** always stop, **2** never
stop, **3** keep the departure time, **4** always stop and keep the departure time *(the names
are inferred from these uses; the values are the file's)*.

1. `stopping` 2: no stop.
2. `_NextBusstopDist` += the vehicle file's `AI_brake_stoppointoffset` (rail: minus the file's
   value at +0xd4, not identified). While the stop's heading is within 1.57 rad (90°) of the
   vehicle's, `_NextBusstopDist_Min` = the least distance seen so far (0x7da7ac).
3. `D` = the station's `Anschmiegdist` (`TStationInst` +0x7c, 30 m when unknown;
   `GetAnschmiegdist` 0x61e1ac). **`mustStop`**:
   - true while `Dist_Min` > max(50, `D`): the decision falls at that distance from the stop;
   - `stopping` 1 or 4;
   - `holds` and more than **120 s** early (`time + 120 < departure`, 0x7da9e7);
   - `stopping` ≥ 3 and more than **20 s** early (0x7daae1);
   - the first or the last stop of the trip (0x7dab39);
   - a passenger: some human with state 5 whose vehicle is this train, or some human with
     state 1, 2 or 3 whose station is this stop (`THumanBeing` +0x6c5 state, +0x6b4 vehicle,
     +0x6bc station; 0x7dab8f..0x7daca5; *inferred:* 5 riding and wanting out, 1–3 waiting or
     walking to the stop).
4. **Not stopping** (0x7dacad): `AI_SetNextBusstop` at once (track trips; station link trips
   when the vehicle is on the link's `busstop_end_trackentry`, or its last entry). A bus that
   is early and has no one to pick up or set down drives through.
5. **Stopping** (0x7dadc8):
   - the target speed is capped at `3.6 × sqrt(ai_stdbrems × max(0, Dist_Min))` km/h (rail: at
     least 1 km/h), the braking curve of §3.5 onto the stop point;
   - once `Dist_Min` < `D` and the headings agree, `PAI_approaching_busstop` (+0x878) is set
     and the lateral target becomes the stop's `x_path` moved inward by the vehicle file's
     value at +0xcc less 0.3 m (*inferred:* half the body's width, so the side stands 0.3 m
     over the stop's line), mirrored for left-hand traffic and for a path driven against
     (0x7dafdb..0x7db0f1); rail keeps its lateral place;
   - while approaching, **the right indicator is on and the left one off** (`blinker` = 3,
     0x7db548..0x7db5ca; right also on left-hand maps, as read), and the steering takes the
     lateral error and the target heading directly (0x7dc11d, 0x7dcabd; summarised).
6. **Arrived** (0x7db108..0x7db1ca), one of:
   - `Dist_Min` < **5 m**;
   - `Dist_Min` < 0.9 × `D`, the lateral place within 2 m of the target, `freedist` ≤ 5 m and
     `PAI_Stop` set: **standing behind something inside the stop's reach counts as arrived.**

   Then `PAI_Mode` = 1, `PAI_Timer` = the clock, `_AtStation` = 1, and the script variable
   named by `var_AI_station_side` (`TRoadVehicle` +0x51c) gets the station's `side`
   (`GetSide` 0x61e11c), as the map has it. (0x7db245..0x7db2c5 makes it 1 − `side` for a car
   that stands turned round in its train, or on a left-hand map, but only when the *index* of
   that script variable is 1 or less: none of the stock trains, whose own lists come first.)
   In a train only the leading car gets both; the others open their doors by the control
   cables (`[control_cable_front]`, `[control_cable_back]`), which Omsi.exe runs for every
   vehicle, the AI's too (0x7d4148, 0x7d4270). A plug's `L` meets the other plug's `R`, so a
   car that stands turned round opens the platform's side as well. `_AtStation` is copied to
   the other cars (0x61567c) only when the train goes on to its next stop.

The stop point is thus the station object itself (the stop cube), reached to within 5 m less
the vehicle's `AI_brake_stoppointoffset`. There is no bay logic and no test for a free berth:
a second bus stops behind the first by the ordinary free distance of §3.4 and, if it is within
0.9 × `Anschmiegdist` of the cube and in line with it, serves the stop from there.

### 5.7 Standing at a stop (`PAI_Mode` 1)

Each frame (0x7d9abb..0x7da268): the look ahead still runs and still reserves (§3.6), the
target speed is 0, and a road vehicle **indicates to the kerb**: right, or left on a
left-hand map (`blinker` 3 / 2, 0x7d9d2e); rail none. `_AtStation` (`AI_Scheduled_AtStation`
to the vehicle's script) is the door signal: 1 doors open, −1 close them, 0 closed. The code
writes 1 and −1; **the 0 that lets the vehicle go is written by the vehicle's script.** The
field is the script variable itself: when the vehicle is made, the variable named
`AI_Scheduled_AtStation` in its script (index kept in the vehicle type at +0x1f4, looked up
at 0x7eb4bc) is bound to the address of +0x6c4 (0x7d12d5, binder 0x7f67d4), like the other
`AI_*` variables next to it. The stock door scripts open the doors while it is 1 and the
speed is below a limit, close them while it is −1, and store 0 once the doors are shut and
the stop brake is off (`door.osc`, section "AI-Ablauf"). A vehicle whose script never stores
0 never leaves its stop; a script with no doors must store it itself (the stock AI lorry
script does).

- `smoothNext` (ebp−0x168): at the last track entry of an entry with a smooth transition that
  is not the tour's last. `willReverse` (ebp−0x169): that, for a rail vehicle whose next trip
  has the other `trainrev`.
- **Engine**: off (`AI_Engine` −1) when `holds`, the vehicle has stood more than **6 s** and
  either `willReverse` or the departure is more than **60 s** away (0x7d9da3). On again when
  the departure is within **20 s** (rail **120 s**) and it will not reverse (0x7d9e4c); at
  the same moment, with `smoothNext`, the destination and line of the next trip are shown
  (`_NewTerminusSet`). In driving mode it is set on every frame (`AI_Engine` 1, 0x7db53b), so a bus that moves
  up in the queue starts its engine again.
- **`timeUp`** (ebp−0x166), all of: not (`holds` and `TimeToDepart` ≥ 0); more than **10 s**
  since it stopped (`PAI_Timer` + 10000 < clock); and for rail, not a closed signal within
  200 m (`kolltype` 2, `freedist` ≤ 200).
- **`moveUp`** (ebp−0x167), road vehicles: `freedist` > 5 m and `Dist_Min` ≥ 5 m: it stopped
  short of the stop point and the way ahead has cleared.
- While `_AtStation` > 0 and (`timeUp` or `moveUp`): if the vehicle is `visible_logical`, look
  for a human still using it (state 5 with one of the train's vehicles, or state 3 with this
  stop and one of the train's vehicles; 0x7da0e7..0x7da1ea); if there is none,
  `_AtStation` = −1.
- When `_AtStation` = 0: `PAI_Mode` = 2. If `timeUp`, `AI_SetNextBusstop` (the stop is done);
  after a mere `moveUp` the stop stays the next one and the vehicle drives up to it and stops
  again. A vehicle marked to leave service becomes `veh_type` 2 here (0x7da261).

**So the wait at a stop is**: at least 10 s; until nobody is getting on or off; and, only for
a stop that is held to the timetable (`stopping` ≥ 3, the last stop before a smooth
transition, any stop while the bus is out of sight), until the departure time. At an ordinary
stop an early bus leaves early and a late bus gains nothing but the missing wait: there is no
speeding up, no skipping, no other reaction to delay. The stuck-vehicle rules of §2.5 do not
apply: `PAI_waittime` only counts for `veh_type` 2 (0x7dbae3), so a timetable vehicle is never
removed for standing and never stops reserving.

**`AI_SetNextBusstop` (0x615b80)**: `_PrevBusstop` = the stop (unless `stopping` 2),
`_NextBusstop` + 1, `SetDepTime`, distances back to 1 000 000. On station links, if the stop
has a link leaving it (the last stop has none: nothing changes, 0x615c8c), it switches to the
first such link, finds the entry that is the present path (the last one, if several), and
failing that the entry whose path the vehicle stands on by position (`GetPosRelPath`), moving
the vehicle onto it; if none fits, the path becomes −1 (0x615ce5..0x61601a).

Leaving, the vehicle is in driving mode with its lateral target back on the lane; the
indicator is whatever the look ahead gives (§3.1: left while its reference point is right of
its lane, and the path's own `blinker`). There is no test for traffic coming from behind other
than the look ahead's own.

### 5.8 The end of a trip and of a tour

| Case | What happens |
|---|---|
| Next trip starts where this one ends (smooth transition) | The bus stops at the last stop (always a stop), which is held to the timetable with departure = the next trip's `StartTime` (§5.1). **It stands there until then, however long**, engine off after 6 s if more than 60 s remain, the new destination shown 20 s before. Leaving, it counts its last stop as done and the tour entry changes at once (§5.5); it drives on along the new track from the same path |
| Next trip starts elsewhere (track trips) | After the last stop the bus drives on to the end of its track list, where it **loses its path and is gone from the map** (§5.5). It waits unseen; when `now` enters the next entry's `StartTime`..`EndTime` the entry changes and `SetNewPath` puts it at the start of the first path of the new track, with `SetPosOnNearTile` (§5.4): in the player's tiles too, and without the clearance test |
| End of the tour | `KillNotNeededBuses` (below) |

Within a frame `CalculatePAI` (0x7d9398) is called from `TRoadVehicleInst.CalculatePath`
(0x7df2c6), which later calls `TVehicleInst.CalculatePath` (0x7df6bc): a vehicle that loses
its path or finishes its stops in the move has its change of tour entry looked at in the same
call, before `KillNotNeededBuses` sees it.

**`TProgMan.KillNotNeededBuses` (0x6fe6f8)**, every frame (main loop 0x82ad74), runs the
callback 0x6fe4d8 over the main list, then packs it and refreshes the tours' vehicle lists. A
vehicle is removed (`DeleteReservation` 0x73c85c, `KillVeh`) when:

- it was told to leave service (`_aussetzen_before_Tourentry` ≥ 0) and has no path; or
- it is `veh_type` 1 with valid data, on the **last entry of its tour**, and either its
  `trackEntry` is past the end of its track (it has run off the track's end), or it is a
  station link trip with all stops done, or it is at the last track entry with all stops done
  and a smooth transition flag (0x6fe526..0x6fe6b4); or
- it is path-bound (`pathfixed` +0x2de), has no valid timetable data and no path.

Nothing asks whether the player sees it. A track tour's last bus has already left the map at
the end of its track when it is removed; a station link tour's bus is removed in the frame
after it leaves its last stop.

### 5.9 Out of service, and the player

- **The player takes a tour that an AI bus is driving** (the timetable dialog, 0x67fe97..
  0x67ff96, warning `WN_SetTT_Aussetzen`): that bus gets `_aussetzen_before_Tourentry` = the
  entry the player starts with. From the moment its own `_TourEntry` reaches that number
  (0x7d9334) it shows the depot destination of its vehicle file and sets
  `_aussetzen_betriebsfahrt` (0x7da5a0), no stop is held to the timetable, and at its next
  stop (passed or left) it becomes `veh_type` 2 (0x7dacc8, 0x7da261): random traffic, which
  goes where its lane leads, is taken off its path outside the near tiles (§2.5) and is then
  removed by the first rule above.
- **The player hands the bus to the AI** (`TProgMan.VehicleCPU` 0x70d910): only on a path. If
  the bus has a valid timetable and its path is one of the track entries at or before the next
  stop's, `trackEntry` is set to it and, after a confirmation, the bus becomes `veh_type` 1,
  `PAI` on, `PAI_Mode` 1, `_AtStation` −1, path-bound: it carries on as a timetable bus.
  Otherwise (`WN_ReallyGiveAwayServiceTrip`) it shows the depot destination and drives as
  `veh_type` 2. Taking it back (the same command with `PAI` on) clears `PAI`, `AI_Engine` and
  `_AtStation` on every part of the train (0x70d8c8).
  The depot destination is the `[servicetrip]` of the vehicle's present hof file (the entry
  +0x7c8 of the vehicle file's list +0x5e4, its text +0x0c; empty without one,
  0x7da5a8..0x7da5d5). In both cases the line is set empty with it (0x7da62a, 0x70dc4f):
  `SetLineTo` gets no text (0x7e6f08) and the sign shows no line number.
- The player's own bus counts for `hasNormalVeh` when it has a timetable (`veh_type` ≤ 1, same
  line and tour), so no AI bus is made for the player's tour.
- **`[AIPriorityScheduled]`** is read in one place: the thread skips every line whose
  `priority` is above it (§5.2). It changes which lines get AI buses, nothing else.

### 5.10 Trains and trams

Rail vehicles (`vehtype` 2) use the same code with these differences, all noted above: no
lateral target and no indicator at stops; the stop distance correction; a minimum of 1 km/h
on the approach; a closed signal within 200 m keeps them at the platform; the engine comes on
120 s before departure; a trip with the other `trainrev` reverses the train
(`ReverseTrain` 0x613b48) and switches the engine off for the wait; `SetNewPath` shifts rail
vehicles on the same path clear of each other; they are not taken off outside the near tiles
either (§2.5). Their look-ahead distance is 1500 m (§3.6).

### 5.11 Where ClassicOMSI differs

ClassicOMSI's timetable buses are `crates/omsi-sim/src/ai_traffic/bus_service.rs` and
`berths.rs` (the stop), `crates/omsi-sim/src/timetable_run/` (tours and times) and
`crates/omsi-app/src/traffic/` (creation). The comparison is by behaviour and by the named
constants; the code was not read line by line.

| Topic | Omsi.exe | ClassicOMSI |
|---|---|---|
| When a tour gets its bus | once the tour has begun and the bus's timetable position is on a loaded tile; one bus per tour and start day | its own dispatch (`timetable_run/sim/dispatch.rs`), with a layover limit `TOUR_LAYOVER_MAX` 30 min |
| Where it appears | at the start of the path of its present track entry, standing; not inside the 3 × 3 tiles except at the start of a trip; clear of other vehicles by their radii | out of sight, by its own rules |
| Position in the tour | track length / running time × time since the trip began (even speed, stops ignored) | not compared |
| Off the map | a bus without a path keeps advancing by the clock and is put back when its place is loaded and allowed | dormant cars (part 2) |
| Stop point | within 5 m (less `AI_brake_stoppointoffset`) of the station object, straight distance, heading within 90° | docking to a berth (`DOCK_LONG` 0.5 m, `DOCK_LAT` 0.25 m), bays (`BAY_REACH` 30 m) |
| Lateral place | the stop's `x_path`, 0.3 m of the body over it; from `Anschmiegdist` on | the pull into the bay, timed lateral moves (part 3) |
| A stop already occupied | stops behind by the free distance; serves the stop from there if within 0.9 × `Anschmiegdist`, in line and blocked within 5 m; moves up when 5 m are free | berths and queues (`QUEUE_STANDOFF`, `SERVE_QUEUED_REACH` 25 m, `SERVE_BEHIND_REACH` 40 m), going round a standing bus |
| Whether to stop | by `stopping` (0 on demand, 1 always, 2 never, 3 timed, 4 always and timed), first and last stop, 120 s / 20 s early, a passenger for the stop or aboard | `SKIP_DECIDE` 50 m, `EARLY_STOP_SHORT` 20 s |
| Dwell | ≥ 10 s, nobody boarding or alighting, and the departure time only at held stops | `REBOARD_MIN` 10 s, `CLOSE_MIN`/`CLOSE_MAX`, `HOLD_MAX` 60 s, `DOORS_GIVE_UP` 45 s, leaving up to `EARLY_LEAVE` 20 s early |
| Engine | off after 6 s when > 60 s remain, on 20 s (rail 120 s) before | `ENGINE_OFF_AFTER` 6, `ENGINE_OFF_WAIT` 60, `ENGINE_ON_BEFORE` 20: the same |
| Doors | `AI_Scheduled_AtStation` 1 / −1 from the program, 0 from the script | driven by the service |
| Indicator | right on the approach; to the kerb while standing; leaving, only what the look ahead gives | blinker and pull-out rules (`PULL_OUT_BEHIND` 25 m and others) |
| Late or stuck | no reaction; never removed, never stops reserving | `PHANTOM_WAIT` 90 s and the give-up rules of part 2 |
| End of a trip, next starts at the same stop | stands at the stop until the next trip's start, however long | `LAYOVER_WAIT` 1800 s, `LAYOVER_BOARDING` 45 s |
| End of a trip, next starts elsewhere | leaves the map at the end of its track, reappears at the start of the next track at the start time | drives or is carried to the next start (`DRIVE_UP_*`, `transit.rs`) |
| End of the tour | removed at once, seen or not | not compared |
| Route | the track or station link list, lane changes only where the list steps sideways (§3.8) | its own route and the lateral planner |

**The Rathaus Spandau case.** Omsi.exe does the same: with a smooth transition the bus keeps
the last stop until the next trip's start time, engine off, and every bus behind it queues,
since nothing overtakes (§3.9). The differences that matter there are in what the queue does:
the buses behind serve the stop from where they stand when they are within 0.9 ×
`Anschmiegdist`, then wait in driving mode; and a tour whose next trip starts on another path
does not stand at all but leaves the map. Whether the five minutes seen in ClassicOMSI were a
smooth transition of the map's timetable or ClassicOMSI's own layover rule was not checked
against the Spandau files.

For the rewrite: take over §5.2 (the tests and one bus per tour and day), §5.4 (placement and
its two exceptions), §5.5 (the clock-driven advance off the map, the three ways a tour entry
changes), the `mustStop` and arrival rules of §5.6, the dwell of §5.7 and the removal rules of
§5.8 as they are, and keep the door protocol of §5.7: the service sets the variable to 1 and
−1 and waits for the script's 0. Still open: the vehicle assignment file and the two
vehicle-file values at +0xcc and +0xd4.

## 6. Pedestrians and passengers

People walking the pavements, people waiting at a stop and people riding a bus are the same
objects in three states. Omsi.exe makes a fixed number of them when the map is loaded and
never makes or frees one afterwards: a stop that wants a passenger takes somebody out of that
pool, and a passenger who has got off is a pedestrian again. The code is
`THumanBeingInst` (0x625808..0x62f374), `TStationInst` and `TStationMan`
(0x619ad4..0x621940), and for the footpaths the same `SetNewPath`, `GetStreetConditions`,
`CheckPath` and `SwitchPath` the vehicles use (§1.7, §2.5, §3.7).

Each frame `TProgMan.CalcMovingObjects` calls `THumanBeingInst.Calculate` (0x62a750) for
every human (0x6ffdcf; the drivers' list at 0x6fffd6), then
`TStationMan.StationsSearchBus` (0x61f9ec, at 0x701288) and `TStationMan.Calculate`
(0x61fc40, at 0x701efe).

### 6.1 The objects

**`THumanBeing`** (VMT 0x62370c) is the figure's file (`.hum`: `age`, `height`, the joints,
the walk animation values). **`THumanBeingInst`** (VMT 0x623a68, size 0x6d4, a
`TMovingMapObjInst` like a vehicle, so it has the same `TPathInfo` at +0x2e0 and
`traffictype` at +0x3f4) is one person:

| Offset | Field | Meaning |
|---|---|---|
| +0x5b4 / +0x5b8 | `freedist`, `kolltype` | results of the look ahead (§6.4) |
| +0x5bc | `renderme` | drawn this frame (§6.10) |
| +0x5bd | `target` | the point walked to in the target modes (§6.9) |
| +0x5cc..+0x5d2 | `target_x_min`, `_active`, `_on_z`, `_inv` | keeps the person outside the bus's side until level with the door (§6.7) |
| +0x5d8 | `targetMat` | the frame the target is given in (the stop's or the bus's matrix) |
| +0x5dc..+0x5e8 | `PathManager`, `PathPointTarget`, `PathPointNext`, `ActPathPoint` | the walk along the bus's own path points (`paths.cfg`) |
| +0x5ec | `WaitBeforeEnd` | stop 0.7 m short of the target (a shut door) |
| +0x5ef | `InWorld` | false while aboard: position relative to the bus |
| +0x5f0 | `WayToGo` | km still to ride (§6.8) |
| +0x5f4 / +0x5f8 | `Target_Station`, `Target_Station_Termini_Index` | the stop to get off at (a name), and its entry in the origin stop's `Termini` |
| +0x5fc..+0x604 | `Pre_Target_Station`, `_reached`, `Dist_Pre_Target_Stn` | the stop before it and the distance between the two |
| +0x60c | `EnterBusAt` | the bus's `kmcounter` when boarding |
| +0x610 / +0x614 | `SeatNrBus`, `BusPartOffset` | the place reserved in the bus, and in which vehicle of the train |
| +0x618 | `SeatNrStn` | the waiting place taken at the stop |
| +0x61c..+0x629 | `Tickettype`, `Ticketindex`, `Ticket_soll`, `Ticket_gegeben`, `Ticket_badchange`, `Ticket_ready` | the ticket (§6.8) |
| +0x62c..+0x634 | `fahrt_bew`, `fahrt_mecker`, `fahrt_mecker_grenzwerte` | the rating of the ride and the complaint level |
| +0x640 | `myEntryExit` | index of the entry or exit used |
| +0x644 | `lastMovedDist` | metres moved this frame |
| +0x64c | `State` | 0 standing, 1 walking, 2 sitting (bound to the figure's script) |
| +0x650 / +0x654 | `timer`, `dist_timer` | a countdown in seconds; a countdown in metres walked |
| +0x69c..+0x6ac | `soll_hdg`, `soll_speed`, `act_speed`, `act_hdg`, `mymaxspeed` | walking |
| +0x6b4 / +0x6b8 | `myBus`, `myBusCode` | the bus and its `IDCode`; `CheckMyBus` (0x62a308) drops a bus whose ID changed |
| +0x6bc / +0x6c0 | `myStation`, `myStationIDCode` | the stop they count for |
| +0x6c4 | `AIMode` | how they move (below) |
| +0x6c5 | `AIModeEx` | what they are doing (below) |
| +0x6c6 | `AISubMode` | the step of the ticket (§6.8) |
| +0x6c7 / +0x6c8 | `KollisionState`, `KollisionFreeSide` | §6.9 |

**`THumanAIModeEx`** (+0x6c5), set by `SetAIModeEx` (0x62e4dc), which also prepares the
state:

| Value | Name | What `SetAIModeEx` does on entry |
|---|---|---|
| 0 | `THAME_DoNothing` | nothing |
| 1 | `THAME_WaitingForBus` | `AIMode` 0, placed exactly on the waiting place; `State` 2 on a sitting place (seat flag bit 0), else 0 (0x62eb12) |
| 2 | `THAME_WalkingToBusPre` | gives the waiting place back; target = the stop's `gotopoint`; `AIMode` 1 (0x62ec1e) |
| 3 | `THAME_WalkingToBus` | gives the waiting place back; target = the nearest entry of the bus (0x625c48); `AIMode` 1 (0x62ecd1) |
| 4 | `THAME_WalkingInBusToPlace` | becomes a child of the bus (`InWorld` false, position converted), `EnterBusAt` = `kmcounter`, joins the bus's path points at the nearest one, `AIMode` 5; target by ticket (§6.8) (0x62ed40) |
| 5 | `THAME_WalkingInBusToExit` | trigger `int_haltewunsch` on the bus, stands at the path point nearest the seat, `FindeAusgang`, `exitsReq[exit]` = 1, gives the seat back, `AIMode` 5 (0x62efd5) |
| 6 | `THAME_WalkingToBusstop` | `WayToGo` = 1 + 19 × Random (km); takes a random free waiting place; target = that place; `AIMode` 1 (0x62e547) |
| 7 | `THAME_SittingInBus` | `AIMode` 0, placed on the reserved place, `State` 2 or 0 by the seat's flag (0x62ee62) |
| 8 | `THAME_WalkStreet` | `AIMode` 8, `State` 1, `InWorld` true, `myBus` nil (0x62f0bc) |
| 9 | `THAME_DrivingBus` | the driver figure (`SetAsBusDriver` 0x6267ec; second list [0x859E58]); only copies the bus's matrix (0x62d2fe) |

**`THumanAIMode`** (+0x6c4): 0 `Stop`, 1 `WalkToTarget`, 2 `WaitBeforeTarget`,
3 `AtTarget`, 4 `TooFar` (tested at 0x62be29 and 0x62bf44, never written), 5
`WalkToPathTarget`, 6 `WaitOnPath`, 7 `AtPathTarget`, 8 `WalkStreet`, 9 `Stand` (turn on the
spot).

**`THumanAISubMode`** (+0x6c6): 0 `none`, 1 `waitForStamper`, 2 `stamp`, 3
`waitForTicketBuy`, 4 `waitForGeldabwurf`, 5 `waitForTicketAndChange`, 6
`waitForTakingTicket`, 7 `waitForChange`, 8 `finishedBuyingTicket`.
**`THumanKollision`** (+0x6c7): 0 `THK_Free`, 1 `THK_TooClose`, 2
`THK_TooCloseFrontFront`, 3 `THK_TooCloseFront`, 4 `THK_TooCloseInside` (never written).

**`TStationInst`** (VMT 0x6181d4, size 0xbc) is one bus stop: `index` +0x0c, `name` +0x14,
`IDCode` +0x18, `kachel` +0x1c, `prev_active` / `active` +0x24 / +0x25, `refreshtimer`
+0x28, `passcount_soll` +0x30, `passcount_real` +0x34, `randomfactor` +0x38, `position`
+0x3c, `gotopoint` +0x48, `mykachelpnt` +0x68, `Preset_Einsteiger_Max/Min` +0x70/+0x74,
`Preset_Aussteiger` +0x78, `Anschmiegdist` +0x7c, `nextBusses` +0x80 (`TNextBuses = (index,
near)`), `passengerobjects` +0x84, `passcabin_allseats` +0x98 (`TSeat`), `mypaxpath` +0x9c,
`side` +0xa4, `firstrun` +0xa5, `seatOccupancy` +0xa8, `Termini` +0xac (`TStationTermini =
(target, pretarget, pretargetdist, termini: array of string)`), `Aussteiger` +0xb0
(`TStationAussteiger = (target, probability, departure)`), `ArrList` +0xb4
(`TStationArrList = (tourentry, shorttimefactor, timediff, departure, veh_index)`). The
stops are kept by `TStationMan` (VMT 0x618aec, global [0x859594], `FStations` +0x28).

On the vehicle: `seatOccupancy` +0x6d0, `PassCabin_useAlsoNextVeh/PrevVeh` +0x6d4/+0x6d5,
`humans_count` +0x6d8, `entriesOpen` +0x6dc, `exitsOpen` +0x6e0, `entriesReq` +0x6e4,
`exitsReq` +0x6e8 (arrays of Single, one per entry or exit, eight of each at most, bound at
0x7d14cc..0x7d182d to the vehicle script's variables **`PAX_Entry<N>_Open`,
`PAX_Exit<N>_Open`, `PAX_Entry<N>_Req` and `PAX_Exit<N>_Req`**, N = 0..7; a trailer binds to
the leading vehicle's script, with its own index offset), `mystation` +0x7a0, `mystations`
+0x7a4, `ticket_passenger` +0x7a8, `target_index_int` +0x7b8, `target_int_string` +0x7bc,
`target_int_string_passOff` +0x7c0, `betriebsfahrt` +0x7c4, `all_get_off` +0x7c5,
`RL_ExitReq` (+0x4e8 of the leading vehicle). The vehicle type's **`TPassengerCabin`**
(`TRoadVehicle` +0x190, VMT 0x5cdfe4) holds `Seats` (+0x04, `TSeat = (position, rotation,
flag, height, …)`), `Entries` (+0x08), `EntriesProp` (+0x0c, `(noticketsale, withbutton)`),
`Exits` (+0x10), `Stamper` (+0x14), `TicketSale` (+0x28) and `LinkToOtherVehicle` (+0x7c);
`TRoadVehicle.PathManager` (+0x250) holds the vehicle's path points.

### 6.2 The pool

`TProgMan.SetAIVehicles` (0x709350), at map load, sets the length of the human list
([0x858CD8]) to **`AIMaxCountRandom[1]`** and makes that many `THumanBeingInst`
(0x7093cb..0x7094d3), each from a file drawn at random from `TMap.humans` (+0x19c, the map's
`humans.txt`; `Random(count)`), and calls `SetWalkOnStreet` (0x6268c8) on each:
`myStation` −1, `veh_type` 2, `path.kachel` −1, `SetAIModeEx(8)`. So everybody starts as a
pedestrian without a path, which means not drawn and not anywhere (§6.3).

`THumanBeingInst.Create` (0x625808) gives each: `traffictype` 1 (footpaths); the box
`x_L` −0.35, `x_R` 0.35, `z_B` −0.25, `z_F` 0.25; **`mymaxspeed` = 1.1 ± 0.2 m/s**, uniform
in 0.9..1.3 (0x625ade, kept for life); a random colour scheme; the complaint thresholds.

That number is all the people there are: pedestrians, people at stops and passengers
together. There is no other cap and no creation or deletion while the map runs. Two rules
share the pool out:

- **At most half of it walks the pavements.** Each frame 0x6fed40 counts the people in mode
  8 that have a path into [0x858BCC]; 0x6246ec returns `count < AIMaxCountRandom[1] / 2`,
  and only then does somebody without a path get one (§6.3).
- **A stop takes whom it needs** (§6.5): first people who are in mode 8, later only people
  who are not being drawn.

### 6.3 Onto a footpath and off it

**Getting a path** (0x62a7d2..0x62a81a). A person in `AIMode` 8 whose `path.kachel` is < 0,
while fewer than half the pool walk, calls
`SetNewPath(PathInfo, typ = 1, onlyStartPnts = false, PathSollwerte)` and sets `dist_timer`
to 0. The move (`TMovingMapObjInst.CalculatePath` 0x612ec0, called at 0x62ac43 with the same
"fewer than half" test as its argument) makes the same call. For `veh_type` 2
(0x71de59..0x71e1d7, then 0x71e58f..0x71e6dd and 0x71ec69..0x71eebf):

1. The parameter `onlyStartPnts` is overwritten on entry (0x71dd9f) with
   `AISum[uvg] = 0`: true when no tile has just become near (§2.2; `AISum` is summed over
   road paths only, 0x720f74, and a person's `uvg` is 0 *(inferred: the human code never
   writes it)*).
2. **No new near tile:** a path drawn uniformly from `PathStarts[1]` (`Random(count)`,
   0x71df00): the footpaths' starts, which are the upstream ends of the footpath network
   inside the 3 × 3 near tiles (§2.2: where a footpath comes in from a tile that is not
   near, and after a dead end). No starts → no path.
3. **Just after the centre tile changed:** a footpath without crossings on one of the tiles
   that just became near, drawn by its `AIDens` (0x7208b0 with `typ` 1; the draw's range is
   the road sum `AISum`, so when the footpaths' own sum is smaller the last candidate takes
   the rest).
4. The path is refused when its path line already carries its share:
   `count[uvg] ≥ act_trafficdensity_passenger × min(line AIDens, path AIDens)`
   (0x71dfb0..0x71e0e4; `TMap` +0x10c, the passenger density curve
   `func_trafficdensity_passenger` at the present time, is the factor for every `typ` but 0).
   For a path start it is also refused while the line's last placement is less than
   `1000 × line length / (14 × that share)` ms ago (0x71e0e8..0x71e16b), the emission gap
   of §2.3 applied to the line; a successful placement stamps the line's time.
5. Position: lateral **`startOffsetX + (2R − 1) × (width − 0.35) / 2`**, a random place
   across the path (0x71e5ae..0x71e5cc; `PathSollwerte.x` gets the same value); speed 0;
   along the path the **start**: 0 walking with the path, its length walking against it,
   and for a path start 1 m in (or half the path when it is shorter than 2 m)
   (0x71ec69..0x71ed3c). A random point along the path is computed for case 3 (0x71e62b)
   but overwritten by this. Direction: the path's own for a one-way path; for a two-way
   path away from the end that has no links, else at random (0x71e66e..0x71e6d9).
6. As for a timetable bus (§5.4 step 5): if a `visible_logical` vehicle of the main or the
   random list is nearer than its `radius` + 2 × the person's, the path is taken away
   again (callback 0x71dc9c).

Nothing looks at where the player is or looks: people appear at the footpath starts on the
edge of the 3 × 3 tiles, and on the three tiles that have just come into it. The one other
way onto a footpath is getting off a bus (§6.8), which does not ask the count.

**Losing the path** (`path.kachel` = −1):

| Case | Where |
|---|---|
| The footpath ends and is one-way: no `next` (or no `previous`, walking against it) | `SwitchPath` 0x7202f9..0x7203c1 (§2.5) |
| Its path lies on a tile that is no longer near | `CheckPath` 0x720865 (§2.5) |
| Its tile is unloaded | `TMapKachel.Unload` 0x791e40 |
| It walks a one-way path the wrong way | 0x612f30..0x612f78 (§2.5) |
| It is run over | §6.10 |

**A two-way footpath that ends turns the person round** instead (0x72035c: `typ` 1,
`reverse` 2, not `nopingpong`): they walk back along the same path.

A person in mode 8 without a path is not drawn (`renderme` false, 0x62ba16) and does
nothing; they are the reserve the stops and step 2 draw from. Nobody is removed for being
seen or unseen, for standing still or for any time limit.

### 6.4 Walking a footpath (`AIMode` 8, 0x62a7d2..0x62adb6)

Each frame:

1. **Look ahead**: `GetStreetConditions` (0x62a857) with `maxDist` 10 m, `setblinker`
   false, `reservepaths` true, `ped` true, `_kurven_a_max` 3.0; results in `freedist` and
   `kolltype`. As `veh_type` 2 it runs every eighth frame (§1.6). What it sees for a
   pedestrian: a closed footpath ahead (red light), a crossing path somebody else has
   reserved (§1.7), and bodies on its own path **going its own way** ahead (§3.4). People
   coming the other way on the same path are not seen at all.
2. **Speed** (0x62a85c..0x62a927):
   - `freedist` < 0.15 m and `kolltype` > 0 and `dist_timer` ≤ 0: `soll_speed` = 0; for
     `kolltype` 2 (closed path) also `act_speed` = 0 and `State` = 0 (stands at once);
     otherwise `State` stays 1 (the walk animation goes on while the speed runs down).
   - otherwise `soll_speed` = `mymaxspeed`, `State` = 1. (A virtual call on the object at
     [0x8593A8] +0x70c multiplies it by 5 when it returns true; not traced, *inferred:*
     a time-lapse switch.)
   - `act_speed` moves toward `soll_speed` by at most 5 m/s² × dt;
     `lastMovedDist` = `act_speed` × dt.
3. **Across the path** (0x62aa4b..0x62ab3e): `soll_hdg` = clamp(`PathSollwerte.x` −
   `pathPos.x`, −1, 1) × the global at [0x85952C] / 4 (*inferred* to be π, so π/4),
   negated walking against the path: the heading relative to the path leans up to 45°
   toward the target offset, in proportion to the error in metres. `PathSollwerte.x` is the
   random offset given at placement (§6.3 step 5); at a change of path `SwitchPath` keeps
   it relative to the new path's `startOffsetX` (0x720752..0x72076c). **So each person
   keeps the lateral place they were given, for the whole walk**: there is no keep-right
   rule and no stepping aside *(the look ahead was not searched for writes to the target in
   the `ped` case)*.
4. **Turning**: `act_hdg` follows `soll_hdg` at no more than dt/150 ms rad (6.7 rad/s)
   (0x62ab63..0x62ac2e).
5. **Move**: `CalculatePath` advances `pathPos` and calls `CheckPath`; the way at a fork is
   the `veh_type` 2 rule of §3.7 (the link whose path line is emptiest, else random).
6. **Height** (0x62ac55..0x62adb6): the body is put on the surface of the path's parent, a
   spline (0x7c41e0) or an object whose file has `[surface]` (`TComplObj` +0x157, set at
   0x7b6948; 0x5f92c8): a ray is cast down the parent's mesh from 3 m over the person, in
   the parent's frame, and the person's height is lowered by the distance found less those
   3 m. The mesh is the parent's own (0x7c41e0 for a spline, 0x5f92c8 for an object), never
   the ground under it: a pavement spline laid up the stairs of a footbridge carries its
   people at its own height. On the path of an object
   without `[surface]` the height of the path stays *(what a ray that hits nothing returns
   was not read)*.

Pedestrians therefore queue behind a slower or standing one ahead (no overtaking), walk
through each other when they meet head on, wait at a red light and at a reserved crossing,
and never leave their path. The 10 m in `dist_timer` after getting off a bus (§6.8) switch
the stopping rule off for the first ten metres.

### 6.5 A stop and its people

**The stop.** `TStationMan.InitStation` (0x620108) reads the stop object's text fields
(`TFileObject` +0x4c): [0] the name, [1] and [2] the boarding presets
(`Preset_Einsteiger_Max`, default 1.0, and `_Min`, default 0; 0x6204a5..0x6204c0 then
stores the mean of two of these values back, *which one was not resolved*), [3]
`Preset_Aussteiger` (not below 0), [4] `Anschmiegdist` (default 30 m), [5] `side`
(default 0). `gotopoint` is (±1, 0, 1) m in the stop's frame, the sign by `side` and
`TMap.LHT` (0x62098f..0x620a27): a metre to the kerb side and a metre along *(axes
inferred)*.

**Waiting places: `FindPassengerPositions` (0x620cbc).** Every object on the stop's tile
and its eight neighbours whose type has a passenger cabin (`TComplMapObj` +0x190: shelters,
benches, platform pieces with a cabin file) and whose position in the stop's frame lies
within 10 m ahead of the stop and max(`Anschmiegdist`, 10) m behind it, and within 10 m to
the stop's side only (`side`, mirrored for left-hand traffic), becomes one of the stop's
`passengerobjects`; `RefreshMyPassengerCabin` (0x61c6b4) collects their seats into
`passcabin_allseats`. **The waiting places are the seat entries of those objects' cabin
files** (sitting or standing by the seat's flag), and their number is the most a stop can
hold. A stop with no such object gets nobody (0x61be06). `GetRandomFreeSeat` (0x61c988)
draws a free one at random and marks it taken.

**The stop's footpath: `FindPaxPath` (0x621174)** stores in `mypaxpath` a path of `typ` 1;
people who get off are put on it (§6.8). It looks at every footpath of the stop's tile and
its eight neighbours. With the stop's position in the path's frame (`x` across, from the
path's `startOffsetX`; `z` along), the distance is |x|, and beyond an end of the path no
less than the overshoot along it. A path qualifies by the side it lies on. With `w` the
path's width and `ax` the stop's right axis along the path's x:

- `side` 2: `x` < w/2 − 0.5 or `x` > 0.5 − w/2;
- else, with k = (`side` = 0) xor `TMap.LHT`: for k true, (`ax` > 0 and `x` < w/2 − 0.5) or
  (`ax` < 0 and `x` > 0.5 − w/2), which is the path lying to the stop's right or under it;
  for k false the same with the signs of `ax` swapped, the path to the stop's left.

The qualifying path with the least distance is taken (the first on a tie); with none
`mypaxpath` is −1 and a line is logged.

**How many: the station update (0x61c044, each frame for each stop).**

1. `active` = not in the editor ([0x859530]) and the stop's tile is the centre tile or one
   of its eight neighbours (0x61c05e..0x61c0b1): the same 3 × 3 area as the traffic.
2. When it becomes active it draws its `randomfactor` = 1 + (2R − 1) × (Max − Min) /
   (Max + Min) (0x61c11e..0x61c19b; no spread when Max is 0).
3. `passcount_soll` = Trunc of

       F × (Max + Min)/2 × randomfactor × AIPassFactor/100 × act_trafficdensity_passenger

   (0x61c213..0x61c292), where `AIPassFactor` is the option at [0x859c1c] (the passenger
   factor, a percentage) and `act_trafficdensity_passenger` (`TMap` +0x10c) the map's
   passenger density curve at the present time. `F` is 1 on a map without timetable lines
   ([0x859380], set at 0x6e622d when the line list is empty); otherwise
   **`F` = min(1, Σ `ArrList[i].shorttimefactor`)**, below. The result is capped at the
   number of waiting places (0x61c2de).
4. `passcount_real` = the number of people whose `myStation` is this stop, whatever they
   are doing: waiting, walking to the bus, or already aboard a bus that has not yet left
   the stop's range (§6.8, release).
5. On the frame it becomes active, `AddMissingPassenger(onlyone = false)` (0x61bdf4) fills
   it at once. Afterwards, once `refreshtimer` (ms, running while active) exceeds
   **10 000 + 5000 × Random** (drawn anew each frame, 0x61c2fe), it adds **one person per
   frame** until `real` = `soll`, and only then restarts the timer.
6. When it stops being active, `RemovePassenger` (0x61bf30): everybody of this stop in
   mode 1 or 6 gives the place back and `SetWalkOnStreet` (back to the pool, not drawn);
   the occupancy is cleared.

**Whom it takes (`AddMissingPassenger`).** It runs through the human list in order and
takes, while `real` < `soll`:

- on the stop's very first run (`firstrun`): anybody in mode 8, walking in view or not;
- afterwards: only people with `renderme` false who are in mode 8, or have no bus, or whose
  bus is not the player's (index ≠ [0x8595F4]). That includes people sitting in an AI bus
  on a tile that is not being drawn: they vanish from that bus.

Each is handed to `SetHumanWaitAtMe` (0x61bb58) → `SetWaitForBus` (0x6260f4): any place
held before is given back, `myStation` set, a random free waiting place taken, **the person
put on that place at once** (position and rotation from the seat, in the object's frame),
`myBus` nil, `SetAIModeEx(6)` and, being there already, mode 1 on the next frame. The
tile of the waiting object must be loaded. Nobody walks up to a stop to wait: people
waiting appear in place.

**When: the arrivals list (0x61a118, from the update while active, and for all stops from
`InitializeScheduledAI` 0x70d1bf).** `FTourEntrys` (+0x04, `TTourEntry = (line, tour,
entry, busstop, time)`, built by `RefreshSchedule` 0x61fb34 → 0x61cbc8 when the timetable
or the map changes) lists every call of every tour at this stop: for every tour that is not
`invalide`, every entry and every stop of its trip whose `IDCode_real` is the stop's and
whose `stopping` is not 2, with `time` = the entry's `StartTime` + the stop's departure.
For each call whose tour is valid today (`CheckTourActualValid` with its third argument
900: **the tour counts from 15 min before the `StartTime` of its first entry**, 0x73bde5),
with `timediff` = its time − now (−86400 for a tour of the day before):

    shorttimefactor = clamp(min(line through (900 s, 0) and (240 s, 1),
                                line through (−2400 s, 0) and (−1200 s, 1)), 0, 1)

(0x61a914..0x61aa01, helper 0x7f0aa0). By the clock a call counts fully from 4 min before
its time until 20 min after, fading in from 15 min before and out until 40 min after. Calls
with factor 0 are listed only when due within the next hour (the constant at 0x61b994 was
not read back). **A call the tour's vehicle has done is left out** (0x61a55c..0x61a6f0):

- when no vehicle of the main list is on the tour (`vehicle_indizes` empty), a call whose
  time has passed (`timediff` < 0);
- otherwise, for each vehicle on the tour (but one whose `_aussetzen_before_Tourentry` is
  its `_TourEntry`), a call of an entry before the vehicle's `_TourEntry`, or of that entry
  and a stop before its `_NextBusstop`.

The list is sorted by `timediff`. So on a map with a timetable **a stop has people only
while some bus is due there, at most 15 min ahead**, and the number grows as the time comes
near; two buses due together do not add beyond 1. The 20 and 40 min after the time are for a
bus running late: its call counts until it has served the stop.

**Where to: `Aussteiger`** (0x61ac15..0x61b426). For every listed call and every later stop
of that trip, a weight

    Preset_Aussteiger of that stop (TTBusstop +0x20) × shorttimefactor of the call
      × clamp(line through (100 s, 0) and (1000 s, 1) at the ride time to that stop, 0, 1)

The trip's file gives `Preset_Aussteiger`: the fourth number after the tile of a `[station]`
(0x7294d4..0x729980 stores the four at +0x34, +0x3c, +0x38 and +0x20). A
trip of `[station_typ2]` takes it from the stop's entry in `Busstops.cfg`, the fourth value
(+0x14, copied at 0x733cff..0x733d35), so a stop counts whether its tile is loaded or not.

and the weights are normalised to sum 1. `SetHumanWaitAtMe` draws the destination from that
list (0x61bb85..0x61bc62): `Target_Station` = the stop's name and `SollDeparture` = the
call's departure; when the draw runs past the list the person has no destination. The
stop's `Termini` then give, for that destination, the index
`Target_Station_Termini_Index`, the stop before it (`Pre_Target_Station`) and the distance
(0x61bca6..0x61bde6).

**`Termini`** is built with the calls (0x61cbc8). For each call, every later stop `k` of
its trip is a destination, named by that stop's name; when the call is the trip's last
stop and the tour entry has `SmoothTrans`, the stops of the next entry's trip are taken
instead, from its first, and the call's time becomes that entry's `StartTime`. A
destination met for the first time gets `pretarget` = the name of stop `k − 1` and
`pretargetdist` = the trip distance between the two (for `k` = 0 the calling stop's own
name and the distance of stop 0). Its `termini` list then takes, without repeats, **the
trip's terminus text (`target`) and the names of every stop of the trip from `k` to its
end**: a bus takes somebody there when it shows the trip's terminus, the destination itself
or any stop beyond it on that trip.

### 6.6 Which bus

**`StationsSearchBus` (0x61f9ec), each frame.** Every vehicle first gets `mystation` −1,
`mystations` empty and `all_get_off` false (0x61f2b0). Then for every stop and every
vehicle (0x61f2e8), with `d` the distance from the train's leading vehicle to the stop:

1. In range when `d` < **60 m** for a vehicle that is not `pathfixed`, or `d` < **30 m**
   for one that is (0x61f365..0x61f39e).
2. The stop is appended to the vehicle's `mystations`. `sameDir` = the bus's and the stop's
   headings agree (dot product of their axes > 0). With `sameDir` the stop becomes the
   vehicle's `mystation`.
3. If the train is on a service run (`betriebsfahrt`) or the stop's name equals its
   `target_int_string`: `all_get_off` = true, and it is **not** offered to the people
   waiting.
4. Otherwise, with `sameDir`, the stop lists it in `nextBusses` with `near` = its offset
   from the stop is under 2 m on one axis and under max(`Anschmiegdist` − 5, 0) m on the
   other (0x61f578..0x61f62e; *inferred:* across and along the stop).

A second pass per vehicle (0x61f64c) writes the distances the bus AI uses (§5.6) and sets
`all_get_off` when the vehicle is within 30 m of the stop it is heading for and that stop's
name is its `target_int_string_passOff`.
`target_int_string_passOff` is `target_int_string` up to its first `#`, written whenever
`target_int_string` changes (0x7d71e1..0x7d7287).

**The bus's destination.** `TRoadVehicleInst.Calculate` (0x7d704c..0x7d7289) each frame:
`target_index_int` = Trunc of the bound script variable (+0x7b4); `betriebsfahrt` = true and
`target_int_string` empty unless that index is a terminus of the vehicle's present hof file
whose "all exit" flag (+0x14 of the entry) is clear, in which case `betriebsfahrt` = false
and `target_int_string` = that terminus's stop name (+0x08). **The destination shown on the
bus is what the people read**, for AI buses and for the player alike: with no valid
terminus set, or one marked as a service run, nobody boards and everybody aboard gets off
at the next stop in range.

**`TStationInst.GetnextBus` (0x61c3ec)**, asked by each waiting person:

- a person without a destination (index −1): the first bus in `nextBusses`;
- otherwise a bus in `nextBusses` whose type has path points and a cabin with at least one
  entry, and whose `target_int_string` equals one of `Termini[index].termini`. (The code
  compares distances to pick the nearest but never stores the best one, so the last match
  in the list wins, 0x61c5c4..0x61c5ff.)

There is no check of the line number or of the timetable beyond that: the terminus text
decides.

### 6.7 Boarding (modes 1, 2, 3; 0x62ba99..0x62c5e2)

**1, waiting.** Each frame `GetnextBus`. With a bus: `myBus`, `myBusCode`. A road vehicle
sends the person to mode 2 when it is moving faster than 2 m/s, or when it is `near`
(0x62bb52..0x62bb8d) *(the speed is the vehicle field +0x1d4; the unit is inferred)*. A
rail vehicle (`vehtype` 2) under 3 m/s: a free place is reserved and the person goes
straight to mode 3.

**2, to the gather point.** Walks toward `gotopoint`, stopping 0.7 m short
(`WaitBeforeEnd`). When the bus is under **3 m/s** and `near`
(0x62bb97..0x62bbff): `TRoadVehicleInst.GetRandomFreeSeat` (0x7e93f8) → mode 3, and the
ticket is decided (§6.8). If the bus is no longer in the stop's list
(`GetIndexOfBusInMyList` < 0): back to mode 6, a waiting place drawn anew (0x61ff80). With
none free they wait at the stop itself (0x62ea94).

**The place: `GetRandomFreeSeat` (0x7e93f8).** Over the train's vehicles joined by
`PassCabin_useAlsoNextVeh/PrevVeh`, every cabin seat that is not taken in `seatOccupancy`
and whose flag has bit 1 clear is a candidate; one is drawn at random and taken. Sitting
and standing places are in the same list (flag bit 0 tells them apart), so the draw does
not prefer seats. **No free place: `SeatNrBus` stays −1 and the person does not board**;
they stay at the gather point and go back to a waiting place when the bus leaves. That is
the whole full-bus rule.

**3, to the door** (0x62bcc4..0x62c5e2). Each frame, until arrived:

- the target is the nearest entry (`GetNearestPoint` 0x725170 over `Entries`): only
  entries whose `entriesOpen[i]` is not below 0.5 (the constant at 0x725374) or that have a button (`EntriesProp.withbutton`), and for
  a ticket buyer only those without `noticketsale`; when none qualifies the ticket
  condition is dropped, then entry 0 is taken;
- `WaitBeforeEnd` = that entry's `entriesOpen` ≤ 0.5 (index capped at 7): the person stops
  0.7 m before a shut door and goes in when its variable passes 0.5;
- waiting there or standing in the door, they set `entriesReq[entry]` = 1 every frame (the
  outside door button);
- `target_x_min`: while more than 1 m short of the door along the bus they are kept 0.5 m
  outside the bus's side (`x_L` − 0.5 or `x_R` + 0.5), so they walk along the bus and
  not through it (0x62ae35..0x62afc1).

They give up: back to mode 2 when a road vehicle rolls at 3 m/s or more; back to mode 6
(a waiting place) when the bus is no longer `near`, has no path points, has `all_get_off`,
or the place was lost. Arrived (`AIMode` 3): in the player's bus a greeting or a remark on
the cabin temperature or the light (0x62bfc5..0x62c55e), then mode 4.

There is no queue and no boarding order: every waiting person does this on their own, at
their own walking speed, to their own nearest door, as soon as the bus stands. People
walking to or in the bus stop behind somebody within 0.6 m ahead (§6.9).

**What the bus does meanwhile** is in §5.6 and §5.7: a timetable bus stops for people in
modes 1 to 3 at its next stop and for people in mode 5 aboard, and keeps its doors open
while somebody in mode 3 for this stop or in mode 5 uses it.

### 6.8 Aboard, and off again

**4, to the place** (0x62c5e7..0x62d1bc). The ticket was decided by
`TPassengerCabin.GetNewTicketType` (0x5ce590): with a stamper in the cabin and a random
number under the ticket pack's stamping share → type 2; else, with a ticket sale point,
under the pack's sale share and ticket selling switched on ([0x859368]) → type 3, with a
ticket chosen for the person's age; else 0. The person walks the bus's path points
(`GetNextPoint` 0x7240b0, 0.1 m arrival) to the stamper point, the sale point, or the point
nearest their place (`ZumSitzplatzLaufen` 0x62a6d8); through `LinkToOtherVehicle` into the
next vehicle when the place is there (`ZumNachbarfahrzeugWechseln` 0x62a408).

- **In a train that is not the player's** (`usertrain` of the leading vehicle false) the
  person is put on their place the moment they board (0x62edea): no walk inside, no ticket.
- **In the player's train while the AI drives it** (`PAI` +0x624 set) the ticket is dropped
  on reaching the point (0x62c5f4..0x62c623) and the person is put on their place.
- **In the player's bus**: stamping takes 1 s and then they walk on. Buying holds the
  person at the desk through sub-modes 3 to 8 and **one buyer at a time**: sub-mode 3
  waits until the bus's `ticket_passenger` is free and `GetTicketReady` (0x7d2214), then
  takes it; money, ticket and change follow with their timers and remarks, and
  `ticket_passenger` is freed when they walk on (0x62ceac). Others behind stand still
  because the buyer's `AISubMode` ≠ 0 makes them `THK_TooCloseFront` (§6.9). This is the
  only place where one passenger holds up the rest.

At the path point nearest the place: mode 7, placed on the seat.

**7, riding** (0x62d1c1..0x62d2f9). Mode 5 when:

- the bus has `all_get_off`; or
- the bus's `mystation` is the person's `Target_Station` (by name); or
- they have no destination, or have passed `Pre_Target_Station`, and the bus has driven
  `WayToGo` km since `EnterBusAt`. Passing the stop before the destination sets
  `EnterBusAt` anew and `WayToGo` = (0.2 + 0.6 R) × the distance between the two stops:
  they get up somewhere between a fifth and four fifths of the way, which is when the stop
  request comes. Without a destination `WayToGo` is the 1..20 km drawn in mode 6.

**5, to the exit** (0x62d35c..0x62d7fd). On entry: the trigger `int_haltewunsch`,
`FindeAusgang` (0x62a54c: the nearest vehicle of the train that has exits, then the nearest
exit, `LaufZuAusgang` 0x62a658), `exitsReq[exit]` = 1, the seat given back. Then:

- they walk the path points to the exit and stop 0.7 m short while not (in the right
  vehicle, `exitsOpen[exit]` > 0.5, and the bus has a `mystation` or their complaint level
  is 3);
- each frame the trigger and `exitsReq` are repeated and `RL_ExitReq` of the leading
  vehicle is set; at a stop, once the bus has stood for 1 s, the exit is chosen again
  among the open ones;
- **out** when at the exit point, the bus slower than 1 m/s, that exit's `exitsOpen` > 0.5
  and the bus at a stop (or complaint level 3: they get off anywhere).

Out (0x62d506..0x62d702): position converted to the world, removed from the bus. With a
stop: `path` = the stop's `mypaxpath`, `pathPos` = where they stand relative to it
(`GetPosRelPath`), direction at random on a two-way path (`Random(50) > 24`), a random
lateral target across the path's width as in §6.3, `dist_timer` = 10 m; then mode 8:
**they walk away along the stop's footpath as a pedestrian.** Without a stop, or when the
stop has no footpath, the path is −1 and they are gone at once (back in the pool).

*(At 0x62d685 a branch on two unrelated globals empties an array of the vehicle type and
skips the change to mode 8; it reads like a tamper trap and is not behaviour to copy.)*

**Release of the stop** (0x62d802..0x62d888): a person in mode 4, 5 or 7 keeps counting for
the stop they boarded at until that stop is no longer in the bus's `mystations` (the bus
is more than 60 m, or 30 m, away). Only then can the stop be filled again.

### 6.9 Walking to a target, and people in each other's way

In the target modes (`AIMode` 1 outside, 5 on a vehicle's path points; 0x62adbb..0x62ba16)
the person walks straight at the target at `mymaxspeed`, with 5 m/s² and the turn rate of
§6.4, standing still to turn while the heading is more than 1 rad off. Arrival is 0.1 m
(0.7 m with `WaitBeforeEnd`). Outside, the feet follow the ground under them (0x7aed54),
never below the stop's own height.

**`Kollisionstest` (0x626910)** runs only in these two modes: pedestrians on a footpath do
not use it. Against every other person who has the same `myBus` (two people without a bus
have the same) or the same `myStation`, is moving (`AIMode` not 0 and not 3; a pedestrian
only with a path), is less than 2 m higher and is within 0.6 m horizontally:

| The other is | Result |
|---|---|
| behind me (my heading · the direction to them < 0) | `THK_TooClose` (1): no effect |
| ahead, heading my way (headings' dot ≥ 0.2) and facing away from me (their heading · the direction from me to them > 0) | `THK_TooCloseFront` (3): stop |
| ahead and busy with a ticket (`AISubMode` ≠ 0) | 3: stop |
| ahead, otherwise, and not itself blocked (`KollisionState` 0) | `THK_TooCloseFrontFront` (2): stop; outside (`AIMode` 1) turn 100° (−1.745 rad) aside while standing |
| ahead, otherwise, and itself blocked | no effect |

A person going to the door ignores those still walking to the gather point (0x6269ae).
`soll_speed` is 0 for state 2 and above (0x62b28e). That is all the avoidance there is:
stop behind, and turn away from somebody face to face.

### 6.10 When the bus, the stop or the tile goes; being run over

- **A vehicle is taken off the map**: when the vehicle list is packed (0x74a8d5..0x74ab0b,
  and the like at 0x74af8b, 0x74aff3) every person whose bus is gone gets `SeatNrBus` −1,
  `SetWalkOnStreet` and `myBus` nil: back in the pool, not drawn. Passengers of a removed
  bus do not get off anywhere.
- **A stop's tile is unloaded**: `TMapKachel.Unload` → `RemovePassengersFromAllStnsOfKachel`
  (0x6218b4, at 0x791bfa) → `RemovePassenger` for each stop of the tile (§6.5 step 6).
- **A stop leaves the 3 × 3 tiles**: the same through `active` (§6.5).
- **A pedestrian's tile**: §6.3.
- **Run over** (0x62dd40..0x62de11, after a collision test that was not read): a
  pedestrian loses the path, a waiting person the place, and both `SetWalkOnStreet`: they
  disappear. When the vehicle is not AI-driven and above a speed threshold the hit is
  counted in the driver's statistics.
- **Drawn or not** (`renderme`, 0x62de89..0x62df6f): outside, when their tile is one of the
  tiles being drawn (`TMapKachel.renderMe` +0xd8); aboard, when the bus's tile is.

### 6.11 The player's bus and an AI bus

| | Player's bus | AI bus |
|---|---|---|
| In range of a stop | 60 m (not `pathfixed`) | 30 m (`pathfixed`) *(inferred that AI vehicles are the `pathfixed` ones)* |
| Destination | `target_int_string` from the terminus the script variable selects: set by the player on the display | the same field, from the trip's terminus through the same variable |
| Doors | the person reads `entriesOpen`/`exitsOpen` and writes `entriesReq`/`exitsReq`; the player opens | the same variables; the door script opens them on `AI_Scheduled_AtStation` (§5.7) |
| Whether it stops | the player's decision; `int_haltewunsch` and `RL_ExitReq` tell them | `mustStop` of §5.6 looks at the people's modes directly |
| Inside | walk to the stamper, the desk or the place; ticket sale one buyer at a time | on the place at once |
| Greetings, complaints, statistics | yes ([0x8595F4] = the player's vehicle index) | no |
| Taken for another stop while riding | never | when the bus is on a tile not drawn |

### 6.12 Where ClassicOMSI differs

ClassicOMSI's people are `crates/omsi-sim/src/people/`. The passenger states (`pax.rs`,
`pax_task.rs`, `pax_stops.rs`, `populate.rs`) were already written from this code and cite
it by the addresses of another build (for example `sub_62a6a0` for 0x62a750): they follow
§6.5 to §6.9 closely. The pedestrians (`pednet.rs`, `walk.rs`) are ClassicOMSI's own. The
comparison is by the modules' descriptions and named constants, not line by line.

| Topic | Omsi.exe | ClassicOMSI |
|---|---|---|
| The footpath network | the shared path network: ends joined at 0.2 m and 66°, same `typ` (§1.4); a pavement corner that does not meet that is not joined | `PedNet`: path ends closer than 1 m are one junction whatever their heading (`pednet.rs`) |
| Where a pedestrian can go | only along joined paths; at a fork the emptiest path line; a two-way dead end turns them round, a one-way end takes them off | a stroll over the junction graph, at random when the legs run out, not back the way they came unless it is a dead end |
| Crossing a road | the reservation rule of §1.6/§1.7 on the footpath's crossings inside an object, and the footpath's own traffic light as a closed path; footpaths on splines cross nothing | its own rule (`walk.rs`): green and enough time left on a pedestrian light, or no car about to pass; cars stop for people near a crossing (§1.10) |
| Placing pedestrians | at footpath starts on the edge of the 3 × 3 tiles and on newly near tiles, limited by the path line's density × passenger density, half the pool at most | the same half-pool and density draw are cited (`populate.rs`), plus out-of-sight tests (`SEEN_REACH` 230 m) |
| Taking pedestrians off | path lost (one-way end, off the near tiles, tile unloaded, run over); never by time or sight | also after walking in place 120 s (`STUCK_GONE_S`), and people who got off with no pavement in reach walk 3 s and go after 10 s (Omsi.exe: at once) |
| Lateral place | a random offset across the path, kept for life | a keep-right offset |
| People meeting | pedestrians ignore each other except a body ahead going the same way | a crowd step moves people apart; walls and scenery stop them |
| Speed | 0.9..1.3 m/s per person, 5 m/s² | not compared |
| People late for the bus | none: nobody walks up to a stop | `runners.rs` puts people on the pavement who run for the bus, and a timetable bus waits for them |
| People at stops | appear on their waiting place; 10..15 s then one per frame | the same rule is cited; stops in view fill with people walking up |
| Free drive | a map without timetable lines fills by the presets alone; with lines only stops where a bus is due | fills also on a free drive or when no trip is due anywhere (`free_drive.rs`), by a setting |
| Collisions inside walls | none | checked (`OMSI_CHECK_WALLS`) |

**The Beijing junction** (people crossing on the road where Omsi.exe's use the footbridge)
is most likely the first two rows: Omsi.exe's pedestrians cannot leave the chain of joined
footpaths, and they walk at the height of the path's own spline or object, so the bridge's
paths carry them over; a junction made of every end within a metre gives them ways the
original network does not have *(inferred; the map's paths were not checked)*.

**One passenger boarding** has several candidate causes in the rules above, each of which
Omsi.exe applies per person: the count wanted at the stop (§6.5: presets × factor ×
density × the time factor, capped by the waiting places), the terminus text the bus shows
against the destinations drawn (§6.6), a free place for each (§6.7), and the door variable
of the nearest entry above 0.5. Which of them ClassicOMSI got wrong in the reported case
was not investigated here.

For the rewrite: keep the passenger states as they are and re-check them against this part;
replace the pedestrians by §6.2 to §6.4 on the shared network of §1, which also gives them
the crossings and lights of §1.7 and §4.

## 7. Summary for the rewrite

The rules the new traffic has to implement, by part. Everything here is Omsi.exe's
behaviour as documented above; where ClassicOMSI adds rules of its own today, the "where
ClassicOMSI differs" section of each part lists them.

**Part 1, paths and reservations**

- One network for roads, footpaths and rails, told apart by `typ`; ends joined at 0.2 m
  unless they point the same way within 66°, between paths of the same `typ` on the same
  or neighbouring tiles (§1.4).
- Neighbouring lanes: consecutive spline paths of the same type and direction (§1.3).
- Crossings only inside objects: paths whose outlines cut each other, one
  `crossing_min..crossing_max` stretch per path as `CalcCrossing` leaves it (§1.4).
- Occupancy lists per path group, rebuilt every frame (§1.5).
- The look ahead releases all reservations and makes them again: reach max(5 s × v, 50 m),
  types 0/1/2, a reservation counted by relative position, the right-of-way table, stop
  2 m before the crossing stretch (§1.6). No deadlock breaking.
- `veh_type` 2 looks ahead every eighth frame (§1.6).
- `[blockpath]` has no effect (§1.8).

**Part 2, spawning and despawning**

- Density per path and vehicle group: `AIDens` × the hour's curve × `AIUnschedFactor` ×
  the menu factor (§2.1).
- Traffic lives on the 3 × 3 tiles round the player's tile (§2.2).
- Phase 1: newly near tiles filled at random points of paths without crossings; phase 2:
  emission at path starts with the 1/(14 x) s mean gap and the clearance rules; the cap
  `AIMaxCountRandom[0]` (§2.3).
- The vehicle drawn from the AI list by weight (§2.4).
- A new vehicle has no direction of its own: on a lane driven against its path it loses the
  path at its first move (§2.3).
- Path lines and the counts on them (§2.1); `SetNewPath` for a vehicle without a path: a
  path start (or a path of a tile just become near), unless the line is full or emitted too
  recently or a visible vehicle is too near (§2.6).
- Removal when the path is −1 at `KillNotNeededCars`: end of the network, off the near
  tiles, tile unloaded, and 200 s standing or a one-way path the wrong way when `SetNewPath`
  finds no place (§2.5). No visibility rule.
- Parked cars by `AIMaxCountParked` % per spot (§2.7).

**Part 3, driving and lane changes**

- Target speed from the path's limit, the curve and the vehicle (§3.2).
- Lateral position: lane centre, curve offset, the lane's edges, `einordnen` (§3.3).
- Bodies ahead with four lateral positions and the closing factor (§3.4).
- From free distance to pedals, the stop rule, steering (§3.5).
- The fork choice by path line density, kept once made (§3.7).
- Lane changes only by the density rule, a closed lane, or the timetable's track list
  (§3.8). Nothing prepares a turn.
- No overtaking; emergency vehicles push the traffic ahead (§3.9).
- The body's pose from the path (§3.10).

**Part 4, traffic lights**

- The program as written in the `.sco`, one clock per object in frame time, stops and
  jumps on requests (§4.2 to §4.4).
- A junction whose lamps are not tied to it never runs and stays open (§4.3).
- Phase bands to `blockiert`; yellow closes like red (§4.5).
- Requests from the look ahead within `approachdist`, dropped after 8 frames (§4.6).
- A closed path stops only what has not reached it yet (§4.7).

**Part 5, timetable vehicles**

- One bus per tour and day, made by the thread when the tour has begun and its present
  place is on a loaded tile (§5.2); the vehicle and number by the assignment rules (§5.3).
- On the map at the start of the present track entry's path, not on a near tile except at
  the very start of a tour or when it was visible the frame before (§5.4).
- Off the map it advances by the clock (§5.5).
- `mustStop`, the approach and the stop point (§5.6); the dwell, the door variable
  1 / −1 / 0 with the vehicle's script, engine off on long waits (§5.7).
- End of trip and tour, removal (§5.8); out of service (§5.9).

**Part 6, pedestrians and passengers**

- A fixed pool of `AIMaxCountRandom[1]` people for everything; at most half walk (§6.2).
- Pedestrians placed at footpath starts and on newly near tiles by the passenger density
  per path line; taken off only when the path is lost; a two-way dead end turns them
  round (§6.3).
- Walking: 0.9..1.3 m/s, the shared look ahead with 10 m, a fixed random lateral offset,
  the fork rule of §3.7, height from the path (§6.4).
- Stops: waiting places from the cabin files of objects round the stop, the wanted count,
  the 10..15 s refill, the time factor of the arrivals, destinations by
  `Preset_Aussteiger` (§6.5).
- A bus is offered to a stop within 60 m / 30 m heading its way; the terminus text decides
  who takes it (§6.6).
- Boarding needs a reserved place and the nearest entry's open variable above 0.5; no
  queue (§6.7). Tickets only in the player's bus, one buyer at a time (§6.8).
- Getting off at the destination, by distance, or when the bus empties; then away along
  the stop's footpath as a pedestrian (§6.8).
- People in a removed bus or at a removed stop go back to the pool (§6.10).

**Still open**

| Part | Not read or not settled |
|---|---|
| 1 | which side the indicator values 2 and 3 stand for (§1.6, inferred) |
| 2 | the values of the menu's density factors (§2.1); `AIMaxCountRandom[2..8]`; the order of `KillNotNeededCars`, `AddMissingUnscheduledAIVehicles` and the vehicles' moves within a frame (§2.5); the write of path −1 at 0x6fdd5b (part 5) |
| 3 | where `v_temp_max` is set (§3.2); where `renderMe` of a tile is set (§3.10); the weather grip table |
| 4 | where a lamp's light number out of range is caught (§4.3); which control of the main form speeds the clocks up in edit and debug mode (§4.4); `TPathGroup.ampel` |
| 5 | the vehicle assignment file (`[onlytypes]`, `[types_prefered]`) and `MakeVehicle`'s use of `typ` (§5.3); the vehicle-file values at +0xcc and +0xd4 (§5.6); the rail shift callback 0x71dafc (§5.4) |
| 6 | whether the look ahead writes the lateral target for `ped` (§6.4); the ×5 speed switch (§6.4); which preset the mean is stored in (§6.5); `FindPaxPath`'s choice of footpath (§6.5); `RefreshSchedule` 0x61cbc8 and how `Termini` is built (§6.5); the axes of the `near` test (§6.6); the unit of the vehicle speed field +0x1d4 (§6.7); the names of the script variables behind `entriesOpen`, `exitsOpen`, `entriesReq`, `exitsReq` and `target_index_int`; the collision test before 0x62dd40 (§6.10); the ticket sub-modes in detail and `SaySomething` (§6.8); the figure's animation (0x626b98..0x62a300) |

## 8. Rail vehicles

Trains and trams are road vehicles (`TRoadVehicleInst`) whose file says `[type]` 2
(`TRoadVehicle.vehtype` +0x534) and that run on paths of `typ` 2. There is no separate rail
simulation for the AI: the same look ahead, the same pedals, the same move along the path,
the same timetable code. What differs is listed here: first what parts 1 to 6 already say,
then what was read for this part (switches, signal routes, coupled sets, the reversal, the
bogies).

Addresses are of Omsi.exe as before. Fields of `TMovingMapObjInst` used here: `Boogies`
+0x260 (two records of 0x134 bytes, each beginning with a `TPathInfo`), `boogies_reset`
+0x264, `pathfixed` +0x2de, `PathInfo` +0x2e0 (`pathPos` +0x2e4, `path` +0x2f0, `reverse`
+0x2fc, `track` +0x3d0, `trackEntry` +0x3d4), `train_pos` +0x448, `train_first` +0x4d0,
`train_last` +0x4d4, `vb_prev` +0x4d8 (the vehicle coupled ahead), `vb_next` +0x4dc (the one
behind), `reversed` +0x4e0 (this car stands turned round in the train), `train_reversed`
+0x4e1, `vb_leading` +0x4e2. *(The names of +0x264, +0x448 and +0x4d0..+0x4e1 are mine.)*

### 8.1 What parts 1 to 6 say about rail

- **Paths**: `typ` 2 (§1.7). A path made from an object keeps the definition's `[switchdir]`
  (signed byte, −1 if none; `TPathSegment.switchdir` +0x1a1, §1.1, §1.2). `TPathInfo.railroad`
  (+0x02) marks a rail vehicle's place.
- **Speed**: the base speed of a `typ` 2 path is 160 km/h; the path's rule, the curve limit
  and `v_temp_max` lower it as for roads (§3.2). No curve offset (§3.3), no lane change
  (§3.8), no lateral target at a stop (§5.6).
- **Look ahead**: 1500 m (§1.6, §3.6). A closed path gives the free distance `d`; the 20 m
  margin belongs to signal routes (§8.4). A `typ` 2 path asks for its light at any distance
  (§4.6), so every lit path within 1500 m is asked each look.
- **Crossings**: a road vehicle always gives way to a rail path in the indicator rule
  (§1.6); otherwise rail vehicles reserve and wait as road vehicles do. That is all there is
  to a tram in the street: its paths are `typ` 2 paths laid over the road, a car meets it
  only where their paths cross (the reservation rule) or where the tram's body is on a path
  the car's look ahead walks or that crosses or runs parallel to it (block P, §3.4).
- **Taking off**: rail vehicles are exempt from the rule that takes traffic off outside the
  3 × 3 near tiles (§2.5).
- **Timetable** (§5.10): no indicator at stops, the stop distance correction, 1 km/h minimum
  on the approach, a closed signal within 200 m keeps them at the platform, the engine comes
  on 120 s before departure, a trip with the other `trainrev` reverses the train (§8.7).
- **Passengers** (§6.7): they walk straight to the doors of a rail vehicle under 3 m/s; the
  places of a train are those of all its cars (§6.7, `GetRandomFreeSeat`).

### 8.2 Switches

A switch is a scenery object (`TComplMapObjInst`, class at [0x6110fc]) whose model's
`[type]` is 9 (`TComplMapObj` +0x1c4) and whose paths carry `[switchdir]` values. Its
position is a float, `switchpos` (+0x260).

**`blockiert` of a switch's paths** (0x611cfd..0x611d83, for each path of the object): a path
without `switchdir` gets 0; a path whose `switchdir` differs from `switchpos` by 0.1 or more
gets **`switchdir` + 10**; the path the switch is set to gets 0. So `blockiert` ≥ 10 means
"the switch is not set to this path, and the position it needs is `blockiert` − 10".

**Setting it**: `SetSwitch(obj, pos, onlyIfFree)` (0x611d9c) writes `switchpos`. With
`onlyIfFree` it first looks at the occupancy of the object's path group (`PathBelegung`,
+0x0c: the bodies on its paths, §1.5) and does nothing while it is not empty
(0x611db0..0x611de4).

**The look ahead throws switches** (0x717981..0x717a15): for a rail vehicle (`railroad`),
a path S of the walk with `blockiert` ≥ 10

- counts as closed: free distance `d`, `kolltype` 2 (0x717aca, no 20 m margin),
- and when `d` < **10 m** the vehicle sets the switch itself:
  `SetSwitch(S's object, blockiert − 10, false)`.

So an AI train comes up to a switch that lies wrong as to an obstacle, and within 10 m of it
the switch moves; `blockiert` is 0 at the next update and the train goes on. Which path S is
follows from the walk's own choice at the fork (the track list for a timetable train, the
density rule for a random one, §3.7): **the look ahead does not follow the switch, it makes
the switch follow it.**

**The move follows the switch** (`SwitchPath` 0x71f019..0x71f148 for the `previous` links,
0x71f9fb.. for the `next` links; only in the real move, the look ahead passes a flag that
skips it, [ebp+8]): at a fork with more than one link, when the map has `realrail` (`TMap`
+0x34, *(inferred from `global.cfg`'s `[realrail]`; the loader was not read)*) and the first
link's path belongs to a switch object, the vehicle takes the link whose path has
`switchdir` = `Round(switchpos)`; if none has, `Random(count)`. This comes before the
remembered choice and before the track list. Without `realrail` the fork rules of §3.7
apply and switches do not matter to the move.

### 8.3 Signal routes: the records

`signalroutes.cfg` is kept by the signal manager (global [0x8598dc]): routes at +0x4c
(records of 0x60 bytes), signals at +0x50. A route:

| Offset | Field | |
|---|---|---|
| +0x00 | `entries` | the route's paths in order (16 bytes each, the path id at +0x08) |
| +0x08 | `speedlimit` | written to `v_temp_max` of every entry when the route is set |
| +0x18 | `auto` | set itself without a request; only ever written 0 (0x68ef20) *(no other writer found)* |
| +0x19 | `reverse` | the route starts against its first path. 255 from the file means "work it out": 1 if the second entry is among the first path's `previous` links (0x68dc19..0x68ddaf) |
| +0x28 | `switches` | (16 bytes: the switch object +0x00, its id +0x08, the wanted position +0x0c): every entry with a `switchdir` ≥ 0 on a switch object, with that `switchdir` (0x68de46..0x68e10f) |
| +0x2c | | routes that exclude this one: every other route whose +0x0c is the same (the routes of one signal *(inferred: +0x0c was not followed to the file)*); not built when the byte +0x48 is set (0x68e345..0x68e494) |
| +0x30 | | routes that exclude this one: every other route that has a switch of this route with another wanted position; a pair whose bytes +0x3e are both set is left out (0x68e49e..0x68e750) |
| +0x34 | `last_switch` | index of the last entry that lies on a switch (0 without one) |
| +0x38 | `open` | what the traffic reads |
| +0x39 | `set` | |
| +0x3a / +0x3b | `occupied_before` / `occupied` | |
| +0x3c | `requested` | |
| +0x3d | `past_switches` | every rail vehicle on the route is at an entry ≥ `last_switch` |

Every path knows the routes it is in: `TPathSegment` +0x1e0, a list of (route, index of the
path in the route's entries) (0x68ecfe..0x68ed61). Every entry of a timetable track knows
the routes it starts: `TTrackEntry` +0x1c, a list of route numbers (0x7152c9; how it is
built was not read, *(inferred)*: the routes whose first entry is that path in the track's
direction and whose further entries follow the track).

### 8.4 Signal routes: each frame, and what the traffic does

**The manager's update** (0x690f1c, called from the main loop at 0x70131c):

1. Every route: `occupied_before` = `occupied`; `occupied` = false; `past_switches` = true.
2. Every vehicle with `vehtype` 2 that has a path (callback 0x690dd8), for every (route,
   index) of that path: the route is `occupied`; if index < `last_switch`,
   `past_switches` = false. Every car of a train counts, each with its own path.
3. Every route, in order (0x691130..0x69183f):
   - occupied: if `set` and `past_switches`, `set` = false (the train has cleared the
     switches; they are free for other routes while it is still on the route);
   - not occupied but `set`: if `occupied_before`, `set` = false (the train has left);
   - neither, and `auto` or `requested`: if no route of the two exclusion lists is `set`,
     then for every switch of the route that is not at its wanted position (0.1) the route
     waits and calls `SetSwitch(switch, wanted, onlyIfFree = true)`; when all switches lie
     right, `set` = true and every entry's `v_temp_max` (+0x19c) becomes the route's
     `speedlimit`;
   - if `set` and a switch is no longer at its wanted position, `set` = false;
   - `open` = `set` and not `occupied`.
4. What each signal shows: at the start of the update every signal is put back to stop and
   its `NextSignal` to -1, or to the value its pointer +0x0c leads to when it has one
   (0x691012..0x6910d7, *that pointer was not followed*); after the routes, every **open**
   route gives its signal the number that follows the object in `[signal]`
   (0x6918a9..0x6919ea), and every **set** route with a `[nextsignal]` gives its
   `[distsignal]` signals, as `NextSignal`, what that next signal shows
   (0x691a74..0x691c85). A main signal that is to show its next one names itself as its
   distant signal. Then every
   `requested` is cleared (0x691ca5..0x691cce). A signal is at go only while a route of its
   own is set and no rail vehicle is on it.

`v_temp_max` > 0 lowers the path's speed (§3.2, 0x712123): this is where it is set, and it
stays until another route over the same path is set.

**Closed by a signal** (the look ahead, 0x717718..0x7178fb, rail vehicles only): a path S is
closed when it is the first entry of at least one route whose `reverse` equals the vehicle's
direction on S, and the first such route that is `open` is not found before the list ends
(a matching `open` route ends the search with "not closed"). Only while `d` > 0, the front
not yet on S (0x717aaf). The free distance is then **`d` − 20 m**, `kolltype` 2
(0x7179bc: the margin is 20 only for this case).

**Asking for a route** (0x7150f8, at the end of the light block for every path S of the
walk): only a rail vehicle with `veh_type` 1 whose walk is on a valid track entry `e`. If
its timetable data is valid, its next stop exists and lies at a track entry before `e`,
and `_NextBusstop_TimeToDepart` (+0x6a4) is 1 or more, nothing is asked: **a train does not
ask for the routes beyond its next stop until it is about to leave it.** Otherwise every
route of track entry `e` gets `requested`. A rail vehicle without valid timetable data only
writes a warning to the log, once (0x715356).

So a route is set for a timetable train that looks at it (1500 m ahead), when the routes
that exclude it are not set and its switches are free to move; the train stops 20 m before
a route that is not open; the route closes behind the train's first car, is released for
its switches when the last car has passed the last switch, and for good when the last car
has left it. Random rail vehicles ask for nothing and stop for ever at the first signal
route they meet.

### 8.5 Coupled sets: how a train is made

A vehicle file names its neighbours: `[couple_back]` (file at `TRoadVehicle` +0x570, its
"turned" flag +0x574) and `[couple_front]` (+0x568, +0x56c). `MakeVehicle` (0x70a250) makes
the whole chain by calling itself (0x70b789..0x70bcdf) with two more arguments, `mode`
([ebp+0x30]) and `reversed` ([ebp+0x34]):

- the back file is made when `mode` is 3, or 1 with `reversed`, or 2 without; the front file
  when `mode` is 3, or 1 without `reversed`, or 2 with (a turned car's own back points to
  the front of the train);
- not when the file names no neighbour there, and not when the neighbour is not turned and
  is the very file that asked for this car ([ebp+0x5c], 0x70b829: no way back);
- the neighbour is made with `reversed` = its "turned" flag xor this car's `reversed`, and
  with `mode` 2 (onward to the rear) or 1 (onward to the front) as seen from the train;
- then the two are linked (`vb_next` of the one ahead, `vb_prev` of the one behind,
  0x70b944..0x70b9c0), `train_first` / `train_last` are refreshed (0x7d1954 → 0x612e4c) and
  the new car lays the train out (§8.6).
- Every car gets `reversed` = the argument and `train_reversed` = false (0x70be66).

**A `.zug` file** (0x70a60f..0x70a7ef): `MakeVehicle` called with a file that ends in `.zug`
reads its entries (file, "turned") with 0x687a4c and calls itself for each one with `mode` 3
and `reversed` = the entry's flag xor its own, so every entry brings its own coupled cars;
the front of each new chain (found by walking `vb_prev`, +0x4d8) is linked behind the last
car of the one before (`vb_next`, +0x4dc).

`mode` 3 is the first car, made in both directions *(inferred: the callers' value was not
traced)*. `vb_leading` is true for the car with no `vb_prev`.

The distance between two cars comes from the files alone: `coupling_front` z (+0x540) and
`coupling_back` z (+0x558), below.

### 8.6 Coupled sets: on the track

**Each frame** (0x7d60c8..0x7d623b) only the leading car is calculated; it then runs over
its train front to back. A trailing part of a bus (`vehtype` 0) is placed by
`CalculatePathFollowing` (§3.10); it loses its path when the leading part has none
(0x7d61c2; §2.5 was wrong to call that write dead). **Every other part, so every rail car,
runs the full `CalculatePath` (§3.10) on its own `PathInfo`**: it takes the speed of the
car ahead (§3.10, step 3), advances by `veloc × dt` along its own path and goes through
`CheckPath` and `SwitchPath` by itself with its own track entry. Nothing else holds the
cars together: they keep their distance because they move the same distance along the same
track. A trailing car whose car ahead has no path loses its own (0x612fcd).

**Laying a train out** (virtual, 0x7dd14c; called after `SetNewPath` gave the leading car a
path, 0x612f24 / 0x612fc8, and by `MakeVehicle`): the position given to the car is handed
back car by car to the **last** one (path, `pathPos`, `reverse`, track and entry copied,
0x7dd160..0x7dd1c2). The last car's `train_pos` is 0 and its bogies are set with
`asLast` = true (below). Then, from the last car forward, for each car A and the car B
ahead of it (0x7dd1eb..0x7dd30f):

- B takes A's path, `pathPos`, `reverse`, track and entry;
- `gap` = (A `reversed` ? −A's `coupling_back` z : A's `coupling_front` z)
  + (B `reversed` ? B's `coupling_front` z : −B's `coupling_back` z);
- B's `pathPos.z` = A's ± `gap` (+ along the path, − against it); B's `train_pos` = A's +
  `gap`;
- `CheckPath` moves B onto the following paths (a real move: `SwitchPath` with the track
  list, or the switches under `realrail`);
- B's bogies are set with `asLast` = false.

So **the place `SetNewPath` chooses (§5.4) is where the train's tail goes**, and the train
is unrolled forward from there, coupling on coupling, with no slack.

**Setting a car's bogies** (0x7dce44, only with `boogies_avl`): with `k` = the file's
`[boogies]` value (+0x58c) and `s` = +1 along the path, −1 against it, the rear bogie in
the direction of travel (bogie 1 of a car that is not `reversed`, bogie 0 of one that is)
goes to `z − s k` and the front one to `z + s k`, both with the car's path, lateral place,
`reverse`, `veh_type`, track and entry, and `railroad` set. For the last car (`asLast`) the
given `z` is that of its rear bogie: the car itself moves to `z + s k` and its front bogie
to `z + 2 s k`. `boogies_reset` is set. The bogies are not run through `CheckPath` here;
the next move does that.

**Two timetable vehicles for the same stop on one path** (callback 0x71dafc over the main
list, in `SetNewPath` for a `veh_type` 1 vehicle, 0x71ed75; it is not limited to rail): for
every other vehicle that is `pathfixed`, `veh_type` 1, on the same path and heading for the
same stop (`_NextBusstopIDCode` +0x6b0), with `Δ` = its departure time there
(`_NextBusstopTime` +0x698) − the new vehicle's (0x71da9c):

- `Δ` < 0 (the other leaves first, so it belongs ahead): driving along the path, if the new
  vehicle's `z` + 9 > the other's, the new one is put at the other's `z` − 18; driving
  against it, if its `z` − 9 < the other's, at the other's `z` + 18;
- else (the other belongs behind): along the path, if the other's `z` > the new one's − 9,
  the other is put at the new one's `z` − 18; against it, if the other's `z` < the new
  one's + 9, at `z` + 18; the other is then noted in a list (0x74b50c) *(inferred: to lay
  its train out again; the use of the list was not read)*.

### 8.7 Turning a train round: `ReverseTrain` (0x613b48)

Called when a new tour entry or trip is taken up (0x61673e in `AI_Scheduled_Initialize`,
0x7e716a at the change of entry, §5.5) and the trip's `trainrev` differs from the car's
`train_reversed`. It first goes to the leading car (`vb_prev` until nil), then for every
car from the front to the rear (0x613b6b..0x613c42):

- `PathInfo.reverse` is flipped; the path and `pathPos` stay;
- `_NextBusstopDist` and `_NextBusstopDist_Min` = 1 000 000;
- both bogies' `reverse` is flipped and `boogies_reset` is set;
- `reversed` and `train_reversed` are flipped;
- `train_first` and `train_last` are swapped, `vb_prev` and `vb_next` are swapped;
- `vb_leading` = it now has no `vb_prev`.

The train is not moved: every car stays where it stands, the old last car leads, and the
cars' track entries stay as they are. Because `train_reversed` is flipped on every car, the
calls for the other cars of the same train find nothing to do. The timetable fields are
kept per car and are not handed over. A train that will reverse does not start its engine
early and is switched off for the wait (§5.7).

### 8.8 The body of a car on bogies: `CalcBoogies` (0x7dd8b0)

Only for vehicles whose file has `[boogies]` (`boogies_avl` +0x588), in place of
`GetGlobalPosition` (§3.10). Its argument is `PAI_MovingDistance`, written `ds`.

**For each bogie** (0x7dd8da..0x7de316), with `s` = +1 along its path, −1 against it:

1. `z += s × ds` *(as read; behind a test of the integer at [0x8591f8] being negative, which
   was not identified)*.
2. On a near tile (`isnearkachel`, +0xb9), with `E` the path's `rail_enh` (+0x1e4), `len`
   the path's length and `seed` = (the path's tile index + its path index) ÷ 10000 for the
   lateral, ÷ 9000 for the vertical value:
   - *track offset* `y_t`, when `E.amp_y` (+0x0c) > 0: `u = z / E.wave_y` (+0x08);
     `u' = N(1, seed + 30000, u) × 0.75 + u + 20`; `y_t = N(E.exp_y, seed, u')`
     (`exp_y` +0x10); unless `E.no_fade` (+0x04) it is multiplied by
     `min(f(z), f(len − z))` with `f(a) = (1 − cos(π × min(1, 2 a / E.wave_y))) / 2`; then
     `y_t ×= E.amp_y`. Else 0.
   - the noise `N(n, seed, u)` (0x7f1fec): with `i = Trunc(u)`, `t = u − i`,
     `a = sin((i + seed)² × 10000)ⁿ`, `b = sin((i + 1 + seed)² × 10000)ⁿ` (`Power`,
     0x45a50c), the result is `((1 + cos π t) a + (1 − cos π t) b) / 2`.
   - *where the bogie wants to be*: `y_soll = y_t − s × sinuslauf_ysoll_faktor ×` the
     path's curvature (`CoordSystem.invstartradius`).
   - *the hunting oscillation*: the oscillator below on (`y`, `w`) (+0x124, +0x128) with
     target (`y_soll`, +0x120), `ω = sinuslauf_omega`, `d = sinuslauf_d`, step `ds` (it runs
     by distance, not by time), kept within `y_t ± 0.009` with restitution 0.1 and the
     limits moving at `(y_t − y_t of the last frame) / ds`; reset by `boogies_reset`.
   - the bogie's `pathPos.x = s × y`. Script variables, when the file names them: `(y −
     y_t) / 0.009` (+0x590) and `s ×` curvature (+0x598).
   - *height*: `h_t` the same noise with `E.wave_h`, `E.exp_h`, `E.amp_h` (+0x14, +0x1c,
     +0x18), `u' = N(1, seed + 30000, u) × 0.55 + u + 20`, the same fade (still with
     `wave_y`); `pathPos.y = h_t +` the path's `startOffsetY`.
3. `CheckPath`, a real move. A bogie that ends without a path takes the car off its path;
   a `veh_type` 1 car's `trackEntry` is then raised by one (0x7de2e4..0x7de30d).

The vehicle file gives (0x7cc4c6..0x7cc869): `[sinus]` r, g, c, d →
`sinuslauf_ysoll_faktor` (+0x5a8) = `r × (g / 2) / c`, `sinuslauf_omega` (+0x5a0) =
`sqrt(c / (r × g / 2))` (per metre), `sinuslauf_d` (+0x5a4) = d; `[rail_body_osc]` seven
values → +0x5ac .. +0x5c4 in order. *(Inferred: r the wheel radius, g the gauge, c the
conicity; the `rail_enh` record's fields from its layout, the eight values of `[rail_enh]`
in order from +0x00.)*

A spline type's `[rail_enh]` (0x5ad028..0x5ad49c) belongs to the last `[path]` read before
it (none: it is skipped): a 32-byte record at +0x18 of that path's entry, made once, so a
second one for the same path overwrites the first. The eight lines go to +0x00, +0x04 (a
flag: `true` or `1`), +0x08, +0x0c, +0x10, +0x14, +0x18, +0x1c.

**The oscillator** (0x7f2d04; state (`x`, `w`), target (`x₀`, `v₀`), `ω`, `d`, step `h`):
on reset `x = x₀`, `w = v₀ / ω`. Else the state relative to the target, `(x − x₀,
w − v₀ / ω)`, is turned by the angle `ω h` (from `x` towards `w`) and scaled by
`exp(−d h / 2)`, and the target is added again. With limits: above `hi`, `x = hi` and
`w = v_hi / ω + max(0, −e × (w − v_hi / ω))`; below `lo`, `x = lo` and
`w = v_lo / ω + min(0, −e × (w − v_lo / ω))`.

**The body** (0x7de31c..0x7de9a8), only when the car's tile is drawn (`renderMe`, +0xd8);
else `CalcBoogies` returns false and `GetGlobalPosition` places the car by its own
`pathPos`:

- `P₀`, `P₁`: the two bogies' points through their paths' `CoordSystem` (`CircleToNorm`)
  and the paths' places, in the car's tile;
- position = `(P₀ + P₁) / 2`; heading and pitch from the line between the two points
  (0x7efe78, 0x7eff4c);
- velocity = (position − last position) / frame time, if the step is under 200 m; the
  acceleration is its change, in the body's axes, dropped if any component is above 10;
- roll target = `atan` of the mean of the two paths' cant at the bogies (`NeigungAtPoint`,
  each times its `s`), negated for a `reversed` car;
- three oscillators by time: roll (`wagenkasten_rotZphys` +0x8c4, target the roll target,
  ω +0x5b0, d +0x5b4), pitch (`_rotXphys` +0x8cc, target the line's pitch, ω +0x5b8, d
  +0x5bc), height (`_transZphys` +0x8d4, target the position's height, ω +0x5c0, d +0x5c4);
  before them the roll's `w` gets `+ a_x / ω_roll × k` and the pitch's `w` gets
  `+ a_z / ω_pitch × k` (`k` +0x5ac);
- the height is the third oscillator's value; the rotation is (heading, pitch state,
  −roll state).

### 8.9 Not read

The signals' aspects and the second pass of the manager; how `TTrackEntry` +0x1c is built;
the integer at [0x8591f8]; contact shoes and `third_rails`, rail
joints (sound and scripts only: the traffic code does not read them); the couplings'
`coupling_front_character`.

### 8.10 Where ClassicOMSI differs

The old rail code (`crates/omsi-sim/src/rail`) is a model of its own: chains of cars on a
track graph with its own braking, block and signal logic. The new module follows the rules
above instead.
