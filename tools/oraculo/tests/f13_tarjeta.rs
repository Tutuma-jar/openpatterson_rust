//! F13: las pantallas de guardar y de cargar (`save_menu.c`, `load_menu.c`) del port, fotograma a fotograma frente a
//! los volcados de `nativo_shell` con la tarjeta en memoria (`tools/nativo/src/shell_sdk.rs`). `shell_tarjeta` guarda
//! tres partidas, sustituye una (primero que no), carga una línea libre, una lectura que falla y otra bien, y acaba con
//! una escritura que falla; `shell_vuelta_tarjeta` guarda desde el fin de misión, que vuelve solo. Las entradas las
//! hace `gen.py` de `oraculo_moh\f13`. Los volcados traen el paso, el mensaje, las esperas y las quince líneas
//! (`CAMPOS_TARJETA`), y lo que está oculto y deshabilitado (`CAMPOS_VISIBLE`).
//!
//! Con el port de 2ec4c77, `shell_tarjeta` difería desde que se entra en guardar: no había lista ni pasos.

use std::collections::BTreeSet;
use std::path::Path;

use oraculo::shell::{EstadoShell, cifrado, comparar, leer_nativo, port};

/// Exige que el port sea igual que el nativo en todos los fotogramas; devuelve los del nativo.
fn igual_que_el_nativo(nombre: &str) -> Option<Vec<EstadoShell>> {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return None;
    };
    let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let nativo = std::fs::read_to_string(carpeta.join(format!("shell_{nombre}.nativo"))).unwrap();
    let nativo = leer_nativo(&nativo).unwrap();
    let vuelta = std::fs::read_to_string(carpeta.join(format!("shell_{nombre}.vuelta"))).ok();
    let mut disco = disc::open_path(Path::new(&path)).unwrap();
    let p = port(&mut disco, &nativo, vuelta.as_deref()).unwrap();
    // El port se para en el fotograma en que se lanza un nivel; el volcado trae uno más.
    let lanza = p.last().is_some_and(|e| e.hecho);
    assert_eq!(p.len() + usize::from(lanza), nativo.len(), "{nombre}");
    let inf = comparar(&nativo, &p);
    assert_eq!(inf.primera, None, "{}", inf.texto());
    assert_eq!(inf.distintos, 0);
    Some(nativo)
}

/// Los pasos y los mensajes por los que pasa una pantalla, y las listas distintas que enseña.
fn recorrido(v: &[EstadoShell], menu: &str) -> (BTreeSet<u32>, BTreeSet<i32>, usize) {
    let menu = cifrado(menu);
    let t: Vec<[u32; 6]> = v
        .iter()
        .filter(|e| e.menu == menu)
        .map(|e| e.tarjeta.expect("los campos de la tarjeta").0)
        .collect();
    let listas: BTreeSet<u32> = t.iter().filter(|t| t[2] == 1).map(|t| t[5]).collect();
    (
        t.iter().map(|t| t[0]).collect(),
        t.iter().map(|t| t[1] as i32).collect(),
        listas.len(),
    )
}

#[test]
fn guardar_y_cargar_igual_que_el_nativo() {
    let Some(v) = igual_que_el_nativo("tarjeta") else {
        return;
    };
    assert_eq!(v.len(), 3808);
    // Guardar: todos los pasos y los mensajes que no son de una tarjeta que falta o está mal; la lista, vacía y con
    // una, dos y tres partidas.
    assert_eq!(
        recorrido(&v, "m_save"),
        (
            BTreeSet::from([0, 1, 4, 5, 8, 9]),
            BTreeSet::from([-1, 0, 2, 4, 5, 8, 10]),
            4
        )
    );
    // Cargar: de comprobar a cargada, y el fallo.
    assert_eq!(
        recorrido(&v, "m_load"),
        (
            BTreeSet::from([0, 1, 4, 8, 10]),
            BTreeSet::from([-1, 0, 2, 3, 4, 6]),
            1
        )
    );
}

#[test]
fn guardar_tras_una_mision_igual_que_el_nativo() {
    let Some(v) = igual_que_el_nativo("vuelta_tarjeta") else {
        return;
    };
    assert_eq!(v.len(), 1604);
    let (_, mensajes, _) = recorrido(&v, "m_save");
    assert_eq!(mensajes, BTreeSet::from([-1, 0, 2, 4, 5]));
    // Vuelve al fin de misión sin tocar el mando.
    let (guardar, fin) = (cifrado("m_save"), cifrado("m_postmis"));
    assert!(
        v.windows(2)
            .any(|w| w[0].menu == guardar && w[1].menu == fin && w[0].mando == 0)
    );
}

/// Todas las pantallas de la shell enseñan y ocultan lo mismo que el nativo en cada fotograma: los volcados de
/// `shell_*` traen lo oculto y lo deshabilitado de la pantalla (`CAMPOS_VISIBLE`), y entre todos pasan por todas las
/// que se alcanzan (faltan `m_video`, que el original oculta en las opciones, y `m_dev`, a la que no se llega).
#[test]
fn todas_las_pantallas_se_ven_como_en_el_nativo() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }
    let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let mut vistas = BTreeSet::new();
    for e in std::fs::read_dir(carpeta).unwrap() {
        let n = e.unwrap().file_name().to_string_lossy().into_owned();
        let Some(n) = n
            .strip_prefix("shell_")
            .and_then(|n| n.strip_suffix(".nativo"))
        else {
            continue;
        };
        let v = igual_que_el_nativo(n).unwrap();
        assert!(v.iter().all(|e| e.visible.is_some()), "{n}");
        vistas.extend(v.into_iter().map(|e| e.menu));
    }
    for m in [
        "m_title",
        "m_war",
        "m_mission",
        "m_brief",
        "m_save",
        "m_load",
        "m_pname",
        "m_commend",
        "m_medals",
        "m_eval",
        "m_pmeval",
        "m_postmis",
        "m_option",
        "m_audio",
        "m_ctrl",
        "m_config",
        "m_calib",
        "m_secret",
        "m_enigma",
        "m_dwiemp",
        "m_gallery",
        "m_slide",
        "m_play",
        "m_multopt",
        "m_uniform",
    ] {
        assert!(vistas.contains(&cifrado(m)), "{m}");
    }
}
