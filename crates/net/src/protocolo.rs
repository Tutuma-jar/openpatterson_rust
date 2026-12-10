//! Los mensajes entre cliente y servidor, en `postcard`. Cada mensaje va en un mensaje binario de la
//! conexión (WebSocket), así que no hace falta delimitarlos.

use serde::{Deserialize, Serialize};
use sim::{Comando, Grabacion};

/// Versión del protocolo. Sube cuando cambian los mensajes.
pub const PROTOCOLO: u32 = 2;

/// Cada cuántos pasos manda el cliente la huella de su estado.
pub const PASOS_POR_HUELLA: u32 = 30;

/// Del cliente al servidor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlServidor {
    /// Lo primero que se manda: las versiones del protocolo y de la simulación
    /// ([`sim::grabacion::VERSION`]). Con otra simulación, los mundos se separarían.
    Hola { protocolo: u32, simulacion: u32 },
    /// El comando de un paso del jugador, numerado desde 1.
    Comando { numero: u32, comando: Comando },
    /// La huella del mundo tras el paso `paso`.
    Huella { paso: u32, huella: u64 },
}

/// Del servidor al cliente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlCliente {
    /// La plaza del jugador y la partida hasta ahora: el arranque y los comandos de cada paso.
    Bienvenida { jugador: u8, grabacion: Grabacion },
    /// Los comandos del paso siguiente, uno por plaza, y el número del último comando propio que ha
    /// entrado (0 si ninguno).
    Paso {
        comandos: Vec<Comando>,
        confirmado: u32,
    },
    /// Las huellas de dos jugadores no coinciden tras el paso `paso`: los mundos se han separado.
    Desincronia { paso: u32 },
    /// No se puede jugar (otra versión, partida llena…); el servidor cierra después.
    Rechazo { motivo: String },
}

/// Los bytes de un mensaje.
pub fn codificar<T: Serialize>(m: &T) -> Vec<u8> {
    postcard::to_allocvec(m).expect("serializar en memoria no falla")
}

/// Un mensaje de sus bytes.
pub fn decodificar<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, String> {
    postcard::from_bytes(bytes).map_err(|e| format!("mensaje dañado: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::Arranque;

    #[test]
    fn ida_y_vuelta() {
        let m = AlCliente::Bienvenida {
            jugador: 2,
            grabacion: Grabacion {
                comandos: vec![vec![Comando::default(); 3]],
                ..Grabacion::new(Arranque {
                    nivel: "1_1".into(),
                    semilla: 1,
                    jugadores: 1,
                    ..Default::default()
                })
            },
        };
        assert_eq!(decodificar::<AlCliente>(&codificar(&m)), Ok(m));
        assert!(decodificar::<AlServidor>(&[0xFF, 0xFF]).is_err());
    }
}
