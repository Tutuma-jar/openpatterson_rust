//! Entidades de la escena (`SceneDef.entities`): `EntityHdr` (número en +0, tabla de `Entity` de
//! 8 bytes desde +0x10, `level.h:1941`) y, detrás de la tabla, las definiciones (`EntityDef` y sus
//! extensiones por clase, `level.h:1391-1501`). `Entity.def` cuenta desde el principio de las
//! definiciones y los punteros de cada `EntityDef`, desde la propia definición (`Scene_InitEntities`
//! 0x8007529C, `Entity_RelocBase` 0x80075120, `spawn.c`).
//!
//! Lo que el decomp no nombra: la palabra de +0x4 de cada definición es su tamaño en bytes (igual a
//! la distancia hasta la siguiente en los 94 `.BSD`, y las de clase 0 miden 0x34 o 0x38, menos que
//! la cabecera común), y la de +0x8 queda sin interpretar en `raw`. Las tres palabras de +0x4 de
//! `EntityHdr` tampoco las lee nadie. Los `.BSD` de personajes y armas de LEVEL2P traen una sección
//! de entidades (copia de la del nivel de donde salieron) que el juego no usa; se lee igual.

use super::{SVector, count, counted_u32s, off0, span, svec};
use crate::Error;
use crate::reader::Reader;
use crate::tim::shift;

/// La sección de entidades.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entities {
    /// +0x4: tres palabras que nadie lee.
    pub header: [i32; 3],
    pub list: Vec<Entity>,
}

/// Una entidad: una cosa que la escena coloca en el nivel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entity {
    /// `ENT_*` (0 en el archivo).
    pub flags: i32,
    /// Desplazamiento de su definición desde el principio de las definiciones.
    pub def_offset: usize,
    pub def: EntityDef,
}

/// Definición de una entidad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityDef {
    /// +0x0: tipo (hash: `ETYPE_*`).
    pub kind: u32,
    /// +0xC: clase 0–6 (`ECLASS_*`): 2 y 6, objeto del escenario; 3, enemigo; 4, recogible.
    pub klass: i32,
    /// +0x10: posición en unidades del mundo.
    pub pos: SVector,
    /// +0x18: ángulos.
    pub rot: SVector,
    /// Mensajes, etiquetas, guion y extensión de clase: solo en las clases 1–6, las que
    /// `Scene_InitEntities` reubica.
    pub script: Option<ScriptLists>,
    /// La definición entera (su tamaño es la palabra de +0x4), con los desplazamientos del archivo.
    pub raw: Vec<u8>,
}

/// La parte común de las clases 1–6 desde +0x20 y su extensión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptLists {
    /// +0x20: banderas del guion de la entidad.
    pub script_flags: [u8; 8],
    /// +0x28: variable 0 del guion.
    pub var0: i16,
    /// +0x2A: caja del volumen (ancho, alto, fondo), o radio y alto de una escalera.
    pub size: [i16; 3],
    /// +0x30: bits de las variables 14–17 (bit 3: vuelve a salir).
    pub bits: u8,
    /// +0x32, +0x34, +0x36: variables 4, 5 y 18.
    pub var4: i16,
    pub var5: i16,
    pub var18: i16,
    /// +0x38…+0x44: mensajes que manda al entrar y salir un jugador u otro objeto.
    pub on_enter_player: Vec<u32>,
    pub on_leave_player: Vec<u32>,
    pub on_enter_other: Vec<u32>,
    pub on_leave_other: Vec<u32>,
    /// +0x48: etiquetas, ordenadas, con el grupo en los 16 bits altos.
    pub tags: Vec<u32>,
    /// +0x4C: mensajes al pulsar la acción.
    pub on_action: Vec<u32>,
    /// +0x50: desplazamiento (desde la definición) que se reubica y nadie lee; formato desconocido
    /// (uno en todo el disco).
    pub ptr50: Option<usize>,
    /// +0x54: guion de un disparador (índice en la tabla de mensajes; −1, ninguno).
    pub script: i32,
    pub class: ClassExt,
}

/// Lo que sigue a la cabecera común según la clase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClassExt {
    /// Clase 1: nada más.
    Base,
    /// Clases 2 y 6 (`EntityDefProp`): objeto del escenario.
    Prop {
        offscreen: bool,
        health: u8,
        drop_amount: u8,
        offscreen_frames: i16,
        /// +0x60: lista contada de ids de `ObjDef` (sin el número delante): el primero es el que se
        /// crea.
        obj_defs: Vec<u32>,
        script: i32,
        drop_kind: u32,
        /// +0x6C: solo en la clase 6.
        x6c: Option<i32>,
    },
    /// Clase 3 (`EntityDefEnemy`).
    Enemy {
        offscreen: bool,
        aim_skill: u8,
        health: u8,
        drop_amount: u8,
        spread: u8,
        damage: u8,
        offscreen_frames: i16,
        fov: i16,
        detect_range: i16,
        sight_range: i16,
        /// +0x74: lista contada (sin el número delante): el id del `ObjDef` y las claves de su equipo.
        obj_defs: Vec<u32>,
        script: i32,
        drop_kind: u32,
    },
    /// Clase 4 (`EntityDefPickup`).
    Pickup {
        offscreen: bool,
        amount: u8,
        offscreen_frames: i16,
        /// Tipo (hash) del recogible.
        kind: u32,
        script: i32,
    },
    /// Clase 5 (`EntityDef5`): un `s32`.
    Class5 { x58: i32 },
}

impl ClassExt {
    /// Bytes que ocupa la definición de cada clase hasta el final de su extensión.
    fn min_size(klass: i32) -> usize {
        match klass {
            2 => 0x6C,
            6 => 0x70,
            3 => 0x80,
            4 => 0x68,
            5 => 0x5C,
            _ => 0x58,
        }
    }

    fn parse(r: &Reader, klass: i32) -> Result<ClassExt, Error> {
        let list = |at: usize| -> Result<Vec<u32>, Error> {
            off0(r, at)?.map_or(Ok(Vec::new()), |p| counted_u32s(r, p))
        };
        // Bit 0 de +0x58 en las clases 2, 3, 4 y 6.
        let offscreen = || -> Result<bool, Error> { Ok(r.u8_at(0x58)? & 1 != 0) };
        Ok(match klass {
            2 | 6 => ClassExt::Prop {
                offscreen: offscreen()?,
                health: r.u8_at(0x5C)?,
                drop_amount: r.u8_at(0x5D)?,
                offscreen_frames: r.i16_at(0x5E)?,
                obj_defs: list(0x60)?,
                script: r.i32_at(0x64)?,
                drop_kind: r.u32_at(0x68)?,
                x6c: if klass == 6 {
                    Some(r.i32_at(0x6C)?)
                } else {
                    None
                },
            },
            3 => ClassExt::Enemy {
                offscreen: offscreen()?,
                aim_skill: r.u8_at(0x5B)?,
                health: r.u8_at(0x61)?,
                drop_amount: r.u8_at(0x62)?,
                spread: r.u8_at(0x63)?,
                damage: r.u8_at(0x64)?,
                offscreen_frames: r.i16_at(0x68)?,
                fov: r.i16_at(0x6A)?,
                detect_range: r.i16_at(0x6C)?,
                sight_range: r.i16_at(0x70)?,
                obj_defs: list(0x74)?,
                script: r.i32_at(0x78)?,
                drop_kind: r.u32_at(0x7C)?,
            },
            4 => ClassExt::Pickup {
                offscreen: offscreen()?,
                amount: r.u8_at(0x5C)?,
                offscreen_frames: r.i16_at(0x5E)?,
                kind: r.u32_at(0x60)?,
                script: r.i32_at(0x64)?,
            },
            5 => ClassExt::Class5 {
                x58: r.i32_at(0x58)?,
            },
            _ => ClassExt::Base,
        })
    }
}

impl EntityDef {
    /// Lee una definición en `at` (desde `SceneDef`).
    fn parse(file: &Reader, at: usize) -> Result<EntityDef, Error> {
        let head = file.bytes_at(at, 8)?;
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if size < 0x20 {
            return Err(Error::bad(
                at + 4,
                format!("definición de 0x{size:X} bytes"),
            ));
        }
        let raw = file.bytes_at(at, size)?.to_vec();
        Self::parse_raw(raw).map_err(|e| shift(e, at))
    }

    fn parse_raw(raw: Vec<u8>) -> Result<EntityDef, Error> {
        let r = Reader::new(&raw);
        let klass = r.i32_at(0xC)?;
        let script = if (1..=6).contains(&klass) {
            if raw.len() < ClassExt::min_size(klass) {
                return Err(Error::bad(
                    4,
                    format!("clase {klass} en una definición de 0x{:X} bytes", raw.len()),
                ));
            }
            let list = |at: usize| -> Result<Vec<u32>, Error> {
                off0(&r, at)?.map_or(Ok(Vec::new()), |p| counted_u32s(&r, p))
            };
            Some(ScriptLists {
                script_flags: r.bytes_at(0x20, 8)?.try_into().expect("8 bytes"),
                var0: r.i16_at(0x28)?,
                size: [r.i16_at(0x2A)?, r.i16_at(0x2C)?, r.i16_at(0x2E)?],
                bits: r.u8_at(0x30)?,
                var4: r.i16_at(0x32)?,
                var5: r.i16_at(0x34)?,
                var18: r.i16_at(0x36)?,
                on_enter_player: list(0x38)?,
                on_leave_player: list(0x3C)?,
                on_enter_other: list(0x40)?,
                on_leave_other: list(0x44)?,
                tags: list(0x48)?,
                on_action: list(0x4C)?,
                ptr50: off0(&r, 0x50)?,
                script: r.i32_at(0x54)?,
                class: ClassExt::parse(&r, klass)?,
            })
        } else {
            None
        };
        Ok(EntityDef {
            kind: r.u32_at(0)?,
            klass,
            pos: svec(&r, 0x10)?,
            rot: svec(&r, 0x18)?,
            script,
            raw,
        })
    }
}

impl Entities {
    pub(crate) fn parse(r: &Reader, at: usize) -> Result<Entities, Error> {
        let n = count(r.i32_at(at)?, at)?;
        let header = [r.i32_at(at + 4)?, r.i32_at(at + 8)?, r.i32_at(at + 0xC)?];
        span(r, at + 0x10, n, 8)?;
        let data = at + 0x10 + n * 8;
        let list = (0..n)
            .map(|i| {
                let e = at + 0x10 + i * 8;
                let def_offset = r.u32_at(e + 4)? as usize;
                Ok(Entity {
                    flags: r.i32_at(e)?,
                    def_offset,
                    def: EntityDef::parse(
                        r,
                        data.checked_add(def_offset)
                            .ok_or_else(|| Error::bad(e + 4, "definición fuera del archivo"))?,
                    )?,
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Entities { header, list })
    }
}
