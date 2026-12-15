//! Shaders over what is already on screen: an [`Effect`] copies an area of the finished picture
//! into a texture and draws it back through a fragment shader. Working on the screen instead of
//! the page keeps translations, zoom and the guided view covered without special cases.

use eframe::glow::{self, HasContext as _};
use eframe::{egui, egui_glow};
use std::sync::{Arc, Mutex, MutexGuard};

const VERTEX: &str = "
void main() {
    // One triangle that covers the whole viewport.
    vec2 corner = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
";

struct Program {
    program: glow::Program,
    vertices: glow::VertexArray,
    picture: glow::Texture,
}

#[derive(Default)]
enum State {
    #[default]
    NotBuilt,
    Ready(Program),
    Failed(String),
}

struct Inner {
    fragment: &'static str,
    smaller_copies: bool,
    state: Mutex<State>,
}

/// A fragment shader that reads the screen from `u_picture`. Built when it is first needed.
#[derive(Clone)]
pub struct Effect(Arc<Inner>);

impl Effect {
    pub fn new(fragment: &'static str) -> Self {
        Self(Arc::new(Inner {
            fragment,
            smaller_copies: false,
            state: Mutex::default(),
        }))
    }

    /// `u_picture` gets mipmaps too, for wide blurs.
    pub fn with_smaller_copies(fragment: &'static str) -> Self {
        Self(Arc::new(Inner {
            fragment,
            smaller_copies: true,
            state: Mutex::default(),
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Why the effect does not work on this computer, once that is known.
    pub fn error(&self) -> Option<String> {
        match &*self.state() {
            State::Failed(message) => Some(message.clone()),
            _ => None,
        }
    }

    /// Runs the shader over everything `painter` has drawn in `area` so far. `prepare` sets
    /// the shader's own uniforms.
    pub fn add(
        &self,
        painter: &egui::Painter,
        area: egui::Rect,
        prepare: impl Fn(&Pass) + Send + Sync + 'static,
    ) {
        let area = area.intersect(painter.clip_rect());
        if !area.is_positive() {
            return;
        }
        let effect = self.clone();
        painter.add(egui::PaintCallback {
            rect: area,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                effect.paint(&info, painter, &prepare);
            })),
        });
    }

    fn paint(
        &self,
        info: &egui::PaintCallbackInfo,
        painter: &egui_glow::Painter,
        prepare: &dyn Fn(&Pass),
    ) {
        let gl = painter.gl();
        let mut state = self.state();
        if matches!(*state, State::NotBuilt) {
            *state = match unsafe { Program::build(gl, self.0.fragment, self.0.smaller_copies) } {
                Ok(program) => State::Ready(program),
                Err(message) => State::Failed(message),
            };
        }
        let area = info.viewport_in_pixels();
        if let State::Ready(program) = &*state
            && area.width_px > 0
            && area.height_px > 0
        {
            unsafe { program.paint(info, painter, &area, self.0.smaller_copies, prepare) };
        }
    }

    pub fn destroy(&self, gl: &glow::Context) {
        if let State::Ready(program) = std::mem::take(&mut *self.state()) {
            unsafe {
                gl.delete_program(program.program);
                gl.delete_vertex_array(program.vertices);
                gl.delete_texture(program.picture);
            }
        }
    }
}

/// One run of an effect's shader, for setting its uniforms.
pub struct Pass<'a> {
    gl: &'a glow::Context,
    painter: &'a egui_glow::Painter,
    program: glow::Program,
    pixels_per_point: f32,
    screen_height: f32,
}

impl Pass<'_> {
    fn at(&self, name: &str) -> Option<glow::UniformLocation> {
        unsafe { self.gl.get_uniform_location(self.program, name) }
    }

    pub fn number(&self, name: &str, value: f32) {
        unsafe { self.gl.uniform_1_f32(self.at(name).as_ref(), value) };
    }

    pub fn integer(&self, name: &str, value: i32) {
        unsafe { self.gl.uniform_1_i32(self.at(name).as_ref(), value) };
    }

    pub fn numbers(&self, name: &str, values: &[f32]) {
        unsafe { self.gl.uniform_1_f32_slice(self.at(name).as_ref(), values) };
    }

    pub fn vec2(&self, name: &str, value: [f32; 2]) {
        unsafe { self.gl.uniform_2_f32_slice(self.at(name).as_ref(), &value) };
    }

    pub fn vec4s(&self, name: &str, values: &[[f32; 4]]) {
        unsafe {
            self.gl
                .uniform_4_f32_slice(self.at(name).as_ref(), values.as_flattened());
        }
    }

    /// `rows` of a 3x3 matrix.
    pub fn matrix(&self, name: &str, rows: &[[f32; 3]; 3]) {
        // OpenGL wants columns.
        let columns: [f32; 9] = std::array::from_fn(|i| rows[i % 3][i / 3]);
        unsafe {
            self.gl
                .uniform_matrix_3_f32_slice(self.at(name).as_ref(), false, &columns);
        }
    }

    /// A rectangle on screen as left, bottom, width and height in pixels, the way
    /// `gl_FragCoord` counts them.
    pub fn rect(&self, name: &str, rect: egui::Rect) {
        let scale = self.pixels_per_point;
        self.vec4s(
            name,
            &[[
                rect.left() * scale,
                self.screen_height - rect.bottom() * scale,
                rect.width() * scale,
                rect.height() * scale,
            ]],
        );
    }

    /// A length on screen in pixels.
    pub fn pixels(&self, points: f32) -> f32 {
        points * self.pixels_per_point
    }

    /// Gives the shader a second texture besides the picture.
    pub fn texture(&self, name: &str, texture: egui::TextureId) {
        self.texture_in(name, texture, 1);
    }

    /// Gives the shader one more texture, in texture unit `unit` (1 or more; 0 holds the
    /// picture).
    pub fn texture_in(&self, name: &str, texture: egui::TextureId, unit: u32) {
        unsafe {
            self.gl.active_texture(glow::TEXTURE0 + unit);
            self.gl
                .bind_texture(glow::TEXTURE_2D, self.painter.texture(texture));
            self.gl.active_texture(glow::TEXTURE0);
        }
        self.integer(name, unit as i32);
    }

    /// A circle on screen as its middle and radius in pixels, the way `gl_FragCoord` counts
    /// them; a radius of 0 when there is none.
    pub fn circle(&self, name: &str, middle: Option<egui::Pos2>, radius: f32) {
        let scale = self.pixels_per_point;
        let value = middle.map_or([0.0; 3], |middle| {
            [
                middle.x * scale,
                self.screen_height - middle.y * scale,
                radius * scale,
            ]
        });
        unsafe { self.gl.uniform_3_f32_slice(self.at(name).as_ref(), &value) };
    }
}

impl Program {
    unsafe fn build(
        gl: &glow::Context,
        fragment: &str,
        smaller_copies: bool,
    ) -> Result<Self, String> {
        let version = egui_glow::ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return Err("the graphics driver is too old (OpenGL 3.1 is needed)".into());
        }
        let header = format!(
            "{}precision highp float;\nprecision highp int;\n",
            version.version_declaration()
        );
        unsafe {
            let program = gl.create_program()?;
            for (kind, source) in [
                (glow::VERTEX_SHADER, VERTEX),
                (glow::FRAGMENT_SHADER, fragment),
            ] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, &format!("{header}{source}"));
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    return Err(gl.get_shader_info_log(shader));
                }
                gl.attach_shader(program, shader);
                // Goes away together with the program.
                gl.delete_shader(shader);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            let picture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(picture));
            let smallest = if smaller_copies {
                glow::LINEAR_MIPMAP_LINEAR
            } else {
                glow::LINEAR
            };
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, smallest),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            Ok(Self {
                program,
                vertices: gl.create_vertex_array()?,
                picture,
            })
        }
    }

    /// egui sets its own OpenGL state again after a callback, so little is restored here.
    unsafe fn paint(
        &self,
        info: &egui::PaintCallbackInfo,
        painter: &egui_glow::Painter,
        area: &egui::epaint::ViewportInPixels,
        smaller_copies: bool,
        prepare: &dyn Fn(&Pass),
    ) {
        let gl = painter.gl();
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.picture));
            gl.copy_tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGB,
                area.left_px,
                area.from_bottom_px,
                area.width_px,
                area.height_px,
                0,
            );
            if smaller_copies {
                gl.generate_mipmap(glow::TEXTURE_2D);
            }
            gl.use_program(Some(self.program));
            let pass = Pass {
                gl,
                painter,
                program: self.program,
                pixels_per_point: info.pixels_per_point,
                screen_height: info.screen_size_px[1] as f32,
            };
            pass.integer("u_picture", 0);
            pass.vec2(
                "u_origin",
                [area.left_px as f32, area.from_bottom_px as f32],
            );
            prepare(&pass);
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(Some(self.vertices));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.enable(glow::BLEND);
        }
    }
}
