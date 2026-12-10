//! Modelos de los menús `.GFX` (entradas de los `.RSC` de la SHELL, como `global2\model\clerkb.gfx`).
//!
//! Cabecera de 0x28 bytes (`ModelHdr`, `shell.h:1032`): número de vértices, de normales y de caras, una
//! palabra que el juego no lee, el número de animaciones y cinco punteros que rellena la carga. Detrás
//! van, una tras otra: los fotogramas de cada animación (`u32`), los vértices (`SVECTOR`, 8 bytes), la
//! tabla de normales (8 bytes), las caras (`ModelFileFace`, 0x24 bytes, `shell.h:1157`) y, por cada
//! fotograma de cada animación, un juego completo de vértices: la animación es por vértices
//! (decomp: `Model_Load` 0x80051EF4, `src/shell/model.c:29`; `ModelAnim`/`ModelFrame`).
//!
//! El tipo de primitiva (lisa, Gouraud, con textura…) no está en el archivo: lo da quien crea el modelo
//! (`MenuModel.flags`), así que cada cara trae a la vez colores, UV, CLUT y página de textura.

use crate::Error;
use crate::reader::Reader;

const HEADER: usize = 0x28;
const FACE: usize = 0x24;

/// `SVECTOR` del SDK: tres `s16` y uno de relleno.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SVector {
    pub x: i16,
    pub y: i16,
    pub z: i16,
    /// Relleno; en el disco vale 64 o 123 según el modelo.
    pub pad: i16,
}

/// Una cara (triángulo), ya con los índices comprobados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Face {
    /// +0x0: sin uso conocido (0x13 en todas las caras del disco).
    pub unknown: u16,
    /// Índices de vértice (en [`Model::verts`] y en cada fotograma).
    pub verts: [u16; 3],
    /// Índices en [`Model::normals`].
    pub normals: [u16; 3],
    /// `(u, v)` de cada vértice (caras con textura).
    pub uv: [[u8; 2]; 3],
    /// Color de cada vértice, r, g, b y código (las caras lisas usan el primero).
    pub colors: [[u8; 4]; 3],
    /// Página de textura (caras con textura).
    pub tpage: u16,
    /// CLUT (caras con textura).
    pub clut: u16,
}

/// Una animación: cada fotograma es un juego de posiciones para todos los vértices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anim {
    pub frames: Vec<Vec<SVector>>,
}

/// Un modelo de menú.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// +0xC: el juego no lo lee. En los 9 modelos del disco es el número de fotogramas de la última
    /// animación.
    pub unknown_c: i32,
    /// Vértices de reposo (los que se dibujan sin animación).
    pub verts: Vec<SVector>,
    /// Tabla de normales (`Model.srcNorms`).
    pub normals: Vec<SVector>,
    pub faces: Vec<Face>,
    pub anims: Vec<Anim>,
}

impl Model {
    /// Lee un modelo; las secciones deben ocupar el archivo entero.
    pub fn parse(data: &[u8]) -> Result<Model, Error> {
        let mut r = Reader::new(data);
        let count = |r: &mut Reader, what: &str| -> Result<usize, Error> {
            let at = r.pos();
            let n = r.i32()?;
            // Cota holgada: ni siquiera caben 8 bytes por elemento.
            usize::try_from(n)
                .ok()
                .filter(|&n| n <= data.len() / 4)
                .ok_or_else(|| Error::bad(at, format!("{n} {what}")))
        };
        let vert_count = count(&mut r, "vértices")?;
        let norm_count = count(&mut r, "normales")?;
        let face_count = count(&mut r, "caras")?;
        let unknown_c = r.i32()?;
        let anim_count = count(&mut r, "animaciones")?;
        r.seek(HEADER);
        let mut frame_counts = Vec::with_capacity(anim_count);
        for _ in 0..anim_count {
            frame_counts.push(count(&mut r, "fotogramas")?);
        }

        // Tamaño esperado, antes de reservar nada.
        let total_frames = frame_counts
            .iter()
            .try_fold(0usize, |acc, &n| acc.checked_add(n))
            .unwrap_or(usize::MAX);
        let expected = [
            vert_count.checked_mul(8),
            norm_count.checked_mul(8),
            face_count.checked_mul(FACE),
            total_frames
                .checked_mul(vert_count)
                .and_then(|n| n.checked_mul(8)),
        ]
        .into_iter()
        .try_fold(r.pos(), |acc, n| acc.checked_add(n?));
        // Sin vértices, los fotogramas no ocuparían nada y no habría cota para su número.
        if expected != Some(data.len()) || (vert_count == 0 && total_frames > 0) {
            return Err(Error::bad(
                0,
                format!(
                    "{vert_count} vértices, {norm_count} normales, {face_count} caras y \
                     {total_frames} fotogramas no ocupan los 0x{:X} bytes",
                    data.len()
                ),
            ));
        }

        let verts = svectors(&mut r, vert_count)?;
        let normals = svectors(&mut r, norm_count)?;
        let mut faces = Vec::with_capacity(face_count);
        for _ in 0..face_count {
            faces.push(face(&mut r, vert_count, norm_count)?);
        }
        let mut anims = Vec::with_capacity(anim_count);
        for &n in &frame_counts {
            let mut frames = Vec::with_capacity(n);
            for _ in 0..n {
                frames.push(svectors(&mut r, vert_count)?);
            }
            anims.push(Anim { frames });
        }
        Ok(Model {
            unknown_c,
            verts,
            normals,
            faces,
            anims,
        })
    }
}

fn svectors(r: &mut Reader, n: usize) -> Result<Vec<SVector>, Error> {
    (0..n)
        .map(|_| {
            Ok(SVector {
                x: r.i16()?,
                y: r.i16()?,
                z: r.i16()?,
                pad: r.i16()?,
            })
        })
        .collect()
}

fn face(r: &mut Reader, verts: usize, norms: usize) -> Result<Face, Error> {
    let at = r.pos();
    let unknown = r.u16()?;
    let mut index = |limit: usize, what: &str| -> Result<[u16; 3], Error> {
        let mut out = [0; 3];
        for v in &mut out {
            let i = r.i16()?;
            *v = u16::try_from(i)
                .ok()
                .filter(|&i| usize::from(i) < limit)
                .ok_or_else(|| Error::bad(at, format!("índice de {what} {i} de {limit}")))?;
        }
        Ok(out)
    };
    let verts = index(verts, "vértice")?;
    let normals = index(norms, "normal")?;
    let b = r.bytes(6)?;
    let uv = [[b[0], b[1]], [b[2], b[3]], [b[4], b[5]]];
    let b = r.bytes(12)?;
    let colors = [
        [b[0], b[1], b[2], b[3]],
        [b[4], b[5], b[6], b[7]],
        [b[8], b[9], b[10], b[11]],
    ];
    Ok(Face {
        unknown,
        verts,
        normals,
        uv,
        colors,
        tpage: r.u16()?,
        clut: r.u16()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(d: &mut Vec<u8>, v: i32) {
        d.extend_from_slice(&v.to_le_bytes());
    }

    fn h(d: &mut Vec<u8>, v: i16) {
        d.extend_from_slice(&v.to_le_bytes());
    }

    /// Un triángulo con 3 vértices, 1 normal y dos animaciones de 2 y 1 fotogramas.
    fn modelo() -> Vec<u8> {
        let mut d = Vec::new();
        for v in [3, 1, 1, 1, 2] {
            w(&mut d, v);
        }
        d.resize(HEADER, 0);
        w(&mut d, 2);
        w(&mut d, 1);
        for i in 0..4 {
            // 3 vértices y la normal
            for c in [i, i + 1, i + 2, 64] {
                h(&mut d, c);
            }
        }
        h(&mut d, 0x13);
        for v in [0, 1, 2, 0, 0, 0] {
            h(&mut d, v);
        }
        d.extend_from_slice(&[1, 2, 3, 4, 5, 6]);
        d.extend_from_slice(&[0x80, 0x40, 0x20, 0x34, 0, 0, 0, 0, 9, 9, 9, 0]);
        h(&mut d, 0x1F);
        h(&mut d, 0x7FC0);
        for f in 0..3 {
            for v in 0..3 {
                for c in [f * 100 + v, 0, 0, 0] {
                    h(&mut d, c);
                }
            }
        }
        d
    }

    #[test]
    fn modelo_animado() {
        let m = Model::parse(&modelo()).unwrap();
        assert_eq!((m.verts.len(), m.normals.len(), m.unknown_c), (3, 1, 1));
        assert_eq!(
            m.verts[2],
            SVector {
                x: 2,
                y: 3,
                z: 4,
                pad: 64
            }
        );
        let f = m.faces[0];
        assert_eq!((f.verts, f.normals), ([0, 1, 2], [0, 0, 0]));
        assert_eq!(
            (f.uv[2], f.colors[0], f.colors[2]),
            ([5, 6], [0x80, 0x40, 0x20, 0x34], [9, 9, 9, 0])
        );
        assert_eq!((f.tpage, f.clut), (0x1F, 0x7FC0));
        assert_eq!(m.anims.len(), 2);
        assert_eq!(m.anims[0].frames.len(), 2);
        assert_eq!(m.anims[0].frames[1][2].x, 102);
        assert_eq!(m.anims[1].frames[0][1].x, 201);
    }

    #[test]
    fn datos_cortados_o_sobrantes() {
        let d = modelo();
        for n in [0, 0x27, 0x2C, d.len() - 1] {
            assert!(Model::parse(&d[..n]).is_err(), "cortado en {n}");
        }
        let mut largo = d.clone();
        largo.push(0);
        assert!(Model::parse(&largo).is_err());
    }

    #[test]
    fn indice_fuera_de_rango() {
        let mut d = modelo();
        let cara = HEADER + 8 + 4 * 8;
        d[cara + 6..cara + 8].copy_from_slice(&3i16.to_le_bytes());
        assert!(matches!(Model::parse(&d), Err(Error::Bad { .. })));
        let mut d = modelo();
        d[0..4].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(Model::parse(&d).is_err());
    }
}
