//! Audio XA ADPCM de los sectores Form 2 de un `.STR`.
//!
//! Formato del hardware (lector de CD de la PlayStation, CD-ROM XA), no del juego. Cada sector trae
//! 18 grupos de sonido de 128 bytes (y 20 de relleno). Un grupo empieza por 16 bytes de parámetros
//! (los bytes 4 a 11 son los de las unidades 0 a 7; los demás, copias) y sigue con 28 palabras de
//! 4 bytes. Con 4 bits hay 8 unidades de sonido de 28 muestras: la muestra `j` de la unidad `u` es el
//! nibble `u & 1` (bajo primero) del byte `16 + 4·j + u/2`. Con 8 bits hay 4 unidades y la muestra es
//! el byte `16 + 4·j + u`. Cada parámetro lleva el desplazamiento (bits 0–3) y el filtro (bits 4–5,
//! de 0 a 3); la muestra es la diferencia escalada más la predicción con las dos anteriores del canal.
//! En estéreo, las unidades pares son el canal izquierdo y las impares el derecho.
//!
//! El byte de codificación de la subcabecera dice los canales (bits 0–1), la frecuencia (bits 2–3:
//! 37 800 o 18 900 Hz), los bits por muestra (bits 4–5) y el énfasis (bit 6, que no se aplica).

use crate::Error;

/// Bytes de un grupo de sonido.
pub const GROUP: usize = 128;
/// Grupos de sonido en un sector Form 2.
pub const SECTOR_GROUPS: usize = 18;
/// Muestras de una unidad de sonido.
pub const UNIT_SAMPLES: usize = 28;

/// Coeficientes de los filtros 0 a 3, en sesenta y cuatroavos.
const FILTERS: [(i32, i32); 4] = [(0, 0), (60, 0), (115, -52), (98, -55)];

/// Codificación del audio, del byte 3 de la subcabecera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coding {
    pub stereo: bool,
    /// Muestras por segundo y canal.
    pub rate: u32,
    /// Bits por muestra: 4 u 8.
    pub bits: u8,
}

impl Coding {
    /// Lee el byte de codificación; los valores reservados son error.
    pub fn from_byte(b: u8) -> Result<Coding, String> {
        let stereo = match b & 3 {
            0 => false,
            1 => true,
            _ => return Err(format!("canales reservados en la codificación 0x{b:02X}")),
        };
        let rate = match (b >> 2) & 3 {
            0 => 37800,
            1 => 18900,
            _ => return Err(format!("frecuencia reservada en la codificación 0x{b:02X}")),
        };
        let bits = match (b >> 4) & 3 {
            0 => 4,
            1 => 8,
            _ => return Err(format!("bits reservados en la codificación 0x{b:02X}")),
        };
        Ok(Coding { stereo, rate, bits })
    }

    pub fn channels(self) -> u16 {
        if self.stereo { 2 } else { 1 }
    }

    /// Unidades de sonido por grupo.
    fn units(self) -> usize {
        if self.bits == 4 { 8 } else { 4 }
    }
}

/// Audio decodificado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pcm {
    pub channels: u16,
    /// Muestras por segundo y canal.
    pub rate: u32,
    /// Muestras intercaladas (izquierda, derecha… en estéreo).
    pub samples: Vec<i16>,
}

/// Estado de un canal: las dos últimas muestras.
#[derive(Debug, Default, Clone, Copy)]
struct Channel {
    old: i32,
    older: i32,
}

impl Channel {
    /// Decodifica una unidad de sonido. `sample(j)` da la muestra `j` ya alineada a 16 bits.
    fn unit(&mut self, param: u8, sample: impl Fn(usize) -> i32, out: &mut [i16; UNIT_SAMPLES]) {
        // Como en la SPU, los desplazamientos de 13 a 15 se comportan como 9.
        let shift = match param & 0xF {
            s @ 0..=12 => s,
            _ => 9,
        } as u32;
        let (f0, f1) = FILTERS[((param >> 4) & 3) as usize];
        for (j, s) in out.iter_mut().enumerate() {
            let v = ((sample(j) >> shift) + ((self.old * f0 + self.older * f1 + 32) >> 6))
                .clamp(-32768, 32767);
            self.older = self.old;
            self.old = v;
            *s = v as i16;
        }
    }
}

/// Decodifica grupos de sonido seguidos (múltiplo de 128 bytes) a PCM intercalado. El estado de
/// cada canal sigue de un grupo al siguiente.
pub fn decode(data: &[u8], coding: Coding) -> Result<Pcm, Error> {
    let mut d = Decoder::new(coding);
    let mut samples = Vec::with_capacity(data.len() / GROUP * coding.units() * UNIT_SAMPLES);
    d.feed(data, &mut samples)?;
    Ok(Pcm {
        channels: coding.channels(),
        rate: coding.rate,
        samples,
    })
}

/// Un decodificador que sigue de un trozo al siguiente (los sectores de un vídeo según llegan).
#[derive(Debug, Clone)]
pub struct Decoder {
    pub coding: Coding,
    chans: [Channel; 2],
}

impl Decoder {
    pub fn new(coding: Coding) -> Self {
        Self {
            coding,
            chans: [Channel::default(); 2],
        }
    }

    /// Decodifica grupos de sonido seguidos (múltiplo de 128 bytes) y añade las muestras, intercaladas,
    /// a `samples`.
    pub fn feed(&mut self, data: &[u8], samples: &mut Vec<i16>) -> Result<(), Error> {
        if data.len() % GROUP != 0 {
            return Err(Error::bad(
                data.len() - data.len() % GROUP,
                "grupo de sonido incompleto",
            ));
        }
        let coding = self.coding;
        let units = coding.units();
        let chans = &mut self.chans;
        let mut buf = [[0i16; UNIT_SAMPLES]; 2];
        for group in data.chunks_exact(GROUP) {
            let mut u = 0;
            while u < units {
                let step = if coding.stereo { 2 } else { 1 };
                for c in 0..step {
                    let unit = u + c;
                    let param = group[4 + unit];
                    if coding.bits == 4 {
                        let sample = |j: usize| {
                            let byte = group[16 + 4 * j + unit / 2];
                            let nib = if unit % 2 == 0 { byte & 0xF } else { byte >> 4 };
                            ((nib as i16) << 12) as i32
                        };
                        chans[c].unit(param, sample, &mut buf[c]);
                    } else {
                        let sample = |j: usize| (group[16 + 4 * j + unit] as i8 as i32) << 8;
                        chans[c].unit(param, sample, &mut buf[c]);
                    }
                }
                if coding.stereo {
                    for j in 0..UNIT_SAMPLES {
                        samples.push(buf[0][j]);
                        samples.push(buf[1][j]);
                    }
                } else {
                    samples.extend_from_slice(&buf[0]);
                }
                u += step;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONO4: Coding = Coding {
        stereo: false,
        rate: 37800,
        bits: 4,
    };

    #[test]
    fn codificacion() {
        assert_eq!(
            Coding::from_byte(0x01).unwrap(),
            Coding {
                stereo: true,
                rate: 37800,
                bits: 4
            }
        );
        let c = Coding::from_byte(0x14).unwrap();
        assert_eq!((c.stereo, c.rate, c.bits), (false, 18900, 8));
        assert!(Coding::from_byte(0x02).is_err());
        assert!(Coding::from_byte(0x20).is_err());
    }

    #[test]
    fn grupo_mono_sin_filtro() {
        // Desplazamiento 12 y filtro 0: el nibble con signo es la muestra.
        let mut g = [0u8; GROUP];
        for p in &mut g[..16] {
            *p = 12;
        }
        g[16] = 0xF1; // unidad 0: 1; unidad 1: -1
        g[20] = 0x07; // unidad 0, muestra 1: 7
        g[17] = 0x80; // unidad 3, muestra 0: -8
        let pcm = decode(&g, MONO4).unwrap();
        assert_eq!((pcm.channels, pcm.rate), (1, 37800));
        assert_eq!(pcm.samples.len(), 8 * UNIT_SAMPLES);
        assert_eq!(&pcm.samples[..3], &[1, 7, 0]);
        assert_eq!(pcm.samples[UNIT_SAMPLES], -1);
        assert_eq!(pcm.samples[3 * UNIT_SAMPLES], -8);
    }

    #[test]
    fn grupo_estereo_con_filtro() {
        // Unidad 0 (izquierda): desplazamiento 0 y filtro 1; nibble 1 vale 4096 y después
        // la predicción conserva 60/64. Unidad 1 (derecha): todo ceros.
        let mut g = [0u8; GROUP];
        g[4] = 0x10;
        g[16] = 0x01;
        let st = Coding {
            stereo: true,
            ..MONO4
        };
        let pcm = decode(&g, st).unwrap();
        assert_eq!(pcm.channels, 2);
        assert_eq!(pcm.samples.len(), 8 * UNIT_SAMPLES);
        assert_eq!(
            &pcm.samples[..4],
            &[4096, 0, ((4096 * 60 + 32) >> 6) as i16, 0]
        );
    }

    #[test]
    fn grupo_de_8_bits() {
        let mut g = [0u8; GROUP];
        g[4..8].fill(8); // desplazamiento 8: el byte con signo es la muestra
        g[16] = 0x80; // unidad 0, muestra 0: -128
        g[16 + 4 + 3] = 5; // unidad 3, muestra 1: 5
        let c = Coding { bits: 8, ..MONO4 };
        let pcm = decode(&g, c).unwrap();
        assert_eq!(pcm.samples.len(), 4 * UNIT_SAMPLES);
        assert_eq!(pcm.samples[0], -128);
        assert_eq!(pcm.samples[3 * UNIT_SAMPLES + 1], 5);
    }

    #[test]
    fn grupo_cortado() {
        assert!(decode(&[0u8; GROUP - 1], MONO4).is_err());
    }
}
