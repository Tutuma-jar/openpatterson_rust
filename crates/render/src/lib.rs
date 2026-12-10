//! Renderer wgpu.
//!
//! Fase 0: dispositivo, superficie y un triángulo de prueba que gira. El mismo pipeline se puede dibujar
//! sobre una textura sin ventana ([`render_offscreen`]) para las pruebas automáticas.

mod triangle;

use std::fmt;

use triangle::Triangle;

/// Color de fondo (lineal; en sRGB, casi negro).
const CLEAR: wgpu::Color = wgpu::Color {
    r: 0.004,
    g: 0.004,
    b: 0.005,
    a: 1.0,
};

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

/// Renderer sobre una ventana.
pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    /// Formato con el que se dibuja en la superficie: siempre sRGB (ver [`Renderer::new`]).
    view_format: wgpu::TextureFormat,
    triangle: Triangle,
}

impl Renderer {
    /// Crea el renderer sobre una ventana de `width` × `height` píxeles físicos.
    pub async fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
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
            .find(|f| f.remove_srgb_suffix() != *f)
            .unwrap_or(caps.formats[0]);
        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .ok_or_else(|| RenderError::Surface("el adaptador no admite esta superficie".into()))?;
        config.format = format;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        // WebGPU no ofrece superficies sRGB: se dibuja con una vista sRGB de la superficie lineal para que
        // los colores salgan iguales en escritorio y en el navegador.
        let view_format = format.add_srgb_suffix();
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

        let triangle = Triangle::new(&device, view_format);
        Ok(Self {
            surface,
            device,
            queue,
            config,
            view_format,
            triangle,
        })
    }

    /// La ventana cambió de tamaño. Con tamaño 0 (minimizada) no se toca la superficie.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Dibuja un fotograma con el triángulo girado `angle` radianes. Devuelve `false` si este fotograma
    /// se ha saltado (ventana tapada, superficie reconfigurada…).
    pub fn render(&mut self, angle: f32) -> bool {
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                self.surface.configure(&self.device, &self.config);
                frame
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return false,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.view_format),
            ..Default::default()
        });
        let aspect = self.config.width as f32 / self.config.height as f32;
        self.triangle
            .draw(&self.device, &self.queue, &view, angle, aspect);
        self.queue.present(frame);
        true
    }
}

/// Dibuja el triángulo sobre una textura sin ventana de `width` × `height` y devuelve los píxeles en
/// RGBA8 sRGB, fila a fila. `width` tiene que ser múltiplo de 64.
pub async fn render_offscreen(width: u32, height: u32, angle: f32) -> Result<Vec<u8>, RenderError> {
    assert!(width % 64 == 0, "el ancho tiene que ser múltiplo de 64");
    let instance = instance();
    let (_adapter, device, queue) = device(&instance, None).await?;

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let triangle = Triangle::new(&device, format);
    triangle.draw(&device, &queue, &view, angle, width as f32 / height as f32);

    let bytes_per_row = width * 4;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("offscreen readback"),
        size: u64::from(bytes_per_row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    queue.submit([encoder.finish()]);

    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| {
        if let Err(e) = r {
            log::error!("no se pudo leer la textura: {e}");
        }
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| RenderError::Device(e.to_string()))?;
    let pixels = slice
        .get_mapped_range()
        .map_err(|e| RenderError::Device(e.to_string()))?
        .to_vec();
    buffer.unmap();
    Ok(pixels)
}
