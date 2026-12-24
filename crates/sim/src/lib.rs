//! Núcleo determinista de la simulación: punto fijo como el original, sin coma flotante, sin reloj
//! y sin depender del orden de tablas hash. Las mismas entradas dan el mismo resultado en escritorio
//! y en el navegador.

pub mod acople;
pub mod alarma;
pub mod anim;
pub mod arma_fija;
pub mod armas;
pub mod bot;
pub mod camara;
pub mod cielo;
pub mod colores;
pub mod comando;
pub mod cuerpo;
pub mod enemigo;
pub mod entidad;
pub mod escenario;
pub mod estadisticas;
pub mod fijo;
pub mod giro;
pub mod grabacion;
pub mod gte;
pub mod guion;
pub mod hash;
pub mod jugador;
pub mod mando;
pub mod mundo;
pub mod objetos;
pub mod paredes;
pub mod partida;
pub mod proyectil;
pub mod rand;
pub mod rayo;
pub mod recogible;
pub mod sonido;
pub mod suelo;
pub mod trig;
pub mod v2;

pub use comando::{Comando, accion};
pub use escenario::Escenario;
pub use grabacion::{Arranque, Grabacion, OpcionesPartida, Traza};
pub use jugador::{Inicio, Jugador};
pub use mando::OpcionesMando;
pub use mundo::Mundo;
