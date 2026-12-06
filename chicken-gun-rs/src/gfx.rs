// 3D renderer built directly on miniquad (macroquad only supplies window/input/2D/text).
use glam::{Mat4, Vec3};
use miniquad::graphics::*;
use miniquad::*;

pub const VS: &str = r#"#version 100
attribute vec3 position;
attribute vec3 normal;
attribute vec2 texcoord;
attribute vec4 color0;
uniform mat4 Model;
uniform mat4 ViewProj;
uniform mat4 View;
varying vec4 vcol;
varying vec2 vuv;
varying vec3 vnrm;
varying float vfog;
void main() {
    vec4 wp = Model * vec4(position, 1.0);
    gl_Position = ViewProj * wp;
    vuv = texcoord;
    vcol = color0;
    vnrm = normal;
    vfog = length((View * wp).xyz);
}
"#;

pub const FS: &str = r#"#version 100
precision mediump float;
uniform sampler2D Texture;
uniform vec3 LightDir;
uniform vec3 Ambient;
uniform vec3 FogColor;
uniform vec4 ColorMul;
uniform float FogEnd;
varying vec4 vcol;
varying vec2 vuv;
varying vec3 vnrm;
varying float vfog;
void main() {
    vec4 t = texture2D(Texture, vuv);
    vec3 c = t.rgb * vcol.rgb * ColorMul.rgb;
    vec3 n = normalize(vnrm);
    float lam = max(dot(n, LightDir), 0.0);
    c *= 0.45 + 0.55 * lam;
    c *= Ambient;
    float fog = clamp(vfog / FogEnd, 0.0, 1.0);
    c = mix(c, FogColor, fog);
    gl_FragColor = vec4(c, t.a * vcol.a * ColorMul.a);
}
"#;

/// uniform blob order must match meta below
#[repr(C)]
#[derive(Clone, Copy)]
pub struct U3d {
    pub model: Mat4,
    pub viewproj: Mat4,
    pub view: Mat4,
    pub lightdir: [f32; 3],
    pub ambient: [f32; 3],
    pub fogcolor: [f32; 3],
    pub colormul: [f32; 4],
    pub fogend: [f32; 1],
}

/// interleaved: pos3 nrm3 uv2 col4 = 48 bytes
#[derive(Clone, Copy)]
pub struct Vtx {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    pub uv: [f32; 2],
    pub col: [f32; 4],
}

pub const MAX_QUADS: usize = 4096;

pub struct Gfx {
    pub pipe_opaque: Pipeline,
    pub pipe_blend: Pipeline,
    pub white: TextureId,
    dyn_vb: BufferId,
    dyn_ib: BufferId,
    dyn_idx_pattern: Vec<u16>,
}

fn meta() -> ShaderMeta {
    ShaderMeta {
        uniforms: UniformBlockLayout {
            uniforms: vec![
                UniformDesc::new("Model", UniformType::Mat4),
                UniformDesc::new("ViewProj", UniformType::Mat4),
                UniformDesc::new("View", UniformType::Mat4),
                UniformDesc::new("LightDir", UniformType::Float3),
                UniformDesc::new("Ambient", UniformType::Float3),
                UniformDesc::new("FogColor", UniformType::Float3),
                UniformDesc::new("ColorMul", UniformType::Float4),
                UniformDesc::new("FogEnd", UniformType::Float1),
            ],
        },
        images: vec!["Texture".to_string()],
    }
}

fn attrs() -> [VertexAttribute; 4] {
    [
        VertexAttribute::new("position", VertexFormat::Float3),
        VertexAttribute::new("normal", VertexFormat::Float3),
        VertexAttribute::new("texcoord", VertexFormat::Float2),
        VertexAttribute::new("color0", VertexFormat::Float4),
    ]
}

fn layout() -> [BufferLayout; 1] {
    [BufferLayout {
        stride: 48,
        step_func: VertexStep::PerVertex,
        step_rate: 1,
    }]
}

impl Gfx {
    pub fn new(ctx: &mut dyn RenderingBackend) -> Gfx {
        let shader = ctx
            .new_shader(
                ShaderSource::Glsl {
                    vertex: VS,
                    fragment: FS,
                },
                meta(),
            )
            .unwrap();

        let pipe_opaque = ctx.new_pipeline(
            &layout(),
            &attrs(),
            shader,
            PipelineParams {
                depth_test: Comparison::Less,
                depth_write: true,
                cull_face: CullFace::Nothing,
                primitive_type: PrimitiveType::Triangles,
                ..Default::default()
            },
        );
        let pipe_blend = ctx.new_pipeline(
            &layout(),
            &attrs(),
            shader,
            PipelineParams {
                depth_test: Comparison::Less,
                depth_write: false,
                cull_face: CullFace::Nothing,
                color_blend: Some(BlendState::new(
                    Equation::Add,
                    BlendFactor::Value(BlendValue::SourceAlpha),
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                primitive_type: PrimitiveType::Triangles,
                ..Default::default()
            },
        );

        let white = ctx.new_texture_from_rgba8(1, 1, &[255, 255, 255, 255]);

        let dyn_vb = ctx.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Stream,
            BufferSource::empty::<Vtx>(MAX_QUADS * 4),
        );
        let dyn_ib = ctx.new_buffer(
            BufferType::IndexBuffer,
            BufferUsage::Stream,
            BufferSource::empty::<u32>(MAX_QUADS * 6),
        );

        let mut dyn_idx_pattern = Vec::with_capacity(MAX_QUADS * 6);
        for q in 0..MAX_QUADS {
            let b = (q * 4) as u16;
            dyn_idx_pattern.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        }

        Gfx {
            pipe_opaque,
            pipe_blend,
            white,
            dyn_vb,
            dyn_ib,
            dyn_idx_pattern,
        }
    }

    pub fn tex_rgba(
        ctx: &mut dyn RenderingBackend,
        w: u16,
        h: u16,
        rgba: &[u8],
        repeat: bool,
    ) -> TextureId {
        ctx.new_texture_from_data_and_format(
            rgba,
            TextureParams {
                kind: TextureKind::Texture2D,
                width: w as _,
                height: h as _,
                format: TextureFormat::RGBA8,
                wrap: if repeat {
                    TextureWrap::Repeat
                } else {
                    TextureWrap::Clamp
                },
                min_filter: FilterMode::Linear,
                mag_filter: FilterMode::Linear,
                mipmap_filter: MipmapFilterMode::None,
                allocate_mipmaps: false,
                sample_count: 1,
            },
        )
    }

    /// upload static mesh, returns (vbuf, ibuf)
    pub fn mesh_buffers(ctx: &mut dyn RenderingBackend, verts: &[Vtx], idx: &[u16]) -> (BufferId, BufferId) {
        let vb = ctx.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(verts),
        );
        let ib = ctx.new_buffer(
            BufferType::IndexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(idx),
        );
        (vb, ib)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        ctx: &mut dyn RenderingBackend,
        pipe: Pipeline,
        tex: TextureId,
        vb: BufferId,
        ib: BufferId,
        n_idx: i32,
        u: &U3d,
    ) {
        ctx.apply_pipeline(&pipe);
        ctx.apply_bindings(&Bindings {
            vertex_buffers: vec![vb],
            index_buffer: ib,
            images: vec![tex],
        });
        ctx.apply_uniforms(UniformsSource::table(u));
        ctx.draw(0, n_idx, 1);
    }

    /// draw a batch of world-space quads (verts are pre-transformed)
    pub fn draw_quads(ctx: &mut dyn RenderingBackend, gfx: &Gfx, tex: TextureId, quads: &[Vtx], u: &U3d) {
        let n = quads.len() / 4;
        if n == 0 {
            return;
        }
        ctx.buffer_update(gfx.dyn_vb, BufferSource::slice(quads));
        ctx.buffer_update(
            gfx.dyn_ib,
            BufferSource::slice(&gfx.dyn_idx_pattern[..n * 6]),
        );
        Gfx::draw(ctx, gfx.pipe_blend, tex, gfx.dyn_vb, gfx.dyn_ib, (n * 6) as i32, u);
    }
}

pub fn cgm_to_verts(c: &crate::cgm::Cgm, tint: [f32; 4]) -> (Vec<Vtx>, Vec<u16>) {
    let mut out = Vec::with_capacity(c.verts.len());
    for (v, rgba) in c.verts.iter().zip(c.rgba.iter()) {
        out.push(Vtx {
            pos: [v[0], v[1], v[2]],
            nrm: [v[3], v[4], v[5]],
            uv: [v[6], v[7]],
            col: [
                rgba[0] as f32 / 255.0 * tint[0],
                rgba[1] as f32 / 255.0 * tint[1],
                rgba[2] as f32 / 255.0 * tint[2],
                rgba[3] as f32 / 255.0 * tint[3],
            ],
        });
    }
    // u16 indices (all merged material groups stay under 65536 verts)
    let idx16: Vec<u16> = c
        .indices
        .iter()
        .map(|&i| {
            assert!((i as usize) < out.len() && (i as usize) < 65536, "index overflow");
            i as u16
        })
        .collect();
    (out, idx16)
}

pub struct Camera {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov: f32,
}

impl Camera {
    pub fn forward(&self) -> Vec3 {
        let cp = self.pitch.cos();
        Vec3::new(self.yaw.sin() * cp, self.pitch.sin(), -self.yaw.cos() * cp)
    }
    pub fn right(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin())
    }
    pub fn view(&self) -> Mat4 {
        let eye = self.pos;
        Mat4::look_at_rh(eye, eye + self.forward(), Vec3::Y)
    }
    pub fn proj(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh_gl(self.fov, aspect, 0.05, 500.0)
    }
    pub fn cam_world(&self) -> Mat4 {
        self.view().inverse()
    }
}
