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
            n += 1;
        }
    }
    eprintln!("inl_Rand: {n} llamadas iguales");
}

/// La matriz de un objeto (`Obj_UpdateMatrix`: `RotMatrixYXZ` de `rot >> 16`, `TransMatrix` y `ScaleMatrix`):
/// el giro es `rot_yxz` del port. Se comparan las llamadas con escala 1 (`ScaleMatrix` por 4096 no cambia nada).
#[test]
fn obj_update_matrix() {
    let mut n = 0;
    for (corrida, v) in vectores("Obj_UpdateMatrix") {
        for l in &v.llamadas {
            let antes = l.campos_antes("obj");
            let despues = l.campos_despues("obj");
            let esc = ["scale.x", "scale.y", "scale.z"].map(|c| antes.get(c).unwrap_or(0));
            if esc != [0x1_0000; 3] {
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
    eprintln!("Obj_UpdateMatrix: {n} llamadas con escala 1 iguales");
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
