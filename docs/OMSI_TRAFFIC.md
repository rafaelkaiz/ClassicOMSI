# How Omsi.exe runs its AI traffic, and where ClassicOMSI differs

ClassicOMSI's AI traffic grew from rules of its own and keeps producing behaviour the
original does not have. Before it is written again, this document sets down what Omsi.exe
does, part by part, as read from the executable (Steam build, 8 503 440 bytes):

1. Paths and reservations, pedestrians included (this part)
2. Spawning and despawning (to come)
3. Driving, following and lane changes (to come)
4. Lights and signals (to come)
5. Timetable buses (to come)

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
| +0x00 | `veh_type` | copied from the vehicle (`TRoadVehicle` +0x3f4); values 0, 1 and 2 occur, their meaning is for part 3 |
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

### 1.4 Linking: `TTrafficPathManager.PathSegmentPostCalc` (0x7211e0)

**Ends that meet** (0x721588..0x7218e1, then the link writing that follows). Every path has two
ends; two ends are joined when

- both paths have the same `typ`,
- their tiles are the same or neighbours (tile x and y each differ by at most 1), and both
  tiles are loaded,
- the second end lies within 0.2 m of the first in x and in z in the first end's frame
  (0x72297c, 80-bit 0.2) and at most 0.2 m away in 3D (the best match so far starts at 0.2,
  0x72151f, and the closest wins),
- their headings differ by at most 1.152 rad, 66° (0x722988).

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
clips one with the other; it returns whether they overlap and the stretch of each path the
overlap covers. The pair is *parallel* when all four heading differences between their starts
and ends are under 90° (0x711b7c, π/2). B is added to A's `crossings` and A to B's
(`TPathCrossing`, with that flag), and each path's `crossing_min`/`crossing_max` grows to take
in its stretch (0x711668). So `crossing_min..crossing_max` is the one stretch of a path where
any other path of the same object overlaps it.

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
path's frame, plus `PathInfoPntr` and `IDCode`. Then 0x710ef4 sets `PathInfo.on_crossing`: true
when the body's span along the path (`pathPos.z + z_B .. pathPos.z + z_F`, mirrored when
driving against the path) overlaps the path's `crossing_min..crossing_max`.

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
+0x534): 0 → 500 m, 1 → 20 m, 2 → 1500 m, 3 → 5000 m; a flag at +0x3bd makes it 1000 m. Which
vehicles have which value is for part 3.

**Throttle** (0x7169c8). A vehicle with `veh_type` 2 is evaluated only on the frames where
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

**Lights** (0x717619, block H, and 0x717a85, block K). S is *closed* when `blockiert` is 2, or
when it is 1, 3 or 4 and either `d` > 0 (the front has not reached the path yet) or the
vehicle's `veh_type` is 0. A closed path sets the free distance to `d` (less 20 m for a rail
vehicle's route) and ends the walk, unless the vehicle is an emergency vehicle with its siren
(`einsatzfahrzeug`, or `getrieben_von_einsatz` ≥ 0): then it drives through and sets its own
`martinshorn` to 1.0. When S has an `approachdist` and `d` is below it, or S's `typ` is 2,
S's `anforderung` is set (the light is asked for, §1.5).

**Indicator** (0x71725f). With `setblinker`, a path ahead within 100 m (0x71c530) whose
`blinker` is positive gives the vehicle that indicator value.

**Crossings and reservations** (block L, 0x717d94..0x7186cd). For each path S ahead:

1. *Where the crossing stretch starts*, `entry`: `crossing_min − 2 m` (0x71c448), at least 0;
   when driving against S, `length − crossing_max + 2 m`, at most the length.
2. *Reach*: `reach = max(5 s × veloc, 50 m)` (0x71c684, 0x71c688). `near` = `d + entry < reach`.
   On the vehicle's current path `near` only stays true while the body has not yet passed the
   crossing stretch (its rear is not beyond `crossing_max`).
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
   | rank 0 and both have rules and `S.rules[0].priority` > `P.rules[0].priority` | yes |
   | right-hand traffic (`TMap.LHT` +0x35 false): S's `blinker` ≤ 1 and P's `blinker` = 2, unless P is `typ` 2 and S `typ` 0 | yes |
   | left-hand traffic: the same with P's `blinker` = 3 | yes |
   | anything else | **no** |

   If some reservation on P counted and the vehicle has no right of way, it may not go
   (`pass` = false) and stops checking. If it may go but S is *taken*, `pass` = false as well.
5. If `d + entry` is before the current free distance: when `pass` is false and the vehicle
   is not already standing in the crossing stretch of its current path (`on_crossing` on the
   first path), the free distance becomes `d + entry` — it stops 2 m before the crossing
   stretch — and the walk ends. Otherwise, if `check` or `near`, S is added to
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
`veh_type` write at 0x625a94, and the log text "walking along street on tile Nr" at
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

- The meaning of `veh_type` 0/1/2 (written at 0x625a94, 0x67c6e8/0x67c706, compared at
  0x6131ad) and of the `maxDist` selector byte.
- How the walk picks the paths ahead at a fork (`nextpath*`, `SetNewPath` 0x71dd78,
  `SwitchPath` 0x71ef1c) and how lane changes use `nextL`/`nextR`: part 3.
- How other vehicles' bodies (`PathBelegung`) and their reservations of non-crossing paths
  feed the free distance (blocks N..AB of `GetStreetConditions`): part 3.

### 1.10 Where ClassicOMSI differs

ClassicOMSI's network is `crates/omsi-sim/src/traffic` (`Network`, `Lane`), the right of way
`crates/omsi-sim/src/ai_traffic/junctions.rs` and `deadlock.rs`.

| Topic | Omsi.exe | ClassicOMSI |
|---|---|---|
| Joining path ends | 0.2 m, 66°, same `typ`, neighbouring tiles (0x7211e0) | the same test (`Network::meets`), plus any end within 1.5 m (`net.link(1.5)`) at < 40° and < 3 m height difference (`can_link`), plus filtering of direct links (`link_targets`) |
| Neighbouring lanes | consecutive spline paths of the same type and direction, at any distance | spline paths 1.5–6 m apart, sorted by offset (`Network::link`) |
| Conflicts | `CalcCrossing`: overlap of the paths' width outlines, as a stretch per path; one `crossing_min..max` per path | polyline crossing points or near passes, merges by shared ends, a meeting place with extents per pair (`conflicts_from`) |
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
