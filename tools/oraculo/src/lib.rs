//! El oráculo: compara el port con el nativo del decomp (`tools/nativo`).
//!
//! - [`entrada`]: una grabación del port (`.opgrab`) como archivo de entrada del nativo (el mando por
//!   paso, con la inversa de [`sim::mando`]).
//! - [`traza`]: la traza por paso del nativo (`tools/nativo/FORMATO.md`): leerla, escribirla y
//!   quedarse solo con los números.
//! - [`volcado`]: el estado del port por paso con los mismos nombres de campo que el nativo.
//! - [`comparar`]: el primer paso y el primer campo distintos, con los objetos emparejados por clase y
//!   orden de alta (o por posición) y lo que corrió en ese paso según el registro de llamadas.
//! - [`vectores`] y [`adaptador`]: los vectores por función del nativo y los adaptadores que montan
//!   con ellos el estado del port para las pruebas V de las tandas.
//! - [`nivel`]: el nivel del port como misión y nivel del nativo.
//! - [`presentacion`]: el comparador P, los sonidos pedidos por paso (y el resumen de la tabla de ordenación y de
//!   la SPU del nativo).
//! - [`shell`]: la shell del port frente al volcado de `nativo_shell`, estado de los menús por fotograma.
//! - [`modelos`]: los triángulos de los actores de la shell frente a la presentación de `nativo_shell`.
//!
//! Solo escritorio: en wasm32 la crate compila vacía.

#![cfg(not(target_arch = "wasm32"))]

pub mod adaptador;
pub mod comparar;
pub mod correr;
pub mod entrada;
pub mod llamadas;
pub mod modelos;
pub mod nivel;
pub mod presentacion;
pub mod shell;
pub mod traza;
pub mod vectores;
pub mod volcado;

/// El ejecutable del nativo: `ORACULO_NATIVO`, o `nativo_level.exe` del objetivo i686 en
/// `ORACULO_TARGET` (el `CARGO_TARGET_DIR` con que se compiló el nativo, `tools/nativo/README.md`).
pub fn nativo_exe() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("ORACULO_NATIVO") {
        return Some(p.into());
    }
    let t = std::path::PathBuf::from(std::env::var_os("ORACULO_TARGET")?);
    Some(
        t.join("i686-pc-windows-msvc")
            .join("release")
            .join("nativo_level.exe"),
    )
}
