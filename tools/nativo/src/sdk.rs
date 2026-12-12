//! Funciones del SDK que pide el C del juego y que se ejecutan tal cual están en el SLUS del disco, con el
//! intérprete de MIPS (`mips.rs`) y el GTE propio (`gte.rs`): las matemáticas de libgte (con sus tablas de senos,
//! arcotangentes y raíces del propio SLUS), los `Set*`/`Get*` de primitivas y entornos de libgpu, y la libc de PSY-Q
//! (memoria, cadenas, `rand`, `sprintf`, `new`/`delete`). Son funciones hoja sin hardware: su resultado es el del
//! original por construcción. Las direcciones son las del SLUS_009.74 (config/symbols.txt del decomp).

#![allow(clippy::too_many_arguments)]

use crate::mips;

macro_rules! interpretadas {
    ($($nombre:ident = $dir:expr;)*) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $nombre(a0: u32, a1: u32, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32) -> u32 {
                // Registro de llamadas y vectores (llamadas.rs): aquí no hay gancho de -finstrument-functions.
                let v = crate::llamadas::sdk_entra($nombre as *const () as usize as u32, &[a0, a1, a2, a3]);
                let r = mips::llamar($dir, &[a0, a1, a2, a3, a4, a5, a6, a7]);
                if v {
                    crate::llamadas::sdk_sale(r);
                }
                r
            }
        )*
        /// Direcciones de las funciones que se interpretan.
        pub const INTERPRETADAS: &[(u32, &str)] = &[$(($dir, stringify!($nombre))),*];
    };
}

interpretadas! {
    // libgte: matrices y vectores.
    ApplyMatrixLV = 0x8001_63E8;
    ApplyMatrixSV = 0x8001_DAE0;
    ApplyRotMatrix = 0x8001_556C;
    MulMatrix2 = 0x8001_BD08;
    OuterProduct12 = 0x8001_6578;
    RotMatrix = 0x8001_676C;
    RotMatrixX = 0x8001_5FC8;
    RotMatrixY = 0x8001_6248;
    RotMatrixYXZ = 0x8001_AF98;
    RotMatrixZ = 0x8001_C768;
    RotTrans = 0x8001_6548;
    RotTransSV = 0x8001_6B30;
    ScaleMatrix = 0x8001_65D8;
    TransMatrix = 0x8001_6218;
    TransposeMatrix = 0x8001_BC28;
    // libgte: raíces, ángulos (tablas del SLUS) y registros de control.
    SquareRoot0 = 0x8001_6188;
    SquareRoot12 = 0x8001_BC68;
    ratan2 = 0x8001_536C;
    rcos = 0x8001_C908;
    rsin = 0x8001_C9A8;
    SetGeomOffset = 0x8001_BA78;
    SetGeomScreen = 0x8001_BA68;
    SetFogNear = 0x8001_C6D8;
    // libgpu: primitivas, entornos y TIM.
    SetLineF2 = 0x8001_DB40;
    SetLineG2 = 0x8001_6168;
    SetPolyF4 = 0x8001_B9A8;
    SetPolyFT4 = 0x8001_B9F8;
    SetSprt = 0x8001_C748;
    SetSemiTrans = 0x8001_BA38;
    SetDrawTPage = 0x8001_B9C8;
    SetDrawMode = 0x8001_B8C8;
    GetTPage = 0x8001_B968;
    GetClut = 0x8001_BA18;
    SetDefDrawEnv = 0x8001_BB28;
    SetDefDispEnv = 0x8001_BBE8;
    AddPrim = 0x8001_DD10;
    OpenTIM = 0x8001_DB80;
    ReadTIM = 0x8001_DB90;
    // libc2 de PSY-Q (el C del juego las ve con el prefijo psx_, include/nativo.h).
    psx_memcpy = 0x8001_54EC;
    psx_memset = 0x8001_58AC;
    psx_strcpy = 0x8001_AD48;
    psx_strlen = 0x8001_AC88;
    psx_strcmp = 0x8001_ACC8;
    psx_strcat = 0x8001_ABC8;
    psx_abs = 0x8001_573C;
    libc_abs = 0x8001_573C;
    psx_labs = 0x8001_DB60;
    libc_labs = 0x8001_DB60;
    psx_rand = 0x8001_552C;
    psx_srand = 0x8001_555C;
    psx_sprintf = 0x8001_BE18;
    // libsn: operator new/delete (llaman al malloc/free del juego, que es C compilado).
    psx_builtin_new = 0x8001_6718;
    psx_builtin_delete = 0x8001_DFB0;
    // Lo que pide además la shell, también del SLUS: libgte (registros de control y matrices), libgpu (CLUT y ventana
    // de textura; LoadClut llama al LoadImage del arnés) y libc2.
    MulMatrix = 0x8002_0AA8;
    MulMatrix0 = 0x8002_0BD8;
    RotTransPers = 0x8001_E61C;
    SetColorMatrix = 0x8002_0A78;
    SetLightMatrix = 0x8002_0A28;
    SetRotMatrix = 0x8001_E5EC;
    SetTransMatrix = 0x8002_0BB8;
    SetTexWindow = 0x8001_E57C;
    LoadClut = 0x8001_E1CC;
    LoadClut2 = 0x8001_E23C;
    psx_bzero = 0x8001_E3FC;
    psx_tolower = 0x8001_E2AC;
    psx_toupper = 0x8001_E64C;
    psx_atol = 0x8002_0CE8;
}

/// Una función del SDK interpretada desde C (c/shell/arranque.c), para las que tienen nombre de una función de LEVEL
/// (`SetBackColor`): el C de la shell la declara y solo se enlaza en `nativo_shell`.
#[unsafe(no_mangle)]
pub extern "C" fn nat_interpreta(dir: u32, a0: u32, a1: u32, a2: u32, a3: u32) -> u32 {
    mips::llamar(dir, &[a0, a1, a2, a3])
}

/// Funciones del SDK que van dentro de SHELL.BIN (libgs y DecDCTvlcSize de libpress; DecDCTvlc no decodifica,
/// shell_sdk.rs): se interpretan desde el overlay cargado, y solo en `nativo_shell` (en las mismas direcciones LEVEL
/// tiene otras funciones).
const INTERPRETADAS_SHELL: &[(u32, &str)] = &[
    (0x8007_67E0, "GsGetTimInfo"),
    (0x8007_8378, "DecDCTvlcSize"),
    // La de C de c/shell/arranque.c, que llama al intérprete: la tabla la tiene en esta dirección (symbols.txt), y
    // sin esto el intérprete volvería a llamarla en vez de entrar.
    (0x8002_0A58, "SetBackColor"),
];

macro_rules! interpretadas_shell {
    ($($nombre:ident = $dir:expr;)*) => {
        $(
            #[unsafe(no_mangle)]
            pub extern "C" fn $nombre(a0: u32, a1: u32, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32) -> u32 {
                let v = crate::llamadas::sdk_entra($nombre as *const () as usize as u32, &[a0, a1, a2, a3]);
                let r = mips::llamar($dir, &[a0, a1, a2, a3, a4, a5, a6, a7]);
                if v {
                    crate::llamadas::sdk_sale(r);
                }
                r
            }
        )*
    };
}

interpretadas_shell! {
    GsGetTimInfo = 0x8007_67E0;
    DecDCTvlcSize = 0x8007_8378;
}

/// InitGeom sin `_patch_gte` (que parchea el núcleo con llamadas a la BIOS) ni el bit CU2 de cop0: desde la
/// instrucción que sigue, carga los registros de control del GTE como el original.
#[unsafe(no_mangle)]
pub extern "C" fn InitGeom() -> u32 {
    mips::llamar(0x8001_BABC, &[])
}

/// ¿Se interpreta la función de esta dirección? (Entonces el intérprete entra en ella en vez de llamar a la nativa.)
pub fn se_interpreta(dir: u32) -> bool {
    dir == 0x8001_BAA0
        || INTERPRETADAS.iter().any(|(d, _)| *d == dir)
        || (crate::PROGRAMA == crate::Programa::Shell
            && INTERPRETADAS_SHELL.iter().any(|(d, _)| *d == dir))
}

/// Semilla de `rand` de PSY-Q (la palabra del .bss del SLUS que leen `rand` y `srand`, 0x800CA2A4).
#[unsafe(no_mangle)]
pub extern "C" fn nat_semilla_rand() -> u32 {
    crate::mem::r32(0x800C_A2A4)
}

/// `printf` de PSY-Q: el texto lo da su `sprintf` (interpretado) y va al registro. La consola lo manda a la TTY.
#[unsafe(no_mangle)]
pub extern "C" fn psx_printf(
    fmt: u32,
    a1: u32,
    a2: u32,
    a3: u32,
    a4: u32,
    a5: u32,
    a6: u32,
    a7: u32,
) -> u32 {
    let mut buf = vec![0u8; 4096];
    let p = buf.as_mut_ptr() as u32;
    let n = mips::llamar(0x8001_BE18, &[p, fmt, a1, a2, a3, a4, a5, a6, a7]);
    let n = (n as usize).min(4095);
    crate::registro::apunta(&format!("printf: {}", String::from_utf8_lossy(&buf[..n])));
    n as u32
}

/// `break` de MIPS en el C del juego (ASSERT_FAIL, FATAL_STOP): en la consola para el programa.
#[unsafe(no_mangle)]
pub extern "C" fn nat_break(code: u32) {
    crate::registro::apunta(&format!("break {code}: el juego se detiene"));
    crate::sistema::terminar(&format!("break {code}"), 3);
}

/// `--sdk-prueba N:archivo`: N entradas al azar (xorshift desde `semilla`) de las funciones de libgte que tienen
/// equivalente en el port (desde T1, también las de [`matrices`]), corridas tal cual están en el SLUS del disco. Una línea por llamada: nombre, entradas y
/// salidas en decimal. La lee `tests/gte_cruzado.rs`, que las compara con `crates/libgte` y `crates/sim/src/gte.rs`.
pub fn prueba(archivo: &std::path::Path, n: u32, semilla: u32) {
    use std::fmt::Write as _;
    let mut x = semilla as u64 ^ 0x9E37_79B9_7F4A_7C15;
    let mut azar = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x as u32
    };
    // Entradas: mitad en un rango pequeño (lo normal en el juego) y mitad en todo el rango.
    let mut s = String::new();
    for i in 0..n {
        let grande = i % 2 == 1;
        let a = azar();
        let ang = if grande { a } else { a & 0x3FFF };
        let _ = writeln!(
            s,
            "rsin {} {}",
            ang as i32,
            rsin(ang, 0, 0, 0, 0, 0, 0, 0) as i32
        );
        let _ = writeln!(
            s,
            "rcos {} {}",
            ang as i32,
            rcos(ang, 0, 0, 0, 0, 0, 0, 0) as i32
        );
        let (y, xx) = if grande {
            (azar(), azar())
        } else {
            ((azar() as i32 >> 16) as u32, (azar() as i32 >> 16) as u32)
        };
        let _ = writeln!(
            s,
            "ratan2 {} {} {}",
            y as i32,
            xx as i32,
            ratan2(y, xx, 0, 0, 0, 0, 0, 0) as i32
        );
        let r = if grande { azar() } else { azar() & 0xF_FFFF };
        let _ = writeln!(
            s,
            "SquareRoot0 {} {}",
            r as i32,
            SquareRoot0(r, 0, 0, 0, 0, 0, 0, 0) as i32
        );
        let _ = writeln!(
            s,
            "SquareRoot12 {} {}",
            r as i32,
            SquareRoot12(r, 0, 0, 0, 0, 0, 0, 0) as i32
        );
        // RotMatrix y RotMatrixYXZ: SVECTOR de ángulos y MATRIX (3×3 s16, relleno, 3 s32).
        let v: [i16; 4] = [azar() as i16, azar() as i16, azar() as i16, 0];
        let v = if grande { v } else { v.map(|c| c & 0xFFF) };
        for (nombre, f) in [
            ("RotMatrix", RotMatrix as Interpretada),
            ("RotMatrixYXZ", RotMatrixYXZ),
        ] {
            let mut m = [0u32; 8];
            f(v.as_ptr() as u32, m.as_mut_ptr() as u32, 0, 0, 0, 0, 0, 0);
            let e = |k: usize| (m[k / 2] >> (16 * (k % 2))) as u16 as i16;
            let _ = write!(s, "{nombre} {} {} {}", v[0], v[1], v[2]);
            for k in 0..9 {
                let _ = write!(s, " {}", e(k));
            }
            s.push('\n');
        }
        matrices(&mut s, &mut azar, grande);
    }
    std::fs::write(archivo, s).unwrap_or_else(|e| panic!("{}: {e}", archivo.display()));
}

/// `--angulos-prueba N:archivo`: N llamadas al `Vec_AnglesTo` del C (projectile.c:792-815, compilado en el nativo,
/// con su `ratan2` y `SquareRoot0` del SLUS) con entradas al azar (xorshift desde `semilla`). Una de cada dos lleva
/// puntos en 16.16 con dx y dz del rango del juego (|d| < 0x1000 unidades); las otras, puntos enteros
/// (`SVECTOR << 16`, como `Projectile_AimAngles` y `V2_StartDive`) en todo el rango de 16 bits, así que la
/// diferencia da la vuelta. `height` es 0, como en todas las llamadas del juego. Una línea por llamada:
/// `Vec_AnglesTo`, from (3), to (3), height, `out.x` y `out.y`, en decimal. La lee `tools/oraculo/tests/t2_m02.rs`
/// (`vec_angles_to_al_azar`).
pub fn angulos_prueba(archivo: &std::path::Path, n: u32, semilla: u32) {
    type F = unsafe extern "C" fn(u32, u32, u32, i32);
    let f = crate::tablas::cat()
        .funciones
        .iter()
        .find(|f| f.nombre == "Vec_AnglesTo")
        .unwrap_or_else(|| panic!("el nativo no tiene Vec_AnglesTo"));
    let f: F = unsafe { std::mem::transmute(f.dir as usize) };
    let mut x = semilla as u64 ^ 0x9E37_79B9_7F4A_7C15;
    let mut azar = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x as u32
    };
    let mut s = String::new();
    for i in 0..n {
        let (from, to) = if i % 2 == 0 {
            let mut d = || ((azar() % 0x2000) as i32 - 0x1000) << 16 | (azar() & 0xFFFF) as i32;
            let from: [i32; 4] = [d(), d() >> 2, d(), 0];
            let mut to = [0i32; 4];
            for k in 0..3 {
                to[k] = from[k].wrapping_add(d() >> if k == 1 { 2 } else { 0 });
            }
            (from, to)
        } else {
            let mut d = || i32::from(azar() as i16) << 16;
            ([d(), d(), d(), 0], [d(), d(), d(), 0])
        };
        // El juego solo la llama con `height` 0.
        let h = 0;
        let mut out = [0i32; 3];
        unsafe {
            f(
                from.as_ptr() as u32,
                to.as_ptr() as u32,
                out.as_mut_ptr() as u32,
                h,
            )
        };
        escribe(&mut s, "Vec_AnglesTo", &[&from[..3], &to[..3], &[h], &out[..2]]);
    }
    std::fs::write(archivo, s).unwrap_or_else(|e| panic!("{}: {e}", archivo.display()));
}

unsafe extern "C" {
    /// `VectorNormal` y `VectorNormalSS` del SLUS transliteradas (`game_800169FC.c` con `parches/slus_dibujo.txt`):
    /// las que corre el juego en el nativo. Su `VectorNormal_Core` recibe los datos en `$t0`-`$t2`, así que el
    /// intérprete no puede entrar en ellas desde aquí.
    fn VectorNormal(a0: u32, a1: u32, a2: u32, a3: u32) -> u32;
    fn VectorNormalSS(a0: u32, a1: u32, a2: u32, a3: u32) -> u32;
}

/// Una MATRIX de libgte (3×3 `s16`, relleno y `t[3]` en `s32`) como 8 palabras.
fn matriz(m: &[i16; 9]) -> [u32; 8] {
    let mut w = [0u32; 8];
    for (k, &e) in m.iter().enumerate() {
        w[k / 2] |= u32::from(e as u16) << (16 * (k % 2));
    }
    w
}

/// Los 9 elementos de una MATRIX en 8 palabras, como `i32`.
fn de_matriz(w: &[u32; 8]) -> Vec<i32> {
    (0..9)
        .map(|k| i32::from((w[k / 2] >> (16 * (k % 2))) as u16 as i16))
        .collect()
}

/// Una línea de la prueba: el nombre y los números de cada parte.
fn escribe(s: &mut String, nombre: &str, partes: &[&[i32]]) {
    use std::fmt::Write as _;
    let _ = write!(s, "{nombre}");
    for p in partes {
        for x in *p {
            let _ = write!(s, " {x}");
        }
    }
    s.push('\n');
}

/// Fase T1: las funciones de matrices y vectores de libgte que el port tiene en entero (`crates/sim/src/gte.rs` y
/// `crates/libgte`). `ApplyRotMatrix` (con la matriz de giro puesta por el `SetRotMatrix` del SLUS),
/// `ApplyMatrixLV`, `MulMatrix2`, `TransposeMatrix` y `RotMatrixX` se interpretan del SLUS; `VectorNormal` y
/// `VectorNormalSS` son las del nativo. Una línea por llamada: nombre, entradas y salidas.
fn matrices(s: &mut String, azar: &mut impl FnMut() -> u32, grande: bool) {
    let mut ent = || -> i16 {
        let x = azar() as i16;
        if grande { x } else { x >> 3 }
    };
    let m: [i16; 9] = std::array::from_fn(|_| ent());
    let m2: [i16; 9] = std::array::from_fn(|_| ent());
    let v: [i16; 4] = [ent(), ent(), ent(), 0];
    let ms: Vec<i32> = m.iter().map(|&x| i32::from(x)).collect();
    let m2s: Vec<i32> = m2.iter().map(|&x| i32::from(x)).collect();
    let vs: Vec<i32> = v[..3].iter().map(|&x| i32::from(x)).collect();
    let mw = matriz(&m);
    // ApplyRotMatrix(SVECTOR *v0, VECTOR *v1), con la matriz de giro del GTE.
    let mut out = [0i32; 4];
    mips::llamar(0x8001_E5EC, &[mw.as_ptr() as u32]);
    mips::llamar(0x8001_556C, &[v.as_ptr() as u32, out.as_mut_ptr() as u32]);
    escribe(s, "ApplyRotMatrix", &[&ms, &vs, &out[..3]]);
    // ApplyMatrixLV(MATRIX *m, VECTOR *v0, VECTOR *v1): el vector en 32 bits.
    let vl: [i32; 4] = if grande {
        [azar() as i32, azar() as i32, azar() as i32, 0]
    } else {
        [(azar() as i32) >> 12, (azar() as i32) >> 12, (azar() as i32) >> 12, 0]
    };
    let mut out = [0i32; 4];
    mips::llamar(
        0x8001_63E8,
        &[mw.as_ptr() as u32, vl.as_ptr() as u32, out.as_mut_ptr() as u32],
    );
    escribe(s, "ApplyMatrixLV", &[&ms, &vl[..3], &out[..3]]);
    // MulMatrix2(MATRIX *m0, MATRIX *m1): m1 = m0 · m1.
    let mut b = matriz(&m2);
    mips::llamar(0x8001_BD08, &[mw.as_ptr() as u32, b.as_mut_ptr() as u32]);
    escribe(s, "MulMatrix2", &[&ms, &m2s, &de_matriz(&b)]);
    // TransposeMatrix(MATRIX *m0, MATRIX *m1).
    let mut b = [0u32; 8];
    mips::llamar(0x8001_BC28, &[mw.as_ptr() as u32, b.as_mut_ptr() as u32]);
    escribe(s, "TransposeMatrix", &[&ms, &de_matriz(&b)]);
    // RotMatrixX(long r, MATRIX *m): m = Rx · m.
    let a = if grande { azar() as i32 } else { (azar() as i32) >> 19 };
    let mut b = matriz(&m2);
    mips::llamar(0x8001_5FC8, &[a as u32, b.as_mut_ptr() as u32]);
    escribe(s, "RotMatrixX", &[&[a], &m2s, &de_matriz(&b)]);
    // La salida de una granada (`Grenade_Create`, projectile.c:1201): `RotMatrixX` del cabeceo sobre la identidad y
    // (0, 0, rapidez) girado (aquí con `ApplyMatrixLV`, que con estos valores da los MAC de `rtv0`).
    let a = (azar() as i32) >> 20;
    let rapidez = (azar() % 0x400) as i32;
    let mut b = matriz(&[0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000]);
    mips::llamar(0x8001_5FC8, &[a as u32, b.as_mut_ptr() as u32]);
    let v = [0, 0, rapidez, 0];
    let mut out = [0i32; 4];
    mips::llamar(
        0x8001_63E8,
        &[b.as_ptr() as u32, v.as_ptr() as u32, out.as_mut_ptr() as u32],
    );
    escribe(s, "Granada", &[&[a, rapidez], &out[1..3]]);
    // VectorNormal(VECTOR *v0, VECTOR *v1) y VectorNormalSS(SVECTOR *v0, SVECTOR *v1). La suma de los cuadrados va
    // con `add`, que en la consola salta si se desborda: las entradas no pasan de 26 000 (3 · 26 000² < 2³¹).
    let k = if grande { 26_000u32 } else { 4_096 };
    let mut c = || (azar() % (2 * k + 1)) as i32 - k as i32;
    let vl: [i32; 4] = [c(), c(), c(), 0];
    let mut out = [0i32; 4];
    let r = unsafe { VectorNormal(vl.as_ptr() as u32, out.as_mut_ptr() as u32, 0, 0) } as i32;
    escribe(s, "VectorNormal", &[&vl[..3], &out[..3], &[r]]);
    let vs: [i16; 4] = [c() as i16, c() as i16, c() as i16, 0];
    let mut out = [0i16; 4];
    unsafe { VectorNormalSS(vs.as_ptr() as u32, out.as_mut_ptr() as u32, 0, 0) };
    let a: Vec<i32> = vs[..3].iter().map(|&x| i32::from(x)).collect();
    let b: Vec<i32> = out[..3].iter().map(|&x| i32::from(x)).collect();
    escribe(s, "VectorNormalSS", &[&a, &b]);
}

type Interpretada = extern "C" fn(u32, u32, u32, u32, u32, u32, u32, u32) -> u32;

/// `--retardo-carga`: comprueba en el código del SLUS que corre el intérprete (las funciones interpretadas y todo lo
/// que alcanzan por `jal`, sin las que tienen versión nativa) que ninguna instrucción en el hueco de una carga lee el
/// registro cargado. En el R3000 esa instrucción vería el valor de antes (retardo de carga) y el intérprete, que no lo
/// modela, el de después: si no hay ningún caso, el resultado no depende de él. Cuenta también `mfc2`/`cfc2`, que
/// tienen el mismo retardo. Devuelve el informe.
pub fn retardo_carga() -> String {
    use std::collections::{BTreeSet, HashSet};
    use std::fmt::Write as _;
    let nativa = |d: u32| !se_interpreta(d) && crate::tabla::nativa(d).is_some();
    let leer = |d: u32| crate::mem::r32(d);
    // Registros que lee una instrucción.
    let lee = |i: u32| -> Vec<u32> {
        let (op, rs, rt) = (i >> 26, (i >> 21) & 31, (i >> 16) & 31);
        match op {
            0 => match i & 63 {
                0 | 2 | 3 => vec![rt],
                8 | 9 | 17 | 19 => vec![rs],
                16 | 18 | 12 | 13 => vec![],
                _ => vec![rs, rt],
            },
            1 | 6 | 7 | 8..=14 => vec![rs],
            2 | 3 | 15 => vec![],
            4 | 5 => vec![rs, rt],
            16 | 18 => match rs {
                4 | 6 => vec![rt],
                _ => vec![],
            },
            34 | 38 => vec![rs, rt],
            32..=37 | 50 => vec![rs],
            40..=46 | 58 => vec![rs, rt],
            _ => vec![],
        }
    };
    // Registro que carga con retardo (0 si no es una carga).
    let carga = |i: u32| -> u32 {
        let (op, rs, rt) = (i >> 26, (i >> 21) & 31, (i >> 16) & 31);
        match op {
            32..=38 => rt,
            16 | 18 if rs == 0 || rs == 2 => rt,
            _ => 0,
        }
    };
    let mut funciones: BTreeSet<u32> = INTERPRETADAS.iter().map(|x| x.0).collect();
    funciones.insert(0x8001_BABC);
    let mut hechas: HashSet<u32> = HashSet::new();
    let mut vistas: HashSet<u32> = HashSet::new();
    let mut casos = Vec::new();
    let mut instrucciones = 0;
    let mut tablas = 0;
    while let Some(&f) = funciones.iter().find(|f| !hechas.contains(f)) {
        hechas.insert(f);
        let mut pila = vec![f];
        while let Some(pc) = pila.pop() {
            if !vistas.insert(pc) || nativa(pc) {
                continue;
            }
            instrucciones += 1;
            let i = leer(pc);
            let (op, rs, funct) = (i >> 26, (i >> 21) & 31, i & 63);
            let simm = (i & 0xFFFF) as u16 as i16 as i32;
            let rel = pc.wrapping_add(4).wrapping_add((simm << 2) as u32);
            // Sucesores (el hueco de retardo va en `pc + 4` y se recorre con el salto).
            let mut sig: Vec<u32> = Vec::new();
            let salto = match op {
                0 if funct == 8 => {
                    if rs != 31 {
                        // Tabla de saltos de un switch: `sltiu $t, $x, N` ... `lui $at, hi` / `addu $at, $at, $x`
                        // / `lw $rs, lo($at)` / `nop` / `jr $rs`. Se siguen sus N entradas.
                        let lw = leer(pc - 8);
                        let lui = (2..12)
                            .map(|k| leer(pc - 4 * k))
                            .find(|&x| x >> 26 == 15 && (x >> 16) & 31 == 1);
                        let n = (2..16)
                            .map(|k| leer(pc - 4 * k))
                            .find(|&x| x >> 26 == 11)
                            .map(|x| x & 0xFFFF);
                        match (lw >> 26 == 35 && (lw >> 16) & 31 == rs, lui, n) {
                            (true, Some(lui), Some(n)) => {
                                let tabla = (lui << 16)
                                    .wrapping_add((lw & 0xFFFF) as u16 as i16 as i32 as u32);
                                tablas += 1;
                                for k in 0..n {
                                    sig.push(leer(tabla + 4 * k));
                                }
                            }
                            _ => {
                                let donde = crate::tablas::cat().simbolo(pc).unwrap_or_default();
                                casos.push(format!("0x{pc:08X} ({donde}): jr ${rs} (salto indirecto que no se sigue)"));
                            }
                        }
                    }
                    true
                }
                0 if funct == 9 => {
                    sig.push(pc + 8);
                    true
                }
                2 => {
                    sig.push((pc & 0xF000_0000) | ((i & 0x03FF_FFFF) << 2));
                    true
                }
                3 => {
                    funciones.insert((pc & 0xF000_0000) | ((i & 0x03FF_FFFF) << 2));
                    sig.push(pc + 8);
                    true
                }
                1 | 4..=7 => {
                    sig.push(rel);
                    sig.push(pc + 8);
                    true
                }
                _ => false,
            };
            if salto {
                vistas.insert(pc + 4);
                instrucciones += 1;
                let hueco = leer(pc + 4);
                let r = carga(hueco);
                if r != 0 {
                    for &s in &sig {
                        if lee(leer(s)).contains(&r) {
                            casos.push(format!(
                                "0x{:08X}: carga de ${r} en un hueco y 0x{s:08X} la lee",
                                pc + 4
                            ));
                        }
                    }
                }
                pila.extend(sig);
            } else {
                let r = carga(i);
                let siguiente = leer(pc + 4);
                // lwl/lwr seguidas sobre el mismo registro están hechas para eso.
                let par = matches!(op, 34 | 38) && matches!(siguiente >> 26, 34 | 38);
                if r != 0 && !par && lee(siguiente).contains(&r) {
                    casos.push(format!(
                        "0x{pc:08X}: carga de ${r} y 0x{:08X} la lee en el hueco",
                        pc + 4
                    ));
                }
                pila.push(pc + 4);
            }
        }
    }
    let mut s = String::new();
    let _ = writeln!(
        s,
        "retardo de carga: {} funciones del SLUS alcanzables desde las interpretadas, {instrucciones} instrucciones, {tablas} tablas de saltos seguidas, {} casos",
        hechas.len(),
        casos.len()
    );
    for c in casos {
        let _ = writeln!(s, "  {c}");
    }
    s
}
