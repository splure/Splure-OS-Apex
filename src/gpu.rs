use std::sync::{Arc, Mutex};

use eframe::egui::{self, Rect};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};

#[derive(Clone)]
pub struct Uniforms {
    pub time: f32,
    pub mouse: [f32; 2],
    pub scroll: f32,
    pub xmas: f32,
    pub saturation: f32,
    pub alpha: f32,
    pub cards: Vec<([f32; 4], f32)>,
}

pub struct GpuBg {
    program: glow::Program,
    vbo: glow::Buffer,
    vao: Option<glow::VertexArray>,
    loc: Vec<Option<glow::UniformLocation>>,
}

const MAX_CARDS: usize = 48;

const UNIFORMS: [&str; 11] = [
    "uRes", "uPpp", "uTime", "uMouse", "uS", "uXmas", "uSat", "uAlpha", "uCards", "uCardA",
    "uCardN",
];

const FRAGMENT: &str = r#"
uniform vec2 uRes;
uniform float uPpp;
uniform float uTime;
uniform vec2 uMouse;
uniform float uS;
uniform float uXmas;
uniform float uSat;
uniform float uAlpha;
uniform vec4 uCards[48];
uniform float uCardA[48];
uniform int uCardN;

float cardMask(vec2 pt) {
    float m = 0.0;
    for (int i = 0; i < 48; i++) {
        if (i >= uCardN) break;
        vec4 r = uCards[i];
        vec2 c = (r.xy + r.zw) * 0.5;
        vec2 h = (r.zw - r.xy) * 0.5;
        vec2 q = abs(pt - c) - h + 8.0;
        float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - 8.0;
        m = max(m, (1.0 - smoothstep(-0.5, 0.5, d)) * uCardA[i]);
    }
    return m;
}

float hash(vec2 p) { return fract(sin(mod(dot(p, vec2(127.1, 311.7)), 6.2831853)) * 43758.5453); }

float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x),
               mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}

float fbm(vec2 p) {
    float v = 0.0, a = 0.5;
    for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.02 + 7.3; a *= 0.5; }
    return v;
}

vec3 desat(vec3 c, float s) { return mix(vec3(dot(c, vec3(0.299, 0.587, 0.114))), c, s); }

void over(inout vec4 acc, vec3 c, float a) {
    acc.rgb = c * a + acc.rgb * (1.0 - a);
    acc.a = a + acc.a * (1.0 - a);
}

void main() {
    vec2 uv = v_uv;
    float asp = uRes.x / uRes.y;
    vec2 p = (uv - 0.5) * vec2(asp, 1.0);
    float sc = uS;
    float t = uTime * 0.06 + sc * 0.35;
    p.y += sc * 0.30;
    p.x += sin(sc * 0.9) * 0.18;
    p += (uMouse - 0.5) * 0.06;
    p *= 0.8;

    vec2 q = vec2(fbm(p * 0.7 + vec2(0.0, t)), fbm(p * 0.7 + vec2(5.2, -t)));
    vec2 r = vec2(fbm(p * 0.9 + (2.0 + 1.6 * smoothstep(0.0, 3.0, sc)) * q + vec2(1.7, 9.2) + t * 0.8),
                  fbm(p * 0.9 + (2.0 + 1.6 * smoothstep(0.0, 3.0, sc)) * q + vec2(8.3, 2.8) - t * 0.6));
    float f = fbm(p * 0.8 + (1.8 + 1.4 * smoothstep(0.0, 3.0, sc)) * r);

    float band = min(abs(f - 0.52), min(abs(f - 0.40), abs(f - 0.64)));
    float ribbon = 1.0 - smoothstep(0.0, 0.10, band);
    float ribbon2 = 1.0 - smoothstep(0.0, 0.22, abs(fbm(p * 0.6 + 1.5 * r + 11.0) - 0.48));
    ribbon = pow(ribbon, 1.6);
    ribbon2 = pow(ribbon2, 2.2);

    float vign = smoothstep(1.6, 0.1, length(p * vec2(0.8, 1.1) - vec2(0.0, 0.12 - 0.30 * smoothstep(0.0, 1.2, sc))));
    vign *= 1.0 - 0.38 * smoothstep(0.3, 2.0, sc);

    // splure.cc palette: accent blue #3BA2E3 over near-black (shown in grayscale via uSat)
    vec3 baseB = vec3(0.014, 0.015, 0.018);
    vec3 blueB = vec3(0.52, 0.55, 0.60);
    vec3 deepB = vec3(0.19, 0.20, 0.23);
    vec3 iceB = vec3(0.84, 0.86, 0.90);

    float gx = uv.x * 0.9 + (r.y - 0.5) * 0.9 + sin(t * 2.0 + uv.y * 2.5) * 0.12 + sc * 0.12;
    float g = smoothstep(0.25, 0.80, gx);
    vec3 blueX = mix(vec3(0.07, 0.38, 0.22), vec3(0.10, 0.46, 0.28), g);
    vec3 deepX = mix(vec3(0.03, 0.22, 0.13), vec3(0.04, 0.28, 0.17), g);
    vec3 iceX = blueX * 1.15;
    vec3 baseX = vec3(0.016, 0.030, 0.022);

    vec3 base = mix(baseB, baseX, uXmas);
    vec3 blue = mix(blueB, blueX, uXmas);
    vec3 deep = mix(deepB, deepX, uXmas);
    vec3 ice = mix(iceB, iceX, uXmas);

    vec3 col = base;
    col += deep * ribbon2 * 0.45 * vign;
    col += mix(blue, ice, clamp(r.x + 0.3 * uXmas, 0.0, 1.0)) * ribbon * 0.45 * vign;
    col += ice * pow(ribbon, 3.0) * 0.20 * uXmas * vign;
    col += blue * 0.02 * smoothstep(0.3, 0.9, f) * vign;
    col += (hash(gl_FragCoord.xy + uTime) - 0.5) * 0.012;
    col = desat(col, uSat);

    vec2 top = vec2(uv.x, 1.0 - uv.y);
    vec4 acc = vec4(0.0);
    over(acc, col, uAlpha);

    float dRed = length((top - vec2(0.5, 0.0)) / vec2(0.8, 0.7));
    over(acc, vec3(0.10, 0.46, 0.28), (1.0 - clamp(dRed, 0.0, 1.0)) * 0.12 * uXmas);
    float dGreen = length((top - vec2(0.0, 1.0)) / vec2(0.7, 0.7));
    over(acc, vec3(0.310, 0.682, 0.486), (1.0 - clamp(dGreen, 0.0, 1.0)) * 0.149 * uXmas);

    // splure.cc overlay, bottom to top: dark vignette, blue glow, dot grid
    float dv = length((top - vec2(0.5, 0.42)) / vec2(0.707, 0.820));
    over(acc, vec3(0.0), clamp((dv - 0.5) / 0.5, 0.0, 1.0) * 0.7 * (1.0 - uXmas));
    float dx = length(vec2((top.x - 0.5) / 0.707, top.y / 1.414));
    over(acc, vec3(0.031, 0.039, 0.035), clamp(dx / 0.9, 0.0, 1.0) * 0.55 * uXmas);
    float dg = length((top - vec2(0.5, 0.30)) / vec2(0.65, 0.50));
    over(acc, vec3(0.66, 0.69, 0.74), (1.0 - clamp(dg / 0.7, 0.0, 1.0)) * 0.09 * (1.0 - uXmas));

    vec2 pt = top * uRes / uPpp;

    FRAG_OUT = acc;
}
"#;

impl GpuBg {
    pub fn new(gl: &glow::Context) -> Option<Self> {
        let version = egui_glow::ShaderVersion::get(gl);
        let new_io = version.is_new_shader_interface();
        let header = version.version_declaration();
        let precision = "#ifdef GL_ES\nprecision highp float;\n#endif\n";
        let vs = if new_io {
            format!("{header}\n{precision}in vec2 p;\nout vec2 v_uv;\nvoid main() {{ v_uv = p * 0.5 + 0.5; gl_Position = vec4(p, 0.0, 1.0); }}\n")
        } else {
            format!("{header}\n{precision}attribute vec2 p;\nvarying vec2 v_uv;\nvoid main() {{ v_uv = p * 0.5 + 0.5; gl_Position = vec4(p, 0.0, 1.0); }}\n")
        };
        let fs = if new_io {
            format!(
                "{header}\n{precision}in vec2 v_uv;\nout vec4 fragColor;\n{}",
                FRAGMENT.replace("FRAG_OUT", "fragColor")
            )
        } else {
            format!(
                "{header}\n{precision}varying vec2 v_uv;\n{}",
                FRAGMENT.replace("FRAG_OUT", "gl_FragColor")
            )
        };

        unsafe {
            let program = gl.create_program().ok()?;
            let mut shaders = vec![];
            for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
                let s = gl.create_shader(kind).ok()?;
                gl.shader_source(s, &src);
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    eprintln!("aurora shader: {}", gl.get_shader_info_log(s));
                    gl.delete_shader(s);
                    gl.delete_program(program);
                    return None;
                }
                gl.attach_shader(program, s);
                shaders.push(s);
            }
            gl.bind_attrib_location(program, 0, "p");
            gl.link_program(program);
            for s in shaders {
                gl.detach_shader(program, s);
                gl.delete_shader(s);
            }
            if !gl.get_program_link_status(program) {
                eprintln!("aurora shader: {}", gl.get_program_info_log(program));
                gl.delete_program(program);
                return None;
            }

            let vbo = gl.create_buffer().ok()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let quad: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
            let bytes: Vec<u8> = quad.iter().flat_map(|v| v.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);

            let vao = gl.create_vertex_array().ok();
            if let Some(vao) = vao {
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
                gl.enable_vertex_attrib_array(0);
                gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
                gl.bind_vertex_array(None);
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
            }

            let loc = UNIFORMS
                .iter()
                .map(|n| gl.get_uniform_location(program, n))
                .collect();
            Some(Self {
                program,
                vbo,
                vao,
                loc,
            })
        }
    }

    fn draw(&self, gl: &glow::Context, info: &egui::PaintCallbackInfo, u: &Uniforms) {
        let vp = info.viewport_in_pixels();
        unsafe {
            gl.use_program(Some(self.program));
            let l = |i: usize| self.loc[i].as_ref();
            gl.uniform_2_f32(l(0), vp.width_px as f32, vp.height_px as f32);
            gl.uniform_1_f32(l(1), info.pixels_per_point);
            gl.uniform_1_f32(l(2), u.time);
            gl.uniform_2_f32(l(3), u.mouse[0], u.mouse[1]);
            gl.uniform_1_f32(l(4), u.scroll);
            gl.uniform_1_f32(l(5), u.xmas);
            gl.uniform_1_f32(l(6), u.saturation);
            gl.uniform_1_f32(l(7), u.alpha);
            let n = u.cards.len().min(MAX_CARDS);
            let mut rects = vec![0.0f32; MAX_CARDS * 4];
            let mut alphas = vec![0.0f32; MAX_CARDS];
            for (i, (r, a)) in u.cards.iter().take(n).enumerate() {
                rects[i * 4..i * 4 + 4].copy_from_slice(r);
                alphas[i] = *a;
            }
            gl.uniform_4_f32_slice(l(8), &rects);
            gl.uniform_1_f32_slice(l(9), &alphas);
            gl.uniform_1_i32(l(10), n as i32);

            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func_separate(
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE_MINUS_DST_ALPHA,
                glow::ONE,
            );

            match self.vao {
                Some(vao) => gl.bind_vertex_array(Some(vao)),
                None => {
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
                    gl.enable_vertex_attrib_array(0);
                    gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
                }
            }
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            if self.vao.is_some() {
                gl.bind_vertex_array(None);
            } else {
                gl.disable_vertex_attrib_array(0);
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
            }
            gl.use_program(None);
        }
    }

    pub fn callback(this: &Arc<Mutex<Self>>, rect: Rect, u: Uniforms) -> egui::PaintCallback {
        let this = this.clone();
        egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(bg) = this.lock() {
                    bg.draw(painter.gl(), &info, &u);
                }
            })),
        }
    }
}

const BLUR: &str = r#"
uniform sampler2D uTex;
uniform vec2 uTexel;
uniform float uAmt;

void main() {
    float lod = uAmt * 3.5;
    float step = exp2(lod) * 0.9 * uAmt;
    vec4 c = vec4(0.0);
    float w = 0.0;
    for (int x = -2; x <= 2; x++) {
        for (int y = -2; y <= 2; y++) {
            vec2 o = vec2(float(x), float(y));
            float k = exp(-dot(o, o) / 4.5);
            c += TEX(uTex, v_uv + o * uTexel * step, lod) * k;
            w += k;
        }
    }
    c /= w;
    FRAG_OUT = vec4(c.rgb * (1.0 - 0.45 * uAmt), 1.0);
}
"#;

pub struct Blur {
    program: glow::Program,
    vbo: glow::Buffer,
    vao: Option<glow::VertexArray>,
    tex: glow::Texture,
    loc: [Option<glow::UniformLocation>; 3],
}

impl Blur {
    pub fn new(gl: &glow::Context) -> Option<Self> {
        let version = egui_glow::ShaderVersion::get(gl);
        let new_io = version.is_new_shader_interface();
        let header = version.version_declaration();
        let precision = "#ifdef GL_ES\nprecision highp float;\n#endif\n";
        let vs = if new_io {
            format!("{header}\n{precision}in vec2 p;\nout vec2 v_uv;\nvoid main() {{ v_uv = p * 0.5 + 0.5; gl_Position = vec4(p, 0.0, 1.0); }}\n")
        } else {
            format!("{header}\n{precision}attribute vec2 p;\nvarying vec2 v_uv;\nvoid main() {{ v_uv = p * 0.5 + 0.5; gl_Position = vec4(p, 0.0, 1.0); }}\n")
        };
        let fs = if new_io {
            format!(
                "{header}\n{precision}in vec2 v_uv;\nout vec4 fragColor;\n{}",
                BLUR.replace("FRAG_OUT", "fragColor")
                    .replace("TEX", "texture")
            )
        } else {
            format!(
                "{header}\n{precision}varying vec2 v_uv;\n{}",
                BLUR.replace("FRAG_OUT", "gl_FragColor")
                    .replace("TEX", "texture2D")
            )
        };

        unsafe {
            let program = gl.create_program().ok()?;
            let mut shaders = vec![];
            for (kind, src) in [(glow::VERTEX_SHADER, vs), (glow::FRAGMENT_SHADER, fs)] {
                let s = gl.create_shader(kind).ok()?;
                gl.shader_source(s, &src);
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    eprintln!("blur shader: {}", gl.get_shader_info_log(s));
                    gl.delete_shader(s);
                    gl.delete_program(program);
                    return None;
                }
                gl.attach_shader(program, s);
                shaders.push(s);
            }
            gl.bind_attrib_location(program, 0, "p");
            gl.link_program(program);
            for s in shaders {
                gl.detach_shader(program, s);
                gl.delete_shader(s);
            }
            if !gl.get_program_link_status(program) {
                eprintln!("blur shader: {}", gl.get_program_info_log(program));
                gl.delete_program(program);
                return None;
            }

            let vbo = gl.create_buffer().ok()?;
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            let quad: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
            let bytes: Vec<u8> = quad.iter().flat_map(|v| v.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);

            let vao = gl.create_vertex_array().ok();
            if let Some(vao) = vao {
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
                gl.enable_vertex_attrib_array(0);
                gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
                gl.bind_vertex_array(None);
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
            }

            let tex = gl.create_texture().ok()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            let params = [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ];
            for (k, v) in params {
                gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);

            let loc = ["uTex", "uTexel", "uAmt"].map(|n| gl.get_uniform_location(program, n));
            Some(Self {
                program,
                vbo,
                vao,
                tex,
                loc,
            })
        }
    }

    fn draw(&self, gl: &glow::Context, info: &egui::PaintCallbackInfo, amt: f32) {
        let vp = info.viewport_in_pixels();
        let (w, h) = (vp.width_px, vp.height_px);
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
            gl.copy_tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA,
                vp.left_px,
                vp.from_bottom_px,
                w,
                h,
                0,
            );
            gl.generate_mipmap(glow::TEXTURE_2D);

            gl.use_program(Some(self.program));
            gl.uniform_1_i32(self.loc[0].as_ref(), 0);
            gl.uniform_2_f32(self.loc[1].as_ref(), 1.0 / w as f32, 1.0 / h as f32);
            gl.uniform_1_f32(self.loc[2].as_ref(), amt);
            gl.disable(glow::BLEND);

            match self.vao {
                Some(vao) => gl.bind_vertex_array(Some(vao)),
                None => {
                    gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
                    gl.enable_vertex_attrib_array(0);
                    gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 0, 0);
                }
            }
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            if self.vao.is_some() {
                gl.bind_vertex_array(None);
            } else {
                gl.disable_vertex_attrib_array(0);
                gl.bind_buffer(glow::ARRAY_BUFFER, None);
            }
            gl.enable(glow::BLEND);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);
        }
    }

    pub fn callback(this: &Arc<Mutex<Self>>, rect: Rect, amt: f32) -> egui::PaintCallback {
        let this = this.clone();
        egui::PaintCallback {
            rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                if let Ok(b) = this.lock() {
                    b.draw(painter.gl(), &info, amt);
                }
            })),
        }
    }
}
