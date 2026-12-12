//! Los 24 niveles de un jugador que existen en el disco corren 2 000 pasos sin entrada en el modo normal (necesitan
//! OPENPATTERSON_DECOMP al compilar y OPENPATTERSON_DISC al correr; sin ellos se saltan con un aviso).
//!
//! Antes de N3, 5_2 caía hacia el paso 818 y 8_1 hacia el 930 en `Enemy_UpdateAttachments` (la pieza de un enemigo
//! que cae y suena): `Attachment_Fall` pasa la dirección de un `s32` como `SVECTOR *` a `Coll_WorldFloorAt`, que escribe
//! 8 bytes. En la consola los 4 de más caen en el relleno del marco; en el x86 pisaban el `esi` guardado
//! (`parches/n3_marcos.txt`).
//!
//! Los niveles que no existen en el disco (1_4, 4_4, 6_4, 7_x y 8_3) no se prueban: fallan al cargar, como en la
//! consola.

use std::path::PathBuf;
use std::process::Command;

const PASOS: u32 = 2_000;

/// (misión del nativo, nivel): los 24 que cargan.
const NIVELES: &[(u32, u32)] = &[
    (1, 1),
    (1, 2),
    (1, 3),
    (2, 1),
    (2, 2),
    (2, 3),
    (2, 4),
    (3, 1),
    (3, 2),
    (3, 3),
    (3, 4),
    (4, 1),
    (4, 2),
    (4, 3),
    (5, 1),
    (5, 2),
    (5, 3),
    (5, 4),
    (6, 1),
    (6, 2),
    (6, 3),
    (8, 1),
    (8, 2),
    (8, 4),
];

fn disco() -> Option<PathBuf> {
    if std::env::var_os("OPENPATTERSON_DECOMP").is_none() {
        eprintln!(
            "aviso: sin OPENPATTERSON_DECOMP el nativo no tiene el C del juego; prueba saltada"
        );
        return None;
    }
    match std::env::var_os("OPENPATTERSON_DISC") {
        Some(d) => Some(PathBuf::from(d)),
        None => {
            eprintln!("aviso: sin OPENPATTERSON_DISC no hay disco; prueba saltada");
            None
        }
    }
}

fn corre(disco: &PathBuf, mision: u32, nivel: u32) -> Result<(), String> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let registro = dir.join(format!("niveles_{mision}_{nivel}.registro.txt"));
    let r = Command::new(env!("CARGO_BIN_EXE_nativo_level"))
        .arg("--disco")
        .arg(disco)
        .args([
            "--mision",
            &mision.to_string(),
            "--nivel",
            &nivel.to_string(),
            "--pasos",
            &PASOS.to_string(),
        ])
        .arg("--registro")
        .arg(&registro)
        .output()
        .map_err(|e| e.to_string())?;
    let salida = String::from_utf8_lossy(&r.stdout).to_string();
    if r.status.success() && salida.contains("pasos hechos") {
        Ok(())
    } else {
        Err(format!(
            "{mision}_{nivel}: código {:?}, registro en {}",
            r.status.code(),
            registro.display()
        ))
    }
}

#[test]
fn los_niveles_del_disco_corren_dos_mil_pasos() {
    let Some(disco) = disco() else { return };
    // De dos en dos hilos: cada corrida es un proceso aparte.
    let fallos: Vec<String> = std::thread::scope(|s| {
        let mitad = NIVELES.len().div_ceil(2);
        let hilos: Vec<_> = NIVELES
            .chunks(mitad)
            .map(|parte| {
                let disco = &disco;
                s.spawn(move || {
                    parte
                        .iter()
                        .filter_map(|&(m, n)| corre(disco, m, n).err())
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        hilos.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    assert!(
        fallos.is_empty(),
        "niveles que no llegan:\n{}",
        fallos.join("\n")
    );
}
