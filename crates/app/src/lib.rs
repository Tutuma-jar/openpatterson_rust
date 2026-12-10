//! La aplicación. En la fase 0, un triángulo que gira con la lógica a paso fijo y el dibujo interpolado.

use platform::{App, Options, Window};
use render::Renderer;

/// Unidades de ángulo por vuelta, como en la PS1 (4096 = 360°).
const ANGLE_ONE: u32 = 4096;

/// Giro por paso de lógica: una vuelta cada 128 pasos (≈ 4,3 s).
const SPIN_PER_TICK: u32 = 32;

/// Estado de la demo. El ángulo es entero y solo cambia en los pasos de lógica: el dibujo interpola
/// entre el ángulo del paso anterior y el del actual.
pub struct Demo {
    window: Window,
    renderer: Renderer,
    prev_angle: u32,
    angle: u32,
}

impl Demo {
    /// Ángulo para dibujar, en radianes, interpolado `alpha` entre el paso anterior y el actual.
    fn draw_angle(&self, alpha: f32) -> f32 {
        let delta = self.angle.wrapping_sub(self.prev_angle) % ANGLE_ONE;
        let units = self.prev_angle as f32 + delta as f32 * alpha;
        units * std::f32::consts::TAU / ANGLE_ONE as f32
    }
}

impl App for Demo {
    async fn create(window: Window) -> Self {
        let (w, h) = window.size();
        let renderer = match Renderer::new(window.clone(), w, h).await {
            Ok(r) => r,
            Err(e) => panic!("{e}"),
        };
        Self {
            window,
            renderer,
            prev_angle: 0,
            angle: 0,
        }
    }

    fn tick(&mut self, _input: &platform::Input) {
        self.prev_angle = self.angle;
        self.angle = (self.angle + SPIN_PER_TICK) % ANGLE_ONE;
    }

    fn frame(&mut self, alpha: f32) {
        let angle = self.draw_angle(alpha);
        self.window.pre_present_notify();
        self.renderer.render(angle);
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.renderer.resize(width, height);
    }
}

/// Punto de entrada común a escritorio y web.
pub fn run() {
    platform::run::<Demo>(Options::from_env("openpatterson"));
}
