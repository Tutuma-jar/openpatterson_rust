//! Capa de plataforma: ventana, bucle principal, tiempo, registro y red.
//!
//! Es lo único que conoce winit y las diferencias entre escritorio y navegador. La aplicación implementa
//! [`App`] y la plataforma la llama: pasos de lógica a ritmo fijo ([`time::FixedStep`]) y un dibujo por
//! fotograma de pantalla.

pub mod almacen;
pub mod audio;
pub mod input;
pub mod log;
pub mod mando;
pub mod red;
pub mod time;
#[cfg(target_arch = "wasm32")]
pub mod web;
mod window;

use std::future::Future;
use std::time::Duration;

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::PhysicalKey;
use winit::window::WindowId;

pub use crate::input::{Input, Key, MouseButton};
use crate::time::{FixedStep, Instant};
pub use crate::window::Window;

/// Id del `<canvas>` de la página web donde se dibuja.
pub const CANVAS_ID: &str = "openpatterson";

/// La aplicación que corre la plataforma.
pub trait App: Sized + 'static {
    /// Crea la aplicación con la ventana ya abierta. Es asíncrona porque en el navegador la GPU se pide
    /// de forma asíncrona.
    fn create(window: Window) -> impl Future<Output = Self> + 'static;
    /// Un paso de lógica (ritmo fijo, [`time::TICKS_PER_SECOND`]) con la entrada acumulada desde el
    /// paso anterior.
    fn tick(&mut self, input: &Input);
    /// Dibuja un fotograma. `alpha` es la fracción del paso siguiente ya transcurrida, para interpolar.
    fn frame(&mut self, alpha: f32);
    /// La zona de dibujo cambió de tamaño (píxeles físicos, puede ser 0).
    fn resize(&mut self, width: u32, height: u32);
}

/// Opciones de arranque.
#[derive(Debug, Clone)]
pub struct Options {
    pub title: String,
    /// Escritorio: abrir la ventana sin activarla y fuera de la pantalla, para no quitar el foco (pruebas).
    /// Se sigue dibujando con normalidad.
    pub background: bool,
    /// Salir solo al cabo de este tiempo (pruebas).
    pub exit_after: Option<Duration>,
}

impl Options {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            background: false,
            exit_after: None,
        }
    }

    /// Lee las opciones de [`arg`] y del entorno: `--background` (o `OPENPATTERSON_BACKGROUND=1`) y
    /// `--exit-after <segundos>`. En web no hay ninguna.
    pub fn from_env(title: impl Into<String>) -> Self {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut opts = Self::new(title);
        #[cfg(not(target_arch = "wasm32"))]
        {
            opts.background = arg("background").is_some()
                || std::env::var("OPENPATTERSON_BACKGROUND").is_ok_and(|v| v == "1");
            opts.exit_after = arg("exit-after")
                .and_then(|s| s.parse::<f64>().ok())
                .map(Duration::from_secs_f64);
        }
        opts
    }
}

/// Un parámetro de arranque: en escritorio, `--nombre valor` en la línea de órdenes (`Some("")` si va
/// sin valor); en web, `?nombre=valor` en la dirección de la página.
pub fn arg(name: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let flag = format!("--{name}");
        let mut args = std::env::args().skip(1).skip_while(|a| *a != flag);
        args.next()?;
        Some(
            args.next()
                .filter(|v| !v.starts_with("--"))
                .unwrap_or_default(),
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        web::url_param(name)
    }
}

/// Arranca el bucle principal. En escritorio no vuelve hasta que se cierra la ventana; en web vuelve en
/// seguida y el navegador sigue llamando al bucle.
pub fn run<A: App>(options: Options) {
    log::init();
    let event_loop = EventLoop::<Ready>::with_user_event()
        .build()
        .expect("no se pudo crear el bucle de eventos");
    let runner = Runner::<A>::new(options, event_loop.create_proxy());

    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut runner = runner;
        if let Err(e) = event_loop.run_app(&mut runner) {
            ::log::error!("el bucle de eventos terminó con error: {e}");
        }
    }

    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        event_loop.spawn_app(runner);
    }
}

/// Aviso de que la aplicación ya está creada (web: la creación es asíncrona).
struct Ready;

/// Cuenta de pasos y fotogramas para el registro.
struct Stats {
    since: Instant,
    ticks: u32,
    frames: u32,
}

const STATS_EVERY: Duration = Duration::from_secs(5);

/// Si pasa este tiempo sin peticiones de dibujo (ventana tapada; en web, página oculta, que no llama a
/// `requestAnimationFrame`), la lógica sigue sola sin dibujar: en red, el resto de la partida no espera.
/// Sin red, la aplicación abre la pausa al perder el foco ([`Input::desenfocada`]).
const SIN_DIBUJO: Duration = Duration::from_millis(250);

struct Runner<A: App> {
    options: Options,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    proxy: EventLoopProxy<Ready>,
    window: Option<Window>,
    app: Option<A>,
    #[cfg(target_arch = "wasm32")]
    pending: std::rc::Rc<std::cell::RefCell<Option<A>>>,
    clock: FixedStep,
    input: Input,
    mandos: mando::Mandos,
    last: Option<Instant>,
    /// La última petición de dibujo.
    dibujo: Instant,
    started: Instant,
    stats: Stats,
    exiting: bool,
}

impl<A: App> Runner<A> {
    fn new(options: Options, proxy: EventLoopProxy<Ready>) -> Self {
        let now = Instant::now();
        Self {
            options,
            proxy,
            window: None,
            app: None,
            #[cfg(target_arch = "wasm32")]
            pending: Default::default(),
            clock: FixedStep::new(),
            input: Input::default(),
            mandos: mando::Mandos::new(),
            last: None,
            dibujo: now,
            started: now,
            stats: Stats {
                since: now,
                ticks: 0,
                frames: 0,
            },
            exiting: false,
        }
    }

    fn window_attributes(&self) -> winit::window::WindowAttributes {
        let attrs = winit::window::Window::default_attributes().with_title(&self.options.title);

        #[cfg(not(target_arch = "wasm32"))]
        let attrs = attrs
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0))
            .with_active(!self.options.background);
        #[cfg(not(target_arch = "wasm32"))]
        let attrs = if self.options.background {
            attrs.with_position(winit::dpi::PhysicalPosition::new(-8000, -8000))
        } else {
            attrs
        };

        #[cfg(target_arch = "wasm32")]
        let attrs = {
            use wasm_bindgen::JsCast;
            use winit::platform::web::WindowAttributesExtWebSys;
            let canvas = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id(CANVAS_ID))
                .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok());
            match canvas {
                Some(canvas) => attrs.with_canvas(Some(canvas)),
                None => attrs.with_append(true),
            }
        };

        attrs
    }

    /// La aplicación ya existe: empieza a contar el tiempo.
    fn on_ready(&mut self, app: A) {
        let mut app = app;
        if let Some(window) = &self.window {
            let (w, h) = window.size();
            app.resize(w, h);
            window.request_redraw();
        }
        self.app = Some(app);
        let now = Instant::now();
        self.last = Some(now);
        self.started = now;
        self.stats.since = now;
        ::log::info!("en marcha: lógica a {:.3} pasos/s", time::TICKS_PER_SECOND);
    }

    fn minimized(&self) -> bool {
        self.window
            .as_ref()
            .and_then(|w| w.0.is_minimized())
            .unwrap_or(false)
    }

    /// Un fotograma: los pasos de lógica que toquen y, si `dibujar`, un dibujo.
    fn frame(&mut self, event_loop: &ActiveEventLoop, dibujar: bool) {
        let draw = dibujar
            && !self.minimized()
            && self
                .window
                .as_ref()
                .is_some_and(|w| matches!(w.size(), (w, h) if w > 0 && h > 0));
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let now = Instant::now();
        let elapsed = self.last.map_or(Duration::ZERO, |last| now - last);
        self.last = Some(now);

        let steps = self.clock.advance(elapsed);
        self.input.leer_mandos(self.mandos.leer());
        for _ in 0..steps.count {
            app.tick(&self.input);
            self.input.consumed();
        }
        self.mandos.vibrar();
        self.stats.ticks += steps.count;

        if draw {
            app.frame(steps.alpha);
            self.stats.frames += 1;
        }

        let since = now - self.stats.since;
        if since >= STATS_EVERY {
            let secs = since.as_secs_f64();
            ::log::info!(
                "pasos/s: {:.2}, fotogramas/s: {:.1}",
                f64::from(self.stats.ticks) / secs,
                f64::from(self.stats.frames) / secs
            );
            self.stats = Stats {
                since: now,
                ticks: 0,
                frames: 0,
            };
        }

        if !self.exiting
            && self
                .options
                .exit_after
                .is_some_and(|limit| now - self.started >= limit)
        {
            self.exiting = true;
            ::log::info!("--exit-after: salida");
            event_loop.exit();
        }
    }
}

impl<A: App> ApplicationHandler<Ready> for Runner<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = self.window_attributes();
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Window::new(w),
            Err(e) => {
                ::log::error!("no se pudo abrir la ventana: {e}");
                event_loop.exit();
                return;
            }
        };
        self.window = Some(window.clone());

        #[cfg(not(target_arch = "wasm32"))]
        {
            let app = pollster::block_on(A::create(window));
            self.on_ready(app);
        }

        #[cfg(target_arch = "wasm32")]
        {
            let slot = self.pending.clone();
            let proxy = self.proxy.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let app = A::create(window).await;
                *slot.borrow_mut() = Some(app);
                let _ = proxy.send_event(Ready);
            });
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: Ready) {
        #[cfg(target_arch = "wasm32")]
        {
            let app = self.pending.borrow_mut().take();
            if let Some(app) = app {
                self.on_ready(app);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(app) = self.app.as_mut() {
                    app.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                self.dibujo = Instant::now();
                self.frame(event_loop, true);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    self.input
                        .key(key, event.state == ElementState::Pressed, event.repeat);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.input
                    .mouse_button(button, state == ElementState::Pressed);
            }
            WindowEvent::Focused(focused) => {
                self.input.focus(focused);
                if let (false, Some(window)) = (focused, &self.window) {
                    window.set_grab(false);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event {
            self.input.mouse_motion(delta.0, delta.1);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.is_none() {
            return;
        }
        let parada = Instant::now().saturating_duration_since(self.dibujo) >= SIN_DIBUJO;
        if self.minimized() || parada {
            // Minimizada, tapada u oculta no llegan peticiones de dibujo: la lógica sigue a su ritmo
            // sin dibujar.
            self.frame(event_loop, false);
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + time::TICK));
        } else {
            // Se vuelve a mirar al cabo de un rato por si dejan de llegar.
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + SIN_DIBUJO));
        }
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}
