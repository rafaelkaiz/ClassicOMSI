//! How the maps look: one palette for the light look (after Apple Maps: green land, white
//! roads with a fine grey edge, pale houses lit from one side with soft shadows, a blue
//! route) and one for the dark look, shared by the small map, the city map and the launcher's
//! picture.

use omsi_ui::Color;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// The land outside the map's tiles and its plain ground.
    pub land: Color,
    pub grass: Color,
    pub forest: Color,
    pub field: Color,
    pub paved_land: Color,
    pub sand: Color,
    pub water: Color,
    /// Carriageways: the surface and its edge; pavements; yards and car parks.
    pub road: Color,
    pub road_edge: Color,
    pub foot: Color,
    pub area: Color,
    /// The paint on the roads: lane lines, crossings, arrows; yellow lines.
    pub lane_paint: Color,
    pub lane_amber: Color,
    /// Houses: the roof, the wall facing the light and the one turned from it, the shadow.
    pub roof: Color,
    pub roof_edge: Color,
    pub wall_lit: Color,
    pub wall_dark: Color,
    pub shadow: Color,
    pub tree: Color,
    pub tree_edge: Color,
    /// Railways (Google's way: a grey band with white dashes) and tram tracks.
    pub rail: Color,
    pub rail_dash: Color,
    pub tram: Color,
    /// The route and its edge, the part already driven.
    pub route: Color,
    pub route_edge: Color,
    pub driven: Color,
    /// The cards over the map and their texts.
    pub card: Color,
    pub card_text: Color,
    pub card_dim: Color,
    pub label: Color,
    pub label_halo: Color,
    /// The ground's contour lines (the terrain view).
    pub contour: Color,
}

const fn hex(v: u32) -> Color {
    Color::hex(v)
}

pub const LIGHT: Palette = Palette {
    land: hex(0xdcebcb),
    grass: hex(0xdcebcb),
    forest: hex(0xbcdba5),
    field: hex(0xebebcf),
    paved_land: hex(0xedebe6),
    sand: hex(0xf1e8cf),
    water: hex(0x9fcff2),
    road: hex(0xffffff),
    road_edge: hex(0xcfccc4),
    foot: hex(0xe6e3dc),
    area: hex(0xefeef0),
    lane_paint: hex(0xbcc1ca),
    lane_amber: hex(0xf0cb62),
    roof: hex(0xfaf9f6),
    roof_edge: hex(0xdcd8d0),
    wall_lit: hex(0xe9e5de),
    wall_dark: hex(0xc3bcb0),
    shadow: Color::rgba(40, 58, 46, 0.15),
    tree: hex(0xa9d38f),
    tree_edge: hex(0x92c27a),
    rail: hex(0xa7a59f),
    rail_dash: hex(0xffffff),
    tram: hex(0x9a95a6),
    route: hex(0x2f7cf6),
    route_edge: hex(0x1a5fcf),
    driven: hex(0x9fb4d3),
    card: Color::rgba(255, 255, 255, 0.94),
    card_text: hex(0x1c1c1e),
    card_dim: hex(0x6e6e73),
    label: hex(0x4a4a4f),
    label_halo: Color::rgba(255, 255, 255, 0.9),
    contour: Color::rgba(150, 105, 60, 1.0),
};

pub const DARK: Palette = Palette {
    land: hex(0x27332b),
    grass: hex(0x27332b),
    forest: hex(0x203528),
    field: hex(0x2f3229),
    paved_land: hex(0x2c2e30),
    sand: hex(0x34322a),
    water: hex(0x1d3c55),
    road: hex(0x62666e),
    road_edge: hex(0x2b2e33),
    foot: hex(0x45484e),
    area: hex(0x393b40),
    lane_paint: hex(0x9a9ea7),
    lane_amber: hex(0xc9a948),
    roof: hex(0x3b3f47),
    roof_edge: hex(0x2c2f35),
    wall_lit: hex(0x363a41),
    wall_dark: hex(0x26292e),
    shadow: Color::rgba(0, 0, 0, 0.22),
    tree: hex(0x2f4a35),
    tree_edge: hex(0x26402c),
    rail: hex(0x6d6f75),
    rail_dash: hex(0x2a2c2f),
    tram: hex(0x6a6676),
    route: hex(0x3d8bff),
    route_edge: hex(0x1d5bc0),
    driven: hex(0x4a5a74),
    card: Color::rgba(30, 30, 32, 0.94),
    card_text: hex(0xf2f2f7),
    card_dim: hex(0xa1a1a8),
    label: hex(0xd6d6db),
    label_halo: Color::rgba(20, 20, 22, 0.85),
    contour: Color::rgba(190, 150, 100, 1.0),
};

pub fn palette(light: bool) -> &'static Palette {
    if light { &LIGHT } else { &DARK }
}

pub const PAPER: Palette = Palette {
    land: hex(0xefe9d6),
    grass: hex(0xefe9d6),
    forest: hex(0xcfdcb4),
    field: hex(0xece5c8),
    paved_land: hex(0xece6d4),
    sand: hex(0xf0e6c8),
    water: hex(0xbfd6e6),
    road: hex(0xffffff),
    road_edge: hex(0xb8ae96),
    foot: hex(0xe6dfca),
    area: hex(0xe9e2cf),
    lane_paint: hex(0xd8d0bb),
    lane_amber: hex(0xd8d0bb),
    roof: hex(0xd6cdb2),
    roof_edge: hex(0xc4ba9c),
    wall_lit: hex(0xddd5be),
    wall_dark: hex(0xcfc6ac),
    shadow: Color::rgba(0, 0, 0, 0.0),
    tree: hex(0xcfdcb4),
    tree_edge: hex(0xc3d2a6),
    rail: hex(0xc2bba6),
    rail_dash: hex(0xefe9d6),
    tram: hex(0x8a8272),
    route: hex(0xc0392b),
    route_edge: hex(0x8e2a20),
    driven: hex(0xd9a59d),
    card: hex(0xf4efe2),
    card_text: hex(0x2c2c2c),
    card_dim: hex(0x5e5a4e),
    label: hex(0x5e5a4e),
    label_halo: Color::rgba(239, 233, 214, 0.9),
    contour: Color::rgba(150, 105, 60, 1.0),
};

pub const PAPER_NIGHT: Palette = Palette {
    land: hex(0x6b6452),
    grass: hex(0x6b6452),
    forest: hex(0x5f6a4c),
    field: hex(0x6f6853),
    paved_land: hex(0x70695a),
    sand: hex(0x756c55),
    water: hex(0x55687a),
    road: hex(0x8f8873),
    road_edge: hex(0x514b3d),
    foot: hex(0x7a735f),
    area: hex(0x746d59),
    lane_paint: hex(0x7f7865),
    lane_amber: hex(0x7f7865),
    roof: hex(0x5a5343),
    roof_edge: hex(0x4f4939),
    wall_lit: hex(0x5a5343),
    wall_dark: hex(0x4f4939),
    shadow: Color::rgba(0, 0, 0, 0.0),
    tree: hex(0x5f6a4c),
    tree_edge: hex(0x556045),
    rail: hex(0x514b3d),
    rail_dash: hex(0x6b6452),
    tram: hex(0x3f3a2f),
    route: hex(0xa83225),
    route_edge: hex(0x6f2018),
    driven: hex(0x7d5a4c),
    card: hex(0x7a735f),
    card_text: hex(0x16140f),
    card_dim: hex(0x3a362b),
    label: hex(0x2b281f),
    label_halo: Color::rgba(107, 100, 82, 0.9),
    contour: Color::rgba(90, 70, 45, 1.0),
};
pub const SLATE: Palette = Palette {
    land: hex(0x3b3e44),
    grass: hex(0x3b3e44),
    forest: hex(0x38443a),
    field: hex(0x3d4045),
    paved_land: hex(0x41444a),
    sand: hex(0x44464a),
    water: hex(0x2c3e52),
    road: hex(0x5d6169),
    road_edge: hex(0x2a2c30),
    foot: hex(0x474a50),
    area: hex(0x43464c),
    lane_paint: hex(0x50535a),
    lane_amber: hex(0x50535a),
    roof: hex(0x2f3237),
    roof_edge: hex(0x282a2e),
    wall_lit: hex(0x2f3237),
    wall_dark: hex(0x282a2e),
    tree: hex(0x38443a),
    tree_edge: hex(0x314034),
    rail: hex(0x2a2c30),
    rail_dash: hex(0x3b3e44),
    tram: hex(0x202226),
    route: hex(0xd0483a),
    route_edge: hex(0x8e2a20),
    driven: hex(0x6a4a46),
    card: hex(0x27292c),
    card_text: hex(0xffffff),
    card_dim: hex(0xcccdd0),
    label: hex(0xcccdd0),
    label_halo: Color::rgba(59, 62, 68, 0.9),
    ..PAPER_NIGHT
};
/// The plan in white and light greys, for the light theme.
pub const WHITE: Palette = Palette {
    land: hex(0xeceef1),
    grass: hex(0xeceef1),
    forest: hex(0xdfe8dc),
    field: hex(0xe9ebee),
    paved_land: hex(0xe4e6ea),
    sand: hex(0xe8e8e4),
    water: hex(0xbfd4ea),
    road: hex(0xffffff),
    road_edge: hex(0xc9cdd3),
    foot: hex(0xdcdfe4),
    area: hex(0xe1e4e8),
    lane_paint: hex(0xe6e8ec),
    lane_amber: hex(0xe6e8ec),
    roof: hex(0xd3d7dd),
    roof_edge: hex(0xc4c8cf),
    wall_lit: hex(0xd3d7dd),
    wall_dark: hex(0xc4c8cf),
    tree: hex(0xdfe8dc),
    tree_edge: hex(0xcfdccb),
    rail: hex(0xc9cdd3),
    rail_dash: hex(0xeceef1),
    tram: hex(0xb9bec6),
    route: hex(0xd0483a),
    route_edge: hex(0x8e2a20),
    driven: hex(0xd9b3ae),
    card: hex(0xffffff),
    card_text: hex(0x1d1e21),
    card_dim: hex(0x5a5d63),
    label: hex(0x4a4d52),
    label_halo: Color::rgba(255, 255, 255, 0.9),
    ..PAPER
};

/// The launcher's map: the plan in white and light greys in its light theme, in slate greys in
/// its dark one, and the paper plan in its paper theme.
pub fn launcher(light: bool, paper: bool) -> &'static Palette {
    match (light, paper) {
        (true, true) => &PAPER,
        (true, false) => &WHITE,
        _ => &SLATE,
    }
}

pub fn paper(night: bool) -> &'static Palette {
    if night { &PAPER_NIGHT } else { &PAPER }
}

/// Traffic on a road: free (the route's own blue), slow, heavy, standing.
pub const TRAFFIC: [Color; 4] = [hex(0x2f7cf6), hex(0xff9f0a), hex(0xff453a), hex(0xa4161a)];

/// Which way the shadows fall, per metre of height (world, x east, y north): the light comes
/// from the north-west, as on a printed map lit from its top left corner.
pub const SHADOW_DIR: [f32; 2] = [0.34, -0.28];
