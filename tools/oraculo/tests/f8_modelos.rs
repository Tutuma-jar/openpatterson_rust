//! F8: los actores del título (`model.c`, `actor_track.c`, `view.c` y `Menu_LoadActors`/`Menu_DrawActors` de
//! `menu.c`) y la variante del título por `g_TitleCount` (`title_menu.c`, `pad.c`), frente a `nativo_shell`.
//!
//! Cada `shell_X.gt3` de `grabaciones/oraculo` trae, por paso, cuántos `POLY_GT3` dibujó el nativo y su huella
//! (puntos, UV, colores, página y paleta, en el orden de la tabla de ordenación; `oraculo filtrar-modelos`). El port
//! repite los botones del volcado (`shell_X.nativo`) y da los suyos ([`oraculo::modelos::del_port`]). Los volcados
//! traen además `g_TitleCount` y `g_TitleVariant`, que se comparan con [`game::shell::flujo::Shell::cuenta_titulo`] y
//! la variante. `shell_modelos` (desde el arranque: `mtitle2`) y `shell_vuelta_titulo1` (al volver de un nivel con
//! `g_TitleCount` par: `mtitle1`) recorren el cursor del título (las dos luces de las poses), entran y salen de
//! opciones (`ActorTrack_NextKey`) y esperan al vídeo de demostración; las entradas las hace `gen.py` de
//! `oraculo_moh\f8`.
//!
//! El port de 29c6d6f no dibuja ningún triángulo en la shell (no tiene `Pieza::Triangulo`) y arranca siempre con la
//! variante 1 (`Shell::new(menus, 1)`, app/src/shell.rs:66 y oraculo/src/shell.rs:536): en `shell_modelos`, los
//! 2262 pasos con triángulos del nativo (de los 2432; el primero, el 5, con 164) y la variante (2 en el nativo)
//! difieren; en `shell_vuelta_titulo1`, los 2166 pasos con triángulos (el primero, el 2, con 183).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use oraculo::modelos::{comparar, del_port, resumen};
use oraculo::shell::{EstadoShell, leer_nativo, port_con};

fn carpeta() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo")
}

/// La shell del port con el volcado `shell_{nombre}`: con los mismos triángulos en cada paso y, con `estado`, igual en
/// todo al nativo (menús, progreso, la cuenta y la variante del título). Devuelve el volcado y cuántos pasos con
/// triángulos.
fn igual_que_el_nativo(nombre: &str, estado: bool) -> (Vec<EstadoShell>, usize) {
    let c = carpeta();
    let nativo = std::fs::read_to_string(c.join(format!("shell_{nombre}.nativo"))).unwrap();
    let nativo = leer_nativo(&nativo).unwrap();
    let vuelta = std::fs::read_to_string(c.join(format!("shell_{nombre}.vuelta"))).ok();
    let gt3 = std::fs::read_to_string(c.join(format!("shell_{nombre}.gt3"))).unwrap();
    let path = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut disco = disc::open_path(Path::new(&path)).unwrap();
    let mut triangulos = BTreeMap::new();
    let p = port_con(&mut disco, &nativo, vuelta.as_deref(), |s, paso| {
        // El paso `n` del port dibuja lo que el nativo pinta en su paso `n + 1`.
        triangulos.insert(paso + 1, del_port(s));
    })
    .unwrap();
    let inf = oraculo::shell::comparar(&nativo, &p);
    if estado {
        assert_eq!(inf.primera, None, "{}", inf.texto());
    }
    assert!(nativo.iter().all(|e| e.titulo.is_some()));
    let m = comparar(&resumen(&gt3).unwrap(), &triangulos, None);
    assert_eq!(m.primera, None, "{}", m.texto());
    assert_eq!(m.distintos, 0);
    (nativo, m.con_triangulos)
}

#[test]
fn los_actores_de_mtitle2_igual_que_el_nativo() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }
    let (v, pasos) = igual_que_el_nativo("modelos", true);
    assert_eq!(pasos, 2262);
    // Desde el arranque: g_TitleCount de 1 a 2 y mtitle2; luego cada flanco suma uno. Las 13 pulsaciones (izquierda,
    // derecha, X y triángulo) dan 6 cada una: al pulsar y al soltar, en el botón propio del mando 1 y en el común de
    // las dos tablas (`Pad_Update`, pad.c:125-154).
    assert_eq!(v[0].titulo, Some([2, 2]));
    assert!(v.iter().all(|e| e.titulo.unwrap()[1] == 2));
    assert_eq!(v.last().unwrap().titulo.unwrap()[0], 2 + 6 * 13);
}

#[test]
fn los_actores_de_mtitle1_igual_que_el_nativo() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }
    let (v, pasos) = igual_que_el_nativo("vuelta_titulo1", true);
    assert_eq!(pasos, 2166);
    // `cuenta_titulo 0x10` en la vuelta: Shell_Init la deja en 0x11, impar, y monta mtitle1.
    assert_eq!(v[0].titulo, Some([0x11, 1]));
    assert!(v.iter().all(|e| e.titulo.unwrap()[1] == 1));
}

/// Todas las grabaciones de la shell con triángulos (las de las tandas de antes pasan por el título): los mismos que
/// el nativo, paso a paso. El estado no se mira aquí: `shell_guerra` y `shell_nombre` tienen las diferencias
/// declaradas de guardar y cargar sin tarjeta (`replay oraculo` las guarda en su `.estado`).
#[test]
fn todas_las_grabaciones_de_la_shell_con_los_actores_del_nativo() {
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }
    let mut con = 0;
    for e in std::fs::read_dir(carpeta()).unwrap() {
        let p = e.unwrap().path();
        let n = p.file_name().unwrap().to_string_lossy().into_owned();
        if let Some(x) = n
            .strip_prefix("shell_")
            .and_then(|x| x.strip_suffix(".gt3"))
        {
            let (_, pasos) = igual_que_el_nativo(x, false);
            assert!(pasos > 0, "{n}");
            con += 1;
        }
    }
    assert_eq!(con, 16);
}

/// El sonido de las claves (`ActorTrack_Step`, actor_track.c:275-280, con `Screen_PlaySfx` de title_menu.c:69): en
/// `mtitle2`, el actor 1 tiene `sfxId` 2 en la clave 4 y 1 en la 13. Medido con `nativo_shell --presentacion` y la
/// entrada `shell_modelos.entrada`: el nativo enciende una voz en los pasos 204, 594, 1300, 1690 y 2244 con las
/// muestras de los efectos 2, 1, 2, 1 y 2 (las direcciones de la SPU 0x0E7C0 y 0x09030), justo al llegar la pista a
/// esas claves. El port, que presenta en el paso `n + 1` lo del `n`, los pide en los pasos de antes; con el port de
/// antes de F8 no sonaban.
#[test]
fn el_sonido_de_las_claves_igual_que_el_nativo() {
    use game::shell::flujo::Salida;
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let c = carpeta();
    let nativo = std::fs::read_to_string(c.join("shell_modelos.nativo")).unwrap();
    let nativo = leer_nativo(&nativo).unwrap();
    let mut disco = disc::open_path(Path::new(&path)).unwrap();
    let mut llegadas = Vec::new();
    let mut antes = None;
    port_con(&mut disco, &nativo, None, |s, paso| {
        let p = &s.menus.pantallas[s.actual];
        let Some(a) = p.actores.get(1) else {
            antes = None;
            return;
        };
        let k = a.pista.actual;
        let sfx = a.pista.claves[k].sonido;
        if antes != Some(k) && sfx > 0 {
            let suena = s.salidas.iter().any(
                |o| matches!(o, Salida::Sonido { id, tono: 0x10000 } if i32::from(*id) == sfx),
            );
            llegadas.push((paso + 1, sfx, suena));
        }
        antes = Some(k);
    })
    .unwrap();
    assert_eq!(
        llegadas,
        [
            (204, 2, true),
            (594, 1, true),
            (1300, 2, true),
            (1690, 1, true),
            (2244, 2, true)
        ]
    );
}
