//! `replay`: reproduce grabaciones sin ventana ni GPU y compara sus trazas.
//!
//! ```text
//! replay <imagen> <grabación.opgrab> [--traza salida.txt] [--comparar esperada.txt]
//! replay todas <imagen> <carpeta>
//! replay generar <salida.opgrab> [--nivel 1_1] [--pasos 900] [--semilla 1] [--jugadores 1] [--municion 1]
//!                [--piloto <imagen>]
//! ```
//!
//! - La primera reproduce una grabación, escribe su traza si se pide y, con `--comparar`, dice en qué
//!   paso se separa de la esperada.
//! - `todas` reproduce cada `X.opgrab` de la carpeta y la compara con su `X.traza`; si no la tiene, la
//!   escribe. Es la comprobación de regresión.
//! - `generar` hace una grabación de comandos pseudoaleatorios (movimiento, giros y acciones que duran
//!   unos pasos), para probar sin jugar a mano; con `--municion 1`, con las armas cargadas al máximo
//!   (el truco de munición del original). Con `--piloto`, el jugador 0 no va al azar: simula la
//!   partida en el disco y recorre los volúmenes de los guiones disparando a los soldados que ve (al
//!   ganar el nivel sigue en el siguiente).
//!
//! Código de salida: 0 si todo coincide, 1 si alguna traza difiere y 2 si hay un error.

#[cfg(not(target_arch = "wasm32"))]
mod cli;
#[cfg(not(target_arch = "wasm32"))]
mod piloto;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    cli::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
