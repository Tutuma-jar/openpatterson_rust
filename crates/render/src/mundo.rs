//! El dibujo del mundo: la VRAM en la GPU, las mallas y las pasadas opaca y semitransparentes.

use std::ops::Range;

use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::camara::Camera;
use crate::cielo::SkyBands;
use crate::tramado::Tramado;
use crate::vista::{Franja, Rect};

/// Formato de la profundidad (Z invertida: 1 cerca, 0 lejos).
pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// La cara se dibuja semitransparente (`TexPage.semi`).
pub const FACE_SEMI: i16 = 1;
/// La cara no tiene textura: solo el color de los vértices.
pub const FACE_UNTEXTURED: i16 = 2;
/// La cara es del cielo: sin niebla y detrás de todo.
pub const FACE_SKY: i16 = 4;
/// La cara no toma colores animados (`trisFirst` de los modelos).
pub const FACE_NO_ANIM: i16 = 8;
/// La cara es de un modelo: un color es animado si su verde también es 0 (en los compartimentos el
/// verde no se mira).
pub const FACE_MODEL: i16 = 16;
/// La cara es de un compartimento: la toca la luz dinámica (`CompTri_Shade`) y su niebla es la de
/// `Compartment_DrawPolys`.
pub const FACE_LIT: i16 = 32;
/// La cara no lleva niebla (las marcas de bala, `Decals_Draw`).
pub const FACE_NO_FOG: i16 = 64;
/// La cara es de las manos y el arma del jugador: su niebla se calcula con la proyección 0x85
/// (`SetGeomScreen(0x85)` en `Obj_DefaultDraw`).
pub const FACE_HANDS: i16 = 128;

/// Un vértice de una cara. Los datos de la textura se repiten en los tres vértices de la cara.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// x, y, z en unidades del mundo de la PS1 (o del modelo); el cuarto, las banderas `FACE_*`.
    pub pos: [i16; 4],
    /// r, g, b (0x80, neutro: textura × color / 128) y un relleno.
    pub color: [u8; 4],
    /// u, v dentro de la página y un relleno.
    pub uv: [u8; 4],
    /// u mínima, v mínima, u máxima y v máxima de la cara: el muestreo no se sale de ellas.
    pub bounds: [u8; 4],
    /// CLUT y página de textura en el formato de la GPU (`assets::tim::Vram::texel`).
    pub tex: [u16; 2],
    /// Los puntos (en las coordenadas de la malla) de los que sale la niebla de la cara: en un
    /// compartimento, los otros dos vértices de la cara, porque la niebla depende de la profundidad de
    /// los tres (`Compartment_DrawPolys`); en un modelo, el primero es el vértice cuya profundidad da la
    /// niebla de toda la cara (el tercero en `RenderObj_DrawTris`, el último de la malla en
    /// `RenderObj_DrawSkinMesh`).
    pub refs: [[i16; 4]; 2],
}

const VERTEX_ATTRS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Sint16x4,
    1 => Uint8x4,
    2 => Uint8x4,
    3 => Uint8x4,
    4 => Uint16x2,
    5 => Sint16x4,
    6 => Sint16x4,
];

/// Una cara lista para la malla.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tri {
    pub pos: [[i16; 3]; 3],
    pub color: [[u8; 3]; 3],
    /// `None`, sin textura.
    pub tex: Option<TriTex>,
    /// Modo de mezcla (0–3) si la cara es semitransparente.
    pub blend: Option<u8>,
}

/// Textura de una cara.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TriTex {
    pub uv: [[u8; 2]; 3],
    /// CLUT y página en el formato de la GPU.
    pub clut: u16,
    pub tpage: u16,
}

/// Malla en la CPU: los triángulos opacos primero, luego los semitransparentes de cada modo de mezcla y
/// al final las líneas (pares de vértices, sin textura: el alambre de `Compartment_DrawWire`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeshData {
    groups: [Vec<Vertex>; 6],
}

/// El grupo de las líneas en [`MeshData`].
const LINEAS: usize = 5;

impl MeshData {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, tri: &Tri) {
        self.push_flags(tri, 0);
    }

    /// Añade una cara con banderas `FACE_*` además de las que da la cara. La niebla de un modelo sale
    /// de su tercer vértice (`RenderObj_DrawTris`).
    pub fn push_flags(&mut self, tri: &Tri, extra: i16) {
        self.push_niebla(tri, extra, tri.pos[2]);
    }

    /// Como [`Self::push_flags`], con la niebla de un modelo desde el punto `niebla`.
    pub fn push_niebla(&mut self, tri: &Tri, extra: i16, niebla: [i16; 3]) {
        let mut flags = extra;
        if tri.blend.is_some() {
            flags |= FACE_SEMI;
        }
        let (uvs, bounds, tex) = match tri.tex {
            Some(t) => {
                let u = t.uv.map(|p| p[0]);
                let v = t.uv.map(|p| p[1]);
                let bounds = [
                    *u.iter().min().unwrap_or(&0),
                    *v.iter().min().unwrap_or(&0),
                    *u.iter().max().unwrap_or(&0),
                    *v.iter().max().unwrap_or(&0),
                ];
                (t.uv, bounds, [t.clut, t.tpage])
            }
            None => {
                flags |= FACE_UNTEXTURED;
                ([[0; 2]; 3], [0; 4], [0; 2])
            }
        };
        let group = match tri.blend {
            None => 0,
            Some(m) => 1 + (m & 3) as usize,
        };
        let punto = |[x, y, z]: [i16; 3]| [x, y, z, 0];
        for i in 0..3 {
            let [x, y, z] = tri.pos[i];
            let [r, g, b] = tri.color[i];
            let refs = if extra & FACE_LIT != 0 {
                [punto(tri.pos[(i + 1) % 3]), punto(tri.pos[(i + 2) % 3])]
            } else {
                [punto(niebla), [0; 4]]
            };
            self.groups[group].push(Vertex {
                pos: [x, y, z, flags],
                color: [r, g, b, 0],
                uv: [uvs[i][0], uvs[i][1], 0, 0],
                bounds,
                tex,
                refs,
            });
        }
    }

    /// Añade una línea de `a` a `b` del color `color` (sin textura ni niebla), como los `LINE_G4` del
    /// alambre de los compartimentos (`Compartment_DrawWire`).
    pub fn push_linea(&mut self, a: [i16; 3], b: [i16; 3], color: [u8; 3]) {
        let [r, g, bl] = color;
        for [x, y, z] in [a, b] {
            self.groups[LINEAS].push(Vertex {
                pos: [x, y, z, FACE_UNTEXTURED | FACE_NO_FOG],
                color: [r, g, bl, 0],
                ..Default::default()
            });
        }
    }

    /// Añade las banderas `extra` a todas las caras.
    pub fn marcar(&mut self, extra: i16) {
        for v in self.groups.iter_mut().flatten() {
            v.pos[3] |= extra;
        }
    }

    /// Los vértices de las caras opacas.
    #[cfg(test)]
    pub(crate) fn opacos(&self) -> &[Vertex] {
        &self.groups[0]
    }

    /// Los vértices de todos los grupos, en orden (el opaco y los de mezcla 0–3).
    pub fn vertices(&self) -> impl Iterator<Item = &Vertex> {
        self.groups.iter().flatten()
    }

    pub fn triangles(&self) -> usize {
        self.groups[..LINEAS].iter().map(Vec::len).sum::<usize>() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.groups.iter().all(Vec::is_empty)
    }

    /// Los vértices en orden y el tramo de cada grupo (opaco, mezcla 0–3, líneas).
    fn flatten(&self) -> (Vec<Vertex>, [Range<u32>; 6]) {
        let mut out = Vec::with_capacity(self.groups.iter().map(Vec::len).sum());
        let mut ranges: [Range<u32>; 6] = Default::default();
        for (g, verts) in self.groups.iter().enumerate() {
            let start = out.len() as u32;
            out.extend_from_slice(verts);
            ranges[g] = start..out.len() as u32;
        }
        (out, ranges)
    }
}

/// Una malla en la GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MeshId(usize);

struct GpuMesh {
    buffer: Option<wgpu::Buffer>,
    capacity: u64,
    ranges: [Range<u32>; 6],
}

/// Niebla de la escena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fog {
    /// `SceneDef.fogDist`, sin signo. Con 0 los modelos no llevan niebla, pero los compartimentos sí:
    /// llegan al color lejano a la profundidad 2048 (`Compartment_DrawPolys`).
    pub dist: u16,
    /// Color lejano: el de fondo, o gris 0x80 con `SceneDef.fogGray`.
    pub far_color: [u8; 3],
    /// `g_TspNearZ`: los triángulos de los compartimentos con algún vértice a una profundidad SZ menor
    /// que su cuádruple se parten en el original, y esos van sin niebla.
    pub near_z: u16,
}

/// Un modelo que dibujar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Draw {
    pub mesh: MeshId,
    /// De las coordenadas de la malla a las del mundo.
    pub model: Mat4,
}

/// La luz dinámica de la escena (`g_DynLight` en el sitio de su dueño, `g_pDynLightObj`): a cada
/// vértice de los compartimentos a menos de su radio le suma su color por `1 − d² / radio²`, hasta 255
/// (`CompTri_Shade`), antes de la niebla.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LuzDinamica {
    /// Dónde, en unidades del mundo.
    pub pos: [f32; 3],
    pub color: [u8; 3],
    /// El radio al cuadrado (`radiusSq`).
    pub radio2: f32,
}

/// Lo que se dibuja en un fotograma.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    pub camera: &'a Camera,
    /// Color de fondo (r, g, b), que sale con 5 bits por canal.
    pub clear: [u8; 3],
    /// El degradado del cielo, si la escena lo tiene.
    pub sky: Option<SkyBands>,
    pub fog: Option<Fog>,
    /// Los colores animados en curso (`SceneDef.animColorTab`), si la escena los tiene.
    pub anim_colors: Option<&'a [[u8; 3]]>,
    /// La luz dinámica, si la hay.
    pub luz: Option<LuzDinamica>,
    pub draws: &'a [Draw],
    /// Lo que va delante de todo el mundo, ordenado solo entre sí: las manos y el arma del jugador,
    /// que el original empalma enteras en la casilla 1 de la tabla de orden (`RenderObj_DrawSkinned`).
    pub encima: &'a [Draw],
}

impl<'a> Frame<'a> {
    /// Un fotograma sin nada del mundo: solo el fondo `clear`.
    pub fn vacio(camera: &'a Camera, clear: [u8; 3]) -> Self {
        Self {
            camera,
            clear,
            sky: None,
            fog: None,
            anim_colors: None,
            luz: None,
            draws: &[],
            encima: &[],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniforms {
    view_proj: [[f32; 4]; 4],
    view_z: [f32; 4],
    far_color: [f32; 4],
    fog: [f32; 4],
    anim: [u32; 4],
    /// x, y, z y el radio al cuadrado; color y, en w, 1 si hay luz.
    luz_pos: [f32; 4],
    luz_color: [f32; 4],
    trama: [f32; 4],
    anim_colors: [[f32; 4]; 40],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SkyUniforms {
    colors: [[f32; 4]; 16],
    size: [f32; 4],
    trama: [f32; 4],
}

/// Un módulo con `tramado.wgsl` (el paso a 5 bits) y `psx.wgsl` (VRAM, téxel y mezcla de la PS1) delante de `src`.
pub(crate) fn psx_shader(
    device: &wgpu::Device,
    label: &str,
    tramado: Tramado,
    src: &str,
) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(
            [&tramado.wgsl(), include_str!("psx.wgsl"), src]
                .concat()
                .into(),
        ),
    })
}

/// Mezcla del pipeline para el modo semitransparente `modo` (0–3) de la PS1; el shader da el alfa
/// (`mezcla_alfa` en `psx.wgsl`).
pub(crate) fn psx_blend(modo: u8) -> wgpu::BlendState {
    use wgpu::BlendFactor as F;
    use wgpu::BlendOperation as O;
    let (src, dst, op) = match modo & 3 {
        // fondo/2 + cara/2 (alfa 0,5)
        0 => (F::SrcAlpha, F::OneMinusSrcAlpha, O::Add),
        // fondo + cara
        1 => (F::One, F::One, O::Add),
        // fondo − cara
        2 => (F::One, F::One, O::ReverseSubtract),
        // fondo + cara/4 (alfa 0,25)
        _ => (F::SrcAlpha, F::One, O::Add),
    };
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: src,
            dst_factor: dst,
            operation: op,
        },
        alpha: wgpu::BlendComponent {
            src_factor: F::Zero,
            dst_factor: F::One,
            operation: O::Add,
        },
    }
}

/// Pipelines, VRAM y mallas.
pub(crate) struct World {
    tramado: Tramado,
    sky: wgpu::RenderPipeline,
    sky_buf: wgpu::Buffer,
    sky_group: wgpu::BindGroup,
    opaque: wgpu::RenderPipeline,
    /// Las líneas de las mallas (el alambre de los compartimentos), opacas.
    alambre: wgpu::RenderPipeline,
    blend: [wgpu::RenderPipeline; 4],
    frame_buf: wgpu::Buffer,
    frame_group: wgpu::BindGroup,
    vram: wgpu::Texture,
    object_layout: wgpu::BindGroupLayout,
    object_buf: wgpu::Buffer,
    object_group: wgpu::BindGroup,
    object_stride: u64,
    meshes: Vec<GpuMesh>,
}

/// Plazas iniciales del búfer de matrices de objeto (crece si hace falta).
const OBJECTS_INITIAL: u64 = 256;

/// La pasada dibuja solo en `r`, con la proyección ajustada a él. Uno vacío no recorta ni ajusta nada:
/// no se puede pedir, y no hay nada que ver.
fn rect_de(pass: &mut wgpu::RenderPass<'_>, r: Rect) {
    if r.vacio() {
        return;
    }
    let [x, y, w, h] = [r.x, r.y, r.ancho, r.alto].map(|v| v as f32);
    pass.set_viewport(x, y, w, h, 0.0, 1.0);
    pass.set_scissor_rect(r.x, r.y, r.ancho, r.alto);
}

impl World {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        tramado: Tramado,
    ) -> Self {
        let shader = psx_shader(device, "mundo", tramado, include_str!("mundo.wgsl"));

        let vram = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vram"),
            size: wgpu::Extent3d {
                width: 1024,
                height: 512,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R16Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let frame_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mundo: fotograma"),
            size: std::mem::size_of::<FrameUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mundo: fotograma"),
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
        let frame_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mundo: fotograma"),
            layout: &frame_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&vram_view),
                },
            ],
        });

        let object_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mundo: objeto"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(64),
                },
                count: None,
            }],
        });
        let object_stride = u64::from(device.limits().min_uniform_buffer_offset_alignment).max(64);
        let (object_buf, object_group) =
            Self::object_buffer(device, &object_layout, object_stride, OBJECTS_INITIAL);

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mundo"),
            bind_group_layouts: &[Some(&frame_layout), Some(&object_layout)],
            immediate_size: 0,
        });

        let pipeline =
            |label: &str, pasada: u32, modo: u32, blend: Option<wgpu::BlendState>, lineas: bool| {
                let constants = [("PASADA", f64::from(pasada)), ("MODO", f64::from(modo))];
                let options = wgpu::PipelineCompilationOptions {
                    constants: &constants,
                    ..Default::default()
                };
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        compilation_options: options.clone(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<Vertex>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &VERTEX_ATTRS,
                        })],
                    },
                    primitive: if lineas {
                        wgpu::PrimitiveState {
                            topology: wgpu::PrimitiveTopology::LineList,
                            ..Default::default()
                        }
                    } else {
                        wgpu::PrimitiveState {
                            // Como NCLIP en el original: se descartan las caras de espaldas.
                            front_face: wgpu::FrontFace::Cw,
                            cull_mode: Some(wgpu::Face::Back),
                            ..Default::default()
                        }
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH_FORMAT,
                        depth_write_enabled: Some(pasada == 0),
                        depth_compare: Some(wgpu::CompareFunction::Greater),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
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

        let opaque = pipeline("mundo: opaco", 0, 0, None, false);
        let alambre = pipeline("mundo: alambre", 0, 0, None, true);
        let labels = [
            "mundo: mezcla media",
            "mundo: suma",
            "mundo: resta",
            "mundo: suma de un cuarto",
        ];
        let blend = std::array::from_fn(|modo| {
            pipeline(
                labels[modo],
                1,
                modo as u32,
                Some(psx_blend(modo as u8)),
                false,
            )
        });

        // El degradado del cielo: a pantalla completa, antes que nada y sin tocar la profundidad.
        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cielo"),
            source: wgpu::ShaderSource::Wgsl(
                [&tramado.wgsl(), include_str!("cielo.wgsl")]
                    .concat()
                    .into(),
            ),
        });
        let sky_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cielo"),
            size: std::mem::size_of::<SkyUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sky_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cielo"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let sky_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cielo"),
            layout: &sky_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: sky_buf.as_entire_binding(),
            }],
        });
        let sky_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cielo"),
            bind_group_layouts: &[Some(&sky_layout)],
            immediate_size: 0,
        });
        let sky = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("cielo"),
            layout: Some(&sky_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &sky_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            tramado,
            sky,
            sky_buf,
            sky_group,
            opaque,
            alambre,
            blend,
            frame_buf,
            frame_group,
            vram,
            object_layout,
            object_buf,
            object_group,
            object_stride,
            meshes: Vec::new(),
        }
    }

    /// La textura de la VRAM (1024 × 512, `R16Uint`).
    pub(crate) fn vram(&self) -> &wgpu::Texture {
        &self.vram
    }

    fn object_buffer(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        stride: u64,
        count: u64,
    ) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mundo: objetos"),
            size: stride * count,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mundo: objetos"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buf,
                    offset: 0,
                    size: wgpu::BufferSize::new(64),
                }),
            }],
        });
        (buf, group)
    }

    /// Sube un rectángulo de la VRAM (unidades de 16 bits, fila a fila).
    pub(crate) fn upload_vram(
        &self,
        queue: &wgpu::Queue,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        data: &[u16],
    ) {
        assert_eq!(data.len(), (w * h) as usize);
        if w == 0 || h == 0 {
            return;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.vram,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 2),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
    }

    pub(crate) fn create_mesh(&mut self, device: &wgpu::Device, data: &MeshData) -> MeshId {
        let id = MeshId(self.meshes.len());
        self.meshes.push(GpuMesh {
            buffer: None,
            capacity: 0,
            ranges: Default::default(),
        });
        self.update_mesh(device, None, id, data);
        id
    }

    /// Suelta el búfer de una malla; el identificador no vuelve a servir.
    pub(crate) fn free_mesh(&mut self, id: MeshId) {
        let mesh = &mut self.meshes[id.0];
        mesh.buffer = None;
        mesh.capacity = 0;
        mesh.ranges = Default::default();
    }

    /// Cambia los triángulos de una malla. Si caben en su búfer se escriben con la cola; si no, se crea
    /// otro.
    pub(crate) fn update_mesh(
        &mut self,
        device: &wgpu::Device,
        queue: Option<&wgpu::Queue>,
        id: MeshId,
        data: &MeshData,
    ) {
        let (verts, ranges) = data.flatten();
        let bytes: &[u8] = bytemuck::cast_slice(&verts);
        let mesh = &mut self.meshes[id.0];
        mesh.ranges = ranges;
        if bytes.is_empty() {
            return;
        }
        match (queue, &mesh.buffer) {
            (Some(queue), Some(buf)) if bytes.len() as u64 <= mesh.capacity => {
                queue.write_buffer(buf, 0, bytes);
            }
            _ => {
                mesh.buffer = Some(
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("malla"),
                        contents: bytes,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    }),
                );
                mesh.capacity = bytes.len() as u64;
            }
        }
    }

    /// Dibuja `frame` en la `franja` de `target` (con su profundidad). La primera pinta el fondo de toda
    /// la superficie. Cada una de las `n` abarca en vertical 1/`n` del campo de
    /// visión de la cámara y en horizontal lo mismo que la pantalla entera: en LEVEL2P cambia el alto de
    /// la ventana de recorte (`Camera_Init`, camera.c:284-299) y no la proyección ni la matriz.
    pub(crate) fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        franja: Franja,
        frame: &Frame,
    ) {
        let rect = franja.rect();
        let aspect = rect.ancho as f32 / rect.alto.max(1) as f32;
        let camara = Camera {
            tan_half_fov_y: frame.camera.tan_half_fov_y / franja.n.max(1) as f32,
            ..*frame.camera
        };
        let mut u = FrameUniforms {
            view_proj: camara.view_proj(aspect).to_cols_array_2d(),
            view_z: frame.camera.sz_row().to_array(),
            far_color: [0.0; 4],
            fog: [0.0; 4],
            anim: [0; 4],
            luz_pos: [0.0; 4],
            luz_color: [0.0; 4],
            trama: franja.trama(),
            anim_colors: [[0.0; 4]; 40],
        };
        if let Some(l) = frame.luz.filter(|l| l.radio2 > 0.0) {
            let [x, y, z] = l.pos;
            u.luz_pos = [x, y, z, l.radio2];
            let [r, g, b] = l.color.map(f32::from);
            u.luz_color = [r, g, b, 1.0];
        }
        if let Some(fog) = frame.fog {
            let [r, g, b] = fog.far_color.map(f32::from);
            u.far_color = [r, g, b, 0.0];
            // La distancia de proyección en curso (el zum, `SetGeomScreen`), que cambia la niebla de
            // los modelos (DPCT con la H del GTE).
            let h = 400.0 * crate::camara::TAN_HALF_FOV_Y / frame.camera.tan_half_fov_y;
            u.fog = [f32::from(fog.dist), h, f32::from(fog.near_z) * 4.0, 1.0];
        }
        if let Some(colors) = frame.anim_colors {
            u.anim[0] = 1;
            for (dst, src) in u.anim_colors.iter_mut().zip(colors) {
                let [r, g, b] = src.map(f32::from);
                *dst = [r, g, b, 0.0];
            }
        }
        queue.write_buffer(&self.frame_buf, 0, bytemuck::bytes_of(&u));
        if let Some(bands) = &frame.sky {
            let mut sky = SkyUniforms {
                colors: [[0.0; 4]; 16],
                size: [rect.ancho as f32, rect.alto as f32, 0.0, rect.y as f32],
                trama: franja.trama(),
            };
            for (i, band) in bands.iter().enumerate() {
                for (j, c) in band.iter().enumerate() {
                    let [r, g, b] = c.map(f32::from);
                    sky.colors[i * 2 + j] = [r, g, b, 0.0];
                }
            }
            queue.write_buffer(&self.sky_buf, 0, bytemuck::bytes_of(&sky));
        }

        // Matrices de los objetos, una por plaza alineada: las del mundo y detrás las de encima.
        let todos: Vec<&Draw> = frame.draws.iter().chain(frame.encima).collect();
        let count = todos.len().max(1) as u64;
        if count * self.object_stride > self.object_buf.size() {
            let (buf, group) = Self::object_buffer(
                device,
                &self.object_layout,
                self.object_stride,
                count.next_power_of_two(),
            );
            self.object_buf = buf;
            self.object_group = group;
        }
        let mut objects = vec![0u8; (count * self.object_stride) as usize];
        for (i, d) in todos.iter().enumerate() {
            let at = i * self.object_stride as usize;
            objects[at..at + 64].copy_from_slice(bytemuck::bytes_of(&d.model.to_cols_array()));
        }
        queue.write_buffer(&self.object_buf, 0, &objects);

        // El fondo es un relleno (`isbg`): 5 bits por canal, sin tramar.
        let [r, g, b] = frame.clear.map(|c| self.tramado.truncar(c));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("mundo"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mundo"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if franja.k == 0 {
                            wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 })
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            rect_de(&mut pass, rect);
            if frame.sky.is_some() {
                pass.set_pipeline(&self.sky);
                pass.set_bind_group(0, &self.sky_group, &[]);
                pass.draw(0..3, 0..1);
            }
            pass.set_bind_group(0, &self.frame_group, &[]);
            self.draw_list(&mut pass, frame.draws, 0);
        }
        // Lo de encima, en otra pasada sobre el mismo color y con la profundidad limpia: queda delante
        // de todo el mundo y se ordena solo entre sí, como la tabla de orden propia del arma.
        if !frame.encima.is_empty() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mundo: encima"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            rect_de(&mut pass, rect);
            pass.set_bind_group(0, &self.frame_group, &[]);
            self.draw_list(&mut pass, frame.encima, frame.draws.len());
        }
        queue.submit([encoder.finish()]);
    }

    /// Dibuja `draws` (cuyas matrices empiezan en la plaza `first`): todo lo opaco y luego lo
    /// semitransparente, un modo de mezcla cada vez.
    fn draw_list(&self, pass: &mut wgpu::RenderPass<'_>, draws: &[Draw], first: usize) {
        // Opaco: todas las caras (las semitransparentes dejan aquí sus téxeles sin STP).
        pass.set_pipeline(&self.opaque);
        for (i, d) in draws.iter().enumerate() {
            let mesh = &self.meshes[d.mesh.0];
            let Some(buf) = &mesh.buffer else { continue };
            let all = 0..mesh.ranges[4].end;
            if all.is_empty() {
                continue;
            }
            let plaza = (first + i) as u64 * self.object_stride;
            pass.set_bind_group(1, &self.object_group, &[plaza as u32]);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(all, 0..1);
        }
        // Las líneas, opacas.
        pass.set_pipeline(&self.alambre);
        for (i, d) in draws.iter().enumerate() {
            let mesh = &self.meshes[d.mesh.0];
            let Some(buf) = &mesh.buffer else { continue };
            let range = mesh.ranges[LINEAS].clone();
            if range.is_empty() {
                continue;
            }
            let plaza = (first + i) as u64 * self.object_stride;
            pass.set_bind_group(1, &self.object_group, &[plaza as u32]);
            pass.set_vertex_buffer(0, buf.slice(..));
            pass.draw(range, 0..1);
        }
        // Semitransparente, un modo cada vez.
        for (modo, pipeline) in self.blend.iter().enumerate() {
            pass.set_pipeline(pipeline);
            for (i, d) in draws.iter().enumerate() {
                let mesh = &self.meshes[d.mesh.0];
                let Some(buf) = &mesh.buffer else { continue };
                let range = mesh.ranges[modo + 1].clone();
                if range.is_empty() {
                    continue;
                }
                let plaza = (first + i) as u64 * self.object_stride;
                pass.set_bind_group(1, &self.object_group, &[plaza as u32]);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(range, 0..1);
            }
        }
    }
}
