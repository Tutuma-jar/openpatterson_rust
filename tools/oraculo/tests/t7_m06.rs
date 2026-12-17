//! Tanda T7 (M06): los efectos (`explosion.c`, `particles.c`, `debris.c`), el sonido (`sound.c`,
//! `delayed_sound.c`), los textos (`text.c`) y el indicador de golpes (`hit_indicator.c`) del port frente al nativo
//! del decomp (`tools/nativo`).
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t7`, una
//! subcarpeta por grabación con los `<función>.txt` y la traza del nativo; su `LEEME.md` dice cómo se hacen). Sin la
//! variable o sin el disco (`OPENPATTERSON_DISC`), las pruebas se saltan con un aviso. Las que solo usan lo que hay
//! en `grabaciones/oraculo` (números del nativo) necesitan solo el disco.
//!
//! Cada prueba llama a la función del port que usa el juego con los datos del nativo antes de la llamada y compara
//! lo que devuelve o deja con lo del nativo después.

use std::path::{Path, PathBuf};

use oraculo::presentacion;

// ---------------------------------------------------------------------------------------------------------
// Disco y grabaciones.

/// El disco, si está (`OPENPATTERSON_DISC`).
fn disco() -> Option<disc::Disc<std::io::BufReader<std::fs::File>>> {
    let Some(p) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return None;
    };
    Some(disc::open_path(Path::new(&p)).expect("abrir la imagen"))
}

/// Un archivo de `grabaciones/oraculo`.
fn oraculo(nombre: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../grabaciones/oraculo")
        .join(nombre)
}

// ---------------------------------------------------------------------------------------------------------
// Nota (b) de T7: el sonido del «paso 3».

/// N3 vio en 1_1, 4_1, 5_1 y 7_1 un sonido en el paso 3 del nativo (banco 2, muestra 1, volumen 0x20000, tono
/// 0x7FFF: la recarga sola del jugador, `Player_Reload`) que el port no pedía. Es el comparador: tras la carga, el
/// nativo pasa de `g_TickCount` 1 a 3 y en ese fotograma corre dos pasos de lógica (`Obj_UpdateAll` dos veces), y el
/// port recarga en el segundo de los dos (su paso 2), que el comparador no miraba. Con los dos pasos del port juntos,
/// los diez primeros pasos de las cuatro grabaciones piden lo mismo.
#[test]
fn recarga_del_principio() {
    let Some(mut d) = disco() else {
        return;
    };
    const PASOS: u32 = 10;
    for g in ["nivel_1_1", "nivel_4_1", "nivel_5_1", "nivel_7_1"] {
        let texto = std::fs::read_to_string(oraculo(&format!("{g}.presentacion"))).unwrap();
        let nativo: Vec<_> = presentacion::leer(&texto)
            .unwrap()
            .into_iter()
            .filter(|p| p.paso <= PASOS)
            .collect();
        let mut gr =
            sim::Grabacion::from_bytes(&std::fs::read(oraculo(&format!("{g}.opgrab"))).unwrap())
                .unwrap();
        gr.comandos.truncate(PASOS as usize);
        let port = presentacion::port(&mut d, &gr).unwrap();
        let inf = presentacion::comparar(&nativo, &port);
        // La recarga, en el paso 3 del nativo y en el 2 del port.
        let recarga = |s: &presentacion::SonidoP| {
            (s.banco, s.muestra, s.vol, s.tono) == (2, 1, 0x2_0000, 0x7FFF)
        };
        assert!(
            nativo
                .iter()
                .any(|p| p.paso == 3 && p.sonidos.iter().any(recarga)),
            "{g}: el nativo no recarga en el paso 3"
        );
        assert!(
            port[1].iter().any(recarga),
            "{g}: el port no recarga en el paso 2"
        );
        assert!(
            inf.primera.is_none(),
            "{g}: {}",
            inf.texto().lines().take(4).collect::<Vec<_>>().join(" | ")
        );
        eprintln!("{g}: {} pasos con los mismos sonidos", inf.iguales);
    }
}
