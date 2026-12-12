//! `nativo_level`: el SLUS y LEVEL.BIN (la campaña de un jugador). Arranca directamente una misión y corre pasos de
//! lógica sin pantalla. Ver tools/nativo/README.md.

#![cfg_attr(sin_decomp, allow(dead_code, unused_imports))]

const PROGRAMA: Programa = Programa::Level;

include!("principal.rs");
