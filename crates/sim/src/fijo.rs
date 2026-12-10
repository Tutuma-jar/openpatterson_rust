//! Punto fijo de la simulación, el del original (`level.h`, `Obj`):
//!
//! - posiciones, velocidades y salud en 16.16 ([`Fx`]);
//! - ángulos de 4096 por vuelta guardados en 16.16 ([`Angulo`]: una vuelta es 0x1000_0000, como
//!   `WRAP_ANGLE` de `inlines.h`; a libgte se le pasa `rot >> 16`);
//! - senos y matrices en 4.12 ([`crate::trig`]).
//!
//! Los `f32` solo salen de aquí para dibujar.

use serde::{Deserialize, Serialize};
use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

/// Número en 16.16.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Fx(pub i32);

impl Fx {
    pub const CERO: Fx = Fx(0);
    pub const UNO: Fx = Fx(0x1_0000);

    /// Un entero.
    pub const fn ent(n: i32) -> Fx {
        Fx(n << 16)
    }

    /// `self · k`, con `k` en 4.12 (un seno o un elemento de matriz).
    pub fn mul12(self, k: i32) -> Fx {
        Fx(((i64::from(self.0) * i64::from(k)) >> 12) as i32)
    }

    /// La parte entera (hacia −∞, `>> 16`).
    pub const fn entero(self) -> i32 {
        self.0 >> 16
    }

    /// Solo para dibujar.
    pub fn to_f32(self) -> f32 {
        self.0 as f32 / 65536.0
    }
}

impl Add for Fx {
    type Output = Fx;
    fn add(self, o: Fx) -> Fx {
        Fx(self.0.wrapping_add(o.0))
    }
}

/// `a · b` desplazando 16 bits, hacia −∞ como el `sra` del original.
impl Mul for Fx {
    type Output = Fx;
    fn mul(self, o: Fx) -> Fx {
        Fx(((i64::from(self.0) * i64::from(o.0)) >> 16) as i32)
    }
}

impl Sub for Fx {
    type Output = Fx;
    fn sub(self, o: Fx) -> Fx {
        Fx(self.0.wrapping_sub(o.0))
    }
}

impl Neg for Fx {
    type Output = Fx;
    fn neg(self) -> Fx {
        Fx(self.0.wrapping_neg())
    }
}

impl AddAssign for Fx {
    fn add_assign(&mut self, o: Fx) {
        *self = *self + o;
    }
}

impl SubAssign for Fx {
    fn sub_assign(&mut self, o: Fx) {
        *self = *self - o;
    }
}

/// Vector de 16.16 (`Vec3` de `level.h`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Vec3Fx {
    pub x: Fx,
    pub y: Fx,
    pub z: Fx,
}

impl Vec3Fx {
    pub const CERO: Vec3Fx = Vec3Fx {
        x: Fx::CERO,
        y: Fx::CERO,
        z: Fx::CERO,
    };

    pub const fn new(x: Fx, y: Fx, z: Fx) -> Self {
        Self { x, y, z }
    }

    /// De unidades enteras del mundo (un `SVECTOR` de las entidades del `.bsd`), como
    /// `Obj_PlaceAtEntity`.
    pub const fn de_unidades(v: [i16; 3]) -> Self {
        Self::new(
            Fx::ent(v[0] as i32),
            Fx::ent(v[1] as i32),
            Fx::ent(v[2] as i32),
        )
    }

    /// Solo para dibujar.
    pub fn to_f32(self) -> [f32; 3] {
        [self.x.to_f32(), self.y.to_f32(), self.z.to_f32()]
    }
}

impl Add for Vec3Fx {
    type Output = Vec3Fx;
    fn add(self, o: Vec3Fx) -> Vec3Fx {
        Vec3Fx::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for Vec3Fx {
    fn add_assign(&mut self, o: Vec3Fx) {
        *self = *self + o;
    }
}

/// Ángulo de 4096 unidades por vuelta, en 16.16 (una vuelta es 0x1000_0000). La guiñada se envuelve
/// con [`Angulo::envuelto`]; el cabeceo se limita y puede ser negativo.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Angulo(pub i32);

impl Angulo {
    /// Una vuelta.
    pub const VUELTA: i32 = 0x1000_0000;

    /// De unidades de 4096 por vuelta (las de las entidades del `.bsd` y las de libgte).
    pub const fn de_unidades(u: i32) -> Self {
        Angulo(u << 16)
    }

    /// En unidades de 4096 por vuelta, para `rsin`/`rcos` (`rot >> 16`).
    pub const fn unidades(self) -> i32 {
        self.0 >> 16
    }

    /// `self + d` dentro de la vuelta (`& 0x0FFF_FFFF`, `WRAP_ANGLE`).
    pub const fn envuelto(self, d: i32) -> Self {
        Angulo(self.0.wrapping_add(d) & (Self::VUELTA - 1))
    }

    /// En radianes, solo para dibujar.
    pub fn radianes(self) -> f32 {
        (f64::from(self.0) * std::f64::consts::TAU / f64::from(Self::VUELTA)) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn producto_hacia_menos_infinito() {
        assert_eq!(Fx::ent(3) * Fx::ent(4), Fx::ent(12));
        assert_eq!(Fx(0x8000) * Fx(0x8000), Fx(0x4000));
        // −0,5 · 1/65536 = −1/131072 → −1/65536 (sra), no 0.
        assert_eq!(Fx(-0x8000) * Fx(1), Fx(-1));
        assert_eq!(Fx::ent(-3).entero(), -3);
        assert_eq!(Fx(-1).entero(), -1);
        // · 0,5 en 4.12.
        assert_eq!(Fx::ent(10).mul12(2048), Fx::ent(5));
    }

    #[test]
    fn angulos_envueltos() {
        let a = Angulo::de_unidades(4000).envuelto(Angulo::de_unidades(200).0);
        assert_eq!(a.unidades(), 104);
        let b = Angulo::de_unidades(10).envuelto(-Angulo::de_unidades(20).0);
        assert_eq!(b.unidades(), 4086);
        assert!((Angulo::de_unidades(1024).radianes() - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }
}
