//! Tanda T10 (M10, M11 y M12): las funciones puras de la shell (`src/shell`) del port frente al nativo del decomp
//! (`tools/nativo`, `nativo_shell`), llamada a llamada.
//!
//! Los datos del nativo no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t10`, una
//! subcarpeta por corrida de la shell con su `entrada.txt`, su `vuelta.txt` si arranca como al volver de un nivel y los
//! `vectores/<función>.txt`; su `LEEME.md` dice cómo se hacen). Sin la variable o sin el disco
//! (`OPENPATTERSON_DISC`), las pruebas se saltan con un aviso.
//!
//! El resto de la shell (las pantallas, el progreso y las opciones) se compara fotograma a fotograma con las corridas
//! de `grabaciones/oraculo/shell_*` (`replay oraculo`, `oraculo::shell`).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use oraculo::vectores::{Llamada, Valor, Vectores};

// ---------------------------------------------------------------------------------------------------------
// Datos del nativo.

fn raiz() -> Option<PathBuf> {
    std::env::var_os("ORACULO_VECTORES").map(PathBuf::from)
}

/// Las corridas de `ORACULO_VECTORES` (sus subcarpetas), en orden.
fn corridas() -> Vec<String> {
    let Some(r) = raiz() else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    let mut v: Vec<String> = std::fs::read_dir(r)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Si `ORACULO_VECTORES` es la carpeta de los datos de T10 (con su `t10.txt`) y está el disco: solo entonces se exige
/// un mínimo de comparaciones (con la carpeta de otra tanda las pruebas no encuentran nada y no fallan).
fn con_datos() -> bool {
    std::env::var_os("OPENPATTERSON_DISC").is_some()
        && raiz().is_some_and(|r| r.join("t10.txt").exists())
}

/// Las llamadas de una función en todas las corridas.
fn llamadas(funcion: &str) -> Vec<Llamada> {
    let mut v = Vec::new();
    for c in corridas() {
        let d = raiz().unwrap().join(&c).join("vectores");
        if d.join(format!("{funcion}.txt")).exists() {
            v.extend(Vectores::de_carpeta(&d, funcion).unwrap().llamadas);
        }
    }
    v
}

/// Exige, con los datos de T10, haber comparado al menos `minimo` llamadas.
fn exigir(nombre: &str, n: usize, minimo: usize) {
    eprintln!("{nombre}: {n} llamadas comparadas");
    if con_datos() {
        assert!(
            n >= minimo,
            "{nombre}: solo {n} llamadas comparadas (mínimo {minimo})"
        );
    }
}

fn disco() -> Option<disc::Disc<std::io::BufReader<std::fs::File>>> {
    let ruta = std::env::var_os("OPENPATTERSON_DISC")?;
    disc::open_path(Path::new(&ruta)).ok()
}

/// La cadena C de los bytes de `arg` antes de la llamada: hasta el primer cero; `None` si en los 32 bytes que
/// trae el vector no acaba.
fn cadena(l: &Llamada, arg: &str) -> Option<String> {
    let b = l.bytes.get(arg)?;
    let fin = b.iter().position(|&c| c == 0)?;
    Some(b[..fin].iter().map(|&c| c as char).collect())
}

/// Una cadena de un campo `char[]` de una estructura (`m.name[0]`, `m.name[1]`…), hasta el primer cero.
fn campo_cadena(l: &Llamada, prefijo: &str) -> String {
    let mut s = String::new();
    for i in 0.. {
        let Some(c) = l
            .antes
            .get(&format!("{prefijo}[{i}]"))
            .and_then(Valor::numero)
        else {
            break;
        };
        if c == 0 {
            break;
        }
        s.push(c as u8 as char);
    }
    s
}

fn num(l: &Llamada, arg: &str) -> i64 {
    l.arg(arg)
        .and_then(|a| a.valor.numero())
        .unwrap_or_else(|| panic!("llamada {}: sin {arg}", l.n))
}

fn vuelve(l: &Llamada) -> i64 {
    l.vuelve
        .as_ref()
        .and_then(Valor::numero)
        .unwrap_or_else(|| panic!("llamada {}: sin vuelta", l.n))
}

/// Las pantallas del port (`game::shell::cargar`, con el título 1).
fn menus() -> &'static game::shell::Menus {
    static M: OnceLock<game::shell::Menus> = OnceLock::new();
    M.get_or_init(|| game::shell::cargar(&mut disco().unwrap(), 1).unwrap())
}

// ---------------------------------------------------------------------------------------------------------
// Pruebas.

/// `StrCmpNoCase` (inlines.h:64): iguales sin distinguir mayúsculas. El port compara así en `Rsc::find` y con `==`
/// los nombres de pantallas y elementos (`Menus::buscar`, `Menus::enlazar`, `Pantalla::elemento`): con los nombres del
/// disco, las dos maneras deciden lo mismo en cada llamada del nativo.
#[test]
fn str_cmp_no_case() {
    let (mut n, mut cortas) = (0, 0);
    for l in llamadas("StrCmpNoCase") {
        let (Some(a), Some(b)) = (cadena(&l, "a"), cadena(&l, "b")) else {
            // Más de 32 bytes: el vector no trae la cadena entera.
            cortas += 1;
            continue;
        };
        let igual_c = vuelve(&l) == 0;
        assert_eq!(
            igual_c,
            a.eq_ignore_ascii_case(&b),
            "llamada {} ({a:?}, {b:?}): StrCmpNoCase dice {igual_c}",
            l.n
        );
        let port = match l.desde.as_deref() {
            Some("Rsc_Find") => a.eq_ignore_ascii_case(&b),
            _ => a == b,
        };
        assert_eq!(
            port, igual_c,
            "llamada {} desde {:?} ({a:?}, {b:?})",
            l.n, l.desde
        );
        n += 1;
    }
    eprintln!("str_cmp_no_case: {cortas} llamadas con cadenas de más de 32 bytes, sin comparar");
    exigir("str_cmp_no_case", n, 10_000);
}

/// `FindMenuByName` (menu.c): la primera pantalla con ese nombre; en el port, `Menus::buscar`. Las pantallas que el
/// port no monta (las que no tiene, `docs/divergencias.md`, «Pantallas de la shell que faltan», y las de desarrollo)
/// se cuentan aparte.
#[test]
fn find_menu_by_name() {
    if disco().is_none() {
        eprintln!("prueba saltada: falta el disco");
        return;
    }
    let m = menus();
    let (mut n, mut sin) = (0, std::collections::BTreeSet::new());
    for l in llamadas("FindMenuByName") {
        let Some(nombre) = cadena(&l, "name") else {
            continue;
        };
        let nativo = campo_cadena(&l, "vuelve.name");
        match m.buscar(&nombre) {
            Some(i) => {
                assert_eq!(m.pantallas[i].nombre, nativo, "llamada {}: {nombre}", l.n);
                n += 1;
            }
            None => {
                sin.insert(nombre);
            }
        }
    }
    eprintln!("find_menu_by_name: el port no monta {sin:?}");
    exigir("find_menu_by_name", n, 300);
}

/// `FindItemByName` (menu.c): el primer elemento de la pantalla con ese nombre; en el port, `Pantalla::elemento`.
#[test]
fn find_item_by_name() {
    if disco().is_none() {
        eprintln!("prueba saltada: falta el disco");
        return;
    }
    let m = menus();
    let mut n = 0;
    for l in llamadas("FindItemByName") {
        let Some(nombre) = cadena(&l, "name") else {
            continue;
        };
        let pantalla = campo_cadena(&l, "m.name");
        let Some(p) = m.buscar(&pantalla) else {
            continue;
        };
        let nativo = campo_cadena(&l, "vuelve.name");
        let port = m.pantallas[p].elemento(&nombre);
        assert_eq!(
            port.map(|i| m.pantallas[p].elementos[i].nombre.as_str()),
            (!nativo.is_empty()).then_some(nativo.as_str()),
            "llamada {}: {pantalla} {nombre}",
            l.n
        );
        n += 1;
    }
    exigir("find_item_by_name", n, 300);
}

/// `Eval_FormatNumber` y `PmEval_FormatNumber` (eval_menu.c, pm_eval_menu.c): el número en decimal, hasta 999 999;
/// en el port, `cifras`.
#[test]
fn format_number() {
    let mut n = 0;
    for f in ["Eval_FormatNumber", "PmEval_FormatNumber"] {
        for l in llamadas(f) {
            let v = num(&l, "val");
            let b = &l.bytes_despues["out"];
            let fin = b.iter().position(|&c| c == 0).unwrap();
            let nativo: String = b[..fin].iter().map(|&c| c as char).collect();
            assert_eq!(
                game::shell::flujo::cifras(v),
                nativo,
                "{f} llamada {}: {v}",
                l.n
            );
            n += 1;
        }
    }
    exigir("format_number", n, 100);
}

/// `Vab_TonePitch` (sound.c:282): el tono de cada onda de `Shell.VAB` por la nota central de su primer tono; en el
/// port, `Vab::tone_pitch` con la tabla de LEVEL (`game::shell::efectos`).
#[test]
fn vab_tone_pitch() {
    let Some(mut d) = disco() else {
        eprintln!("prueba saltada: falta el disco");
        return;
    };
    let ef = game::shell::efectos(&mut d).unwrap();
    let mut n = 0;
    for l in llamadas("Vab_TonePitch") {
        let vag = num(&l, "vag") as usize;
        let port = ef.tonos.get(vag).copied().unwrap_or(0x800);
        assert_eq!(i64::from(port), vuelve(&l), "llamada {}: onda {vag}", l.n);
        n += 1;
    }
    exigir("vab_tone_pitch", n, 1000);
}

/// `ColorPulse_Step` y su `ColorPulse_Setup` (menu_draw.c:418, 451): un paso del vaivén de color desde el estado del
/// nativo; en el port, `Pulso::paso` desde `Pulso::con_estado`. Se compara el color, el valor y el paso de cada
/// componente, el paso del tramo y el sentido.
#[test]
fn color_pulse_step() {
    use game::shell::dibujo::Pulso;
    let mut n = 0;
    for l in llamadas("ColorPulse_Step") {
        let antes = l.campos_antes("pulse");
        let despues = l.campos_despues("pulse");
        let g = |c: &oraculo::vectores::Campos, k: &str| c.get(k).unwrap();
        let rgb = |c: &oraculo::vectores::Campos, k: &str| {
            [
                g(c, &format!("{k}.r")) as u8,
                g(c, &format!("{k}.g")) as u8,
                g(c, &format!("{k}.b")) as u8,
            ]
        };
        let tres = |c: &oraculo::vectores::Campos, k: &str| {
            [0, 1, 2].map(|i| g(c, &format!("{k}[{i}]")) as i32)
        };
        let mut p = Pulso::con_estado(
            rgb(&antes, "cur"),
            tres(&antes, "val"),
            tres(&antes, "step"),
            g(&antes, "pos") as i32,
            g(&antes, "flip") != 0,
        );
        let color = p.paso(
            rgb(&antes, "from"),
            rgb(&antes, "to"),
            g(&antes, "period") as i32,
        );
        assert_eq!(color, rgb(&despues, "cur"), "llamada {}: color", l.n);
        if g(&antes, "period") > 0 {
            let (valor, paso, pos, vuelta) = p.estado();
            assert_eq!(
                (valor, paso, pos, vuelta),
                (
                    tres(&despues, "val"),
                    tres(&despues, "step"),
                    g(&despues, "pos") as i32,
                    g(&despues, "flip") != 0
                ),
                "llamada {}: estado",
                l.n
            );
        }
        n += 1;
    }
    exigir("color_pulse_step", n, 500);
}

/// `File_MakePath` (file.c:151): la ruta del disco (`\DATA\...;1`, en mayúsculas) del nombre de un recurso; en el
/// port, `Disc::find` busca el nombre sin distinguir mayúsculas. Cada nombre lleva al mismo archivo que la ruta del
/// nativo.
#[test]
fn file_make_path() {
    let Some(d) = disco() else {
        eprintln!("prueba saltada: falta el disco");
        return;
    };
    let mut n = 0;
    for l in llamadas("File_MakePath") {
        let Some(nombre) = cadena(&l, "nameAddr") else {
            continue;
        };
        let b = &l.bytes_despues["dst"];
        let fin = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        let ruta: String = b[..fin].iter().map(|&c| c as char).collect();
        let nativo = d
            .find(ruta.trim_start_matches('\\'))
            .unwrap_or_else(|| panic!("llamada {}: {ruta} no está en el disco", l.n));
        let port = d
            .find(&nombre)
            .unwrap_or_else(|| panic!("llamada {}: el port no encuentra {nombre}", l.n));
        assert_eq!(port.lba, nativo.lba, "llamada {}: {nombre} → {ruta}", l.n);
        n += 1;
    }
    exigir("file_make_path", n, 50);
}
