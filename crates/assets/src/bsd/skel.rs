//! Animaciones con esqueleto, huesos y mallas con piel: las secciones de `SceneDef` que comparten
//! todas las `ObjDef` (`SceneDef_RelocAnims` 0x80086C9C, `…AnimKeys` 0x80086D18, `…Bones`
//! 0x80086D8C, `…SkinMeshes` 0x80086E34, `…SkinVertSets` 0x80086EB0, `…SkinVertGroups` 0x80086F24,
//! `load_scene.c`). Los punteros internos son desplazamientos en bytes desde el principio de la
//! sección a la que apuntan, −1 si no hay (`RELOC_OR_NULL`).

use super::{SVector, Sections, index, off_m1, span, svecs};
use crate::Error;
use crate::reader::Reader;

/// Desplazamiento empaquetado de un fotograma (`PoseVec`, `level.h:244`): x en los bits 0–9, y en
/// los 10–20 y z en los 21–30, con signo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PoseVec {
    pub x: i16,
    pub y: i16,
    pub z: i16,
}

impl PoseVec {
    pub fn from_word(w: u32) -> PoseVec {
        PoseVec {
            x: field(w, 0, 10) as i16,
            y: field(w, 10, 11) as i16,
            z: field(w, 21, 10) as i16,
        }
    }
}

/// Los `bits` bits de `w` desde `shift`, con signo.
fn field(w: u32, shift: u32, bits: u32) -> i32 {
    ((w << (32 - shift - bits)) as i32) >> (32 - bits)
}

/// Cuaternión en 1.12 (`Quat`, `level.h`): 0x1000 es 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quat {
    pub x: i16,
    pub y: i16,
    pub z: i16,
    pub w: i16,
}

/// Palabras que ocupan `n` cuaterniones empaquetados: tres por cada dos y dos por el último impar.
pub fn packed_words(n: usize) -> usize {
    n / 2 * 3 + (n & 1) * 2
}

/// Desempaqueta `n` cuaterniones de 12 bits por componente, dos cada tres palabras, como
/// `Pose_Unpack` (0x800847CC, `pose.c:52`). Cada componente sale desplazada un bit a la izquierda
/// (1.12). Si faltan palabras, se desempaquetan los que caben.
pub fn unpack_quats(words: &[u32], n: usize) -> Vec<Quat> {
    let mut out = Vec::with_capacity(n.min(words.len()));
    let q = |w: i32, x: i32, y: i32, z: i32| Quat {
        x: (x << 1) as i16,
        y: (y << 1) as i16,
        z: (z << 1) as i16,
        w: (w << 1) as i16,
    };
    // Primero: w en a[20..32], x en a[4..16], y en b[0..12]; z con b[12..16] arriba, a[16..20] y a[0..4].
    let first = |a: u32, b: u32| {
        let z = ((b >> 12) & 0xF) << 8 | ((a >> 16) & 0xF) << 4 | (a & 0xF);
        q(
            field(a, 20, 12),
            field(a, 4, 12),
            field(b, 0, 12),
            field(z, 0, 12),
        )
    };
    // Segundo: w en c[4..16], x en b[20..32], y en c[16..28]; z con c[28..32] arriba, c[0..4] y b[16..20].
    let second = |b: u32, c: u32| {
        let z = ((c >> 28) & 0xF) << 8 | (c & 0xF) << 4 | ((b >> 16) & 0xF);
        q(
            field(c, 4, 12),
            field(b, 20, 12),
            field(c, 16, 12),
            field(z, 0, 12),
        )
    };
    let mut chunks = words.chunks(3);
    while out.len() < n {
        let Some(c) = chunks.next() else { break };
        match *c {
            [a, b, c] => {
                out.push(first(a, b));
                if out.len() < n {
                    out.push(second(b, c));
                }
            }
            [a, b] => out.push(first(a, b)),
            _ => break,
        }
    }
    out
}

/// Fotograma de una animación con esqueleto (`PoseFrame`, 0x14 bytes, `level.h:297`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoseFrame {
    /// Lo que avanza el objeto en el fotograma.
    pub motion: PoseVec,
    /// Desplazamiento de la raíz.
    pub root: PoseVec,
    /// Giro de la raíz.
    pub rot: [i16; 3],
    /// Fotogramas hasta la clave anterior (4 bits bajos) y hasta la siguiente (4 altos).
    pub blend: u8,
    pub num_joints: u8,
    /// Un cuaternión por articulación; `None` si la pose se interpola entre las dos claves.
    pub quats: Option<Vec<Quat>>,
}

/// Animación con esqueleto (`PoseAnim`, 8 bytes, `level.h:303`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoseAnim {
    pub num_frames: u8,
    pub num_joints: u8,
    /// Desde 1, el `ObjDef::alt_models` que presta su malla; 0, la del modelo.
    pub alt_model: u8,
    /// Índice de su primer fotograma en `Bsd::anim_keys` (los `num_frames` siguientes); `None`, sin
    /// fotogramas.
    pub first_key: Option<usize>,
}

impl PoseAnim {
    /// Sus fotogramas dentro de `Bsd::anim_keys`.
    pub fn frames<'a>(&self, keys: &'a [PoseFrame]) -> &'a [PoseFrame] {
        self.first_key
            .and_then(|i| keys.get(i..i.checked_add(self.num_frames as usize)?))
            .unwrap_or(&[])
    }
}

/// Hueso (`Bone`, 0x14 bytes, `level.h:317`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bone {
    /// Articulación: su cuaternión en la pose y su grupo de vértices.
    pub joint: u16,
    /// Posición respecto al padre.
    pub pos: [i16; 3],
    /// +0x8: nadie lo lee (0xCDCD0000 en el disco: memoria sin iniciar de la herramienta).
    pub pad: u32,
    /// Índice del primer hijo en `Bsd::bones`.
    pub child: Option<usize>,
    /// Índice del hermano siguiente.
    pub sibling: Option<usize>,
}

/// Polígono de una malla con piel (`SkinPoly`, 0x1C bytes, `level.h:44`): va tal cual a un `POLY_GT3`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkinPoly {
    /// Color de cada vértice (r, g, b y el código de primitiva en el byte alto).
    pub colors: [u32; 3],
    /// (u, v) de cada vértice.
    pub uv: [[u8; 2]; 3],
    pub clut: u16,
    pub tpage: u16,
    /// De cada vértice, su índice dentro del grupo y el grupo (la articulación).
    pub verts: [[u8; 2]; 3],
}

/// Malla con piel (`SkinMesh`): sus polígonos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinMesh {
    pub polys: Vec<SkinPoly>,
}

/// Vértices de una malla con piel por grupo (`SkinVertSet` → `SkinVertGroup` → `SVECTOR`): el grupo
/// `i` sigue a la articulación `i`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkinVertSet {
    pub groups: Vec<Vec<SVector>>,
}

/// La sección de una tabla de `n` entradas de `size` bytes: su principio, comprobado.
fn table(r: &Reader, at: Option<usize>, n: usize, size: usize) -> Result<Option<usize>, Error> {
    match at {
        Some(at) => {
            span(r, at, n, size)?;
            Ok(Some(at))
        }
        None => Ok(None),
    }
}

pub(crate) fn parse_keys(r: &Reader, s: &Sections) -> Result<Vec<PoseFrame>, Error> {
    let Some(keys) = table(r, s.anim_keys, s.num_anim_keys, 0x14)? else {
        return Ok(Vec::new());
    };
    // `animDataSize` solo lo usa la comprobación de `SceneDef_RelocAnimKeys`; en los `.BSD` de
    // personajes de LEVEL2P se pasa del final del archivo (lo que el juego tolera), así que la sección
    // no se comprueba entera: cada pose, dentro de ese tamaño y del archivo.
    let data = s.anim_data;
    let data_len = s.anim_data_size.saturating_mul(8);
    let mut out = Vec::with_capacity(s.num_anim_keys);
    for i in 0..s.num_anim_keys {
        let at = keys + i * 0x14;
        let num_joints = r.u8_at(at + 0xF)?;
        let quats = match off_m1(r, at + 0x10)? {
            None => None,
            Some(off) => {
                let n = packed_words(num_joints as usize);
                let (Some(d), true) = (data, off + n * 4 <= data_len) else {
                    return Err(Error::bad(at + 0x10, "cuaterniones fuera de animData"));
                };
                let base = d
                    .checked_add(off)
                    .ok_or_else(|| Error::bad(at + 0x10, "cuaterniones fuera del archivo"))?;
                let words = super::u32s(r, base, n)?;
                Some(unpack_quats(&words, num_joints as usize))
            }
        };
        out.push(PoseFrame {
            motion: PoseVec::from_word(r.u32_at(at)?),
            root: PoseVec::from_word(r.u32_at(at + 4)?),
            rot: [r.i16_at(at + 8)?, r.i16_at(at + 0xA)?, r.i16_at(at + 0xC)?],
            blend: r.u8_at(at + 0xE)?,
            num_joints,
            quats,
        });
    }
    Ok(out)
}

pub(crate) fn parse_anims(r: &Reader, s: &Sections, keys: usize) -> Result<Vec<PoseAnim>, Error> {
    let Some(base) = table(r, s.anims, s.num_anims, 8)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(s.num_anims);
    for i in 0..s.num_anims {
        let at = base + i * 8;
        let num_frames = r.u8_at(at)?;
        let first_key = match off_m1(r, at + 4)? {
            None => None,
            Some(off) => {
                let k = index(off, 0x14, keys, at + 4)?;
                if k + num_frames as usize > keys {
                    return Err(Error::bad(at, "fotogramas fuera de animKeys"));
                }
                Some(k)
            }
        };
        out.push(PoseAnim {
            num_frames,
            num_joints: r.u8_at(at + 1)?,
            alt_model: r.u8_at(at + 2)?,
            first_key,
        });
    }
    Ok(out)
}

pub(crate) fn parse_bones(r: &Reader, s: &Sections) -> Result<Vec<Bone>, Error> {
    let Some(base) = table(r, s.bones, s.num_bones, 0x14)? else {
        return Ok(Vec::new());
    };
    let n = s.num_bones;
    let link = |at: usize| -> Result<Option<usize>, Error> {
        off_m1(r, at)?
            .map(|off| index(off, 0x14, n, at))
            .transpose()
    };
    (0..n)
        .map(|i| {
            let at = base + i * 0x14;
            Ok(Bone {
                joint: r.u16_at(at)?,
                pos: [r.i16_at(at + 2)?, r.i16_at(at + 4)?, r.i16_at(at + 6)?],
                pad: r.u32_at(at + 8)?,
                child: link(at + 0xC)?,
                sibling: link(at + 0x10)?,
            })
        })
        .collect()
}

fn skin_poly(r: &Reader, at: usize) -> Result<SkinPoly, Error> {
    let b = r.bytes_at(at, 0x1C)?;
    let w = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let h = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
    Ok(SkinPoly {
        colors: [w(0), w(4), w(8)],
        uv: [[b[0xC], b[0xD]], [b[0x10], b[0x11]], [b[0x14], b[0x15]]],
        clut: h(0xE),
        tpage: h(0x12),
        verts: [[b[0x16], b[0x17]], [b[0x18], b[0x19]], [b[0x1A], b[0x1B]]],
    })
}

/// Una lista `{desplazamiento, número}` de 8 bytes que apunta a otra tabla: el índice de su primer
/// elemento y cuántos son, comprobados.
fn sub_list(
    r: &Reader,
    at: usize,
    size: usize,
    len: usize,
) -> Result<std::ops::Range<usize>, Error> {
    let n = super::count(r.i32_at(at + 4)?, at + 4)?;
    match off_m1(r, at)? {
        None => Ok(0..0),
        Some(off) => {
            if off % size != 0 || (off / size).checked_add(n).is_none_or(|e| e > len) {
                return Err(Error::bad(at, "lista fuera de su tabla"));
            }
            Ok(off / size..off / size + n)
        }
    }
}

pub(crate) fn parse_skin_meshes(r: &Reader, s: &Sections) -> Result<Vec<SkinMesh>, Error> {
    let Some(base) = table(r, s.skin_meshes, s.num_skin_meshes, 8)? else {
        return Ok(Vec::new());
    };
    let polys = table(r, s.skin_polys, s.num_skin_polys, 0x1C)?;
    let npolys = if polys.is_some() { s.num_skin_polys } else { 0 };
    (0..s.num_skin_meshes)
        .map(|i| {
            let range = sub_list(r, base + i * 8, 0x1C, npolys)?;
            let p = polys.unwrap_or(0);
            let polys = range
                .map(|k| skin_poly(r, p + k * 0x1C))
                .collect::<Result<_, _>>()?;
            Ok(SkinMesh { polys })
        })
        .collect()
}

pub(crate) fn parse_skin_vert_sets(r: &Reader, s: &Sections) -> Result<Vec<SkinVertSet>, Error> {
    let Some(base) = table(r, s.skin_vert_sets, s.num_skin_vert_sets, 8)? else {
        return Ok(Vec::new());
    };
    let groups = table(r, s.skin_vert_groups, s.num_skin_vert_groups, 8)?;
    let ngroups = if groups.is_some() {
        s.num_skin_vert_groups
    } else {
        0
    };
    let verts = table(r, s.skin_verts, s.num_skin_verts, 8)?;
    let nverts = if verts.is_some() { s.num_skin_verts } else { 0 };
    (0..s.num_skin_vert_sets)
        .map(|i| {
            let range = sub_list(r, base + i * 8, 8, ngroups)?;
            let g = groups.unwrap_or(0);
            let groups = range
                .map(|k| {
                    let vr = sub_list(r, g + k * 8, 8, nverts)?;
                    svecs(r, verts.unwrap_or(0) + vr.start * 8, vr.len())
                })
                .collect::<Result<_, _>>()?;
            Ok(SkinVertSet { groups })
        })
        .collect()
}
