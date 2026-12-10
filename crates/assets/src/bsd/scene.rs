//! La cabecera `SceneDef` (0x5A4 bytes, `level.h:1310`; la lee `LoadScene` 0x80087308).

use super::{SCENE_DEF_SIZE, count, off0, span, u32s};
use crate::Error;
use crate::reader::{Reader, cstr};

/// Entradas de `animColorTab`.
pub const ANIM_COLORS: usize = 40;

/// La cabecera de la escena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneDef {
    /// +0x0: prefijo de los archivos de geometría (`data\msn1\lvl1\tsp0\1_1_c`): `Scene_Create` le
    /// añade el número y `.tsp`. Vacío en los `.BSD` de personajes y armas.
    pub name: String,
    /// +0x80: archivos `.tsp` del nivel (del 1 a `num_files`).
    pub num_files: i32,
    /// +0x84: plazas de compartimento, y cuántos se cargan al empezar.
    pub num_streamed: i32,
    /// +0x88: primer archivo de los que se cargan al empezar.
    pub first_streamed: i32,
    /// +0x98: bytes de primitivas por búfer de dibujo.
    pub prim_pool_size: i32,
    /// +0xA0: distinto de 0, no se pone el color de fondo.
    pub no_back_color: i32,
    /// +0xCC: distancia de la niebla (0, sin niebla).
    pub fog_dist: i16,
    /// +0xCE: color de fondo y de la niebla (r, g, b).
    pub back_color: [u8; 3],
    /// +0xD4: con niebla, distinto de 0: el color lejano es gris 0x80.
    pub fog_gray: i16,
    /// +0xD8: distinto de 0 si hay colores animados.
    pub anim_colors: i32,
    /// +0xDC: los 40 colores animados (`AnimColor`, 0x14 bytes): cada uno, su lista de colores
    /// (r, g, b y en el byte alto los fotogramas que dura). Vacía, sin usar.
    pub anim_color_tab: Vec<Vec<u32>>,
    /// Desplazamientos y cuentas de las secciones (+0x53C…+0x5A0).
    pub sections: Sections,
    /// +0x58C: color del cielo en orden r, g, b (en el archivo va r, b, g); los tres a 0, sin degradado.
    pub sky_color: [u8; 3],
    /// +0x58F: distinto de 0, cielo con estrellas (× 256, la altura mínima).
    pub stars: u8,
    /// +0x590: distancia de visión de la cámara (0 o menos, 0x1194).
    pub view_dist: i32,
    /// +0x594, +0x596: posición de la luna (y, z); a 0, sin luna.
    pub moon_y: i16,
    pub moon_z: i16,
    /// Los 0x5A4 bytes tal cual, para los campos sin nombre (rellenos que nadie lee y los
    /// `unused3FC` de +0x3FC).
    pub raw: Vec<u8>,
}

/// Secciones de la escena: desplazamientos desde `SceneDef` (`None` si valen 0) y sus cuentas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sections {
    pub entities: Option<usize>,
    pub points: Option<usize>,
    pub anims: Option<usize>,
    pub num_anims: usize,
    pub anim_keys: Option<usize>,
    pub num_anim_keys: usize,
    pub anim_data: Option<usize>,
    /// En unidades de 8 bytes.
    pub anim_data_size: usize,
    pub bones: Option<usize>,
    pub num_bones: usize,
    pub skin_meshes: Option<usize>,
    pub num_skin_meshes: usize,
    pub skin_polys: Option<usize>,
    pub num_skin_polys: usize,
    pub skin_vert_sets: Option<usize>,
    pub num_skin_vert_sets: usize,
    pub skin_vert_groups: Option<usize>,
    pub num_skin_vert_groups: usize,
    pub skin_verts: Option<usize>,
    pub num_skin_verts: usize,
    pub property_sets: Option<usize>,
    pub msg_table: Option<usize>,
    pub paths: Option<usize>,
}

impl SceneDef {
    pub(crate) fn parse(r: &Reader) -> Result<SceneDef, Error> {
        let raw = r.bytes_at(0, SCENE_DEF_SIZE)?.to_vec();
        let c = |at: usize| -> Result<usize, Error> { count(r.i32_at(at)?, at) };
        let sections = Sections {
            entities: off0(r, 0x53C)?,
            points: off0(r, 0x540)?,
            anims: off0(r, 0x544)?,
            num_anims: c(0x548)?,
            anim_keys: off0(r, 0x54C)?,
            num_anim_keys: c(0x550)?,
            anim_data: off0(r, 0x554)?,
            anim_data_size: c(0x558)?,
            bones: off0(r, 0x55C)?,
            num_bones: c(0x560)?,
            skin_meshes: off0(r, 0x564)?,
            num_skin_meshes: c(0x568)?,
            skin_polys: off0(r, 0x56C)?,
            num_skin_polys: c(0x570)?,
            skin_vert_sets: off0(r, 0x574)?,
            num_skin_vert_sets: c(0x578)?,
            skin_vert_groups: off0(r, 0x57C)?,
            num_skin_vert_groups: c(0x580)?,
            skin_verts: off0(r, 0x584)?,
            num_skin_verts: c(0x588)?,
            property_sets: off0(r, 0x598)?,
            msg_table: off0(r, 0x59C)?,
            paths: off0(r, 0x5A0)?,
        };
        let mut anim_color_tab = Vec::with_capacity(ANIM_COLORS);
        for i in 0..ANIM_COLORS {
            let at = 0xDC + i * 0x14;
            let n = r.u32_at(at)? as usize;
            if n == 0 {
                anim_color_tab.push(Vec::new());
                continue;
            }
            let colors = r.u32_at(at + 4)? as usize;
            span(r, colors, n, 4)?;
            anim_color_tab.push(u32s(r, colors, n)?);
        }
        Ok(SceneDef {
            name: cstr(r.bytes_at(0, 0x80)?),
            num_files: r.i32_at(0x80)?,
            num_streamed: r.i32_at(0x84)?,
            first_streamed: r.i32_at(0x88)?,
            prim_pool_size: r.i32_at(0x98)?,
            no_back_color: r.i32_at(0xA0)?,
            fog_dist: r.i16_at(0xCC)?,
            back_color: [r.u8_at(0xCE)?, r.u8_at(0xCF)?, r.u8_at(0xD0)?],
            fog_gray: r.i16_at(0xD4)?,
            anim_colors: r.i32_at(0xD8)?,
            anim_color_tab,
            sections,
            sky_color: [r.u8_at(0x58C)?, r.u8_at(0x58E)?, r.u8_at(0x58D)?],
            stars: r.u8_at(0x58F)?,
            view_dist: r.i32_at(0x590)?,
            moon_y: r.i16_at(0x594)?,
            moon_z: r.i16_at(0x596)?,
            raw,
        })
    }

    /// Principios de las secciones y de las listas de colores animados.
    pub(crate) fn section_starts(&self) -> Vec<usize> {
        let s = &self.sections;
        let mut v: Vec<usize> = [
            s.entities,
            s.points,
            s.anims,
            s.anim_keys,
            s.anim_data,
            s.bones,
            s.skin_meshes,
            s.skin_polys,
            s.skin_vert_sets,
            s.skin_vert_groups,
            s.skin_verts,
            s.property_sets,
            s.msg_table,
            s.paths,
        ]
        .into_iter()
        .flatten()
        .collect();
        let raw = Reader::new(&self.raw);
        for (i, colors) in self.anim_color_tab.iter().enumerate() {
            if colors.is_empty() {
                continue;
            }
            if let Ok(at) = raw.u32_at(0xDC + i * 0x14 + 4) {
                v.push(at as usize);
            }
        }
        v
    }
}
