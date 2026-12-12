//! La pausa y la salida del nivel con `entradas/pausa_salir_1_1.txt` (entrada por fotogramas; necesita
//! OPENPATTERSON_DECOMP al compilar y OPENPATTERSON_DISC al correr; sin ellos se salta con un aviso): en 1_1 pausa y
//! continúa con el texto de la misión en pantalla, pausa otra vez, mueve la opción con las palancas y la cruceta, pide
//! salir, confirma y el nivel acaba (`level_entry` vuelve). Cubre 11 de las 12 funciones de pausa y fin de nivel de M13;
//! `UpdateLevelStats` solo corre al ganar.
//!
//! Antes de N3 el nativo caía en la pantalla de fin (`Screen_ShowImage`): sus sprites son locales, y en el x86 la pila
//! está por encima de los 16 MB, así que `DrawOTag` seguía los enlaces de 24 bits a una dirección que no es
//! (`gpu::dir24`).

use std::path::PathBuf;
use std::process::Command;

const FUNCIONES: &[&str] = &[
    "Pause_StrafeEdge",
    "Pause_YawEdge",
    "inl_CopyText",
    "SaveLayers",
    "MuteVoices",
    "ShowMain",
    "ShowConfirm",
    "PauseSprites_Reset",
    "Level_ShowEndScreen",
    "Level_Exit",
    "ShutdownSystem",
];

#[test]
fn la_pausa_sale_del_nivel_y_cubre_sus_funciones() {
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
    let cobertura = dir.join("pausa.cobertura.txt");
    let volcado = dir.join("pausa.volcado.txt");
    let entrada = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("entradas/pausa_salir_1_1.txt");
    let r = Command::new(env!("CARGO_BIN_EXE_nativo_level"))
        .arg("--disco")
        .arg(&disco)
        .args(["--pasos", "5000", "--entrada"])
        .arg(&entrada)
        .arg("--cobertura")
        .arg(&cobertura)
        .arg("--volcado")
        .arg(&volcado)
        .output()
        .unwrap();
    let salida = String::from_utf8_lossy(&r.stdout).to_string();
    assert!(
        r.status.code() == Some(2) && salida.contains("level_entry volvió"),
        "código {:?}: {salida}",
        r.status.code()
    );
    let cob = std::fs::read_to_string(&cobertura).unwrap();
    for f in FUNCIONES {
        let veces = cob
            .lines()
            .find_map(|l| {
                let mut c = l.split('\t');
                (c.next() == Some(f)).then(|| c.next().unwrap().parse::<u64>().unwrap())
            })
            .unwrap_or(0);
        assert!(veces > 0, "{f} no corrió");
    }
}
