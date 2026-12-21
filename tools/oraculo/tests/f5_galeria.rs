//! F5: la galería (`gallery_menu.c`) y las diapositivas (`slide_menu.c`) del port, fotograma a fotograma frente al
//! volcado de `nativo_shell` de `grabaciones/oraculo/shell_vuelta_galeria` (la entrada la hace `gen.py` de
//! `oraculo_moh\f5`). Con el port de 9993b3f, sin la galería, 319 de 651 fotogramas distintos desde el 333: el
//! cursor del título saltaba la entrada 5.

use std::path::Path;

use oraculo::shell::{comparar, leer_nativo, port};

#[test]
fn la_galeria_y_las_diapositivas_igual_que_el_nativo() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let nativo = std::fs::read_to_string(carpeta.join("shell_vuelta_galeria.nativo")).unwrap();
    let vuelta = std::fs::read_to_string(carpeta.join("shell_vuelta_galeria.vuelta")).unwrap();
    let nativo = leer_nativo(&nativo).unwrap();
    // El nativo pasa por las series 2, 4, 6, 8 y 9, con las diapositivas de la serie 1 (sin cambiar de serie) y
    // las diez de la 7.
    let series: std::collections::BTreeSet<u32> = nativo
        .iter()
        .filter_map(|e| e.galeria.map(|g| g[0]))
        .collect();
    assert_eq!(
        series.into_iter().collect::<Vec<_>>(),
        [2, 4, 6, 8, 9, 0xFFFF_FFFF]
    );
    assert!(nativo.iter().any(|e| e.galeria == Some([6, 7, 10])));
    assert!(nativo.iter().any(|e| e.galeria == Some([2, 1, 3])));
    let mut disco = disc::open_path(Path::new(&path)).unwrap();
    let p = port(&mut disco, &nativo, Some(&vuelta)).unwrap();
    let inf = comparar(&nativo, &p);
    assert_eq!(inf.fotogramas, 3000);
    assert_eq!(inf.primera, None, "{}", inf.texto());
    assert_eq!(inf.distintos, 0);
}
