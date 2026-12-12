//! `nativo_level2p` y `nativo_shell` (fase N3; necesitan OPENPATTERSON_DECOMP al compilar y OPENPATTERSON_DISC al
//! correr; sin ellos se saltan con un aviso):
//! - cada uno corre 10 000 pasos sin entrada y dos corridas dan el mismo volcado;
//! - la shell pasa los tres vídeos del arranque y llega al título. Antes de `parches/shell.txt` (3) se quedaba para
//!   siempre en `m_movie_dwi`: clang evalúa de derecha a izquierda los argumentos de
//!   `Menu_Parse(Rsc_Find(.., &idx), entries[idx].size)` y cada guion se leía con un tamaño que no es el suyo, hasta
//!   agotar el montón de la shell en la primera pantalla;
//! - la partida a dos avanza sin entrada: con un solo mando conectado se pausa sola (Pause_Update) y antes de N3 se
//!   quedaba en el paso 1.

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

/// Corre un programa y devuelve las líneas del volcado (falla si no acaba con «pasos hechos»).
fn correr(exe: &str, disco: &PathBuf, nombre: &str, pasos: u32, extra: &[&str]) -> Vec<String> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let volcado = dir.join(format!("{nombre}.volcado.txt"));
    let registro = dir.join(format!("{nombre}.registro.txt"));
    let r = Command::new(exe)
        .arg("--disco")
        .arg(disco)
        .args(["--pasos", &pasos.to_string()])
        .args(extra)
        .arg("--volcado")
        .arg(&volcado)
        .arg("--registro")
        .arg(&registro)
        .output()
        .unwrap();
    let salida = String::from_utf8_lossy(&r.stdout).to_string();
    assert!(
        r.status.success() && salida.contains("pasos hechos"),
        "{nombre}: código {:?}: {salida}\nregistro en {}",
        r.status.code(),
        registro.display()
    );
    std::fs::read_to_string(&volcado)
        .unwrap()
        .lines()
        .map(String::from)
        .collect()
}

fn dos_corridas(exe: &str, nombre: &str, extra: &[&str]) {
    let Some(disco) = disco() else { return };
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| correr(exe, &disco, &format!("{nombre}_a"), PASOS, extra));
        let b = s.spawn(|| correr(exe, &disco, &format!("{nombre}_b"), PASOS, extra));
        (a.join().unwrap(), b.join().unwrap())
    });
    assert!(a.len() > PASOS as usize, "{nombre}: volcado corto");
    assert_eq!(a, b, "{nombre}: dos corridas con volcados distintos");
}

#[test]
fn level2p_diez_mil_pasos_y_dos_corridas_iguales() {
    dos_corridas(env!("CARGO_BIN_EXE_nativo_level2p"), "level2p", &[]);
}

#[test]
fn shell_diez_mil_fotogramas_y_dos_corridas_iguales() {
    dos_corridas(env!("CARGO_BIN_EXE_nativo_shell"), "shell", &[]);
}

#[test]
fn la_shell_llega_al_titulo() {
    let Some(disco) = disco() else { return };
    let v = correr(
        env!("CARGO_BIN_EXE_nativo_shell"),
        &disco,
        "shell_titulo",
        300,
        &[],
    );
    let pantallas: Vec<&str> = v
        .iter()
        .filter_map(|l| l.split(' ').find_map(|c| c.strip_prefix("menu=")))
        .collect();
    for p in ["m_movie_ea", "m_movie_dwi", "m_movie_moh", "m_title"] {
        assert!(
            pantallas.contains(&p),
            "la shell no pasa por {p}: {pantallas:?}"
        );
    }
    // El cursor del título empieza en «nueva partida» y nada lanza todavía.
    let ultima = v.iter().rev().find(|l| l.starts_with("paso=")).unwrap();
    assert!(
        ultima.contains("menu=m_title cursor=00000001:m_title_i_n_game"),
        "{ultima}"
    );
    assert!(ultima.contains("hecho=00000000"), "{ultima}");
}

#[test]
fn la_partida_a_dos_avanza_sin_entrada() {
    let Some(disco) = disco() else { return };
    let v = correr(
        env!("CARGO_BIN_EXE_nativo_level2p"),
        &disco,
        "level2p_avanza",
        300,
        &["--escenario", "0"],
    );
    let ultima = v.iter().rev().find(|l| l.starts_with("paso=")).unwrap();
    assert!(ultima.starts_with("paso=0000012C"), "{ultima}");
    assert!(ultima.contains(" pos2="), "falta el jugador 2: {ultima}");
}
