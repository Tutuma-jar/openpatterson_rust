//! F7: los esquemas de control 0, 2, 3 y 4 y las opciones del mando (invertir la vista, la ayuda al apuntar, la mira
//! rápida y el zoom) en el nivel, frente al nativo con las mismas opciones en `g_GameOpts` (`nativo_level --esquema
//! --invertir --ayuda --rapida --zoom`; decomp: `PlayerApplyOptions`, player.c:346-377, `CtlLoadScheme`,
//! control.c:351-513).
//!
//! Las grabaciones `grabaciones/oraculo/mando_*` son `apuntar_stick_1_1` (0, 2 y 3), `apuntar_1_1` (4) y
//! `apuntar_level2p_12_1` (3 en LEVEL2P) con otras opciones (`oraculo mando`) y recortadas antes de donde la de base se
//! separa del nativo por otra cosa (un golpe en el paso 402 de 1_1); lo que no cabe en los botones del esquema va como
//! lo dan los botones más parecidos. En todas, ningún campo del jugador (la vista, la mira, su rango, el zoom, la
//! posición…) difiere del nativo, salvo el giro del cuerpo en LEVEL2P desde [`GIRO_LEVEL2P`].
//!
//! El esquema e invertir la vista son de la traducción del mando, fuera de la simulación: la grabación lleva los
//! comandos y el nativo los botones que da el esquema (`oraculo entrada`), así que lo que se prueba es que la tabla del
//! esquema del port es la de `CtlLoadScheme`. El zoom y la mira rápida sí son de la simulación: con las opciones de
//! serie, los mismos comandos difieren del nativo en las grabaciones que los ponen.

use std::path::PathBuf;

use oraculo::comparar::{Informe, comparar};

const GRABACIONES: [&str; 5] = [
    "mando_0_1_1",
    "mando_2_1_1",
    "mando_3_1_1",
    "mando_4_1_1",
    "mando_level2p_12_1",
];

/// La grabación `nombre` frente a su traza del nativo; con `de_serie`, con las opciones del mando de serie.
fn frente_al_nativo(nombre: &str, de_serie: bool) -> Option<Informe> {
    let Some(imagen) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return None;
    };
    let carpeta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let mut g = sim::Grabacion::from_bytes(
        &std::fs::read(carpeta.join(format!("{nombre}.opgrab"))).unwrap(),
    )
    .unwrap();
    if de_serie {
        g.arranque.partida.mandos.clear();
    }
    let nativo = std::fs::read_to_string(carpeta.join(format!("{nombre}.nativo"))).unwrap();
    let mut disco = disc::open_path(std::path::Path::new(&imagen)).unwrap();
    let port = oraculo::correr::port(&mut disco, &g).unwrap();
    Some(comparar(&nativo, &port).unwrap())
}

/// El paso de `mando_level2p_12_1` hasta el que se compara el giro del cuerpo. En él el nativo encuentra bajo la mira
/// al otro jugador, que en el port está en otro sitio desde el paso 104: su stick de lado va en 0x9F, dentro de la zona
/// muerta del original (hasta 0xA6, `CtlAxisRead`) y fuera de la del port (`sim::mando::ZONA_MUERTA`). Con la zona
/// muerta igualada se vuelve a separar en el 177. La traza de LEVEL2P no lleva al jugador 2.
const GIRO_LEVEL2P: u32 = 600;

fn jugador(nombre: &str, inf: &Informe) -> Vec<String> {
    let giro = |k: &str| k.starts_with("jugador.obj.rot.") || k.starts_with("jugador.obj.spin.");
    inf.por_campo
        .iter()
        .filter(|(k, _)| k.starts_with("jugador."))
        .filter(|(k, (d, _))| {
            !(nombre == "mando_level2p_12_1" && giro(k) && d.paso >= GIRO_LEVEL2P)
        })
        .map(|(k, (d, n))| format!("{k}: {d} ({n} pasos)"))
        .collect()
}

#[test]
fn los_esquemas_y_las_opciones_igual_que_el_nativo() {
    for nombre in GRABACIONES {
        let Some(inf) = frente_al_nativo(nombre, false) else {
            return;
        };
        assert!(inf.pasos > 390, "{nombre}: {} pasos", inf.pasos);
        assert_eq!(jugador(nombre, &inf), Vec::<String>::new(), "{nombre}");
    }
}

#[test]
fn con_las_opciones_de_serie_difiere() {
    // Las que ponen el zoom o la mira rápida.
    for nombre in [
        "mando_2_1_1",
        "mando_3_1_1",
        "mando_4_1_1",
        "mando_level2p_12_1",
    ] {
        let Some(inf) = frente_al_nativo(nombre, true) else {
            return;
        };
        assert!(!jugador(nombre, &inf).is_empty(), "{nombre}");
    }
}

#[test]
fn las_opciones_llegan_al_nativo() {
    // Las pide la línea de órdenes del nativo: solo las que no son de serie, y el esquema 5 nunca.
    let carpeta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let g = sim::Grabacion::from_bytes(&std::fs::read(carpeta.join("mando_0_1_1.opgrab")).unwrap())
        .unwrap();
    let o = oraculo::entrada::opciones_nativo(&g).unwrap();
    assert!(o.ends_with(&[
        "--esquema".into(),
        "0".into(),
        "--invertir".into(),
        "1".into(),
        "--ayuda".into(),
        "0".into(),
    ]));
    let mut g = g;
    g.arranque.partida.mandos = vec![sim::OpcionesMando {
        esquema: sim::mando::DIGITAL,
        ..Default::default()
    }];
    assert!(
        !oraculo::entrada::opciones_nativo(&g)
            .unwrap()
            .contains(&"--esquema".to_string())
    );
}
