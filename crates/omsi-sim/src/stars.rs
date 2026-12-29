use crate::clock::SimClock;
use crate::daylight::SunPlace;
use glam::{Mat3, Vec3};

pub const STAR_COUNT: usize = 2048;
pub const STAR_MAP_SIZE: u32 = 1024;
const STAR_MAP_REACH: f32 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Star {
    pub dir: Vec3,
    pub size: f32,
    pub rgb: [u8; 3],
}

fn class_colour(class: char) -> [f32; 3] {
    match class {
        'O' => [209.0, 198.0, 255.0],
        'W' => [215.0, 205.0, 255.0],
        'B' => [224.0, 217.0, 255.0],
        'A' => [240.0, 244.0, 255.0],
        'F' => [254.0, 255.0, 225.0],
        'G' => [255.0, 252.0, 185.0],
        'K' => [255.0, 228.0, 147.0],
        'M' => [255.0, 198.0, 147.0],
        _ => [255.0, 255.0, 255.0],
    }
}

pub fn parse_stars(text: &str) -> Vec<Star> {
    let mut stars = Vec::new();
    for line in text.lines() {
        if stars.len() >= STAR_COUNT {
            break;
        }
        let mut f = line.split('\t');
        let (Some(ra), Some(dec), Some(b), Some(class)) = (f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let (Ok(ra), Ok(dec), Ok(b)) = (
            ra.trim().parse::<f32>(),
            dec.trim().parse::<f32>(),
            b.trim().parse::<f32>(),
        ) else {
            continue;
        };
        let (ra, dec) = (ra.to_radians(), dec.to_radians());
        let s = 4.0 * b.max(0.0).sqrt();
        let light = s.min(1.0);
        let c = class_colour(class.trim().chars().next().unwrap_or(' '));
        stars.push(Star {
            dir: Vec3::new(dec.cos() * ra.sin(), dec.sin(), dec.cos() * ra.cos()),
            size: s.clamp(1.0, 2.0),
            rgb: c.map(|v| (v * light).round() as u8),
        });
    }
    stars
}

fn map_place(dir: Vec3, south: bool) -> [f32; 2] {
    let y = if south { -dir.y } else { dir.y };
    let f = (2.0 / (1.0 + y).max(1e-6)).sqrt();
    let n = STAR_MAP_SIZE as f32;
    [
        (0.5 + dir.x * f / (2.0 * STAR_MAP_REACH)) * n,
        (0.5 + dir.z * f / (2.0 * STAR_MAP_REACH)) * n,
    ]
}

pub fn star_map(stars: &[Star]) -> Vec<u8> {
    let n = STAR_MAP_SIZE as usize;
    let mut map = vec![0u8; 2 * n * n * 4];
    for s in stars.iter().rev() {
        for south in [false, true] {
            let y = if south { -s.dir.y } else { s.dir.y };
            if y < -0.05 {
                continue;
            }
            let [u, v] = map_place(s.dir, south);
            if u < 0.0 || v < 0.0 || u >= n as f32 || v >= n as f32 {
                continue;
            }
            let (cx, cy) = (u as usize, v as usize);
            let ox = ((u.fract() * 8.0) as u8).min(7);
            let oy = ((v.fract() * 8.0) as u8).min(7);
            let sz = (((s.size - 1.0) * 3.0).round() as u8).min(3);
            let i = (cy * 2 * n + cx + if south { n } else { 0 }) * 4;
            map[i..i + 3].copy_from_slice(&s.rgb);
            map[i + 3] = ox | oy << 3 | sz << 6;
        }
    }
    map
}

pub fn star_frame(clock: &SimClock, place: &SunPlace) -> Mat3 {
    let hours = clock.day_of_year as f64 * 24.0 / 365.0 + 6.69 + clock.time / 3600.0
        - place.timezone
        - place.dst_hours(clock);
    let turn = (hours * std::f64::consts::TAU / 24.0 + place.lon_deg.to_radians()) as f32;
    let tip = (std::f64::consts::FRAC_PI_2 - place.lat_deg.to_radians()) as f32;
    let (st, ct) = turn.sin_cos();
    let (sp, cp) = tip.sin_cos();
    let world = |v: Vec3| {
        let (x, y, z) = (v.x * ct + v.z * st, v.y, -v.x * st + v.z * ct);
        Vec3::new(x, y * sp + z * cp, y * cp - z * sp)
    };
    Mat3::from_cols(world(Vec3::X), world(Vec3::Y), world(Vec3::Z))
}

pub fn star_light(sky_light: f32) -> f32 {
    let d = (1.5 * sky_light).min(1.0) - 1.0;
    d * d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_star_has_its_class_colour_and_size_by_its_brightness() {
        let stars =
            parse_stars("101.29\t-16.72\t3.837072455\tA\n99.71\t39.9\t0.008317638\tB\nbad\n");
        assert_eq!(stars.len(), 2);
        assert_eq!(stars[0].rgb, [240, 244, 255]);
        assert_eq!(stars[0].size, 2.0);
        assert_eq!(stars[1].size, 1.0);
        assert_eq!(stars[1].rgb, [82, 79, 93]);
        assert!((stars[0].dir.length() - 1.0).abs() < 1e-5);
        assert!((stars[0].dir.y - (-16.72f32).to_radians().sin()).abs() < 1e-5);
    }

    #[test]
    fn no_more_stars_than_omsi_reads() {
        let text = "10\t10\t0.5\tG\n".repeat(STAR_COUNT + 50);
        assert_eq!(parse_stars(&text).len(), STAR_COUNT);
    }

    fn decoded(map: &[u8], cx: usize, cy: usize, south: bool) -> Vec3 {
        let n = STAR_MAP_SIZE as usize;
        let a = map[(cy * 2 * n + cx + if south { n } else { 0 }) * 4 + 3];
        let u = (cx as f32 + ((a & 7) as f32 + 0.5) / 8.0) / n as f32;
        let v = (cy as f32 + ((a >> 3 & 7) as f32 + 0.5) / 8.0) / n as f32;
        let p = [
            (u - 0.5) * 2.0 * STAR_MAP_REACH,
            (v - 0.5) * 2.0 * STAR_MAP_REACH,
        ];
        let r2 = p[0] * p[0] + p[1] * p[1];
        let s = (1.0 - r2 / 4.0).max(0.0).sqrt();
        let y = 1.0 - r2 / 2.0;
        Vec3::new(p[0] * s, if south { -y } else { y }, p[1] * s)
    }

    #[test]
    fn the_map_gives_every_star_back_within_a_pixel() {
        let stars = parse_stars(
            "37.95\t89.26\t0.15\tF\n101.29\t-16.72\t3.8\tA\n200\t0.5\t0.1\tK\n310\t-70\t0.02\tM\n",
        );
        let map = star_map(&stars);
        for s in &stars {
            for south in [false, true] {
                let y = if south { -s.dir.y } else { s.dir.y };
                if y < -0.05 {
                    continue;
                }
                let [u, v] = map_place(s.dir, south);
                let back = decoded(&map, u as usize, v as usize, south);
                assert!(
                    (back - s.dir).length() < 0.0005,
                    "{:?} came back as {back:?}",
                    s.dir
                );
            }
        }
        let near_equator = map_place(stars[2].dir, true);
        assert!(near_equator[0] >= 0.0 && near_equator[0] < STAR_MAP_SIZE as f32);
    }

    #[test]
    fn the_pole_stands_north_at_the_latitude_and_the_sky_turns_west() {
        let place = SunPlace::default();
        let mut clock = SimClock::starting(Some("2026-12-31"), None, "22:00");
        let m = star_frame(&clock, &place);
        let pole = m * Vec3::Y;
        assert!(pole.x.abs() < 1e-5 && pole.y > 0.0);
        assert!((pole.z.asin().to_degrees() - 52.505).abs() < 0.01);
        assert!((m.determinant().abs() - 1.0).abs() < 1e-4);
        let south = (0..360)
            .map(|d| {
                let a = (d as f32).to_radians();
                m * Vec3::new(a.sin(), 0.0, a.cos())
            })
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap();
        let star = m.inverse() * south;
        clock.advance(1800.0);
        let later = star_frame(&clock, &place) * star;
        assert!(later.x < south.x - 0.05, "{south:?} -> {later:?}");
    }

    #[test]
    fn the_stars_fade_with_the_daylight() {
        assert_eq!(star_light(0.0), 1.0);
        assert!((star_light(1.0 / 3.0) - 0.25).abs() < 1e-6);
        assert_eq!(star_light(0.7), 0.0);
    }
}
