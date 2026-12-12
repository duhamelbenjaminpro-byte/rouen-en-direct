//! Lecture des tuiles vectorielles Mapbox Vector Tile (protobuf), sans dépendance.

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    S(String),
    N(f64),
    B(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Point,
    Line,
    Poly,
}

pub struct Feature {
    pub kind: Kind,
    /// paires (clé, valeur) en index dans les tables de la couche
    pub tags: Vec<(u32, u32)>,
    /// anneaux / lignes / points en coordonnées de tuile (0..extent)
    pub geom: Vec<Vec<[i32; 2]>>,
}

pub struct Layer {
    pub name: String,
    pub extent: u32,
    pub keys: Vec<String>,
    pub vals: Vec<Val>,
    pub features: Vec<Feature>,
}

impl Layer {
    pub fn get<'a>(&'a self, f: &Feature, key: &str) -> Option<&'a Val> {
        let k = self.keys.iter().position(|x| x == key)? as u32;
        f.tags.iter().find(|t| t.0 == k).and_then(|t| self.vals.get(t.1 as usize))
    }
    pub fn str<'a>(&'a self, f: &Feature, key: &str) -> &'a str {
        match self.get(f, key) {
            Some(Val::S(s)) => s,
            _ => "",
        }
    }
    pub fn num(&self, f: &Feature, key: &str) -> Option<f64> {
        match self.get(f, key) {
            Some(Val::N(n)) => Some(*n),
            _ => None,
        }
    }
}

struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn new(b: &'a [u8]) -> Self {
        Rd { b, p: 0 }
    }
    fn done(&self) -> bool {
        self.p >= self.b.len()
    }
    fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        let mut s = 0;
        loop {
            let c = *self.b.get(self.p)?;
            self.p += 1;
            v |= ((c & 0x7f) as u64) << s;
            if c < 0x80 {
                return Some(v);
            }
            s += 7;
            if s > 63 {
                return None;
            }
        }
    }
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = self.varint()? as usize;
        let e = self.p.checked_add(n)?;
        if e > self.b.len() {
            return None;
        }
        let s = &self.b[self.p..e];
        self.p = e;
        Some(s)
    }
    fn skip(&mut self, wt: u64) -> Option<()> {
        match wt {
            0 => {
                self.varint()?;
            }
            1 => self.p += 8,
            2 => {
                self.bytes()?;
            }
            5 => self.p += 4,
            _ => return None,
        }
        if self.p > self.b.len() {
            return None;
        }
        Some(())
    }
    fn packed(&mut self) -> Option<Vec<u32>> {
        let s = self.bytes()?;
        let mut r = Rd::new(s);
        let mut o = Vec::with_capacity(s.len());
        while !r.done() {
            o.push(r.varint()? as u32);
        }
        Some(o)
    }
}

fn zz(v: u32) -> i32 {
    ((v >> 1) as i32) ^ -((v & 1) as i32)
}

fn value(b: &[u8]) -> Option<Val> {
    let mut r = Rd::new(b);
    let mut out = Val::B(false);
    while !r.done() {
        let k = r.varint()?;
        match (k >> 3, k & 7) {
            (1, 2) => out = Val::S(String::from_utf8_lossy(r.bytes()?).into_owned()),
            (2, 5) => {
                let s = r.b.get(r.p..r.p + 4)?;
                out = Val::N(f32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f64);
                r.p += 4;
            }
            (3, 1) => {
                let s = r.b.get(r.p..r.p + 8)?;
                let mut a = [0u8; 8];
                a.copy_from_slice(s);
                out = Val::N(f64::from_le_bytes(a));
                r.p += 8;
            }
            (4, 0) => out = Val::N(r.varint()? as i64 as f64),
            (5, 0) => out = Val::N(r.varint()? as f64),
            (6, 0) => {
                let v = r.varint()?;
                out = Val::N((((v >> 1) as i64) ^ -((v & 1) as i64)) as f64)
            }
            (7, 0) => out = Val::B(r.varint()? != 0),
            (_, wt) => r.skip(wt)?,
        }
    }
    Some(out)
}

fn geometry(cmds: &[u32]) -> Vec<Vec<[i32; 2]>> {
    let mut out: Vec<Vec<[i32; 2]>> = Vec::new();
    let (mut x, mut y) = (0i32, 0i32);
    let mut i = 0;
    while i < cmds.len() {
        let c = cmds[i];
        i += 1;
        let (id, n) = (c & 7, (c >> 3) as usize);
        match id {
            1 | 2 => {
                for _ in 0..n {
                    let (dx, dy) = match (cmds.get(i), cmds.get(i + 1)) {
                        (Some(a), Some(b)) => (zz(*a), zz(*b)),
                        _ => return out,
                    };
                    i += 2;
                    x = x.wrapping_add(dx);
                    y = y.wrapping_add(dy);
                    if id == 1 {
                        out.push(vec![[x, y]]);
                    } else if let Some(l) = out.last_mut() {
                        l.push([x, y]);
                    }
                }
            }
            7 => {
                if let Some(l) = out.last_mut() {
                    if let Some(f) = l.first().copied() {
                        l.push(f);
                    }
                }
            }
            _ => break,
        }
    }
    out
}

fn feature(b: &[u8]) -> Option<Feature> {
    let mut r = Rd::new(b);
    let (mut kind, mut tags, mut geom) = (Kind::Point, Vec::new(), Vec::new());
    while !r.done() {
        let k = r.varint()?;
        match (k >> 3, k & 7) {
            (2, 2) => {
                let t = r.packed()?;
                tags = t.chunks_exact(2).map(|c| (c[0], c[1])).collect();
            }
            (3, 0) => {
                kind = match r.varint()? {
                    2 => Kind::Line,
                    3 => Kind::Poly,
                    _ => Kind::Point,
                }
            }
            (4, 2) => geom = geometry(&r.packed()?),
            (_, wt) => r.skip(wt)?,
        }
    }
    Some(Feature { kind, tags, geom })
}

fn layer(b: &[u8], want: &dyn Fn(&str) -> bool) -> Option<Option<Layer>> {
    let mut r = Rd::new(b);
    let mut l = Layer { name: String::new(), extent: 4096, keys: vec![], vals: vec![], features: vec![] };
    let mut feats: Vec<&[u8]> = vec![];
    while !r.done() {
        let k = r.varint()?;
        match (k >> 3, k & 7) {
            (1, 2) => l.name = String::from_utf8_lossy(r.bytes()?).into_owned(),
            (2, 2) => feats.push(r.bytes()?),
            (3, 2) => l.keys.push(String::from_utf8_lossy(r.bytes()?).into_owned()),
            (4, 2) => l.vals.push(value(r.bytes()?)?),
            (5, 0) => l.extent = r.varint()? as u32,
            (_, wt) => r.skip(wt)?,
        }
    }
    if !want(&l.name) {
        return Some(None);
    }
    l.features = feats.into_iter().filter_map(feature).collect();
    Some(Some(l))
}

/// Décode une tuile ; `want` choisit les couches utiles (les autres ne sont pas décodées).
pub fn decode(b: &[u8], want: &dyn Fn(&str) -> bool) -> Vec<Layer> {
    let mut r = Rd::new(b);
    let mut out = vec![];
    while !r.done() {
        let Some(k) = r.varint() else { break };
        if k >> 3 == 3 && k & 7 == 2 {
            let Some(s) = r.bytes() else { break };
            if let Some(Some(l)) = layer(s, want) {
                out.push(l);
            }
        } else if r.skip(k & 7).is_none() {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tuile_rouen() {
        let Ok(b) = std::fs::read("/tmp/tiles/t14.pbf") else { return };
        let ls = decode(&b, &|_| true);
        let names: Vec<_> = ls.iter().map(|l| (l.name.as_str(), l.features.len())).collect();
        println!("{names:?}");
        assert!(ls.iter().any(|l| l.name == "building" && l.features.len() > 10));
        let t = ls.iter().find(|l| l.name == "transportation").unwrap();
        let f = &t.features[0];
        assert!(!t.str(f, "class").is_empty());
        assert!(f.geom.iter().all(|g| g.iter().all(|p| p[0] > -2000 && p[0] < 7000)));
    }
}

