//! `nativo_shell`: el SLUS y SHELL.BIN (los menús). Arranca la shell como el `main` del SLUS al encender la consola y
//! la corre por fotogramas con la entrada del mando, hasta que sale hacia un nivel. Ver tools/nativo/README.md.

#![cfg_attr(sin_decomp, allow(dead_code, unused_imports))]

const PROGRAMA: Programa = Programa::Shell;

include!("principal.rs");
