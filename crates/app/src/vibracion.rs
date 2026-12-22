//! La vibración del mando: lo que pide la simulación (`PadSetVibration`) con la cuenta de `PadRead`.

use platform::mando::PLAZAS;
use sim::jugador::Vibracion;

/// El estado de la vibración del mando propio (`g_PadVib`, `g_PadVibTime`, `g_PadVibDecay`).
#[derive(Debug, Default)]
pub struct Vibrador {
    pequeno: bool,
    grande: u8,
    pasos: u8,
    bajada: u8,
}

impl Vibrador {
    /// Una petición de este paso (`PadSetVibration`, con la intensidad del nivel a 3: tal cual).
    pub fn pedir(&mut self, v: Vibracion) {
        self.pequeno = v.pequeno;
        self.grande = v.grande;
        self.pasos = v.pasos;
        self.bajada = (1u8 << v.bits.min(7)) - 1;
    }

    /// Un paso de `PadRead`: al acabar el tiempo se apaga; si no, el grande baja a la mitad según su
    /// patrón. Devuelve los motores que quedan.
    pub fn paso(&mut self) -> (bool, u8) {
        if self.pasos == 0 {
            self.pequeno = false;
            self.grande = 0;
        } else {
            self.pasos -= 1;
            if self.pasos & self.bajada != 0 {
                self.grande >>= 1;
            }
        }
        (self.pequeno, self.grande)
    }
}

/// La vibración de los jugadores de este equipo.
#[derive(Debug)]
pub struct Vibradores {
    de: [Vibrador; 2],
    /// La opción de vibración de cada uno (`p1Vibration`, `p2Vibration`, la de la pantalla de control): sin
    /// ella el mando no vibra (`PadRead` deja `g_PadVibOn` en 0).
    pub encendida: [bool; 2],
}

impl Default for Vibradores {
    fn default() -> Self {
        Self {
            de: Default::default(),
            encendida: [true; 2],
        }
    }
}

impl Vibradores {
    /// Una petición del jugador `k` de este equipo.
    pub fn pedir(&mut self, k: usize, v: Vibracion) {
        if self.encendida[k] {
            self.de[k].pedir(v);
        }
    }

    /// Un paso de los dos (`PadRead`: la cuenta, cada paso) y los motores del mando de cada plaza, con la
    /// que tiene cada jugador.
    pub fn paso(&mut self, plazas: [Option<usize>; 2]) -> [(bool, u8); PLAZAS] {
        let mut motores = [(false, 0); PLAZAS];
        for (v, p) in self.de.iter_mut().zip(plazas) {
            let m = v.paso();
            if let Some(p) = p {
                motores[p] = m;
            }
        }
        motores
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada jugador hace vibrar el mando de su plaza, si tiene la opción puesta.
    #[test]
    fn vibra_el_mando_de_cada_uno() {
        let golpe = Vibracion {
            pequeno: true,
            grande: 0x64,
            pasos: 9,
            bits: 0,
        };
        let (nada, si) = ((false, 0), (true, 0x64));
        let mut v = Vibradores::default();
        v.pedir(1, golpe);
        assert_eq!(v.paso([Some(0), Some(1)]), [nada, si]);
        assert_eq!(v.paso([Some(1), Some(0)]), [si, nada]);
        assert_eq!(v.paso([Some(0), None]), [nada; 2]);
        v.pedir(0, golpe);
        assert_eq!(v.paso([Some(0), Some(1)]), [si; 2]);
        let mut v = Vibradores {
            encendida: [false, true],
            ..Vibradores::default()
        };
        v.pedir(0, golpe);
        assert_eq!(v.paso([Some(0), Some(1)]), [nada; 2]);
    }

    #[test]
    fn la_explosion_baja_a_la_mitad_cada_dos_pasos() {
        let mut v = Vibrador::default();
        v.pedir(Vibracion {
            pequeno: false,
            grande: 0x80,
            pasos: 4,
            bits: 1,
        });
        let g: Vec<u8> = (0..6).map(|_| v.paso().1).collect();
        assert_eq!(g, [0x40, 0x40, 0x20, 0x20, 0, 0]);
    }

    #[test]
    fn el_disparo_dura_sus_pasos() {
        let mut v = Vibrador::default();
        v.pedir(Vibracion {
            pequeno: true,
            grande: 0x64,
            pasos: 2,
            bits: 0,
        });
        let m: Vec<_> = (0..3).map(|_| v.paso()).collect();
        assert_eq!(m, [(true, 0x64), (true, 0x64), (false, 0)]);
    }
}
