//! Núcleo determinista de la simulación: punto fijo como el original, sin coma flotante, sin reloj
//! y sin depender del orden de tablas hash. Las mismas entradas dan el mismo resultado en escritorio
//! y en el navegador.

pub mod colores;
pub mod comando;
pub mod entidad;
pub mod fijo;
pub mod grabacion;
pub mod hash;
pub mod mundo;
pub mod rand;
pub mod trig;

pub use comando::{Comando, accion};
pub use grabacion::{Arranque, Grabacion, Traza};
pub use mundo::{Inicio, Mundo};
