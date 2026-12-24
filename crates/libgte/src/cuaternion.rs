//! Cuaterniones de las poses en 1.12 (`Quat`: x, y, z, w; 0x1000 es 1): la mezcla de dos por cuartos (`pose.c`) y su
//! matriz de giro (`Quat_ToMatrix`, SLUS), en el mismo punto fijo que el original. Las usan los datos que salen del
//! disco (las poses de los `.bsd`) y la simulación, que posa los cuerpos de los jugadores.

use super::{raiz12, ratan2, rsin};

/// Un cuaternión: x, y, z, w.
pub type Cuaternion = [i16; 4];

/// Matriz de giro en 4.12: `m[fila][columna]`, que se aplica como `m · v`.
pub type Matriz = [[i32; 3]; 3];

/// La identidad en 4.12.
pub const IDENTIDAD: Matriz = [[0x1000, 0, 0], [0, 0x1000, 0], [0, 0, 0x1000]];

/// Por debajo de este `1 − coseno` (4.12) entre dos cuaterniones la interpolación es lineal
/// (`k_SlerpLinear`, 0x8009EAAC en LEVEL.BIN).
pub const MEZCLA_LINEAL: i32 = 140;

/// Margen alrededor de 0x1000 del coseno (4.12) en el que dos cuaterniones se toman por iguales
/// (`k_SlerpEps`, 0x8009EAB0 en LEVEL.BIN).
pub const MEZCLA_IGUALES: i32 = 8;

/// Interpola `cuartos` cuartos (1, 2 o 3) del camino de `a` a `b`, como `inl_SlerpQuarter`,
/// `inl_SlerpHalf` e `inl_Slerp3Quarters` (`pose.c`): por el camino corto, lineal si están muy cerca y,
/// si no, con los pesos sen((1−t)·θ)/sen θ y sen(t·θ)/sen θ. Si casi coinciden, el de 1/4 copia `a` y
/// los otros dos copian `b`. Con otro número de cuartos devuelve `a`.
pub fn mezclar(a: Cuaternion, b: Cuaternion, cuartos: u8) -> Cuaternion {
    if !(1..=3).contains(&cuartos) {
        return a;
    }
    let (qa, qb) = (a, b);
    let a = a.map(i32::from);
    let b = b.map(i32::from);
    let mut d = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3] + 0x800) >> 12;
    if (0x1000 - MEZCLA_IGUALES..=0x1000 + MEZCLA_IGUALES).contains(&d) {
        return if cuartos == 1 { qa } else { qb };
    }
    let neg = d < 0;
    if neg {
        d = -d;
    }
    // Lineal: el de 1/2 con el signo de `b` cambiado da (a − b + 1) >> 1, y así los demás.
    let s = raiz12((0x0100_0800 - d * d) >> 12);
    if 0x1000 - d < MEZCLA_LINEAL || s <= 0 {
        let nb = b.map(|c| if neg { -c } else { c });
        return std::array::from_fn(|i| {
            (match cuartos {
                1 => a[i] + ((nb[i] - a[i] + 2) >> 2),
                2 => (a[i] + nb[i] + 1) >> 1,
                _ => nb[i] + ((a[i] - nb[i] + 2) >> 2),
            }) as i16
        });
    }
    let ang = ratan2(s, d);
    let h = if cuartos == 2 {
        (ang + 1) >> 1
    } else {
        (ang + 2) >> 2
    };
    let ka = (rsin(ang - h) << 17) / s;
    let mut kb = (rsin(h) << 17) / s;
    if neg {
        kb = -kb;
    }
    // El de 3/4 cambia los pesos de sitio (y con el signo de `b` cambiado da el cuaternión opuesto, que
    // es el mismo giro).
    let (ka, kb) = if cuartos == 3 { (kb, ka) } else { (ka, kb) };
    std::array::from_fn(|i| {
        ((i64::from(ka) * i64::from(a[i]) + i64::from(kb) * i64::from(b[i]) + 0x10000) >> 17) as i16
    })
}

/// `Pose_SlerpQuarter` de LEVEL2P (pose.c:492): un cuarto del camino de `a` a `b`, como [`mezclar`] salvo en el caso
/// lineal con el coseno negativo, que redondea al revés y da el cuaternión opuesto (el mismo giro).
pub fn mezclar_cuarto(a: Cuaternion, b: Cuaternion) -> Cuaternion {
    let d = ((0..4)
        .map(|k| i32::from(a[k]) * i32::from(b[k]))
        .sum::<i32>()
        + 0x800)
        >> 12;
    if d < 0 && 0x1000 + d < MEZCLA_LINEAL {
        return std::array::from_fn(|k| {
            let (a, b) = (i32::from(a[k]), i32::from(b[k]));
            (((b + a + 2) >> 2) - a) as i16
        });
    }
    mezclar(a, b, 1)
}

/// Matriz de giro de un cuaternión (`Quat_ToMatrix`, SLUS; `inl_QuatToMatrix`, `inlines.h`): los
/// productos van en 4.12 con el redondeo del GTE, y sale la traspuesta de la matriz habitual (gira con
/// el conjugado).
pub fn matriz(q: Cuaternion) -> Matriz {
    let [x, y, z, w] = q.map(i32::from);
    // Cada término es la suma de dos productos desplazada 12 bits de una vez, como el GTE (rtv0 con sf).
    let p = |a: i32, b: i32, c: i32, d: i32| (2 * (a * b + c * d)) >> 12;
    [
        [p(x, x, w, w) - 0x1000, p(x, y, z, w), p(x, z, -w, y)],
        [p(x, y, -z, w), p(y, y, w, w) - 0x1000, p(y, z, w, x)],
        [
            p(x, z, y, w),
            p(y, z, -x, w),
            ((((z * z) >> 12) + ((w * w) >> 12)) << 1) - 0x1000,
        ],
    ]
}

/// `m · v` en 4.12, sin desplazar.
pub fn por_vector(m: &Matriz, v: [i16; 3]) -> [i64; 3] {
    m.map(|r| (0..3).map(|i| i64::from(r[i]) * i64::from(v[i])).sum())
}

/// Un paso del recorrido de los huesos de `Skin_TransformBones` (SLUS): con la matriz `m` y la posición `t` (con 19
/// bits de fracción) del padre, la posición del hijo que está en `pos` de sus ejes, con su fracción y redondeada.
pub fn hijo(m: &Matriz, t: [i64; 3], pos: [i16; 3]) -> ([i64; 3], [i32; 3]) {
    let d = por_vector(m, pos);
    let t: [i64; 3] = std::array::from_fn(|k| t[k] + (d[k] << 7));
    // (t·2 + 0x80000) >> 20: la posición redondeada.
    (t, t.map(|c| ((c * 2 + 0x80000) >> 20) as i32))
}

/// La posición de la raíz con los 19 bits de fracción de [`hijo`].
pub fn raiz_fraccion(raiz: [i16; 3]) -> [i64; 3] {
    raiz.map(|c| i64::from(c) << 19)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: Cuaternion = [0, 0, 0, 0x1000];
    /// 90° alrededor de Y.
    const Y90: Cuaternion = [0, 2896, 0, 2896];

    /// Cerca, lineal y con su redondeo; iguales, uno de los dos; con el signo cambiado, el mismo giro.
    #[test]
    fn mezcla_por_cuartos() {
        assert_eq!(mezclar(ID, [0, 400, 0, 4076], 2), [0, 200, 0, 4086]);
        assert_eq!(mezclar(ID, [0, 0, 0, 0xFFF], 1), ID);
        assert_eq!(mezclar(ID, [0, 0, 0, 0xFFF], 3), [0, 0, 0, 0xFFF]);
        assert_eq!(mezclar(ID, Y90, 0), ID);
        let (a, b) = (mezclar(ID, Y90, 2), mezclar(ID, Y90.map(|c| -c), 2));
        assert_eq!(a, b);
        assert!(
            (a[1] - 1567).abs() <= 2 && (a[3] - 3784).abs() <= 2,
            "{a:?}"
        );
    }

    /// El hijo cuelga girado con la matriz del padre y redondeado al entero más cercano.
    #[test]
    fn hijo_en_los_ejes_del_padre() {
        let t = raiz_fraccion([10, 20, 30]);
        assert_eq!(hijo(&IDENTIDAD, t, [100, 0, -1]).1, [110, 20, 29]);
        let p = hijo(&matriz(Y90), t, [100, 0, 0]).1;
        assert!(
            (p[0] - 10).abs() <= 1 && p[1] == 20 && (p[2] - 130).abs() <= 1,
            "{p:?}"
        );
    }
}
