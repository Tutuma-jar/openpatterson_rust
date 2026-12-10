//! De los formatos del juego (`assets`) a mallas del renderer.

use assets::bsd::ObjDef;
use assets::tsp::{Face, Tsp};
use glam::{Mat3, Mat4, Vec3};

use crate::mundo::{FACE_MODEL, FACE_NO_ANIM, MeshData, Tri, TriTex};

/// Un triángulo de un compartimento.
pub fn tsp_tri(tsp: &Tsp, face: &Face) -> Option<Tri> {
    let mut pos = [[0i16; 3]; 3];
    let mut color = [[0u8; 3]; 3];
    for (i, &v) in face.verts.iter().enumerate() {
        let p = tsp.vertices.get(usize::from(v))?;
        pos[i] = [p.x, p.y, p.z];
        // Hay compartimentos con menos colores que vértices: neutro.
        color[i] = tsp
            .colors
            .get(usize::from(v))
            .map_or([0x80; 3], |c| [c.r, c.g, c.b]);
    }
    let page = face.tex.page;
    Some(Tri {
        pos,
        color,
        tex: Some(TriTex {
            uv: face.tex.uv,
            clut: face.tex.clut.raw(),
            tpage: page.bits,
        }),
        blend: page.semi.then_some(page.blend),
    })
}

/// Todas las caras de un compartimento.
pub fn tsp_mesh(tsp: &Tsp) -> MeshData {
    let mut mesh = MeshData::new();
    for face in &tsp.faces {
        if let Some(tri) = tsp_tri(tsp, face) {
            mesh.push(&tri);
        }
    }
    mesh
}

/// La malla rígida de una definición de objeto (ya con la herencia resuelta): `trisFirst` y `tris`,
/// opacos (RenderObj_DrawTris usa POLY_GT3 sin semitransparencia salvo que el objeto la pida). Sin
/// colores de vértice, neutro. `None` si no tiene geometría propia.
pub fn objdef_mesh(def: &ObjDef) -> Option<MeshData> {
    let mesh = def.mesh()?;
    let mut out = MeshData::new();
    for f in &mesh.faces {
        let pos = f.verts.map(|v| mesh.positions[usize::from(v)]);
        let color = f.verts.map(|v| {
            mesh.colors.get(usize::from(v)).map_or([0x80; 3], |c| {
                let [r, g, b, _] = c.to_le_bytes();
                [r, g, b]
            })
        });
        out.push_flags(
            &Tri {
                pos,
                color,
                tex: Some(TriTex {
                    uv: f.uv,
                    clut: f.clut,
                    tpage: f.tpage,
                }),
                blend: None,
            },
            FACE_MODEL | if f.first { FACE_NO_ANIM } else { 0 },
        );
    }
    Some(out)
}

/// Ángulo de la PS1 (4096 por vuelta) en radianes.
pub fn angle(units: i32) -> f32 {
    units as f32 * std::f32::consts::TAU / 4096.0
}

/// Giro de `RotMatrixYXZ` (Y · X · Z) con ángulos de la PS1.
pub fn rot_yxz(rot: [i16; 3]) -> Mat3 {
    let [x, y, z] = rot.map(|a| angle(i32::from(a)));
    Mat3::from_rotation_y(y) * Mat3::from_rotation_x(x) * Mat3::from_rotation_z(z)
}

/// Matriz de un objeto como `Matrix_FromPosRotScale`: giro Y · X · Z, la escala (16.16) sobre los ejes del
/// modelo y la posición.
pub fn obj_matrix(pos: [i16; 3], rot: [i16; 3], scale: [i32; 3]) -> Mat4 {
    let [x, y, z] = pos.map(f32::from);
    let s = Vec3::from(scale.map(|v| v as f32 / 65536.0));
    Mat4::from_translation(Vec3::new(x, y, z)) * Mat4::from_mat3(rot_yxz(rot)) * Mat4::from_scale(s)
}
