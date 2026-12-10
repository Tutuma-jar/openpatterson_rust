//! La ventana que la plataforma entrega a la aplicación.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use winit::window::CursorGrabMode;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

/// Ventana de la aplicación: en escritorio, una ventana del sistema; en web, el `<canvas>` de la página.
///
/// Se puede clonar (es un `Arc`) y da los manejadores de ventana que necesita el renderer para crear
/// su superficie, sin que el resto del código dependa de winit.
#[derive(Clone)]
pub struct Window(pub(crate) Arc<winit::window::Window>, Arc<AtomicBool>);

impl Window {
    pub(crate) fn new(window: winit::window::Window) -> Self {
        Self(Arc::new(window), Arc::new(AtomicBool::new(false)))
    }

    /// Captura el puntero: se oculta y el ratón solo da movimiento relativo (vista con el ratón). En web
    /// hay que pedirlo poco después de un clic o una tecla, y el navegador lo suelta con Esc.
    pub fn set_grab(&self, grab: bool) {
        let w = &self.0;
        let ok = if grab {
            w.set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined))
        } else {
            w.set_cursor_grab(CursorGrabMode::None)
        };
        match ok {
            Ok(()) => {
                w.set_cursor_visible(!grab);
                self.1.store(grab, Ordering::Relaxed);
            }
            Err(e) => ::log::warn!("no se pudo cambiar la captura del puntero: {e}"),
        }
    }

    /// El puntero está capturado.
    pub fn grabbed(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            // El navegador puede soltarlo por su cuenta (Esc): se pregunta al documento.
            web_sys::window()
                .and_then(|w| w.document())
                .is_some_and(|d| d.pointer_lock_element().is_some())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.1.load(Ordering::Relaxed)
        }
    }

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
