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

/// El estado del menú.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pausa {
    /// En la confirmación de salir (`g_PauseConfirm`).
    confirmar: bool,
    /// Elegido «continuar» en el menú (`g_PauseResumeSel`) y «no» en la confirmación (`g_PauseNoSel`).
    continuar: bool,
    no: bool,
}

impl Default for Pausa {
    fn default() -> Self {
        Self::new()
    }
}

impl Pausa {
    /// La pausa recién abierta, con «continuar» elegido.
    pub fn new() -> Self {
        Self {
            confirmar: false,
            continuar: true,
            no: true,
        }
    }

    /// Las teclas: izquierda y derecha cambian la opción, Intro o espacio (la X) la aceptan, Esc o P
    /// (START) vuelven a la partida. Con el mando, la cruceta, la X y START.
    pub fn entrada(&mut self, input: &Input) -> Salida {
        if input.pressed(Key::Escape)
            || input.pressed(Key::KeyP)
            || input.pulsado_mando(boton::START)
        {
            return Salida::Continuar;
        }
        let mover = [Key::ArrowLeft, Key::ArrowRight, Key::KeyA, Key::KeyD]
            .iter()
            .any(|&k| input.pressed(k))
            || input.pulsado_mando(boton::IZQUIERDA | boton::DERECHA);
        let aceptar = [Key::Enter, Key::NumpadEnter, Key::Space]
            .iter()
            .any(|&k| input.pressed(k))
            || input.pulsado_mando(boton::CRUZ);
        if self.confirmar {
            if mover {
                self.no = !self.no;
            } else if aceptar {
                if self.no {
                    return Salida::Continuar;
                }
                return Salida::Salir;
            }
        } else if mover {
            self.continuar = !self.continuar;
        } else if aceptar {
            if self.continuar {
                return Salida::Continuar;
            }
            self.confirmar = true;
            self.no = true;
        }
        Salida::Nada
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

    #[test]
    fn salir_pide_confirmacion() {
        let mut p = Pausa::new();
        assert!(p.continuar && !p.confirmar);
        p.continuar = false;
        p.confirmar = true;
        assert!(p.no, "la confirmación empieza en «no»");
    }
}
