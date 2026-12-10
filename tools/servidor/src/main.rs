//! `servidor`: el servidor de una partida en red.
//!
//! ```text
//! servidor [--puerto 7777] [--nivel 1_1] [--semilla 1] [--jugadores 4] [--grabar partida.opgrab]
//!          [--exit-after segundos] [--municion]
//! ```
//!
//! Escucha conexiones WebSocket de los clientes (`openpatterson --servidor ws://equipo:7777`, o
//! `?servidor=` en el navegador) y, al ritmo de la lógica, reparte a todos el comando de cada jugador
//! en cada paso. No simula ni necesita el disco: el nivel y la semilla se los dice a los clientes. Con
//! `--grabar` guarda la partida, que se reproduce con `replay`, cuando se va el último jugador y al
//! salir con `--exit-after`. Con `--municion`, los jugadores empiezan con las armas cargadas.

#[cfg(not(target_arch = "wasm32"))]
mod cli;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    cli::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {}
