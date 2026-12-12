//! Comportamiento indefinido que encuentra UBSan (modo `NATIVO_MODO=ubsan`, `c/ubsan.c`): cada sitio (caso, archivo,
//! línea, columna) una vez, con las veces, el primer paso y el primer valor. Al acabar se escribe en `--ubsan`.

use std::collections::BTreeMap;
use std::ffi::{CStr, c_char};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;

struct Sitio {
    veces: u64,
    primer_paso: i32,
    valor: u32,
}

static SITIOS: Mutex<BTreeMap<(String, String, u32, u32), Sitio>> = Mutex::new(BTreeMap::new());
static SALIDA: Mutex<Option<PathBuf>> = Mutex::new(None);

unsafe extern "C" {
    fn nat_tick() -> i32;
}

pub fn abrir(p: PathBuf) {
    *SALIDA.lock().unwrap() = Some(p);
}

#[unsafe(no_mangle)]
pub extern "C" fn nat_ubsan(
    caso: *const c_char,
    archivo: *const c_char,
    linea: u32,
    col: u32,
    valor: u32,
) {
    let s = |p: *const c_char| {
        if p.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    };
    let caso = s(caso);
    let archivo = s(archivo).replace('\\', "/");
    // La ruta desde src/ (la copia está en el OUT_DIR).
    let archivo = archivo
        .find("/src/")
        .map_or(archivo.clone(), |i| archivo[i + 1..].to_string());
    let tick = unsafe { nat_tick() };
    let Ok(mut g) = SITIOS.try_lock() else { return };
    let e = g.entry((archivo, caso, linea, col)).or_insert(Sitio {
        veces: 0,
        primer_paso: tick,
        valor,
    });
    e.veces += 1;
}

pub fn cerrar() {
    let Some(p) = SALIDA.lock().unwrap().clone() else {
        return;
    };
    let g = SITIOS.lock().unwrap();
    let mut s = String::from("# archivo:línea:columna\tcaso\tveces\tprimer_paso\tprimer_valor\n");
    for ((a, c, l, col), x) in g.iter() {
        let _ = writeln!(
            s,
            "{a}:{l}:{col}\t{c}\t{}\t{}\t0x{:08X}",
            x.veces, x.primer_paso, x.valor
        );
    }
    let _ = std::fs::write(p, s);
}
