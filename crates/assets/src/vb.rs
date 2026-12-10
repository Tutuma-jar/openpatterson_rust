//! Música de un nivel (`m<m>_<l>.vb` y `m<m>_<l>a.vb`, solo ambiente).
//!
//! ADPCM de la SPU en crudo, sin cabecera, en una sola voz (mono) que suena a tono 0x800: 22 050 Hz.
//! El juego la lee del CD a tramos de 20 sectores y la toca en bucle; las marcas de fin y repetición
//! las pone al subir cada tramo, no están en el archivo (decomp: `Music_Start` 0x8008A838,
//! `docs/motor/sonido.md`, «La música»).

use crate::adpcm;

/// Frecuencia de muestreo: tono 0x800 de 0x1000 = 44 100 Hz.
pub const SAMPLE_RATE: u32 = 22050;

/// Decodifica la pista completa a PCM mono de 16 bits.
pub fn decode(data: &[u8]) -> Vec<i16> {
    adpcm::decode(data, false)
}
