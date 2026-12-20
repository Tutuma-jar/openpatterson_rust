//! Tanda F3: el fundido de las voces del jugador al sacar un arma (`Sound_FadeOutObj(obj, 0xA)`, llamado desde
//! `Player_SelectWeapon` en player.c:1859; sound.c:447-459) del port frente al nativo del decomp.
//!
//! Los datos del nativo no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t9`, las
//! partidas a dos de LEVEL2P de T9, con muchos cambios de arma; su `LEEME.md` dice cómo se hacen). De cada grabación
//! se usa el registro de llamadas por paso (`<g>.llamadas.txt`), la traza (`<g>.traza.txt`) y, si están, los vectores
//! de `Sound_FadeOutObj`. Sin la variable o sin el disco (`OPENPATTERSON_DISC`), la prueba se salta con un aviso.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use oraculo::vectores::Vectores;

/// La carpeta de una grabación en `ORACULO_VECTORES`.
fn carpeta(grabacion: &str) -> PathBuf {
    Path::new(&std::env::var_os("ORACULO_VECTORES").unwrap()).join(grabacion)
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

/// Si `ORACULO_VECTORES` es la carpeta de los datos de T9 (con su `t9.txt`) y está el disco: solo entonces se exige un
/// mínimo de comparaciones.
fn con_datos() -> bool {
    std::env::var_os("OPENPATTERSON_DISC").is_some()
        && std::env::var_os("ORACULO_VECTORES")
            .is_some_and(|r| Path::new(&r).join("t9.txt").exists())
}

/// Hasta qué paso (sin él) van juntos el port y el nativo en una grabación (`acuerdo.txt`; sin él, toda).
fn acuerdo(g: &str) -> u32 {
    std::fs::read_to_string(carpeta(g).join("acuerdo.txt"))
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse().ok())
        .unwrap_or(u32::MAX)
}

/// La ranura del arma (`ctl.slot`) y la salud de los dos jugadores en cada paso de la traza del nativo: las del
/// primero como `jugador.ctl.slot` y `jugador.obj.health`, las del segundo en el objeto de `g_pPlayerObj2`.
fn ranuras_traza(texto: &str) -> BTreeMap<u32, [Option<[i64; 2]>; 2]> {
    let mut m = BTreeMap::new();
    oraculo::traza::recorrer(texto, |paso, e| {
        let primero = e
            .numero("jugador.ctl.slot")
            .zip(e.numero("jugador.obj.health"))
            .map(|(a, b)| [a, b]);
        let otro = e.get("g.g_pPlayerObj2").and_then(|h| {
            let n = |c: &str| e.numero(&format!("{h}.{c}"));
            Some([n("ctl.slot")?, n("health")?])
        });
        m.insert(paso, [primero, otro]);
        true
    })
    .unwrap();
    m
}

/// Las veces que corrió `funcion` en cada paso del registro de llamadas del nativo (`N: f=k …`), y el último paso.
fn veces(texto: &str, funcion: &str) -> (BTreeMap<u32, u32>, u32) {
    let mut m = BTreeMap::new();
    let mut ultimo = 0;
    for l in texto.lines() {
        let Some((n, resto)) = l.split_once(':') else {
            continue;
        };
        let Ok(n) = n.trim().parse::<u32>() else {
            continue;
        };
        ultimo = n;
        for t in resto.split_whitespace() {
            if let Some((f, k)) = t.split_once('=')
                && f == funcion
            {
                m.insert(n, k.parse().unwrap());
            }
        }
    }
    (m, ultimo)
}

/// En cada paso el port pide tantos fundidos de voces ([`sim::Mundo::fundidos`]) como `Sound_FadeOutObj` corrieron
/// en el nativo, todos de 10 pasos y de un jugador, y en el nativo cada `Player_SelectWeapon` hace uno. Se compara
/// hasta el paso del acuerdo (`acuerdo.txt`) y mientras los dos jugadores del port tengan la ranura del arma y la
/// salud de la traza del nativo (después la partida ya es otra y cambian de arma en otros pasos); sin traza
/// ni acuerdo, la grabación no se mira. Con los
/// vectores de `Sound_FadeOutObj`, sus `frames` son 10.
#[test]
fn fundido_al_sacar_el_arma() {
    let Some(disco) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let (mut pasos, mut fundidos, mut distintas, mut sin_referencia) = (0u64, 0u64, 0u32, 0u32);
    for g in grabaciones() {
        let Ok(texto) = std::fs::read_to_string(carpeta(&g).join(format!("{g}.llamadas.txt")))
        else {
            continue;
        };
        let (nat, ultimo) = veces(&texto, "Sound_FadeOutObj");
        let (sacar, _) = veces(&texto, "Player_SelectWeapon");
        assert_eq!(
            nat, sacar,
            "{g}: Sound_FadeOutObj frente a Player_SelectWeapon"
        );
        let v = carpeta(&g).join("vectores");
        if v.join("Sound_FadeOutObj.txt").exists() {
            for l in Vectores::de_carpeta(&v, "Sound_FadeOutObj")
                .unwrap()
                .llamadas
            {
                assert_eq!(
                    l.arg("frames").unwrap().valor.numero(),
                    Some(0xA),
                    "{g} paso {}",
                    l.paso
                );
            }
        }
        let p = carpeta(&g).join(format!("{g}.opgrab"));
        let gr = sim::Grabacion::from_bytes(&std::fs::read(&p).unwrap()).unwrap();
        let mut d = disc::open_path(Path::new(&disco)).expect("abrir la imagen");
        let o = &gr.arranque.partida;
        let nivel =
            game::nivel::cargar_con(&mut d, &gr.arranque.nivel, o).expect("cargar el nivel");
        let mut m = game::partida::crear(&nivel, &gr.arranque);
        let esc = game::escenario::escenario(&nivel);
        let hasta = acuerdo(&g).min(ultimo + 1);
        let traza = std::fs::read_to_string(carpeta(&g).join(format!("{g}.traza.txt")))
            .map(|t| ranuras_traza(&t))
            .unwrap_or_default();
        // Sin traza ni acuerdo no se sabe hasta dónde va la partida igual en los dos lados.
        if traza.is_empty() && acuerdo(&g) == u32::MAX {
            sin_referencia += 1;
            continue;
        }
        for (i, c) in gr.comandos.iter().enumerate() {
            m.paso(&esc, c);
            let paso = i as u32 + 1;
            if paso >= hasta {
                break;
            }
            if let Some(nat) = traza.get(&paso) {
                let igual = (0..2).all(|k| {
                    nat[k].is_none_or(|n| {
                        m.jugadores
                            .get(k)
                            .is_some_and(|j| [i64::from(j.armas.ranura), i64::from(j.vida)] == n)
                    })
                });
                if !igual {
                    distintas += 1;
                    break;
                }
            }
            let esperados = nat.get(&paso).copied().unwrap_or(0);
            assert_eq!(
                m.fundidos.len() as u32,
                esperados,
                "{g} paso {paso}: fundidos de voces"
            );
            for f in &m.fundidos {
                assert_eq!(f.pasos, 0xA, "{g} paso {paso}");
                assert!(
                    m.jugadores.iter().any(|j| j.entidad == f.emisor),
                    "{g} paso {paso}: el fundido es de un jugador"
                );
            }
            pasos += 1;
            fundidos += u64::from(esperados);
        }
    }
    eprintln!(
        "fundido_al_sacar_el_arma: {pasos} pasos, {fundidos} fundidos; {distintas} grabaciones acaban antes porque un jugador ya lleva otra ranura u otra salud, {sin_referencia} sin traza ni acuerdo"
    );
    if con_datos() {
        assert!(fundidos > 200, "{fundidos}");
    }
}
