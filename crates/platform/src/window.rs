//! La ventana que la plataforma entrega a la aplicación.

use std::sync::Arc;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

/// Ventana de la aplicación: en escritorio, una ventana del sistema; en web, el `<canvas>` de la página.
///
/// Se puede clonar (es un `Arc`) y da los manejadores de ventana que necesita el renderer para crear
/// su superficie, sin que el resto del código dependa de winit.
#[derive(Clone)]
pub struct Window(pub(crate) Arc<winit::window::Window>);

impl Window {
    /// Tamaño de la zona de dibujo en píxeles físicos.
    pub fn size(&self) -> (u32, u32) {
        let s = self.0.inner_size();
        (s.width, s.height)
    }

    /// Pide otro fotograma.
    pub(crate) fn request_redraw(&self) {
        self.0.request_redraw();
    }

    /// Avisa de que se va a presentar un fotograma (lo pide winit para sincronizar en algunas plataformas).
    pub fn pre_present_notify(&self) {
        self.0.pre_present_notify();
    }
}

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for Window {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.0.display_handle()
    }
}
