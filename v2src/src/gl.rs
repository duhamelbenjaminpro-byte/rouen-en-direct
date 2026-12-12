//! Petits outils WebGL2 : programmes, tampons, textures.

use wasm_bindgen::JsCast;
use web_sys::{WebGl2RenderingContext as G, WebGlBuffer, WebGlProgram, WebGlUniformLocation, WebGlVertexArrayObject};

pub struct Prog {
    pub p: WebGlProgram,
    u: std::collections::HashMap<&'static str, Option<WebGlUniformLocation>>,
}

impl Prog {
    pub fn new(g: &G, vs: &str, fs: &str, uniforms: &[&'static str]) -> Result<Prog, String> {
        let sh = |t, src: &str| -> Result<_, String> {
            let s = g.create_shader(t).ok_or("shader")?;
            g.shader_source(&s, src);
            g.compile_shader(&s);
            if !g.get_shader_parameter(&s, G::COMPILE_STATUS).as_bool().unwrap_or(false) {
                return Err(g.get_shader_info_log(&s).unwrap_or_default());
            }
            Ok(s)
        };
        let p = g.create_program().ok_or("program")?;
        g.attach_shader(&p, &sh(G::VERTEX_SHADER, vs)?);
        g.attach_shader(&p, &sh(G::FRAGMENT_SHADER, fs)?);
        g.link_program(&p);
        if !g.get_program_parameter(&p, G::LINK_STATUS).as_bool().unwrap_or(false) {
            return Err(g.get_program_info_log(&p).unwrap_or_default());
        }
        let u = uniforms.iter().map(|n| (*n, g.get_uniform_location(&p, n))).collect();
        Ok(Prog { p, u })
    }
    pub fn u(&self, n: &str) -> Option<&WebGlUniformLocation> {
        self.u.get(n).and_then(|x| x.as_ref())
    }
}

pub fn f32buf(g: &G, data: &[f32], usage: u32) -> Option<WebGlBuffer> {
    let b = g.create_buffer()?;
    g.bind_buffer(G::ARRAY_BUFFER, Some(&b));
    unsafe {
        let v = js_sys::Float32Array::view(data);
        g.buffer_data_with_array_buffer_view(G::ARRAY_BUFFER, &v, usage);
    }
    Some(b)
}

pub fn u8buf(g: &G, data: &[u8]) -> Option<WebGlBuffer> {
    let b = g.create_buffer()?;
    g.bind_buffer(G::ARRAY_BUFFER, Some(&b));
    unsafe {
        let v = js_sys::Uint8Array::view(data);
        g.buffer_data_with_array_buffer_view(G::ARRAY_BUFFER, &v, G::STATIC_DRAW);
    }
    Some(b)
}

pub fn idxbuf(g: &G, data: &[u32]) -> Option<WebGlBuffer> {
    let b = g.create_buffer()?;
    g.bind_buffer(G::ELEMENT_ARRAY_BUFFER, Some(&b));
    unsafe {
        let v = js_sys::Uint32Array::view(data);
        g.buffer_data_with_array_buffer_view(G::ELEMENT_ARRAY_BUFFER, &v, G::STATIC_DRAW);
    }
    Some(b)
}

/// Attribut flottant lu depuis le tampon actuellement lié.
pub fn attr(g: &G, loc: u32, size: i32, stride: i32, off: i32) {
    g.enable_vertex_attrib_array(loc);
    g.vertex_attrib_pointer_with_i32(loc, size, G::FLOAT, false, stride, off);
}

pub fn attr_u8n(g: &G, loc: u32, size: i32) {
    g.enable_vertex_attrib_array(loc);
    g.vertex_attrib_pointer_with_i32(loc, size, G::UNSIGNED_BYTE, true, 0, 0);
}

pub fn vao(g: &G) -> Option<WebGlVertexArrayObject> {
    let v = g.create_vertex_array()?;
    g.bind_vertex_array(Some(&v));
    Some(v)
}

pub fn context(c: &web_sys::HtmlCanvasElement) -> Option<G> {
    let o = js_sys::Object::new();
    for (k, v) in [("antialias", true), ("alpha", false), ("premultipliedAlpha", true), ("preserveDrawingBuffer", false), ("stencil", false)] {
        let _ = js_sys::Reflect::set(&o, &k.into(), &v.into());
    }
    let _ = js_sys::Reflect::set(&o, &"powerPreference".into(), &"high-performance".into());
    c.get_context_with_context_options("webgl2", &o).ok().flatten()?.dyn_into::<G>().ok()
}
