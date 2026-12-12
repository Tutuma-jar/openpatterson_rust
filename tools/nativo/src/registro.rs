//! Registro de la ejecución: los `printf` del juego, lo que apunta el arnés (lecturas bajas, órdenes del SPU, saltos
//! a MIPS...) y el volcado por paso. Va a un archivo (`--registro`) o a ninguna parte.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Mutex;

static SALIDA: Mutex<Option<BufWriter<File>>> = Mutex::new(None);
/// Vaciar tras cada línea (NATIVO_REGISTRO_INMEDIATO=1, para depurar un cierre brusco).
pub static INMEDIATO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn abrir(ruta: &std::path::Path) {
    let f = File::create(ruta).unwrap_or_else(|e| panic!("{}: {e}", ruta.display()));
    *SALIDA.lock().unwrap() = Some(BufWriter::new(f));
    if std::env::var_os("NATIVO_REGISTRO_INMEDIATO").is_some() {
        INMEDIATO.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Apunta una línea, con el VSync en que pasa.
pub fn apunta(s: &str) {
    if let Ok(mut g) = SALIDA.try_lock()
        && let Some(w) = g.as_mut()
    {
        let _ = writeln!(
            w,
            "[{}] {}",
            crate::sistema::vsyncs(),
            s.trim_end_matches('\n')
        );
    }
}

pub fn vaciar() {
    if let Some(w) = SALIDA.lock().unwrap().as_mut() {
        let _ = w.flush();
    }
}
