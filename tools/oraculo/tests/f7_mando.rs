//! F7: las pantallas del mando de la shell (`ctrl_menu.c`, `config_menu.c`, `calib_menu.c`) y la lectura de los dos
//! mandos (`pad.c`) del port, fotograma a fotograma frente a los volcados de `nativo_shell` de
//! `grabaciones/oraculo/shell_mando` (un mando digital) y `shell_mando2` (el 1 analógico y el 2 digital); las
//! entradas las hace `gen.py` de `oraculo_moh\f7`. Los volcados traen lo que leyó `Pad_Update` de los dos mandos
//! (botones, conexión, tipo y sticks), `g_CurPlayer`, la parte del mando de `g_GameOpts` (de `p1InvertY` a
//! `p2Config` y las cuatro calibraciones) y el estado de la calibración (`g_CalibStep`, `g_CalibStick`,
//! `g_CalibLeaving`); el port repite los dos mandos y se compara en todo.
//!
//! Con el port de 022e86b (sin las pantallas, con la fila del mando de `m_option` deshabilitada): `shell_mando` da
//! 1061 fotogramas distintos de 1639 desde el 579 (y el port acaba lanzando una partida) y `shell_mando2`, 2118 de
//! 2696 desde el 579 (campo cursor: el nativo en `m_option_controller`, el port se la salta).

use std::path::Path;

use oraculo::shell::{EstadoShell, cifrado, comparar, leer_nativo, port};

fn igual_que_el_nativo(nombre: &str) -> Vec<EstadoShell> {
    let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let nativo = std::fs::read_to_string(carpeta.join(format!("shell_{nombre}.nativo"))).unwrap();
    let nativo = leer_nativo(&nativo).unwrap();
    let path = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut disco = disc::open_path(Path::new(&path)).unwrap();
    let p = port(&mut disco, &nativo, None).unwrap();
    assert_eq!(p.len(), nativo.len());
    let inf = comparar(&nativo, &p);
    assert_eq!(inf.primera, None, "{}", inf.texto());
    assert_eq!(inf.distintos, 0);
    // Todo el volcado trae los campos del mando, y se comparan.
    assert!(
        nativo
            .iter()
            .all(|e| e.control.is_some() && e.mandos.is_some())
    );
    nativo
}

/// Las visitas a una pantalla.
fn visitas(v: &[EstadoShell], menu: &str) -> usize {
    let m = cifrado(menu);
    v.windows(2)
        .filter(|w| w[1].menu == m && w[0].menu != m)
        .count()
}

/// El `s32` de la parte del mando de `g_GameOpts` en `off` (de 0xDC).
fn opcion(e: &EstadoShell, off: usize) -> u32 {
    let c = &e.control.as_ref().unwrap().control;
    let k = off - 0xDC;
    u32::from_le_bytes([c[k], c[k + 1], c[k + 2], c[k + 3]])
}

#[test]
fn el_mando_digital_igual_que_el_nativo() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }
    let v = igual_que_el_nativo("mando");
    assert_eq!(v.len(), 2110);
    // El mando 1 digital y el 2 sin conectar en todo el escenario.
    assert!(
        v.iter()
            .filter(|e| e.menu != "-")
            .all(|e| e.mandos.as_ref().unwrap().tipos == 0x30)
    );
    assert_eq!(visitas(&v, "m_ctrl"), 5);
    assert_eq!(visitas(&v, "m_config"), 2);
    // El esquema llega a 3 y el triángulo lo deja en 1; luego, aceptado, queda en 0.
    assert!(v.iter().any(|e| opcion(e, 0x108) == 3));
    assert_eq!(opcion(v.last().unwrap(), 0x108), 0);
    // Elegido el jugador 2, `g_CurPlayer` pasa a 1, pero sin su mando no entra en sus filas.
    let ctrl = cifrado("m_ctrl");
    assert!(
        v.iter()
            .any(|e| e.menu == ctrl && e.control.as_ref().unwrap().jugador == 1)
    );
    assert!(v.iter().all(|e| {
        e.control.as_ref().unwrap().jugador == 0 || e.cursor == cifrado("m_ctrl_i_player_sel")
    }));
    // Con el mando digital no se llega a calibrar ni a la vibración.
    assert!(
        v.iter().all(
            |e| e.cursor != cifrado("m_ctrl_i_calb") && e.cursor != cifrado("m_ctrl_vibration")
        )
    );
    // Lo cambiado con X: la ayuda quitada y la mira rápida puesta; invertir, puesto y quitado.
    let u = v.last().unwrap();
    assert_eq!([0xDC, 0xE0, 0xE8, 0xEC].map(|o| opcion(u, o)), [0, 0, 1, 0]);
    assert!(v.iter().any(|e| opcion(e, 0xDC) == 1));
}

#[test]
fn dos_mandos_y_la_calibracion_igual_que_el_nativo() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }
    let v = igual_que_el_nativo("mando2");
    assert_eq!(v.len(), 2696);
    let m = |e: &EstadoShell| e.mandos.clone().unwrap();
    let c = |e: &EstadoShell| e.control.clone().unwrap();
    // El 1 analógico y el 2 digital; al final el 1 se vuelve digital.
    assert!(v.iter().any(|e| m(e).tipos == 0x01));
    assert_eq!(m(v.last().unwrap()).tipos, 0x00);
    // El jugador 2 en sus filas con su mando: su invertir y su zoom.
    assert!(
        v.iter()
            .any(|e| c(e).jugador == 1 && e.cursor == cifrado("m_ctrl_zoom"))
    );
    assert_eq!(opcion(v.last().unwrap(), 0xF0), 1);
    assert_eq!(opcion(v.last().unwrap(), 0x100), 1);
    assert_eq!(visitas(&v, "m_calib"), 1);
    // Los dos sticks en las posiciones, el bloque de cada uno con la posición del stick, y la salida al volverse
    // digital el mando (`g_CalibLeaving`).
    assert!(v.iter().any(|e| c(e).calib == 0x01));
    assert!(v.iter().any(|e| c(e).calib == 0x11));
    assert!(v.iter().any(|e| c(e).calib & 0x100 != 0));
    let serie = progreso_serie();
    assert!(v.iter().any(|e| c(e).calibracion[..10] != serie[..]));
    assert!(v.iter().any(|e| c(e).calibracion[10..20] != serie[..]));
    // Al salir sola, la calibración del stick vuelve a la de serie.
    assert_eq!(&c(v.last().unwrap()).calibracion[..10], &serie[..]);
}

/// La calibración de serie (`Calib_ResetRange`).
fn progreso_serie() -> [u8; 10] {
    game::shell::progreso::CALIBRACION
}
