//! Las estrellas del cielo (`Stars_Init`, `sky.c`): solo su sitio y el azar que gastan al cargar.
//!
//! `InitNewLife` llama a `InitMoon` en todos los niveles, tengan cielo con estrellas o no, y `Stars_Init`
//! reparte 255 estrellas con el `rand` de la partida: 1 + 2 · 255 = 511 números, que cambian todo lo que
//! sale al azar después. Por eso va en la simulación, en su sitio de la carga (tras arrancar los guiones).
//! El color de cada estrella no: el original lo lee de más allá del final de su paleta (ver
//! `docs/divergencias.md`, «Cielo»), y solo se ve.

use crate::rand::Rand;
use crate::trig::{raiz0, rcos, rsin};

/// Cuántas estrellas reparte `InitMoon`.
pub const ESTRELLAS: usize = 255;

/// `Stars_Init(g_StarPos, 0xFF)`: el sitio de cada estrella respecto al ojo, sobre la esfera de radio
/// 0x6FFF y por encima de `altura` · 256 (`g_pScene->stars`). La altura se guarda en 16 bits con signo, así
/// que da la vuelta; con ella fuera de la esfera, el radio en planta es la raíz de un negativo
/// (`SquareRoot0` lee entonces por delante de su tabla, como en el original).
pub fn estrellas(altura: u8, rand: &mut Rand) -> Vec<[i16; 3]> {
    // El paso del color en la paleta (`k`): solo gasta el primer número.
    let _k = (rand.rand() >> 12) & 7;
    (0..ESTRELLAS)
        .map(|_| {
            // `(u32)(rand() * 0x5FFF) >> 15`: el producto cabe en 31 bits.
            let alto = (rand.rand() * 0x5FFF) >> 15;
            let y = (-((i32::from(altura) << 8) + alto as i32)) as i16;
            let yi = i32::from(y);
            let r = (0x6FFF - yi).wrapping_mul(yi + 0x6FFF);
            let a = ((rand.rand() >> 3) & 0xFFFF) as i32;
            let len = raiz0(r);
            let x = (len.wrapping_mul(rcos(a)) >> 12) as i16;
            let z = (len.wrapping_mul(rsin(a)) >> 12) as i16;
            [x, y, z]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gasta_511_numeros() {
        let mut r = Rand::new(1);
        let e = estrellas(0, &mut r);
        assert_eq!(e.len(), ESTRELLAS);
        let mut s = Rand::new(1);
        for _ in 0..511 {
            s.rand();
        }
        assert_eq!(r, s);
    }

    #[test]
    fn sobre_la_esfera() {
        let e = estrellas(0, &mut Rand::new(7));
        for p in e {
            let [x, y, z] = p.map(i64::from);
            let d = x * x + y * y + z * z;
            // `SquareRoot0` redondea por defecto con 8 bits de mantisa: algo por dentro de la esfera.
            assert!(d <= 0x6FFF * 0x6FFF && d > 0x6000 * 0x6000, "{p:?}");
        }
    }
}
