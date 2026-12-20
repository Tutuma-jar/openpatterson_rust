//! `nativo_level2p` y `nativo_shell` (fase N3; necesitan OPENPATTERSON_DECOMP al compilar y OPENPATTERSON_DISC al
//! correr; sin ellos se saltan con un aviso):
//! - cada uno corre 10 000 pasos sin entrada y dos corridas dan el mismo volcado;
//! - la shell pasa los tres vídeos del arranque y llega al título. Antes de `parches/shell.txt` (3) se quedaba para
//!   siempre en `m_movie_dwi`: clang evalúa de derecha a izquierda los argumentos de
//!   `Menu_Parse(Rsc_Find(.., &idx), entries[idx].size)` y cada guion se leía con un tamaño que no es el suyo, hasta
//!   agotar el montón de la shell en la primera pantalla;
//! - la partida a dos avanza sin entrada: con un solo mando conectado se pausa sola (Pause_Update) y antes de N3 se
//!   quedaba en el paso 1;
//! - las voces de la shell acaban: con las entradas de `grabaciones/oraculo/shell_*.entrada` (y su `.vuelta`),
//!   `Sfx_AllocVoice` y `PlaySfx_AllocVoice` nunca vuelven -1. Antes de copiar el cuerpo de los VAB a la RAM de sonido
//!   (`SsVabTransBody`, `src/shell_sdk.rs`) ninguna voz acababa y desde el 13.º sonido no quedaba voz libre.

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

/// Las vueltas (`vuelve=`) de cada llamada de un archivo de vectores (ninguna si la función no se llamó).
fn vueltas(archivo: &std::path::Path) -> Vec<i64> {
    std::fs::read_to_string(archivo)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().strip_prefix("vuelve="))
        .map(|v| v.parse().unwrap())
        .collect()
}

/// Los fotogramas que cubre un archivo de entrada (`N*LÍNEA` cuenta N; las demás líneas de mando, 1).
fn fotogramas(entrada: &str) -> u32 {
    entrada
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('@'))
        .map(|l| l.split_once('*').map_or(1, |(n, _)| n.parse().unwrap()))
        .sum()
}

#[test]
fn las_voces_de_la_shell_acaban() {
    let Some(disco) = disco() else { return };
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("voces_shell");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let lista = dir.join("lista.txt");
    std::fs::write(&lista, "Sfx_AllocVoice\nPlaySfx_AllocVoice\n").unwrap();
    let grab = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let mut entradas: Vec<PathBuf> = std::fs::read_dir(&grab)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy();
            n.starts_with("shell_") && n.ends_with(".entrada")
        })
        .collect();
    entradas.sort();
    assert!(
        entradas.len() >= 15,
        "faltan grabaciones de la shell: {entradas:?}"
    );
    let mut sonidos = 0;
    for entrada in &entradas {
        let nombre = entrada.file_stem().unwrap().to_string_lossy().to_string();
        let vectores = dir.join(&nombre);
        let pasos = fotogramas(&std::fs::read_to_string(entrada).unwrap());
        let mut orden = Command::new(env!("CARGO_BIN_EXE_nativo_shell"));
        orden
            .arg("--disco")
            .arg(&disco)
            .args(["--pasos", &pasos.to_string(), "--entrada"])
            .arg(entrada)
            .arg("--vectores")
            .arg(&lista)
            .arg("--vectores-dir")
            .arg(&vectores)
            .args(["--vectores-max", "2000", "--vectores-repetidas"]);
        let vuelta = entrada.with_extension("vuelta");
        if vuelta.exists() {
            orden.arg("--vuelta").arg(&vuelta);
        }
        let r = orden.output().unwrap();
        // Acaba al cumplir los pasos o al volver shell_entry (lanzada la partida).
        let salida = String::from_utf8_lossy(&r.stdout);
        assert!(
            r.status.success()
                && (salida.contains("pasos hechos") || salida.contains("shell_entry volvió")),
            "{nombre}: código {:?}: {salida}",
            r.status.code()
        );
        let sfx = vueltas(&vectores.join("Sfx_AllocVoice.txt"));
        let play = vueltas(&vectores.join("PlaySfx_AllocVoice.txt"));
        assert!(
            !sfx.contains(&-1),
            "{nombre}: Sfx_AllocVoice sin voz libre: {sfx:?}"
        );
        assert!(
            !play.contains(&-1),
            "{nombre}: PlaySfx_AllocVoice sin voz libre: {play:?}"
        );
        sonidos = sonidos.max(sfx.len());
    }
    // Alguna corrida pide más sonidos que las 12 voces de efectos (12..23): una voz tiene que haber acabado.
    assert!(sonidos > 12, "ninguna corrida pide más de 12 sonidos");
}
