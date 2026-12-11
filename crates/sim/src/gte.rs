//! Las operaciones de la GTE que usa la colisión, con sus anchos: los registros de pantalla e IR son de
//! 16 bits y MAC0/MAC1 se leen como 32.

/// `NCLIP` con `ldsxy3(a, b, c)`: el producto cruzado 2D de (b − a) y (c − a), con cada coordenada
/// recortada a 16 bits como al cargarla en SXY.
pub(crate) fn nclip(a: [i32; 2], b: [i32; 2], c: [i32; 2]) -> i32 {
    let s = |p: [i32; 2]| [i64::from(p[0] as i16), i64::from(p[1] as i16)];
    let ([x0, y0], [x1, y1], [x2, y2]) = (s(a), s(b), s(c));
    (x0 * y1 + x1 * y2 + x2 * y0 - x0 * y2 - x1 * y0 - x2 * y1) as i32
}

/// `MVMVA` sin desplazamiento con una fila de 16 bits por un vector de 16 bits (`gte_dotrow0`,
/// `gte_rtir_sf0`): MAC1.
pub(crate) fn punto(fila: [i32; 3], v: [i16; 3]) -> i32 {
    (0..3)
        .map(|k| i64::from(fila[k] as i16) * i64::from(v[k]))
        .sum::<i64>() as i32
}

/// Una matriz de giro de la GTE: 3×3 en 4.12.
pub(crate) type Matriz = [[i32; 3]; 3];

/// `RotMatrixYXZ` de libgte: Y · X · Z con ángulos de 4096 por vuelta, en 4.12. Con un solo eje es exacta;
/// el orden de los redondeos con varios sigue la forma habitual de libgte.
pub(crate) fn rot_yxz(r: [i32; 3]) -> Matriz {
    use crate::trig::{rcos, rsin};
    let (sx, cx) = (rsin(r[0]), rcos(r[0]));
    let (sy, cy) = (rsin(r[1]), rcos(r[1]));
    let (sz, cz) = (rsin(r[2]), rcos(r[2]));
    let t = (sy * sx) >> 12;
    let u = (cy * sx) >> 12;
    [
        [
            (cy * cz + t * sz) >> 12,
            (t * cz - cy * sz) >> 12,
            (sy * cx) >> 12,
        ],
        [(cx * sz) >> 12, (cx * cz) >> 12, -sx],
        [
            (u * sz - sy * cz) >> 12,
            (sy * sz + u * cz) >> 12,
            (cy * cx) >> 12,
        ],
    ]
}

/// `RotMatrix` de libgte: X · Y · Z con ángulos de 4096 por vuelta, en 4.12, con los mismos redondeos
/// que [`rot_yxz`].
pub(crate) fn rot_xyz(r: [i32; 3]) -> Matriz {
    use crate::trig::{rcos, rsin};
    let (sx, cx) = (rsin(r[0]), rcos(r[0]));
    let (sy, cy) = (rsin(r[1]), rcos(r[1]));
    let (sz, cz) = (rsin(r[2]), rcos(r[2]));
    let t = (sx * sy) >> 12;
    let u = (cx * sy) >> 12;
    [
        [(cy * cz) >> 12, -(cy * sz) >> 12, sy],
        [
            (t * cz + cx * sz) >> 12,
            (cx * cz - t * sz) >> 12,
            -(sx * cy) >> 12,
        ],
        [
            (sx * sz - u * cz) >> 12,
            (u * sz + sx * cz) >> 12,
            (cx * cy) >> 12,
        ],
    ]
}

/// `rtv0` (`MVMVA` con desplazamiento de 12, sin traslación): MAC1–3 leídos como 32 bits.
pub(crate) fn girar(m: &Matriz, v: [i16; 3]) -> [i32; 3] {
    m.map(|f| {
        ((0..3)
            .map(|k| i64::from(f[k]) * i64::from(v[k]))
            .sum::<i64>()
            >> 12) as i32
    })
}
