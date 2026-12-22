//! De quién es cada mando en la pantalla partida. En la consola, el del puerto 1 es del jugador 1 y el del
//! 2, del 2 (`PadRead`, level/pad.c:150); aquí el jugador 1 tiene además el teclado y el ratón, así que
//! con un solo mando es del 2. En la shell, eso vale en las pantallas de dos jugadores y del mando del 2; en las
//! demás, un solo mando es del 1.

use platform::Input;
use platform::mando::PLAZAS;

/// La plaza del mando de cada jugador, que la conserva aunque se desconecte: el que vuelve a enchufarse
/// es el suyo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reparto {
    plazas: [Option<usize>; 2],
    /// Los que se han quedado sin su mando (`g_PadModeReset`, `g_PadModeReset2`). A quien nunca lo ha
    /// tenido no le falta: el original no sigue sin los dos, pero aquí se puede jugar sin ellos.
    faltan: [bool; 2],
    /// El jugador 1 se ha quedado sin mando y la pausa aún no se ha abierto por eso.
    aviso: bool,
}

impl Reparto {
    /// Un paso con las plazas que tienen un mando conectado.
    pub fn paso(&mut self, conectadas: [bool; PLAZAS]) {
        let libre =
            |p: &[Option<usize>; 2]| (0..PLAZAS).find(|&k| conectadas[k] && !p.contains(&Some(k)));
        // Los dos a la vez, en su orden; de uno en uno, primero el del jugador 2.
        let orden = if self.plazas == [None; 2] && conectadas == [true; PLAZAS] {
            [0, 1]
        } else {
            [1, 0]
        };
        for j in orden {
            if self.plazas[j].is_none() {
                self.plazas[j] = libre(&self.plazas);
            }
        }
        let faltan = self.plazas.map(|p| p.is_some_and(|p| !conectadas[p]));
        self.aviso = faltan[0] && (self.aviso || !self.faltan[0]);
        self.faltan = faltan;
    }

    /// Un paso en la shell, que no espera a nadie: quien se queda sin su mando lo pierde. Con `del_segundo` (la
    /// pantalla pide al jugador 2), un único mando es suyo; si no, es del primero. Devuelve la plaza de cada uno, que
    /// sigue en el nivel.
    pub fn paso_shell(
        &mut self,
        conectadas: [bool; PLAZAS],
        del_segundo: bool,
    ) -> [Option<usize>; 2] {
        self.paso(conectadas);
        if !del_segundo || self.faltan != [false; 2] {
            *self = Self::default();
            self.paso(conectadas);
        }
        match [self.plaza(0), self.plaza(1)] {
            [None, uno] if !del_segundo => [uno, None],
            p => p,
        }
    }

    /// La plaza del mando del jugador `j`, si está conectado.
    pub fn plaza(&self, j: usize) -> Option<usize> {
        self.plazas[j].filter(|_| !self.faltan[j])
    }

    /// A quién le falta su mando.
    pub fn faltan(&self) -> [bool; 2] {
        self.faltan
    }

    /// Quién abre la pausa por la desconexión: el jugador 2, mientras le falte; el 1, que puede seguir con
    /// el teclado, una vez cada vez que se queda sin él.
    pub fn abren(&self) -> [bool; 2] {
        [self.aviso, self.faltan[1]]
    }

    /// La pausa se ha abierto: el jugador 1 ya está avisado.
    pub fn abierta(&mut self) {
        self.aviso = false;
    }
}

/// La plaza del mando de cada jugador de este equipo: la de su reparto en la pantalla partida (`dos`) o, con
/// uno solo, la del primer mando conectado.
pub fn plazas(dos: Option<&Reparto>, input: &Input) -> [Option<usize>; 2] {
    match dos {
        Some(r) => [r.plaza(0), r.plaza(1)],
        None => [Some(input.primera_plaza()), None],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plazas(r: &Reparto) -> [Option<usize>; 2] {
        [r.plaza(0), r.plaza(1)]
    }

    /// En la partida a dos manda el reparto, también con los mandos cruzados; con uno solo, el primero conectado.
    #[test]
    fn las_plazas_son_las_del_reparto() {
        use platform::mando::Mando;
        let input = |conectadas: [bool; PLAZAS]| {
            let mut i = Input::default();
            i.leer_mandos(conectadas.map(|c| {
                c.then_some(Mando {
                    botones: 0,
                    ejes: [0.0; 4],
                })
            }));
            i
        };
        // El del jugador 2, enchufado antes, en la plaza 0; el del 1, en la 1.
        let mut r = Reparto::default();
        r.paso([true, false]);
        r.paso([true, true]);
        let i = input([true, true]);
        assert_eq!(super::plazas(Some(&r), &i), [Some(1), Some(0)]);
        assert_eq!(super::plazas(None, &i), [Some(0), None]);
        assert_eq!(super::plazas(None, &input([false, true])), [Some(1), None]);
        // Sin su mando, el de los demás no pasa a ser el suyo.
        r.paso([true, false]);
        assert_eq!(
            super::plazas(Some(&r), &input([true, false])),
            [None, Some(0)]
        );
    }

    /// En la shell, un único mando es del primero salvo donde se pide al segundo; con dos, cada uno el suyo, y nadie
    /// cambia de mando dentro de las pantallas de dos. Quien se queda sin él no abre luego la pausa del nivel.
    #[test]
    fn las_plazas_de_la_shell() {
        let mut r = Reparto::default();
        assert_eq!(r.paso_shell([false; 2], false), [None; 2]);
        for (conectadas, plaza) in [([true, false], 0), ([false, true], 1)] {
            assert_eq!(r.paso_shell(conectadas, false), [Some(plaza), None]);
            assert_eq!(r.paso_shell(conectadas, true), [None, Some(plaza)]);
        }
        // El segundo mando llega en el título: cada uno el de su puerto.
        assert_eq!(r.paso_shell([true, false], false), [Some(0), None]);
        assert_eq!(r.paso_shell([true; 2], false), [Some(0), Some(1)]);
        assert_eq!(r.paso_shell([true; 2], true), [Some(0), Some(1)]);
        // El segundo se queda sin él: el que hay pasa a ser el suyo; al volver, del primero.
        assert_eq!(r.paso_shell([true, false], true), [None, Some(0)]);
        assert_eq!((r.faltan(), r.abren()), ([false; 2], [false; 2]));
        assert_eq!(r.paso_shell([true; 2], true), [Some(1), Some(0)]);
        // Lo mismo sigue en el nivel.
        r.paso([true; 2]);
        assert_eq!(plazas(&r), [Some(1), Some(0)]);
    }

    #[test]
    fn cada_uno_con_su_mando() {
        let mut r = Reparto::default();
        r.paso([false; 2]);
        assert_eq!((plazas(&r), r.abren()), ([None; 2], [false; 2]));
        r.paso([true; 2]);
        assert_eq!(plazas(&r), [Some(0), Some(1)]);
    }

    #[test]
    fn con_uno_solo_es_del_segundo() {
        for (conectadas, plaza) in [([true, false], 0), ([false, true], 1)] {
            let mut r = Reparto::default();
            r.paso(conectadas);
            assert_eq!(plazas(&r), [None, Some(plaza)]);
            assert_eq!(r.faltan(), [false; 2]);
            // El que llega después es del primero, y nadie cambia de mando.
            r.paso([true; 2]);
            assert_eq!(plazas(&r), [Some(1 - plaza), Some(plaza)]);
        }
    }

    #[test]
    fn la_desconexion_abre_la_pausa() {
        let mut r = Reparto::default();
        r.paso([true; 2]);
        // El del 2: mientras falte. El 1 no se queda sin el suyo.
        r.paso([true, false]);
        assert_eq!((plazas(&r), r.abren()), ([Some(0), None], [false, true]));
        r.abierta();
        r.paso([true, false]);
        assert_eq!(r.abren(), [false, true]);
        r.paso([true; 2]);
        assert_eq!((plazas(&r), r.abren()), ([Some(0), Some(1)], [false; 2]));
        // El del 1: una vez, aunque tarde en poder abrirse.
        r.paso([false, true]);
        r.paso([false, true]);
        assert_eq!((r.faltan(), r.abren()), ([true, false], [true, false]));
        r.abierta();
        r.paso([false, true]);
        assert_eq!((r.faltan(), r.abren()), ([true, false], [false; 2]));
        r.paso([true; 2]);
        r.paso([false, true]);
        assert_eq!(r.abren(), [true, false]);
    }
}
