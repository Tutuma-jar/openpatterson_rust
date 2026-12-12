//! Las operaciones de la GTE que usa la colisión, con sus anchos: los registros de pantalla e IR son de
//! 16 bits y MAC0/MAC1 se leen como 32.

/// `NCLIP` con `ldsxy3(a, b, c)`: el producto cruzado 2D de (b − a) y (c − a), con cada coordenada
/// recortada a 16 bits como al cargarla en SXY.
pub fn nclip(a: [i32; 2], b: [i32; 2], c: [i32; 2]) -> i32 {
    let s = |p: [i32; 2]| [i64::from(p[0] as i16), i64::from(p[1] as i16)];
    let ([x0, y0], [x1, y1], [x2, y2]) = (s(a), s(b), s(c));
    (x0 * y1 + x1 * y2 + x2 * y0 - x0 * y2 - x1 * y0 - x2 * y1) as i32
}

/// `MVMVA` sin desplazamiento con una fila de 16 bits por un vector de 16 bits (`gte_dotrow0`,
/// `gte_rtir_sf0`): MAC1.
pub fn punto(fila: [i32; 3], v: [i16; 3]) -> i32 {
    (0..3)
        .map(|k| i64::from(fila[k] as i16) * i64::from(v[k]))
        .sum::<i64>() as i32
}

/// Una matriz de giro de la GTE: 3×3 en 4.12.
pub type Matriz = [[i32; 3]; 3];

/// Seno y coseno de un ángulo de `RotMatrix*`: el ángulo se lee como `s16` (`lh` del `SVECTOR`) y se
/// busca en la tabla de 4096 ángulos (0x8003040C, `sin | cos << 16`); con negativos, la del opuesto con
/// el seno cambiado de signo (que es lo mismo que [`rsin`]/[`rcos`] del ángulo).
fn sen_cos(a: i32) -> (i32, i32) {
    use crate::trig::{rcos, rsin};
    let a = i32::from(a as i16);
    (rsin(a), rcos(a))
}

/// `RotMatrixYXZ` de libgte (SLUS 0x8001AF98): Y · X · Z con ángulos de 4096 por vuelta, en 4.12, con los
/// productos y los redondeos (`>> 12` de cada producto) en el orden del asm.
pub fn rot_yxz(r: [i32; 3]) -> Matriz {
    let (sx, cx) = sen_cos(r[0]);
    let (sy, cy) = sen_cos(r[1]);
    let (sz, cz) = sen_cos(r[2]);
    let t = (sy * sx) >> 12;
    let u = (cy * sx) >> 12;
    [
        [
            ((cy * cz) >> 12) + ((t * sz) >> 12),
            -((cy * sz) >> 12) + ((t * cz) >> 12),
            (sy * cx) >> 12,
        ],
        [(sz * cx) >> 12, (cz * cx) >> 12, -sx],
        [
            -((sy * cz) >> 12) + ((u * sz) >> 12),
            ((sy * sz) >> 12) + ((u * cz) >> 12),
            (cy * cx) >> 12,
        ],
    ]
}

/// `RotMatrix` de libgte (SLUS 0x8001676C): X · Y · Z con ángulos de 4096 por vuelta, en 4.12, con los
/// productos y los redondeos en el orden del asm (los negativos se niegan antes de desplazar).
pub fn rot_xyz(r: [i32; 3]) -> Matriz {
    let (sx, cx) = sen_cos(r[0]);
    let (sy, cy) = sen_cos(r[1]);
    let (sz, cz) = sen_cos(r[2]);
    let t = (cz * -sy) >> 12;
    let u = (sz * -sy) >> 12;
    [
        [(cz * cy) >> 12, (-(sz * cy)) >> 12, sy],
        [
            ((sz * cx) >> 12) - ((t * sx) >> 12),
            ((cz * cx) >> 12) + ((u * sx) >> 12),
            (-(cy * sx)) >> 12,
        ],
        [
            ((sz * sx) >> 12) + ((t * cx) >> 12),
            ((cz * sx) >> 12) - ((u * cx) >> 12),
            (cy * cx) >> 12,
        ],
    ]
}

/// `rtv0` (`MVMVA` con desplazamiento de 12, sin traslación): MAC1–3 leídos como 32 bits.
pub fn girar(m: &Matriz, v: [i16; 3]) -> [i32; 3] {
    m.map(|f| {
        ((0..3)
            .map(|k| i64::from(f[k]) * i64::from(v[k]))
            .sum::<i64>()
            >> 12) as i32
    })
}
