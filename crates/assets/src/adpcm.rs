//! ADPCM de la SPU (ondas VAG de los VAB y música `.VB`).
//!
//! Bloques de 16 bytes con 28 muestras: el byte 0 lleva el desplazamiento (bits 0–3) y el filtro
//! (bits 4–6); el byte 1, las marcas (bit 0 fin, bit 1 repetir, bit 2 inicio del bucle); los 14
//! restantes, las muestras de 4 bits, la baja primero. Cada muestra es la diferencia escalada más una
//! predicción con las dos anteriores. Es el formato del hardware, no del juego.

/// Bytes de un bloque.
pub const BLOCK: usize = 16;
/// Muestras por bloque.
pub const SAMPLES_PER_BLOCK: usize = 28;

/// Marca de fin en el byte 1 del bloque.
pub const FLAG_END: u8 = 1;
/// Marca de repetir (con la de fin, salta al inicio del bucle).
pub const FLAG_REPEAT: u8 = 2;
/// Marca de inicio del bucle.
pub const FLAG_LOOP_START: u8 = 4;

const FILTERS: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];

/// Estado del decodificador: las dos últimas muestras.
#[derive(Debug, Default, Clone, Copy)]
pub struct Decoder {
    old: i32,
    older: i32,
}

impl Decoder {
    /// Decodifica un bloque y devuelve sus marcas.
    pub fn block(&mut self, block: &[u8; BLOCK], out: &mut [i16; SAMPLES_PER_BLOCK]) -> u8 {
        // Desplazamientos de 13 a 15 se comportan como 9 en el hardware.
        let shift = match block[0] & 0xF {
            s @ 0..=12 => s,
            _ => 9,
        } as u32;
        let filter = ((block[0] >> 4) & 7).min(4) as usize;
        let (f0, f1) = FILTERS[filter];
        for (i, s) in out.iter_mut().enumerate() {
            let byte = block[2 + i / 2];
            let nibble = if i % 2 == 0 { byte & 0xF } else { byte >> 4 };
            let raw = (((nibble as i16) << 12) as i32) >> shift;
            let v = (raw + ((self.old * f0 + self.older * f1 + 32) >> 6)).clamp(-32768, 32767);
            self.older = self.old;
            self.old = v;
            *s = v as i16;
        }
        block[1]
    }
}

/// Decodifica una onda entera. Con `stop_at_end`, para en el primer bloque marcado como fin (las ondas
/// de un VAB); sin él, decodifica todos los bloques (la música, que se marca en tiempo de ejecución).
pub fn decode(data: &[u8], stop_at_end: bool) -> Vec<i16> {
    let mut dec = Decoder::default();
    let mut out = Vec::with_capacity(data.len() / BLOCK * SAMPLES_PER_BLOCK);
    let mut buf = [0i16; SAMPLES_PER_BLOCK];
    for block in data.chunks_exact(BLOCK) {
        let flags = dec.block(block.try_into().expect("bloque de 16"), &mut buf);
        out.extend_from_slice(&buf);
        if stop_at_end && flags & FLAG_END != 0 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bloque_sin_filtro() {
        // Desplazamiento 12, filtro 0: cada nibble con signo es la muestra tal cual.
        let mut block = [0u8; BLOCK];
        block[0] = 12;
        block[2] = 0xF1; // 1, -1
        block[3] = 0x87; // 7, -8
        let mut out = [0i16; SAMPLES_PER_BLOCK];
        Decoder::default().block(&block, &mut out);
        assert_eq!(&out[..5], &[1, -1, 7, -8, 0]);
    }

    #[test]
    fn filtro_predice() {
        // Desplazamiento 0: el nibble 1 vale 4096. Con el filtro 1, una entrada a 0 conserva
        // 60/64 de la anterior.
        let mut block = [0u8; BLOCK];
        block[0] = 0x10;
        block[2] = 0x01;
        let mut out = [0i16; SAMPLES_PER_BLOCK];
        Decoder::default().block(&block, &mut out);
        assert_eq!(out[0], 4096);
        assert_eq!(out[1], ((4096 * 60 + 32) >> 6) as i16);
    }

    #[test]
    fn para_en_el_fin() {
        let mut data = vec![0u8; BLOCK * 3];
        data[1] = FLAG_END;
        assert_eq!(decode(&data, true).len(), SAMPLES_PER_BLOCK);
        assert_eq!(decode(&data, false).len(), 3 * SAMPLES_PER_BLOCK);
    }
}
