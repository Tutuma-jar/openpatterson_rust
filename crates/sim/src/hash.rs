//! Huella del estado: FNV-1a de 64 bits sobre sus bytes serializados. No es criptográfica; sirve para
//! ver en las trazas si dos partidas siguen iguales.

use serde::Serialize;

const BASE: u64 = 0xCBF2_9CE4_8422_2325;
const PRIMO: u64 = 0x0100_0000_01B3;

/// FNV-1a de 64 bits.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(BASE, |h, &b| (h ^ u64::from(b)).wrapping_mul(PRIMO))
}

/// La huella de un valor: FNV-1a de su serialización con `postcard`.
pub fn huella<T: Serialize>(v: &T) -> u64 {
    fnv1a(&postcard::to_allocvec(v).expect("serializar en memoria no falla"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valores_de_referencia() {
        assert_eq!(fnv1a(b""), 0xCBF2_9CE4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xAF63_DC4C_8601_EC8C);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_F739_67E8);
    }
}
