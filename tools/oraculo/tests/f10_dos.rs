//! F10b: las pantallas de dos jugadores de la shell (`play_menu.c`, `uniform_menu.c`, `mult_opt_menu.c`) y el mando 2
//! en el título, la sala de guerra y las misiones, fotograma a fotograma frente a los volcados de `nativo_shell` de
//! `grabaciones/oraculo` (`shell_dos_partida`, `shell_dos_titulo`, `shell_dos_guerra` y `shell_vuelta_dos`); las
//! entradas las hace `gen.py` de `oraculo_moh\f10b`. Los volcados traen lo elegido (`g_MultLimit`, `g_MultWeapons`,
//! `g_MultStage`, los personajes), quién ha fijado el suyo, los uniformes marcados, las imágenes del fondo de `m_play`
//! y `g_MultExitReason`.
//!
//! Con el port de 19c3ee7 (la entrada del título deshabilitada y el mando 2 como el 1): `shell_dos_partida` da 636
//! fotogramas distintos de 1091 desde el 456 (el cursor del título se salta la partida a dos) y acaba lanzando una
//! misión; `shell_dos_titulo`, 25 de 439 desde el 415 (el 2 empieza una partida nueva); `shell_dos_guerra`, 225 de 729
//! desde el 505 (el stick no mueve), y la vuelta de una partida a dos no existe.

use std::path::Path;

use oraculo::shell::{EstadoShell, cifrado, comparar, leer_nativo, port};

/// El volcado `shell_{nombre}`, con todos los campos de dos jugadores e igual en el port; `None` sin el disco.
fn igual_que_el_nativo(nombre: &str) -> Option<Vec<EstadoShell>> {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return None;
    };
    let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let leer = |ext: &str| std::fs::read_to_string(carpeta.join(format!("shell_{nombre}.{ext}")));
    let nativo = leer_nativo(&leer("nativo").unwrap()).unwrap();
    let mut disco = disc::open_path(Path::new(&path)).unwrap();
    let p = port(&mut disco, &nativo, leer("vuelta").ok().as_deref()).unwrap();
    let inf = comparar(&nativo, &p);
    assert_eq!(inf.primera, None, "{}", inf.texto());
    assert!(nativo.iter().all(|e| e.dos.is_some()));
    Some(nativo)
}

/// El campo `k` de [`oraculo::shell::CAMPOS_DOS`].
fn dos(e: &EstadoShell, k: &str) -> u32 {
    let i = oraculo::shell::CAMPOS_DOS.iter().position(|c| *c == k);
    e.dos.unwrap().0[i.unwrap()]
}

/// Las pantallas por las que pasa, sin repetir la misma seguida.
fn recorrido(v: &[EstadoShell]) -> Vec<String> {
    let mut r: Vec<String> = v.iter().map(|e| e.menu.clone()).collect();
    r.dedup();
    r
}

fn cifrados(v: &[&str]) -> Vec<String> {
    v.iter().map(|n| cifrado(n)).collect()
}

/// Los bits del aviso de que falta un mando en `jugar`.
const AVISO: u32 = 0x600;

#[test]
fn la_partida_a_dos_igual_que_el_nativo() {
    let Some(v) = igual_que_el_nativo("dos_partida") else {
        return;
    };
    // Del título al nivel, dos veces por los personajes y otras dos por las opciones.
    assert_eq!(
        recorrido(&v)[3..],
        cifrados(&[
            "m_title",
            "m_play",
            "m_uniform",
            "m_play",
            "m_uniform",
            "m_play",
            "m_multopt",
            "m_play",
            "m_multopt",
            "m_play"
        ])
    );
    assert!(v.last().unwrap().hecho);
    // El aviso, solo sin el mando 2, que se enchufa a mitad.
    let jugar = cifrado("m_play");
    let con_dos = |e: &EstadoShell| e.mandos.as_ref().unwrap().conectados == 0x11;
    let aviso = |dos_mandos: bool| {
        v.iter()
            .filter(|e| e.menu == jugar && con_dos(e) == dos_mandos)
            .map(|e| dos(e, "jugar") & AVISO)
            .collect::<Vec<_>>()
    };
    assert!(aviso(false).contains(&AVISO));
    assert_eq!(aviso(true).last(), Some(&0));
    // Los dos fijan el suyo, a la vez y por separado, y cada opción cambia.
    for f in [0x01, 0x10, 0x11] {
        assert!(v.iter().any(|e| dos(e, "fijados") == f), "{f:#x}");
    }
    for k in ["limite", "armas", "escenario", "personajes"] {
        let primero = dos(&v[0], k);
        assert!(v.iter().any(|e| dos(e, k) != primero), "{k}");
    }
    // Lanzarla apunta la razón de antes.
    assert_eq!(dos(v.last().unwrap(), "razon_dos"), 4);
}

#[test]
fn el_mando_2_en_el_titulo_igual_que_el_nativo() {
    let Some(v) = igual_que_el_nativo("dos_titulo") else {
        return;
    };
    assert_eq!(
        recorrido(&v)[3..],
        cifrados(&[
            "m_title",
            "m_war",
            "m_title",
            "m_play",
            "m_uniform",
            "m_play",
            "m_multopt",
            "m_play",
            "m_title"
        ])
    );
}

#[test]
fn el_mando_2_en_la_guerra_igual_que_el_nativo() {
    let Some(v) = igual_que_el_nativo("dos_guerra") else {
        return;
    };
    // El 2 pulsa X y START en los niveles, pero hasta que no lo hace el 1 no se sale.
    let mision = cifrado("m_mission");
    let ultimo = v.iter().rposition(|e| e.menu == mision).unwrap();
    let niveles = cifrado("m_mission_level_boxes");
    assert!(v[..ultimo].iter().any(|e| {
        e.cursor == niveles && e.mandos.as_ref().unwrap().mando2 & 0x0840 != 0 && e.mando == 0
    }));
    assert_eq!(recorrido(&v).last(), Some(&cifrado("m_brief")));
}

#[test]
fn la_vuelta_de_la_partida_a_dos_igual_que_el_nativo() {
    let Some(v) = igual_que_el_nativo("vuelta_dos") else {
        return;
    };
    // Se empieza en `m_play` con lo elegido, y la misma partida se puede lanzar otra vez.
    assert_eq!(v[0].menu, cifrado("m_play"));
    let elegido = ["limite", "armas", "escenario", "personajes"].map(|k| dos(&v[0], k));
    assert_eq!(elegido, [6, 3, 2, 0x2_0004]);
    assert!(v.last().unwrap().hecho);
}
