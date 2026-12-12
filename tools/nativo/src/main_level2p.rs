//! `nativo_level2p`: el SLUS y LEVEL2P.BIN (la partida a dos con pantalla partida). Arranca directamente un mapa de
//! partida con los dos mandos y corre pasos de lógica sin pantalla. Ver tools/nativo/README.md.

#![cfg_attr(sin_decomp, allow(dead_code, unused_imports))]

const PROGRAMA: Programa = Programa::Level2p;

include!("principal.rs");
