//! The place of every tile in `global.cfg`'s `[map]` list: Omsi.exe keeps its tiles in that
//! order (0x77b6e0) and draws them in it (0x78ee90).

use std::collections::HashMap;
use std::sync::RwLock;

static ORDER: RwLock<Option<(f64, HashMap<(i32, i32), u32>)>> = RwLock::new(None);

pub fn set(tile_size: f64, tiles: impl Iterator<Item = (i32, i32)>) {
    let mut map = HashMap::new();
    for (i, t) in tiles.enumerate() {
        map.entry(t).or_insert(i as u32);
    }
    *ORDER.write().unwrap_or_else(|e| e.into_inner()) = Some((tile_size, map));
}

/// The place in the list of the tile a point in world metres lies on; the last place for a
/// point on no tile.
pub fn rank(x: f64, y: f64) -> u32 {
    let order = ORDER.read().unwrap_or_else(|e| e.into_inner());
    let Some((size, map)) = order.as_ref() else {
        return u32::MAX;
    };
    let key = (
        (x / size + 1e-6).floor() as i32,
        (y / size + 1e-6).floor() as i32,
    );
    map.get(&key).copied().unwrap_or(u32::MAX)
}
