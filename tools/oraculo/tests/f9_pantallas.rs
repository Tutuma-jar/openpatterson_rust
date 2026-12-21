//! F9: la cifra suelta de la evaluación de fin de misión (`m_pmeval`) frente a `nativo_shell`.
//!
//! `PmEvalMenu_OnEnter` (pm_eval_menu.c:68-90) no oculta `m_pmeval_dummy_numbers`: es el primer elemento, el
//! elegido (`MenuItem_New`, menu.c), y con el estilo 8 (`MenuItem_DrawStyle8`, menu_draw.c:148-166) se dibuja su
//! opción actual, el «0» (`mpmeval\0.tim`, en (16, 99)), además de los 15 números que monta con él
//! (`PmEval_BuildNumber`).
//!
//! `shell_pmeval` vuelve de 1_1 ganado (`shell_pmeval.vuelta`, `nativo_shell --vuelta … --pasos 40 --presentacion`,
//! en `oraculo_moh\f9`) y se queda en `m_pmeval` sin tocar nada. `shell_pmeval.ot` trae, por paso, el resumen de
//! cada tabla de ordenación que dibujó el nativo. Pasado el fundido solo hay `POLY_FT4`: uno por imagen de la
//! pantalla y por cifra de los números, 33 en total. El port de e822c31 ocultaba las cifras y dibujaba 32.

use std::path::{Path, PathBuf};

use oraculo::shell::{comparar, leer_nativo, port_con};

fn carpeta() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo")
}

/// Por paso, los `POLY_FT4` de la última tabla del nativo, si esa tabla no trae nada más (sin el fundido).
fn ft4_del_nativo(texto: &str) -> std::collections::BTreeMap<u32, usize> {
    let mut m = std::collections::BTreeMap::new();
    let mut paso = 0;
    for l in texto.lines() {
        if let Some(p) = l.strip_prefix("@ ") {
            paso = p.trim().parse().unwrap();
        } else if let Some(r) = l.strip_prefix("ot ") {
            let mut partes = r.split_whitespace();
            let n: usize = partes.next().unwrap()["n=".len()..].parse().unwrap();
            let ft4 = partes
                .find_map(|c| c.strip_prefix("FT4:"))
                .map_or(0, |c| c.parse().unwrap());
            if ft4 == n {
                m.insert(paso, n);
            } else {
                m.remove(&paso);
            }
        }
    }
    m
}

#[test]
fn la_cifra_suelta_de_m_pmeval_igual_que_el_nativo() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let c = carpeta();
    let nativo = std::fs::read_to_string(c.join("shell_pmeval.nativo")).unwrap();
    let nativo = leer_nativo(&nativo).unwrap();
    let vuelta = std::fs::read_to_string(c.join("shell_pmeval.vuelta")).unwrap();
    let ot = ft4_del_nativo(&std::fs::read_to_string(c.join("shell_pmeval.ot")).unwrap());
    let mut disco = disc::open_path(Path::new(&path)).unwrap();
    let mut imagenes = std::collections::BTreeMap::new();
    let mut cifra = std::collections::BTreeMap::new();
    let p = port_con(&mut disco, &nativo, Some(&vuelta), |s, paso| {
        let v: Vec<_> = s
            .dibujos
            .iter()
            .filter_map(|d| match d {
                game::shell::dibujo::Pieza::Imagen(d) => Some(d),
                _ => None,
            })
            .collect();
        // El paso `n` del port dibuja lo que el nativo pinta en su paso `n + 1`.
        imagenes.insert(paso + 1, v.len());
        cifra.insert(
            paso + 1,
            v.iter()
                .any(|d| d.nombre == r"mpmeval\0.tim" && (d.x, d.y) == (16, 99)),
        );
    })
    .unwrap();
    let inf = comparar(&nativo, &p);
    assert_eq!(inf.primera, None, "{}", inf.texto());
    assert!(nativo.iter().all(|e| e.menu == nativo[0].menu));
    // Los pasos sin fundido en los dos lados.
    let pasos: Vec<_> = ot
        .iter()
        .filter(|(p, _)| imagenes.contains_key(p))
        .collect();
    assert!(pasos.len() >= 20, "{} pasos comparables", pasos.len());
    for (paso, &n) in pasos {
        assert_eq!(n, 33, "paso {paso}: el nativo dibuja {n} POLY_FT4");
        assert_eq!(imagenes[paso], n, "paso {paso}: imágenes del port");
        assert!(
            cifra[paso],
            "paso {paso}: el port no dibuja el «0» en (16, 99)"
        );
    }
}
