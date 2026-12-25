//! El pase 2D del HUD: primitivas como las de la GPU de la PlayStation (`POLY_F3`, `POLY_F4`,
//! `POLY_FT4`, `SPRT` y `LINE_F2`) en el espacio de pantalla del original, dibujadas encima del mundo y
//! en el orden de la lista (la primera, debajo de todo).
//!
//! El HUD de MoH usa una pantalla de 512 × 240 (`Panel_Create(0, 0, 0x200, 0xF0, …)`) que la tele
//! muestra a 4:3. Aquí ese 4:3 se ajusta a la ventana (todo el alto, o todo el ancho si la ventana es
//! más estrecha) y se centra: en pantalla ancha las esquinas del HUD quedan en el área 4:3 central
//! (`docs/divergencias.md`).
//!
//! En la pantalla partida de LEVEL2P cada vista tiene la suya, de 512 × 120 en su mitad de la ventana
//! ([`HudViewport::en`]): lo que se sale de la mitad se recorta.

use std::ops::Range;

use crate::mundo::{psx_blend, psx_shader};
use crate::tramado::Tramado;
use crate::vista::{Franja, Rect};

/// Ancho de la pantalla del HUD, en píxeles del original.
pub const HUD_WIDTH: f32 = 512.0;
/// Alto de la pantalla del HUD, en líneas del original.
pub const HUD_HEIGHT: f32 = 240.0;

const SEMI: u8 = 1;
const UNTEXTURED: u8 = 2;
/// La GPU trama la primitiva: las de Gouraud, las caras con textura (por su color) y las líneas; no las caras de
/// color plano ni los `SPRT`. En el HUD del nivel el tramado está puesto (`InitLevel`) salvo desde el panel de la
/// pausa (`Panel_DrawAll`, un `DR_MODE` sin `dtd`) hasta los textos (`Text_Draw`, otro con él). De lo que se tramaría,
/// ahí en medio solo cae la mira de `Player_DrawAimCross`: por eso las líneas dicen si van tramadas
/// ([`Prim2d::LineF2`]). En la shell lo deja puesto `SetDefDrawEnv` (0x8001BB28).
const TRAMADA: u8 = 4;

/// Textura de una primitiva 2D: CLUT y página en el formato de la GPU (como en [`crate::TriTex`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tex2d {
    pub clut: u16,
    pub tpage: u16,
}

/// Mezcla que no es de la PS1: multiplica lo que hay por el color (255, igual). Sirve para apagar la
/// imagen de la pantalla como `Screen_ShowImage`, que la vuelve a pintar con su brillo.
pub const MULTIPLICA: u8 = 4;

/// Una primitiva 2D en píxeles de la pantalla del HUD (512 × 240). `color` modula la textura como en
/// el mundo (0x80, neutro); `blend`, el modo de mezcla (0–3, o [`MULTIPLICA`]) si es
/// semitransparente. En una primitiva
/// texturizada semitransparente solo se mezclan los téxeles con el bit STP, y el téxel 0x0000 no se
/// dibuja, como en la PS1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prim2d {
    /// `POLY_F3`: triángulo de color plano.
    F3 {
        xy: [[i16; 2]; 3],
        color: [u8; 3],
        blend: Option<u8>,
    },
    /// `POLY_G3`: triángulo con un color en cada vértice, degradado entre ellos.
    G3 {
        xy: [[i16; 2]; 3],
        colors: [[u8; 3]; 3],
        blend: Option<u8>,
    },
    /// `POLY_F4`: cuadrilátero de color plano, con los vértices en el orden de la PS1 (arriba a la
    /// izquierda, arriba a la derecha, abajo a la izquierda, abajo a la derecha): triángulos 0-1-2 y
    /// 1-3-2.
    F4 {
        xy: [[i16; 2]; 4],
        color: [u8; 3],
        blend: Option<u8>,
    },
    /// `POLY_FT4`: cuadrilátero texturizado, con los vértices y las UV en el orden de `F4`.
    Ft4 {
        xy: [[i16; 2]; 4],
        uv: [[u8; 2]; 4],
        tex: Tex2d,
        color: [u8; 3],
        blend: Option<u8>,
    },
    /// `POLY_GT3`: triángulo texturizado con un color en cada vértice (los modelos de la shell).
    Gt3 {
        xy: [[i16; 2]; 3],
        uv: [[u8; 2]; 3],
        tex: Tex2d,
        colors: [[u8; 3]; 3],
        blend: Option<u8>,
    },
    /// `SPRT`: rectángulo de `size` píxeles en `xy` con los téxeles desde `uv`, uno por píxel. La
    /// página es la del `DR_MODE` que lo acompaña en el original.
    Sprt {
        xy: [i16; 2],
        size: [u16; 2],
        uv: [u8; 2],
        tex: Tex2d,
        color: [u8; 3],
        blend: Option<u8>,
    },
    /// `LINE_F2`: línea de un píxel de grueso de `a` a `b`, los dos extremos incluidos. `tramada`, si se dibuja con el
    /// tramado puesto (`dtd`): la GPU trama todas las líneas.
    LineF2 {
        a: [i16; 2],
        b: [i16; 2],
        color: [u8; 3],
        blend: Option<u8>,
        tramada: bool,
    },
}

/// Dónde cae la pantalla del HUD en una ventana: origen y tamaño en píxeles de la ventana.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Líneas del original que caben en `height`: 240, o 120 en media pantalla.
    pub lineas: f32,
}

impl HudViewport {
    /// El área 4:3 más grande que cabe en una ventana de `width` × `height`, centrada.
    pub fn new(width: u32, height: u32) -> Self {
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let area_w = w.min(h * 4.0 / 3.0);
        let area_h = area_w * 3.0 / 4.0;
        Self {
            x: (w - area_w) / 2.0,
            y: (h - area_h) / 2.0,
            width: area_w,
            height: area_h,
            lineas: HUD_HEIGHT,
        }
    }

    /// La de una de las `vistas` franjas en que se parte la pantalla (`clip` de `drawEnv` en LEVEL2P:
    /// 512 × 120 cada mitad), que ocupa `rect` de la ventana: el área más grande con esa forma que cabe
    /// en ella, centrada. Con una sola, la de [`Self::new`].
    pub fn en(rect: Rect, vistas: u32) -> Self {
        let n = vistas.max(1) as f32;
        let (w, h) = (rect.ancho.max(1) as f32, rect.alto.max(1) as f32);
        let forma = 4.0 / 3.0 * n;
        let area_w = w.min(h * forma);
        let area_h = area_w / forma;
        Self {
            x: rect.x as f32 + (w - area_w) / 2.0,
            y: rect.y as f32 + (h - area_h) / 2.0,
            width: area_w,
            height: area_h,
            lineas: HUD_HEIGHT / n,
        }
    }

    /// De píxeles de la ventana a los de la pantalla del HUD, para tramar: escala y origen en x y en y.
    pub(crate) fn trama(&self) -> [f32; 4] {
        let (ex, ey) = (HUD_WIDTH / self.width, self.lineas / self.height);
        [ex, ey, -self.x * ex, -self.y * ey]
    }

    /// De un punto de la pantalla del HUD a píxeles de la ventana.
    pub fn to_window(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.x + x * self.width / HUD_WIDTH,
            self.y + y * self.height / self.lineas,
        )
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct HudVertex {
    pos: [f32; 2],
    /// r, g, b y las banderas.
    color: [u8; 4],
    uv: [u16; 4],
    bounds: [u16; 4],
    tex: [u16; 2],
}

const VERTEX_ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x2,
    1 => Uint8x4,
    2 => Uint16x4,
    3 => Uint16x4,
    4 => Uint16x2,
];

/// Un tramo de vértices y la pasada con la que se dibuja: `None`, la opaca; `Some(m)`, la de mezcla
/// `m`.
type Run = (Option<u8>, Range<u32>);

/// Los triángulos de la lista y las pasadas, en orden.
fn build(prims: &[Prim2d]) -> (Vec<HudVertex>, Vec<Run>) {
    let mut verts = Vec::with_capacity(prims.len() * 6);
    let mut runs: Vec<Run> = Vec::new();
    let mut push_run = |pass: Option<u8>, range: Range<u32>| match runs.last_mut() {
        Some((p, r)) if *p == pass && r.end == range.start => r.end = range.end,
        _ => runs.push((pass, range)),
    };
    for prim in prims {
        let start = verts.len() as u32;
        let (blend, textured) = emit(prim, &mut verts);
        let range = start..verts.len() as u32;
        if range.is_empty() {
            continue;
        }
        match blend {
            None => push_run(None, range),
            // Una texturizada semitransparente deja en la opaca sus téxeles sin STP.
            Some(m) => {
                if textured {
                    push_run(None, range.clone());
                }
                push_run(Some(if m == MULTIPLICA { m } else { m & 3 }), range);
            }
        }
    }
    (verts, runs)
}

/// La mezcla de [`MULTIPLICA`]: fondo × cara.
fn multiplica() -> wgpu::BlendState {
    use wgpu::BlendFactor as F;
    let c = wgpu::BlendComponent {
        src_factor: F::Zero,
        dst_factor: F::Src,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState {
        color: c,
        alpha: wgpu::BlendComponent {
            src_factor: F::Zero,
            dst_factor: F::One,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

fn flags(blend: Option<u8>, textured: bool) -> u8 {
    let mut f = 0;
    if blend.is_some() {
        f |= SEMI;
    }
    if !textured {
        f |= UNTEXTURED;
    }
    f
}

fn plain(xy: [f32; 2], color: [u8; 3], flags: u8) -> HudVertex {
    HudVertex {
        pos: xy,
        color: [color[0], color[1], color[2], flags],
        ..Default::default()
    }
}

/// Los dos triángulos de un cuadrilátero en el orden de la PS1.
fn quad(verts: &mut Vec<HudVertex>, v: [HudVertex; 4]) {
    verts.extend([v[0], v[1], v[2], v[1], v[3], v[2]]);
}

fn pos(p: [i16; 2]) -> [f32; 2] {
    p.map(f32::from)
}

/// Añade los vértices de `prim`; devuelve su mezcla y si lleva textura.
fn emit(prim: &Prim2d, verts: &mut Vec<HudVertex>) -> (Option<u8>, bool) {
    match *prim {
        Prim2d::F3 { xy, color, blend } => {
            let f = flags(blend, false);
            verts.extend(xy.map(|p| plain(pos(p), color, f)));
            (blend, false)
        }
        Prim2d::G3 { xy, colors, blend } => {
            let f = flags(blend, false) | TRAMADA;
            verts.extend([0, 1, 2].map(|k| plain(pos(xy[k]), colors[k], f)));
            (blend, false)
        }
        Prim2d::F4 { xy, color, blend } => {
            let f = flags(blend, false);
            quad(verts, xy.map(|p| plain(pos(p), color, f)));
            (blend, false)
        }
        Prim2d::Ft4 {
            xy,
            uv,
            tex,
            color,
            blend,
        } => {
            let u = uv.map(|p| u16::from(p[0]));
            let v = uv.map(|p| u16::from(p[1]));
            let bounds = [
                u.iter().copied().min().unwrap_or(0),
                v.iter().copied().min().unwrap_or(0),
                u.iter().copied().max().unwrap_or(0),
                v.iter().copied().max().unwrap_or(0),
            ];
            let f = flags(blend, true) | TRAMADA;
            let vert = |i: usize| HudVertex {
                pos: pos(xy[i]),
                color: [color[0], color[1], color[2], f],
                uv: [u[i], v[i], 0, 0],
                bounds,
                tex: [tex.clut, tex.tpage],
            };
            quad(verts, [vert(0), vert(1), vert(2), vert(3)]);
            (blend, true)
        }
        Prim2d::Gt3 {
            xy,
            uv,
            tex,
            colors,
            blend,
        } => {
            let u = uv.map(|p| u16::from(p[0]));
            let v = uv.map(|p| u16::from(p[1]));
            let bounds = [
                u.iter().copied().min().unwrap_or(0),
                v.iter().copied().min().unwrap_or(0),
                u.iter().copied().max().unwrap_or(0),
                v.iter().copied().max().unwrap_or(0),
            ];
            let f = flags(blend, true) | TRAMADA;
            verts.extend([0, 1, 2].map(|i| HudVertex {
                pos: pos(xy[i]),
                color: [colors[i][0], colors[i][1], colors[i][2], f],
                uv: [u[i], v[i], 0, 0],
                bounds,
                tex: [tex.clut, tex.tpage],
            }));
            (blend, true)
        }
        Prim2d::Sprt {
            xy,
            size,
            uv,
            tex,
            color,
            blend,
        } => {
            if size[0] == 0 || size[1] == 0 {
                return (blend, true);
            }
            let [x0, y0] = pos(xy);
            let (x1, y1) = (x0 + f32::from(size[0]), y0 + f32::from(size[1]));
            let (u0, v0) = (u16::from(uv[0]), u16::from(uv[1]));
            let (u1, v1) = (u0 + size[0], v0 + size[1]);
            // La UV de la esquina de abajo a la derecha queda fuera del rectángulo: la última que se
            // muestrea es la anterior (y no pasa de la página).
            let bounds = [u0, v0, (u1 - 1).min(255), (v1 - 1).min(255)];
            let f = flags(blend, true);
            let vert = |x, y, u, v| HudVertex {
                pos: [x, y],
                color: [color[0], color[1], color[2], f],
                uv: [u, v, 0, 0],
                bounds,
                tex: [tex.clut, tex.tpage],
            };
            quad(
                verts,
                [
                    vert(x0, y0, u0, v0),
                    vert(x1, y0, u1, v0),
                    vert(x0, y1, u0, v1),
                    vert(x1, y1, u1, v1),
                ],
            );
            (blend, true)
        }
        Prim2d::LineF2 {
            a,
            b,
            color,
            blend,
            tramada,
        } => {
            let f = flags(blend, false) | if tramada { TRAMADA } else { 0 };
            quad(verts, line(a, b).map(|p| plain(p, color, f)));
            (blend, false)
        }
    }
}

/// Las cuatro esquinas (en el orden de `F4`) de la franja que cubre los píxeles de una línea de la PS1:
/// de centro a centro de los píxeles de los extremos, alargada medio píxel por cada lado en el eje
/// mayor y de un píxel de grueso en el otro. En horizontal y en vertical cubre justo los píxeles de la
/// línea; en diagonal, casi los mismos que el trazado de la GPU.
fn line(a: [i16; 2], b: [i16; 2]) -> [[f32; 2]; 4] {
    let [ax, ay] = pos(a).map(|c| c + 0.5);
    let [bx, by] = pos(b).map(|c| c + 0.5);
    let (dx, dy) = (bx - ax, by - ay);
    if dx.abs() >= dy.abs() {
        // Eje mayor x: paso de un píxel en x.
        let (sx, sy) = if dx == 0.0 {
            (1.0, 0.0)
        } else {
            (dx.signum(), dy / dx.abs())
        };
        let (x0, y0) = (ax - sx * 0.5, ay - sy * 0.5);
        let (x1, y1) = (bx + sx * 0.5, by + sy * 0.5);
        [
            [x0, y0 - 0.5],
            [x1, y1 - 0.5],
            [x0, y0 + 0.5],
            [x1, y1 + 0.5],
        ]
    } else {
        let (sx, sy) = (dx / dy.abs(), dy.signum());
        let (x0, y0) = (ax - sx * 0.5, ay - sy * 0.5);
        let (x1, y1) = (bx + sx * 0.5, by + sy * 0.5);
        [
            [x0 - 0.5, y0],
            [x0 + 0.5, y0],
            [x1 - 0.5, y1],
            [x1 + 0.5, y1],
        ]
    }
}

/// Pipelines y búferes del pase 2D.
pub(crate) struct Hud {
    opaque: wgpu::RenderPipeline,
    blend: [wgpu::RenderPipeline; 5],
    screen_buf: wgpu::Buffer,
    group: wgpu::BindGroup,
    vertices: Option<wgpu::Buffer>,
}

impl Hud {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        tramado: Tramado,
        vram: &wgpu::Texture,
    ) -> Self {
        let shader = psx_shader(device, "hud", tramado, include_str!("hud.wgsl"));
        let screen_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hud: pantalla"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hud"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let vram_view = vram.create_view(&wgpu::TextureViewDescriptor::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hud"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: screen_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&vram_view),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hud"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |label: &str, pasada: u32, modo: u32, blend: Option<wgpu::BlendState>| {
            let constants = [("PASADA", f64::from(pasada)), ("MODO", f64::from(modo))];
            let options = wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..Default::default()
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: options.clone(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<HudVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &VERTEX_ATTRS,
                    })],
                },
                // Las primitivas 2D de la PS1 no se descartan por el sentido.
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: options,
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::COLOR,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let opaque = pipeline("hud: opaco", 0, 0, None);
        let labels = [
            "hud: mezcla media",
            "hud: suma",
            "hud: resta",
            "hud: suma de un cuarto",
            "hud: multiplica",
        ];
        let blend = std::array::from_fn(|modo| {
            let estado = if modo == usize::from(MULTIPLICA) {
                multiplica()
            } else {
                psx_blend(modo as u8)
            };
            pipeline(labels[modo], 1, modo as u32, Some(estado))
        });
        Self {
            opaque,
            blend,
            screen_buf,
            group,
            vertices: None,
        }
    }

    /// Dibuja `prims` encima de lo que ya hay en la `franja` de `target`, sin salirse de ella.
    pub(crate) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        franja: Franja,
        prims: &[Prim2d],
    ) {
        let (verts, runs) = build(prims);
        let (rect, size) = (franja.rect(), franja.size);
        if runs.is_empty() || rect.vacio() {
            return;
        }
        let vp = HudViewport::en(rect, franja.n);
        let (w, h) = (size.0.max(1) as f32, size.1.max(1) as f32);
        // De píxeles del HUD a NDC: x · ancho/512 + origen, pasado a −1…1 (y hacia arriba).
        let m = [
            2.0 * vp.width / (HUD_WIDTH * w),
            2.0 * vp.x / w - 1.0,
            -2.0 * vp.height / (vp.lineas * h),
            1.0 - 2.0 * vp.y / h,
        ];
        queue.write_buffer(&self.screen_buf, 0, bytemuck::cast_slice(&[m, vp.trama()]));

        let bytes: &[u8] = bytemuck::cast_slice(&verts);
        let buf = match &self.vertices {
            Some(b) if b.size() >= bytes.len() as u64 => b,
            _ => self
                .vertices
                .insert(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("hud: vértices"),
                    size: (bytes.len() as u64).next_power_of_two(),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })),
        };
        queue.write_buffer(buf, 0, bytes);

        let mut encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("hud") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hud"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_scissor_rect(rect.x, rect.y, rect.ancho, rect.alto);
            pass.set_bind_group(0, &self.group, &[]);
            pass.set_vertex_buffer(0, buf.slice(..));
            for (blend, range) in runs {
                pass.set_pipeline(match blend {
                    None => &self.opaque,
                    Some(m) => &self.blend[usize::from(m)],
                });
                pass.draw(range, 0..1);
            }
        }
        queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_4_3_centrado() {
        let vp = HudViewport::new(1920, 1080);
        assert_eq!(
            (vp.x, vp.y, vp.width, vp.height),
            (240.0, 0.0, 1440.0, 1080.0)
        );
        // Más estrecha que 4:3: todo el ancho, centrado en vertical.
        let vp = HudViewport::new(640, 960);
        assert_eq!(
            (vp.x, vp.y, vp.width, vp.height),
            (0.0, 240.0, 640.0, 480.0)
        );
        assert_eq!(
            HudViewport::new(640, 480).to_window(512.0, 240.0),
            (640.0, 480.0)
        );
    }

    /// Cada mitad de LEVEL2P (`InitDisplay`: 512 × 120) va centrada en su media ventana, y su centro, la
    /// línea 0x3C, cae en el de la vista del mundo.
    #[test]
    fn media_pantalla_en_su_mitad() {
        let [arriba, abajo] = [0, 1].map(|k| Rect::franja((1920, 1080), k, 2));
        assert_eq!(
            (arriba.x, arriba.y, arriba.ancho, arriba.alto),
            (0, 0, 1920, 540)
        );
        assert_eq!(
            (abajo.x, abajo.y, abajo.ancho, abajo.alto),
            (0, 540, 1920, 540)
        );
        let vp = HudViewport::en(arriba, 2);
        assert_eq!(
            (vp.x, vp.y, vp.width, vp.height),
            (240.0, 0.0, 1440.0, 540.0)
        );
        assert_eq!(vp.to_window(256.0, 60.0), (960.0, 270.0));
        let vp = HudViewport::en(abajo, 2);
        assert_eq!(vp.to_window(0.0, 0.0), (240.0, 540.0));
        assert_eq!(vp.to_window(256.0, 60.0), (960.0, 810.0));
        // Con un alto impar, la línea que sobra es de la de abajo y no queda ninguna sin vista.
        let [a, b] = [0, 1].map(|k| Rect::franja((640, 481), k, 2));
        assert_eq!((a.alto, b.y, b.alto), (240, 240, 241));
        // Con una sola vista, la de siempre.
        for (w, h) in [(1920, 1080), (640, 960)] {
            assert_eq!(
                HudViewport::en(Rect::franja((w, h), 0, 1), 1),
                HudViewport::new(w, h)
            );
        }
    }

    #[test]
    fn pasadas_juntas_y_en_orden() {
        let f4 = |blend| Prim2d::F4 {
            xy: [[0, 0], [1, 0], [0, 1], [1, 1]],
            color: [1; 3],
            blend,
        };
        let ft4 = Prim2d::Ft4 {
            xy: [[0, 0], [1, 0], [0, 1], [1, 1]],
            uv: [[0, 0]; 4],
            tex: Tex2d { clut: 0, tpage: 0 },
            color: [128; 3],
            blend: Some(1),
        };
        let (verts, runs) = build(&[f4(None), f4(None), f4(Some(2)), ft4, f4(None)]);
        assert_eq!(verts.len(), 30);
        assert_eq!(
            runs,
            vec![
                (None, 0..12),
                (Some(2), 12..18),
                (None, 18..24),
                (Some(1), 18..24),
                (None, 24..30),
            ]
        );
    }

    #[test]
    fn linea_horizontal_y_vertical() {
        assert_eq!(
            line([2, 5], [6, 5]),
            [[2.0, 5.0], [7.0, 5.0], [2.0, 6.0], [7.0, 6.0]]
        );
        assert_eq!(
            line([3, 9], [3, 4]),
            [[3.0, 10.0], [4.0, 10.0], [3.0, 4.0], [4.0, 4.0]]
        );
        assert_eq!(
            line([1, 1], [1, 1]),
            [[1.0, 1.0], [2.0, 1.0], [1.0, 2.0], [2.0, 2.0]]
        );
    }
}
