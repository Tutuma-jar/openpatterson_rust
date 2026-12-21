//! F6: la pantalla del nombre (`pname_menu.c`) del port, fotograma a fotograma frente a los volcados de
//! `nativo_shell` de `grabaciones/oraculo/shell_nombre` (desde la sala de guerra, al encender) y
//! `shell_vuelta_nombre` (desde el fin de misión, al volver de 1_1 sin nombre); las entradas las hace `gen.py` de
//! `oraculo_moh\f6`. Los volcados traen el nombre (`GameOpts.name`), `g_PlayerNamed`, lo tecleado y
//! `g_SaveFromMission`.
//!
//! La única diferencia es el cursor de `m_save` (sin tarjeta el nativo lo pone en `m_save_null`; el port no tiene la
//! lista de la tarjeta: `docs/divergencias.md`, «Partidas guardadas»), que se iguala antes de comparar. Con el port de
//! 8c310e9, sin la pantalla, guardar iba directo a `m_save`: `shell_nombre` daba 2309 de 3270 fotogramas distintos
//! desde el 634 y `shell_vuelta_nombre`, 1590 de 1928 desde el 339 (campo menu: el nativo en `m_pname`).

use std::path::Path;

use oraculo::shell::{EstadoShell, cifrado, comparar, leer_nativo, port};

/// Compara con el cursor de `m_save` igualado; devuelve cuántos fotogramas se igualaron.
fn comparar_sin_tarjeta(nombre: &str, vuelta: bool) -> (Vec<EstadoShell>, usize) {
    let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let nativo = std::fs::read_to_string(carpeta.join(format!("shell_{nombre}.nativo"))).unwrap();
    let nativo = leer_nativo(&nativo).unwrap();
    let vuelta = vuelta
        .then(|| std::fs::read_to_string(carpeta.join(format!("shell_{nombre}.vuelta"))).unwrap());
    let path = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut disco = disc::open_path(Path::new(&path)).unwrap();
    let mut p = port(&mut disco, &nativo, vuelta.as_deref()).unwrap();
    assert_eq!(p.len(), nativo.len());
    let guardar = cifrado("m_save");
    let mut igualados = 0;
    for (n, q) in nativo.iter().zip(&mut p) {
        // Al entrar, los dos en la primera casilla; luego el nativo, sin tarjeta, en `m_save_null`.
        if n.menu == guardar && n.cursor == cifrado("m_save_null") {
            assert_eq!(q.cursor, "m_save_i_chkbox1", "fotograma {}", n.paso);
            q.cursor = n.cursor.clone();
            igualados += 1;
        }
    }
    let inf = comparar(&nativo, &p);
    assert_eq!(inf.primera, None, "{}", inf.texto());
    assert_eq!(inf.distintos, 0);
    (nativo, igualados)
}

#[test]
fn el_nombre_desde_la_sala_de_guerra_igual_que_el_nativo() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }
    let (nativo, igualados) = comparar_sin_tarjeta("nombre", false);
    assert_eq!(nativo.len(), 3270);
    assert_eq!(igualados, 169);
    let pname = cifrado("m_pname");
    // Dos visitas a la pantalla del nombre: once letras con la décima sustituida («PATTERSONI»), y luego «JIMMY»
    // aceptado, que pasa a `GameOpts.name` con `g_PlayerNamed` a 1.
    assert_eq!(
        nativo
            .windows(2)
            .filter(|w| w[1].menu == pname && w[0].menu != pname)
            .count(),
        2
    );
    let n = |e: &EstadoShell| e.nombre.clone().unwrap();
    assert!(
        nativo
            .iter()
            .any(|e| &n(e).tecleado == b"PATTERSONI\0" && n(e).largo == 9)
    );
    assert!(
        nativo.iter().any(|e| e.menu == pname
            && n(e).con_nombre == 0
            && &n(e).nombre == b"noname\0\0\0\0\0")
    );
    let ultimo = n(nativo.last().unwrap());
    assert_eq!(&ultimo.nombre, b"JIMMY\0\0\0\0\0\0");
    assert_eq!(ultimo.con_nombre, 1);
    assert!(nativo.iter().all(|e| n(e).desde_mision == 0));
}

#[test]
fn el_nombre_desde_el_fin_de_mision_igual_que_el_nativo() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }
    let (nativo, igualados) = comparar_sin_tarjeta("vuelta_nombre", true);
    assert_eq!(nativo.len(), 1928);
    assert_eq!(igualados, 169);
    let n = |e: &EstadoShell| e.nombre.clone().unwrap();
    let pname = cifrado("m_pname");
    let postmis = cifrado("m_postmis");
    // Salir con el triángulo vuelve al fin de misión con `g_SaveFromMission` a 0; aceptado el nombre, guardar sigue
    // desde el fin de misión (a 1) y vuelve a él.
    let vueltas: Vec<(u32, u32)> = nativo
        .windows(2)
        .filter(|w| w[0].menu != postmis && w[1].menu == postmis)
        .map(|w| (n(&w[0]).desde_mision, n(&w[1]).con_nombre))
        .collect();
    assert!(vueltas.contains(&(1, 0)), "{vueltas:?}");
    assert!(
        nativo
            .iter()
            .any(|e| e.menu == pname && n(e).desde_mision == 1)
    );
    let ultimo = n(nativo.last().unwrap());
    assert_eq!(&ultimo.nombre, b"QWERTZUIO\0\0");
    assert_eq!(ultimo.con_nombre, 1);
}
