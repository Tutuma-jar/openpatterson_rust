//! Escena de un nivel (`.BSD`): la cabecera `SceneDef`, los modelos (`ObjDef`), las animaciones y
//! esqueletos que comparten, las entidades que colocan cosas en el mapa, los puntos, los conjuntos de
//! propiedades, las rutas de la IA y la tabla de mensajes con los guiones.
//!
//! **Sector 0: la tabla de partes.** Un `s32` con el número de partes y el tamaño en bytes de cada
//! una. Cada parte es un prefijo del archivo desde el sector 1: `CdLoadFileBestFit` (0x8004A374,
//! `cd.c:554-602`) reserva la de mayor índice que cabe en memoria (`Mem_AllocFromSizes`) y
//! `LoadScene` (0x80087308, `load_scene.c:568`) carga entonces `índice + 1` `ObjDef`: las partes
//! menores dejan fuera las últimas definiciones, cuyos datos van al final del archivo. La mayor es
//! el archivo entero, y es la que se lee aquí. Todos los desplazamientos del `.BSD` cuentan desde el
//! sector 1 (0x800), donde empieza `SceneDef`.
//!
//! **Detrás de `SceneDef`** (0x5A4 bytes, `level.h:1310`) va una palabra y las `ObjDef` (0x100
//! bytes, `level.h:2311`). `LoadScene` no lee la palabra (cuenta `parte + 1`), pero en los 94
//! `.BSD` del disco vale el número de partes más uno, y `LoadExtraObjDefs` (LEVEL2P 0x800867C0,
//! `load_scene.c:465`) sí la usa como `numDefs`: los `.BSD` de personajes y armas de
//! `DATA\TWOPLAYR` son el mismo formato (`ExtraDefsFile`, `level.h:2361`), así que un solo parser
//! vale para los dos.
//!
//! Los campos que el juego reubica (`inlines.h:258-281`; tabla en `docs/motor/plataforma.md`) se
//! resuelven aquí a índices y vectores: `RELOC`/`RELOC_FIELD` usan 0 como nulo y `RELOC_OR_NULL` y
//! `RELOC_SECTION`, −1; los de `RELOC_SECTION` cuentan desde el principio de su sección de
//! `SceneDef`. Nada se reubica en memoria.

mod entity;
pub mod guion;
mod level;
mod objdef;
pub mod pose;
mod scene;
mod skel;

pub use entity::{ClassExt, Entities, Entity, EntityDef, ScriptLists};
pub use level::{MsgTable, Path, PathPoint, Points, PropertySet, ScenePoint, Script};
pub use objdef::{
    AnimDef, AnimFile, AnimOpHead, AnimTrigger, Mesh, MeshFace, MeshTri, ObjDef, ObjPart, VertAnim,
    VertFile, VertFrame,
};
pub use scene::{SceneDef, Sections};
pub use skel::{
    Bone, PoseAnim, PoseFrame, PoseVec, Quat, SkinMesh, SkinPoly, SkinVertSet, packed_words,
    unpack_quats,
};

use crate::Error;
use crate::reader::Reader;
use crate::tim::shift;

/// Tamaño de un sector: la tabla de partes ocupa el primero.
pub const SECTOR: usize = 0x800;
/// Tamaño de `SceneDef`.
pub const SCENE_DEF_SIZE: usize = 0x5A4;
/// Tamaño de una `ObjDef`.
pub const OBJ_DEF_SIZE: usize = 0x100;

/// Un vector de la PS1 (`SVECTOR`): x, y, z y el relleno.
pub type SVector = [i16; 4];

/// Una escena entera.
#[derive(Debug, Clone, PartialEq)]
pub struct Bsd {
    /// Tamaño en bytes de cada parte (prefijo del archivo desde el sector 1).
    pub parts: Vec<u32>,
    pub scene: SceneDef,
    /// La palabra que sigue a `SceneDef`: número de `ObjDef`.
    pub num_defs: u32,
    pub obj_defs: Vec<ObjDef>,
    /// Animaciones con esqueleto (`SceneDef.anims`); las listas de `ObjDef::anim` apuntan aquí.
    pub anims: Vec<PoseAnim>,
    /// Fotogramas de esas animaciones (`SceneDef.animKeys`).
    pub anim_keys: Vec<PoseFrame>,
    /// Huesos (`SceneDef.bones`).
    pub bones: Vec<Bone>,
    /// Mallas con esqueleto (`SceneDef.skinMeshes`, con sus polígonos).
    pub skin_meshes: Vec<SkinMesh>,
    /// Vértices de las mallas con esqueleto, por hueso (`SceneDef.skinVertSets`).
    pub skin_vert_sets: Vec<SkinVertSet>,
    pub entities: Option<Entities>,
    pub points: Option<Points>,
    /// `None` si la sección falta o empieza por −1 («no property sets»).
    pub property_sets: Option<Vec<PropertySet>>,
    pub msg_table: Option<MsgTable>,
    pub paths: Vec<Path>,
}

impl Bsd {
    pub fn parse(data: &[u8]) -> Result<Bsd, Error> {
        let r = Reader::new(data);
        let n = r.i32_at(0)?;
        if !(0..=(SECTOR as i32 - 4) / 4).contains(&n) {
            return Err(Error::bad(0, format!("{n} partes")));
        }
        let parts = (0..n as usize)
            .map(|i| r.u32_at(4 + i * 4))
            .collect::<Result<Vec<_>, _>>()?;
        if data.len() < SECTOR {
            return Err(Error::Eof {
                offset: 0,
                need: SECTOR,
                len: data.len(),
            });
        }
        parse_body(&data[SECTOR..], parts).map_err(|e| shift(e, SECTOR))
    }

    /// Resuelve la herencia entre las definiciones de objeto, como al cargar la escena (ver
    /// `objdef::inherit`).
    pub fn inherit(&mut self) {
        objdef::inherit(&mut self.obj_defs);
    }

    /// Índice de la `ObjDef` con ese id, como `ObjDef_Find`. Con el id −1 (0xFFFFFFFF) no busca y
    /// da «no está», aunque haya definiciones de relleno con ese id (`objects.c`).
    pub fn obj_def_find(&self, id: u32) -> Option<usize> {
        if id == u32::MAX {
            return None;
        }
        self.obj_defs.iter().position(|d| d.id == id)
    }

    /// Busca una `ObjDef` por su id, como `ObjDef_Find` (ver [`Bsd::obj_def_find`]).
    pub fn obj_def(&self, id: u32) -> Option<&ObjDef> {
        self.obj_def_find(id).map(|i| &self.obj_defs[i])
    }

    /// Añade las `ObjDef` de un `.BSD` de personajes o de armas de `DATA\TWOPLAYR` detrás de las del
    /// nivel (`LoadExtraObjDefs`): [`Bsd::obj_def`] busca antes en las del nivel, como `ObjDef_Find`.
    /// Sus animaciones, huesos y mallas pasan detrás de los del nivel, con los índices corridos.
    pub fn anadir_extra(&mut self, otro: Bsd) {
        let (anims, keys, bones, meshes, sets) = (
            self.anims.len(),
            self.anim_keys.len(),
            self.bones.len(),
            self.skin_meshes.len(),
            self.skin_vert_sets.len(),
        );
        self.anim_keys.extend(otro.anim_keys);
        self.anims.extend(otro.anims.into_iter().map(|mut a| {
            a.first_key = a.first_key.map(|k| k + keys);
            a
        }));
        self.bones.extend(otro.bones.into_iter().map(|mut b| {
            b.child = b.child.map(|k| k + bones);
            b.sibling = b.sibling.map(|k| k + bones);
            b
        }));
        self.skin_meshes.extend(otro.skin_meshes);
        self.skin_vert_sets.extend(otro.skin_vert_sets);
        self.obj_defs.extend(otro.obj_defs.into_iter().map(|mut d| {
            if let Some(l) = &mut d.anim {
                for a in l.iter_mut().flatten() {
                    *a += anims;
                }
            }
            d.skin_mesh = d.skin_mesh.map(|k| k + meshes);
            d.skin_verts = d.skin_verts.map(|k| k + sets);
            d.bones = d.bones.map(|k| k + bones);
            d
        }));
    }
}

fn parse_body(s: &[u8], parts: Vec<u32>) -> Result<Bsd, Error> {
    let r = Reader::new(s);
    let scene = SceneDef::parse(&r)?;
    let num_defs = r.u32_at(SCENE_DEF_SIZE)?;
    let defs_at = SCENE_DEF_SIZE + 4;
    span(&r, defs_at, num_defs as usize, OBJ_DEF_SIZE)?;
    let sec = &scene.sections;

    let anim_keys = skel::parse_keys(&r, sec)?;
    let anims = skel::parse_anims(&r, sec, anim_keys.len())?;
    let bones = skel::parse_bones(&r, sec)?;
    let skin_meshes = skel::parse_skin_meshes(&r, sec)?;
    let skin_vert_sets = skel::parse_skin_vert_sets(&r, sec)?;

    let tables = objdef::Tables {
        anims: anims.len(),
        bones: bones.len(),
        skin_meshes: skin_meshes.len(),
        skin_vert_sets: skin_vert_sets.len(),
    };
    let mut obj_defs = Vec::with_capacity(num_defs as usize);
    let mut starts = scene.section_starts();
    starts.push(defs_at + num_defs as usize * OBJ_DEF_SIZE);
    for i in 0..num_defs as usize {
        let at = defs_at + i * OBJ_DEF_SIZE;
        let def = ObjDef::parse(&r, at, &tables)?;
        starts.extend(objdef::data_starts(&r, at)?);
        obj_defs.push(def);
    }
    starts.sort_unstable();
    starts.dedup();
    let ends = Ends(starts);

    let entities = sec.entities.map(|at| Entities::parse(&r, at)).transpose()?;
    let points = sec.points.map(|at| Points::parse(&r, at)).transpose()?;
    let property_sets = match sec.property_sets {
        Some(at) => level::parse_property_sets(&r, at)?,
        None => None,
    };
    let msg_table = sec
        .msg_table
        .map(|at| MsgTable::parse(&r, at, ends.after(at, s.len())))
        .transpose()?;
    let paths = match sec.paths {
        Some(at) => level::parse_paths(&r, at)?,
        None => Vec::new(),
    };
    Ok(Bsd {
        parts,
        scene,
        num_defs,
        obj_defs,
        anims,
        anim_keys,
        bones,
        skin_meshes,
        skin_vert_sets,
        entities,
        points,
        property_sets,
        msg_table,
        paths,
    })
}

/// Principios de todos los bloques conocidos, ordenados: el final de un bloque de largo no escrito
/// (los guiones) es el principio del siguiente.
struct Ends(Vec<usize>);

impl Ends {
    fn after(&self, at: usize, len: usize) -> usize {
        self.0.iter().copied().find(|&s| s > at).unwrap_or(len)
    }
}

/// Comprueba que caben `n` elementos de `size` bytes desde `at`.
pub(crate) fn span(r: &Reader, at: usize, n: usize, size: usize) -> Result<(), Error> {
    match n.checked_mul(size).and_then(|l| at.checked_add(l)) {
        Some(end) if end <= r.len() => Ok(()),
        _ => Err(Error::Eof {
            offset: at,
            need: n.saturating_mul(size),
            len: r.len(),
        }),
    }
}

/// Un número de elementos que no puede ser negativo.
pub(crate) fn count(v: i32, at: usize) -> Result<usize, Error> {
    usize::try_from(v).map_err(|_| Error::bad(at, format!("cuenta negativa {v}")))
}

/// Desplazamiento de `RELOC`: 0, ninguno.
pub(crate) fn off0(r: &Reader, at: usize) -> Result<Option<usize>, Error> {
    match r.i32_at(at)? {
        0 => Ok(None),
        v if v > 0 => Ok(Some(v as usize)),
        v => Err(Error::bad(at, format!("desplazamiento {v}"))),
    }
}

/// Desplazamiento de `RELOC_OR_NULL` o `RELOC_SECTION`: −1, ninguno.
pub(crate) fn off_m1(r: &Reader, at: usize) -> Result<Option<usize>, Error> {
    match r.i32_at(at)? {
        -1 => Ok(None),
        v if v >= 0 => Ok(Some(v as usize)),
        v => Err(Error::bad(at, format!("desplazamiento {v}"))),
    }
}

/// Pasa un desplazamiento en bytes dentro de una tabla a índice, comprobando que cae en una entrada.
pub(crate) fn index(off: usize, size: usize, len: usize, at: usize) -> Result<usize, Error> {
    if off % size != 0 || off / size >= len {
        return Err(Error::bad(
            at,
            format!("0x{off:X} no es una entrada de una tabla de {len} × 0x{size:X}"),
        ));
    }
    Ok(off / size)
}

pub(crate) fn svec(r: &Reader, at: usize) -> Result<SVector, Error> {
    Ok([
        r.i16_at(at)?,
        r.i16_at(at + 2)?,
        r.i16_at(at + 4)?,
        r.i16_at(at + 6)?,
    ])
}

pub(crate) fn svecs(r: &Reader, at: usize, n: usize) -> Result<Vec<SVector>, Error> {
    span(r, at, n, 8)?;
    (0..n).map(|i| svec(r, at + i * 8)).collect()
}

pub(crate) fn u32s(r: &Reader, at: usize, n: usize) -> Result<Vec<u32>, Error> {
    span(r, at, n, 4)?;
    (0..n).map(|i| r.u32_at(at + i * 4)).collect()
}

/// Lista con su número delante (`s32` y `n` palabras).
pub(crate) fn counted_u32s(r: &Reader, at: usize) -> Result<Vec<u32>, Error> {
    let n = count(r.i32_at(at)?, at)?;
    u32s(r, at + 4, n)
}

#[cfg(test)]
pub(crate) mod tests;
