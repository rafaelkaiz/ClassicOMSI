//! `TTrafficPathManager` and the tiles' path lists: building the network from the map
//! (§1.3), linking it (§1.4), occupancy (§1.5) and the reservation lists (§1.6).

use glam::{DVec2, DVec3};
use hashbrown::HashMap;
use omsi_geometry::SplineCurve;
use omsi_map::MapRule;
use omsi_scenery::{SceneryObject, Spline};

use super::lights::LightProgram;
use super::path::{
    GroupId, GroupKind, LightLink, Occupancy, PathCrossing, PathGroup, PathId, PathLink,
    PathSegment, Reservation, wrap_pi,
};
use super::place::{ActorId, PathInfo};
use super::rail::Rail;
use super::rules::PathRule;

/// §1.4: how far apart two ends may lie to be joined (0x72151f).
pub const JOIN_DISTANCE: f64 = 0.2;
/// §1.4: two ends pointing into their paths less than this apart are not joined (0x722988).
pub const JOIN_MIN_ANGLE: f64 = 1.151_917_306_316_257_5;
/// How far from its middle an object's path is canted (not read in Omsi.exe: the half
/// cant width of a spline without a type).
const OBJECT_HALF_CANT_WIDTH: f64 = omsi_geometry::DEFAULT_HALF_CANT_WIDTH;

/// One `[path]` of a spline type (`TSplinePathInfo`, §1.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplinePathSpec {
    pub typ: u8,
    pub offset_x: f32,
    pub offset_y: f32,
    pub width: f32,
    pub reverse: u8,
}

/// One `[path]` of an object type (`TObjectPathInfo`, §1.2), in the object's frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectPathSpec {
    pub typ: u8,
    /// x east, y north, z up before the object's heading turns it.
    pub pos: [f32; 3],
    pub heading_deg: f32,
    pub radius: f32,
    pub length: f32,
    pub grad_start: f32,
    pub grad_end: f32,
    pub width: f32,
    pub reverse: u8,
    pub blinker: i8,
    pub switchdir: i8,
    pub crossingproblem: bool,
    /// `[use_traffic_light]`, −1 without.
    pub ampel: i32,
    /// The height gained over the length once the path was laid on the ground of its
    /// object ([`deform_specs`]); the height is then a cubic between the two gradients.
    pub delta_h: Option<f32>,
    /// Cant in per cent at the start and the end, from that ground.
    pub cant_start: f32,
    pub cant_end: f32,
}

/// The ground of an object at (x, y) of its frame: the height over the frame's plane and
/// the rise per metre toward +x and toward +y. None where the object has none.
pub type ObjectGround<'a> = &'a dyn Fn(f32, f32) -> Option<(f32, f32, f32)>;

/// "Path deform" (0x7ba930): the paths of an object type laid onto its
/// `[crossing_heightdeformation]` mesh. A path's start is raised by the ground under it,
/// its end comes to lie on the ground under the end, and at either end the gradient takes
/// the ground's slope along the path and the cant its slope across. Where the ground
/// misses the start nothing changes there; where it misses the end the end keeps the
/// height the path had.
pub fn deform_specs(specs: &mut [ObjectPathSpec], ground: ObjectGround<'_>) {
    for p in specs {
        let flat = SplineCurve {
            start: DVec3::new(p.pos[0] as f64, p.pos[1] as f64, p.pos[2] as f64),
            ..object_curve(p, DVec3::ZERO, 0.0, (1.0, 1.0))
        };
        let end = flat.end_point();
        let slopes = |heading_deg: f64, sx: f32, sy: f32| {
            let (s, c) = heading_deg.to_radians().sin_cos();
            let (s, c) = (s as f32, c as f32);
            (sx * s + sy * c, -(sx * c - sy * s))
        };
        if let Some((h, sx, sy)) = ground(p.pos[0], p.pos[1]) {
            let (along, cant) = slopes(flat.heading_at(0.0), sx, sy);
            p.pos[2] += h;
            p.grad_start += along;
            p.cant_start += cant;
        }
        let mut rise = end.z as f32 - p.pos[2];
        if let Some((h, sx, sy)) = ground(end.x as f32, end.y as f32) {
            let (along, cant) = slopes(flat.heading_at(flat.length), sx, sy);
            rise += h;
            p.grad_end += along;
            p.cant_end += cant;
        }
        p.delta_h = Some(rise);
    }
}

/// The helper curve of an object's path, the object standing at `pos` with that heading. An
/// object path's gradients and cants are rises per metre, a spline's per cent.
fn object_curve(
    p: &ObjectPathSpec,
    pos: DVec3,
    heading_deg: f64,
    scale: (f64, f64),
) -> SplineCurve {
    let (sh, ch) = heading_deg.to_radians().sin_cos();
    let (x, y) = (p.pos[0] as f64, p.pos[1] as f64);
    let (ph, pc) = (p.heading_deg as f64 + heading_deg).to_radians().sin_cos();
    let along = (ph * scale.0).hypot(pc * scale.1);
    SplineCurve {
        start: DVec3::new(
            pos.x + (x * ch + y * sh) * scale.0,
            pos.y + (y * ch - x * sh) * scale.1,
            pos.z + p.pos[2] as f64,
        ),
        heading_deg: p.heading_deg as f64 + heading_deg,
        length: p.length as f64 * along,
        radius: p.radius as f64 * along,
        grad_start: 100.0 * p.grad_start as f64,
        grad_end: 100.0 * p.grad_end as f64,
        delta_h: p.delta_h.map(f64::from),
        cant_start: 100.0 * p.cant_start as f64,
        cant_end: 100.0 * p.cant_end as f64,
        skew_start: 0.0,
        skew_end: 0.0,
        tex_offset: 0.0,
        seed: 0,
        half_cant_width: OBJECT_HALF_CANT_WIDTH,
    }
}

/// The paths of a spline type as the `.sli` lists them.
pub fn spline_specs(def: &Spline) -> Vec<SplinePathSpec> {
    def.paths
        .iter()
        .map(|p| SplinePathSpec {
            typ: p.kind.clamp(0, 255) as u8,
            offset_x: p.start[0],
            offset_y: p.start[2],
            width: p.width,
            reverse: p.direction.clamp(0, 2) as u8,
        })
        .collect()
}

/// The paths of an object type as the `.sco` lists them; a path with too few values keeps
/// its place in the list with length 0.
pub fn object_specs(sco: &SceneryObject) -> Vec<ObjectPathSpec> {
    sco.paths
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let v = |k: usize| p.params.get(k).copied().unwrap_or(0.0);
            ObjectPathSpec {
                typ: p.kind.clamp(0, 255) as u8,
                pos: [v(0), v(1), v(2)],
                heading_deg: v(3),
                radius: v(4),
                length: if p.params.len() < 11 { 0.0 } else { v(5) },
                grad_start: v(6),
                grad_end: v(7),
                width: p.width,
                reverse: p.direction.clamp(0, 2) as u8,
                blinker: v(11) as i8,
                switchdir: sco
                    .path_switch_dir
                    .get(i)
                    .copied()
                    .flatten()
                    .map_or(-1, |d| d as i8),
                crossingproblem: sco.path_crossing_problem.get(i).copied().unwrap_or(false),
                ampel: sco.path_traffic_light.get(i).copied().unwrap_or(-1),
                delta_h: None,
                cant_start: 0.0,
                cant_end: 0.0,
            }
        })
        .collect()
}

/// `TMapKachel`'s part of the network: its `PathSegments` and `PathGroups`.
#[derive(Debug, Clone)]
pub struct Tile {
    pub coord: (i32, i32),
    pub loaded: bool,
    pub paths: Vec<PathSegment>,
    pub groups: Vec<PathGroup>,
}

#[derive(Debug, Clone, Default)]
pub struct Network {
    pub tiles: Vec<Tile>,
    by_coord: HashMap<(i32, i32), u32>,
    /// `TPathInfo.reservePaths` of every body (§1.6).
    held: HashMap<ActorId, Vec<PathId>>,
    /// `TMap.LHT`: left-hand traffic.
    pub lht: bool,
    /// `TMap.ignore_truckflags` (§3.11).
    pub ignore_truckflags: bool,
    /// `TMap.maxspeed`: the speed limit without a `[rule]` (km/h, §3.2).
    pub maxspeed: f32,
    /// Switches and signal routes (§8.2, §8.3).
    pub rail: Rail,
}

struct End {
    path: PathId,
    coord: (i32, i32),
    typ: u8,
    pos: DVec3,
    /// Heading into the path (0x7213a6, 0x72141f).
    inward: f64,
}

impl Network {
    pub fn new() -> Network {
        Network {
            maxspeed: 50.0,
            ..Network::default()
        }
    }

    /// The map's tiles in the order of its `global.cfg`, which numbers them as Omsi.exe
    /// does: each gets its index now and stays unloaded until it comes.
    pub fn reserve(&mut self, coords: &[(i32, i32)]) {
        for &coord in coords {
            if self.by_coord.contains_key(&coord) {
                continue;
            }
            let t = self.tiles.len() as u32;
            self.tiles.push(Tile {
                coord,
                loaded: false,
                paths: Vec::new(),
                groups: Vec::new(),
            });
            self.by_coord.insert(coord, t);
        }
    }

    /// The index of the tile at `coord`, made (loaded and empty) if the network has none.
    pub fn tile(&mut self, coord: (i32, i32)) -> u32 {
        if let Some(&t) = self.by_coord.get(&coord) {
            self.tiles[t as usize].loaded = true;
            return t;
        }
        let t = self.tiles.len() as u32;
        self.tiles.push(Tile {
            coord,
            loaded: true,
            paths: Vec::new(),
            groups: Vec::new(),
        });
        self.by_coord.insert(coord, t);
        t
    }

    /// Empties a tile (`RefreshPathSegments` frees its segments and groups, §1.3) and marks
    /// it unloaded; `post_calc` has to follow.
    pub fn unload_tile(&mut self, tile: u32) {
        let Some(t) = self.tiles.get_mut(tile as usize) else {
            return;
        };
        t.loaded = false;
        t.paths.clear();
        t.groups.clear();
        for held in self.held.values_mut() {
            held.retain(|p| p.tile != tile);
        }
    }

    /// The tile at `coord`, if the network has it.
    pub fn tile_at(&self, coord: (i32, i32)) -> Option<u32> {
        self.by_coord.get(&coord).copied()
    }

    /// `TMapKachel.loaded` (and not `threadloading`, which this network does not carry).
    pub fn tile_loaded(&self, tile: u32) -> bool {
        self.tiles.get(tile as usize).is_some_and(|t| t.loaded)
    }

    /// The path a timetable file names: `path` of the spline or object `parent_id` on `tile`.
    pub fn find_path(&self, tile: u32, parent_id: i64, path: u32) -> Option<PathId> {
        let t = self.tiles.get(tile as usize)?;
        t.paths
            .iter()
            .position(|p| p.parent_id == parent_id && p.parent_path == path)
            .map(|i| PathId {
                tile,
                path: i as u32,
            })
    }

    /// `TTrafficPathManager.PathSegment(TPathID)`: none for an index out of range.
    pub fn path(&self, id: PathId) -> Option<&PathSegment> {
        self.tiles
            .get(id.tile as usize)?
            .paths
            .get(id.path as usize)
    }

    pub fn path_mut(&mut self, id: PathId) -> Option<&mut PathSegment> {
        self.tiles
            .get_mut(id.tile as usize)?
            .paths
            .get_mut(id.path as usize)
    }

    pub fn set_surfaced(&mut self, id: GroupId) {
        let t = self.tiles.get_mut(id.tile as usize);
        if let Some(g) = t.and_then(|t| t.groups.get_mut(id.group as usize)) {
            g.surfaced = true;
        }
    }

    pub fn group(&self, id: GroupId) -> Option<&PathGroup> {
        self.tiles
            .get(id.tile as usize)?
            .groups
            .get(id.group as usize)
    }

    /// Every path of the loaded tiles, in tile and list order.
    pub fn path_ids(&self) -> impl Iterator<Item = PathId> + '_ {
        self.tiles
            .iter()
            .enumerate()
            .filter(|(_, t)| t.loaded)
            .flat_map(|(ti, t)| {
                (0..t.paths.len() as u32).map(move |path| PathId {
                    tile: ti as u32,
                    path,
                })
            })
    }

    fn new_group(&mut self, tile: u32, kind: GroupKind, parent_id: i64) -> GroupId {
        let t = &mut self.tiles[tile as usize];
        t.groups.push(PathGroup {
            surfaced: kind == GroupKind::Spline,
            kind,
            parent_id,
            paths: Vec::new(),
            occupancy: Vec::new(),
            crossed: false,
        });
        GroupId {
            tile,
            group: t.groups.len() as u32 - 1,
        }
    }

    fn push_path(&mut self, group: GroupId, mut seg: PathSegment) -> PathId {
        let t = &mut self.tiles[group.tile as usize];
        let id = PathId {
            tile: group.tile,
            path: t.paths.len() as u32,
        };
        let g = &mut t.groups[group.group as usize];
        seg.group = group;
        seg.group_path = g.paths.len() as u32;
        g.paths.push(id);
        t.paths.push(seg);
        id
    }

    /// §1.3: the paths of one spline segment. `curve` is the segment in world coordinates;
    /// a mirrored spline has its offsets negated and `reverse` 0 and 1 swapped. Consecutive
    /// paths of the same type and direction become lane neighbours.
    pub fn add_spline(
        &mut self,
        tile: u32,
        id: i64,
        curve: SplineCurve,
        mirror: bool,
        paths: &[SplinePathSpec],
        rules: &[MapRule],
    ) -> Vec<PathId> {
        if paths.is_empty() {
            return Vec::new();
        }
        let group = self.new_group(tile, GroupKind::Spline, id);
        let side = if mirror { -1.0 } else { 1.0 };
        let mut ids = Vec::with_capacity(paths.len());
        for (i, p) in paths.iter().enumerate() {
            let reverse = match (p.reverse, mirror) {
                (0, true) => 1,
                (1, true) => 0,
                (r, _) => r,
            };
            let mut seg = blank_segment(id, i as u32, p.typ, curve, group);
            seg.offset_x = side * p.offset_x;
            seg.offset_y = p.offset_y;
            seg.width = p.width;
            seg.length = curve.length as f32;
            seg.reverse = reverse;
            seg.rule = PathRule::from_map(rules, i);
            ids.push(self.push_path(group, seg));
        }
        for i in 1..ids.len() {
            let (a, b) = (ids[i - 1], ids[i]);
            let same = {
                let (pa, pb) = (self.path(a).unwrap(), self.path(b).unwrap());
                pa.typ == pb.typ && pa.reverse == pb.reverse
            };
            if same {
                self.path_mut(b).unwrap().next_l = Some(a);
                self.path_mut(a).unwrap().next_r = Some(b);
            }
        }
        ids
    }

    /// §1.3: the paths of one placed object. `pos` is the object in world coordinates,
    /// `heading_deg` its heading; `lights` the program of its type (§4.3): a path whose
    /// `[use_traffic_light]` names one of its lights is tied to it.
    pub fn add_object(
        &mut self,
        tile: u32,
        id: i64,
        pos: DVec3,
        heading_deg: f64,
        paths: &[ObjectPathSpec],
        rules: &[MapRule],
        lights: Option<&LightProgram>,
    ) -> Vec<PathId> {
        self.add_object_scaled(
            tile,
            id,
            (pos, heading_deg, (1.0, 1.0)),
            paths,
            rules,
            lights,
        )
    }

    /// As [`Network::add_object`] on a tile whose contents are laid out `scale` times as
    /// wide and as high as its files say (a `[worldcoordinates]` map's tile on the one grid):
    /// the paths lie where the tile's frame, carried on past the object's origin, puts them,
    /// which is where the splines of the tiles around meet them.
    pub fn add_object_scaled(
        &mut self,
        tile: u32,
        id: i64,
        (pos, heading_deg, scale): (DVec3, f64, (f64, f64)),
        paths: &[ObjectPathSpec],
        rules: &[MapRule],
        lights: Option<&LightProgram>,
    ) -> Vec<PathId> {
        if paths.is_empty() {
            return Vec::new();
        }
        let group = self.new_group(tile, GroupKind::Object, id);
        let mut ids = Vec::with_capacity(paths.len());
        for (i, p) in paths.iter().enumerate() {
            let curve = object_curve(p, pos, heading_deg, scale);
            let mut seg = blank_segment(id, i as u32, p.typ, curve, group);
            seg.width = p.width;
            seg.length = curve.length as f32;
            seg.reverse = p.reverse;
            seg.blinker = p.blinker;
            seg.switchdir = p.switchdir;
            seg.crossingproblem = p.crossingproblem;
            seg.rule = PathRule::from_map(rules, i);
            let light = usize::try_from(p.ampel)
                .ok()
                .and_then(|i| lights?.lights.get(i));
            if let Some(l) = light {
                seg.light = Some(LightLink {
                    index: p.ampel as u32,
                    approach_dist: Some(l.approach_dist),
                });
            }
            ids.push(self.push_path(group, seg));
        }
        ids
    }

    /// §1.4 `PathSegmentPostCalc`: joins the ends that meet, then the parallel and crossing
    /// lists of every object's group. Reservations are dropped: the look aheads remake them.
    pub fn post_calc(&mut self) {
        for t in &mut self.tiles {
            for p in &mut t.paths {
                p.next.clear();
                p.previous.clear();
                p.parallel.clear();
                p.reservations.clear();
            }
        }
        self.held.clear();
        self.join_ends();
        let groups: Vec<GroupId> = self
            .tiles
            .iter()
            .enumerate()
            .filter(|(_, t)| t.loaded)
            .flat_map(|(ti, t)| {
                (0..t.groups.len() as u32).map(move |group| GroupId {
                    tile: ti as u32,
                    group,
                })
            })
            .collect();
        for g in groups {
            if self.group(g).is_some_and(|g| g.kind == GroupKind::Object) {
                self.refresh_parallel(g);
                let at = &mut self.tiles[g.tile as usize].groups[g.group as usize];
                if !std::mem::replace(&mut at.crossed, true) {
                    self.refresh_crossing(g);
                }
            }
        }
    }

    fn ends(&self) -> Vec<End> {
        let mut out = Vec::new();
        for id in self.path_ids() {
            let seg = self.path(id).unwrap();
            let coord = self.tiles[id.tile as usize].coord;
            out.push(End {
                path: id,
                coord,
                typ: seg.typ,
                pos: seg.centre(0.0),
                inward: seg.heading(0.0),
            });
            out.push(End {
                path: id,
                coord,
                typ: seg.typ,
                pos: seg.centre(seg.length),
                inward: seg.heading(seg.length) + std::f64::consts::PI,
            });
        }
        out
    }

    /// §1.4, 0x721588..0x721da8. End `2k` is the start of path `k`, `2k + 1` its end; the
    /// pairs are taken in the order of Omsi.exe's two loops so the link lists come out in
    /// its order.
    fn join_ends(&mut self) {
        let ends = self.ends();
        let cell = |p: DVec3| ((p.x).floor() as i64, (p.y).floor() as i64);
        let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        for (i, e) in ends.iter().enumerate() {
            grid.entry(cell(e.pos)).or_default().push(i as u32);
        }
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        for (i, a) in ends.iter().enumerate() {
            let (cx, cy) = cell(a.pos);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    let Some(list) = grid.get(&(cx + dx, cy + dy)) else {
                        continue;
                    };
                    for &j in list.iter().filter(|&&j| j as usize > i) {
                        if ends_meet(a, &ends[j as usize]) {
                            pairs.push((i as u32, j));
                        }
                    }
                }
            }
        }
        pairs.sort_unstable();
        for (i, j) in pairs {
            let (a, b) = (ends[i as usize].path, ends[j as usize].path);
            let (a_start, b_start) = (i % 2 == 0, j % 2 == 0);
            self.add_link(a, a_start, b, a_start == b_start);
            self.add_link(b, b_start, a, a_start == b_start);
        }
    }

    /// The road path ends nothing joins, each with the nearest other such end within `reach`.
    pub fn open_ends(&self, reach: f64) -> Vec<String> {
        let ends = self.ends();
        let open: Vec<&End> = ends
            .iter()
            .enumerate()
            .filter(|(i, e)| {
                let s = self.path(e.path).unwrap();
                e.typ == 0
                    && if i % 2 == 0 {
                        s.previous.is_empty()
                    } else {
                        s.next.is_empty()
                    }
            })
            .map(|(_, e)| e)
            .collect();
        let mut out = Vec::new();
        for (i, a) in open.iter().enumerate() {
            let best = open
                .iter()
                .enumerate()
                .filter(|(j, b)| *j > i && b.path != a.path)
                .map(|(_, b)| ((a.pos - b.pos).length(), b))
                .filter(|(d, _)| *d <= reach)
                .min_by(|x, y| x.0.total_cmp(&y.0));
            if let Some((d, b)) = best {
                let (sa, sb) = (self.path(a.path).unwrap(), self.path(b.path).unwrap());
                out.push(format!(
                    "({:.1}, {:.1}, {:.2}) tile {:?} parent {} path {} len {:.1} | ({:.1}, {:.1}, {:.2}) tile {:?} parent {} path {} len {:.1} | gap {:.2} dz {:.2} angle {:.0}",
                    a.pos.x, a.pos.y, a.pos.z, a.coord, sa.parent_id, sa.parent_path, sa.length,
                    b.pos.x, b.pos.y, b.pos.z, b.coord, sb.parent_id, sb.parent_path, sb.length,
                    d, b.pos.z - a.pos.z, wrap_pi(a.inward - b.inward).to_degrees()
                ));
            }
        }
        out
    }

    /// Every road end without a link, with the nearest end of another parent.
    pub fn loose_ends(&self) -> Vec<String> {
        let ends = self.ends();
        let mut out = Vec::new();
        for (i, a) in ends.iter().enumerate() {
            let s = self.path(a.path).unwrap();
            let start = i % 2 == 0;
            let open = if start {
                s.previous.is_empty()
            } else {
                s.next.is_empty()
            };
            if a.typ != 0 || !open {
                continue;
            }
            let best = ends
                .iter()
                .enumerate()
                .filter(|(_, b)| b.typ == 0 && self.path(b.path).unwrap().parent_id != s.parent_id)
                .map(|(j, b)| ((a.pos - b.pos).length(), j, b))
                .min_by(|x, y| x.0.total_cmp(&y.0));
            let near = best.map_or(String::new(), |(d, j, b)| {
                let sb = self.path(b.path).unwrap();
                format!(
                    "nearest {:.2} m dz {:.2}: {} of parent {} path {} rev {} links {}",
                    d,
                    b.pos.z - a.pos.z,
                    if j % 2 == 0 { "start" } else { "end" },
                    sb.parent_id,
                    sb.parent_path,
                    sb.reverse,
                    if j % 2 == 0 {
                        sb.previous.len()
                    } else {
                        sb.next.len()
                    }
                )
            });
            out.push(format!(
                "({:.1}, {:.1}, {:.2}) {} of parent {} path {} rev {} len {:.1} crossing {} | {near}",
                a.pos.x,
                a.pos.y,
                a.pos.z,
                if start { "start" } else { "end" },
                s.parent_id,
                s.parent_path,
                s.reverse,
                s.length,
                !s.crossings.is_empty()
            ));
        }
        out
    }

    fn add_link(&mut self, at: PathId, at_start: bool, to: PathId, rev: bool) {
        let seg = self.path_mut(at).unwrap();
        let list = if at_start {
            &mut seg.previous
        } else {
            &mut seg.next
        };
        if !list.iter().any(|l| l.path == to) {
            list.push(PathLink { path: to, rev });
        }
    }

    /// §1.4 `TPathGroup.RefreshParallel`: through a path's first link at each end to the
    /// path B there, the other paths B meets at that joint.
    fn refresh_parallel(&mut self, group: GroupId) {
        let paths = self.group(group).unwrap().paths.clone();
        for a in paths {
            let seg = self.path(a).unwrap();
            let mut found: Vec<PathId> = Vec::new();
            for (link, b_end_side) in [(seg.next.first(), false), (seg.previous.first(), true)] {
                let Some(link) = link else { continue };
                let Some(b) = self.path(link.path) else {
                    continue;
                };
                // (B is met at its start when the link runs on the same way from A's end)
                let at_b_start = link.rev == b_end_side;
                let list = if at_b_start { &b.previous } else { &b.next };
                for l in list {
                    if l.path != a && !found.contains(&l.path) {
                        found.push(l.path);
                    }
                }
            }
            self.path_mut(a).unwrap().parallel = found;
        }
    }

    /// §1.4 `TPathGroup.RefreshCrossing` (0x71178c): every pair of the group's paths that
    /// are not linked directly and whose outlines cut each other.
    fn refresh_crossing(&mut self, group: GroupId) {
        let paths = self.group(group).unwrap().paths.clone();
        for &p in &paths {
            let seg = self.path_mut(p).unwrap();
            seg.crossings.clear();
            seg.crossing_min = seg.length;
            seg.crossing_max = 0.0;
        }
        let mut made = super::crossing::Outlines::default();
        for (i, &a) in paths.iter().enumerate() {
            for (j, &b) in paths.iter().enumerate().skip(i + 1) {
                let (sa, sb) = (self.path(a).unwrap(), self.path(b).unwrap());
                if sa.next.iter().chain(&sa.previous).any(|l| l.path == b) {
                    continue;
                }
                let Some(span) = super::crossing::calc_crossing_of(&mut made, (i, sa), (j, sb))
                else {
                    continue;
                };
                let parallel = [sa.heading(0.0), sa.heading(sa.length)].iter().all(|ha| {
                    [sb.heading(0.0), sb.heading(sb.length)]
                        .iter()
                        .all(|hb| wrap_pi(ha - hb).abs() < std::f64::consts::FRAC_PI_2)
                });
                self.add_crossing(a, b, parallel, span.a_min, span.a_max);
                self.add_crossing(b, a, parallel, span.b_min, span.b_max);
            }
        }
    }

    /// 0x711668.
    fn add_crossing(&mut self, at: PathId, other: PathId, parallel: bool, min: f32, max: f32) {
        let seg = self.path_mut(at).unwrap();
        seg.crossings.push(PathCrossing { other, parallel });
        seg.crossing_min = seg.crossing_min.min(min);
        seg.crossing_max = seg.crossing_max.max(max);
    }

    /// §1.5 `ClearAllBelegungenAndDens`.
    pub fn clear_occupancy(&mut self) {
        for t in &mut self.tiles {
            for g in &mut t.groups {
                g.occupancy.clear();
            }
        }
    }

    /// §1.5 `AddBelegung`: lists the body on its path's group and sets its `on_crossing`.
    pub fn add_occupancy(&mut self, info: &mut PathInfo) {
        let Some(seg) = self.path(info.path) else {
            return;
        };
        let turn = if info.reverse {
            std::f32::consts::PI
        } else {
            0.0
        };
        let (s, c) = (-(info.hdg + turn)).sin_cos();
        let (mut xmin, mut xmax, mut zmin, mut zmax) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for (x, z) in [
            (info.x_l, info.z_b),
            (info.x_l, info.z_f),
            (info.x_r, info.z_b),
            (info.x_r, info.z_f),
        ] {
            let (px, pz) = (
                x * c + z * s + info.path_pos.x,
                -x * s + z * c + info.path_pos.z,
            );
            xmin = xmin.min(px);
            xmax = xmax.max(px);
            zmin = zmin.min(pz);
            zmax = zmax.max(pz);
        }
        let (back, front) = if info.reverse {
            (info.path_pos.z - info.z_f, info.path_pos.z - info.z_b)
        } else {
            (info.path_pos.z + info.z_b, info.path_pos.z + info.z_f)
        };
        info.on_crossing = front > seg.crossing_min && back < seg.crossing_max;
        let group = seg.group;
        self.tiles[group.tile as usize].groups[group.group as usize]
            .occupancy
            .push(Occupancy {
                actor: info.id,
                path: info.path,
                xmin,
                xmax,
                zmin,
                zmax,
            });
    }

    /// §1.6 `TPathSegment.AddReservation` plus the body's `reservePaths` entry.
    pub fn hold(&mut self, actor: ActorId, path: PathId, reserve: Option<u8>) {
        self.held.entry(actor).or_default().push(path);
        if let (Some(typ), Some(seg)) = (reserve, self.path_mut(path)) {
            seg.reservations.push(Reservation { actor, typ });
        }
    }

    /// §1.6 release (0x7168d0): takes back every reservation the body holds. Also for a
    /// body that leaves the network.
    pub fn release(&mut self, actor: ActorId) {
        let Some(held) = self.held.remove(&actor) else {
            return;
        };
        for path in held {
            if let Some(seg) = self.path_mut(path) {
                if let Some(i) = seg.reservations.iter().position(|r| r.actor == actor) {
                    seg.reservations.remove(i);
                }
            }
        }
    }

    /// `TPathInfo.reservePaths`.
    pub fn held_by(&self, actor: ActorId) -> &[PathId] {
        self.held.get(&actor).map_or(&[], |v| v.as_slice())
    }

    /// The type of the body's reservation on `path`, if it has one.
    pub fn reservation(&self, actor: ActorId, path: PathId) -> Option<u8> {
        self.path(path)?
            .reservations
            .iter()
            .find(|r| r.actor == actor)
            .map(|r| r.typ)
    }
}

/// §1.4: same type, same or neighbouring tiles, within 0.2 m, and not pointing into their
/// paths less than 66° apart (0x721581..0x7218e1).
fn ends_meet(a: &End, b: &End) -> bool {
    a.path != b.path
        && a.typ == b.typ
        && (a.coord.0 - b.coord.0).abs() <= 1
        && (a.coord.1 - b.coord.1).abs() <= 1
        && (a.pos - b.pos).length() <= JOIN_DISTANCE
        && wrap_pi(a.inward - b.inward).abs() >= JOIN_MIN_ANGLE
}

fn blank_segment(
    parent_id: i64,
    parent_path: u32,
    typ: u8,
    curve: SplineCurve,
    group: GroupId,
) -> PathSegment {
    PathSegment {
        parent_id,
        parent_path,
        typ,
        offset_x: 0.0,
        offset_y: 0.0,
        width: 0.0,
        length: 0.0,
        reverse: 0,
        next: Vec::new(),
        previous: Vec::new(),
        next_l: None,
        next_r: None,
        group,
        group_path: 0,
        blinker: 0,
        switchdir: -1,
        crossingproblem: false,
        blockiert: 0,
        light: None,
        request: false,
        rule: PathRule::default(),
        parallel: Vec::new(),
        crossings: Vec::new(),
        crossing_min: 0.0,
        crossing_max: 0.0,
        reservations: Vec::new(),
        v_temp_max: 0.0,
        routes: Vec::new(),
        rail_enh: None,
        curve,
    }
}

/// The horizontal part of a world point.
pub(super) fn flat(p: DVec3) -> DVec2 {
    p.truncate()
}
