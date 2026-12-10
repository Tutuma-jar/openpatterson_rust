//! Multijugador: el protocolo y la lógica del servidor y del cliente, sin red ni reloj (la conexión es
//! de `platform`, y el ritmo, de quien los usa). Así se prueban en memoria y compilan para la web.
//!
//! El modelo es **lockstep con un servidor que ordena los comandos**: la simulación es determinista,
//! así que basta con que todos los equipos den los mismos pasos con los mismos comandos. El servidor
//! no simula ni necesita el disco: en cada paso toma un comando de cada jugador, se lo reparte a todos
//! y lo guarda; la partida entera es una [`sim::Grabacion`]. Quien entra con la partida empezada la
//! recibe y se pone al día reproduciéndola. Cada cierto tiempo los clientes mandan la huella de su
//! estado y el servidor avisa si alguna no coincide.

pub mod cliente;
pub mod protocolo;
pub mod servidor;

pub use cliente::Cliente;
pub use servidor::{Config, Id, Salida, Servidor, Suceso};

use sim::Comando;

/// Une el comando `b` al `a` que le precede, para que cuenten los dos en un solo paso: las acciones de
/// los dos (una pulsación corta no se pierde), los ejes de `b` y los giros del ratón sumados.
pub fn unir(a: Comando, b: Comando) -> Comando {
    Comando {
        acciones: a.acciones | b.acciones,
        guinada: a.guinada.wrapping_add(b.guinada),
        cabeceo: a.cabeceo.saturating_add(b.cabeceo),
        ..b
    }
}

/// El comando que se repite cuando un jugador no ha mandado el suyo a tiempo: lo que mantiene, sin los
/// giros del ratón (que ya contaron).
pub fn repetido(c: Comando) -> Comando {
    Comando {
        guinada: 0,
        cabeceo: 0,
        ..c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::accion;

    #[test]
    fn unir_suma_giros_y_acciones() {
        let a = Comando {
            acciones: accion::SALTAR,
            andar: 127,
            guinada: 10,
            cabeceo: i32::MAX - 1,
            ..Default::default()
        };
        let b = Comando {
            acciones: accion::AGACHARSE,
            lateral: -127,
            guinada: -3,
            cabeceo: 5,
            ..Default::default()
        };
        let u = unir(a, b);
        assert_eq!(u.acciones, accion::SALTAR | accion::AGACHARSE);
        assert_eq!((u.andar, u.lateral), (0, -127));
        assert_eq!((u.guinada, u.cabeceo), (7, i32::MAX));
        let r = repetido(u);
        assert_eq!((r.guinada, r.cabeceo, r.lateral), (0, 0, -127));
    }
}
