//! Definiciones de objeto (`ObjDef`, 0x100 bytes, `level.h:2311`): geometría, animación y piezas de
//! un modelo. `ObjDef_Relocate` (0x80087080, `load_scene.c`) pasa sus desplazamientos a punteros:
//! los de `RELOC` cuentan desde `SceneDef` (0, ninguno); `skinMesh`, `skinVerts` y `bones`, desde su
//! sección (`RELOC_SECTION`, −1 ninguno); `anim` es −1 si no hay. `ObjDef_RelocAnims` (0x8003F788,
//! `anim.c:145`) y `ObjDef_RelocVerts` (0x80086798) leen el archivo de animaciones y el de vértices.
//!
//! La herencia (`parentId`: lo que trae a 0 se copia del padre) la resuelve `LoadScene` al cargar: al
//! leer, cada `ObjDef` lleva solo lo suyo, y [`inherit`] la aplica como el original.

use super::{PoseVec, SVector, count, index, off_m1, off0, span, svec, svecs, u32s};
use crate::Error;
use crate::reader::Reader;

/// Tamaños de las tablas de la escena, para pasar los desplazamientos de sección a índices.
pub(crate) struct Tables {
    pub anims: usize,
    pub bones: usize,
    pub skin_meshes: usize,
    pub skin_vert_sets: usize,
}

/// Triángulo de una malla rígida (`MeshTri`, 0x10 bytes, `level.h:1530`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshTri {
    /// (u, v) de cada vértice.
    pub uv: [[u8; 2]; 3],
    /// Paleta (`uv0` alto).
    pub clut: u16,
    /// Página de textura (`uv1` alto).
    pub tpage: u16,
    /// Índices de vértice: bits 0–9, 10–19 y 20–29 de la palabra de +0xC.
    pub verts: [u16; 3],
    /// Los bits 30–31 de esa palabra: 3 en todos los triángulos del disco; el dibujo no los usa.
    pub top_bits: u8,
}

/// Una cara texturada lista para exportar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshFace {
    /// Índices en `Mesh::positions`.
    pub verts: [u16; 3],
    pub uv: [[u8; 2]; 3],
    pub clut: u16,
    pub tpage: u16,
    /// De `tris_first`: se dibuja sin los colores animados de la escena.
    pub first: bool,
}

/// Geometría estática de un `ObjDef` (ver [`ObjDef::mesh`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mesh {
    /// Posiciones en unidades del modelo, sin escalar y con los ejes de la PS1 (y hacia abajo).
    pub positions: Vec<[i16; 3]>,
    /// Color de cada vértice (r, g, b en los tres bytes bajos); vacío si el modelo no trae.
    pub colors: Vec<u32>,
    pub faces: Vec<MeshFace>,
}

/// Disparador inicial de un canal de animación (`AnimTrigger`, 0x3C bytes, `level.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimTrigger {
    /// `TRIG_*` (en el archivo; `ObjDef_RelocAnims` lo pone a 0 al cargar si el modelo tiene archivo
    /// de animaciones).
    pub flags: i32,
    pub mode: i32,
    pub buttons: u32,
    pub edge: i32,
    pub state_all: i32,
    pub state_none: i32,
    pub request_all: i32,
    pub request_none: i32,
    pub script_all: i32,
    pub script_none: i32,
    /// +0x28: la orden de animación que ejecuta, en palabras (cabecera y argumentos, hasta 5).
    pub op: [u32; 5],
}

/// Plantilla de una pieza del objeto (`ObjPart`, 0x48 bytes, `level.h:2919`). Los campos de estado
/// (punteros, posición en el mundo) no significan nada en el archivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjPart {
    pub zone_mask: i32,
    pub kind: i32,
    pub base_kind: i32,
    pub damage: i32,
    pub base_damage: i32,
    /// Articulaciones de las que cuelga (0xFFFF, punto fijo `offset`; 0xFFFE, a la altura del ojo).
    pub joint0: u16,
    pub joint1: u16,
    pub base_radius: i32,
    pub radius: i32,
    pub radius_sq: i32,
    pub offset: SVector,
    /// Los 0x48 bytes tal cual.
    pub raw: Vec<u8>,
}

/// Cabecera de una orden de animación (`AnimOpHead`, `level.h:235`), de menor a mayor byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimOpHead {
    pub a: u8,
    pub b: u8,
    /// Argumentos que son número de variable (bit i − 1, el argumento i).
    pub var_mask: u8,
    /// Número de la orden (índice de `g_AnimCmds`, 74 entradas).
    pub op: u8,
}

impl AnimOpHead {
    pub fn from_word(w: u32) -> AnimOpHead {
        let [a, b, var_mask, op] = w.to_le_bytes();
        AnimOpHead { a, b, var_mask, op }
    }
}

/// Programa de animación (`AnimDef`, 0x10 bytes, `level.h:170`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimDef {
    /// Clase de la animación, por bits.
    pub classes: i32,
    /// Umbral acumulado (0–100) para salir al azar.
    pub chance: u16,
    /// +0x6: sin uso conocido.
    pub pad6: [u8; 4],
    /// Las palabras del programa, sin interpretar. Cada orden es una cabecera ([`AnimOpHead`]) y sus
    /// argumentos de 32 bits; cuántos lleva cada una lo da `k_AnimOpWords` (0x80090EA0), una tabla de
    /// datos del overlay que no está en el `.BSD`, y las órdenes de disparador (13, 14, 66) llevan
    /// además sus condiciones y otra orden dentro: por eso aquí no se parten.
    pub cmds: Vec<u32>,
}

/// Archivo de animaciones de un modelo (`AnimFile`, `level.h:2301`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimFile {
    /// Animación con la que arranca el objeto.
    pub first_anim: u16,
    pub anims: Vec<AnimDef>,
}

/// Fotograma de una animación de vértices (`VertFrame`, 0x18 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VertFrame {
    /// Sus datos, en palabras desde el principio de los de la animación (`VertAnim::data`) tal como
    /// los deja `ObjDef_RelocVerts`; 0xFFFF, ninguno.
    pub data_off: u16,
    pub motion: PoseVec,
    pub rot: [i16; 3],
    pub raw: Vec<u8>,
}

/// Animación de vértices (`VertAnimFile`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VertAnim {
    pub frames: Vec<VertFrame>,
    /// Lo que sigue a los fotogramas hasta la animación siguiente.
    pub data: Vec<u8>,
}

/// Archivo de vértices animados (`VertFile`, `level.h:275`). Ninguna `ObjDef` del disco trae uno:
/// el formato sale solo del código de `ObjDef_RelocVerts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VertFile {
    pub num_verts: i32,
    pub extent: SVector,
    pub unused10: SVector,
    /// Las esquinas de la caja, sin escalar.
    pub corners: [SVector; 8],
    pub anims: Vec<VertAnim>,
}

/// Una definición de objeto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjDef {
    /// +0x0: identificador (un hash; `ObjDef_Find`).
    pub id: u32,
    /// +0x4
    pub vert_file: Option<VertFile>,
    /// +0x8 (`SkelAnim`): tabla de animaciones por número, índices en `Bsd::anims`; `None` si el
    /// objeto no se anima.
    pub anim: Option<Vec<Option<usize>>>,
    /// +0xC
    pub anim_file: Option<AnimFile>,
    /// +0x20, +0x28: nadie los lee.
    pub unused20: i32,
    pub unused28: i32,
    /// +0x24: un desplazamiento que se reubica pero nadie lee (0, ninguno).
    pub unused24: Option<usize>,
    /// +0x2C: lista principal de triángulos.
    pub tris: Option<Vec<MeshTri>>,
    /// +0x30: triángulos sin textura, con color por vértice (los tres índices).
    pub tris_colored: Option<Vec<[u16; 3]>>,
    /// +0x34: triángulos que se dibujan antes y sin colores animados de la escena.
    pub tris_first: Option<Vec<MeshTri>>,
    /// +0x38: índice en `Bsd::skin_meshes`.
    pub skin_mesh: Option<usize>,
    /// +0x3C: `VertFile.extent` (0 en el disco).
    pub extent: SVector,
    /// +0x44: esquinas de la caja (las rellena `ObjDef_RelocVerts`; en el archivo, lo que haya).
    pub corners: [SVector; 8],
    /// +0x84: índice en `Bsd::skin_vert_sets`.
    pub skin_verts: Option<usize>,
    /// +0x88: vértices (`numVerts` en +0x8C).
    pub verts: Vec<SVector>,
    /// +0x90: normales (`numNormals` en +0x8E).
    pub normals: Vec<SVector>,
    /// +0x94: animación con la que arranca (menor que 0, ninguna; `ObjDef_RelocAnims` la toma del
    /// archivo de animaciones).
    pub first_anim: i16,
    /// +0x9C: índice del hueso raíz en `Bsd::bones`.
    pub bones: Option<usize>,
    /// +0xA0
    pub height: i32,
    /// +0xA4: escala inicial (16.16).
    pub scale: [i32; 3],
    /// +0xB4: disparadores iniciales (`numTriggers` en +0xB0).
    pub triggers: Vec<AnimTrigger>,
    /// +0xC0: plantillas de las piezas (`numParts` en +0xBE).
    pub parts: Vec<ObjPart>,
    /// +0xC4: color de cada vértice (`numVerts` palabras).
    pub colors: Vec<u32>,
    /// +0xC8: banco de sonidos.
    pub sound_bank: u16,
    /// +0xD4, +0xD6: articulaciones del arma (atrás y boca); menor que 0, se hereda.
    pub throw_joint: i16,
    pub throw_joint2: i16,
    /// +0xD8: punto de salida en cada una.
    pub throw_point: [SVector; 2],
    /// +0xE8: id del padre del que hereda; `None` (−1) si no hereda.
    pub parent_id: Option<u32>,
    /// +0xEC: ids de los modelos que prestan su malla (−1, se heredan).
    pub alt_models: [i32; 4],
    /// +0xFC: tipo del objeto que se crea (`TYPE_*`; −1, se hereda).
    pub kind: i32,
    /// Los 0x100 bytes tal cual (con los desplazamientos del archivo).
    pub raw: Vec<u8>,
}

fn mesh_tri(r: &Reader, at: usize) -> Result<MeshTri, Error> {
    let b = r.bytes_at(at, 0x10)?;
    let v = u32::from_le_bytes([b[0xC], b[0xD], b[0xE], b[0xF]]);
    Ok(MeshTri {
        uv: [[b[0], b[1]], [b[4], b[5]], [b[8], b[9]]],
        clut: u16::from_le_bytes([b[2], b[3]]),
        tpage: u16::from_le_bytes([b[6], b[7]]),
        verts: tri_verts(v),
        top_bits: (v >> 30) as u8,
    })
}

fn tri_verts(v: u32) -> [u16; 3] {
    [
        (v & 0x3FF) as u16,
        (v >> 10 & 0x3FF) as u16,
        (v >> 20 & 0x3FF) as u16,
    ]
}

/// Lista con su número delante y `size` bytes por elemento.
fn counted<T>(
    r: &Reader,
    at: usize,
    size: usize,
    f: impl Fn(&Reader, usize) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    let n = count(r.i32_at(at)?, at)?;
    span(r, at + 4, n, size)?;
    (0..n).map(|i| f(r, at + 4 + i * size)).collect()
}

fn trigger(r: &Reader, at: usize) -> Result<AnimTrigger, Error> {
    let w = |o: usize| r.i32_at(at + o);
    Ok(AnimTrigger {
        flags: w(0)?,
        mode: w(4)?,
        buttons: r.u32_at(at + 8)?,
        edge: w(0xC)?,
        state_all: w(0x10)?,
        state_none: w(0x14)?,
        request_all: w(0x18)?,
        request_none: w(0x1C)?,
        script_all: w(0x20)?,
        script_none: w(0x24)?,
        op: [
            r.u32_at(at + 0x28)?,
            r.u32_at(at + 0x2C)?,
            r.u32_at(at + 0x30)?,
            r.u32_at(at + 0x34)?,
            r.u32_at(at + 0x38)?,
        ],
    })
}

fn part(r: &Reader, at: usize) -> Result<ObjPart, Error> {
    let w = |o: usize| r.i32_at(at + o);
    Ok(ObjPart {
        zone_mask: w(4)?,
        kind: w(8)?,
        base_kind: w(0xC)?,
        damage: w(0x10)?,
        base_damage: w(0x14)?,
        joint0: r.u16_at(at + 0x1C)?,
        joint1: r.u16_at(at + 0x1E)?,
        base_radius: w(0x30)?,
        radius: w(0x34)?,
        radius_sq: w(0x38)?,
        offset: svec(r, at + 0x40)?,
        raw: r.bytes_at(at, 0x48)?.to_vec(),
    })
}

fn anim_file(r: &Reader, at: usize) -> Result<AnimFile, Error> {
    let n = r.u16_at(at)? as usize;
    span(r, at + 8, n, 0x10)?;
    let anims = (0..n)
        .map(|i| {
            let d = at + 8 + i * 0x10;
            let num_cmds = r.u16_at(d + 0xA)? as usize;
            let cmds = r.u32_at(d + 0xC)? as usize;
            Ok(AnimDef {
                classes: r.i32_at(d)?,
                chance: r.u16_at(d + 4)?,
                pad6: r.bytes_at(d + 6, 4)?.try_into().expect("4 bytes"),
                cmds: u32s(r, at.saturating_add(cmds), num_cmds)?,
            })
        })
        .collect::<Result<_, Error>>()?;
    Ok(AnimFile {
        first_anim: r.u16_at(at + 4)?,
        anims,
    })
}

fn vert_file(r: &Reader, at: usize) -> Result<VertFile, Error> {
    let num_anims = count(r.i32_at(at)?, at)?;
    let mut corners = [[0; 4]; 8];
    for (i, c) in corners.iter_mut().enumerate() {
        *c = svec(r, at + 0x18 + i * 8)?;
    }
    let mut anims = Vec::new();
    let mut p = at + 0x58;
    for _ in 0..num_anims {
        let size = count(r.i32_at(p)?, p)?;
        let n = r.u16_at(p + 4)? as usize;
        let head = 8 + n * 0x18;
        if size < head {
            return Err(Error::bad(
                p,
                format!("animación de vértices de {size} bytes"),
            ));
        }
        let frames = (0..n)
            .map(|k| {
                let f = p + 8 + k * 0x18;
                // `ObjDef_RelocVerts`: del principio de la animación al de sus datos.
                let off = r.u16_at(f + 2)?;
                Ok(VertFrame {
                    data_off: if off == 0xFFFF {
                        off
                    } else {
                        off.wrapping_sub((head >> 2) as u16)
                    },
                    motion: PoseVec::from_word(r.u32_at(f + 4)?),
                    rot: [
                        r.i16_at(f + 0x10)?,
                        r.i16_at(f + 0x12)?,
                        r.i16_at(f + 0x14)?,
                    ],
                    raw: r.bytes_at(f, 0x18)?.to_vec(),
                })
            })
            .collect::<Result<_, Error>>()?;
        let data = r.bytes_at(p + head, size - head)?.to_vec();
        anims.push(VertAnim { frames, data });
        p = p
            .checked_add(size)
            .ok_or_else(|| Error::bad(p, "animación de vértices fuera del archivo"))?;
    }
    Ok(VertFile {
        num_verts: r.i32_at(at + 4)?,
        extent: svec(r, at + 8)?,
        unused10: svec(r, at + 0x10)?,
        corners,
        anims,
    })
}

impl ObjDef {
    pub(crate) fn parse(r: &Reader, at: usize, t: &Tables) -> Result<ObjDef, Error> {
        let num_verts = r.u16_at(at + 0x8C)? as usize;
        let num_normals = r.u16_at(at + 0x8E)? as usize;
        let section = |o: usize, size: usize, len: usize| -> Result<Option<usize>, Error> {
            off_m1(r, at + o)?
                .map(|off| index(off, size, len, at + o))
                .transpose()
        };
        let anim = match off_m1(r, at + 8)? {
            None => None,
            Some(p) => {
                let n = r.u16_at(p)? as usize;
                span(r, p + 4, n, 4)?;
                let list = (0..n)
                    .map(|i| {
                        let e = p + 4 + i * 4;
                        off_m1(r, e)?
                            .map(|off| index(off, 8, t.anims, e))
                            .transpose()
                    })
                    .collect::<Result<_, Error>>()?;
                Some(list)
            }
        };
        let tris = |o: usize| -> Result<Option<Vec<MeshTri>>, Error> {
            off0(r, at + o)?
                .map(|p| counted(r, p, 0x10, mesh_tri))
                .transpose()
        };
        let list = |o: usize, n: usize, size: usize| -> Result<Option<usize>, Error> {
            let p = off0(r, at + o)?;
            if let Some(p) = p {
                span(r, p, n, size)?;
            }
            Ok(p)
        };
        let verts = list(0x88, num_verts, 8)?;
        let normals = list(0x90, num_normals, 8)?;
        let colors = list(0xC4, num_verts, 4)?;
        let num_triggers = count(r.i32_at(at + 0xB0)?, at + 0xB0)?;
        let triggers = list(0xB4, num_triggers, 0x3C)?;
        let num_parts = r.u16_at(at + 0xBE)? as usize;
        let parts = list(0xC0, num_parts, 0x48)?;
        let mut corners = [[0; 4]; 8];
        for (i, c) in corners.iter_mut().enumerate() {
            *c = svec(r, at + 0x44 + i * 8)?;
        }
        Ok(ObjDef {
            id: r.u32_at(at)?,
            vert_file: off0(r, at + 4)?.map(|p| vert_file(r, p)).transpose()?,
            anim,
            anim_file: off0(r, at + 0xC)?.map(|p| anim_file(r, p)).transpose()?,
            unused20: r.i32_at(at + 0x20)?,
            unused24: off0(r, at + 0x24)?,
            unused28: r.i32_at(at + 0x28)?,
            tris: tris(0x2C)?,
            tris_colored: off0(r, at + 0x30)?
                .map(|p| counted(r, p, 4, |r, a| Ok(tri_verts(r.u32_at(a)?))))
                .transpose()?,
            tris_first: tris(0x34)?,
            skin_mesh: section(0x38, 8, t.skin_meshes)?,
            extent: svec(r, at + 0x3C)?,
            corners,
            skin_verts: section(0x84, 8, t.skin_vert_sets)?,
            verts: verts.map_or(Ok(Vec::new()), |p| svecs(r, p, num_verts))?,
            normals: normals.map_or(Ok(Vec::new()), |p| svecs(r, p, num_normals))?,
            first_anim: r.i16_at(at + 0x94)?,
            bones: section(0x9C, 0x14, t.bones)?,
            height: r.i32_at(at + 0xA0)?,
            scale: [
                r.i32_at(at + 0xA4)?,
                r.i32_at(at + 0xA8)?,
                r.i32_at(at + 0xAC)?,
            ],
            triggers: triggers.map_or(Ok(Vec::new()), |p| {
                (0..num_triggers)
                    .map(|i| trigger(r, p + i * 0x3C))
                    .collect()
            })?,
            parts: parts.map_or(Ok(Vec::new()), |p| {
                (0..num_parts).map(|i| part(r, p + i * 0x48)).collect()
            })?,
            colors: colors.map_or(Ok(Vec::new()), |p| u32s(r, p, num_verts))?,
            sound_bank: r.u16_at(at + 0xC8)?,
            throw_joint: r.i16_at(at + 0xD4)?,
            throw_joint2: r.i16_at(at + 0xD6)?,
            throw_point: [svec(r, at + 0xD8)?, svec(r, at + 0xE0)?],
            parent_id: match r.i32_at(at + 0xE8)? {
                -1 => None,
                v => Some(v as u32),
            },
            alt_models: [
                r.i32_at(at + 0xEC)?,
                r.i32_at(at + 0xF0)?,
                r.i32_at(at + 0xF4)?,
                r.i32_at(at + 0xF8)?,
            ],
            kind: r.i32_at(at + 0xFC)?,
            raw: r.bytes_at(at, super::OBJ_DEF_SIZE)?.to_vec(),
        })
    }

    /// La geometría estática del modelo: sus vértices (sin escalar: `scale` es la escala inicial
    /// del objeto, en 16.16) y los triángulos texturados de `tris_first` y `tris`, en ese orden, con
    /// su (u, v) por vértice, paleta y página. Las caras con algún índice fuera de los vértices se
    /// omiten. `None` si el modelo no trae vértices o triángulos texturados propios (los modelos con
    /// piel van por `skin_mesh`, y los que heredan geometría la tienen en su padre).
    pub fn mesh(&self) -> Option<Mesh> {
        let n = self.verts.len();
        let first = self.tris_first.iter().flatten().map(|t| (t, true));
        let rest = self.tris.iter().flatten().map(|t| (t, false));
        let faces: Vec<MeshFace> = first
            .chain(rest)
            .filter(|(t, _)| t.verts.iter().all(|&v| (v as usize) < n))
            .map(|(t, first)| MeshFace {
                verts: t.verts,
                uv: t.uv,
                clut: t.clut,
                tpage: t.tpage,
                first,
            })
            .collect();
        if n == 0 || faces.is_empty() {
            return None;
        }
        Some(Mesh {
            positions: self.verts.iter().map(|v| [v[0], v[1], v[2]]).collect(),
            colors: self.colors.clone(),
            faces,
        })
    }
}

/// Resuelve la herencia entre definiciones como `LoadScene` (0x80087308, `load_scene.c:690`): en el
/// orden de la tabla, cada una con padre toma de él lo que trae a 0 (o a −1 donde ese es el vacío). Va
/// sobre las ya resueltas: un padre anterior en la tabla pasa también lo que heredó. Sin archivo de
/// vértices (en el disco, ninguna lo trae) se toman siempre los vértices, normales y esquinas del
/// padre. Un padre que no existe deja la definición como está (el original tomaría la última).
pub fn inherit(defs: &mut [ObjDef]) {
    for i in 0..defs.len() {
        let Some(pid) = defs[i].parent_id else {
            continue;
        };
        let Some(j) = defs.iter().position(|d| d.id == pid) else {
            continue;
        };
        let src = defs[j].clone();
        let def = &mut defs[i];
        if def.triggers.is_empty() {
            def.triggers = src.triggers.clone();
        }
        if def.height == 0 {
            def.height = src.height;
        }
        if def.scale == [0; 3] {
            def.scale = src.scale;
        }
        if def.sound_bank == 0 {
            def.sound_bank = src.sound_bank;
        }
        if def.vert_file.is_none() {
            def.vert_file = src.vert_file.clone();
            def.extent = src.extent;
            def.corners = src.corners;
            def.verts = src.verts.clone();
            def.normals = src.normals.clone();
        }
        if def.anim_file.is_none() {
            def.anim_file = src.anim_file.clone();
            def.first_anim = src.first_anim;
        }
        if def.throw_joint < 0 {
            def.throw_joint = src.throw_joint;
            def.throw_point[0] = src.throw_point[0];
            if def.throw_joint < 0 {
                def.throw_joint2 = src.throw_joint2;
                def.throw_point[1] = src.throw_point[1];
            }
        }
        if def.parts.is_empty() {
            def.parts = src.parts.clone();
        }
        if def.anim.is_none() {
            def.anim = src.anim.clone();
        }
        if def.unused20 == 0 {
            def.unused20 = src.unused20;
        }
        if def.unused24.is_none() {
            def.unused24 = src.unused24;
        }
        if def.unused28 == 0 {
            def.unused28 = src.unused28;
        }
        if def.tris.is_none() {
            def.tris = src.tris.clone();
        }
        if def.tris_colored.is_none() {
            def.tris_colored = src.tris_colored.clone();
        }
        if def.tris_first.is_none() {
            def.tris_first = src.tris_first.clone();
        }
        if def.skin_mesh.is_none() {
            def.skin_mesh = src.skin_mesh;
        }
        if def.skin_verts.is_none() {
            def.skin_verts = src.skin_verts;
        }
        if def.bones.is_none() {
            def.bones = src.bones;
        }
        if def.colors.is_empty() {
            def.colors = src.colors.clone();
        }
        if def.kind == -1 {
            def.kind = src.kind;
        }
        if def.alt_models.contains(&-1) {
            def.alt_models = src.alt_models;
        }
    }
}

/// Principios de los bloques a los que apunta una `ObjDef` (para acotar las secciones vecinas).
pub(crate) fn data_starts(r: &Reader, at: usize) -> Result<Vec<usize>, Error> {
    let mut v = Vec::new();
    for o in [
        0x4, 0xC, 0x24, 0x2C, 0x30, 0x34, 0x88, 0x90, 0xB4, 0xC0, 0xC4,
    ] {
        v.extend(off0(r, at + o)?);
    }
    v.extend(off_m1(r, at + 8)?);
    Ok(v)
}
