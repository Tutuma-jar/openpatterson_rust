//! La aplicación. De momento, la ventana con el fondo del renderer; el visor de niveles llega después.

use platform::{App, Input, Options, Window};
use render::{Camera, Frame, Renderer};

pub struct Demo {
    window: Window,
    renderer: Renderer,
    camera: Camera,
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
            camera: Camera::default(),
        }
    }

    fn tick(&mut self, _input: &Input) {}

    fn frame(&mut self, _alpha: f32) {
        self.window.pre_present_notify();
        self.renderer.render(&Frame {
            camera: &self.camera,
            clear: [8, 8, 10],
            fog: None,
            anim_colors: None,
            draws: &[],
        });
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.renderer.resize(width, height);
    }
}

/// Punto de entrada común a escritorio y web.
pub fn run() {
    platform::run::<Demo>(Options::from_env("openpatterson"));
}
