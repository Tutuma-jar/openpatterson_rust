//! Renderer wgpu.
//!
//! [`Gpu`] tiene el dispositivo, la VRAM y las mallas, y dibuja un [`Frame`] sobre cualquier textura:
//! [`Renderer`] lo hace sobre la ventana y [`Gpu::capture`] sobre una textura sin ventana (pruebas y
//! capturas). Se dibuja en un formato sin sRGB y se escriben los colores de la PS1 tal cual: la mezcla
//! semitransparente queda en el mismo espacio de color que en la consola.
//!
//! Encima del mundo va el HUD ([`hud`]): una lista de [`Prim2d`] por fotograma, que se pasa a
//! [`Renderer::render_with_hud`] o a [`Gpu::capture_with_hud`]. En la pantalla partida, cada jugador
//! tiene su [`Vista`], con su mundo y su HUD ([`Renderer::render_vistas`]).

mod camara;
pub mod cielo;
pub mod escena;
pub mod hud;
mod imagen;
mod mundo;
mod tramado;
mod vista;

use std::fmt;

pub use camara::{Camera, TAN_HALF_FOV_Y};
pub use glam;
pub use hud::{HudViewport, MULTIPLICA, Prim2d, Tex2d};
pub use mundo::{
    Draw, FACE_HANDS, FACE_LIT, FACE_MODEL, FACE_NO_ANIM, FACE_NO_FOG, FACE_SEMI, FACE_SKY,
    FACE_UNTEXTURED, Fog, Frame, LuzDinamica, MeshData, MeshId, Tri, TriTex, Vertex,
};
pub use tramado::Tramado;
pub use vista::{Rect, Vista};

use hud::Hud;
use mundo::{DEPTH_FORMAT, World};
use vista::Franja;

/// Error al iniciar el renderer.
#[derive(Debug)]
pub enum RenderError {
    Surface(String),
    Adapter(String),
    Device(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Surface(e) => write!(f, "no se pudo crear la superficie: {e}"),
            Self::Adapter(e) => write!(f, "no hay adaptador gráfico compatible: {e}"),
            Self::Device(e) => write!(f, "no se pudo abrir el dispositivo gráfico: {e}"),
        }
    }
}

impl std::error::Error for RenderError {}

fn instance() -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    // En el navegador, solo WebGPU (sin respaldo WebGL2).
    if cfg!(target_arch = "wasm32") {
        desc.backends = wgpu::Backends::BROWSER_WEBGPU;
    }
    wgpu::Instance::new(desc.with_env())
}

async fn device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), RenderError> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        })
        .await
        .map_err(|e| RenderError::Adapter(e.to_string()))?;
    let info = adapter.get_info();
    log::info!("adaptador: {} ({:?})", info.name, info.backend);

    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("openpatterson"),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        })
        .await
        .map_err(|e| RenderError::Device(e.to_string()))?;
    Ok((adapter, device, queue))
}

fn depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("profundidad"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

/// Una imagen leída de la GPU: RGBA8, fila a fila, sin relleno.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    /// Trama una imagen de 15 bits de color (téxeles pasados a 8 bits por canal) como la GPU una cara con esa textura
    /// y el color neutro, con un téxel por píxel de la pantalla: `téxel · 8` más la matriz, saturado y entre 8. Se nota
    /// lo que diga `tramado`; con [`Tramado::No`], la imagen no cambia.
    pub fn tramar(&mut self, tramado: Tramado) {
        let fuerza = tramado.fuerza();
        let ancho = self.width.max(1) as usize;
        for (i, p) in self.rgba.chunks_exact_mut(4).enumerate() {
            let d = TRAMA[i / ancho % 4][i % ancho % 4];
            for c in &mut p[..3] {
                let v = (i32::from(*c & 0xF8) + d).clamp(0, 255);
                let (sin, con) = (f32::from(*c), f32::from(tramado::a_5_bits(v as u8)));
                *c = (sin + (con - sin) * fuerza).round() as u8;
            }
        }
    }
}

/// La matriz de tramado de la GPU de la PS1 (la de `tramado.wgsl`): lo que se suma al color de 8 bits según la línea
/// y la columna, módulo 4.
pub const TRAMA: [[i32; 4]; 4] = [
    [-4, 0, -3, 1],
    [2, -2, 3, -1],
    [-3, 1, -4, 0],
    [3, -1, 2, -2],
];

/// El dispositivo gráfico con la VRAM, las mallas y los pipelines.
pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    tramado: Tramado,
    world: World,
    imagen: imagen::Imagen,
    hud: Hud,
}

impl Gpu {
    fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        tramado: Tramado,
    ) -> Self {
        let world = World::new(&device, format, tramado);
        let hud = Hud::new(&device, format, tramado, world.vram());
        let imagen = imagen::Imagen::new(&device, format);
        Self {
            device,
            queue,
            format,
            tramado,
            world,
            imagen,
            hud,
        }
    }

    /// Un dispositivo sin ventana, para dibujar con [`Gpu::capture`].
    pub async fn headless(tramado: Tramado) -> Result<Self, RenderError> {
        let instance = instance();
        let (_adapter, device, queue) = device(&instance, None).await?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        Ok(Self::new(device, queue, format, tramado))
    }

    /// El tramado con el que dibuja.
    pub fn tramado(&self) -> Tramado {
        self.tramado
    }

    /// Sube un rectángulo de la VRAM (`w` × `h` unidades de 16 bits, fila a fila). Lo que se sale de
    /// los 1024 × 512 se recorta.
    pub fn upload_vram(&self, x: u32, y: u32, w: u32, h: u32, data: &[u16]) {
        let cw = w.min(1024u32.saturating_sub(x));
        let ch = h.min(512u32.saturating_sub(y));
        if cw == w && ch == h {
            self.world.upload_vram(&self.queue, x, y, w, h, data);
        } else {
            let mut cut = Vec::with_capacity((cw * ch) as usize);
            for row in 0..ch as usize {
                let at = row * w as usize;
                cut.extend_from_slice(&data[at..at + cw as usize]);
            }
            self.world.upload_vram(&self.queue, x, y, cw, ch, &cut);
        }
    }

    /// La imagen a pantalla completa que se dibuja entre el mundo y el HUD (`None`, ninguna): un
    /// fotograma de vídeo o una pantalla fija, ajustada al área 4:3.
    pub fn set_image(&mut self, img: Option<&Image>) {
        self.imagen.poner(&self.device, &self.queue, img);
    }

    /// El mundo de cada vista, la imagen y luego el HUD de cada una. Las `vistas` se reparten la
    /// superficie en franjas iguales, de arriba abajo.
    fn draw(
        &mut self,
        target: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        size: (u32, u32),
        vistas: &[Vista],
    ) {
        let n = vistas.len() as u32;
        let (d, q) = (&self.device, &self.queue);
        for (k, v) in (0..).zip(vistas) {
            let franja = Franja { size, k, n };
            self.world.draw(d, q, target, depth, franja, v.frame);
        }
        self.imagen.draw(d, q, target, size);
        for (k, v) in (0..).zip(vistas) {
            let franja = Franja { size, k, n };
            self.hud.draw(d, q, target, franja, v.hud);
        }
    }

    pub fn create_mesh(&mut self, data: &MeshData) -> MeshId {
        self.world.create_mesh(&self.device, data)
    }

    /// Suelta una malla que ya no se va a dibujar.
    pub fn free_mesh(&mut self, id: MeshId) {
        self.world.free_mesh(id);
    }

    pub fn update_mesh(&mut self, id: MeshId, data: &MeshData) {
        self.world
            .update_mesh(&self.device, Some(&self.queue), id, data);
    }

    /// Dibuja `frame` sobre una textura de `width` × `height` sin ventana y devuelve la imagen.
    pub fn capture(&mut self, frame: &Frame, width: u32, height: u32) -> Image {
        self.capture_with_hud(frame, &[], width, height)
    }

    /// Como [`Gpu::capture`], con las primitivas del HUD encima.
    pub fn capture_with_hud(
        &mut self,
        frame: &Frame,
        hud: &[Prim2d],
        width: u32,
        height: u32,
    ) -> Image {
        self.capture_vistas(&[Vista { frame, hud }], width, height)
    }

    /// Como [`Gpu::capture_with_hud`], con la pantalla partida en `vistas`.
    pub fn capture_vistas(&mut self, vistas: &[Vista], width: u32, height: u32) -> Image {
        let (width, height) = (width.max(1), height.max(1));
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("captura"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = depth_view(&self.device, width, height);
        self.draw(&view, &depth, (width, height), vistas);

        let row = width * 4;
        let padded =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("captura: lectura"),
            size: u64::from(padded * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            texture.size(),
        );
        self.queue.submit([encoder.finish()]);

        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| {
            if let Err(e) = r {
                log::error!("no se pudo leer la textura: {e}");
            }
        });
        if let Err(e) = self.device.poll(wgpu::PollType::wait_indefinitely()) {
            log::error!("no se pudo esperar a la GPU: {e}");
        }
        let mut rgba = Vec::with_capacity((row * height) as usize);
        match slice.get_mapped_range() {
            Ok(data) => {
                for y in 0..height {
                    let at = (y * padded) as usize;
                    rgba.extend_from_slice(&data[at..at + row as usize]);
                }
            }
            Err(e) => {
                log::error!("no se pudo leer la textura: {e}");
                rgba.resize((row * height) as usize, 0);
            }
        }
        buffer.unmap();
        if matches!(self.format, wgpu::TextureFormat::Bgra8Unorm) {
            for p in rgba.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
        }
        Image {
            width,
            height,
            rgba,
        }
    }
}

/// Renderer sobre una ventana.
pub struct Renderer {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// Formato con el que se dibuja en la superficie: siempre sin sRGB (ver [`Renderer::new`]).
    view_format: wgpu::TextureFormat,
    depth: wgpu::TextureView,
    gpu: Gpu,
}

impl Renderer {
    /// Crea el renderer sobre una ventana de `width` × `height` píxeles físicos.
    pub async fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
        tramado: Tramado,
    ) -> Result<Self, RenderError> {
        let instance = instance();
        let surface = instance
            .create_surface(target)
            .map_err(|e| RenderError::Surface(e.to_string()))?;
        let (adapter, device, queue) = device(&instance, Some(&surface)).await?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f.remove_srgb_suffix(),
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .unwrap_or(caps.formats[0]);
        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .ok_or_else(|| RenderError::Surface("el adaptador no admite esta superficie".into()))?;
        config.format = format;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        // Los colores de la PS1 se escriben tal cual, sin conversión sRGB: en una superficie sRGB se
        // dibuja con una vista sin el sufijo.
        let view_format = format.remove_srgb_suffix();
        if view_format != format {
            config.view_formats = vec![view_format];
        }
        surface.configure(&device, &config);
        log::info!(
            "superficie: {}×{} {:?} (vista {:?})",
            config.width,
            config.height,
            format,
            view_format
        );

        let depth = depth_view(&device, config.width, config.height);
        let gpu = Gpu::new(device, queue, view_format, tramado);
        Ok(Self {
            surface,
            config,
            view_format,
            depth,
            gpu,
        })
    }

    pub fn gpu(&mut self) -> &mut Gpu {
        &mut self.gpu
    }

    /// Tamaño de la superficie en píxeles.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// La ventana cambió de tamaño. Con tamaño 0 (minimizada) no se toca la superficie.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.gpu.device, &self.config);
        self.depth = depth_view(&self.gpu.device, width, height);
    }

    /// Dibuja un fotograma. Devuelve `false` si se ha saltado (ventana tapada, superficie
    /// reconfigurada…).
    pub fn render(&mut self, frame: &Frame) -> bool {
        self.render_with_hud(frame, &[])
    }

    /// Como [`Renderer::render`], con las primitivas del HUD encima del mundo.
    pub fn render_with_hud(&mut self, frame: &Frame, hud: &[Prim2d]) -> bool {
        self.render_vistas(&[Vista { frame, hud }])
    }

    /// Como [`Renderer::render_with_hud`], con la ventana partida en `vistas`: franjas iguales, de
    /// arriba abajo.
    pub fn render_vistas(&mut self, vistas: &[Vista]) -> bool {
        let surface_frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                self.surface.configure(&self.gpu.device, &self.config);
                f
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.gpu.device, &self.config);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return false,
        };
        let view = surface_frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor {
                format: Some(self.view_format),
                ..Default::default()
            });
        let size = (self.config.width, self.config.height);
        self.gpu.draw(&view, &self.depth, size, vistas);
        self.gpu.queue.present(surface_frame);
        true
    }

    /// Un fotograma sin mundo: el fondo `clear`, la imagen si la hay ([`Gpu::set_image`]) y las
    /// primitivas 2D (menús, pantallas fijas, vídeos).
    pub fn render_2d(&mut self, clear: [u8; 3], prims: &[Prim2d]) -> bool {
        let camera = Camera::default();
        self.render_with_hud(&Frame::vacio(&camera, clear), prims)
    }

    /// Como [`Renderer::render_2d`], sin presentarlo: devuelve la imagen.
    pub fn capture_2d(&mut self, clear: [u8; 3], prims: &[Prim2d]) -> Image {
        let camera = Camera::default();
        self.capture_with_hud(&Frame::vacio(&camera, clear), prims)
    }

    /// Dibuja `frame` sin presentarlo y devuelve la imagen, al tamaño de la ventana.
    pub fn capture(&mut self, frame: &Frame) -> Image {
        self.capture_with_hud(frame, &[])
    }

    /// Como [`Renderer::capture`], con las primitivas del HUD encima.
    pub fn capture_with_hud(&mut self, frame: &Frame, hud: &[Prim2d]) -> Image {
        self.capture_vistas(&[Vista { frame, hud }])
    }

    /// Como [`Renderer::capture_with_hud`], con la pantalla partida en `vistas`.
    pub fn capture_vistas(&mut self, vistas: &[Vista]) -> Image {
        let (w, h) = self.size();
        self.gpu.capture_vistas(vistas, w, h)
    }
}
