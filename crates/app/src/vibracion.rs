//! La vibración del mando: lo que pide la simulación (`PadSetVibration`) con la cuenta de `PadRead`.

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

#[cfg(test)]
mod tests {
    use super::*;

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
