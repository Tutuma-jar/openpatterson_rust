//! Tanda T1 (M13): las funciones de punto fijo y de libgte del port frente a los vectores del nativo del
//! decomp (`tools/nativo --vectores`), una prueba por función.
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t1`, con una
//! subcarpeta por corrida, y en cada una los `<función>.txt` directamente o en `vectores/`; su `LEEME.md` dice de
//! dónde salen y por qué no valen los de N2 para las `static inline`). Sin la variable, o
//! sin la función en ninguna corrida, la prueba se salta con un aviso. Las de libgte que usan la tabla de
//! `ratan2` del SLUS necesitan además `OPENPATTERSON_DISC`.

use std::path::PathBuf;

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::rand::Rand;

/// Las corridas con vectores de `nombre` (el archivo `nombre.txt`).
fn vectores(nombre: &str) -> Vec<(String, Vectores)> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&raiz)
        .map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    dirs.sort();
    for d in dirs {
        for sub in [d.join("vectores"), d.clone()] {
            if sub.join(format!("{nombre}.txt")).is_file() {
                let v = Vectores::de_carpeta(&sub, nombre).unwrap();
                out.push((d.file_name().unwrap().to_string_lossy().into_owned(), v));
                break;
            }
        }
    }
    if out.is_empty() {
        eprintln!("prueba saltada: no hay vectores de {nombre}");
    }
    out
}

/// Instala la tabla de `ratan2` del SLUS (como al cargar un nivel). `false` sin disco.
fn con_disco() -> bool {
    let Some(p) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return false;
    };
    let mut disc = disc::open_path(std::path::Path::new(&p)).expect("abrir la imagen");
    game::nivel::instalar_libgte(&mut disc).expect("tabla de ratan2");
    true
}

/// El argumento `a0`…`a3` (o con nombre) como entero de 32 bits.
fn arg(l: &Llamada, nombre: &str) -> i32 {
    l.arg(nombre)
        .and_then(|a| a.valor.numero())
        .unwrap_or_else(|| panic!("llamada {}: sin el argumento {nombre}", l.n)) as i32
}

/// La vuelta como entero de 32 bits.
fn vuelve(l: &Llamada) -> i32 {
    l.vuelve
        .as_ref()
        .and_then(Valor::numero)
        .unwrap_or_else(|| panic!("llamada {}: sin vuelta", l.n)) as i32
}

/// La semilla de `rand` antes y después (la libc la guarda en 0x800CA2A4), si la llamada la cambió.
fn semilla(l: &Llamada) -> Option<(u32, u32)> {
    let m = l.mem.iter().find(|m| m.nombre.contains("ram:800CA2A4"))?;
    Some((m.antes.numero()? as u32, m.despues.numero()? as u32))
}

/// Compara una función del SDK de un argumento y una vuelta con la del port.
fn sdk_1(nombre: &str, port: impl Fn(i32) -> i32) {
    let mut n = 0;
    for (corrida, v) in vectores(nombre) {
        for l in &v.llamadas {
            let a = arg(l, "a0");
            assert_eq!(
                port(a),
                vuelve(l),
                "{corrida} {nombre}({a}) llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("{nombre}: {n} llamadas iguales");
}

#[test]
fn rsin() {
    sdk_1("rsin", sim::trig::rsin);
}

#[test]
fn rcos() {
    sdk_1("rcos", sim::trig::rcos);
}

#[test]
fn square_root0() {
    sdk_1("SquareRoot0", sim::trig::raiz0);
}

#[test]
fn square_root12() {
    sdk_1("SquareRoot12", sim::trig::raiz12);
}

#[test]
fn ratan2() {
    if !con_disco() {
        return;
    }
    let mut n = 0;
    for (corrida, v) in vectores("ratan2") {
        for l in &v.llamadas {
            let (y, x) = (arg(l, "a0"), arg(l, "a1"));
            assert_eq!(
                sim::trig::ratan2(y, x),
                vuelve(l),
                "{corrida} ratan2({y}, {x}) llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("ratan2: {n} llamadas iguales");
}

/// `rand` de la libc (en el nativo, `psx_rand`): la vuelta y la semilla que deja.
#[test]
fn rand() {
    let mut n = 0;
    for (corrida, v) in vectores("rand") {
        for l in &v.llamadas {
            let Some((antes, despues)) = semilla(l) else {
                panic!("{corrida} rand llamada {}: no cambió la semilla", l.n)
            };
            let mut r = Rand::new(antes);
            assert_eq!(r.rand() as i32, vuelve(l), "{corrida} rand llamada {}", l.n);
            assert_eq!(r.estado(), despues, "{corrida} rand llamada {}", l.n);
            n += 1;
        }
    }
    eprintln!("rand: {n} llamadas iguales");
}

/// `inl_Rand(n)`: `rand() · n >> 15` con el producto en 32 bits.
#[test]
fn inl_rand() {
    let mut n = 0;
    let mut desbordes = 0;
    for (corrida, v) in vectores("inl_Rand") {
        for l in &v.llamadas {
            let r = arg(l, "n");
            let (antes, despues) = semilla(l).expect("la semilla");
            let mut g = Rand::new(antes);
            assert_eq!(
                g.hasta(r),
                vuelve(l),
                "{corrida} inl_Rand({r}) llamada {}",
                l.n
            );
            assert_eq!(g.estado(), despues);
            // `rand() · n` en 32 bits: si se desborda, con 64 bits saldría otra cosa (8_1: n = 262 144).
            let mut h = Rand::new(antes);
            let ancho = i64::from(h.rand() as i32) * i64::from(r);
            if i32::try_from(ancho).is_err() {
                assert_ne!((ancho >> 15) as i32, vuelve(l));
                desbordes += 1;
            }
            n += 1;
        }
    }
    assert!(
        n == 0 || desbordes > 0,
        "ninguna llamada de inl_Rand desborda los 32 bits (falta la corrida 8_1)"
    );
    eprintln!("inl_Rand: {n} llamadas iguales, {desbordes} con el producto desbordado");
}

/// La matriz de un objeto (`Obj_UpdateMatrix`: `RotMatrixYXZ` de `rot >> 16`, `TransMatrix` y `ScaleMatrix`):
/// el giro es `rot_yxz` del port y la traslación la posición. Solo se comparan las llamadas con escala 1
/// (`ScaleMatrix` por 4096 no cambia nada): el port no tiene escala de objetos (divergencia «Sin escala de
/// objetos»), y las demás se cuentan aparte.
#[test]
fn obj_update_matrix() {
    let (mut n, mut escaladas) = (0, 0);
    for (corrida, v) in vectores("Obj_UpdateMatrix") {
        for l in &v.llamadas {
            let antes = l.campos_antes("obj");
            let despues = l.campos_despues("obj");
            let esc = ["scale.x", "scale.y", "scale.z"].map(|c| antes.get(c).unwrap_or(0));
            if esc != [0x1_0000; 3] {
                escaladas += 1;
                continue;
            }
            let rot = ["rot.x", "rot.y", "rot.z"].map(|c| (antes.get(c).unwrap() as i32) >> 16);
            let m = sim::gte::rot_yxz(rot);
            for (i, fila) in m.iter().enumerate() {
                for (j, &x) in fila.iter().enumerate() {
                    let c = format!("m.m[{i}][{j}]");
                    assert_eq!(
                        i64::from(x as i16),
                        despues.get(&c).unwrap(),
                        "{corrida} Obj_UpdateMatrix llamada {} rot {rot:?} {c}",
                        l.n
                    );
                }
            }
            let pos = ["pos.x", "pos.y", "pos.z"].map(|c| antes.get(c).unwrap() >> 16);
            for (k, p) in pos.iter().enumerate() {
                assert_eq!(despues.get(&format!("m.t[{k}]")).unwrap(), *p);
            }
            n += 1;
        }
    }
    eprintln!(
        "Obj_UpdateMatrix: {n} llamadas con escala 1 iguales, {escaladas} con otra escala sin comparar"
    );
}

/// La matriz de solo giro de un objeto (`Obj_RotMatrix`: `RotMatrixYXZ` de `rot >> 16` y `TransMatrix` a
/// 0), con sus propios vectores: la matriz `m` que deja, frente a `rot_yxz` del port y traslación 0.
#[test]
fn obj_rot_matrix() {
    let mut n = 0;
    for (corrida, v) in vectores("Obj_RotMatrix") {
        for l in &v.llamadas {
            let obj = l.campos_antes("obj");
            let rot = ["rot.x", "rot.y", "rot.z"].map(|c| (obj.get(c).unwrap() as i32) >> 16);
            // Sin `despues`, la matriz no cambió (ya tenía el resultado).
            let m = l
                .bytes_despues
                .get("m")
                .map_or_else(|| bytes(l, "m", false), Vec::as_slice);
            let nativo: [[i16; 3]; 3] = std::array::from_fn(|r| sv(m, 6 * r));
            let t: [i32; 3] = std::array::from_fn(|k| {
                i32::from_le_bytes(m[20 + 4 * k..24 + 4 * k].try_into().unwrap())
            });
            let port = sim::gte::rot_yxz(rot).map(|f| f.map(|x| x as i16));
            assert_eq!(
                (port, [0; 3]),
                (nativo, t),
                "{corrida} Obj_RotMatrix rot {rot:?} llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("Obj_RotMatrix: {n} llamadas iguales");
}

/// Compara una función de `inlines.h` con argumentos enteros con nombre y una vuelta.
fn inline_n(nombre: &str, args: &[&str], port: impl Fn(&[i32]) -> i32) {
    let mut n = 0;
    for (corrida, v) in vectores(nombre) {
        for l in &v.llamadas {
            let a: Vec<i32> = args.iter().map(|x| arg(l, x)).collect();
            assert_eq!(
                port(&a),
                vuelve(l),
                "{corrida} {nombre}{a:?} llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("{nombre}: {n} llamadas iguales");
}

#[test]
fn inl_abs() {
    inline_n("inl_Abs", &["x"], |a| a[0].wrapping_abs());
}

#[test]
fn inl_min() {
    inline_n("inl_Min", &["a", "b"], |a| a[0].min(a[1]));
}

#[test]
fn inl_max() {
    inline_n("inl_Max", &["a", "b"], |a| a[0].max(a[1]));
}

#[test]
fn inl_min3() {
    inline_n("inl_Min3", &["a", "b", "c"], |a| a[0].min(a[1]).min(a[2]));
}

#[test]
fn inl_max3() {
    inline_n("inl_Max3", &["a", "b", "c"], |a| a[0].max(a[1]).max(a[2]));
}

#[test]
fn libc_abs() {
    sdk_1("libc_abs", i32::wrapping_abs);
}

#[test]
fn libc_labs() {
    sdk_1("libc_labs", i32::wrapping_abs);
}

/// `Vec_ApproxDistXZ` frente a `sim::partida::distancia_xz`, con los dos vectores de la llamada.
#[test]
fn vec_approx_dist_xz() {
    use sim::fijo::{Fx, Vec3Fx};
    let mut n = 0;
    for (corrida, v) in vectores("Vec_ApproxDistXZ") {
        for l in &v.llamadas {
            let a = l.campos_antes("vec");
            let b = l.campos_antes("vec2");
            let p = |c: &oraculo::vectores::Campos| {
                let g = |k: &str| Fx(c.get(k).unwrap() as i32);
                Vec3Fx::new(g("x"), g("y"), g("z"))
            };
            assert_eq!(
                sim::partida::distancia_xz(p(&a), p(&b)),
                vuelve(l),
                "{corrida} Vec_ApproxDistXZ llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("Vec_ApproxDistXZ: {n} llamadas iguales");
}

/// Un `SVECTOR` de los bytes de un puntero sin tipo (`*a[0..32]`), a partir del byte `o`.
fn sv(b: &[u8], o: usize) -> [i16; 3] {
    std::array::from_fn(|k| i16::from_le_bytes([b[o + 2 * k], b[o + 2 * k + 1]]))
}

fn bytes<'a>(l: &'a Llamada, arg: &str, despues: bool) -> &'a [u8] {
    let m = if despues { &l.bytes_despues } else { &l.bytes };
    m.get(arg)
        .unwrap_or_else(|| panic!("llamada {}: sin los bytes de {arg}", l.n))
}

/// `inl_DotSV` y `inl_DotRow` (fila 0 del GTE por un vector, MAC1 con `sf` 0) frente a `enemigo::punto_sv`,
/// `enemigo::punto` y `gte::punto`, con los dos vectores de la llamada.
#[test]
fn inl_dot_sv_y_row() {
    for (nombre, desp) in [("inl_DotSV", 12), ("inl_DotRow", 0)] {
        let mut n = 0;
        for (corrida, v) in vectores(nombre) {
            for l in &v.llamadas {
                let a = sv(bytes(l, "a", false), 0);
                let b = sv(bytes(l, "b", false), 0);
                let (a32, b32) = (a.map(i32::from), b.map(i32::from));
                let port = if desp == 12 {
                    sim::enemigo::punto_sv(a32, b32)
                } else {
                    sim::enemigo::punto(a32, b32)
                };
                assert_eq!(
                    port,
                    vuelve(l),
                    "{corrida} {nombre}({a:?}, {b:?}) llamada {}",
                    l.n
                );
                assert_eq!(sim::gte::punto(a32, b) >> desp, vuelve(l));
                n += 1;
            }
        }
        eprintln!("{nombre}: {n} llamadas iguales");
    }
}

/// `inl_Dist` frente a sus dos copias del port (`enemigo::aprox` y `objetos::distancia`).
#[test]
fn inl_dist() {
    let mut n = 0;
    for (corrida, v) in vectores("inl_Dist") {
        for l in &v.llamadas {
            let d = sv(bytes(l, "d", false), 0);
            assert_eq!(
                sim::enemigo::aprox(d.map(i32::from)),
                vuelve(l),
                "{corrida} inl_Dist({d:?}) llamada {}",
                l.n
            );
            assert_eq!(
                sim::objetos::distancia(d),
                vuelve(l),
                "{corrida} inl_Dist({d:?}) llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("inl_Dist: {n} llamadas iguales");
}

/// `inl_QuatToMatrix` frente a `assets::bsd::pose::quat_matrix`: la matriz que deja (`*m` después, 3×3 de 16 bits).
#[test]
fn inl_quat_to_matrix() {
    let mut n = 0;
    for (corrida, v) in vectores("inl_QuatToMatrix") {
        for l in &v.llamadas {
            let c = l.campos_antes("q");
            let g = |k: &str| c.get(k).unwrap() as i16;
            let q = assets::bsd::Quat {
                x: g("x"),
                y: g("y"),
                z: g("z"),
                w: g("w"),
            };
            // Sin `despues`, la matriz no cambió (ya tenía el resultado).
            let m = l
                .bytes_despues
                .get("m")
                .map_or_else(|| bytes(l, "m", false), Vec::as_slice);
            let nativo: [[i16; 3]; 3] = std::array::from_fn(|r| sv(m, 6 * r));
            let port = assets::bsd::pose::quat_matrix(q).map(|f| f.map(|x| x as i16));
            assert_eq!(
                port, nativo,
                "{corrida} inl_QuatToMatrix({q:?}) llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("inl_QuatToMatrix: {n} llamadas iguales");
}

/// `inl_Scale(t, d, out)` (`gpf12`) frente a `rayo::escala`.
#[test]
fn inl_scale() {
    let mut n = 0;
    for (corrida, v) in vectores("inl_Scale") {
        for l in &v.llamadas {
            let t = arg(l, "t");
            let d = sv(bytes(l, "d", false), 0);
            let out = sv(bytes(l, "out", true), 0);
            assert_eq!(
                sim::rayo::escala(t, d),
                out,
                "{corrida} inl_Scale({t}, {d:?}) llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("inl_Scale: {n} llamadas iguales");
}

/// `ObjDef_Find(id)`: el índice de la `ObjDef` en el nivel (o −1) frente a la posición de `Bsd::obj_def` en el
/// nivel que carga el port. Necesita el disco.
#[test]
fn obj_def_find() {
    let Some(p) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&p)).expect("abrir la imagen");
    let mut n = 0;
    for (corrida, v) in vectores("ObjDef_Find") {
        let nivel = game::nivel::cargar(&mut disc, &corrida).expect("cargar el nivel");
        for l in &v.llamadas {
            let id = arg(l, "id") as u32;
            let port = nivel.bsd.obj_def_find(id).map_or(-1, |i| i as i32);
            assert_eq!(
                port,
                vuelve(l),
                "{corrida} ObjDef_Find({id:#X}) llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("ObjDef_Find: {n} llamadas iguales");
}

/// La rama del id −1 de `ObjDef_Find` (`objects.c:322`: `if (id != -1)`, si no, −1 sin buscar).
/// Ninguna llamada de los vectores la toma, así que se compara por lectura: en los 24 niveles de la
/// campaña hay definiciones de relleno con id 0xFFFFFFFF, y el port no debe encontrarlas.
#[test]
fn obj_def_find_menos_uno() {
    let Some(p) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&p)).expect("abrir la imagen");
    let (mut niveles, mut con_relleno) = (0, 0);
    for corrida in (1..=10).flat_map(|m| (1..=4).map(move |n| format!("{m}_{n}"))) {
        let Ok(nivel) = game::nivel::cargar(&mut disc, &corrida) else {
            continue;
        };
        niveles += 1;
        if nivel.bsd.obj_defs.iter().any(|d| d.id == u32::MAX) {
            con_relleno += 1;
        }
        assert_eq!(
            nivel.bsd.obj_def_find(u32::MAX),
            None,
            "{corrida} ObjDef_Find(-1)"
        );
        assert!(
            nivel.bsd.obj_def(u32::MAX).is_none(),
            "{corrida} obj_def(-1)"
        );
    }
    assert!(
        niveles >= 20 && con_relleno > 0,
        "{niveles} niveles, {con_relleno} con relleno"
    );
    eprintln!(
        "ObjDef_Find(-1): «no está» en {niveles} niveles, {con_relleno} con relleno de id −1"
    );
}
