//! El dispositivo de la GPU de las pruebas de este crate, de una en una.

use std::sync::{Mutex, MutexGuard};

use render::{Gpu, Tramado};

/// Con varios dispositivos creados en paralelo, algún controlador se queda esperando en `poll` para siempre
/// (lo mismo que en `crates/render/tests/mundo.rs`).
static UNA_A_LA_VEZ: Mutex<()> = Mutex::new(());

/// Una GPU sin ventana, con el tramado de la PS1, y el turno para usarla; `None` si no hay ninguna, y la prueba se salta. El turno va
/// primero en la tupla para soltarse después del dispositivo.
pub(crate) fn gpu() -> Option<(MutexGuard<'static, ()>, Gpu)> {
    let turno = UNA_A_LA_VEZ.lock().unwrap_or_else(|e| e.into_inner());
    match pollster::block_on(Gpu::headless(Tramado::Ps1)) {
        Ok(g) => Some((turno, g)),
        Err(e) => {
            eprintln!("prueba saltada: {e}");
            None
        }
    }
}
