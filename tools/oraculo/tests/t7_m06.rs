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

// ---------------------------------------------------------------------------------------------------------
// Vectores del nativo.

/// La carpeta de una grabación en `ORACULO_VECTORES`, si están la variable y la carpeta.
fn carpeta(grabacion: &str) -> Option<PathBuf> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return None;
    };
    let c = Path::new(&raiz).join(grabacion);
    c.is_dir().then_some(c)
}

/// Las grabaciones de `ORACULO_VECTORES` (sus subcarpetas), en orden.
fn grabaciones() -> Vec<String> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    let mut v: Vec<String> = std::fs::read_dir(raiz)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Los campos `clave=valor` de una línea.
fn campos(l: &str) -> std::collections::HashMap<&str, &str> {
    l.split_whitespace()
        .skip(1)
        .filter_map(|c| c.split_once('='))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------
// Explosion_Create, Explosion_Update e inl_DistAbs: cuánto daña y cuándo tiembla la cámara.

/// Cada explosión del nativo (`explosiones.txt`, de la traza y los vectores de `Explosion_Create` e `inl_DistAbs`):
/// la traza le quita la pieza de daño (`numParts = 0`) 9 pasos después de nacer, en su 9.ª actualización, y hace
/// temblar la cámara en la primera, la del paso siguiente, con `(3000 − d) >> 4` durante 10 pasos. El port crea la
/// explosión con `Mundo::estallar` (la de un proyectil, como todas las de las grabaciones salvo las de `SpawnEffect`,
/// que se miran solo para la ventana de daño: la del original es la misma, sale del fuego) y la avanza con
/// `Mundo::paso_proyectiles`; el jugador está en planta donde estaba el del nativo respecto de la explosión y lejos
/// en altura, para que no lo dañe. El temblor se compara en los pasos en los que el nativo no hiere al jugador
/// (`Player_OnDamage`, cuyo temblor manda sobre el de la explosión).
#[test]
fn explosion_dano_y_temblor() {
    use sim::fijo::{Angulo, Fx, Vec3Fx};
    let mut vistas = 0;
    let mut temblores = 0;
    for g in grabaciones() {
        let Ok(texto) = std::fs::read_to_string(carpeta(&g).unwrap().join("explosiones.txt"))
        else {
            continue;
        };
        let lineas: Vec<&str> = texto.lines().collect();
        let mut distancias: Vec<std::collections::HashMap<&str, &str>> = lineas
            .iter()
            .filter(|l| l.starts_with("distancia "))
            .map(|l| campos(l))
            .collect();
        // El temblor de la cámara al final de cada paso (las líneas dicen solo lo que cambia).
        let mut temblor: Vec<(u32, i32, i32)> = Vec::new();
        let (mut amp, mut pasos) = (0, 0);
        for l in lineas.iter().filter(|l| l.starts_with("temblor ")) {
            let c = campos(l);
            amp = c["amp"].parse().unwrap_or(amp);
            pasos = c["pasos"].parse().unwrap_or(pasos);
            temblor.push((c["paso"].parse().unwrap(), amp, pasos));
        }
        let temblor_en = |q: u32| {
            temblor
                .iter()
                .rev()
                .find(|t| t.0 <= q)
                .map_or((0, 0), |t| (t.1, t.2))
        };
        for l in lineas.iter().filter(|l| l.starts_with("explosion ")) {
            let c = campos(l);
            let s: u32 = c["paso"].parse().unwrap();
            let spread: i32 = c["spread"].parse().unwrap();
            let sin: u32 = c["sin_piezas"].parse().unwrap();
            let k = distancias
                .iter()
                .position(|d| d["paso"].parse::<u32>().unwrap() == s + 1)
                .unwrap_or_else(|| panic!("{g}: sin inl_DistAbs de la explosión del paso {s}"));
            let d = distancias.remove(k);
            let (dx, dz): (i32, i32) = (d["dx"].parse().unwrap(), d["dz"].parse().unwrap());
            let mut m = sim::Mundo::new(1);
            m.add_jugador(sim::Inicio {
                pos: Vec3Fx::new(Fx::ent(dx), Fx::ent(-20000), Fx::ent(dz)),
                guinada: Angulo(0),
                cabeceo: Angulo(0),
            });
            let esc = sim::Escenario::default();
            let mut con_pieza = 0;
            for q in s..s + 12 {
                m.paso = q;
                if q == s {
                    m.estallar(&esc, Vec3Fx::de_unidades([0, 0, 0]), spread, false);
                }
                m.paso_proyectiles(&esc);
                if m.explosiones[0].con_pieza() {
                    con_pieza += 1;
                }
                let j = &m.jugadores[0];
                let port = (i32::from(j.sacudida), i32::from(j.sacudida_pasos));
                if q == s {
                    assert_eq!(
                        port,
                        (0, 0),
                        "{g} paso {q}: el port tiembla al crear la explosión"
                    );
                } else if q == s + 1 && c["desde"] == "Projectile_Update" && d["herido"] == "0" {
                    assert_eq!(
                        port,
                        temblor_en(q),
                        "{g} paso {q}: temblor de la explosión del paso {s}"
                    );
                    temblores += 1;
                }
            }
            assert_eq!(
                con_pieza,
                sin - s,
                "{g}: pasos con pieza de daño de la explosión del paso {s}"
            );
            vistas += 1;
        }
    }
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!((vistas, temblores), (13, 9));
    }
}
