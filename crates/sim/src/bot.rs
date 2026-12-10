//! Comandos al azar para probar sin jugar a mano: las grabaciones de `replay generar` y los clientes
//! de red con `bot`. No es la IA del juego.

use crate::comando::{Comando, accion};
use crate::rand::Rand;

/// Un comando que se mantiene unos pasos: casi siempre avanzar, a veces de lado (con botón o con
/// stick), girando con los ejes o el ratón, y con alguna acción de vez en cuando (las que se pulsan
/// actúan una vez al empezar): a menudo disparando, y a veces apuntando, recargando o cambiando de
/// arma.
pub fn comando_al_azar(r: &mut Rand) -> Comando {
    let mut acciones = 0;
    for (a, probabilidad) in [
        (accion::SALTAR, 6),
        (accion::AGACHARSE, 15),
        (accion::SIGUIENTE_ANIMACION, 20),
        (accion::REINICIAR, 60),
        (accion::DISPARAR, 3),
        (accion::APUNTAR, 12),
        (accion::USAR, 30),
        (accion::ENFUNDAR, 25),
    ] {
        if r.hasta(probabilidad) == 0 {
            acciones |= a;
        }
    }
    let boton = |r: &mut Rand| [0, 127, -127][r.hasta(3) as usize];
    Comando {
        acciones,
        andar: if r.hasta(4) == 0 { 0 } else { 127 },
        lateral: if r.hasta(2) == 0 {
            boton(r)
        } else {
            r.con_signo(128) as i8 / 2
        },
        girar: if r.hasta(3) == 0 { boton(r) } else { 0 },
        mirar: if r.hasta(6) == 0 { boton(r) } else { 0 },
        guinada: r.con_signo(0x10_0000 * 24),
        cabeceo: r.con_signo(0x10_0000 * 4),
    }
}

/// Lo que cuesta mantener un comando: entre 5 y 44 pasos.
pub fn pasos_al_azar(r: &mut Rand) -> u32 {
    5 + r.rand() % 40
}

/// Un jugador que juega solo con [`comando_al_azar`].
#[derive(Debug, Clone)]
pub struct Bot {
    rand: Rand,
    actual: Comando,
    quedan: u32,
}

impl Bot {
    pub fn new(semilla: u32) -> Self {
        Self {
            rand: Rand::new(semilla),
            actual: Comando::default(),
            quedan: 0,
        }
    }

    /// El comando de este paso.
    pub fn comando(&mut self) -> Comando {
        if self.quedan == 0 {
            self.actual = comando_al_azar(&mut self.rand);
            self.quedan = pasos_al_azar(&mut self.rand);
        }
        self.quedan -= 1;
        self.actual
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mantiene_y_cambia() {
        let mut b = Bot::new(3);
        let cs: Vec<Comando> = (0..200).map(|_| b.comando()).collect();
        assert!(cs.windows(2).filter(|w| w[0] == w[1]).count() > 150);
        assert!(cs.windows(2).any(|w| w[0] != w[1]));
        let mut otro = Bot::new(3);
        assert!(cs.iter().all(|c| *c == otro.comando()));
    }
}
