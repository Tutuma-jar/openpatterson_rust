//! Pruebas del nativo sobre la misión 1, nivel 1 (necesitan OPENPATTERSON_DECOMP al compilar y OPENPATTERSON_DISC al
//! correr; sin ellos se saltan con un aviso):
//! - corre 10 000 pasos de lógica sin entrada y sin romperse;
//! - dos corridas iguales dan el mismo volcado mínimo (paso, semilla de rand, posición y salud del jugador);
//! - la salud inicial es 128 (0x800000) y la posición inicial es la de su entidad de salida (docs/motor/jugador.md:
//!   Player_Init y Player_PlaceAtStart).

use std::path::PathBuf;
use std::process::Command;

const PASOS: u32 = 10_000;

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

struct Corrida {
    salida: String,
    volcado: Vec<String>,
}

fn correr(disco: &PathBuf, nombre: &str, pasos: u32) -> Corrida {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let volcado = dir.join(format!("{nombre}.volcado.txt"));
    let registro = dir.join(format!("{nombre}.registro.txt"));
    let r = Command::new(env!("CARGO_BIN_EXE_nativo_level"))
        .arg("--disco")
        .arg(disco)
        .args([
            "--mision",
            "1",
            "--nivel",
            "1",
            "--pasos",
            &pasos.to_string(),
        ])
        .arg("--volcado")
        .arg(&volcado)
        .arg("--registro")
        .arg(&registro)
        .output()
        .expect("no se pudo lanzar nativo_level");
    let salida = String::from_utf8_lossy(&r.stdout).to_string();
    assert!(
        r.status.success(),
        "nativo_level acabó con {:?}\nsalida: {salida}\nerrores: {}\n(registro en {})",
        r.status.code(),
        String::from_utf8_lossy(&r.stderr),
        registro.display()
    );
    let volcado = std::fs::read_to_string(&volcado)
        .expect("volcado")
        .lines()
        .map(str::to_string)
        .collect();
    Corrida { salida, volcado }
}

fn campo<'a>(linea: &'a str, nombre: &str) -> &'a str {
    linea
        .split_whitespace()
        .find_map(|p| p.strip_prefix(nombre).and_then(|r| r.strip_prefix('=')))
        .unwrap_or_else(|| panic!("sin {nombre} en «{linea}»"))
}

#[test]
fn nivel_1_1_diez_mil_pasos_deterministas_y_salida_del_jugador() {
    let Some(disco) = disco() else { return };
    let a = correr(&disco, "1_1_a", PASOS);
    assert!(a.salida.contains("pasos hechos"), "{}", a.salida);
    let ultimo = a
        .volcado
        .iter()
        .rev()
        .find(|l| l.starts_with("paso="))
        .expect("sin líneas de paso");
    assert_eq!(
        u32::from_str_radix(campo(ultimo, "paso"), 16).unwrap(),
        PASOS
    );

    // Salud y posición iniciales.
    let inicio = a
        .volcado
        .iter()
        .find(|l| l.starts_with("inicio"))
        .expect("sin línea de inicio (no apareció el jugador)");
    assert_eq!(
        campo(inicio, "salud"),
        "00800000",
        "salud inicial: {inicio}"
    );
    assert_eq!(
        campo(inicio, "salida"),
        campo(inicio, "pos"),
        "posición inicial: {inicio}"
    );
    assert_eq!(
        campo(inicio, "paso"),
        "00000000",
        "el jugador apareció con la lógica ya en marcha: {inicio}"
    );

    // Determinismo: otra corrida igual da el mismo volcado.
    let b = correr(&disco, "1_1_b", PASOS);
    assert_eq!(a.volcado.len(), b.volcado.len());
    for (x, y) in a.volcado.iter().zip(&b.volcado) {
        assert_eq!(x, y);
    }
}

/// Corre 1_1 con la traza por paso y las opciones dadas; devuelve la traza.
fn traza(disco: &PathBuf, nombre: &str, pasos: u32, extra: &[&str]) -> String {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(nombre);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let traza = dir.join("traza.txt");
    let r = Command::new(env!("CARGO_BIN_EXE_nativo_level"))
        .arg("--disco")
        .arg(disco)
        .args(["--pasos", &pasos.to_string(), "--traza"])
        .arg(&traza)
        .args(
            extra
                .iter()
                .map(|a| a.replace("{dir}", &dir.display().to_string())),
        )
        .output()
        .expect("no se pudo lanzar nativo_level");
    assert!(
        r.status.success(),
        "nativo_level acabó con {:?}: {}",
        r.status.code(),
        String::from_utf8_lossy(&r.stderr)
    );
    std::fs::read_to_string(&traza).expect("traza")
}

/// La traza por paso (FORMATO.md) es determinista y no cambia con el registro de llamadas ni con los vectores.
#[test]
fn nivel_1_1_traza_determinista_con_y_sin_registro_de_llamadas() {
    let Some(disco) = disco() else { return };
    const N: u32 = 2_000;
    let a = traza(&disco, "traza_a", N, &[]);
    assert!(
        a.starts_with("# traza del nativo v1"),
        "cabecera: {}",
        &a[..a.len().min(80)]
    );
    assert!(
        a.contains("\n+ jugador.obj\n") && a.contains("\n+ jugador.ctl\n"),
        "sin el jugador en la traza"
    );
    assert!(
        a.contains(&format!("\n@ {N}\n")),
        "la traza no llega al paso {N}"
    );
    let b = traza(&disco, "traza_b", N, &[]);
    assert!(a == b, "dos corridas iguales dan trazas distintas");
    let lista = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vectores_lista.txt");
    std::fs::write(&lista, "Obj_Create\nHandle_Set\nrsin\nrand\n").unwrap();
    let c = traza(
        &disco,
        "traza_c",
        N,
        &[
            "--llamadas",
            "{dir}/llamadas.txt",
            "--cobertura",
            "{dir}/cobertura.txt",
            "--vectores",
            &lista.display().to_string(),
            "--vectores-dir",
            "{dir}/vectores",
        ],
    );
    assert!(
        a == c,
        "el registro de llamadas o los vectores cambian la traza"
    );
}
