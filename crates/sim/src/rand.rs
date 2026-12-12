//! El generador de la libc de PSY-Q (`rand`/`srand`, SLUS 0x8001552C/0x8001555C): un LCG de 32 bits
//! que da 15 bits. Es el único que tiene el original.
//!
//! La simulación lleva el suyo en el estado, sembrado desde la grabación; lo cosmético (el parpadeo de
//! las estrellas…) usa otro aparte, para que dibujar no cambie la partida (ver `docs/divergencias.md`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rand(u32);

impl Rand {
    /// `srand(semilla)`.
    pub const fn new(semilla: u32) -> Self {
        Self(semilla)
    }

    /// La semilla en curso (la `seed` de la libc), para compararla con la del nativo del decomp.
    pub const fn estado(&self) -> u32 {
        self.0
    }

    /// `rand()`: 0–0x7FFF.
    pub fn rand(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(0x41C6_4E6D).wrapping_add(12345);
        (self.0 >> 16) & 0x7FFF
    }

    /// `RAND(r)` de `inlines.h` (e `inl_Rand`): `rand() · r >> 15`, en [0, r). El producto es de 32 bits
    /// y se desborda como el `mult` + `mflo` del R3000 con una `r` de más de 16 bits (UBSan lo ve en
    /// `inl_Rand`): entonces no queda en [0, r).
    pub fn hasta(&mut self, r: i32) -> i32 {
        (self.rand() as i32).wrapping_mul(r) >> 15
    }

    /// `RAND_SIGNED(r)` de `inlines.h`: en [−r, r); con `r · 2 == 0`, −r sin gastar el generador.
    pub fn con_signo(&mut self, r: i32) -> i32 {
        if r.wrapping_mul(2) == 0 {
            -r
        } else {
            self.hasta(r.wrapping_mul(2)) - r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn como_la_ps1() {
        let mut r = Rand::new(1);
        // 1 · 0x41C64E6D + 12345 = 0x41C67EA6 → 0x41C6.
        assert_eq!(r.rand(), 0x41C6);
    }

    #[test]
    fn rangos() {
        let mut r = Rand::new(7);
        for _ in 0..10_000 {
            assert!((0..10).contains(&r.hasta(10)));
            assert!((-5..5).contains(&r.con_signo(5)));
        }
    }

    #[test]
    fn el_producto_se_desborda_en_32_bits() {
        // rand() = 0x41C6 con semilla 1; 0x41C6 · 0x100000 no cabe en 31 bits.
        let mut r = Rand::new(1);
        assert_eq!(r.hasta(0x10_0000), (0x41C6i32 << 20) >> 15);
    }

    #[test]
    fn con_signo_sin_alcance_no_gasta() {
        let mut r = Rand::new(1);
        assert_eq!(r.con_signo(0), 0);
        assert_eq!(r, Rand::new(1));
    }
}
