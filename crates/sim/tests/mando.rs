//! La inversa del mando sobre las grabaciones del repo: cada comando de cada jugador vuelve exacto
//! de su mando (`sim::mando::pad` → `sim::mando::comando`), o no tiene mando y se dice por qué.
//!
//! Las grabaciones viejas giran con el ratón (el piloto y el generador al azar apuntan con
//! `guinada`/`cabeceo`) y usan acciones de desarrollo: eso no lo da ningún mando de la consola, así
//! que no pasa al nativo. Tampoco andar a ±127 (la cruceta) con triángulo, que con triángulo mira, ni mirar a
//! ±127 sin él: el generador al azar los da, y el stick llega a ±126 (`mando::STICK_MAX`). Los números quedan
//! fijos aquí para que un cambio se vea.

use std::path::Path;

use sim::Grabacion;
use sim::mando::{self, NoCabe};

/// Por grabación: comandos, los que vuelven exactos y los que no caben por el ratón, por acciones
/// sin botón, por la zona muerta y por la combinación de botones.
#[derive(Debug, Default, PartialEq, Eq)]
struct Cuenta {
    comandos: usize,
    exactos: usize,
    raton: usize,
    acciones: usize,
    zona_muerta: usize,
    combinacion: usize,
}

fn contar(g: &Grabacion) -> Cuenta {
    let mut n = Cuenta::default();
    for (i, c) in g.comandos.iter().flat_map(|paso| paso.iter().enumerate()) {
        let cfg = g.arranque.partida.mando(i).config();
        n.comandos += 1;
        match mando::pad(&cfg, c) {
            Ok(p) => {
                assert_eq!(mando::comando(&cfg, &p), *c, "{c:?} → {p:?}");
                n.exactos += 1;
            }
            Err(NoCabe {
                raton,
                acciones,
                zona_muerta,
                combinacion,
                ..
            }) => {
                n.raton += usize::from(raton);
                n.acciones += usize::from(acciones != 0);
                n.zona_muerta += usize::from(zona_muerta);
                n.combinacion += usize::from(combinacion);
                // Lo que sí cabe vuelve: el mando aproximado da el comando sin lo que no cabe.
                let p = mando::pad_aproximado(&cfg, c);
                let d = mando::comando(&cfg, &p);
                assert_eq!(d.guinada, 0);
                if !combinacion {
                    assert_eq!(d.acciones, c.acciones & d.acciones, "{c:?}");
                }
            }
        }
    }
    n
}

#[test]
fn las_grabaciones_del_repo_y_su_mando() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones");
    let mut nombres: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "opgrab"))
        .collect();
    nombres.sort();
    assert_eq!(nombres.len(), 20);
    let mut tabla = String::new();
    for p in &nombres {
        let g = Grabacion::from_bytes(&std::fs::read(p).unwrap()).unwrap();
        let n = contar(&g);
        tabla += &format!(
            "{} {} {} {} {} {} {}\n",
            p.file_stem().unwrap().to_string_lossy(),
            n.comandos,
            n.exactos,
            n.raton,
            n.acciones,
            n.zona_muerta,
            n.combinacion
        );
    }
    println!("{tabla}");
    assert_eq!(tabla, ESPERADO);
}

/// grabación, comandos, exactos, ratón, acciones sin botón, zona muerta, combinación.
const ESPERADO: &str = "\
combate_1_1 1800 0 1800 90 200 520
combate_1_3 1800 0 1800 121 338 198
combate_dos_jugadores_1_1 3600 0 3600 129 817 989
dos_jugadores_1_1 1800 0 1800 83 360 452
escalera_1_2_0 231 230 0 1 0 0
escalera_1_2_1 231 230 0 1 0 0
escalera_1_3_0 231 230 0 1 0 0
paseo_1_1 900 0 900 42 87 136
paseo_1_2 900 0 900 42 87 136
paseo_1_3 900 0 900 42 87 136
piloto_1_1 5400 2904 2496 0 0 0
piloto_1_2 5400 3796 1604 0 0 0
piloto_1_3 5400 1854 3546 0 0 0
piloto_2_1 5400 5330 70 0 0 0
piloto_3_1 5400 3988 1412 0 0 0
piloto_4_1 5400 2135 3265 0 0 0
piloto_5_1 5400 3203 2197 0 0 0
piloto_7_1 5400 2341 3059 0 0 0
piloto_9_1 5400 3693 1707 0 0 0
piloto_dos_jugadores_1_1 7200 1767 5433 170 807 804
";
