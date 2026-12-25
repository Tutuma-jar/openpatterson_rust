//! Presentación por paso (`--presentacion`, fase N3): lo que el juego manda a la GPU y a la SPU y los sonidos que
//! pide, para el comparador P de `tools/oraculo`. Formato en `FORMATO.md`, «Presentación».
//!
//! Se junta lo de cada fotograma y se escribe en el mismo punto que la traza (`nat_fin_fotograma`): un bloque
//! `@ paso` con las tablas de ordenación dibujadas (`ot`, y cada primitiva 2D), los encendidos de voces de la SPU
//! (`spu`) y las llamadas a `Sound_Play` (`sonido`, parche `parches/n3_sonido.txt`).

use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::Mutex;

use crate::mem;

struct Presentacion {
    archivo: std::io::BufWriter<std::fs::File>,
    lineas: String,
    ultimo: Option<i32>,
}

static P: Mutex<Option<Presentacion>> = Mutex::new(None);

/// Abre el archivo de la presentación.
pub fn abrir(ruta: &std::path::Path, cabecera: &str) {
    let f = std::fs::File::create(ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display()));
    let mut archivo = std::io::BufWriter::new(f);
    let _ = writeln!(archivo, "# presentación del nativo v1 {cabecera}");
    *P.lock().unwrap() = Some(Presentacion {
        archivo,
        lineas: String::new(),
        ultimo: None,
    });
}

fn con(f: impl FnOnce(&mut Presentacion)) {
    if let Some(p) = P.lock().unwrap().as_mut() {
        f(p);
    }
}

/// Activa: sin `--presentacion` no se junta nada.
pub fn activa() -> bool {
    P.lock().unwrap().is_some()
}

/// Nombre de una primitiva de la GPU por su código (el byte alto de la primera palabra tras la etiqueta).
fn clase(codigo: u8) -> &'static str {
    match codigo & 0xFC {
        0x20 => "F3",
        0x24 => "FT3",
        0x28 => "F4",
        0x2C => "FT4",
        0x30 => "G3",
        0x34 => "GT3",
        0x38 => "G4",
        0x3C => "GT4",
        0x40 | 0x44 => "LF",
        0x48 | 0x4C => "LFP",
        0x50 | 0x54 => "LG",
        0x58 | 0x5C => "LGP",
        0x60 | 0x64 => "TILE",
        0x68 | 0x6C => "TILE1",
        0x70 | 0x74 => "SPRT8",
        0x78 | 0x7C => "SPRT16",
        0xE0..=0xE4 => "MODO",
        _ => "OTRA",
    }
}

/// Una tabla de ordenación recorrida por `DrawOTag`: `(dirección de la primitiva, código, palabras)` de cada una.
pub fn ot(prims: &[(u32, u8, u8)]) {
    con(|p| {
        let mut cuenta: std::collections::BTreeMap<&str, u32> = Default::default();
        for &(_, c, _) in prims {
            *cuenta.entry(clase(c)).or_default() += 1;
        }
        let h: Vec<String> = cuenta.iter().map(|(k, v)| format!("{k}:{v}")).collect();
        let _ = writeln!(p.lineas, "ot n={} {}", prims.len(), h.join(" "));
        // Las primitivas de pantalla (rectángulos y sprites: el HUD, los textos, los fundidos), con su sitio,
        // tamaño y color; en la shell, también los triángulos de sus modelos (F8).
        let shell = crate::PROGRAMA == crate::Programa::Shell;
        for (k, &(a, c, _)) in prims.iter().enumerate() {
            let w = |k: u32| mem::r32(a + 4 + 4 * k);
            let xy = |v: u32| (v as u16 as i16, (v >> 16) as u16 as i16);
            let rgb = w(0) & 0x00FF_FFFF;
            let (x, y) = xy(w(1));
            match c & 0xFC {
                0x60 | 0x64 => {
                    let (ww, hh) = xy(w(2));
                    let _ = writeln!(p.lineas, "  {} {x},{y} {ww}x{hh} rgb={rgb:06X}", clase(c));
                }
                0x68 | 0x6C => {
                    let _ = writeln!(p.lineas, "  {} {x},{y} rgb={rgb:06X}", clase(c));
                }
                0x70..=0x7C => {
                    let _ = writeln!(
                        p.lineas,
                        "  {} {x},{y} uv={:04X} rgb={rgb:06X}",
                        clase(c),
                        w(2) & 0xFFFF
                    );
                }
                // `POLY_GT3` (los actores del título): su puesto en la tabla, el código, los tres vértices, las UV,
                // los colores y la página y la CLUT.
                0x34 if shell => {
                    let (x1, y1) = xy(w(4));
                    let (x2, y2) = xy(w(7));
                    let _ = writeln!(
                        p.lineas,
                        "  GT3 #{k} c={c:02X} {x},{y} {x1},{y1} {x2},{y2} uv={:04X},{:04X},{:04X} \
                         rgb={rgb:06X},{:06X},{:06X} tpage={:04X} clut={:04X}",
                        w(2) & 0xFFFF,
                        w(5) & 0xFFFF,
                        w(8) & 0xFFFF,
                        w(3) & 0x00FF_FFFF,
                        w(6) & 0x00FF_FFFF,
                        w(5) >> 16,
                        w(2) >> 16
                    );
                }
                _ => {}
            }
        }
    });
}

/// Una voz que se enciende (`SpuSetKey`).
pub fn spu(voz: usize, dir: u32, tono: u32, vol: (i16, i16)) {
    con(|p| {
        let _ = writeln!(
            p.lineas,
            "spu voz={voz} dir={dir:05X} tono={tono:04X} vol={},{}",
            vol.0, vol.1
        );
    });
}

/// `Sound_Play` (desde el parche `n3_sonido.txt`): sus argumentos, sin el objeto.
#[unsafe(no_mangle)]
pub extern "C" fn nat_sonido(
    banco: i32,
    muestra: i32,
    vol: i32,
    vol_azar: i32,
    tono: i32,
    tono_azar: i32,
    bucle: i32,
    alcance: i32,
    banderas: i32,
) {
    crate::sistema::sonido_en_pausa(muestra, vol, tono);
    con(|p| {
        let _ = writeln!(
            p.lineas,
            "sonido banco={} muestra={muestra} vol={vol} vol_azar={vol_azar} tono={tono} tono_azar={tono_azar} bucle={} alcance={alcance} banderas={banderas}",
            banco as i16,
            bucle as u8
        );
    });
}

/// Lo que pide a las voces un jugador (desde el parche `f15_voces.txt`), en su orden: un `Sound_Play` o, con `pasos`,
/// un `Sound_FadeOutObj`.
#[unsafe(no_mangle)]
pub extern "C" fn nat_voces(jugador: i32, banco: i32, muestra: i32, pasos: i32) {
    if jugador == 0 {
        return;
    }
    con(|p| {
        let _ = if pasos != 0 {
            writeln!(p.lineas, "voces jugador={jugador} apaga={pasos}")
        } else {
            writeln!(
                p.lineas,
                "voces jugador={jugador} banco={} muestra={muestra}",
                banco as i16
            )
        };
    });
}

/// Fin de fotograma: con un paso nuevo, escribe el bloque con lo juntado desde el anterior.
pub fn fin_fotograma(tick: i32) {
    con(|p| {
        if p.ultimo == Some(tick) {
            return;
        }
        p.ultimo = Some(tick);
        let _ = writeln!(p.archivo, "@ {tick}");
        let _ = p.archivo.write_all(p.lineas.as_bytes());
        p.lineas.clear();
    });
}

/// Vacía el archivo al acabar.
pub fn cerrar() {
    con(|p| {
        let _ = p.archivo.flush();
    });
}
