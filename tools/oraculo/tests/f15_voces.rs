//! Tanda F15: el orden en que cada jugador pide sus sonidos (`Sound_Play`) y apaga sus voces (`Sound_FadeOutObj`) en
//! cada paso, del port frente al nativo del decomp. De ese orden depende qué se oye al sacar un arma: lo de antes del
//! apagado se calla en 10 pasos y lo de después (sacarla y recargarla) suena entero.
//!
//! Los datos del nativo no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\f15\vectores_f15`,
//! que hace `f15\correr.sh`): de cada grabación, `<g>.opgrab` y `voces.txt`, las líneas `voces` de su presentación
//! (`tools/nativo/FORMATO.md`); y, si está, `acuerdo.txt`: el paso (sin él) hasta el que van juntos y por qué no
//! siguen. Sin la variable o sin el disco (`OPENPATTERSON_DISC`), se salta con un aviso.

use std::collections::BTreeMap;
use std::path::Path;

/// Lo que pide un jugador: banco y muestra de un sonido, o los pasos en que se apagan sus voces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pide {
    Suena(i32, i32),
    Apaga(i32),
}

/// Lo que pide cada jugador (0 o 1) en cada paso, en orden.
type Pasos = BTreeMap<u32, [Vec<Pide>; 2]>;

fn nativo(texto: &str) -> Pasos {
    let (mut m, mut paso) = (Pasos::new(), 0);
    for l in texto.lines() {
        if let Some(p) = l.strip_prefix("@ ") {
            paso = p.trim().parse().unwrap();
            m.insert(paso, Default::default());
        } else if let Some(r) = l.strip_prefix("voces ") {
            let n = |k: &str| {
                r.split_whitespace()
                    .find_map(|c| c.strip_prefix(k)?.strip_prefix('=')?.parse::<i32>().ok())
            };
            let pide = match n("apaga") {
                Some(p) => Pide::Apaga(p),
                None => Pide::Suena(n("banco").unwrap(), n("muestra").unwrap()),
            };
            // El trueno suena desde el jugador, pero en el port lo pone la aplicación.
            if pide == Pide::Suena(0, sim::sonido::snd0::TRUENO.into()) {
                continue;
            }
            m.get_mut(&paso).unwrap()[n("jugador").unwrap() as usize - 1].push(pide);
        }
    }
    m
}

/// Lo que piden los jugadores de `m` en el paso que acaba de dar.
fn port(m: &sim::Mundo) -> [Vec<Pide>; 2] {
    let mut v: [Vec<Pide>; 2] = Default::default();
    for (j, v) in m.jugadores.iter().zip(&mut v) {
        for k in 0..=m.sonidos.len() {
            let apaga = |f: &&sim::sonido::Fundido| f.antes == k && f.emisor == j.entidad;
            v.extend(
                m.fundidos
                    .iter()
                    .filter(apaga)
                    .map(|f| Pide::Apaga(f.pasos.into())),
            );
            if let Some(s) = m.sonidos.get(k).filter(|s| s.emisor == Some(j.entidad)) {
                v.push(Pide::Suena(s.banco.into(), s.muestra.into()));
            }
        }
    }
    v
}

/// Lo que pide un jugador, sin el orden de los sonidos que van entre dos apagados. Solo para el paso 1: lo que se recoge
/// al aparecer encima suena después de sacar el arma en los dos, pero el port lo toca en otro orden.
fn sin_orden(v: &[Pide]) -> Vec<Pide> {
    let mut v = v.to_vec();
    for t in v.split_mut(|p| matches!(p, Pide::Apaga(_))) {
        t.sort_by_key(|p| match p {
            Pide::Suena(b, m) => (*b, *m),
            Pide::Apaga(_) => (0, 0),
        });
    }
    v
}

#[test]
fn cada_jugador_pide_sus_voces_en_el_mismo_orden() {
    let (Some(raiz), Some(imagen)) = (
        std::env::var_os("ORACULO_VECTORES"),
        std::env::var_os("OPENPATTERSON_DISC"),
    ) else {
        eprintln!("prueba saltada: faltan ORACULO_VECTORES u OPENPATTERSON_DISC");
        return;
    };
    let raiz = Path::new(&raiz);
    let mut nombres: Vec<String> = std::fs::read_dir(raiz)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|g| raiz.join(g).join("voces.txt").exists())
        .collect();
    nombres.sort();
    let mut disco = disc::open_path(Path::new(&imagen)).unwrap();
    let (mut mal, mut recargas) = (Vec::new(), 0);
    for g in &nombres {
        let nat = nativo(&std::fs::read_to_string(raiz.join(g).join("voces.txt")).unwrap());
        let gr = std::fs::read(raiz.join(g).join(format!("{g}.opgrab"))).unwrap();
        let gr = sim::Grabacion::from_bytes(&gr).unwrap();
        let o = &gr.arranque.partida;
        let mut nivel = game::nivel::cargar_con(&mut disco, &gr.arranque.nivel, o).unwrap();
        let mut mundo = game::partida::crear(&nivel, &gr.arranque);
        let mut esc = game::escenario::escenario(&nivel);
        let acuerdo = std::fs::read_to_string(raiz.join(g).join("acuerdo.txt"))
            .ok()
            .and_then(|t| t.split_whitespace().next()?.parse().ok())
            .unwrap_or(u32::MAX);
        // El nativo salta del paso 1 al 3: ese bloque reúne el 2 y el 3 del port.
        let mut junto: [Vec<Pide>; 2] = Default::default();
        let (mut iguales, mut cambios) = (0, 0);
        for (i, c) in gr.comandos.iter().enumerate() {
            let paso = i as u32 + 1;
            if paso >= acuerdo {
                break;
            }
            mundo.paso(&esc, c);
            for (j, v) in junto.iter_mut().zip(port(&mundo)) {
                j.extend(v);
            }
            game::partida::seguir(&mut disco, &gr.arranque, &mut nivel, &mut esc, &mut mundo)
                .unwrap();
            let Some(n) = nat.get(&paso) else { continue };
            let p = std::mem::take(&mut junto);
            let casan = *n == p
                || (paso == 1
                    && n.each_ref().map(|v| sin_orden(v)) == p.each_ref().map(|v| sin_orden(v)));
            if !casan {
                mal.push(format!("{g} paso {paso}: nativo {n:?}, port {p:?}"));
                break;
            }
            iguales += 1;
            for v in n {
                if let Some(k) = v.iter().rposition(|x| matches!(x, Pide::Apaga(_))) {
                    cambios += 1;
                    recargas += usize::from(v.len() > k + 2);
                }
            }
        }
        println!("{g}: {iguales} pasos iguales, {cambios} con un arma que se saca");
    }
    assert!(mal.is_empty(), "{}", mal.join("\n"));
    if raiz.join("f15.txt").exists() {
        assert!(recargas > 0, "ninguna grabación recarga al sacar");
    }
    println!("{recargas} veces se pide algo más después de la de sacar en el mismo paso");
}
