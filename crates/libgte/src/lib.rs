//! Trigonometría y raíces de libgte en punto fijo: senos en 4.12 (4096 = 1) de ángulos de 4096 por
//! vuelta, arcotangente y raíces. Solo con enteros, así que dan lo mismo en escritorio y en el
//! navegador: la usan la simulación y los datos que salen del disco para ella (las poses).
//!
//! `rsin`/`rcos` (SLUS 0x8001C9A8/0x8001C908, por `sin_1` 0x8001C9E4) leen un cuarto de seno de una
//! tabla de 1025 `s16` (0x800347EC en el SLUS) con las simetrías de cada cuadrante. La tabla es
//! exactamente `round(sen(i·π/2048)·4096)`; aquí se calcula al compilar solo con enteros, así que sale
//! igual en cualquier plataforma (una prueba con el disco la compara con la del SLUS).

/// π con 60 bits de fracción (0x3.243F6A8885A308D3…).
const PI_Q60: i128 = 0x3243_F6A8_885A_308D;
const Q: u32 = 60;

/// `a · b` con 60 bits de fracción.
const fn mul_q60(a: i128, b: i128) -> i128 {
    (a * b) >> Q
}

/// sen(i·π/2048) · 4096 redondeado, para 0 ≤ i ≤ 1024, por la serie de Taylor en 4.60.
const fn seno_tabla(i: i128) -> i16 {
    let x = PI_Q60 * i / 2048;
    let x2 = mul_q60(x, x);
    // x − x³/3! + x⁵/5! − …: cada término sale del anterior · −x² / ((2k)(2k+1)).
    let mut termino = x;
    let mut suma = x;
    let mut k = 1;
    while k < 16 {
        termino = -mul_q60(termino, x2) / ((2 * k) * (2 * k + 1));
        suma += termino;
        k += 1;
    }
    ((suma * 4096 + (1 << (Q - 1))) >> Q) as i16
}

/// Un cuarto de seno: `TABLA[i]` = sen(i · 90° / 1024) en 4.12.
const TABLA: [i16; 1025] = {
    let mut t = [0i16; 1025];
    let mut i = 0;
    while i <= 1024 {
        t[i] = seno_tabla(i as i128);
        i += 1;
    }
    t
};

/// `rsin` de libgte: seno en 4.12 de un ángulo de 4096 por vuelta (cualquier entero; se toma módulo
/// 4096, que con complemento a dos da lo mismo que el `−sin_1(−a)` del original).
pub fn rsin(a: i32) -> i32 {
    let a = (a & 0xFFF) as usize;
    i32::from(match a {
        0..=0x400 => TABLA[a],
        0x401..=0x800 => TABLA[0x800 - a],
        0x801..=0xC00 => -TABLA[a - 0x800],
        _ => -TABLA[0x1000 - a],
    })
}

/// `rcos` de libgte: coseno en 4.12.
pub fn rcos(a: i32) -> i32 {
    rsin(a.wrapping_add(0x400))
}

/// `ratan2(y, x)` de libgte: el ángulo de (x, y) en 4096 por vuelta, de −2048 a 2048. Aquí se busca en
/// la tabla del seno el mayor ángulo del primer octante cuya tangente no pasa de la razón (el original
/// usa una tabla de arcotangentes; ver `docs/divergencias.md`).
pub fn ratan2(y: i32, x: i32) -> i32 {
    if x == 0 && y == 0 {
        return 0;
    }
    let (ax, ay) = (i64::from(x).abs(), i64::from(y).abs());
    // Primer octante: 0 ≤ menor ≤ mayor.
    let (mayor, menor) = if ay > ax { (ay, ax) } else { (ax, ay) };
    let (mut lo, mut hi) = (0i32, 0x200i32);
    while lo < hi {
        let m = (lo + hi + 1) / 2;
        // tan(m) ≤ menor / mayor  ⇔  sin(m) · mayor ≤ cos(m) · menor.
        if i64::from(rsin(m)) * mayor <= i64::from(rcos(m)) * menor {
            lo = m;
        } else {
            hi = m - 1;
        }
    }
    let mut a = if ay > ax { 0x400 - lo } else { lo };
    if x < 0 {
        a = 0x800 - a;
    }
    if y < 0 { -a } else { a }
}

/// Raíz cuadrada entera por defecto (⌊√x⌋).
pub fn isqrt(x: u64) -> u64 {
    if x < 2 {
        return x;
    }
    // Newton desde arriba: baja hasta la raíz por defecto.
    let mut r = 1u64 << (x.ilog2() / 2 + 1);
    loop {
        let s = (r + x / r) / 2;
        if s >= r {
            return r;
        }
        r = s;
    }
}

/// `SquareRoot12` de libgte: la raíz de un 4.12 en 4.12. La original sale de una tabla; aquí es la
/// raíz entera por defecto de `x · 4096` (0 con `x` ≤ 0).
pub fn raiz12(x: i32) -> i32 {
    if x <= 0 {
        return 0;
    }
    isqrt((x as u64) << 12) as i32
}

/// `SquareRoot0` de libgte: la raíz de un entero con su tabla de 192 entradas, que vale
/// ⌊√k · 512⌋ para k de 64 a 255. Normaliza `a` a 8 bits con un número par de ceros de cabeza
/// (`LZCS`), toma la entrada y la desplaza la mitad: pierde algo de precisión frente a ⌊√a⌋. Con
/// 0 o −1 (32 bits iguales de cabeza) da 0.
pub fn raiz0(a: i32) -> i32 {
    let ceros = if a < 0 {
        (!a).leading_zeros()
    } else {
        a.leading_zeros()
    };
    if ceros == 32 {
        return 0;
    }
    let n = (ceros & !1) as i32;
    let medio = (31 - n) >> 1;
    let v = if n < 24 { a >> (24 - n) } else { a << (n - 24) };
    // `lh` de la tabla: fuera de 64..255 (solo con negativos) lee otra cosa; aquí, 0.
    let t = match v {
        64..=255 => isqrt((v as u64) << 18) as i32,
        _ => 0,
    };
    ((t << medio) as u32 >> 12) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valores_conocidos() {
        assert_eq!(rsin(0), 0);
        assert_eq!(rsin(0x400), 4096);
        assert_eq!(rsin(0x800), 0);
        assert_eq!(rsin(0xC00), -4096);
        assert_eq!(rcos(0), 4096);
        assert_eq!(rcos(0x800), -4096);
        // sen 45° = 0,7071.
        assert_eq!(rsin(0x200), 2896);
        // Los primeros de la tabla: 6,28 → 6; 12,57 → 13.
        assert_eq!(&TABLA[..5], &[0, 6, 13, 19, 25]);
    }

    #[test]
    fn simetrias_y_periodo() {
        for a in -5000..5000 {
            assert_eq!(rsin(a), rsin(a + 4096), "{a}");
            assert_eq!(rsin(-a), -rsin(a), "{a}");
            assert_eq!(rsin(0x800 - a), rsin(a), "{a}");
            assert_eq!(rcos(a), rsin(a + 0x400), "{a}");
        }
    }

    #[test]
    fn igual_que_el_seno_redondeado() {
        // En coma flotante solo para comprobar: la tabla es el seno redondeado.
        for (i, &v) in TABLA.iter().enumerate() {
            let f = ((i as f64) * std::f64::consts::PI / 2048.0).sin() * 4096.0;
            assert_eq!(i32::from(v), f.round() as i32, "{i}");
        }
    }

    #[test]
    fn arcotangente() {
        assert_eq!(ratan2(0, 100), 0);
        assert_eq!(ratan2(100, 0), 0x400);
        assert_eq!(ratan2(100, 100), 0x200);
        assert_eq!(ratan2(0, -100), 0x800);
        assert_eq!(ratan2(-100, 0), -0x400);
        assert_eq!(ratan2(-100, -100), -0x600);
        for a in (-2047..2048).step_by(37) {
            let b = ratan2(rsin(a) * 8, rcos(a) * 8);
            assert!((b - a).abs() <= 1, "{a} → {b}");
        }
    }

    #[test]
    fn raiz_por_defecto() {
        for x in 0..10_000u64 {
            let r = isqrt(x);
            assert!(r * r <= x && (r + 1) * (r + 1) > x, "{x}");
        }
        assert_eq!(isqrt(u64::MAX), u64::from(u32::MAX));
    }

    #[test]
    fn raiz_en_4_12() {
        assert_eq!(raiz12(0), 0);
        assert_eq!(raiz12(-5), 0);
        assert_eq!(raiz12(0x1000), 0x1000);
        assert_eq!(raiz12(0x4000), 0x2000);
        // √0,5 = 0,7071 → 2896,3.
        assert_eq!(raiz12(0x800), 2896);
    }

    #[test]
    fn raiz_de_libgte() {
        assert_eq!(raiz0(0), 0);
        assert_eq!(raiz0(1), 1);
        assert_eq!(raiz0(64), 8);
        assert_eq!(raiz0(0x1000_0000), 0x4000);
        // Por debajo de la exacta, como mucho un 1,6 % y una unidad (la entrada se queda en 8 bits).
        for a in (1..0x7FFF_0000).step_by(0x0123_4567) {
            let r = raiz0(a);
            let e = isqrt(a as u64) as i32;
            assert!(r <= e && e - r <= e / 64 + 1, "{a}: {r} {e}");
        }
        // Trunca: √99 = 9,95.
        assert_eq!(raiz0(99), 9);
        assert_eq!(raiz0(99 << 16), 2547);
    }
}
