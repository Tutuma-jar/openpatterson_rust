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
