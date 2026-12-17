//! El jugador muere subido a la ametralladora fija con `entradas/muere_en_arma_fija_9_4.txt` (necesita
//! OPENPATTERSON_DECOMP al compilar y OPENPATTERSON_DISC al correr; sin ellos se salta con un aviso). Al morir,
//! `Player_Die` le quita `PL_MOUNTED`, `FixedGun_Update` no encuentra jinete y escribe en el objeto de `hParent`, que es
//! 0 (`inl_ObjFromHandle(0)->flags2 |= OBJ2_BLOCKS_SIGHT`, `prop.c:274-275`): en la consola, la RAM del núcleo. Antes de
//! T6 el arnés no emulaba ese `or` sobre la memoria baja y el nativo caía en el paso 290.

use std::path::PathBuf;
use std::process::Command;

#[test]
fn muere_subido_al_arma_fija_sin_caer() {
    if std::env::var_os("OPENPATTERSON_DECOMP").is_none() {
        eprintln!(
            "aviso: sin OPENPATTERSON_DECOMP el nativo no tiene el C del juego; prueba saltada"
        );
        return;
    }
    let Some(disco) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("aviso: sin OPENPATTERSON_DISC no hay disco; prueba saltada");
        return;
    };
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let volcado = dir.join("arma_fija.volcado.txt");
    let entrada =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("entradas/muere_en_arma_fija_9_4.txt");
    let r = Command::new(env!("CARGO_BIN_EXE_nativo_level"))
        .arg("--disco")
        .arg(&disco)
        .args([
            "--mision",
            "8",
            "--nivel",
            "4",
            "--semilla",
            "1",
            "--pasos",
            "500",
        ])
        .arg("--entrada")
        .arg(&entrada)
        .arg("--volcado")
        .arg(&volcado)
        .output()
        .unwrap();
    let salida = String::from_utf8_lossy(&r.stdout).to_string();
    assert_eq!(r.status.code(), Some(0), "{salida}");
    // Llega al paso 500 y en algún paso el jugador ha muerto (salud 0 o menos; luego vuelve a empezar la vida).
    let v = std::fs::read_to_string(&volcado).unwrap();
    let salud = |l: &str| {
        l.split_whitespace()
            .find_map(|c| c.strip_prefix("salud="))
            .map(|h| u32::from_str_radix(h, 16).unwrap() as i32)
    };
    assert!(
        v.lines().any(|l| salud(l).is_some_and(|s| s <= 0)),
        "el jugador no muere"
    );
}
