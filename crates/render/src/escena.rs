//! De los formatos del juego (`assets`) a mallas del renderer.

use assets::tsp::{Face, Tsp};

use crate::mundo::{MeshData, Tri, TriTex};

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
