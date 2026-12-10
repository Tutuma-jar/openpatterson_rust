//! Las secciones del nivel que no son modelos: puntos (`PointHdr`/`ScenePoint`, `level.h:1091-1107`),
//! conjuntos de propiedades (`LoadPropertySets` 0x80086F98, `load_scene.c:356`), rutas de la IA
//! (`LoadPaths` 0x8007540C, `spawn.c:368`) y la tabla de mensajes con los guiones (`MsgTable`,
//! `level.h:3550`; `Script`, `script.c:11-20`).

use super::{SVector, count, span, svec};
use crate::Error;
use crate::reader::Reader;
use crate::tim::shift;

/// La sección de puntos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Points {
    /// +0x4: nadie lo lee.
    pub unused4: i32,
    pub points: Vec<ScenePoint>,
}

/// Un punto de la escena (0x34 bytes): un sitio al que la IA manda a un objeto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenePoint {
    pub script_var: i32,
    /// Identificador.
    pub id: i32,
    /// Dato que solo leen los guiones.
    pub script_param: i32,
    /// Clases de objeto que pueden usarlo, por bits.
    pub kind: i32,
    /// Lado por el que se entra (1, 2; 4, directo).
    pub side: i32,
    pub pos: SVector,
    pub rot: SVector,
    pub dir: SVector,
    /// Índice de su entidad.
    pub entity: i32,
    /// Handle del que lo ocupa (en el archivo, lo que haya).
    pub h_user: i32,
}

impl Points {
    pub(crate) fn parse(r: &Reader, at: usize) -> Result<Points, Error> {
        let n = count(r.i32_at(at)?, at)?;
        span(r, at + 8, n, 0x34)?;
        let points = (0..n)
            .map(|i| {
                let p = at + 8 + i * 0x34;
                let w = |o: usize| r.i32_at(p + o);
                Ok(ScenePoint {
                    script_var: w(0)?,
                    id: w(4)?,
                    script_param: w(8)?,
                    kind: w(0xC)?,
                    side: w(0x10)?,
                    pos: svec(r, p + 0x14)?,
                    rot: svec(r, p + 0x1C)?,
                    dir: svec(r, p + 0x24)?,
                    entity: w(0x2C)?,
                    h_user: w(0x30)?,
                })
            })
            .collect::<Result<_, Error>>()?;
        Ok(Points {
            unused4: r.i32_at(at + 4)?,
            points,
        })
    }
}

/// Conjunto de propiedades: los volúmenes (entidades) que toca una celda de la escena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertySet {
    /// +0x1: relleno.
    pub pad: u8,
    /// Número de entidad de cada volumen (su número es 0xFF menos el primer byte).
    pub ents: Vec<i16>,
}

/// Palabra N (−1, ninguno) y N + 1 conjuntos seguidos.
pub(crate) fn parse_property_sets(
    r: &Reader,
    at: usize,
) -> Result<Option<Vec<PropertySet>>, Error> {
    let n = r.i32_at(at)?;
    if n == -1 {
        return Ok(None);
    }
    let n = count(n, at)? + 1;
    span(r, at + 4, n, 2)?;
    let mut sets = Vec::with_capacity(n);
    let mut p = at + 4;
    for _ in 0..n {
        let k = 0xFF - r.u8_at(p)? as usize;
        span(r, p + 2, k, 2)?;
        let ents = (0..k)
            .map(|i| r.i16_at(p + 2 + i * 2))
            .collect::<Result<_, _>>()?;
        sets.push(PropertySet {
            pad: r.u8_at(p + 1)?,
            ents,
        });
        p += 2 + k * 2;
    }
    Ok(Some(sets))
}

/// Un punto de una ruta (0x14 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathPoint {
    pub pos: [i16; 3],
    /// +0x6: 14 bytes que el decomp no nombra.
    pub raw: Vec<u8>,
}

/// Una ruta de la IA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path {
    /// Clave con la que se busca (`Path_FindByKey`).
    pub key: u16,
    pub points: Vec<PathPoint>,
}

/// Número de rutas en un `s8` y un byte; por ruta, número de puntos (`s8`) y un byte, los puntos y
/// la clave (`u16`) con dos bytes más. Una cuenta negativa no es válida.
pub(crate) fn parse_paths(r: &Reader, at: usize) -> Result<Vec<Path>, Error> {
    let n = count(r.i8_at(at)? as i32, at)?;
    let mut p = at + 2;
    let mut paths = Vec::with_capacity(n);
    for _ in 0..n {
        let c = count(r.i8_at(p)? as i32, p)?;
        p += 2;
        span(r, p, c, 0x14)?;
        let points = (0..c)
            .map(|i| {
                let q = p + i * 0x14;
                Ok(PathPoint {
                    pos: [r.i16_at(q)?, r.i16_at(q + 2)?, r.i16_at(q + 4)?],
                    raw: r.bytes_at(q + 6, 0xE)?.to_vec(),
                })
            })
            .collect::<Result<_, Error>>()?;
        p += c * 0x14;
        let key = r.u16_at(p)?;
        r.bytes_at(p, 4)?;
        p += 4;
        paths.push(Path { key, points });
    }
    Ok(paths)
}

/// La tabla de mensajes del nivel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgTable {
    /// +0x0: número de mensajes (tope de los id de mensaje).
    pub count: i32,
    /// Los guiones por número (`Script_FindIndex`); `None` donde el desplazamiento es 0. Su número
    /// es la palabra de +0x4, que el decomp da por no leída (`unused4`): en los 94 `.BSD` el primer
    /// guion empieza justo detrás de esa tabla, en +8 + 4·n.
    pub scripts: Vec<Option<Script>>,
}

/// Un guion: sus manejadores y el código.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// Desplazamiento desde el principio de la tabla.
    pub offset: usize,
    /// Por manejador, el mensaje y la posición de su código desde el principio del guion.
    pub handlers: Vec<(u16, u16)>,
    /// El guion entero desde su principio (`numHandlers`, los registros, las banderas
    /// —`SCRIPT_FLAGS`— y el código, sin interpretar), hasta el guion siguiente o el final de la
    /// sección: el formato no guarda su largo.
    pub bytes: Vec<u8>,
}

impl Script {
    /// Donde acaban los registros: las banderas del guion y luego el código.
    pub fn body_offset(&self) -> usize {
        4 + 4 * self.handlers.len()
    }
}

/// `numHandlers` y un registro `{u16 msg, u16 pos}` por manejador.
fn handlers(bytes: &[u8]) -> Result<Vec<(u16, u16)>, Error> {
    let s = Reader::new(bytes);
    let n = s.u32_at(0)? as usize;
    span(&s, 4, n, 4)?;
    (0..n)
        .map(|k| Ok((s.u16_at(4 + k * 4)?, s.u16_at(6 + k * 4)?)))
        .collect()
}

impl MsgTable {
    /// Lee la tabla en `at`; `end` es donde empieza el bloque siguiente del archivo.
    pub(crate) fn parse(r: &Reader, at: usize, end: usize) -> Result<MsgTable, Error> {
        let n = count(r.i32_at(at + 4)?, at + 4)?;
        span(r, at + 8, n, 4)?;
        let offsets = (0..n)
            .map(|i| count(r.i32_at(at + 8 + i * 4)?, at + 8 + i * 4))
            .collect::<Result<Vec<_>, _>>()?;
        let len = end.min(r.len()).saturating_sub(at);
        let mut sorted: Vec<usize> = offsets.iter().copied().filter(|&o| o != 0).collect();
        sorted.sort_unstable();
        sorted.dedup();
        let scripts = offsets
            .iter()
            .enumerate()
            .map(|(i, &off)| {
                if off == 0 {
                    return Ok(None);
                }
                let next = sorted.iter().copied().find(|&o| o > off).unwrap_or(len);
                if next > len || off >= next || off < 8 + 4 * n {
                    return Err(Error::bad(
                        at + 8 + i * 4,
                        format!("guion en 0x{off:X} fuera de la tabla (0x{len:X} bytes)"),
                    ));
                }
                let bytes = r.bytes_at(at + off, next - off)?.to_vec();
                let handlers = handlers(&bytes).map_err(|e| shift(e, at + off))?;
                Ok(Some(Script {
                    offset: off,
                    handlers,
                    bytes,
                }))
            })
            .collect::<Result<_, Error>>()?;
        Ok(MsgTable {
            count: r.i32_at(at)?,
            scripts,
        })
    }
}
