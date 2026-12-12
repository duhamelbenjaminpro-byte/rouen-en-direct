//! Style du fond de carte : plat, froid, discret, pensé pour laisser la vedette aux lignes de transport.

pub type Rgba = [u8; 4];

pub const fn hx(v: u32) -> Rgba {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]
}

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), 255]
}

/// Classes de tracés linéaires (indice dans les tables de largeur).
pub const PATH: u8 = 0;
pub const SERVICE: u8 = 1;
pub const MINOR: u8 = 2;
pub const TERTIARY: u8 = 3;
pub const SECONDARY: u8 = 4;
pub const PRIMARY: u8 = 5;
pub const TRUNK: u8 = 6;
pub const MOTORWAY: u8 = 7;
pub const RAIL: u8 = 8;
pub const RIVER: u8 = 9;
pub const STREAM: u8 = 10;
pub const NCLS: usize = 11;

/// Demi-largeurs en pixels aux zooms 10, 12, 14, 16, 18.
const HW: [[f32; 5]; NCLS] = [
    [0.0, 0.0, 0.5, 0.9, 1.5],   // chemins
    [0.0, 0.3, 0.9, 2.0, 4.5],   // desserte
    [0.2, 0.55, 1.5, 3.4, 8.0],  // rues
    [0.35, 0.85, 2.1, 4.4, 10.0], // tertiaires
    [0.5, 1.1, 2.6, 5.4, 12.0],  // secondaires
    [0.7, 1.4, 3.0, 6.2, 13.5],  // principales
    [0.9, 1.7, 3.3, 6.8, 14.5],  // voies rapides
    [1.0, 1.9, 3.6, 7.2, 15.5],  // autoroutes
    [0.3, 0.45, 0.7, 1.1, 1.6],  // rail
    [0.6, 1.1, 1.9, 3.2, 5.0],   // fleuve, canal
    [0.0, 0.0, 0.5, 0.9, 1.4],   // ruisseau
];

fn lerp_tab(t: &[f32; 5], z: f32) -> f32 {
    let zz = ((z - 10.0) / 2.0).clamp(0.0, 4.0);
    let i = (zz.floor() as usize).min(3);
    let f = zz - i as f32;
    // au-delà de 18, la largeur suit le zoom (×2 par niveau)
    let base = t[i] + (t[i + 1] - t[i]) * f;
    if z > 18.0 { base * 2f32.powf(z - 18.0) } else { base }
}

pub fn half_widths(z: f32) -> [f32; NCLS] {
    let mut o = [0.0; NCLS];
    for (i, t) in HW.iter().enumerate() {
        o[i] = if z < min_zoom(i as u8) { 0.0 } else { lerp_tab(t, z) };
    }
    o
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub land: Rgba,
    pub green: Rgba,
    pub water: Rgba,
    pub building: Rgba,
    pub path: Rgba,
    pub minor: Rgba,
    pub major: Rgba,
    pub motorway: Rgba,
    pub rail: Rgba,
    pub casing: Rgba,
    pub casing_w: f32,
    pub label: Rgba,
    pub halo: Rgba,
}

pub const LIGHT: Theme = Theme {
    dark: false,
    land: hx(0xedf0f3),
    green: hx(0xdbe9d8),
    water: hx(0xc4d7e8),
    building: hx(0xe0e4e9),
    path: hx(0xd6dbe1),
    minor: hx(0xffffff),
    major: hx(0xffffff),
    motorway: hx(0xfafbfc),
    rail: hx(0xc3c9d1),
    casing: hx(0xd2d8df),
    casing_w: 1.0,
    label: hx(0x5b6573),
    halo: hx(0xffffff),
};

pub const DARK: Theme = Theme {
    dark: true,
    land: hx(0x0f1114),
    green: hx(0x13201a),
    water: hx(0x0b1521),
    building: hx(0x181b20),
    path: hx(0x1c2026),
    minor: hx(0x21252c),
    major: hx(0x2a2f37),
    motorway: hx(0x323843),
    rail: hx(0x2a3038),
    casing: hx(0x0f1114),
    casing_w: 0.0,
    label: hx(0x8a94a3),
    halo: hx(0x0f1114),
};

impl Theme {
    pub fn road(&self, cls: u8) -> Rgba {
        match cls {
            PATH => self.path,
            SERVICE | MINOR => self.minor,
            MOTORWAY | TRUNK => self.motorway,
            RAIL => self.rail,
            RIVER | STREAM => self.water,
            _ => self.major,
        }
    }
}

pub fn road_class(class: &str) -> Option<u8> {
    Some(match class {
        "path" | "track" | "bridleway" | "footway" | "cycleway" | "pedestrian" => PATH,
        "service" | "busway" | "bus_guideway" => SERVICE,
        "minor" | "raceway" => MINOR,
        "tertiary" => TERTIARY,
        "secondary" => SECONDARY,
        "primary" => PRIMARY,
        "trunk" => TRUNK,
        "motorway" => MOTORWAY,
        "rail" | "transit" => RAIL,
        _ => return None,
    })
}

/// Zoom minimal d'affichage d'une classe.
pub fn min_zoom(cls: u8) -> f32 {
    match cls {
        PATH | STREAM => 15.0,
        SERVICE => 13.5,
        MINOR => 12.0,
        RAIL => 11.0,
        _ => 0.0,
    }
}
