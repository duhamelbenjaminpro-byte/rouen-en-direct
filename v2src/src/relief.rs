//! Ville en relief et tracé vivant du guidage : géométrie et nuanceurs.
//! Les bâtiments (hauteurs OpenStreetMap) se lèvent en vague ; le tracé est une seule bande dont le nuanceur
//! connaît la distance parcourue : fait, à faire, pointillés à pied, lueur qui court devant.

use crate::map::to_ref;

/// Bâtiment compact gardé avec la tuile ; la 3D n'est fabriquée que si le guidage en a besoin.
pub struct Bld {
    pub h: f32,
    pub min: f32,
    pub rings: Vec<Vec<[i16; 2]>>,
}

pub const VS: &str = r#"#version 300 es
in vec4 a_p;
uniform mat4 u_m; uniform vec2 u_org; uniform float u_sc; uniform float u_ppm; uniform vec2 u_c; uniform float u_wave; uniform float u_far;
out float v_s; out float v_h; out float v_f; out float v_k;
void main(){
  vec2 p = u_org + a_p.xy*u_sc;
  float k = clamp((u_wave - length(p-u_c)/u_ppm)/160.0, 0.0, 1.0);
  k = 1.0 - pow(1.0-k, 3.0);
  v_s=a_p.w; v_h=a_p.z; v_k=k; v_f = smoothstep(u_far*0.45, u_far, length(p)/u_ppm);
  gl_Position = u_m*vec4(p, a_p.z*k*u_ppm, 1.0); }"#;
pub const FS: &str = r#"#version 300 es
precision mediump float; in float v_s; in float v_h; in float v_f; in float v_k;
uniform vec3 u_land; uniform vec3 u_lo; uniform vec3 u_hi; uniform vec3 u_roof; uniform float u_a; out vec4 o;
void main(){
  vec3 c = v_s>1.5 ? u_roof : mix(u_lo, u_hi, v_s);
  c = mix(mix(u_land, c, 0.55), c, clamp(v_h/9.0, 0.0, 1.0));
  c = mix(c, u_land, v_f);
  float a = u_a * smoothstep(0.0, 0.25, v_k) * (1.0-v_f*0.9);
  o = vec4(c*a, a); }"#;

/// Volumes d'un lot de bâtiments : sommets (x, y, hauteur en m, teinte) et triangles. Teinte 2 = toit.
pub fn extrude(b: &[Bld]) -> (Vec<f32>, Vec<u32>) {
    let (mut v, mut ix): (Vec<f32>, Vec<u32>) = (vec![], vec![]);
    const L: (f32, f32) = (-0.55, -0.83);
    for b in b {
        let mut flat: Vec<f64> = vec![];
        let mut holes = vec![];
        for (k, r) in b.rings.iter().enumerate() {
            if k > 0 {
                holes.push(flat.len() / 2);
            }
            for p in r {
                flat.extend_from_slice(&[p[0] as f64, p[1] as f64]);
            }
            for i in 0..r.len() {
                let (p, q) = (r[i], r[(i + 1) % r.len()]);
                // bord de tuile : le bâtiment continue chez la voisine, pas de mur
                if p[0] == q[0] && !(1..4096).contains(&p[0]) || p[1] == q[1] && !(1..4096).contains(&p[1]) {
                    continue;
                }
                let (dx, dy) = ((q[0] - p[0]) as f32, (q[1] - p[1]) as f32);
                let l = dx.hypot(dy);
                if l < 0.5 {
                    continue;
                }
                let s = 0.5 + 0.5 * (dy / l * L.0 - dx / l * L.1);
                let n = (v.len() / 4) as u32;
                for (c, h) in [(p, b.min), (q, b.min), (p, b.h), (q, b.h)] {
                    v.extend_from_slice(&[c[0] as f32, c[1] as f32, h, s]);
                }
                ix.extend_from_slice(&[n, n + 1, n + 2, n + 1, n + 3, n + 2]);
            }
        }
        let Ok(tri) = earcutr::earcut(&flat, &holes, 2) else { continue };
        let n = (v.len() / 4) as u32;
        for c in flat.chunks_exact(2) {
            v.extend_from_slice(&[c[0] as f32, c[1] as f32, b.h, 2.0]);
        }
        ix.extend(tri.into_iter().map(|i| n + i as u32));
    }
    (v, ix)
}

// ---------- tracé vivant ----------

pub const RSTRIDE: usize = 10;

pub const RVS: &str = r#"#version 300 es
in vec2 a_pos; in vec2 a_off; in vec2 a_sd; in vec3 a_col; in float a_kind;
uniform mat4 u_m; uniform vec2 u_org; uniform float u_sc; uniform float u_w;
out vec2 v_sd; out vec3 v_col; flat out float v_kind;
void main(){ v_sd=a_sd; v_col=a_col; v_kind=a_kind; gl_Position=u_m*vec4(u_org+a_pos*u_sc+a_off*u_w,0.0,1.0); }"#;
pub const RFS: &str = r#"#version 300 es
precision highp float; in vec2 v_sd; in vec3 v_col; flat in float v_kind;
uniform float u_w; uniform float u_hw; uniform float u_ppm; uniform float u_done; uniform float u_pulse; uniform float u_a; uniform vec3 u_dim; uniform vec3 u_case; uniform float u_glow; out vec4 o;
void main(){
  float r = abs(v_sd.x)*u_w, d = v_sd.y;
  float ahead = smoothstep(u_done-1.5, u_done+1.5, d);
  float trail = d<u_pulse ? exp((d-u_pulse)/70.0) : exp((u_pulse-d)/7.0);
  trail *= ahead;
  vec3 c = mix(u_dim, v_col, ahead);
  float core, cs;
  if(v_kind>0.5){ // à pied : pastilles rondes
    float s = u_hw*2.9, q = mod(d*u_ppm, s)-s*0.5;
    core = 1.0-smoothstep(u_hw*0.82-0.8, u_hw*0.82+0.8, length(vec2(q, r)));
    cs = 0.0;
  } else {
    core = 1.0-smoothstep(u_hw-0.8, u_hw+0.8, r);
    cs = 1.0-smoothstep(u_hw+1.4, u_hw+3.0, r);
  }
  c = mix(c, vec3(1.0), trail*0.75);
  float gl = pow(clamp(1.0-(r-u_hw*0.6)/(u_w-u_hw*0.6),0.0,1.0),2.2) * u_glow * ahead * (0.42+trail*0.5);
  float a = core;
  vec3 rgb = c*core;
  rgb += u_case*cs*(1.0-a); a += cs*(1.0-a);
  rgb += mix(v_col, vec3(1.0), trail*0.4)*gl*(1.0-a); a += gl*(1.0-a);
  o = vec4(rgb, a)*u_a; }"#;

/// Virages arrondis (Chaikin), la distance suivant le même lissage. Les longs segments droits ne bougent pas.
fn round_corners(mut p: Vec<((f32, f32), f32)>) -> Vec<((f32, f32), f32)> {
    for _ in 0..3 {
        let mut o = vec![p[0]];
        for w in p.windows(2) {
            let (a, b) = (w[0], w[1]);
            let l = (b.0 .0 - a.0 .0).hypot(b.0 .1 - a.0 .1);
            // coupe au quart, sans dépasser ~9 m du sommet
            let k = (0.25f32).min(5.8 / l.max(0.01));
            let m = |t: f32| ((a.0 .0 + (b.0 .0 - a.0 .0) * t, a.0 .1 + (b.0 .1 - a.0 .1) * t), a.1 + (b.1 - a.1) * t);
            o.push(m(k));
            o.push(m(1.0 - k));
        }
        o.push(*p.last().unwrap());
        p = o;
    }
    p
}

/// Bande continue pour chaque tronçon : (points lat/lon, distance au départ du trajet, couleur, à pied).
pub fn strip(parts: &[(Vec<(f64, f64)>, f64, [u8; 3], bool)]) -> (Vec<f32>, Vec<u32>) {
    let (mut v, mut ix): (Vec<f32>, Vec<u32>) = (vec![], vec![]);
    for (pts, d0, col, walk) in parts {
        // à pied : pastilles posées une à une par l'appli (rondes même dans les virages)
        if *walk {
            continue;
        }
        // points confondus : ils donneraient une direction nulle
        let mut p: Vec<((f32, f32), f32)> = vec![];
        let mut d = *d0;
        for (i, q) in pts.iter().enumerate() {
            if i > 0 {
                d += crate::data::dist(pts[i - 1].0, pts[i - 1].1, q.0, q.1);
            }
            let r = to_ref(q.0, q.1);
            if p.last().is_none_or(|l| (l.0 .0 - r.0).hypot(l.0 .1 - r.1) > 0.05) {
                p.push((r, d as f32));
            }
        }
        if p.len() < 2 {
            continue;
        }
        let p = round_corners(p);
        let dir = |i: usize| {
            let (a, b) = (p[i].0, p[i + 1].0);
            let l = (b.0 - a.0).hypot(b.1 - a.1);
            ((b.0 - a.0) / l, (b.1 - a.1) / l)
        };
        let base = (v.len() / RSTRIDE) as u32;
        for i in 0..p.len() {
            let a = dir(i.saturating_sub(1));
            let b = dir(i.min(p.len() - 2));
            let (mut mx, mut my) = (-(a.1 + b.1), a.0 + b.0);
            let l = mx.hypot(my);
            if l < 0.3 {
                (mx, my) = (-b.1, b.0);
            } else {
                // onglet borné : pas de pointe dans les épingles
                let k = (1.0 / (l / 2.0)).min(1.6) / l;
                (mx, my) = (mx * k, my * k);
            }
            for s in [1.0f32, -1.0] {
                v.extend_from_slice(&[p[i].0 .0, p[i].0 .1, mx * s, my * s, s, p[i].1, col[0] as f32 / 255.0, col[1] as f32 / 255.0, col[2] as f32 / 255.0, *walk as u8 as f32]);
            }
            if i > 0 {
                let n = base + 2 * i as u32;
                ix.extend_from_slice(&[n - 2, n - 1, n, n - 1, n + 1, n]);
            }
        }
    }
    (v, ix)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_ferme() {
        let b = Bld { h: 10.0, min: 0.0, rings: vec![vec![[10, 10], [20, 10], [20, 20], [10, 20]]] };
        let (v, ix) = extrude(&[b]);
        // 4 murs de 4 sommets et un toit de 4
        assert_eq!((v.len() / 4, ix.len()), (20, 4 * 6 + 6));
        // bâtiment coupé au bord de la tuile : pas de mur sur la coupe
        let b = Bld { h: 10.0, min: 0.0, rings: vec![vec![[-60, 10], [20, 10], [20, 20], [-60, 20]]] };
        assert_eq!(extrude(&[b]).1.len(), 3 * 6 + 6);
    }
    #[test]
    fn bande_continue() {
        let (v, ix) = strip(&[(vec![(49.44, 1.09), (49.441, 1.09), (49.441, 1.09), (49.441, 1.091)], 100.0, [255, 0, 0], false)]);
        assert!(v.len() / RSTRIDE == 2 + ix.len() / 3 && ix.len() > 60);
        assert!((v[5] - 100.0).abs() < 1e-3 && v[v.len() - RSTRIDE + 5] > 280.0);
        assert!(v.iter().all(|x| x.is_finite()));
    }
}
