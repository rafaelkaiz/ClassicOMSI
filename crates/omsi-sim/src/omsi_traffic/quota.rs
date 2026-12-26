//! A network session's random cars, shared out: every player has their part of the cap round
//! them, and players whose near tiles touch have theirs together. Not from Omsi.exe, which
//! has one player.

type Tile = (i32, i32);

fn touching(a: Tile, b: Tile) -> bool {
    (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1
}

/// The players by the place they share: a player belongs to the group of any player on the
/// same tile or the one next to it.
pub(super) fn groups(players: &[Tile]) -> Vec<Vec<Tile>> {
    let mut groups: Vec<Vec<Tile>> = Vec::new();
    for &p in players {
        let mut mine = vec![p];
        let mut rest = Vec::new();
        for g in groups {
            if g.iter().any(|m| touching(*m, p)) {
                mine.extend(g);
            } else {
                rest.push(g);
            }
        }
        rest.push(mine);
        groups = rest;
    }
    groups
}

/// The group a tile's cars count for: the first with a player on it or next to it.
pub(super) fn group_of(groups: &[Vec<Tile>], tile: Tile) -> Option<usize> {
    groups
        .iter()
        .position(|g| g.iter().any(|m| touching(*m, tile)))
}

/// The cars a group of `members` out of `players` may have, of `cap` for the session.
pub(super) fn part(cap: u32, members: usize, players: usize) -> u32 {
    let part = (cap as u64 * members as u64).div_ceil(players.max(1) as u64);
    part.max(1) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_side_by_side_are_one_group_and_far_ones_their_own() {
        let g = groups(&[(0, 0), (0, 1), (5, 5), (0, 2), (9, 9)]);
        let mut sizes: Vec<usize> = g.iter().map(Vec::len).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, [1, 1, 3]);
        let of = |t| group_of(&g, t).map(|i| g[i].len());
        assert_eq!(of((1, 3)), Some(3));
        assert_eq!(of((6, 4)), Some(1));
        assert_eq!(of((3, 3)), None);
    }

    #[test]
    fn the_cap_is_shared_by_heads_and_nobody_is_left_without() {
        assert_eq!(part(75, 1, 1), 75);
        assert_eq!(part(75, 1, 3), 25);
        assert_eq!(part(75, 2, 3), 50);
        assert_eq!(part(40, 1, 3), 14);
        assert_eq!(part(1, 1, 8), 1);
    }
}
