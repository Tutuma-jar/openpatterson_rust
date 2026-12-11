//! El menú de pausa de un jugador (`Pause_Update`, `docs/motor/hud.md` del decomp): el panel con los
//! objetivos, las bajas y continuar o salir, y la confirmación de salir. Vive en la aplicación: la
//! simulación no avanza mientras dura.

use assets::armas::{Pausa as T, Tables};
use platform::mando::boton;
use platform::{Input, Key};
use render::Prim2d;
use sim::Mundo;

/// Lo que pide el jugador en la pausa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Salida {
    /// Sigue en pausa.
    Nada,
    /// Vuelve a la partida.
    Continuar,
    /// Abandona la partida (`LVL_QUIT`).
    Salir,
}

/// Lo que el jugador ha tocado en un paso, para [`Pausa::paso`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Teclas {
    /// START (Esc o P) pulsado en este paso.
    pub start: bool,
    /// Izquierda o derecha pulsadas en este paso.
    pub mover: bool,
    /// La X (Intro o espacio) pulsada en este paso, y si sigue abajo.
    pub aceptar: bool,
    pub aceptar_abajo: bool,
}

impl Teclas {
    /// Las del teclado y el mando: izquierda y derecha (A, D o la cruceta), Intro o espacio (la X),
    /// Esc o P (START).
    pub fn leer(input: &Input) -> Self {
        let aceptar = [Key::Enter, Key::NumpadEnter, Key::Space];
        Self {
            start: input.pressed(Key::Escape)
                || input.pressed(Key::KeyP)
                || input.pulsado_mando(boton::START),
            mover: [Key::ArrowLeft, Key::ArrowRight, Key::KeyA, Key::KeyD]
                .iter()
                .any(|&k| input.pressed(k))
                || input.pulsado_mando(boton::IZQUIERDA | boton::DERECHA),
            aceptar: aceptar.iter().any(|&k| input.pressed(k)) || input.pulsado_mando(boton::CRUZ),
            aceptar_abajo: aceptar.iter().any(|&k| input.held(k)) || input.boton_mando(boton::CRUZ),
        }
    }
}

/// Lo que tarda START en valer para cerrar la pausa abierta con START (`g_PauseStartDelay`).
const ESPERA_START: u8 = 0xA;

/// El estado del menú.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pausa {
    /// En la confirmación de salir (`g_PauseConfirm`).
    confirmar: bool,
    /// Elegido «continuar» en el menú (`g_PauseResumeSel`) y «no» en la confirmación (`g_PauseNoSel`).
    continuar: bool,
    no: bool,
    /// La X se ha pulsado y se espera a que se suelte para actuar (`g_PauseKeyHeld`).
    sostenida: bool,
    /// START ya cierra la pausa (`g_PauseStartArmed`) y los pasos que lleva esperando
    /// (`g_PauseStartDelay`).
    armada: bool,
    espera: u8,
}

impl Default for Pausa {
    fn default() -> Self {
        Self::new()
    }
}

impl Pausa {
    /// La pausa recién abierta con START, con «continuar» elegido. La llamada a `Pause_Update` que la
    /// abre sigue con el menú y ya cuenta un paso de la espera de START.
    pub fn new() -> Self {
        Self {
            confirmar: false,
            continuar: true,
            no: true,
            sostenida: false,
            armada: false,
            espera: 1,
        }
    }

    /// Un paso con las teclas del teclado y el mando ([`Teclas::leer`]).
    pub fn entrada(&mut self, input: &Input) -> Salida {
        self.paso(Teclas::leer(input))
    }

    /// Un paso de `Pause_Update`: izquierda y derecha cambian la opción; la X actúa al soltarla
    /// (continuar, pedir la confirmación, o «sí» y «no» en ella); START vuelve a la partida, pero
    /// solo pasados [`ESPERA_START`] pasos desde que se abrió (la misma pulsación no la cierra).
    pub fn paso(&mut self, t: Teclas) -> Salida {
        if self.confirmar {
            if t.aceptar || self.sostenida {
                self.sostenida = true;
                if t.aceptar_abajo {
                    return Salida::Nada;
                }
                self.sostenida = false;
                if self.no {
                    return Salida::Continuar;
                }
                return Salida::Salir;
            }
            if t.mover {
                self.no = !self.no;
            } else if self.start_cierra(t.start) {
                return Salida::Continuar;
            }
            return Salida::Nada;
        }
        if t.mover {
            self.continuar = !self.continuar;
        } else if t.aceptar || self.sostenida {
            self.sostenida = true;
            if !t.aceptar_abajo {
                self.sostenida = false;
                if self.continuar {
                    return Salida::Continuar;
                }
                self.confirmar = true;
                self.no = true;
            }
        } else if self.start_cierra(t.start) {
            return Salida::Continuar;
        }
        Salida::Nada
    }

    /// La rama de START de `Pause_Update`: armada, cierra con START; si no, cuenta la espera.
    fn start_cierra(&mut self, start: bool) -> bool {
        if self.armada {
            return start;
        }
        if self.espera >= ESPERA_START {
            self.armada = true;
        }
        self.espera = self.espera.saturating_add(1);
        false
    }

    /// El panel (`Panel_Create(0, 0, 0x200, 0xF0, 1, 0x6D, 0x77, 0x52, 2, 0, 1)`): dos capas
    /// semitransparentes (mezcla 0) de toda la pantalla; el bisel queda fuera. `Panel_DrawAll` lo enlaza
    /// tras los textos y los objetos: queda encima del icono y debajo de lo demás.
    pub fn panel(&self) -> Vec<Prim2d> {
        (0..2)
            .map(|_| Prim2d::F4 {
                xy: [[0, 0], [512, 0], [0, 240], [512, 240]],
                color: [0x6D, 0x77, 0x52],
                blend: Some(0),
            })
            .collect()
    }

    /// Los textos del panel (`ShowMain`, `ShowConfirm`), encima de todo el HUD.
    pub fn textos(&self, mundo: &Mundo, tablas: &Tables) -> Vec<Prim2d> {
        let mut out = Vec::new();
        let t = |k: T| {
            tablas
                .pause_texts
                .get(k as usize)
                .cloned()
                .unwrap_or_default()
        };
        let mut textos: Vec<([i16; 2], String, [u8; 3])> = Vec::new();
        let elegido = [0x80, 0x40, 0x40];
        let otro = [0x3F; 3];
        let naranja = [0x80, 0x60, 0x14];
        if self.confirmar {
            textos.push(([0xE8, 0x44], t(T::Salir), naranja));
            textos.push(([0xB2, 0x66], t(T::Seguro), naranja));
            textos.push(([0x30, 0xBC], t(T::Ayuda), [0x5E; 3]));
            let (si, no) = if self.no {
                (otro, elegido)
            } else {
                (elegido, otro)
            };
            textos.push(([0x136, 0x88], t(T::Si), si));
            textos.push(([0xB2, 0x88], t(T::No), no));
        } else {
            textos.push(([0xDC, 0x1C], t(T::Pausado), [0x80, 0x80, 0]));
            textos.push(([0x94, 0x30], t(T::Objetivos), [0x80; 3]));
            textos.push(([0x64, 0x44], t(T::Bajas), [0x64; 3]));
            textos.push(([0x1A0, 0x44], mundo.estadisticas.bajas.to_string(), naranja));
            textos.push(([0x30, 0xBC], t(T::Ayuda), [0x5E; 3]));
            let (x, mut y) = (0x30, 0x58);
            for o in &mundo.guiones.objetivos {
                textos.push(([x, y], t(T::Casilla), naranja));
                if o.hecho {
                    textos.push(([x, y], t(T::Marca), [0x80, 0, 0]));
                }
                let s = usize::try_from(o.texto)
                    .ok()
                    .and_then(|k| tablas.script_texts.get(k))
                    .cloned()
                    .unwrap_or_default();
                textos.push(([x + 0x18, y], s, naranja));
                y += 0x10;
            }
            let (c, s) = if self.continuar {
                (elegido, otro)
            } else {
                (otro, elegido)
            };
            textos.push(([0x64, 0xD0], t(T::Continuar), c));
            textos.push(([0x184, 0xD0], t(T::Salir), s));
        }
        for (xy, s, color) in &textos {
            crate::hud::texto(&mut out, tablas, *xy, s, *color, false);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NADA: Teclas = Teclas {
        start: false,
        mover: false,
        aceptar: false,
        aceptar_abajo: false,
    };

    #[test]
    fn la_x_actua_al_soltarla() {
        let mut p = Pausa::new();
        let pulsa = Teclas {
            aceptar: true,
            aceptar_abajo: true,
            ..NADA
        };
        let abajo = Teclas {
            aceptar_abajo: true,
            ..NADA
        };
        assert_eq!(p.paso(pulsa), Salida::Nada);
        assert_eq!(p.paso(abajo), Salida::Nada);
        assert_eq!(p.paso(NADA), Salida::Continuar);
    }

    #[test]
    fn start_espera_diez_pasos() {
        let mut p = Pausa::new();
        let start = Teclas {
            start: true,
            ..NADA
        };
        // El paso que la abre cuenta uno; del 1 al 10, START no vale.
        for n in 1..=10 {
            assert_eq!(p.paso(start), Salida::Nada, "paso {n}");
        }
        assert_eq!(p.paso(start), Salida::Continuar);
    }

    #[test]
    fn salir_pide_confirmacion() {
        let mut p = Pausa::new();
        assert!(p.continuar && !p.confirmar);
        p.continuar = false;
        p.confirmar = true;
        assert!(p.no, "la confirmación empieza en «no»");
    }
}
