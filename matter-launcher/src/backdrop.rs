//! Draws `backdrop.glsl` behind the window's contents.
use eframe::egui_glow::{self, glow};
use glow::HasContext as _;

/// Twelve characters from empty to full, as rows of five dots.
const RAMP: [[&str; 7]; 12] = [
    [".....", ".....", ".....", ".....", ".....", ".....", "....."],
    [".....", ".....", ".....", ".....", ".....", ".....", "..#.."],
    [".....", ".....", "..#..", ".....", ".....", "..#..", "....."],
    [".....", ".....", ".....", ".###.", ".....", ".....", "....."],
    [".....", ".....", ".###.", ".....", ".###.", ".....", "....."],
    [".....", "..#..", "..#..", "#####", "..#..", "..#..", "....."],
    [".....", "#.#.#", ".###.", "#####", ".###.", "#.#.#", "....."],
    [".###.", "#...#", "#....", "#....", "#....", "#...#", ".###."],
    [".###.", "#..##", "#.#.#", "#.#.#", "#.#.#", "##..#", ".###."],
    [".#.#.", "#####", ".#.#.", ".#.#.", ".#.#.", "#####", ".#.#."],
    ["##..#", "##.##", "..##.", ".###.", ".##..", "##.##", "#..##"],
    [".###.", "#...#", "#.###", "#.###", "#.##.", "#....", ".####"],
];

fn packed() -> [u32; 24] {
    let mut out = [0; 24];
    for (n, glyph) in RAMP.iter().enumerate() {
        for (bit, _) in glyph.iter().flat_map(|row| row.bytes()).enumerate().filter(|(_, b)| *b == b'#') {
            out[n * 2 + bit / 32] |= 1 << (bit % 32);
        }
    }
    out
}

#[derive(Clone, Copy)]
pub struct Look {
    pub from: i32,
    pub to: i32,
    pub mix: f32,
    pub time: f32,
}

/// A pane of glass, in points.
#[derive(Clone, Copy)]
pub struct Pane {
    pub rect: eframe::egui::Rect,
    pub round: f32,
    pub tint: [f32; 3],
    pub much: f32,
    /// 0 to 1 as the pointer comes over it.
    pub lift: f32,
}
const PANES: usize = 64;

/// The pictures the passes draw into, remade when the window's size changes.
struct Targets {
    size: [i32; 2],
    /// The scene before it is written out, two by three to a character.
    small: (glow::Framebuffer, glow::Texture),
    small_size: [i32; 2],
    /// The scene, then the scene under the first layer of glass.
    full: [(glow::Framebuffer, glow::Texture); 2],
    /// Half the size, for the blur.
    half: [(glow::Framebuffer, glow::Texture); 2],
    /// How the glass slopes; not a colour, so it needs signs.
    slope: [(glow::Framebuffer, glow::Texture); 2],
}
pub struct Backdrop {
    scene: glow::Program,
    letters: glow::Program,
    halve: glow::Program,
    blur: glow::Program,
    field: glow::Program,
    glass: glow::Program,
    points: glow::VertexArray,
    targets: std::sync::Mutex<Option<Targets>>,
}

unsafe fn program(gl: &glow::Context, define: &str, text: &str) -> Result<glow::Program, String> {
    let corner = "void main() { gl_Position = vec4(float(gl_VertexID & 1) * 4.0 - 1.0, float(gl_VertexID >> 1) * 4.0 - 1.0, 0.0, 1.0); }";
    unsafe {
        let program = gl.create_program()?;
        for (kind, text) in [(glow::VERTEX_SHADER, corner), (glow::FRAGMENT_SHADER, text)] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("#version 330 core\n{define}\n{text}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) { return Err(format!("{define} {}", gl.get_shader_info_log(shader))) }
            gl.attach_shader(program, shader);
            gl.delete_shader(shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) { return Err(gl.get_program_info_log(program)) }
        Ok(program)
    }
}
unsafe fn target(gl: &glow::Context, w: i32, h: i32, signed: bool) -> Result<(glow::Framebuffer, glow::Texture), String> {
    let (inner, kind) = if signed { (glow::RGBA16F, glow::HALF_FLOAT) } else { (glow::RGBA8, glow::UNSIGNED_BYTE) };
    unsafe {
        let texture = gl.create_texture()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_image_2d(glow::TEXTURE_2D, 0, inner as i32, w, h, 0, glow::RGBA, kind, glow::PixelUnpackData::Slice(None));
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR), (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] { gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32) }
        let frame = gl.create_framebuffer()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
        Ok((frame, texture))
    }
}

impl Backdrop {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        let (glass, scenes) = (include_str!("glass.glsl"), include_str!("backdrop.glsl"));
        // SAFETY: called with the window's context current, as eframe creates the app.
        unsafe {
            Ok(Self {
                scene: program(gl, "#define SCENE", scenes)?,
                letters: program(gl, "#define LETTERS", scenes)?,
                halve: program(gl, "#define HALVE", glass)?,
                blur: program(gl, "#define BLUR", glass)?,
                field: program(gl, "#define FIELD", glass)?,
                glass: program(gl, "#define GLASS", glass)?,
                points: gl.create_vertex_array()?,
                targets: std::sync::Mutex::new(None),
            })
        }
    }

    /// One pass over the whole of `into`, reading `from` as its pictures.
    unsafe fn pass(&self, gl: &glow::Context, program: glow::Program, into: Option<glow::Framebuffer>, size: [i32; 2], from: &[(&str, glow::Texture)], set: impl FnOnce(&dyn Fn(&str) -> Option<glow::UniformLocation>)) {
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, into);
            gl.viewport(0, 0, size[0], size[1]);
            gl.use_program(Some(program));
            for (n, (name, texture)) in from.iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + n as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(*texture));
                gl.uniform_1_i32(gl.get_uniform_location(program, name).as_ref(), n as i32);
            }
            set(&|name| gl.get_uniform_location(program, name));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }
    /// Blurs `pair[0]` in place, across and then down; `radius` is in its own pixels.
    unsafe fn soften(&self, gl: &glow::Context, pair: &[(glow::Framebuffer, glow::Texture); 2], size: [i32; 2], radius: f32) {
        let step = radius / 6.0;
        unsafe {
            for (to, from, x, y) in [(1, 0, step / size[0] as f32, 0.0), (0, 1, 0.0, step / size[1] as f32)] {
                self.pass(gl, self.blur, Some(pair[to].0), size, &[("sharp", pair[from].1)], |at| gl.uniform_2_f32(at("blur_step").as_ref(), x, y));
            }
        }
    }

    pub fn draw(&self, gl: &glow::Context, info: &eframe::egui::PaintCallbackInfo, look: Look, panes: &[Pane]) {
        let size = info.screen_size_px.map(|v| v.max(2) as i32);
        let [w, h] = size.map(|v| v as f32);
        let half = [size[0] / 2, size[1] / 2];
        let scale = info.pixels_per_point;
        // A dot of a character is a whole number of pixels, or it would blur.
        let letter = [6.0, 10.0].map(|v| v * scale.round().max(1.0));
        let Ok(mut kept) = self.targets.lock() else { return };
        // SAFETY: called from egui's painter with the same context; what egui doesn't set anew
        // after a callback (the frame it draws into, the texture unit) is put back below.
        unsafe {
            let screen = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(Some(self.points));
            gl.active_texture(glow::TEXTURE0);
            if kept.as_ref().is_none_or(|t| t.size != size) {
                if let Some(old) = kept.take() {
                    for (frame, texture) in [old.small].into_iter().chain(old.full).chain(old.half).chain(old.slope) {
                        gl.delete_framebuffer(frame);
                        gl.delete_texture(texture);
                    }
                }
                let two = |w, h, signed| -> Result<_, String> { Ok([target(gl, w, h, signed)?, target(gl, w, h, signed)?]) };
                let made = (|| -> Result<_, String> {
                    let small_size = [(w / letter[0] * 2.0).ceil() as i32, (h / letter[1] * 3.0).ceil() as i32];
                    Ok(Targets { size, small: target(gl, small_size[0], small_size[1], false)?, small_size, full: two(size[0], size[1], false)?, half: two(half[0], half[1], false)?, slope: two(size[0], size[1], true)? })
                })();
                *kept = made.ok();
            }
            if let Some(t) = kept.as_ref() {
                let small = t.small_size.map(|v| v as f32);
                self.pass(gl, self.scene, Some(t.small.0), t.small_size, &[], |at| {
                    gl.uniform_2_f32(at("size").as_ref(), w, h);
                    gl.uniform_2_f32(at("small").as_ref(), small[0], small[1]);
                    gl.uniform_2_f32(at("box").as_ref(), letter[0], letter[1]);
                    gl.uniform_1_i32(at("one").as_ref(), 1);
                    gl.uniform_1_f32(at("time").as_ref(), look.time);
                    gl.uniform_1_f32(at("mix_to").as_ref(), look.mix);
                    gl.uniform_1_i32(at("scene_from").as_ref(), look.from);
                    gl.uniform_1_i32(at("scene_to").as_ref(), look.to);
                });
                self.pass(gl, self.letters, Some(t.full[0].0), size, &[("sharp", t.small.1)], |at| {
                    gl.uniform_2_f32(at("size").as_ref(), w, h);
                    gl.uniform_2_f32(at("box").as_ref(), letter[0], letter[1]);
                    gl.uniform_1_u32_slice(at("glyphs").as_ref(), &packed());
                });
                // A button on a panel is glass over glass: it sees the panel already drawn.
                let inner = |n: usize| panes.iter().take(n).any(|p| p.rect.expand(0.5).contains_rect(panes[n].rect));
                let (upper, lower): (Vec<usize>, Vec<usize>) = (0..panes.len()).partition(|n| inner(*n));
                for (layer, which) in [lower, upper].into_iter().enumerate() {
                    let panes: Vec<&Pane> = which.iter().take(PANES).map(|n| &panes[*n]).collect();
                    let place: Vec<f32> = panes.iter().flat_map(|p| [p.rect.min.x, p.rect.min.y, p.rect.width(), p.rect.height()]).map(|v| v * scale).collect();
                    // Only what stands on the scene itself throws a shadow.
                    let looks: Vec<f32> = panes.iter().flat_map(|p| [p.round * scale, p.much, if layer == 0 { 1.0 } else { 0.0 }]).collect();
                    let tints: Vec<f32> = panes.iter().flat_map(|p| p.tint.map(|v| (v + p.lift * 0.06).min(1.0))).collect();
                    let set = |at: &dyn Fn(&str) -> Option<glow::UniformLocation>| {
                        gl.uniform_2_f32(at("size").as_ref(), w, h);
                        gl.uniform_1_f32(at("dpr").as_ref(), scale);
                        gl.uniform_1_i32(at("pane_count").as_ref(), panes.len() as i32);
                        if !panes.is_empty() {
                            gl.uniform_4_f32_slice(at("pane_at").as_ref(), &place);
                            gl.uniform_3_f32_slice(at("pane_look").as_ref(), &looks);
                            gl.uniform_3_f32_slice(at("pane_tint").as_ref(), &tints);
                        }
                    };
                    let seen = t.full[layer].1;
                    self.pass(gl, self.halve, Some(t.half[0].0), half, &[("sharp", seen)], |at| gl.uniform_2_f32(at("size").as_ref(), w, h));
                    self.soften(gl, &t.half, half, if layer == 0 { 7.0 } else { 3.0 } * scale);
                    self.pass(gl, self.field, Some(t.slope[0].0), size, &[], &set);
                    self.soften(gl, &t.slope, size, 6.0 * scale);
                    let into = if layer == 0 { Some(t.full[1].0) } else { screen };
                    self.pass(gl, self.glass, into, size, &[("sharp", seen), ("blurred", t.half[0].1), ("field", t.slope[0].1)], &set);
                }
            }
            for n in (0..3).rev() {
                gl.active_texture(glow::TEXTURE0 + n);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, screen);
            gl.bind_vertex_array(None);
            gl.enable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
        }
    }
}
pub fn shape(rect: eframe::egui::Rect, backdrop: std::sync::Arc<Backdrop>, look: Look, panes: Vec<Pane>) -> eframe::egui::PaintCallback {
    let draw = move |info: eframe::egui::PaintCallbackInfo, painter: &egui_glow::Painter| backdrop.draw(painter.gl(), &info, look, &panes);
    eframe::egui::PaintCallback { rect, callback: std::sync::Arc::new(egui_glow::CallbackFn::new(draw)) }
}
