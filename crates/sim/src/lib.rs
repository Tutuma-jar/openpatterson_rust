//! Núcleo determinista de la simulación: punto fijo como el original, sin coma flotante, sin reloj
//! y sin depender del orden de tablas hash. Las mismas entradas dan el mismo resultado en escritorio
//! y en el navegador.

pub mod fijo;
pub mod hash;
pub mod rand;
pub mod trig;
