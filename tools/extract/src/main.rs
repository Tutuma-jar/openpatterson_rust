//! `extract`: lista y exporta el contenido del disco de Medal of Honor.
//!
//! ```text
//! extract list   <imagen.cue|bin|iso>
//! extract export <imagen.cue|bin|iso> <salida> [--filtro texto] [--sin-video] [--sin-crudos]
//! ```
//!
//! `export` deja en `<salida>/disco/` cada archivo tal cual, en `<salida>/convertido/` lo convertido a
//! formatos estándar (PNG, WAV, OBJ, JSON) y en `<salida>/informe.txt` e `informe.json` el recuento por
//! formato y los fallos. Si algún archivo no se puede leer, el código de salida es 1.

// La herramienta lee archivos del disco local: en `wasm32` solo compila vacía, para que el workspace
// entero pase las comprobaciones de la web.
#[cfg(not(target_arch = "wasm32"))]
mod cli;
#[cfg(not(target_arch = "wasm32"))]
mod convertir;
#[cfg(not(target_arch = "wasm32"))]
mod salida;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    cli::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
