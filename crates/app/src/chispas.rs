//! Las chispas de los impactos de bala (`Projectile_Sparks` → `Sparks_Spawn` → `Sparks_Create`, y
//! `Sparks_Update`), en entero como el original. Solo se ven; salen con el generador de lo que es solo
//! para verse (ver `docs/divergencias.md`).

use sim::rand::Rand;

/// Chispas por impacto y su vida (`Sparks_Spawn` → `Sparks_Create(…, 8, 4, 0)`).
pub const CHISPAS: usize = 8;
pub const VIDA_CHISPA: u8 = 4;
/// La escala de la dirección (`Sparks_Spawn(…, 0xC00, …)`, `Projectile_Sparks`) y el color, naranja
/// (`color1`; `color2` no se usa).
pub const ESCALA_CHISPAS: i32 = 0xC00;
pub const COLOR_CHISPA: [u8; 3] = [0xF0, 0x48, 0];

/// Una chispa (`Spark`): un trazo de `desde` a `hasta` (16.16, en el mundo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chispa {
    pub desde: [i32; 3],
    pub hasta: [i32; 3],
    pub color: [u8; 3],
}

/// Un grupo de chispas (`SparksCtl`): todas con la misma vida (`life`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrupoChispas {
    pub chispas: Vec<Chispa>,
    pub vida: u8,
}

/// `Sparks_Spawn(pos, normal, 0xC00, …)` y su `Sparks_Create`: la dirección es la normal con
/// `VectorNormalSS` por la escala (`gpf12`, particles.c:955-961); cada chispa sale de `pos` ± 8 en cada
/// eje, con un largo `(rand & 0x4B) + 0x10` y la dirección girada por `RotMatrix` de tres ángulos de
/// ±0x200 (`ApplyMatrixSV` y `gpf12` con el largo, particles.c:873-945). Tres números por chispa.
pub fn crear_chispas(pos: [i32; 3], normal: [i16; 3], rand: &mut Rand) -> GrupoChispas {
    let dir = crate::estallidos::direccion_rafaga(normal.map(i32::from), ESCALA_CHISPAS)
        .map(|c| c as i16);
    let mut r = || rand.rand() as i32;
    let chispas = (0..CHISPAS)
        .map(|_| {
            let n = r();
            let desde = [
                pos[0].wrapping_add(((n & 0xF) - 8) << 16),
                pos[1].wrapping_add((((n >> 4) & 0xF) - 8) << 16),
                pos[2].wrapping_add((((n >> 8) & 0xF) - 8) << 16),
            ];
            let s = (r() & 0x4B) + 0x10;
            let n = r();
            let giro = [
                ((n & 0x1F) - 0x10) << 5,
                (((n >> 5) & 0x1F) - 0x10) << 5,
                (((n >> 10) & 0x1F) - 0x10) << 5,
            ];
            let a = sim::gte::aplicar_giro(&sim::gte::rot_xyz(giro), dir);
            let a = crate::estallidos::gpf12(s, a);
            Chispa {
                desde,
                hasta: std::array::from_fn(|k| desde[k].wrapping_add(a[k] << 16)),
                color: COLOR_CHISPA,
            }
        })
        .collect();
    GrupoChispas {
        chispas,
        vida: VIDA_CHISPA,
    }
}

/// `Sparks_Update` de cada grupo: con vida, la baja y, por debajo de 3, el color de todas baja a la
/// mitad; sin vida, se borra (particles.c:834-851).
pub fn avanzar_chispas(grupos: &mut Vec<GrupoChispas>) {
    grupos.retain_mut(|g| {
        if g.vida == 0 {
            return false;
        }
        g.vida -= 1;
        if g.vida < 3 {
            for c in &mut g.chispas {
                c.color = c.color.map(|k| k >> 1);
            }
        }
        true
    });
}
