//! Which parking spaces of a tile get their parked car: each one with the chance the options
//! give, as Omsi.exe fills them (0x79ca17: `Random(100) < AIMaxCountParked`).

/// Does space `key` get its car at `percent` (the same draw every time the tile comes in)?
pub fn space_taken(key: i64, percent: f64) -> bool {
    let h = (key as u64 ^ 0x5bd1_e995_7f4a_7c15)
        .wrapping_mul(0xd6e8_feb8_6659_fd93)
        .rotate_left(29)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15);
    ((h >> 11) as f64 / (1u64 << 53) as f64) * 100.0 < percent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spaces_are_filled_by_the_percentage() {
        let taken = |percent: f64| {
            (0..10_000i64)
                .filter(|&k| space_taken(k * 7 + 3, percent))
                .count()
        };
        assert_eq!(taken(0.0), 0);
        assert_eq!(taken(100.0), 10_000);
        for percent in [10, 35, 75] {
            let n = taken(percent as f64);
            assert!(n.abs_diff(percent * 100) < 200, "{n} at {percent} %");
        }
        assert!((0..1000).all(|k| !space_taken(k, 10.0) || space_taken(k, 35.0)));
    }
}
