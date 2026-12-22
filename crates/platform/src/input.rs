//! Entrada de teclado, ratón y mando, acumulada entre pasos de lógica.
//!
//! La plataforma recoge los eventos según llegan y la aplicación los lee una vez por paso de lógica
//! ([`crate::App::tick`]). Las pulsaciones y el movimiento del ratón se acumulan hasta el siguiente paso:
//! si en un fotograma no hay ningún paso, no se pierden.

use std::collections::HashSet;

use crate::mando::{Mando, PLAZAS};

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
    /// El mando de cada plaza ([`crate::mando`]).
    mandos: [Option<Mando>; PLAZAS],
    /// Los botones de cada mando que se pulsaron desde el paso anterior.
    mando_pulsados: [u16; PLAZAS],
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

    /// La plaza del primer mando conectado (la 0 si no hay ninguno).
    pub fn primera_plaza(&self) -> usize {
        self.mandos.iter().position(Option::is_some).unwrap_or(0)
    }

    /// El primer mando conectado, en su última lectura.
    pub fn mando(&self) -> Option<&Mando> {
        self.mando_de(self.primera_plaza())
    }

    /// Algún botón de `mascara` ([`crate::mando::boton`]) del primer mando está pulsado, o se pulsó y se
    /// soltó desde el paso anterior.
    pub fn boton_mando(&self, mascara: u16) -> bool {
        self.boton_mando_de(self.primera_plaza(), mascara)
    }

    /// Algún botón de `mascara` del primer mando se pulsó desde el paso anterior.
    pub fn pulsado_mando(&self, mascara: u16) -> bool {
        self.pulsado_mando_de(self.primera_plaza(), mascara)
    }

    /// El mando de la plaza `k`, en su última lectura; ninguno si no hay o si `k` no es una plaza.
    pub fn mando_de(&self, k: usize) -> Option<&Mando> {
        self.mandos.get(k)?.as_ref()
    }

    /// [`Self::boton_mando`] del mando de la plaza `k`.
    pub fn boton_mando_de(&self, k: usize, mascara: u16) -> bool {
        self.mando_de(k).is_some_and(|m| m.botones & mascara != 0)
            || self.pulsado_mando_de(k, mascara)
    }

    /// [`Self::pulsado_mando`] del mando de la plaza `k`.
    pub fn pulsado_mando_de(&self, k: usize, mascara: u16) -> bool {
        self.mando_pulsados.get(k).is_some_and(|p| p & mascara != 0)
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

    /// Una lectura de los mandos: los botones de cada uno que no estaban en la anterior cuentan como
    /// pulsados.
    pub fn leer_mandos(&mut self, mandos: [Option<Mando>; PLAZAS]) {
        for (k, m) in mandos.iter().enumerate() {
            let antes = self.mandos[k].map_or(0, |m| m.botones);
            if let Some(m) = m {
                self.mando_pulsados[k] |= m.botones & !antes;
            }
        }
        self.mandos = mandos;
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
        self.mando_pulsados = [0; PLAZAS];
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
            let m = Mando {
                botones,
                ejes: [0.0; 4],
            };
            [Some(m), None]
        };
        i.leer_mandos(m(boton::CRUZ));
        i.leer_mandos(m(0));
        assert!(i.pulsado_mando(boton::CRUZ) && i.boton_mando(boton::CRUZ));
        i.consumed();
        assert!(!i.boton_mando(boton::CRUZ));
        i.leer_mandos(m(boton::CRUZ | boton::START));
        i.consumed();
        i.leer_mandos(m(boton::CRUZ | boton::START));
        assert!(!i.pulsado_mando(boton::CRUZ) && i.boton_mando(boton::START));
    }

    #[test]
    fn cada_mando_lleva_sus_botones() {
        use crate::mando::boton;
        let mut i = Input::default();
        let m = |botones| {
            Some(Mando {
                botones,
                ejes: [0.0; 4],
            })
        };
        i.leer_mandos([m(boton::CRUZ), m(boton::START)]);
        assert!(i.pulsado_mando_de(0, boton::CRUZ) && !i.pulsado_mando_de(0, boton::START));
        assert!(i.pulsado_mando_de(1, boton::START) && !i.pulsado_mando_de(1, boton::CRUZ));
        assert!(i.boton_mando(boton::CRUZ) && !i.boton_mando(boton::START));
        assert!(!i.boton_mando_de(2, u16::MAX));
        i.consumed();
        // Sin el de la primera plaza, el primero es el de la segunda.
        i.leer_mandos([None, m(boton::START | boton::CIRCULO)]);
        assert_eq!(i.primera_plaza(), 1);
        assert!(i.pulsado_mando(boton::CIRCULO) && !i.pulsado_mando(boton::START));
        assert!(i.mando_de(0).is_none());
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
