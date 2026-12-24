//! Moteur de carte : tuiles, rendu WebGL2, gestes, animation de caméra.

use crate::atlas::Atlas;
use crate::camera::{merc, Camera};
use crate::gl::{self, Prog};
use crate::mvt;
use crate::style::{self, Theme, NCLS};
use crate::tess::{self, Label, LabelKind};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext as G, WebGlBuffer, WebGlVertexArrayObject};

/// Repère commun des calques de l'appli (réseau, véhicules) : Mercator relatif à Rouen × 2^24.
pub const REF: (f64, f64) = (0.503_036, 0.341_600);
pub const RS: f64 = 16_777_216.0;
pub fn to_ref(lat: f64, lon: f64) -> (f32, f32) {
    let (x, y) = merc(lat, lon);
    (((x - REF.0) * RS) as f32, ((y - REF.1) * RS) as f32)
}

const FILL_VS: &str = r#"#version 300 es
in vec2 a_pos; in vec4 a_col;
uniform mat4 u_m; uniform vec2 u_org; uniform float u_sc; uniform float u_z;
out vec4 v_col;
void main(){ v_col=a_col; gl_Position=u_m*vec4(u_org+a_pos*u_sc,u_z,1.0); }"#;
const FILL_FS: &str = r#"#version 300 es
precision mediump float; in vec4 v_col; uniform vec4 u_col; uniform float u_use; out vec4 o;
void main(){ o = mix(v_col,u_col,u_use); }"#;

const LINE_VS: &str = r#"#version 300 es
in vec2 a_pos; in vec2 a_off; in float a_cls; in vec4 a_col;
uniform mat4 u_m; uniform vec2 u_org; uniform float u_sc; uniform float u_hw[12]; uniform float u_extra;
out vec4 v_col;
void main(){ int c=int(a_cls+0.5); float hw=u_hw[c]; v_col=a_col;
  float w = hw>0.0 ? hw+u_extra : 0.0;
  gl_Position=u_m*vec4(u_org+a_pos*u_sc+a_off*w,0.0,1.0); }"#;
const LINE_FS: &str = r#"#version 300 es
precision mediump float; in vec4 v_col; uniform vec4 u_case; uniform float u_fade; out vec4 o;
void main(){ o = (u_case.a>0.0 ? u_case : v_col) * u_fade; }"#;

/// Lutins : un quadrilatère par instance. Instance : centre(2) taille(2) rotation(1) uv(4) couleur(4) mode(1).
const SPR_VS: &str = r#"#version 300 es
in vec2 a_q; in vec2 a_c; in vec2 a_s; in float a_r; in vec4 a_uv; in vec4 a_col; in float a_mode;
uniform mat4 u_m; uniform vec2 u_org; uniform float u_sc; uniform int u_ground; uniform vec2 u_vp;
out vec2 v_uv; out vec2 v_q; out vec4 v_col; flat out int v_mode;
void main(){ float cr=cos(a_r), sr=sin(a_r);
  vec2 off = vec2(a_q.x*a_s.x*0.5, a_q.y*a_s.y*0.5);
  off = vec2(off.x*cr - off.y*sr, off.x*sr + off.y*cr);
  v_uv = mix(a_uv.xy, a_uv.zw, a_q*0.5+0.5); v_q=a_q; v_col=a_col; v_mode=int(a_mode+0.5);
  if(u_ground==1){ gl_Position = u_m*vec4(u_org + a_c*u_sc + off, 0.0, 1.0); }
  else { vec2 p = a_c + off; gl_Position = vec4(p.x/u_vp.x*2.0-1.0, 1.0-p.y/u_vp.y*2.0, 0.0, 1.0); } }"#;
const SPR_FS: &str = r#"#version 300 es
precision mediump float;
in vec2 v_uv; in vec2 v_q; in vec4 v_col; flat in int v_mode; uniform sampler2D u_tex; uniform float u_aa; out vec4 o;
void main(){
  if(v_mode==0){ o = texture(u_tex, v_uv) * v_col.a; return; }
  if(v_mode==1){ vec4 t=texture(u_tex, v_uv); if(t.a<0.01) discard;
    vec3 body = v_col.rgb; vec3 roof = mix(body, vec3(1.0), 0.32); vec3 glass = vec3(0.06,0.08,0.11);
    vec3 c = mix(body, roof, t.b/max(t.a,0.001)); c = mix(c, glass, t.g/max(t.a,0.001));
    o = vec4(c*t.a, t.a)*v_col.a; return; }
  float r = length(v_q);
  if(v_mode==2){ // point de position : anneau blanc, cœur bleu, ombre douce
    float sh = (1.0-smoothstep(0.62,1.0,r))*0.28;
    float ring = 1.0-smoothstep(0.66-u_aa,0.66,r); float core = 1.0-smoothstep(0.48-u_aa,0.48,r);
    vec3 c = mix(vec3(1.0), v_col.rgb, core); float a = max(ring, 0.0);
    o = vec4(c*a,a) + vec4(0.0,0.0,0.0,sh*(1.0-a)); return; }
  if(v_mode==3){ // zone de précision
    float a = (1.0-smoothstep(1.0-u_aa*2.0,1.0,r)); float edge = smoothstep(0.93,0.985,r)*a;
    float al = a*0.10 + edge*0.25; o = vec4(v_col.rgb*al, al)*v_col.a; return; }
  if(v_mode==4){ // cône de direction (pointe au centre, vers le haut du lutin)
    float ang = atan(v_q.x, -v_q.y); float hf = 0.55;
    float a = (1.0-smoothstep(hf-0.12, hf, abs(ang))) * (1.0-smoothstep(0.25,1.0,r)) * step(0.0,1.0-r);
    a *= 0.55; o = vec4(v_col.rgb*a, a); return; }
  if(v_mode==5){ // arrêt : rond blanc cerclé de couleur
    float out_ = 1.0-smoothstep(1.0-u_aa,1.0,r); float inn = 1.0-smoothstep(0.58-u_aa,0.58,r);
    vec3 c = mix(v_col.rgb, vec3(1.0), inn); o = vec4(c*out_, out_); return; }
  if(v_mode==6){ // flèche de guidage : pointe vers le haut du lutin, disque clair, ombre
    float sh = (1.0-smoothstep(0.55,1.0,r))*0.35;
    float disc = 1.0-smoothstep(0.66-u_aa,0.66,r);
    vec2 q = v_q/0.66; q.y += 0.04;
    float ax = abs(q.x);
    // triangle à base creusée
    float t = max(ax*0.89 + q.y*0.46 - 0.30, 0.0 - 1.0);
    float tip = ax*0.90 - (q.y+0.62)*0.44;
    float base = q.y - (0.50 - (0.46-ax)*0.62*step(ax,0.46));
    float ar = 1.0-smoothstep(-u_aa*0.6, u_aa*0.6, max(tip, base));
    vec3 c = mix(vec3(1.0), v_col.rgb, ar) + 0.0*t;
    o = vec4(c*disc,disc) + vec4(0.0,0.0,0.0,sh*(1.0-disc)); return; }
  if(v_mode==7){ // pastille du chemin à pied : disque net et halo
    float core = 1.0-smoothstep(0.42-u_aa,0.42+u_aa*0.5,r); float gl = pow(1.0-min(r,1.0),2.0)*0.45*(1.0-core);
    o = vec4(v_col.rgb*(core+gl), v_col.a*(core+gl)); return; }
  o = vec4(0.0);
}"#;

thread_local! {
    pub static FT: std::cell::Cell<f64> = const { std::cell::Cell::new(0.0) };
}

pub const SPR_STRIDE: usize = 14;

struct TileGpu {
    fill: Option<(WebGlVertexArrayObject, i32)>,
    bld: Option<(WebGlVertexArrayObject, i32)>,
    line: Option<(WebGlVertexArrayObject, i32)>,
    labels: Vec<Label>,
    bufs: Vec<WebGlBuffer>,
    /// bâtiments à mettre en volume, lots déjà prêts, nombre de bâtiments traités
    raw3: Vec<crate::relief::Bld>,
    vol: Vec<(WebGlVertexArrayObject, i32)>,
    vol_n: usize,
}

/// Tracé du guidage.
pub struct Route {
    vao: WebGlVertexArrayObject,
    n: i32,
    bufs: Vec<WebGlBuffer>,
    /// mètres parcourus, position de la lueur (m), opacité
    pub done: f64,
    pub pulse: f64,
    pub alpha: f32,
}

pub struct Lines {
    vao: WebGlVertexArrayObject,
    n: i32,
    bufs: Vec<WebGlBuffer>,
    pub hw: f32,
    /// demi-largeur de la classe 1 (ligne mise en avant), animée par l'appli
    pub hw2: f32,
    pub casing: Option<[f32; 4]>,
    /// opacité du calque (estompé quand une ligne est mise en avant)
    pub alpha: f32,
}

#[derive(Clone, Copy)]
struct Anim {
    from: Camera,
    to: Camera,
    t0: f64,
    dur: f64,
}

#[derive(Default)]
struct Gest {
    ptrs: Vec<(i32, f64, f64)>,
    anchor: Option<(f64, f64)>,
    pinch: Option<(f64, f64, f64, f64, f64, (f64, f64), bool)>, // d0, a0, z0, b0, p0?, ancre, rotation engagée
    down: Option<(f64, f64, f64)>,
    moved: bool,
    vel: (f64, f64),
    last: Option<(f64, f64, f64)>,
    last_tap: f64,
    inertia: Option<(f64, f64, f64)>,
}

pub type FrameHook = Box<dyn FnMut(&mut Engine, f64) -> bool>;
pub type TapHook = Box<dyn FnMut(&mut Engine, f64, f64)>;

pub struct Engine {
    pub g: G,
    pub canvas: HtmlCanvasElement,
    pub cam: Camera,
    pub theme: Theme,
    pub dpr: f64,
    fill: Prog,
    line: Prog,
    spr: Prog,
    vol: Prog,
    rte: Prog,
    /// ville en relief : demandée, rayon de la vague (m) et son centre (Mercator)
    pub relief: bool,
    wave: f64,
    wave_c: (f64, f64),
    wave_t: f64,
    pub route: Option<Route>,
    quad: WebGlBuffer,
    inst: WebGlBuffer,
    spr_vao: WebGlVertexArrayObject,
    tex: web_sys::WebGlTexture,
    pub atlas: Atlas,
    tiles: HashMap<(u8, u32, u32), TileGpu>,
    pending: HashSet<(u8, u32, u32)>,
    failed: HashMap<(u8, u32, u32), f64>,
    pub raw: Rc<RefCell<Vec<((u8, u32, u32), Vec<u8>)>>>,
    pub tile_url: Option<String>,
    pub overlays: Vec<Lines>,
    /// fondu enchaîné du calque réseau : ancien maillage et instant du changement (ms, horloge murale)
    fade_prev: Option<Lines>,
    fade_t0: f64,
    /// lutins posés au sol (repère REF) et lutins d'écran (px CSS)
    pub ground: Vec<f32>,
    pub screen: Vec<f32>,
    pub dirty: bool,
    /// le doigt a déplacé ou zoomé la carte (remis à faux par l'appli)
    pub touched: bool,
    anim: Option<Anim>,
    gest: Gest,
    pub on_frame: Option<FrameHook>,
    pub on_tap: Option<TapHook>,
    pub on_move: Option<Box<dyn FnMut(&Engine)>>,
    /// marge basse occupée par la feuille (pour centrer dans la partie visible)
    pub pad_bottom: f64,
    pub pad_top: f64,
    pub labels_on: bool,
    lbl_boxes: Vec<[f64; 4]>,
}

thread_local! {
    pub static ENGINE: RefCell<Option<Rc<RefCell<Engine>>>> = const { RefCell::new(None) };
}

type Deferred = Box<dyn FnOnce(&mut Engine)>;
thread_local! {
    static DEFER: RefCell<Vec<Deferred>> = const { RefCell::new(Vec::new()) };
}

/// Accès au moteur s'il est libre (None s'il est déjà en cours d'utilisation, par exemple pendant un geste).
pub fn with<R>(f: impl FnOnce(&mut Engine) -> R) -> Option<R> {
    ENGINE.with(|e| {
        let rc = e.borrow().as_ref()?.clone();
        let r = match rc.try_borrow_mut() {
            Ok(mut en) => Some(f(&mut en)),
            Err(_) => None,
        };
        r
    })
}

/// Action sur le moteur : tout de suite s'il est libre, sinon au début de l'image suivante.
pub fn run(f: impl FnOnce(&mut Engine) + 'static) {
    let rc = ENGINE.with(|e| e.borrow().as_ref().cloned());
    let Some(rc) = rc else { return };
    let busy = match rc.try_borrow_mut() {
        Ok(mut en) => {
            f(&mut en);
            return;
        }
        Err(_) => true,
    };
    if busy {
        DEFER.with(|d| d.borrow_mut().push(Box::new(f)));
    }
}

fn now() -> f64 {
    web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0)
}

fn rgba(c: style::Rgba) -> [f32; 4] {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, c[3] as f32 / 255.0]
}

impl Engine {
    pub fn new(canvas: HtmlCanvasElement, theme: Theme) -> Result<Engine, String> {
        let g = gl::context(&canvas).ok_or("WebGL2 indisponible")?;
        let dpr = web_sys::window().map(|w| w.device_pixel_ratio()).unwrap_or(1.0).clamp(1.0, 3.0);
        let fill = Prog::new(&g, FILL_VS, FILL_FS, &["u_m", "u_org", "u_sc", "u_z", "u_col", "u_use"])?;
        let line = Prog::new(&g, LINE_VS, LINE_FS, &["u_m", "u_org", "u_sc", "u_hw", "u_extra", "u_case", "u_fade"])?;
        let spr = Prog::new(&g, SPR_VS, SPR_FS, &["u_m", "u_org", "u_sc", "u_ground", "u_vp", "u_tex", "u_aa"])?;
        let vol = Prog::new(&g, crate::relief::VS, crate::relief::FS, &["u_m", "u_org", "u_sc", "u_ppm", "u_c", "u_wave", "u_far", "u_land", "u_lo", "u_hi", "u_roof", "u_a"])?;
        let rte = Prog::new(&g, crate::relief::RVS, crate::relief::RFS, &["u_m", "u_org", "u_sc", "u_w", "u_hw", "u_ppm", "u_done", "u_pulse", "u_a", "u_dim", "u_case", "u_glow"])?;
        let quad = gl::f32buf(&g, &[-1., -1., 1., -1., -1., 1., 1., 1.], G::STATIC_DRAW).ok_or("buf")?;
        let inst = g.create_buffer().ok_or("buf")?;
        let spr_vao = gl::vao(&g).ok_or("vao")?;
        g.bind_buffer(G::ARRAY_BUFFER, Some(&quad));
        let la = |n: &str| g.get_attrib_location(&spr.p, n) as u32;
        gl::attr(&g, la("a_q"), 2, 0, 0);
        g.bind_buffer(G::ARRAY_BUFFER, Some(&inst));
        let st = (SPR_STRIDE * 4) as i32;
        for (n, sz, off) in [("a_c", 2, 0), ("a_s", 2, 2), ("a_r", 1, 4), ("a_uv", 4, 5), ("a_col", 4, 9), ("a_mode", 1, 13)] {
            let l = la(n);
            gl::attr(&g, l, sz, st, off * 4);
            g.vertex_attrib_divisor(l, 1);
        }
        g.bind_vertex_array(None);
        let atlas = Atlas::new(dpr).ok_or("atlas")?;
        let tex = g.create_texture().ok_or("tex")?;
        g.bind_texture(G::TEXTURE_2D, Some(&tex));
        for (p, v) in [(G::TEXTURE_MIN_FILTER, G::LINEAR), (G::TEXTURE_MAG_FILTER, G::LINEAR), (G::TEXTURE_WRAP_S, G::CLAMP_TO_EDGE), (G::TEXTURE_WRAP_T, G::CLAMP_TO_EDGE)] {
            g.tex_parameteri(G::TEXTURE_2D, p, v as i32);
        }
        let (cx, cy) = merc(49.4404, 1.0939);
        Ok(Engine {
            g,
            canvas,
            cam: Camera { cx, cy, zoom: 13.2, bearing: 0.0, pitch: 0.0, w: 390.0, h: 844.0 },
            theme,
            dpr,
            fill,
            line,
            spr,
            vol,
            rte,
            relief: false,
            wave: 0.0,
            wave_c: (cx, cy),
            wave_t: 0.0,
            route: None,
            quad,
            inst,
            spr_vao,
            tex,
            atlas,
            tiles: HashMap::new(),
            pending: HashSet::new(),
            failed: HashMap::new(),
            raw: Rc::new(RefCell::new(vec![])),
            tile_url: None,
            overlays: vec![],
            fade_prev: None,
            fade_t0: 0.0,
            ground: vec![],
            screen: vec![],
            dirty: true,
            touched: false,
            anim: None,
            gest: Gest::default(),
            on_frame: None,
            on_tap: None,
            on_move: None,
            pad_bottom: 0.0,
            pad_top: 0.0,
            labels_on: true,
            lbl_boxes: vec![],
        })
    }

    pub fn set_theme(&mut self, t: Theme) {
        if t.dark != self.theme.dark {
            self.theme = t;
            // les couleurs sont dans les sommets : on repart des tuiles brutes
            self.tiles.clear();
            self.pending.clear();
            self.dirty = true;
        }
    }

    // ---------- tuiles ----------

    fn needed(&self) -> (u8, Vec<(u8, u32, u32)>) {
        let c = &self.cam;
        let tz = (c.zoom.floor() as i32).clamp(0, 14) as u8;
        let n = 1u32 << tz;
        let mut xs = vec![];
        let mut ys = vec![];
        let steps = 6;
        for i in 0..=steps {
            for j in 0..=steps {
                let sx = c.w * i as f64 / steps as f64;
                let sy = c.h * j as f64 / steps as f64;
                if let Some((x, y)) = c.unproject(sx, sy) {
                    xs.push(x);
                    ys.push(y);
                }
            }
        }
        if xs.is_empty() {
            return (tz, vec![]);
        }
        let f = |v: f64| (v * n as f64).floor() as i64;
        let (x0, x1) = (f(xs.iter().cloned().fold(f64::MAX, f64::min)), f(xs.iter().cloned().fold(f64::MIN, f64::max)));
        let (y0, y1) = (f(ys.iter().cloned().fold(f64::MAX, f64::min)).max(0), f(ys.iter().cloned().fold(f64::MIN, f64::max)).min(n as i64 - 1));
        let (ccx, ccy) = ((c.cx * n as f64) as i64, (c.cy * n as f64) as i64);
        let mut out = vec![];
        for y in y0..=y1 {
            for x in x0..=x1 {
                out.push((tz, x.rem_euclid(n as i64) as u32, y as u32, (x - ccx).abs() + (y - ccy).abs()));
            }
        }
        out.sort_by_key(|t| t.3);
        out.truncate(48);
        (tz, out.into_iter().map(|t| (t.0, t.1, t.2)).collect())
    }

    fn request(&mut self, k: (u8, u32, u32)) {
        let Some(url) = self.tile_url.as_ref() else { return };
        if self.pending.contains(&k) || self.tiles.contains_key(&k) {
            return;
        }
        if let Some(t) = self.failed.get(&k) {
            if now() - t < 15000.0 {
                return;
            }
        }
        if self.pending.len() >= 8 {
            return;
        }
        self.pending.insert(k);
        let u = url.replace("{z}", &k.0.to_string()).replace("{x}", &k.1.to_string()).replace("{y}", &k.2.to_string());
        let raw = self.raw.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let r = crate::net::fetch_bytes(&u).await;
            raw.borrow_mut().push((k, r.unwrap_or_default()));
        });
    }

    fn upload(&mut self, k: (u8, u32, u32), bytes: &[u8]) {
        self.pending.remove(&k);
        if bytes.is_empty() {
            self.failed.insert(k, now());
            return;
        }
        let layers = mvt::decode(bytes, &|n| tess::WANT.contains(&n));
        let m = tess::build(&layers, &self.theme, k.0);
        let g = &self.g;
        let mut bufs = vec![];
        let fl = &self.fill;
        let mk_fill = |pos: &[f32], col: Option<&[u8]>, idx: &[u32], bufs: &mut Vec<WebGlBuffer>| -> Option<(WebGlVertexArrayObject, i32)> {
            if idx.is_empty() {
                return None;
            }
            let v = gl::vao(g)?;
            let b = gl::f32buf(g, pos, G::STATIC_DRAW)?;
            gl::attr(g, g.get_attrib_location(&fl.p, "a_pos") as u32, 2, 0, 0);
            bufs.push(b);
            let lc = g.get_attrib_location(&fl.p, "a_col") as u32;
            if let Some(c) = col {
                let b = gl::u8buf(g, c)?;
                gl::attr_u8n(g, lc, 4);
                bufs.push(b);
            } else {
                g.disable_vertex_attrib_array(lc);
                g.vertex_attrib4f(lc, 0.0, 0.0, 0.0, 1.0);
            }
            bufs.push(gl::idxbuf(g, idx)?);
            g.bind_vertex_array(None);
            Some((v, idx.len() as i32))
        };
        let fill = mk_fill(&m.fpos, Some(&m.fcol), &m.fidx, &mut bufs);
        let bld = mk_fill(&m.bpos, None, &m.bidx, &mut bufs);
        let line = if m.lidx.is_empty() {
            None
        } else {
            make_lines(g, &self.line, &m.lv, &m.lcol, &m.lidx, &mut bufs)
        };
        self.tiles.insert(k, TileGpu { fill, bld, line, labels: m.labels, bufs, raw3: m.bld, vol: vec![], vol_n: 0 });
        self.dirty = true;
    }

    fn evict(&mut self, keep: &HashSet<(u8, u32, u32)>) {
        if self.tiles.len() < 160 {
            return;
        }
        let (cx, cy) = (self.cam.cx, self.cam.cy);
        let mut ks: Vec<_> = self.tiles.keys().filter(|k| !keep.contains(k)).cloned().collect();
        ks.sort_by(|a, b| {
            let d = |k: &(u8, u32, u32)| {
                let n = (1u32 << k.0) as f64;
                ((k.1 as f64 + 0.5) / n - cx).abs() + ((k.2 as f64 + 0.5) / n - cy).abs()
            };
            d(b).partial_cmp(&d(a)).unwrap_or(std::cmp::Ordering::Equal)
        });
        for k in ks.into_iter().take(40) {
            if let Some(t) = self.tiles.remove(&k) {
                for b in t.bufs {
                    self.g.delete_buffer(Some(&b));
                }
            }
        }
    }

    // ---------- calques de l'appli ----------

    /// Remplace un calque ; le calque 0 (réseau) passe de l'ancien au nouveau en fondu enchaîné (220 ms).
    pub fn set_overlay_fade(&mut self, i: usize, v: &[f32], col: &[u8], idx: &[u32], hw: f32, casing: Option<[f32; 4]>, fade: bool) {
        if fade && i < self.overlays.len() && self.overlays[i].n > 0 {
            let Some(vao) = self.g.create_vertex_array() else { return };
            let old = std::mem::replace(&mut self.overlays[i], Lines { vao, n: 0, bufs: vec![], hw: 0.0, hw2: 0.0, casing: None, alpha: 1.0 });
            if let Some(p) = self.fade_prev.replace(old) {
                for b in p.bufs {
                    self.g.delete_buffer(Some(&b));
                }
                self.g.delete_vertex_array(Some(&p.vao));
            }
            self.fade_t0 = js_sys::Date::now();
        }
        self.set_overlay(i, v, col, idx, hw, casing);
    }

    pub fn set_alpha(&mut self, i: usize, a: f32) {
        if let Some(o) = self.overlays.get_mut(i) {
            if (o.alpha - a).abs() > 1e-3 {
                o.alpha = a;
                self.dirty = true;
            }
        }
    }

    pub fn set_hw2(&mut self, i: usize, hw2: f32) {
        if let Some(o) = self.overlays.get_mut(i) {
            if (o.hw2 - hw2).abs() > 1e-3 {
                o.hw2 = hw2;
                self.dirty = true;
            }
        }
    }

    pub fn set_overlay(&mut self, i: usize, v: &[f32], col: &[u8], idx: &[u32], hw: f32, casing: Option<[f32; 4]>) {
        let mut bufs = vec![];
        let l = if idx.is_empty() { None } else { make_lines(&self.g, &self.line, v, col, idx, &mut bufs) };
        while self.overlays.len() <= i {
            let Some(vao) = self.g.create_vertex_array() else { return };
            self.overlays.push(Lines { vao, n: 0, bufs: vec![], hw: 0.0, hw2: 0.0, casing: None, alpha: 1.0 });
        }
        let o = &mut self.overlays[i];
        for b in o.bufs.drain(..) {
            self.g.delete_buffer(Some(&b));
        }
        if let Some((vao, n)) = l {
            o.vao = vao;
            o.n = n;
            o.bufs = bufs;
        } else {
            o.n = 0;
        }
        o.hw = hw;
        if o.hw2 <= 0.0 {
            o.hw2 = hw;
        }
        o.casing = casing;
        self.dirty = true;
    }

    /// Point (lat, lon) → px écran CSS
    pub fn px(&self, lat: f64, lon: f64) -> Option<(f64, f64)> {
        let (x, y) = merc(lat, lon);
        self.cam.project(x, y, 0.0)
    }

    /// Termine tout de suite le déplacement de caméra en cours.
    pub fn settle(&mut self) {
        if let Some(a) = self.anim.take() {
            self.cam = a.to;
            self.moved();
            self.dirty = true;
        }
    }

    pub fn fly(&mut self, lat: f64, lon: f64, zoom: Option<f64>, dur: f64) {
        let (x, y) = merc(lat, lon);
        let mut to = self.cam;
        to.zoom = zoom.unwrap_or(to.zoom).clamp(3.0, 19.5);
        // centre décalé pour viser le milieu de la zone visible (entre la barre du haut et la feuille)
        to.cx = x;
        to.cy = y;
        let dy = (self.pad_bottom - self.pad_top) / 2.0;
        if dy.abs() > 1.0 {
            let mut t2 = to;
            t2.cx = x;
            t2.cy = y;
            t2.pin(x, y, t2.w / 2.0, t2.h / 2.0 - dy);
            to = t2;
        }
        self.anim_to(to, dur);
    }

    pub fn anim_to(&mut self, to: Camera, dur: f64) {
        let reduce = web_sys::window().and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten()).map(|m| m.matches()).unwrap_or(false);
        if dur <= 0.0 || reduce {
            self.cam = to;
            self.dirty = true;
            return;
        }
        self.gest.inertia = None;
        self.anim = Some(Anim { from: self.cam, to, t0: now(), dur });
        self.dirty = true;
    }

    pub fn animating(&self) -> bool {
        self.anim.is_some() || self.gest.inertia.is_some() || !self.gest.ptrs.is_empty()
    }

    // ---------- rendu ----------

    pub fn frame(&mut self, t: f64) {
        let jobs: Vec<Deferred> = DEFER.with(|d| std::mem::take(&mut *d.borrow_mut()));
        for j in jobs {
            j(self);
        }
        // taille du canevas
        let (cw, ch) = (self.canvas.client_width() as f64, self.canvas.client_height() as f64);
        if cw > 0.0 && (cw != self.cam.w || ch != self.cam.h || self.canvas.width() != (cw * self.dpr) as u32) {
            self.cam.w = cw;
            self.cam.h = ch;
            self.canvas.set_width((cw * self.dpr) as u32);
            self.canvas.set_height((ch * self.dpr) as u32);
            self.dirty = true;
        }
        // animation de caméra
        if let Some(a) = self.anim {
            let k = ((t - a.t0) / a.dur).clamp(0.0, 1.0);
            let e = 1.0 - (1.0 - k).powi(3);
            let l = |x: f64, y: f64| x + (y - x) * e;
            let mut db = a.to.bearing - a.from.bearing;
            if db > 180.0 {
                db -= 360.0
            }
            if db < -180.0 {
                db += 360.0
            }
            self.cam.cx = l(a.from.cx, a.to.cx);
            self.cam.cy = l(a.from.cy, a.to.cy);
            self.cam.zoom = l(a.from.zoom, a.to.zoom);
            self.cam.bearing = a.from.bearing + db * e;
            self.cam.pitch = l(a.from.pitch, a.to.pitch);
            self.dirty = true;
            if k >= 1.0 {
                self.anim = None;
                self.moved();
            }
        }
        // élan après un glissé
        if let Some((vx, vy, t0)) = self.gest.inertia {
            let dt = 16.0;
            let decay = (-(t - t0) / 325.0).exp();
            let (dx, dy) = (vx * dt * decay, vy * dt * decay);
            if decay < 0.04 || (dx.abs() + dy.abs()) < 0.15 {
                self.gest.inertia = None;
                self.moved();
            } else {
                let (sx, sy) = (self.cam.w / 2.0, self.cam.h / 2.0);
                if let Some((x, y)) = self.cam.unproject(sx - dx, sy - dy) {
                    self.cam.pin(x, y, sx, sy);
                }
                self.dirty = true;
            }
        }
        // tuiles brutes reçues : une par image pour ne pas saccader
        let next = self.raw.borrow_mut().pop();
        if let Some((k, b)) = next {
            self.upload(k, &b);
        }
        let (tz, need) = self.needed();
        for k in &need {
            self.request(*k);
        }
        let keep: HashSet<_> = need.iter().cloned().collect();
        self.evict(&keep);

        if let Some(mut h) = self.on_frame.take() {
            if h(self, t) {
                self.dirty = true;
            }
            self.on_frame = Some(h);
        }
        self.step_relief(t, &need);
        // le plan schématique couvre tout l'écran : la carte attend dessous
        if !self.dirty || crate::schema::covers() {
            return;
        }
        self.dirty = false;
        self.draw(tz, &need);
    }

    fn draw(&mut self, tz: u8, need: &[(u8, u32, u32)]) {
        let gg = self.g.clone();
        let g = &gg;
        let c = self.cam;
        g.viewport(0, 0, self.canvas.width() as i32, self.canvas.height() as i32);
        let land = rgba(self.theme.land);
        g.clear_color(land[0], land[1], land[2], 1.0);
        g.depth_mask(true);
        g.clear(G::COLOR_BUFFER_BIT | G::DEPTH_BUFFER_BIT);
        g.disable(G::DEPTH_TEST);
        g.enable(G::BLEND);
        g.blend_func(G::ONE, G::ONE_MINUS_SRC_ALPHA);
        let m: Vec<f32> = c.matrix().iter().map(|v| *v as f32).collect();
        let world = c.world();
        // tuiles à dessiner : celles du niveau voulu, sinon un parent déjà chargé
        let mut draw: Vec<(u8, u32, u32)> = vec![];
        let mut seen = HashSet::new();
        for &k in need {
            let mut kk = k;
            loop {
                if self.tiles.contains_key(&kk) {
                    if seen.insert(kk) {
                        draw.push(kk);
                    }
                    break;
                }
                if kk.0 == 0 || tz - kk.0 >= 5 {
                    break;
                }
                kk = (kk.0 - 1, kk.1 / 2, kk.2 / 2);
            }
        }
        draw.sort_by_key(|k| k.0);
        let org = |k: &(u8, u32, u32)| {
            let n = (1u32 << k.0) as f64;
            let mut dx = k.1 as f64 / n - c.cx;
            if dx > 0.5 {
                dx -= 1.0
            }
            if dx < -0.5 {
                dx += 1.0
            }
            ([(dx * world) as f32, ((k.2 as f64 / n - c.cy) * world) as f32], (world / n / 4096.0) as f32)
        };
        // surfaces
        g.use_program(Some(&self.fill.p));
        g.uniform_matrix4fv_with_f32_array(self.fill.u("u_m"), false, &m);
        g.uniform1f(self.fill.u("u_z"), 0.0);
        g.uniform1f(self.fill.u("u_use"), 0.0);
        for k in &draw {
            let t = &self.tiles[k];
            if let Some((v, n)) = &t.fill {
                let (o, s) = org(k);
                g.uniform2f(self.fill.u("u_org"), o[0], o[1]);
                g.uniform1f(self.fill.u("u_sc"), s);
                g.bind_vertex_array(Some(v));
                g.draw_elements_with_i32(G::TRIANGLES, *n, G::UNSIGNED_INT, 0);
            }
        }
        // bâtiments, en fondu entre z 14,5 et 15,5
        // en relief, l'emprise au sol reste dessinée dessous (ombre portée) et donne le contour avant la vague
        let ba = ((c.zoom - 14.5) as f32).clamp(0.0, 1.0);
        if ba > 0.0 {
            let b = rgba(self.theme.building);
            let lc = rgba(self.theme.land);
            let col = [lc[0] + (b[0] - lc[0]) * ba, lc[1] + (b[1] - lc[1]) * ba, lc[2] + (b[2] - lc[2]) * ba, 1.0];
            g.uniform4f(self.fill.u("u_col"), col[0], col[1], col[2], col[3]);
            g.uniform1f(self.fill.u("u_use"), 1.0);
            for k in &draw {
                let t = &self.tiles[k];
                if let Some((v, n)) = &t.bld {
                    let (o, s) = org(k);
                    g.uniform2f(self.fill.u("u_org"), o[0], o[1]);
                    g.uniform1f(self.fill.u("u_sc"), s);
                    g.bind_vertex_array(Some(v));
                    g.draw_elements_with_i32(G::TRIANGLES, *n, G::UNSIGNED_INT, 0);
                }
            }
        }
        // routes : bordures puis remplissage
        let hw = style::half_widths(c.zoom as f32);
        let mut hw12 = [0f32; 12];
        hw12[..NCLS].copy_from_slice(&hw);
        g.use_program(Some(&self.line.p));
        g.uniform_matrix4fv_with_f32_array(self.line.u("u_m"), false, &m);
        g.uniform1f(self.line.u("u_fade"), 1.0);
        g.uniform1fv_with_f32_array(self.line.u("u_hw"), &hw12);
        let casing = rgba(self.theme.casing);
        let cw = self.theme.casing_w * ((c.zoom as f32 - 13.0) / 2.0).clamp(0.0, 1.0);
        for pass in 0..2 {
            if pass == 0 && cw <= 0.0 {
                continue;
            }
            g.uniform1f(self.line.u("u_extra"), if pass == 0 { cw } else { 0.0 });
            let cc = if pass == 0 { casing } else { [0.0; 4] };
            g.uniform4f(self.line.u("u_case"), cc[0], cc[1], cc[2], cc[3]);
            for k in &draw {
                let t = &self.tiles[k];
                if let Some((v, n)) = &t.line {
                    let (o, s) = org(k);
                    g.uniform2f(self.line.u("u_org"), o[0], o[1]);
                    g.uniform1f(self.line.u("u_sc"), s);
                    g.bind_vertex_array(Some(v));
                    g.draw_elements_with_i32(G::TRIANGLES, *n, G::UNSIGNED_INT, 0);
                }
            }
        }
        // calques de l'appli (réseau)
        let ro = [((REF.0 - c.cx) * world) as f32, ((REF.1 - c.cy) * world) as f32];
        let rs = (world / RS) as f32;
        let k = ((js_sys::Date::now() - self.fade_t0) / 220.0).clamp(0.0, 1.0) as f32;
        let k = 1.0 - (1.0 - k) * (1.0 - k);
        if k >= 1.0 {
            if let Some(p) = self.fade_prev.take() {
                for b in p.bufs {
                    g.delete_buffer(Some(&b));
                }
                g.delete_vertex_array(Some(&p.vao));
            }
        } else {
            self.dirty = true;
        }
        let draw_lines = |o: &Lines, fade: f32| {
            if o.n == 0 || fade <= 0.0 {
                return;
            }
            g.uniform1f(self.line.u("u_fade"), fade * o.alpha);
            g.uniform2f(self.line.u("u_org"), ro[0], ro[1]);
            g.uniform1f(self.line.u("u_sc"), rs);
            g.bind_vertex_array(Some(&o.vao));
            let mut h = [0f32; 12];
            h[0] = o.hw;
            h[1] = o.hw2;
            g.uniform1fv_with_f32_array(self.line.u("u_hw"), &h);
            if let Some(cs) = o.casing {
                g.uniform1f(self.line.u("u_extra"), 1.4);
                g.uniform4f(self.line.u("u_case"), cs[0], cs[1], cs[2], cs[3]);
                g.draw_elements_with_i32(G::TRIANGLES, o.n, G::UNSIGNED_INT, 0);
            }
            g.uniform1f(self.line.u("u_extra"), 0.0);
            g.uniform4f(self.line.u("u_case"), 0.0, 0.0, 0.0, 0.0);
            g.draw_elements_with_i32(G::TRIANGLES, o.n, G::UNSIGNED_INT, 0);
        };
        if let Some(p) = &self.fade_prev {
            draw_lines(p, 1.0 - k);
        }
        for (i, o) in self.overlays.iter().enumerate() {
            draw_lines(o, if i == 0 && self.fade_prev.is_some() { k } else { 1.0 });
        }
        g.uniform1f(self.line.u("u_fade"), 1.0);
        // tracé du guidage au sol, ville en relief, puis tracé en transparence à travers les bâtiments
        self.draw_route(&m, ro, rs, 1.0);
        if self.wave > 1.0 && c.zoom > 14.6 {
            self.draw_relief(&m, &draw, &org);
            self.draw_route(&m, ro, rs, if self.theme.dark { 0.36 } else { 0.55 });
        }
        // étiquettes du fond de carte, sous les véhicules
        let mut lab = vec![];
        if self.labels_on {
            self.layout_labels(&draw, tz, &mut lab);
        }
        // lutins
        if self.atlas.dirty {
            self.atlas.dirty = false;
            g.bind_texture(G::TEXTURE_2D, Some(&self.tex));
            g.pixel_storei(G::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
            let _ = g.tex_image_2d_with_u32_and_u32_and_html_canvas_element(G::TEXTURE_2D, 0, G::RGBA as i32, G::RGBA, G::UNSIGNED_BYTE, &self.atlas.canvas);
        }
        g.use_program(Some(&self.spr.p));
        g.uniform_matrix4fv_with_f32_array(self.spr.u("u_m"), false, &m);
        g.uniform2f(self.spr.u("u_org"), ro[0], ro[1]);
        g.uniform1f(self.spr.u("u_sc"), rs);
        g.uniform2f(self.spr.u("u_vp"), c.w as f32, c.h as f32);
        g.uniform1i(self.spr.u("u_tex"), 0);
        g.active_texture(G::TEXTURE0);
        g.bind_texture(G::TEXTURE_2D, Some(&self.tex));
        g.bind_vertex_array(Some(&self.spr_vao));
        let ground = std::mem::take(&mut self.ground);
        let screen = std::mem::take(&mut self.screen);
        for (list, gr) in [(&lab, 0), (&ground, 1), (&screen, 0)] {
            if list.is_empty() {
                continue;
            }
            g.uniform1i(self.spr.u("u_ground"), gr);
            g.uniform1f(self.spr.u("u_aa"), 0.08);
            g.bind_buffer(G::ARRAY_BUFFER, Some(&self.inst));
            unsafe {
                let v = js_sys::Float32Array::view(list);
                g.buffer_data_with_array_buffer_view(G::ARRAY_BUFFER, &v, G::STREAM_DRAW);
            }
            g.draw_arrays_instanced(G::TRIANGLE_STRIP, 0, 4, (list.len() / SPR_STRIDE) as i32);
        }
        self.ground = ground;
        self.screen = screen;
        g.bind_vertex_array(None);
        let _ = &self.quad;
    }

    /// Vague du relief et mise en volume des tuiles proches, par petits lots pour ne pas saccader.
    fn step_relief(&mut self, t: f64, need: &[(u8, u32, u32)]) {
        let dt = ((t - self.wave_t) / 1000.0).clamp(0.0, 0.1);
        self.wave_t = t;
        let w0 = self.wave;
        if self.relief {
            if w0 == 0.0 {
                self.wave_c = (self.cam.cx, self.cam.cy);
            }
            self.wave = (w0 + (140.0 + w0 * 1.7) * dt).min(4000.0);
        } else {
            self.wave = (w0.min(1200.0) - (w0.min(1200.0) * 6.0 + 60.0) * dt).max(0.0);
        }
        if self.wave != w0 {
            self.dirty = true;
        }
        if !self.relief {
            return;
        }
        for k in need.iter().take(12) {
            let Some(tl) = self.tiles.get_mut(k) else { continue };
            if tl.vol_n >= tl.raw3.len() {
                continue;
            }
            let end = (tl.vol_n + 260).min(tl.raw3.len());
            let (v, ix) = crate::relief::extrude(&tl.raw3[tl.vol_n..end]);
            tl.vol_n = end;
            if end == tl.raw3.len() {
                tl.raw3 = vec![];
                tl.vol_n = 0;
            }
            if !ix.is_empty() {
                let g = &self.g;
                if let Some(vao) = gl::vao(g) {
                    if let Some(b) = gl::f32buf(g, &v, G::STATIC_DRAW) {
                        gl::attr(g, g.get_attrib_location(&self.vol.p, "a_p") as u32, 4, 0, 0);
                        tl.bufs.push(b);
                    }
                    if let Some(b) = gl::idxbuf(g, &ix) {
                        tl.bufs.push(b);
                    }
                    g.bind_vertex_array(None);
                    tl.vol.push((vao, ix.len() as i32));
                }
            }
            self.dirty = true;
            break;
        }
    }

    pub fn px_per_m(&self) -> f64 {
        self.cam.world() * crate::camera::meters_per_unit(49.44).recip()
    }

    fn draw_relief(&self, m: &[f32], draw: &[(u8, u32, u32)], org: &dyn Fn(&(u8, u32, u32)) -> ([f32; 2], f32)) {
        let (g, p, c) = (&self.g, &self.vol, self.cam);
        g.use_program(Some(&p.p));
        g.uniform_matrix4fv_with_f32_array(p.u("u_m"), false, m);
        g.uniform1f(p.u("u_ppm"), self.px_per_m() as f32);
        let w = c.world();
        g.uniform2f(p.u("u_c"), ((self.wave_c.0 - c.cx) * w) as f32, ((self.wave_c.1 - c.cy) * w) as f32);
        g.uniform1f(p.u("u_wave"), self.wave as f32);
        g.uniform1f(p.u("u_far"), (4200.0 / self.px_per_m()).clamp(500.0, 2600.0) as f32);
        let set = |n: &str, v: u32| {
            let q = rgba(style::hx(v));
            g.uniform3f(p.u(n), q[0], q[1], q[2]);
        };
        let l = rgba(self.theme.land);
        g.uniform3f(p.u("u_land"), l[0], l[1], l[2]);
        let (lo, hi, roof) = if self.theme.dark { (0x1a1f29, 0x323b4b, 0x3a4456) } else { (0xb9c2ce, 0xdfe4ea, 0xf8fafc) };
        set("u_lo", lo);
        set("u_hi", hi);
        set("u_roof", roof);
        g.uniform1f(p.u("u_a"), if self.theme.dark { 0.86 } else { 0.84 });
        g.enable(G::DEPTH_TEST);
        g.depth_func(G::LEQUAL);
        // profondeur d'abord : chaque pixel n'est coloré qu'une fois, la transparence reste propre
        for pass in 0..2 {
            let on = pass == 1;
            g.color_mask(on, on, on, on);
            for k in draw {
                let t = &self.tiles[k];
                if t.vol.is_empty() {
                    continue;
                }
                let (o, s) = org(k);
                g.uniform2f(p.u("u_org"), o[0], o[1]);
                g.uniform1f(p.u("u_sc"), s);
                for (v, n) in &t.vol {
                    g.bind_vertex_array(Some(v));
                    g.draw_elements_with_i32(G::TRIANGLES, *n, G::UNSIGNED_INT, 0);
                }
            }
        }
        g.disable(G::DEPTH_TEST);
    }

    /// Remplace le tracé du guidage (None : retiré).
    pub fn set_route(&mut self, parts: Option<&[(Vec<(f64, f64)>, f64, [u8; 3], bool)]>) {
        let old = self.route.take();
        let (done, pulse, alpha) = old.as_ref().map(|o| (o.done, o.pulse, o.alpha)).unwrap_or((0.0, -1e6, 0.0));
        if let Some(o) = old {
            for b in &o.bufs {
                self.g.delete_buffer(Some(b));
            }
            self.g.delete_vertex_array(Some(&o.vao));
        }
        self.dirty = true;
        let Some(parts) = parts else { return };
        let (v, ix) = crate::relief::strip(parts);
        let g = &self.g;
        let Some(vao) = gl::vao(g) else { return };
        let mut bufs = vec![];
        if let Some(b) = gl::f32buf(g, &v, G::STATIC_DRAW) {
            let st = (crate::relief::RSTRIDE * 4) as i32;
            for (n, sz, off) in [("a_pos", 2, 0), ("a_off", 2, 2), ("a_sd", 2, 4), ("a_col", 3, 6), ("a_kind", 1, 9)] {
                gl::attr(g, g.get_attrib_location(&self.rte.p, n) as u32, sz, st, off * 4);
            }
            bufs.push(b);
        }
        bufs.extend(gl::idxbuf(g, &ix));
        g.bind_vertex_array(None);
        self.route = Some(Route { vao, n: ix.len() as i32, bufs, done, pulse, alpha });
    }

    fn draw_route(&self, m: &[f32], ro: [f32; 2], rs: f32, a: f32) {
        let Some(r) = self.route.as_ref().filter(|r| r.n > 0) else { return };
        let (g, p) = (&self.g, &self.rte);
        let z = self.cam.zoom as f32;
        let hw = (2.6 + (z - 13.0).clamp(0.0, 5.0) * 1.15).max(2.4);
        g.use_program(Some(&p.p));
        g.uniform_matrix4fv_with_f32_array(p.u("u_m"), false, m);
        g.uniform2f(p.u("u_org"), ro[0], ro[1]);
        g.uniform1f(p.u("u_sc"), rs);
        g.uniform1f(p.u("u_hw"), hw);
        g.uniform1f(p.u("u_w"), hw * 3.4);
        g.uniform1f(p.u("u_ppm"), self.px_per_m() as f32);
        g.uniform1f(p.u("u_done"), r.done as f32);
        g.uniform1f(p.u("u_pulse"), r.pulse as f32);
        g.uniform1f(p.u("u_a"), a * r.alpha);
        g.uniform1f(p.u("u_glow"), if a < 1.0 { 0.0 } else if self.theme.dark { 1.0 } else { 0.55 });
        let (d, c) = if self.theme.dark { ([0.30, 0.34, 0.40], [0.04, 0.05, 0.06]) } else { ([0.70, 0.74, 0.79], [1.0, 1.0, 1.0]) };
        g.uniform3f(p.u("u_dim"), d[0], d[1], d[2]);
        g.uniform3f(p.u("u_case"), c[0], c[1], c[2]);
        g.bind_vertex_array(Some(&r.vao));
        g.draw_elements_with_i32(G::TRIANGLES, r.n, G::UNSIGNED_INT, 0);
    }

    fn layout_labels(&mut self, draw: &[(u8, u32, u32)], tz: u8, out: &mut Vec<f32>) {
        let c = self.cam;
        let world = c.world();
        let col = self.theme.label;
        let halo = self.theme.halo;
        let cs = format!("rgb({},{},{})", col[0], col[1], col[2]);
        let hs = format!("rgba({},{},{},0.92)", halo[0], halo[1], halo[2]);
        let wc = if self.theme.dark { "rgb(84,120,160)" } else { "rgb(98,135,170)" };
        let mut cand: Vec<(u8, f64, f64, f32, &Label)> = vec![];
        for k in draw {
            if k.0 != tz {
                continue;
            }
            let n = (1u32 << k.0) as f64;
            for l in &self.tiles[k].labels {
                let show = match l.kind {
                    LabelKind::Place => match l.rank {
                        0 => true,
                        1 => c.zoom > 10.0,
                        2 => c.zoom > 12.0,
                        _ => c.zoom > 13.5 && c.zoom < 16.5,
                    },
                    LabelKind::Street => c.zoom >= 15.0 + if l.rank > 7 { 0.8 } else { 0.0 },
                    LabelKind::Water => c.zoom > 12.5,
                };
                if !show {
                    continue;
                }
                let (x, y) = ((k.1 as f64 + l.x as f64 / 4096.0) / n, (k.2 as f64 + l.y as f64 / 4096.0) / n);
                if let Some((sx, sy)) = c.project(x, y, 0.0) {
                    if sx < -40.0 || sy < self.pad_top - 10.0 || sx > c.w + 40.0 || sy > c.h - self.pad_bottom + 10.0 {
                        continue;
                    }
                    // angle à l'écran pour les rues
                    let mut ang = 0f32;
                    if l.kind == LabelKind::Street {
                        let (dx, dy) = ((l.angle as f64).cos() * 40.0 / 4096.0 / n, (l.angle as f64).sin() * 40.0 / 4096.0 / n);
                        if let Some((ex, ey)) = c.project(x + dx, y + dy, 0.0) {
                            let mut a = (ey - sy).atan2(ex - sx);
                            if a > std::f64::consts::FRAC_PI_2 {
                                a -= std::f64::consts::PI
                            }
                            if a < -std::f64::consts::FRAC_PI_2 {
                                a += std::f64::consts::PI
                            }
                            ang = a as f32;
                        }
                    }
                    cand.push((l.rank, sx, sy, ang, l));
                }
            }
        }
        cand.sort_by(|a, b| a.0.cmp(&b.0));
        self.lbl_boxes.clear();
        let _ = world;
        let mut placed = 0;
        let mut seen_names: HashSet<&str> = HashSet::new();
        for (rank, sx, sy, ang, l) in cand {
            if placed > 60 || !seen_names.insert(l.text.as_str()) && l.kind == LabelKind::Street {
                continue;
            }
            let (px, w, color): (f64, u32, &str) = match l.kind {
                LabelKind::Place => (if rank == 0 { 15.0 } else if rank <= 2 { 13.0 } else { 11.5 }, if rank <= 1 { 700 } else { 600 }, &cs),
                LabelKind::Street => (11.0, 500, &cs),
                LabelKind::Water => (11.5, 500, wc),
            };
            let text = if l.kind == LabelKind::Place && rank == 3 { l.text.to_uppercase() } else { l.text.clone() };
            let Some(s) = self.atlas.text(&text, px, w, color, &hs) else { continue };
            let (cw, sw) = ((ang as f64).cos().abs(), (ang as f64).sin().abs());
            let (bw, bh) = (s.w as f64 * cw + s.h as f64 * sw, s.w as f64 * sw + s.h as f64 * cw);
            let bx = [sx - bw / 2.0 - 4.0, sy - bh / 2.0 - 3.0, sx + bw / 2.0 + 4.0, sy + bh / 2.0 + 3.0];
            if self.lbl_boxes.iter().any(|b| !(bx[2] < b[0] || bx[0] > b[2] || bx[3] < b[1] || bx[1] > b[3])) {
                continue;
            }
            self.lbl_boxes.push(bx);
            out.extend_from_slice(&[sx as f32, sy as f32, s.w, s.h, ang, s.uv[0], s.uv[1], s.uv[2], s.uv[3], 1.0, 1.0, 1.0, 1.0, 0.0]);
            placed += 1;
        }
    }

    /// Zones d'écran occupées par les étiquettes (pour que l'appli évite d'y poser ses noms d'arrêts).
    pub fn label_boxes(&self) -> &[[f64; 4]] {
        &self.lbl_boxes
    }

    fn moved(&mut self) {
        if let Some(mut h) = self.on_move.take() {
            h(self);
            self.on_move = Some(h);
        }
    }

    // ---------- gestes ----------

    pub fn pointer_down(&mut self, id: i32, x: f64, y: f64, t: f64) {
        self.anim = None;
        self.gest.inertia = None;
        self.gest.ptrs.retain(|p| p.0 != id);
        self.gest.ptrs.push((id, x, y));
        self.gest.last = Some((x, y, t));
        self.gest.vel = (0.0, 0.0);
        if self.gest.ptrs.len() == 1 {
            self.gest.down = Some((x, y, t));
            self.gest.moved = false;
            self.gest.anchor = self.cam.unproject(x, y);
        } else if self.gest.ptrs.len() == 2 {
            self.start_pinch();
        }
    }

    fn start_pinch(&mut self) {
        let (a, b) = (self.gest.ptrs[0], self.gest.ptrs[1]);
        let (mx, my) = ((a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0);
        let d = ((a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt().max(1.0);
        let ang = (b.2 - a.2).atan2(b.1 - a.1);
        if let Some(an) = self.cam.unproject(mx, my) {
            self.gest.pinch = Some((d, ang, self.cam.zoom, self.cam.bearing, 0.0, an, false));
        }
        self.gest.moved = true;
    }

    pub fn pointer_move(&mut self, id: i32, x: f64, y: f64, t: f64) {
        let Some(p) = self.gest.ptrs.iter_mut().find(|p| p.0 == id) else { return };
        p.1 = x;
        p.2 = y;
        if self.gest.ptrs.len() == 1 {
            if let Some((dx0, dy0, _)) = self.gest.down {
                if ((x - dx0).powi(2) + (y - dy0).powi(2)).sqrt() > 6.0 {
                    self.gest.moved = true;
                }
            }
            if self.gest.moved {
                self.touched = true;
            }
        } else {
            self.touched = true;
        }
        if self.gest.ptrs.len() == 1 {
            if self.gest.moved {
                if let Some((ax, ay)) = self.gest.anchor {
                    self.cam.pin(ax, ay, x, y);
                    self.dirty = true;
                }
            }
            if let Some((lx, ly, lt)) = self.gest.last {
                let dt = (t - lt).max(1.0);
                let k = 0.35;
                self.gest.vel = (self.gest.vel.0 * (1.0 - k) + (x - lx) / dt * k, self.gest.vel.1 * (1.0 - k) + (y - ly) / dt * k);
            }
            self.gest.last = Some((x, y, t));
        } else if self.gest.ptrs.len() >= 2 {
            let Some((d0, a0, z0, b0, _, an, rot)) = self.gest.pinch else { return };
            let (a, b) = (self.gest.ptrs[0], self.gest.ptrs[1]);
            let (mx, my) = ((a.1 + b.1) / 2.0, (a.2 + b.2) / 2.0);
            let d = ((a.1 - b.1).powi(2) + (a.2 - b.2).powi(2)).sqrt().max(1.0);
            let ang = (b.2 - a.2).atan2(b.1 - a.1);
            let mut da = (ang - a0).to_degrees();
            if da > 180.0 {
                da -= 360.0
            }
            if da < -180.0 {
                da += 360.0
            }
            let rot = rot || da.abs() > 14.0;
            self.cam.zoom = (z0 + (d / d0).log2()).clamp(3.0, 19.5);
            if rot {
                self.cam.bearing = (b0 - da).rem_euclid(360.0);
            }
            if let Some(p) = self.gest.pinch.as_mut() {
                p.6 = rot;
            }
            self.cam.pin(an.0, an.1, mx, my);
            self.dirty = true;
        }
    }

    pub fn pointer_up(&mut self, id: i32, x: f64, y: f64, t: f64) {
        let n = self.gest.ptrs.len();
        self.gest.ptrs.retain(|p| p.0 != id);
        if n >= 2 {
            self.gest.pinch = None;
            if let Some(p) = self.gest.ptrs.first().copied() {
                self.gest.anchor = self.cam.unproject(p.1, p.2);
                self.gest.last = Some((p.1, p.2, t));
                self.gest.vel = (0.0, 0.0);
            }
            if self.gest.ptrs.is_empty() {
                self.moved();
            }
            return;
        }
        if n != 1 {
            return;
        }
        if !self.gest.moved {
            // tape simple ou double tape (zoom avant)
            if t - self.gest.last_tap < 300.0 {
                self.gest.last_tap = 0.0;
                if let Some((ax, ay)) = self.cam.unproject(x, y) {
                    let mut to = self.cam;
                    to.zoom = (to.zoom + 1.0).min(19.5);
                    to.pin(ax, ay, x, y);
                    self.anim_to(to, 260.0);
                }
            } else {
                self.gest.last_tap = t;
                if let Some(mut h) = self.on_tap.take() {
                    h(self, x, y);
                    self.on_tap = Some(h);
                }
            }
            return;
        }
        let since = self.gest.last.map(|l| t - l.2).unwrap_or(999.0);
        let v = self.gest.vel;
        if since < 60.0 && (v.0.abs() + v.1.abs()) > 0.25 {
            let cap = 3.5;
            let s = ((v.0 * v.0 + v.1 * v.1).sqrt() / cap).max(1.0);
            self.gest.inertia = Some((v.0 / s, v.1 / s, t));
        } else {
            self.moved();
        }
    }

    pub fn wheel(&mut self, x: f64, y: f64, dy: f64) {
        self.anim = None;
        self.touched = true;
        let Some((ax, ay)) = self.cam.unproject(x, y) else { return };
        self.cam.zoom = (self.cam.zoom - dy * 0.0025).clamp(3.0, 19.5);
        self.cam.pin(ax, ay, x, y);
        self.dirty = true;
        self.moved();
    }
}

fn make_lines(g: &G, p: &Prog, v: &[f32], col: &[u8], idx: &[u32], bufs: &mut Vec<WebGlBuffer>) -> Option<(WebGlVertexArrayObject, i32)> {
    let vao = gl::vao(g)?;
    let b = gl::f32buf(g, v, G::STATIC_DRAW)?;
    let la = |n: &str| g.get_attrib_location(&p.p, n) as u32;
    gl::attr(g, la("a_pos"), 2, 20, 0);
    gl::attr(g, la("a_off"), 2, 20, 8);
    gl::attr(g, la("a_cls"), 1, 20, 16);
    bufs.push(b);
    let b = gl::u8buf(g, col)?;
    gl::attr_u8n(g, la("a_col"), 4);
    bufs.push(b);
    bufs.push(gl::idxbuf(g, idx)?);
    g.bind_vertex_array(None);
    Some((vao, idx.len() as i32))
}

/// Crée le moteur sur le canevas, branche les gestes et la boucle d'images.
pub fn start(canvas: HtmlCanvasElement, theme: Theme) -> Result<(), String> {
    let e = Rc::new(RefCell::new(Engine::new(canvas.clone(), theme)?));
    ENGINE.with(|x| *x.borrow_mut() = Some(e.clone()));
    let pos = |ev: &web_sys::PointerEvent, c: &HtmlCanvasElement| {
        let r = c.get_bounding_client_rect();
        (ev.client_x() as f64 - r.left(), ev.client_y() as f64 - r.top(), ev.time_stamp())
    };
    {
        let (e2, c2) = (e.clone(), canvas.clone());
        let f = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |ev: web_sys::PointerEvent| {
            let _ = c2.set_pointer_capture(ev.pointer_id());
            let (x, y, t) = pos(&ev, &c2);
            e2.borrow_mut().pointer_down(ev.pointer_id(), x, y, t);
        });
        canvas.add_event_listener_with_callback("pointerdown", f.as_ref().unchecked_ref()).map_err(|_| "ev")?;
        f.forget();
    }
    {
        let (e2, c2) = (e.clone(), canvas.clone());
        let f = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |ev: web_sys::PointerEvent| {
            let (x, y, t) = pos(&ev, &c2);
            e2.borrow_mut().pointer_move(ev.pointer_id(), x, y, t);
        });
        canvas.add_event_listener_with_callback("pointermove", f.as_ref().unchecked_ref()).map_err(|_| "ev")?;
        f.forget();
    }
    for name in ["pointerup", "pointercancel"] {
        let (e2, c2) = (e.clone(), canvas.clone());
        let f = Closure::<dyn FnMut(web_sys::PointerEvent)>::new(move |ev: web_sys::PointerEvent| {
            let (x, y, t) = pos(&ev, &c2);
            e2.borrow_mut().pointer_up(ev.pointer_id(), x, y, t);
        });
        canvas.add_event_listener_with_callback(name, f.as_ref().unchecked_ref()).map_err(|_| "ev")?;
        f.forget();
    }
    {
        let (e2, c2) = (e.clone(), canvas.clone());
        let f = Closure::<dyn FnMut(web_sys::WheelEvent)>::new(move |ev: web_sys::WheelEvent| {
            ev.prevent_default();
            let r = c2.get_bounding_client_rect();
            let k = if ev.delta_mode() == 1 { 16.0 } else { 1.0 };
            e2.borrow_mut().wheel(ev.client_x() as f64 - r.left(), ev.client_y() as f64 - r.top(), ev.delta_y() * k);
        });
        let o = web_sys::AddEventListenerOptions::new();
        o.set_passive(false);
        canvas.add_event_listener_with_callback_and_add_event_listener_options("wheel", f.as_ref().unchecked_ref(), &o).map_err(|_| "ev")?;
        f.forget();
    }
    // boucle d'images
    let cb: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::new(RefCell::new(None));
    let cb2 = cb.clone();
    let e2 = e.clone();
    *cb.borrow_mut() = Some(Closure::new(move |t: f64| {
        if let Ok(mut en) = e2.try_borrow_mut() {
            let p0 = web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0);
            en.frame(t);
            let p1 = web_sys::window().and_then(|w| w.performance()).map(|p| p.now()).unwrap_or(0.0);
            // durée de calcul d'une image (moyenne glissante, pour les tests de fluidité)
            FT.with(|f| f.set(f.get() * 0.9 + (p1 - p0) * 0.1));
        }
        if let (Some(w), Some(f)) = (web_sys::window(), cb2.borrow().as_ref()) {
            let _ = w.request_animation_frame(f.as_ref().unchecked_ref());
        }
    }));
    if let (Some(w), Some(f)) = (web_sys::window(), cb.borrow().as_ref()) {
        let _ = w.request_animation_frame(f.as_ref().unchecked_ref());
    }
    std::mem::forget(cb);
    Ok(())
}
