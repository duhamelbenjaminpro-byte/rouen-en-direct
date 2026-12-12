//! Atlas de textures dessiné au canvas 2D (texte des étiquettes, pastilles de ligne, silhouettes de véhicules).

use std::collections::HashMap;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d as C2, HtmlCanvasElement};

#[derive(Clone, Copy, Debug)]
pub struct Slot {
    /// coordonnées de texture normalisées
    pub uv: [f32; 4],
    /// taille d'affichage en px CSS
    pub w: f32,
    pub h: f32,
}

pub struct Atlas {
    pub canvas: HtmlCanvasElement,
    pub cx: C2,
    pub size: u32,
    pub dpr: f64,
    slots: HashMap<String, Slot>,
    sx: u32,
    sy: u32,
    row_h: u32,
    pub dirty: bool,
    pub full: bool,
}

pub const FONT: &str = "'Inter', system-ui, sans-serif";

impl Atlas {
    pub fn new(dpr: f64) -> Option<Atlas> {
        let doc = web_sys::window()?.document()?;
        let canvas: HtmlCanvasElement = doc.create_element("canvas").ok()?.dyn_into().ok()?;
        let size = 2048;
        canvas.set_width(size);
        canvas.set_height(size);
        let cx: C2 = canvas.get_context("2d").ok()??.dyn_into().ok()?;
        Some(Atlas { canvas, cx, size, dpr: dpr.clamp(1.0, 3.0), slots: HashMap::new(), sx: 1, sy: 1, row_h: 0, dirty: true, full: false })
    }

    pub fn get(&self, key: &str) -> Option<Slot> {
        self.slots.get(key).copied()
    }

    /// Réserve un rectangle (en px réels) ; None si l'atlas est plein.
    fn alloc(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if w + 2 > self.size {
            return None;
        }
        if self.sx + w + 2 > self.size {
            self.sx = 1;
            self.sy += self.row_h + 2;
            self.row_h = 0;
        }
        if self.sy + h + 2 > self.size {
            self.full = true;
            return None;
        }
        let p = (self.sx, self.sy);
        self.sx += w + 2;
        self.row_h = self.row_h.max(h);
        Some(p)
    }

    fn put(&mut self, key: String, x: u32, y: u32, w: u32, h: u32) -> Slot {
        let s = self.size as f32;
        let slot = Slot { uv: [x as f32 / s, y as f32 / s, (x + w) as f32 / s, (y + h) as f32 / s], w: w as f32 / self.dpr as f32, h: h as f32 / self.dpr as f32 };
        self.slots.insert(key, slot);
        self.dirty = true;
        slot
    }

    /// Texte avec un liseré (halo) pour rester lisible sur la carte.
    pub fn text(&mut self, text: &str, px: f64, weight: u32, color: &str, halo: &str) -> Option<Slot> {
        let key = format!("t|{px}|{weight}|{color}|{halo}|{text}");
        if let Some(s) = self.slots.get(&key) {
            return Some(*s);
        }
        let d = self.dpr;
        let font = format!("{weight} {}px {FONT}", (px * d).round());
        self.cx.set_font(&font);
        let tw = self.cx.measure_text(text).ok()?.width();
        let pad = (3.0 * d).ceil();
        let (w, h) = ((tw + pad * 2.0).ceil() as u32, ((px * 1.35) * d + pad * 2.0).ceil() as u32);
        let (x, y) = self.alloc(w, h)?;
        let c = &self.cx;
        c.clear_rect(x as f64, y as f64, w as f64, h as f64);
        c.set_text_baseline("middle");
        c.set_text_align("left");
        c.set_line_join("round");
        c.set_line_width(3.0 * d);
        c.set_stroke_style_str(halo);
        let (tx, ty) = (x as f64 + pad, y as f64 + h as f64 / 2.0 + 0.5 * d);
        let _ = c.stroke_text(text, tx, ty);
        c.set_fill_style_str(color);
        let _ = c.fill_text(text, tx, ty);
        Some(self.put(key, x, y, w, h))
    }

    /// Pastille de ligne : fond couleur de ligne, texte contrasté, bord blanc.
    pub fn badge(&mut self, name: &str, bg: &str, fg: &str, ring: &str) -> Option<Slot> {
        let key = format!("b|{name}|{bg}|{fg}|{ring}");
        if let Some(s) = self.slots.get(&key) {
            return Some(*s);
        }
        let d = self.dpr;
        let px = 11.5;
        let font = format!("800 {}px {FONT}", (px * d).round());
        self.cx.set_font(&font);
        let tw = self.cx.measure_text(name).ok()?.width();
        let hh = (19.0 * d).round();
        let ww = (tw + 11.0 * d).max(hh).round();
        let m = (2.0 * d).ceil();
        let (w, h) = ((ww + m * 2.0) as u32, (hh + m * 2.0) as u32);
        let (x, y) = self.alloc(w, h)?;
        let c = &self.cx;
        c.clear_rect(x as f64, y as f64, w as f64, h as f64);
        let (bx, by) = (x as f64 + m, y as f64 + m);
        let r = hh / 2.0;
        let rr = |c: &C2, x: f64, y: f64, w: f64, h: f64, r: f64| {
            c.begin_path();
            let _ = c.round_rect_with_f64(x, y, w, h, r);
        };
        rr(c, bx - 1.5 * d, by - 1.5 * d, ww + 3.0 * d, hh + 3.0 * d, r + 1.5 * d);
        c.set_fill_style_str(ring);
        c.fill();
        rr(c, bx, by, ww, hh, r);
        c.set_fill_style_str(bg);
        c.fill();
        c.set_fill_style_str(fg);
        c.set_text_baseline("middle");
        c.set_text_align("center");
        let _ = c.fill_text(name, bx + ww / 2.0, by + hh / 2.0 + 0.5 * d);
        Some(self.put(key, x, y, w, h))
    }

    /// Silhouette vue du dessus, l'avant vers le haut. Canal R : carrosserie (teintée), G : vitrages, B : reflets.
    pub fn vehicle(&mut self, kind: &str) -> Option<Slot> {
        let key = format!("v|{kind}");
        if let Some(s) = self.slots.get(&key) {
            return Some(*s);
        }
        let d = self.dpr;
        // longueur, largeur en px CSS, nombre de caisses
        let (len, wid, parts) = match kind {
            "metro" => (54.0, 12.0, 3),
            "teor" => (40.0, 12.5, 2),
            "boat" => (30.0, 13.0, 1),
            _ => (30.0, 12.5, 1),
        };
        let m = (3.0 * d).ceil();
        let (w, h) = ((wid * d + m * 2.0).ceil() as u32, (len * d + m * 2.0).ceil() as u32);
        let (x, y) = self.alloc(w, h)?;
        let c = &self.cx;
        c.clear_rect(x as f64, y as f64, w as f64, h as f64);
        let (ox, oy, bw, bl) = (x as f64 + m, y as f64 + m, wid * d, len * d);
        let gap = 1.6 * d;
        let pl = (bl - gap * (parts as f64 - 1.0)) / parts as f64;
        // soufflet entre les caisses : un seul véhicule articulé, pas des voitures séparées
        if parts > 1 {
            c.set_fill_style_str("rgb(255,0,0)");
            for i in 1..parts {
                let gy = oy + i as f64 * (pl + gap) - gap - 2.0 * d;
                c.fill_rect(ox + bw * 0.16, gy, bw * 0.68, gap + 4.0 * d);
            }
        }
        for i in 0..parts {
            let py = oy + i as f64 * (pl + gap);
            let front = i == 0;
            let rtop = if front { bw * 0.42 } else { 2.5 * d };
            let rbot = if i == parts - 1 { 3.0 * d } else { 2.5 * d };
            // carrosserie
            c.begin_path();
            let radii = js_sys::Array::of4(&rtop.into(), &rtop.into(), &rbot.into(), &rbot.into());
            let _ = c.round_rect_with_f64_sequence(ox, py, bw, pl, &radii);
            c.set_fill_style_str("rgb(255,0,0)");
            c.fill();
            // toit plus clair, vitrages latéraux
            c.set_fill_style_str("rgb(255,0,150)");
            c.begin_path();
            let _ = c.round_rect_with_f64(ox + bw * 0.24, py + if front { pl * 0.3 } else { pl * 0.1 }, bw * 0.52, pl * if front { 0.62 } else { 0.8 }, 2.0 * d);
            c.fill();
            if front {
                // pare-brise
                c.set_fill_style_str("rgb(0,255,0)");
                c.begin_path();
                let r2 = js_sys::Array::of4(&(bw * 0.3).into(), &(bw * 0.3).into(), &(1.0 * d).into(), &(1.0 * d).into());
                let _ = c.round_rect_with_f64_sequence(ox + bw * 0.14, py + 2.2 * d, bw * 0.72, pl * 0.16, &r2);
                c.fill();
            }
        }
        Some(self.put(key, x, y, w, h))
    }
}
