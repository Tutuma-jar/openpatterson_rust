//! Compartimentos de geometría (`.TSP`) con su zona de colisión.
//!
//! Cada nivel parte su escenario en compartimentos, un `.TSP` por cada uno. La cabecera (`TspHeader`, 0x40 bytes,
//! `level.h:107`) lleva cuentas y desplazamientos desde el principio del archivo hasta:
//!
//! - el árbol de cajas (`TspNode`, `level.h:136`), raíz primero: un nodo interno (`numFaces` 0) mide 0x24 bytes y
//!   lleva tres hijos como desplazamientos desde el primer nodo (negativo, ninguno); una hoja mide 0x1C y su
//!   `child[0]` es el desplazamiento de sus caras desde `facesOff`. `ObjDef_InitFromTSP` (`src/level/tsp.c`) los
//!   recorre seguidos hasta pasar el mayor desplazamiento de hijo visto; aquí se hace igual;
//! - las caras (`TspFace`, 16 bytes, `level.h:3149`): tres índices de vértice (`StripTri`, tres `u16`,
//!   `level.h:1563`), y uv0, CLUT, uv1, página y uv2. El orden lo confirma el dibujo (`Compartment_DrawPolys`,
//!   `src/main/comp_draw.h`: +6 va al uv del vértice 0, +8 a la CLUT, +0xC a la página; `CompPoly` les da otros
//!   nombres);
//! - los vértices y las normales (`SVECTOR`, 8 bytes) y los colores de vértice (4 bytes por vértice);
//! - las texturas animadas (`TexAnimDef`, `level.h:3160`; `TexAnim_Register` y `TexAnim_ApplyFrame`,
//!   `src/level/tex_anim.c`), de tamaño variable;
//! - la zona de colisión (`ZoneFile`, `level.h:3130`; `Zone_Init` 0x8003EB44, `src/level/collide.c:567`, vía
//!   `Zone_Register`): una cabecera de 0x12 bytes y, seguidos, los nodos de la rejilla de suelo (`FloorNode`, 8
//!   bytes), los índices de triángulo (`s16`, y se alinea a 4), los vértices y las normales (8 bytes) y los
//!   triángulos (`ZoneTri`, 10 bytes, `level.h:148`).
//!
//! Medido en los 220 `.TSP` del disco (research AN3 del decomp y comprobado de nuevo): `version` 0x20001; `numNodes`
//! es justo el número de nodos; las caras van de `facesOff` a `vertsOff`; `numNormals` vale 0 en todos; los
//! colores llevan el cuarto byte a 0; la lista de `emptyOff` está vacía; las texturas animadas acaban en `zoneOff`, y
//! la zona, al final del archivo. El `pad` de los vértices vale 0x68 en todos.
//!
//! Lo que es estructura (hijos del árbol, caras de las hojas y de la rejilla de suelo) se comprueba al leer; los
//! índices de contenido (vértices de una cara, caras de una textura animada, vértices de un triángulo de la zona) se
//! dejan como vienen.

use std::ops::Range;

use crate::Error;
use crate::reader::Reader;

/// Bytes de la cabecera.
pub const HEADER: usize = 0x40;
const INTERNAL: usize = 0x24;
const LEAF: usize = 0x1C;
const FACE: usize = 16;
const SVECTOR: usize = 8;
const ZONE_HEADER: usize = 0x12;

/// La cabecera tal cual (`TspHeader`). Los `*_off` son desplazamientos desde el principio del archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub version: i32,
    pub num_nodes: i32,
    pub nodes_off: i32,
    /// Mayor o igual que el número de caras; nadie lo lee.
    pub max_faces: i32,
    pub faces_off: i32,
    pub num_verts: i32,
    pub verts_off: i32,
    pub num_normals: i32,
    pub normals_off: i32,
    pub num_colors: i32,
    pub colors_off: i32,
    /// Una lista que nadie lee (0 en todo el disco).
    pub num_empty: i32,
    pub empty_off: i32,
    pub num_tex_anims: i32,
    pub tex_anims_off: i32,
    pub zone_off: i32,
}

/// Tres `s16` y un relleno (`SVECTOR`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SVector {
    pub x: i16,
    pub y: i16,
    pub z: i16,
    pub pad: i16,
}

/// Color de un vértice: `r`, `g`, `b` y un cuarto byte que vale 0 en todo el disco (el dibujo separa el color del
/// código de la primitiva con la máscara 0xFFFFFF).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub pad: u8,
}

/// Paleta de una cara, en VRAM (`clut = y << 6 | x >> 4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Clut {
    /// Columna en unidades de 16 bits (múltiplo de 16).
    pub x: u16,
    pub y: u16,
}

impl Clut {
    pub fn from_raw(v: u16) -> Clut {
        Clut {
            x: (v & 0x3F) * 16,
            y: v >> 6,
        }
    }

    pub fn raw(self) -> u16 {
        (self.y << 6) | ((self.x / 16) & 0x3F)
    }
}

/// Página de textura de una cara. Los 9 bits bajos son los del GPU; el dibujo usa los 12 bajos y mira el 0x4000
/// (semitransparente). Los bits 12–13 van puestos en casi todas las caras y nadie los lee.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TexPage {
    /// Esquina en VRAM, en unidades de 16 bits (múltiplo de 64).
    pub x: u16,
    /// 0 o 256.
    pub y: u16,
    /// Mezcla semitransparente (bits 5–6): 0 media, 1 suma, 2 resta, 3 suma de un cuarto.
    pub blend: u8,
    /// Profundidad (bits 7–8): 0 4 bpp, 1 8 bpp, 2 16 bpp (3, reservado: aparece en 3 caras del disco).
    pub depth: u8,
    /// Bit 0x4000: se dibuja semitransparente.
    pub semi: bool,
    /// La palabra entera.
    pub bits: u16,
}

impl TexPage {
    pub fn from_raw(v: u16) -> TexPage {
        TexPage {
            x: (v & 0xF) * 64,
            y: ((v >> 4) & 1) * 256,
            blend: ((v >> 5) & 3) as u8,
            depth: ((v >> 7) & 3) as u8,
            semi: v & 0x4000 != 0,
            bits: v,
        }
    }
}

/// La textura de una cara: lo que cambia una textura animada (cinco `u16`: uv0, CLUT, uv1, página, uv2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FaceTex {
    /// `[u, v]` de cada vértice, dentro de la página.
    pub uv: [[u8; 2]; 3],
    pub clut: Clut,
    pub page: TexPage,
}

impl FaceTex {
    /// Desde los cinco `u16` en el orden del archivo.
    pub fn from_raw(w: [u16; 5]) -> FaceTex {
        let uv = |x: u16| x.to_le_bytes();
        FaceTex {
            uv: [uv(w[0]), uv(w[2]), uv(w[4])],
            clut: Clut::from_raw(w[1]),
            page: TexPage::from_raw(w[3]),
        }
    }

    /// Los cinco `u16` en el orden del archivo.
    pub fn raw(&self) -> [u16; 5] {
        let uv = |p: [u8; 2]| u16::from_le_bytes(p);
        [
            uv(self.uv[0]),
            self.clut.raw(),
            uv(self.uv[1]),
            self.page.bits,
            uv(self.uv[2]),
        ]
    }

    fn read(r: &Reader, at: usize) -> Result<FaceTex, Error> {
        let mut w = [0u16; 5];
        for (i, x) in w.iter_mut().enumerate() {
            *x = r.u16_at(at + i * 2)?;
        }
        Ok(FaceTex::from_raw(w))
    }
}

/// Un triángulo del compartimento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Face {
    /// Índices en [`Tsp::vertices`] (y en [`Tsp::colors`]).
    pub verts: [u16; 3],
    pub tex: FaceTex,
}

/// Qué es un nodo del árbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeKind {
    /// Nodo interno: hasta tres hijos, índices en [`Tsp::nodes`].
    Internal { children: [Option<usize>; 3] },
    /// Hoja: sus caras, índices en [`Tsp::faces`].
    Leaf { faces: Range<usize> },
}

/// Un nodo del árbol de cajas (`TspNode`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub min: [i16; 3],
    pub max: [i16; 3],
    /// Máscaras de visibilidad (`Compartment_CullTree`).
    pub mask0: u32,
    pub mask1: u32,
    pub kind: NodeKind,
}

/// Cómo avanza una textura animada (`TEXANIM_*`, `level.h:671`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexAnimMode {
    /// Hasta el último fotograma.
    Once,
    /// A saltos de 0x17.
    Scatter,
    Loop,
    PingPong,
    Other(i32),
}

impl TexAnimMode {
    fn from_raw(v: i32) -> TexAnimMode {
        match v {
            0 => TexAnimMode::Once,
            1 => TexAnimMode::Scatter,
            2 => TexAnimMode::Loop,
            3 => TexAnimMode::PingPong,
            v => TexAnimMode::Other(v),
        }
    }
}

/// Una textura animada (`TexAnimDef`): las caras que cambia y, por fotograma, la textura de cada una.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TexAnim {
    pub mode: TexAnimMode,
    /// El que nombra el guion.
    pub id: u32,
    /// Índices en [`Tsp::faces`].
    pub faces: Vec<u16>,
    /// `frames[f][i]`: la textura de `faces[i]` en el fotograma `f`.
    pub frames: Vec<Vec<FaceTex>>,
}

/// Eje por el que corta un nodo de la rejilla de suelo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Z,
}

/// Un nodo de la rejilla de suelo (`FloorNode`; `Zone_FindFloor`, `src/level/floor.c`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FloorNode {
    /// Hoja: sus triángulos son `Zone::indices[indices]`; `cell` es lo que devuelve la búsqueda.
    Leaf { indices: Range<usize>, cell: u16 },
    /// Corta en `axis` a `split` del borde de la celda: por debajo `lo`, desde ahí `hi` (índices en
    /// [`Zone::nodes`]).
    Split {
        axis: Axis,
        split: u16,
        lo: usize,
        hi: usize,
    },
}

/// Un triángulo de la zona (`ZoneTri`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ZoneTri {
    /// Índices en [`Zone::vertices`].
    pub verts: [u16; 3],
    /// Índice en [`Zone::normals`].
    pub normal: u16,
    /// Término independiente del plano `n · p + d · 32768 = 0`: en unidades del mundo.
    pub d: i16,
}

/// La zona de colisión del compartimento (`ZoneFile`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    /// Rectángulo en x y z.
    pub x0: i16,
    pub z0: i16,
    pub x1: i16,
    pub z1: i16,
    /// La rejilla de suelo, raíz primero.
    pub nodes: Vec<FloorNode>,
    /// Listas de triángulos de las hojas: índices en `tris`.
    pub indices: Vec<u16>,
    pub vertices: Vec<SVector>,
    /// Normales en 1.15: `y < 0` mira hacia arriba (suelo).
    pub normals: Vec<SVector>,
    pub tris: Vec<ZoneTri>,
}

/// Un compartimento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tsp {
    pub header: Header,
    /// El árbol de cajas, raíz primero.
    pub nodes: Vec<Node>,
    pub faces: Vec<Face>,
    pub vertices: Vec<SVector>,
    pub normals: Vec<SVector>,
    /// Un color por vértice.
    pub colors: Vec<Color>,
    pub tex_anims: Vec<TexAnim>,
    /// La zona de colisión, si `zone_off` apunta a algo (en el disco, siempre).
    pub zone: Option<Zone>,
}

/// Un desplazamiento o cuenta de la cabecera, no negativo.
fn unsigned(v: i32, at: usize, what: &str) -> Result<usize, Error> {
    usize::try_from(v).map_err(|_| Error::bad(at, format!("{what} negativo ({v})")))
}

/// Comprueba que caben `count` elementos de `size` bytes en `off`.
fn table<'a>(r: &Reader<'a>, off: usize, count: usize, size: usize) -> Result<&'a [u8], Error> {
    let n = count.checked_mul(size).ok_or(Error::Eof {
        offset: off,
        need: usize::MAX,
        len: r.len(),
    })?;
    r.bytes_at(off, n)
}

fn svectors(r: &Reader, off: usize, count: usize) -> Result<Vec<SVector>, Error> {
    let b = table(r, off, count, SVECTOR)?;
    Ok(b.chunks_exact(SVECTOR)
        .map(|c| {
            let w = |i: usize| i16::from_le_bytes([c[i], c[i + 1]]);
            SVector {
                x: w(0),
                y: w(2),
                z: w(4),
                pad: w(6),
            }
        })
        .collect())
}

fn header(r: &Reader) -> Result<Header, Error> {
    let w = |i: usize| r.i32_at(i * 4);
    Ok(Header {
        version: w(0)?,
        num_nodes: w(1)?,
        nodes_off: w(2)?,
        max_faces: w(3)?,
        faces_off: w(4)?,
        num_verts: w(5)?,
        verts_off: w(6)?,
        num_normals: w(7)?,
        normals_off: w(8)?,
        num_colors: w(9)?,
        colors_off: w(10)?,
        num_empty: w(11)?,
        empty_off: w(12)?,
        num_tex_anims: w(13)?,
        tex_anims_off: w(14)?,
        zone_off: w(15)?,
    })
}

/// Los nodos, recorridos como `ObjDef_InitFromTSP`, con los hijos aún como desplazamientos.
fn nodes(r: &Reader, base: usize, num_faces: usize) -> Result<Vec<Node>, Error> {
    let mut nodes = Vec::new();
    let mut offsets = Vec::new();
    // Hijos crudos de los nodos internos, para resolverlos al final.
    let mut raw = Vec::new();
    let mut max_child = 0i64;
    let mut pos = base;
    while max_child >= (pos - base) as i64 {
        let s = |i: usize| r.i16_at(pos + i * 2);
        let min = [s(0)?, s(1)?, s(2)?];
        let max = [s(3)?, s(4)?, s(5)?];
        let count = r.i32_at(pos + 0xC)?;
        let mask0 = r.u32_at(pos + 0x10)?;
        let mask1 = r.u32_at(pos + 0x14)?;
        let kind = if count == 0 {
            let c = [
                r.i32_at(pos + 0x18)?,
                r.i32_at(pos + 0x1C)?,
                r.i32_at(pos + 0x20)?,
            ];
            for &x in &c {
                max_child = max_child.max(x as i64);
            }
            raw.push((nodes.len(), pos, c));
            NodeKind::Internal {
                children: [None; 3],
            }
        } else {
            let count = unsigned(count, pos + 0xC, "número de caras")?;
            let off = unsigned(r.i32_at(pos + 0x18)?, pos + 0x18, "caras")?;
            if off % FACE != 0 {
                return Err(Error::bad(pos + 0x18, format!("caras en 0x{off:X}")));
            }
            let first = off / FACE;
            let faces = first..first.saturating_add(count);
            if faces.end > num_faces {
                return Err(Error::bad(pos, format!("caras {faces:?} de {num_faces}")));
            }
            NodeKind::Leaf { faces }
        };
        offsets.push(pos - base);
        pos += if count == 0 { INTERNAL } else { LEAF };
        nodes.push(Node {
            min,
            max,
            mask0,
            mask1,
            kind,
        });
    }
    for (i, at, c) in raw {
        let mut children = [None; 3];
        for (k, &off) in c.iter().enumerate() {
            if off < 0 {
                continue;
            }
            let idx = offsets
                .binary_search(&(off as usize))
                .map_err(|_| Error::bad(at + 0x18 + k * 4, format!("hijo en 0x{off:X}")))?;
            children[k] = Some(idx);
        }
        nodes[i].kind = NodeKind::Internal { children };
    }
    Ok(nodes)
}

fn tex_anims(r: &Reader, mut pos: usize, count: usize) -> Result<Vec<TexAnim>, Error> {
    let mut anims = Vec::new();
    for _ in 0..count {
        let size = r.i32_at(pos)?;
        if size < 0x18 {
            return Err(Error::bad(pos, format!("textura animada de {size} bytes")));
        }
        let mode = TexAnimMode::from_raw(r.i32_at(pos + 8)?);
        let id = r.u32_at(pos + 0xC)?;
        let frames = r.u16_at(pos + 0x10)? as usize;
        let num_faces = r.u16_at(pos + 0x12)? as usize;
        let faces_at = pos + r.u16_at(pos + 0x14)? as usize;
        let uvs_at = pos + r.u16_at(pos + 0x16)? as usize;
        let faces = Reader::at(r.data(), faces_at).u16s(num_faces)?;
        table(r, uvs_at, frames * num_faces, 10)?;
        let mut list = Vec::with_capacity(frames);
        for f in 0..frames {
            let at = uvs_at + f * num_faces * 10;
            list.push(
                (0..num_faces)
                    .map(|i| FaceTex::read(r, at + i * 10))
                    .collect::<Result<Vec<_>, _>>()?,
            );
        }
        anims.push(TexAnim {
            mode,
            id,
            faces,
            frames: list,
        });
        pos = pos.saturating_add(size as usize);
    }
    Ok(anims)
}

fn zone(r: &Reader, base: usize) -> Result<Zone, Error> {
    let h = |i: usize| r.u16_at(base + i * 2);
    let (x0, z0, x1, z1) = (h(0)? as i16, h(1)? as i16, h(2)? as i16, h(3)? as i16);
    let num_nodes = h(4)? as usize;
    let num_indices = h(5)? as usize;
    let num_verts = h(6)? as usize;
    let num_normals = h(7)? as usize;
    let num_tris = h(8)? as usize;

    let nodes_at = base + ZONE_HEADER;
    let indices_at = nodes_at + num_nodes * 8;
    // `Zone_Init` alinea los vértices a 4 en memoria; el TSP se carga alineado a 4, así que vale el desplazamiento.
    let mut verts_at = indices_at + num_indices * 2;
    if verts_at & 3 != 0 {
        verts_at += 2;
    }
    let normals_at = verts_at + num_verts * SVECTOR;
    let tris_at = normals_at + num_normals * SVECTOR;

    table(r, nodes_at, num_nodes, 8)?;
    let mut nodes = Vec::with_capacity(num_nodes);
    for i in 0..num_nodes {
        let at = nodes_at + i * 8;
        let lo = r.i16_at(at)?;
        let hi = r.i16_at(at + 2)?;
        let split = r.u16_at(at + 4)?;
        let data = r.u16_at(at + 6)?;
        let node = if lo < 0 {
            let first = usize::try_from(hi)
                .map_err(|_| Error::bad(at + 2, format!("índices desde {hi}")))?;
            let indices = first..first + (!lo) as usize;
            if indices.end > num_indices {
                return Err(Error::bad(
                    at,
                    format!("índices {indices:?} de {num_indices}"),
                ));
            }
            FloorNode::Leaf {
                indices,
                cell: data,
            }
        } else {
            let (axis, hi) = if hi >= 0 {
                (Axis::X, hi as usize)
            } else {
                (Axis::Z, (!hi) as usize)
            };
            let lo = lo as usize;
            if lo >= num_nodes || hi >= num_nodes {
                return Err(Error::bad(at, format!("hijos {lo} y {hi} de {num_nodes}")));
            }
            FloorNode::Split {
                axis,
                split,
                lo,
                hi,
            }
        };
        nodes.push(node);
    }

    let indices = Reader::at(r.data(), indices_at).u16s(num_indices)?;
    let vertices = svectors(r, verts_at, num_verts)?;
    let normals = svectors(r, normals_at, num_normals)?;
    let b = table(r, tris_at, num_tris, 10)?;
    let tris = b
        .chunks_exact(10)
        .map(|c| {
            let w = |i: usize| u16::from_le_bytes([c[i], c[i + 1]]);
            ZoneTri {
                verts: [w(0), w(2), w(4)],
                normal: w(6),
                d: w(8) as i16,
            }
        })
        .collect();
    Ok(Zone {
        x0,
        z0,
        x1,
        z1,
        nodes,
        indices,
        vertices,
        normals,
        tris,
    })
}

impl Tsp {
    pub fn parse(data: &[u8]) -> Result<Tsp, Error> {
        let r = Reader::new(data);
        let header = header(&r)?;
        let h = &header;

        let faces_off = unsigned(h.faces_off, 0x10, "facesOff")?;
        let verts_off = unsigned(h.verts_off, 0x18, "vertsOff")?;
        // El número de caras no está en la cabecera (`maxFaces` es una cota): van de `facesOff` a `vertsOff`.
        let span = verts_off
            .checked_sub(faces_off)
            .filter(|s| s % FACE == 0)
            .ok_or(Error::bad(0x10, "caras sin tamaño múltiplo de 16"))?;
        let num_faces = span / FACE;
        let b = table(&r, faces_off, num_faces, FACE)?;
        let mut faces = Vec::with_capacity(num_faces);
        for (i, c) in b.chunks_exact(FACE).enumerate() {
            let w = |k: usize| u16::from_le_bytes([c[k * 2], c[k * 2 + 1]]);
            faces.push(Face {
                verts: [w(0), w(1), w(2)],
                tex: FaceTex::read(&r, faces_off + i * FACE + 6)?,
            });
        }

        let nodes = nodes(&r, unsigned(h.nodes_off, 0x8, "nodesOff")?, num_faces)?;

        let vertices = svectors(&r, verts_off, unsigned(h.num_verts, 0x14, "numVerts")?)?;
        let normals = svectors(
            &r,
            unsigned(h.normals_off, 0x20, "normalsOff")?,
            unsigned(h.num_normals, 0x1C, "numNormals")?,
        )?;
        let b = table(
            &r,
            unsigned(h.colors_off, 0x28, "colorsOff")?,
            unsigned(h.num_colors, 0x24, "numColors")?,
            4,
        )?;
        let colors = b
            .chunks_exact(4)
            .map(|c| Color {
                r: c[0],
                g: c[1],
                b: c[2],
                pad: c[3],
            })
            .collect();

        let tex_anims = tex_anims(
            &r,
            unsigned(h.tex_anims_off, 0x38, "texAnimsOff")?,
            unsigned(h.num_tex_anims, 0x34, "numTexAnims")?,
        )?;

        let zone_off = unsigned(h.zone_off, 0x3C, "zoneOff")?;
        let zone = if zone_off == 0 || zone_off >= data.len() {
            None
        } else {
            Some(zone(&r, zone_off)?)
        };

        Ok(Tsp {
            header,
            nodes,
            faces,
            vertices,
            normals,
            colors,
            tex_anims,
            zone,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i32s(d: &mut Vec<u8>, v: &[i32]) {
        for x in v {
            d.extend(x.to_le_bytes());
        }
    }

    fn u16s(d: &mut Vec<u8>, v: &[u16]) {
        for x in v {
            d.extend(x.to_le_bytes());
        }
    }

    /// Un compartimento con una raíz y dos hojas (una cara cada una), tres vértices, una textura animada de dos
    /// fotogramas y una zona con un nodo partido, dos hojas y un triángulo.
    fn tsp() -> Vec<u8> {
        let nodes_off = HEADER;
        let faces_off = nodes_off + INTERNAL + 2 * LEAF;
        let verts_off = faces_off + 2 * FACE;
        let colors_off = verts_off + 3 * SVECTOR;
        let anims_off = colors_off + 3 * 4;
        let anim_size = 0x18 + 2 + 2 * 10 + 2;
        let zone_off = anims_off + anim_size;
        let mut d = Vec::new();
        i32s(
            &mut d,
            &[
                0x20001,
                3,
                nodes_off as i32,
                2,
                faces_off as i32,
                3,
                verts_off as i32,
                0,
                colors_off as i32,
                3,
                colors_off as i32,
                0,
                anims_off as i32,
                1,
                anims_off as i32,
                zone_off as i32,
            ],
        );
        // Raíz: hijos 0x24 y 0x40, el tercero vacío.
        u16s(&mut d, &[0xFFF6, 0, 0xFFF6, 10, 5, 10]);
        i32s(&mut d, &[0, 1, 2, 0x24, 0x40, -1]);
        // Hojas: la cara 1 y la cara 0.
        u16s(&mut d, &[0, 0, 0, 10, 5, 10]);
        i32s(&mut d, &[1, 1, 0, 16]);
        u16s(&mut d, &[0xFFF6, 0, 0xFFF6, 0, 5, 0]);
        i32s(&mut d, &[1, 2, 0, 0]);
        // Caras: uv0, clut (x 32, y 480), uv1, página (x 128, 8 bpp, semitransparente), uv2.
        let clut = (480 << 6) | 2;
        let page = 0x4000 | (1 << 7) | 2;
        u16s(&mut d, &[0, 1, 2, 0x0201, clut, 0x0403, page, 0x0605]);
        u16s(&mut d, &[2, 1, 0, 0, clut, 0, page, 0]);
        u16s(&mut d, &[0, 0, 0, 0x68, 10, 0, 0, 0x68, 0, 0, 10, 0x68]);
        d.extend([255, 0, 0, 0, 0, 255, 0, 0, 0, 0, 255, 0]);
        // Textura animada: la cara 0, dos fotogramas.
        i32s(&mut d, &[anim_size as i32, 0, 2, 7]);
        u16s(&mut d, &[2, 1, 0x18, 0x1A]);
        u16s(&mut d, &[0]);
        u16s(&mut d, &[0x1111, clut, 0x2222, page, 0x3333]);
        u16s(&mut d, &[0x4444, clut, 0x5555, page, 0x6666]);
        u16s(&mut d, &[0]);
        assert_eq!(d.len(), zone_off);
        // Zona: 3 nodos, 2 índices (los vértices se alinean a 4), 3 vértices, 1 normal, 1 triángulo.
        u16s(
            &mut d,
            &[(-100i16) as u16, (-50i16) as u16, 100, 50, 3, 2, 3, 1, 1],
        );
        u16s(&mut d, &[1, 2, 100, 0]); // corta en x a 100: 1 por debajo, 2 por encima
        u16s(&mut d, &[!1u16, 0, 0, 7]); // hoja: un triángulo desde el índice 0
        u16s(&mut d, &[!1u16, 1, 0, 8]); // hoja: un triángulo desde el índice 1
        u16s(&mut d, &[0, 0]);
        assert_eq!(d.len() % 4, 2);
        u16s(&mut d, &[0]);
        u16s(&mut d, &[0, 0, 0, 0, 10, 0, 0, 0, 0, 0, 10, 0]);
        u16s(&mut d, &[0, (-0x8000i16) as u16, 0, 0]);
        u16s(&mut d, &[0, 1, 2, 0, 5]);
        d
    }

    #[test]
    fn compartimento_minimo() {
        let tsp = Tsp::parse(&tsp()).unwrap();
        assert_eq!(tsp.header.version, 0x20001);
        assert_eq!(tsp.nodes.len(), 3);
        assert_eq!(
            tsp.nodes[0].kind,
            NodeKind::Internal {
                children: [Some(1), Some(2), None]
            }
        );
        assert_eq!(tsp.nodes[0].min, [-10, 0, -10]);
        assert_eq!(tsp.nodes[0].mask1, 2);
        assert_eq!(tsp.nodes[1].kind, NodeKind::Leaf { faces: 1..2 });
        assert_eq!(tsp.nodes[2].kind, NodeKind::Leaf { faces: 0..1 });

        assert_eq!(tsp.faces.len(), 2);
        let f = &tsp.faces[0];
        assert_eq!(f.verts, [0, 1, 2]);
        assert_eq!(f.tex.uv, [[1, 2], [3, 4], [5, 6]]);
        assert_eq!(f.tex.clut, Clut { x: 32, y: 480 });
        assert_eq!(f.tex.page.x, 128);
        assert_eq!(f.tex.page.y, 0);
        assert_eq!(f.tex.page.depth, 1);
        assert!(f.tex.page.semi);
        assert_eq!(FaceTex::from_raw(f.tex.raw()), f.tex);

        assert_eq!(tsp.vertices.len(), 3);
        assert_eq!(tsp.vertices[1].x, 10);
        assert_eq!(tsp.vertices[2].pad, 0x68);
        assert!(tsp.normals.is_empty());
        assert_eq!(
            tsp.colors[1],
            Color {
                r: 0,
                g: 255,
                b: 0,
                pad: 0
            }
        );

        assert_eq!(tsp.tex_anims.len(), 1);
        let a = &tsp.tex_anims[0];
        assert_eq!((a.mode, a.id), (TexAnimMode::Loop, 7));
        assert_eq!(a.faces, [0]);
        assert_eq!(a.frames.len(), 2);
        assert_eq!(a.frames[1][0].uv[2], [0x66, 0x66]);

        let z = tsp.zone.unwrap();
        assert_eq!((z.x0, z.z0, z.x1, z.z1), (-100, -50, 100, 50));
        assert_eq!(
            z.nodes[0],
            FloorNode::Split {
                axis: Axis::X,
                split: 100,
                lo: 1,
                hi: 2
            }
        );
        assert_eq!(
            z.nodes[1],
            FloorNode::Leaf {
                indices: 0..1,
                cell: 7
            }
        );
        assert_eq!(
            z.nodes[2],
            FloorNode::Leaf {
                indices: 1..2,
                cell: 8
            }
        );
        assert_eq!(z.indices, [0, 0]);
        assert_eq!(z.vertices[2].z, 10);
        assert_eq!(z.normals[0].y, -0x8000);
        assert_eq!(
            z.tris[0],
            ZoneTri {
                verts: [0, 1, 2],
                normal: 0,
                d: 5
            }
        );
    }

    #[test]
    fn compartimento_cortado() {
        let data = tsp();
        for len in [0, HEADER - 1, HEADER + 10, data.len() - 1] {
            assert!(Tsp::parse(&data[..len]).is_err(), "{len} bytes");
        }
    }

    #[test]
    fn hijo_fuera_de_un_nodo() {
        let mut data = tsp();
        // El segundo hijo de la raíz apunta a mitad de una hoja.
        data[HEADER + 0x1C..HEADER + 0x20].copy_from_slice(&0x30i32.to_le_bytes());
        assert!(Tsp::parse(&data).is_err());
    }
}
