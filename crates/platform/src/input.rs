//! Entrada de teclado, ratón y mando, acumulada entre pasos de lógica.
//!
//! La plataforma recoge los eventos según llegan y la aplicación los lee una vez por paso de lógica
//! ([`crate::App::tick`]). Las pulsaciones y el movimiento del ratón se acumulan hasta el siguiente paso:
//! si en un fotograma no hay ningún paso, no se pierden.

use std::collections::HashSet;

use crate::mando::Mando;

pub use winit::event::MouseButton;
pub use winit::keyboard::KeyCode as Key;

/// Estado de la entrada visto por un paso de lógica.
#[derive(Debug, Default, Clone)]
pub struct Input {
    held: HashSet<Key>,
    pressed: HashSet<Key>,
    buttons: HashSet<MouseButton>,
    clicked: HashSet<MouseButton>,
    mouse: (f64, f64),
    focused: bool,
    /// La ventana perdió el foco desde el paso anterior.
    desenfocada: bool,
    mando: Option<Mando>,
    /// Los botones del mando que se pulsaron desde el paso anterior.
    mando_pulsados: u16,
}

impl Input {
    /// La tecla está pulsada (tecla física, independiente de la distribución del teclado), o se pulsó
    /// y se soltó desde el paso anterior: una pulsación corta cuenta al menos un paso.
    pub fn held(&self, key: Key) -> bool {
        self.held.contains(&key) || self.pressed.contains(&key)
    }

    /// La tecla se pulsó desde el paso anterior.
    pub fn pressed(&self, key: Key) -> bool {
        self.pressed.contains(&key)
    }

    /// El botón del ratón está pulsado.
    pub fn button(&self, button: MouseButton) -> bool {
        self.buttons.contains(&button)
    }

    /// El botón del ratón se pulsó desde el paso anterior.
    pub fn clicked(&self, button: MouseButton) -> bool {
        self.clicked.contains(&button)
    }

    /// Movimiento relativo del ratón desde el paso anterior, en unidades del sistema (≈ píxeles).
    pub fn mouse_delta(&self) -> (f64, f64) {
        self.mouse
    }

    /// El primer mando conectado, en su última lectura.
    pub fn mando(&self) -> Option<&Mando> {
        self.mando.as_ref()
    }

    /// Algún botón de `mascara` ([`crate::mando::boton`]) del mando está pulsado, o se pulsó y se
    /// soltó desde el paso anterior.
    pub fn boton_mando(&self, mascara: u16) -> bool {
        (self.mando.map_or(0, |m| m.botones) | self.mando_pulsados) & mascara != 0
    }

    /// Algún botón de `mascara` del mando se pulsó desde el paso anterior.
    pub fn pulsado_mando(&self, mascara: u16) -> bool {
        self.mando_pulsados & mascara != 0
    }

    /// La ventana tiene el foco del teclado.
    pub fn focused(&self) -> bool {
        self.focused
    }

    /// La ventana perdió el foco desde el paso anterior (cambio de ventana, minimizada, pestaña
    /// oculta).
    pub fn desenfocada(&self) -> bool {
        self.desenfocada
    }

    pub(crate) fn key(&mut self, key: Key, down: bool, repeat: bool) {
        if down {
            if !repeat {
                self.pressed.insert(key);
            }
            self.held.insert(key);
        } else {
            self.held.remove(&key);
        }
    }

    pub(crate) fn mouse_button(&mut self, button: MouseButton, down: bool) {
        if down {
            self.clicked.insert(button);
            self.buttons.insert(button);
        } else {
            self.buttons.remove(&button);
        }
    }

    pub(crate) fn mouse_motion(&mut self, dx: f64, dy: f64) {
        self.mouse.0 += dx;
        self.mouse.1 += dy;
    }

    /// Una lectura del mando: los botones que no estaban en la anterior cuentan como pulsados.
    pub(crate) fn leer_mando(&mut self, mando: Option<Mando>) {
        let antes = self.mando.map_or(0, |m| m.botones);
        if let Some(m) = &mando {
            self.mando_pulsados |= m.botones & !antes;
        }
        self.mando = mando;
    }

    pub(crate) fn focus(&mut self, focused: bool) {
        self.desenfocada |= self.focused && !focused;
        self.focused = focused;
        if !focused {
            // Sin foco no llegan las sueltas: se dan todas por soltadas.
            self.held.clear();
            self.pressed.clear();
            self.buttons.clear();
            self.clicked.clear();
        }
    }

    /// Fin de un paso: se olvidan las pulsaciones y el movimiento ya entregados.
    pub(crate) fn consumed(&mut self) {
        self.pressed.clear();
        self.clicked.clear();
        self.mouse = (0.0, 0.0);
        self.mando_pulsados = 0;
        self.desenfocada = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulsacion_dura_un_paso() {
        let mut i = Input::default();
        i.key(Key::KeyW, true, false);
        assert!(i.pressed(Key::KeyW) && i.held(Key::KeyW));
        i.consumed();
        assert!(!i.pressed(Key::KeyW) && i.held(Key::KeyW));
        i.key(Key::KeyW, true, true);
        assert!(
            !i.pressed(Key::KeyW),
            "la repetición no es una pulsación nueva"
        );
        i.key(Key::KeyW, false, false);
        assert!(!i.held(Key::KeyW));
    }

    #[test]
    fn pulsacion_corta_cuenta_un_paso() {
        let mut i = Input::default();
        i.key(Key::KeyW, true, false);
        i.key(Key::KeyW, false, false);
        assert!(i.held(Key::KeyW));
        i.consumed();
        assert!(!i.held(Key::KeyW));
    }

    #[test]
    fn raton_se_acumula_hasta_el_paso() {
        let mut i = Input::default();
        i.mouse_motion(2.0, -1.0);
        i.mouse_motion(3.0, 4.0);
        assert_eq!(i.mouse_delta(), (5.0, 3.0));
        i.consumed();
        assert_eq!(i.mouse_delta(), (0.0, 0.0));
    }

    #[test]
    fn el_mando_cuenta_las_pulsaciones_cortas() {
        use crate::mando::boton;
        let mut i = Input::default();
        let m = |botones| {
            Some(Mando {
                botones,
                ejes: [0.0; 4],
            })
        };
        i.leer_mando(m(boton::CRUZ));
        i.leer_mando(m(0));
        assert!(i.pulsado_mando(boton::CRUZ) && i.boton_mando(boton::CRUZ));
        i.consumed();
        assert!(!i.boton_mando(boton::CRUZ));
        i.leer_mando(m(boton::CRUZ | boton::START));
        i.consumed();
        i.leer_mando(m(boton::CRUZ | boton::START));
        assert!(!i.pulsado_mando(boton::CRUZ) && i.boton_mando(boton::START));
    }

    #[test]
    fn perder_el_foco_suelta_todo() {
        let mut i = Input::default();
        i.key(Key::ShiftLeft, true, false);
        i.mouse_button(MouseButton::Left, true);
        assert!(!i.desenfocada(), "sin haber tenido el foco no lo pierde");
        i.focus(true);
        i.focus(false);
        assert!(!i.held(Key::ShiftLeft) && !i.button(MouseButton::Left));
        assert!(i.desenfocada());
        i.consumed();
        assert!(!i.desenfocada());
    }
}
