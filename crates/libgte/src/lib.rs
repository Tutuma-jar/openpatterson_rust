//! Trigonometría y raíces de libgte en punto fijo: senos en 4.12 (4096 = 1) de ángulos de 4096 por
//! vuelta, arcotangente y raíces. Solo con enteros, así que dan lo mismo en escritorio y en el
//! navegador: la usan la simulación y los datos que salen del disco para ella (las poses).
//!
//! `rsin`/`rcos` (SLUS 0x8001C9A8/0x8001C908, por `sin_1` 0x8001C9E4) leen un cuarto de seno de una
//! tabla de 1025 `s16` (0x800347EC en el SLUS) con las simetrías de cada cuadrante. La tabla es
//! exactamente `round(sen(i·π/2048)·4096)`; aquí se calcula al compilar solo con enteros, así que sale
//! igual en cualquier plataforma (una prueba con el disco la compara con la del SLUS).

pub mod cuaternion;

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

/// La tabla de arcotangentes de `ratan2` (SLUS 0x8002D4F8): 1025 `s16`, el ángulo (de 4096 por vuelta)
/// cuya tangente es `i / 1024`, de 0 a 512. No sale de ninguna fórmula sencilla (tiene redondeos que no
/// son los del valor exacto), así que se lee del SLUS del disco al cargar ([`instalar_tabla_atan`]).
pub const TABLA_ATAN_SLUS: u32 = 0x8002_D4F8;

/// Entradas de la tabla de `ratan2`.
pub const TABLA_ATAN_LARGO: usize = 1025;

static TABLA_ATAN: std::sync::OnceLock<[i16; TABLA_ATAN_LARGO]> = std::sync::OnceLock::new();

/// Instala la tabla de `ratan2` leída del SLUS. La primera vez cuenta; las siguientes se ignoran si es la
/// misma, y dan error si es otra.
pub fn instalar_tabla_atan(t: [i16; TABLA_ATAN_LARGO]) -> Result<(), String> {
    let puesta = TABLA_ATAN.get_or_init(|| t);
    if *puesta == t {
        Ok(())
    } else {
        Err("otra tabla de ratan2 ya instalada".into())
    }
}

/// Si la tabla de `ratan2` del SLUS está instalada.
pub fn tabla_atan_instalada() -> bool {
    TABLA_ATAN.get().is_some()
}

/// `ratan_tbl[i]`: la del SLUS si está instalada; si no, el mayor ángulo del primer octante cuya
/// tangente (por la tabla del seno) no pasa de `i / 1024`, que difiere en ±1 en unas 190 entradas.
fn atan_tabla(i: usize) -> i32 {
    if let Some(t) = TABLA_ATAN.get() {
        return i32::from(t[i]);
    }
    let i = i as i64;
    let (mut lo, mut hi) = (0i32, 0x200i32);
    while lo < hi {
        let m = (lo + hi + 1) / 2;
        // tan(m) ≤ i / 1024  ⇔  sin(m) · 1024 ≤ cos(m) · i.
        if i64::from(rsin(m)) * 1024 <= i64::from(rcos(m)) * i {
            lo = m;
        } else {
            hi = m - 1;
        }
    }
    lo
}

/// `ratan2(y, x)` de libgte (SLUS 0x8001536C): el ángulo de (x, y) en 4096 por vuelta, de −2048 a 2048,
/// como el asm: con |y| < |x| busca `ratan_tbl[(|y| << 10) / |x|]` (o `|y| / (|x| >> 10)` si |y| pasa de
/// 21 bits, para no desbordar), si no `0x400 − ratan_tbl[(|x| << 10) / |y|]`; luego refleja por los
/// signos. Las divisiones truncan como `div` del R3000; `abs` es `negu` (−2³¹ se queda igual).
pub fn ratan2(y: i32, x: i32) -> i32 {
    let (neg_x, neg_y) = (x < 0, y < 0);
    let x = if neg_x { x.wrapping_neg() } else { x };
    let y = if neg_y { y.wrapping_neg() } else { y };
    if x == 0 && y == 0 {
        return 0;
    }
    // `div` del R3000: con divisor 0 o −2³¹ / −1 el asm se para en `break`; aquí no se llega con
    // valores del juego y se da 0.
    let div = |a: i32, b: i32| a.checked_div(b).unwrap_or(0);
    let indice = |a: i32| usize::try_from(a).unwrap_or(0).min(TABLA_ATAN_LARGO - 1);
    let mut v = if y < x {
        let t = if y & 0x7FE0_0000 != 0 {
            div(y, x >> 10)
        } else {
            div(y.wrapping_shl(10), x)
        };
        atan_tabla(indice(t))
    } else {
        let t = if x & 0x7FE0_0000 != 0 {
            div(x, y >> 10)
        } else {
            div(x.wrapping_shl(10), y)
        };
        0x400 - atan_tabla(indice(t))
    };
    if neg_x {
        v = 0x800 - v;
    }
    if neg_y { -v } else { v }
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

/// `LZCS`/`LZCR` de la GTE: cuántos bits de cabeza son iguales al del signo (32 con 0 y con −1).
fn lzcr(a: i32) -> u32 {
    if a < 0 {
        (!a).leading_zeros()
    } else {
        a.leading_zeros()
    }
}

/// `lh sqrt_tbl[k]` (SLUS 0x8003440C): para k de 0 a 191, ⌊√(k + 64) · 512⌋. Con entradas negativas el
/// asm lee por delante de la tabla (k de −320 a −129), y lo que hay ahí es el final de la tabla de senos y
/// cosenos de `RotMatrix` (0x8003040C, una palabra `sin | cos << 16` por cada ángulo de 0 a 4095, que
/// termina justo donde empieza esta): la media palabra k es el seno (k par) o el coseno (k impar) del
/// ángulo 4096 + ⌊k / 2⌋.
fn raiz_tabla(k: i32) -> i32 {
    match k {
        0..=191 => isqrt(((k + 64) as u64) << 18) as i32,
        -2048..=-1 => {
            let ang = 0x1000 + (k >> 1);
            if k & 1 == 0 { rsin(ang) } else { rcos(ang) }
        }
        _ => 0,
    }
}

/// La parte común de `SquareRoot0` y `SquareRoot12`: normaliza `a` a 8 bits con un número par de bits de
/// cabeza (`LZCS`) y da la entrada de la tabla y el número par `n` de bits quitados. `None` con 0 y −1.
fn raiz_normaliza(a: i32) -> Option<(i32, i32)> {
    let ceros = lzcr(a);
    if ceros == 32 {
        return None;
    }
    let n = (ceros & !1) as i32;
    // `srav`/`sllv`: aritmético a la derecha, y a la izquierda con desbordamiento.
    let v = if n < 24 {
        a >> (24 - n)
    } else {
        a.wrapping_shl((n - 24) as u32)
    };
    Some((raiz_tabla(v - 64), n))
}

/// `SquareRoot12` de libgte (SLUS 0x8001BC68): la raíz de un 4.12 en 4.12 por la tabla de `SquareRoot0`,
/// desplazada `(19 − n) / 2` (a la izquierda, o a la derecha lógico si es negativo). Pierde precisión
/// frente a la raíz exacta. 0 con 0 y −1; con negativos da lo que sale de leer por delante de la tabla.
pub fn raiz12(x: i32) -> i32 {
    let Some((t, n)) = raiz_normaliza(x) else {
        return 0;
    };
    let medio = (19 - n) >> 1;
    if medio >= 0 {
        t.wrapping_shl(medio as u32)
    } else {
        ((t as u32) >> (-medio) as u32) as i32
    }
}

/// `SquareRoot0` de libgte (SLUS 0x80016188): la raíz de un entero con su tabla de 192 entradas,
/// desplazada `(31 − n) / 2` y luego 12 a la derecha (lógico). Pierde algo de precisión frente a ⌊√a⌋.
/// Con 0 o −1 da 0; con negativos, lo que sale de leer por delante de la tabla (`Stars_Init` lo hace).
pub fn raiz0(a: i32) -> i32 {
    let Some((t, n)) = raiz_normaliza(a) else {
        return 0;
    };
    let medio = (31 - n) >> 1;
    ((t.wrapping_shl(medio as u32) as u32) >> 12) as i32
}

/// `rsqrt_table` del SLUS (0x8002DD3C), 192 entradas: ⌊32768 / √(k + 64)⌋, que es ⌊√(2³⁰ / (k + 64))⌋. Se calcula
/// (da lo mismo que la del disco, comprobado en la fase T1).
const fn tabla_rsqrt() -> [i32; 192] {
    let mut t = [0i32; 192];
    let mut k = 0;
    while k < 192 {
        let n = (1u64 << 30) / (k as u64 + 64);
        // Raíz entera por bisección (const).
        let (mut lo, mut hi) = (0u64, 1u64 << 16);
        while lo < hi {
            let m = (lo + hi).div_ceil(2);
            if m * m <= n {
                lo = m;
            } else {
                hi = m - 1;
            }
        }
        t[k] = lo as i32;
        k += 1;
    }
    t
}

const RSQRT: [i32; 192] = tabla_rsqrt();

/// `VectorNormal`, `VectorNormalS` y `VectorNormalSS` de libgte (SLUS 0x800169FC, con `VectorNormal_Core` en
/// 0x80016A70): `v` a longitud 4096. Las componentes entran en IR1–3 (16 bits); la suma de los cuadrados (`sqr0`,
/// 32 bits) se normaliza con `LZCS` a un número par de ceros, sus 8 bits altos buscan `1/√` en `rsqrt_table` y cada
/// componente sale de `gpf` (`IR0 · IR`, sin desplazar) desplazada `(31 − ceros) / 2`. Devuelve también la suma de
/// los cuadrados, que queda en `v0`.
pub fn vector_normal(v: [i32; 3]) -> ([i32; 3], i32) {
    let ir = v.map(|c| i32::from(c as i16));
    let suma = ir
        .iter()
        .map(|&c| c.wrapping_mul(c))
        .fold(0i32, i32::wrapping_add);
    if suma == 0 {
        // LZCR = 32: el desplazamiento sale −1 (31 en el `srav`) y los MAC son 0.
        return ([0; 3], 0);
    }
    let ceros = (if suma < 0 { !suma } else { suma }).leading_zeros() as i32 & !1;
    let desp = (31 - ceros) >> 1;
    let t = if ceros >= 24 {
        suma << (ceros - 24)
    } else {
        suma >> (24 - ceros)
    };
    // Con una suma negativa (más de 2³¹: en la consola el `add` salta antes) el índice se sale de la tabla.
    let f = usize::try_from(t - 64)
        .ok()
        .and_then(|i| RSQRT.get(i))
        .copied()
        .unwrap_or(0);
    (ir.map(|c| f.wrapping_mul(c) >> (desp & 31)), suma)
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
        assert_eq!(raiz12(-1), 0);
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

    #[test]
    fn raiz_de_negativos_lee_la_tabla_de_senos() {
        // Por delante de la tabla de raíces están los últimos senos y cosenos de la de `RotMatrix`: la
        // media palabra −320 es el seno de 4096 − 160 y la −129, el coseno de 4096 − 65.
        assert_eq!(raiz_tabla(-320), rsin(0x1000 - 160));
        assert_eq!(raiz_tabla(-129), rcos(0x1000 - 65));
        assert_eq!(raiz0(-1), 0);
        // −2³¹: 1 bit de cabeza, n = 0, v = −128, k = −192: el seno de 4000.
        assert_eq!(raiz0(i32::MIN), ((rsin(4000) << 15) as u32 >> 12) as i32);
    }
}
