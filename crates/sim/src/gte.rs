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

/// La división de la perspectiva de la GTE (`RTPS`): `h / sz` en 1.16, con la tabla de recíprocos y los dos pasos de
/// Newton-Raphson del chip (no es la división exacta: a veces sale uno de más o de menos). 0x1FFFF si `sz` no pasa de
/// la mitad de `h`.
pub fn dividir(h: i32, sz: i32) -> i32 {
    if h >= sz * 2 {
        return 0x1_FFFF;
    }
    let ceros = (sz as u16).leading_zeros();
    let d = i64::from(sz) << ceros;
    let i = (d - 0x7FC0) >> 7;
    let u = ((0x4_0000 / (i + 0x100) + 1) / 2 - 0x101).max(0) + 0x101;
    let d = (0x200_0080 - d * u) >> 8;
    let d = (0x80 + d * u) >> 8;
    ((((i64::from(h) << ceros) * d + 0x8000) >> 16) as i32).min(0x1_FFFF)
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

/// Un registro IR de la GTE con `lm = 0`: saturado a 16 bits.
fn ir16(x: i64) -> i32 {
    x.clamp(-0x8000, 0x7FFF) as i32
}

/// `ApplyRotMatrix` de libgte (SLUS 0x8001556C): `rtv0` con la matriz de giro y el resultado leído de IR1–3,
/// saturado a 16 bits. La matriz de la GTE es de 16 bits.
pub fn aplicar_giro(m: &Matriz, v: [i16; 3]) -> [i32; 3] {
    m.map(|f| {
        ir16(
            (0..3)
                .map(|k| i64::from(f[k] as i16) * i64::from(v[k]))
                .sum::<i64>()
                >> 12,
        )
    })
}

/// `ApplyMatrixLV` de libgte (SLUS 0x800163E8): `m · v >> 12` con `v` de 32 bits, que el original parte en
/// `v >> 15` y `v & 0x7FFF` (con el signo aparte) y junta como `(m · alto) · 8 + (m · bajo) >> 12`.
pub fn aplicar_lv(m: &Matriz, v: [i32; 3]) -> [i32; 3] {
    let partes = v.map(|x| {
        if x >= 0 {
            (x >> 15, x & 0x7FFF)
        } else {
            let y = x.wrapping_neg();
            ((y >> 15).wrapping_neg(), (y & 0x7FFF).wrapping_neg())
        }
    });
    m.map(|f| {
        let fila = f.map(|e| i64::from(e as i16));
        // El alto entra en IR (16 bits); el producto sin desplazar se lee de MAC (32 bits).
        let alto = (0..3)
            .map(|k| fila[k] * i64::from(partes[k].0 as i16))
            .sum::<i64>() as i32;
        let bajo = ((0..3)
            .map(|k| fila[k] * i64::from(partes[k].1))
            .sum::<i64>()
            >> 12) as i32;
        bajo.wrapping_add(alto.wrapping_mul(8))
    })
}

/// `MulMatrix2` de libgte (SLUS 0x8001BD08): `a · b`, columna a columna por la GTE (`rtv0` con IR saturado a 16
/// bits).
pub fn mul_matrix2(a: &Matriz, b: &Matriz) -> Matriz {
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            ir16(
                (0..3)
                    .map(|k| i64::from(a[r][k] as i16) * i64::from(b[k][c] as i16))
                    .sum::<i64>()
                    >> 12,
            )
        })
    })
}

/// `TransposeMatrix` de libgte (SLUS 0x8001BC28).
pub fn traspuesta(m: &Matriz) -> Matriz {
    std::array::from_fn(|r| std::array::from_fn(|c| m[c][r]))
}

/// `RotMatrixX` de libgte (SLUS 0x80015FC8): `Rx(r) · m`. El ángulo se toma con su signo de 32 bits; cada elemento
/// nuevo es la suma de los dos productos desplazada 12 de una vez y guardada en 16 bits.
pub fn rot_x(r: i32, m: &Matriz) -> Matriz {
    use crate::trig::{rcos, rsin};
    let a = if r >= 0 {
        r & 0xFFF
    } else {
        r.wrapping_neg() & 0xFFF
    };
    let (s, c) = if r >= 0 {
        (rsin(a), rcos(a))
    } else {
        (-rsin(a), rcos(a))
    };
    let e = |x: i32| x as i16 as i32;
    let mut o = *m;
    for k in 0..3 {
        let (y, z) = (e(m[1][k]), e(m[2][k]));
        o[1][k] = e(c.wrapping_mul(y).wrapping_sub(s.wrapping_mul(z)) >> 12);
        o[2][k] = e(s.wrapping_mul(y).wrapping_add(c.wrapping_mul(z)) >> 12);
    }
    o
}

/// La salida de una granada (`Grenade_Create`, projectile.c:1201): la identidad girada con `RotMatrixX` del
/// cabeceo y `(0, 0, rapidez)` por ella (`rtv0`, sin traslación). Devuelve la velocidad vertical y la de avance, en
/// unidades.
pub fn lanzamiento(cabeceo: i32, rapidez: i32) -> (i32, i32) {
    let i = [[0x1000, 0, 0], [0, 0x1000, 0], [0, 0, 0x1000]];
    let m = rot_x(cabeceo, &i);
    let v = girar(&m, [0, 0, rapidez as i16]);
    (v[1], v[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La división de la GTE: saturada desde `h` el doble de `sz` y, por los recíprocos del chip, con uno o dos de más o
    /// de menos que la exacta.
    #[test]
    fn divide_como_la_gte() {
        assert_eq!(dividir(400, 800), 0x8000);
        assert_eq!(dividir(400, 400), 0x1_0000);
        assert_eq!(dividir(400, 200), 0x1_FFFF);
        assert_eq!(dividir(400, 0), 0x1_FFFF);
        for sz in 201..3000 {
            let exacta = 400 * 0x1_0000 / sz;
            assert!(
                (-2..=2).contains(&(dividir(400, sz) - exacta)),
                "{sz} {}",
                dividir(400, sz) - exacta
            );
        }
    }
}
