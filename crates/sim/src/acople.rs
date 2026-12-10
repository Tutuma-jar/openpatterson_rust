//! Los acoples de los soldados (`enemy_attach.c`): el arma en la mano, lo que llevan en la cabeza y la
//! granada. Van en una articulación de la pose (`Attachment_Place`) hasta que se sueltan; entonces
//! caen botando (`Attachment_Launch`, `Attachment_Fall`) y se quedan en el suelo.

use serde::{Deserialize, Serialize};

use crate::escenario::{Escenario, Foto, Suelta};
use crate::fijo::Vec3Fx;
use crate::gte::{Matriz, girar, rot_yxz};
use crate::rand::Rand;
use crate::trig::{isqrt, ratan2};

/// `ATT_*`.
pub mod att {
    /// Se dibuja y puede soltarse.
    pub const VISTO: u8 = 0x1;
    /// En el aire.
    pub const CAYENDO: u8 = 0x2;
    /// Ya soltado y en el suelo: no se vuelve a soltar.
    pub const POSADO: u8 = 0x4;
    /// Cambió de modelo al morir su dueño: se queda donde estaba.
    pub const CAMBIO: u8 = 0x8;
    /// En el suelo, girando hasta su ángulo de reposo.
    pub const EN_SUELO: u8 = 0x10;
    /// Granada ya soltada u oculto.
    pub const USADO: u8 = 0x20;
    /// Al pararse suelta el recogible del soldado.
    pub const SUELTA: u8 = 0x40;
}

/// Las órdenes de `EVAR_ATTACH` (`ATTC_*`); los bits bajos eligen los acoples.
pub mod orden {
    pub const LANZAR_RECTO: i32 = 0x100_0000;
    pub const LANZAR: i32 = 0x200_0000;
    pub const MOSTRAR: i32 = 0x400_0000;
    pub const OCULTAR: i32 = 0x800_0000;
    pub const JUNTA: i32 = 0x1000_0000;
    pub const SOLTAR_GRANADA: i32 = 0x2000_0000;
    /// `ATTL_*`, los bits altos que lee `Attachment_Launch`: al azar en planta o solo dejarlo caer.
    pub const AL_AZAR: i32 = 0x8000_0000_u32 as i32;
    pub const CAER: i32 = 0x2000_0000;
}

/// El modelo de la granada alemana (`MODEL_GERMAN_GRENADE`).
pub const MODELO_GRANADA: u32 = 0x6128_2777;

/// La velocidad vertical que se pone a lo que bota, como mucho (`Attachment_Fall`).
const CAIDA_MAX: i32 = 0x4B_0000;
/// El suelo que da `Coll_WorldFloorAt` fuera del mundo.
const SIN_SUELO: i32 = -0x7FFF;
/// Lo que gira por paso hacia su ángulo de reposo (`Enemy_UpdateAttachments`).
const PASO_REPOSO: i32 = 0x224_0000;

/// Un acople (`Attachment`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Acople {
    pub flags: u8,
    /// Su modelo (0, ninguno).
    pub modelo: u32,
    /// La articulación en la que va (0, ninguna: suelto).
    pub junta: i32,
    pub offset: [i16; 3],
    pub vida: i32,
    pub botes: i32,
    pub max_botes: i32,
    pub roce: i32,
    pub gravedad: i32,
    /// Velocidad, posición y la del paso anterior, 16.16.
    pub vel: [i32; 3],
    pub pos: [i32; 3],
    pub previa: [i32; 3],
    /// Giro por paso y ángulos, 16.16 de 4096 por vuelta.
    pub giro: [i32; 3],
    pub rot: [i32; 3],
    /// Su matriz en el mundo mientras va puesto (4.12).
    pub m: Matriz,
}

impl Acople {
    pub fn new(modelo: u32) -> Self {
        Self {
            modelo,
            ..Self::default()
        }
    }

    /// Va puesto en su dueño: se coloca en su articulación (`Enemy_Draw`).
    pub fn puesto(&self) -> bool {
        self.flags & (att::VISTO | att::CAYENDO | att::USADO | att::POSADO) == att::VISTO
    }

    /// `Attachment_Place` con esqueleto: el desplazamiento en los ejes de la articulación, con el giro y la
    /// posición del dueño (`rot` y `pos`, 16.16).
    pub fn colocar(&mut self, rot: [i32; 3], pos: Vec3Fx, f: Option<&Foto>) {
        self.previa = self.pos;
        self.rot = rot;
        let Some(f) = f else {
            return;
        };
        let (Some(j), Some(p)) = (f.junta(self.junta), f.punto(self.junta, self.offset)) else {
            return;
        };
        let om = rot_yxz(rot.map(|r| r >> 16));
        let w = girar(&om, p.map(|x| x as i16));
        let base = [pos.x.0 >> 16, pos.y.0 >> 16, pos.z.0 >> 16];
        self.pos = std::array::from_fn(|k| (w[k] + base[k]) << 16);
        // `MulMatrix2(&obj->m, &m)`.
        self.m = std::array::from_fn(|r| {
            std::array::from_fn(|c| {
                ((0..3)
                    .map(|k| i64::from(om[r][k]) * i64::from(j.m[k][c]))
                    .sum::<i64>()
                    >> 12) as i32
            })
        });
    }

    /// `Matrix_ToAngles`: los ángulos de su matriz.
    pub fn angulos_de_la_matriz(&self) -> [i32; 3] {
        // La traspuesta.
        let m = |r: usize, c: usize| self.m[c][r];
        let s = ((m(1, 1) * m(1, 1)) >> 12) + ((m(0, 1) * m(0, 1)) >> 12);
        let len = isqrt(u64::from(s.max(0) as u32) << 12) as i32;
        if len != 0 {
            [
                ratan2(-m(2, 1), len) << 16,
                ratan2(m(2, 0), m(2, 2)) << 16,
                ratan2(m(0, 1), m(1, 1)) << 16,
            ]
        } else {
            [
                ratan2(-m(2, 1), 0) << 16,
                ratan2(-m(0, 2), m(0, 0)) << 16,
                0,
            ]
        }
    }

    /// `Attachment_Launch`: lo suelta con la definición `d`. `frente` son los ejes z en planta de quien lo
    /// hace saltar (`m[0][2]`, `m[2][2]` del jugador) y `flags` los `ATTL_*` de la orden.
    pub fn lanzar(&mut self, d: &Suelta, frente: [i32; 2], flags: i32, rand: &mut Rand) {
        let flags = flags & (0xE000_0000_u32 as i32);
        let (vx, vy, vz) = if flags & orden::CAER != 0 {
            (0, 0, 0)
        } else if d.rapidez == -1 {
            (
                self.pos[0].wrapping_sub(self.previa[0]),
                self.pos[1].wrapping_sub(self.previa[1]),
                self.pos[2].wrapping_sub(self.previa[2]),
            )
        } else if flags & orden::AL_AZAR != 0 {
            let r = d.rapidez >> 16;
            let x = signo(rand, r) << 16;
            let z = signo(rand, r) << 16;
            (x, d.vel_y, z)
        } else {
            let s = d.rapidez >> 16;
            (
                ((frente[0] * s) >> 12) << 16,
                d.vel_y,
                ((frente[1] * s) >> 12) << 16,
            )
        };
        self.vel = [vx, vy, vz];
        if flags & orden::CAER == 0 {
            let x = signo(rand, d.giro);
            let y = signo(rand, d.giro);
            let z = signo(rand, d.giro);
            self.giro = [x, y, z];
        }
        self.vida = d.vida;
        self.roce = d.roce;
        self.gravedad = d.gravedad;
        self.max_botes = d.botes;
        self.botes = 0;
    }

    /// `Attachment_Fall`: un paso en el aire con el suelo de su dueño (`suelo`, 16.16). Devuelve si bota.
    pub fn caer(&mut self, esc: &Escenario, suelo: i32) -> bool {
        self.previa = self.pos;
        self.vida -= 1;
        if self.vida <= 0 {
            let s = suelo_en(esc, self.pos);
            self.pos[1] = (s << 16).wrapping_sub(0xF_0000);
            self.rot = self.rot.map(envolver);
            self.vida = 0;
            self.flags = (self.flags | att::EN_SUELO | att::POSADO) & !att::CAYENDO;
            return false;
        }
        for k in 0..3 {
            self.rot[k] = self.rot[k].wrapping_add(self.giro[k]);
        }
        let paso = |v: i32, f: i32| if v > 0 { v - f } else { v + f };
        self.pos[0] = self.pos[0].wrapping_add(paso(self.vel[0], self.roce));
        self.pos[1] = self.pos[1].wrapping_add(self.vel[1]);
        self.pos[2] = self.pos[2].wrapping_add(paso(self.vel[2], self.roce));
        if suelo_en(esc, self.pos) == SIN_SUELO {
            self.pos = self.previa;
            self.vel[0] = -self.vel[0];
            self.vel[2] = -self.vel[2];
        }
        self.vel[1] = (self.vel[1] + self.gravedad).min(CAIDA_MAX);
        if suelo >= self.pos[1] {
            return false;
        }
        self.pos[1] = suelo;
        let mut bota = false;
        if self.botes < self.max_botes {
            bota = true;
            self.gravedad >>= 1;
            self.vel[1] = -(self.vel[1] >> 2);
            self.vel[0] >>= 2;
            self.vel[2] >>= 2;
            self.giro[0] = -(self.giro[0] >> 2);
            self.roce >>= 2;
            self.giro[1] >>= 2;
            self.giro[2] = -(self.giro[2] >> 2);
            self.botes += 1;
        } else {
            self.vida = 0;
        }
        if self.vel[0].abs() > 0xFFFF || self.vel[2].abs() > 0xFFFF {
            return bota;
        }
        self.vida = 0;
        bota
    }

    /// El giro hacia el ángulo de reposo de `Enemy_UpdateAttachments`. Devuelve si ya está.
    pub fn reposar(&mut self, d: &Suelta) -> bool {
        let mut hecho = true;
        let v = self.rot[0];
        let mut x = d.reposo[0];
        if v < -0x400_0000 {
            x -= 0x800_0000;
        } else if v > 0x400_0000 {
            x += 0x800_0000;
        }
        hecho &= acercar(&mut self.rot[0], x);
        let z = if self.rot[2] < 0 {
            -d.reposo[2]
        } else {
            d.reposo[2]
        };
        hecho &= acercar(&mut self.rot[2], z);
        hecho
    }
}

/// Acerca `v` a `meta` un paso de reposo. Devuelve si ya estaba.
fn acercar(v: &mut i32, meta: i32) -> bool {
    if *v == meta {
        return true;
    }
    if *v > meta {
        *v = (*v - PASO_REPOSO).max(meta);
    } else {
        *v = (*v + PASO_REPOSO).min(meta);
    }
    false
}

/// `RAND_SIGNED(r)`: sin azar con `r · 2 == 0`.
fn signo(rand: &mut Rand, r: i32) -> i32 {
    if r.wrapping_mul(2) == 0 {
        -r
    } else {
        rand.hasta(r * 2) - r
    }
}

/// `WRAP_ANGLE` en 16.16.
fn envolver(mut a: i32) -> i32 {
    while a < -0x800_0000 {
        a += 0x1000_0000;
    }
    while a > 0x800_0000 {
        a -= 0x1000_0000;
    }
    a
}

/// `Coll_WorldFloorAt`: el suelo bajo un punto en unidades, o [`SIN_SUELO`].
fn suelo_en(esc: &Escenario, pos: [i32; 3]) -> i32 {
    crate::suelo::suelo(
        esc,
        Vec3Fx::new(
            crate::fijo::Fx(pos[0]),
            crate::fijo::Fx(pos[1]),
            crate::fijo::Fx(pos[2]),
        ),
    )
    .map_or(SIN_SUELO, |s| s.altura)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reposa_poco_a_poco() {
        let d = Suelta {
            reposo: [0x400_0000, 0, 0],
            ..Suelta::default()
        };
        let mut a = Acople::default();
        let mut n = 0;
        while !a.reposar(&d) {
            n += 1;
        }
        assert_eq!(a.rot[0], 0x400_0000);
        assert_eq!(n, 0x400_0000 / PASO_REPOSO + 1);
    }

    #[test]
    fn azar_con_signo_sin_alcance() {
        let mut r = Rand::new(1);
        let antes = r.clone();
        assert_eq!(signo(&mut r, 0), 0);
        assert_eq!(r, antes);
    }

    #[test]
    fn la_matriz_identidad_da_angulos_nulos() {
        let a = Acople {
            m: [[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]],
            ..Acople::default()
        };
        assert_eq!(a.angulos_de_la_matriz(), [0; 3]);
    }
}
