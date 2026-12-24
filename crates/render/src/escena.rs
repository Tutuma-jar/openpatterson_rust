//! De los formatos del juego (`assets`) a mallas del renderer.

use assets::bsd::pose::Skinned;
use assets::bsd::{ObjDef, SkinMesh};
use assets::tsp::{Color, Face, FaceTex, Tsp};
use glam::{Mat3, Mat4, Vec3};

use crate::mundo::{FACE_LIT, FACE_MODEL, FACE_NO_ANIM, MeshData, Tri, TriTex};

/// Un triángulo de un compartimento.
pub fn tsp_tri(tsp: &Tsp, face: &Face) -> Option<Tri> {
    tsp_tri_con(tsp, &tsp.colors, face, &face.tex)
}

/// Un triángulo de un compartimento con otra textura (la de un fotograma de una textura animada,
/// `TexAnim_ApplyFrame`) y con los colores de vértice `colores`.
pub fn tsp_tri_con(tsp: &Tsp, colores: &[Color], face: &Face, tex: &FaceTex) -> Option<Tri> {
    let mut pos = [[0i16; 3]; 3];
    let mut color = [[0u8; 3]; 3];
    for (i, &v) in face.verts.iter().enumerate() {
        let p = tsp.vertices.get(usize::from(v))?;
        pos[i] = [p.x, p.y, p.z];
        // En el disco cada compartimento tiene un color por vértice (`numColors` = `numVerts`, lo
        // comprueba `assets/tests/disco.rs`); a un archivo suelto que traiga menos, neutro: el original
        // leería lo que siga a la tabla.
        color[i] = colores
            .get(usize::from(v))
            .map_or([0x80; 3], |c| [c.r, c.g, c.b]);
    }
    let page = tex.page;
    Some(Tri {
        pos,
        color,
        tex: Some(TriTex {
            uv: tex.uv,
            clut: tex.clut.raw(),
            tpage: page.bits,
        }),
        blend: page.semi.then_some(page.blend),
    })
}

/// Todas las caras de un compartimento.
pub fn tsp_mesh(tsp: &Tsp) -> MeshData {
    tsp_mesh_con(tsp, &tsp.colors, &[])
}

/// Todas las caras de un compartimento con el fotograma `fotogramas[k]` de su textura animada `k`
/// (`None`, sin cambiar): lo que deja `TexAnim_ApplyFrame`. Un fotograma fuera de la animación no
/// cambia nada. Con los colores de vértice `colores` (los del archivo o los quemados).
pub fn tsp_mesh_con(tsp: &Tsp, colores: &[Color], fotogramas: &[Option<i32>]) -> MeshData {
    let mut tex: Vec<&FaceTex> = tsp.faces.iter().map(|f| &f.tex).collect();
    for (a, f) in tsp.tex_anims.iter().zip(fotogramas) {
        let Some(frame) = f.and_then(|f| a.frames.get(usize::try_from(f).ok()?)) else {
            continue;
        };
        for (&k, t) in a.faces.iter().zip(frame) {
            if let Some(d) = tex.get_mut(usize::from(k)) {
                *d = t;
            }
        }
    }
    let mut mesh = MeshData::new();
    for (face, t) in tsp.faces.iter().zip(tex) {
        if let Some(tri) = tsp_tri_con(tsp, colores, face, t) {
            mesh.push_flags(&tri, FACE_LIT);
        }
    }
    mesh
}

/// El alambre de un compartimento (`Compartment_DrawWire`, free_later.c:82, con `g_TspDebugDraw` 1: el truco
/// `CHEAT_WIREFRAME`): el borde de cada cara, sin textura, del color de su plaza `plaza` (0 rojo, 1 verde, 2 azul, 3
/// amarillo; las demás, negro).
pub fn tsp_alambre(tsp: &Tsp, plaza: usize) -> MeshData {
    let color = match plaza {
        0 => [0xFF, 0, 0],
        1 => [0, 0xFF, 0],
        2 => [0, 0, 0xFF],
        3 => [0xFF, 0xFF, 0],
        _ => [0, 0, 0],
    };
    let mut mesh = MeshData::new();
    for face in &tsp.faces {
        if let Some(tri) = tsp_tri(tsp, face) {
            let [a, b, c] = tri.pos;
            mesh.push_linea(a, b, color);
            mesh.push_linea(b, c, color);
            mesh.push_linea(c, a, color);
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

/// Malla de un modelo con piel ya colocado por su pose, como la emite `RenderObj_DrawSkinMesh`
/// (`render.c`): cada polígono toma sus vértices de `groups[grupo][índice]`, sus colores (sin el byte
/// alto, el código de primitiva) y su textura, opaco y sin los colores animados de la escena. Los
/// polígonos con un vértice que la pose no colocó se saltan.
pub fn skin_mesh(mesh: &SkinMesh, skinned: &Skinned) -> MeshData {
    skin_mesh_alpha(mesh, skinned, 0, 0x80)
}

/// Como [`skin_mesh`], con la semitransparencia (`RenderObj.semiTrans`) y la opacidad
/// (`RenderObj.alpha`) del modelo: con `semi` distinto de 0 las caras son semitransparentes (código
/// 0x36), con el modo de mezcla de su página; con `alpha` distinto de 0x80
/// (`RenderObj_DrawSkinMeshAlpha`), los colores van por `alpha`/128 y el modo de mezcla es `semi & 3`.
/// La niebla de toda la malla sale de la profundidad de su último vértice.
pub fn skin_mesh_alpha(mesh: &SkinMesh, skinned: &Skinned, semi: i32, alpha: i32) -> MeshData {
    let mut out = MeshData::new();
    let niebla = skinned.last.unwrap_or_default();
    let atenua = alpha != 0x80;
    for p in &mesh.polys {
        let pos = p.verts.map(|[i, g]| {
            skinned
                .groups
                .get(usize::from(g))
                .and_then(|g| g.get(usize::from(i)))
                .copied()
        });
        let [Some(a), Some(b), Some(c)] = pos else {
            continue;
        };
        let color = p.colors.map(|c| {
            let [r, g, b, _] = c.to_le_bytes();
            let k = |v: u8| {
                if atenua {
                    (u32::from(v).wrapping_mul(alpha as u32) >> 7) as u8
                } else {
                    v
                }
            };
            [k(r), k(g), k(b)]
        });
        let tpage = if atenua {
            (p.tpage & 0xFF9F) | (((semi & 3) as u16) << 5)
        } else {
            p.tpage
        };
        out.push_niebla(
            &Tri {
                pos: [a, b, c],
                color,
                tex: Some(TriTex {
                    uv: p.uv,
                    clut: p.clut,
                    tpage,
                }),
                blend: (semi != 0).then_some(((tpage >> 5) & 3) as u8),
            },
            FACE_MODEL | FACE_NO_ANIM,
            niebla,
        );
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use assets::bsd::SkinPoly;

    #[test]
    fn malla_con_piel() {
        let poly = |verts| SkinPoly {
            colors: [0x3400_1020, 0x80_8080, 0x10_2030],
            uv: [[0, 0], [10, 0], [0, 10]],
            clut: 0x7FC0,
            tpage: 0x8,
            verts,
        };
        let mesh = SkinMesh {
            polys: vec![
                poly([[0, 0], [1, 0], [0, 1]]),
                // El grupo 1 no tiene un segundo vértice: se salta.
                poly([[0, 0], [1, 1], [0, 1]]),
            ],
        };
        let skinned = Skinned {
            groups: vec![vec![[0, 0, 0], [5, 0, 0]], vec![[0, 5, 0]]],
            joints: vec![None, None],
            last: Some([0, 5, 0]),
        };
        let m = skin_mesh(&mesh, &skinned);
        assert_eq!(m.triangles(), 1);
    }
}
