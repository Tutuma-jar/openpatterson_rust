//! Tanda T9 (M08 y M09): la partida a dos de LEVEL2P (`src/level2p/*.c` y lo de `src/level` que corre en ella) del
//! port frente al nativo del decomp (`tools/nativo`, `nativo_level2p`).
//!
//! Los datos del nativo no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t9`, una
//! subcarpeta por grabación con su `.opgrab`, los `vectores/<función>.txt` y la traza del nativo; su `LEEME.md` dice
//! cómo se hacen). Sin la variable o sin el disco (`OPENPATTERSON_DISC`), las pruebas se saltan con un aviso.
//!
//! Cada prueba llama a la función del port que usa el juego con los datos del nativo antes de la llamada y compara
//! lo que devuelve o deja con lo del nativo después. El estado del port sale del juego (`game::partida::crear` con el
//! arranque de la grabación); de los vectores se toman solo las entradas de cada llamada.

use std::path::{Path, PathBuf};

use oraculo::vectores::{Llamada, Vectores};

// ---------------------------------------------------------------------------------------------------------
// Datos del nativo.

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
/// mínimo de comparaciones (con la carpeta de otra tanda las pruebas no encuentran nada y no fallan).
fn con_datos() -> bool {
    std::env::var_os("OPENPATTERSON_DISC").is_some()
        && std::env::var_os("ORACULO_VECTORES")
            .is_some_and(|r| Path::new(&r).join("t9.txt").exists())
}

/// Las llamadas de una función en la carpeta de una grabación (vacío si no hay archivo).
fn llamadas(g: &str, funcion: &str) -> Vec<Llamada> {
    let c = carpeta(g).join("vectores");
    if !c.join(format!("{funcion}.txt")).exists() {
        return Vec::new();
    }
    Vectores::de_carpeta(&c, funcion).unwrap().llamadas
}

/// Un campo numérico después de la llamada (el de antes si no cambió).
fn despues(l: &Llamada, campo: &str) -> i64 {
    let (a, c) = campo.split_once('.').unwrap();
    l.campos_despues(a)
        .get(c)
        .unwrap_or_else(|e| panic!("paso {}: {e}", l.paso))
}

/// Un campo numérico antes de la llamada.
fn antes(l: &Llamada, campo: &str) -> i64 {
    let (a, c) = campo.split_once('.').unwrap();
    l.campos_antes(a)
        .get(c)
        .unwrap_or_else(|e| panic!("paso {}: {e}", l.paso))
}

/// Un número de un argumento.
fn num(l: &Llamada, arg: &str) -> i64 {
    l.arg(arg).unwrap().valor.numero().unwrap()
}

/// La palabra que dejó la llamada en la dirección `base + off` de un argumento puntero (`ram:XXXXXXXX`).
fn mem_en(l: &Llamada, arg: &str, off: u32) -> Option<i64> {
    let oraculo::vectores::Valor::Puntero(t) = &l.arg(arg)?.valor else {
        return None;
    };
    let base = u32::from_str_radix(t.strip_prefix("ram:")?, 16).ok()?;
    let nombre = format!("ram:{:08X}", base + off);
    l.mem
        .iter()
        .find(|m| m.nombre.split(" (").next() == Some(nombre.as_str()))?
        .despues
        .numero()
}

/// La grabación del port de una carpeta (`<carpeta>/<carpeta>.opgrab`).
fn grabacion(g: &str) -> sim::Grabacion {
    let p = carpeta(g).join(format!("{g}.opgrab"));
    sim::Grabacion::from_bytes(
        &std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// El nivel, el escenario y el mundo recién creado del arranque de una grabación, como los hace el juego
/// (`oraculo::correr::port`). None sin disco.
fn partida(g: &str) -> Option<(game::nivel::Nivel, sim::escenario::Escenario, sim::Mundo)> {
    let p = std::env::var_os("OPENPATTERSON_DISC")?;
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let gr = grabacion(g);
    let o = &gr.arranque.partida;
    let nivel = game::nivel::cargar_con(&mut d, &gr.arranque.nivel, o.armas, o.personajes)
        .expect("cargar el nivel");
    let mundo = game::partida::crear(&nivel, &gr.arranque);
    let esc = game::escenario::escenario(&nivel);
    Some((nivel, esc, mundo))
}

/// El jugador del objeto `obj[H]` de un argumento: el 0 es `g_pPlayerObj` (el primero que se crea) y el 1 el otro.
fn jugador_de(l: &Llamada, arg: &str, primero: &str) -> usize {
    let oraculo::vectores::Valor::Puntero(t) = &l.arg(arg).unwrap().valor else {
        panic!("{arg} no es un objeto");
    };
    usize::from(t != primero)
}

/// El handle (`obj[H]`) del jugador 0 en una grabación: el del primer `Player_Init`.
fn primer_jugador(g: &str) -> String {
    let l = llamadas(g, "Player_Init");
    let oraculo::vectores::Valor::Puntero(t) = &l[0].arg("obj").unwrap().valor else {
        panic!("Player_Init sin objeto");
    };
    t.clone()
}

// ---------------------------------------------------------------------------------------------------------
// A1. La salud de la partida (`Player_Init`, `Powerup_InitHealth`).

/// `Player_Init` (player.c:1871): cada jugador empieza con salud y salud llena 0x200000 (32). El port: los jugadores
/// del mundo que crea el juego con el arranque de la grabación ([`sim::Mundo::add_jugador`] con
/// [`sim::jugador::Jugador::reglas_partida`] en un mapa de partida).
#[test]
fn player_init() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_Init");
        if ls.is_empty() {
            continue;
        }
        let Some((_, _, m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let j = &m.jugadores[jugador_de(l, "obj", &p0)];
            assert_eq!(
                (j.vida, j.vida_max),
                (
                    despues(l, "obj.health") as i32,
                    despues(l, "obj.maxHealth") as i32
                ),
                "{g} llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("player_init: {n} llamadas");
    if con_datos() {
        assert!(n >= 18, "{n}");
    }
}

/// `Powerup_InitHealth` (powerup.c:500): la salud que da un recogible de salud de la partida es `0x200000 >> (8 −
/// param)` de su clase (`g_PickupKinds[pickup->index]`, en `u.health`, 0x24 desde el `PickupCtl`). El port: el efecto
/// de la clase `index` de las del escenario (`game::escenario::recogibles_partida`).
#[test]
fn powerup_init_health() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_InitHealth");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, _)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        for l in &ls {
            let k = antes(l, "pickup.index") as usize;
            let salud = mem_en(l, "pickup", 0x24).expect("u.health") as i32;
            assert_eq!(
                esc.recogibles[k].efecto,
                sim::recogible::Efecto::Salud(salud),
                "{g} llamada {} (clase {k})",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("powerup_init_health: {n} llamadas");
    if con_datos() {
        assert!(n >= 30, "{n}");
    }
}

/// Los `Powerup_Init*` de los potenciadores (powerup.c:530-650): cada uno pone lo que dura (`u.fx.time`: 0x4B0, 0x708
/// o 0x258) y los que lo llevan, su parámetro de la tabla de clases (`u.fx.param`). El port: el efecto de la clase
/// del recogible (`pickup.index`) en el escenario del juego, [`sim::partida::Poder`] con su
/// [`sim::partida::Poder::duracion`] y su parámetro, y que sea el potenciador de esa función. Los del cambio de
/// munición y de lo que suelta un jugador (`Powerup_InitSwapAmmo`, `Powerup_InitDrop`) no tienen argumentos ni
/// escriben nada: el cambio de munición no dura en el port.
#[test]
fn powerup_init_potenciadores() {
    use sim::partida::Poder;
    use sim::recogible::Efecto;
    let funciones = [
        ("Powerup_InitFireRate", Some(Poder::Cadencia)),
        ("Powerup_InitAchilles", Some(Poder::Aquiles)),
        ("Powerup_InitRicochet", Some(Poder::Rebote)),
        ("Powerup_InitDamageUp", Some(Poder::MasDano)),
        ("Powerup_InitDamageDown", Some(Poder::MenosDano)),
        ("Powerup_InitAir", Some(Poder::Aire)),
        ("Powerup_InitSwapAmmo", Some(Poder::CambioMunicion)),
        ("Powerup_InitFreeze", Some(Poder::Parado)),
        ("Powerup_InitSlow", Some(Poder::Lento)),
        ("Powerup_InitReverse", Some(Poder::Reves)),
        ("Powerup_InitRandom", Some(Poder::Azar)),
        ("Powerup_InitForce", Some(Poder::Empuje)),
        ("Powerup_InitBlink", Some(Poder::Transporte)),
        ("Powerup_InitDrop", None),
    ];
    let mut n = 0;
    let mut vistas = std::collections::BTreeSet::new();
    for g in grabaciones() {
        let mut esc = None;
        for (f, poder) in funciones {
            let ls = llamadas(&g, f);
            if ls.is_empty() {
                continue;
            }
            if esc.is_none() {
                let Some((_, e, _)) = partida(&g) else {
                    eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
                    return;
                };
                esc = Some(e);
            }
            let esc = esc.as_ref().unwrap();
            for l in &ls {
                if l.args.is_empty() {
                    // `Powerup_InitSwapAmmo` y `Powerup_InitDrop`, vacías.
                    assert!(l.mem.is_empty(), "{g} {f} llamada {}: escribe {:?}", l.n, l.mem);
                    if let Some(p) = poder {
                        assert_eq!(p.duracion(), 0, "{g} {f}: lo que dura");
                    }
                    vistas.insert(f);
                    n += 1;
                    continue;
                }
                let k = antes(l, "pickup.index") as usize;
                let tiempo = despues(l, "pickup.u.fx.time");
                let param = despues(l, "pickup.u.fx.param");
                match (esc.recogibles[k].efecto, poder) {
                    (Efecto::Potenciador(p, q), Some(esperado)) => {
                        assert_eq!(p, esperado, "{g} {f} llamada {} (clase {k})", l.n);
                        assert_eq!(
                            i64::from(p.duracion()),
                            tiempo,
                            "{g} {f} llamada {}: lo que dura",
                            l.n
                        );
                        assert_eq!(i64::from(q), param, "{g} {f} llamada {}: el parámetro", l.n);
                    }
                    (Efecto::Suelta, None) => {
                        assert_eq!((tiempo, param), (0, 0), "{g} {f} llamada {}", l.n)
                    }
                    (e, _) => panic!("{g} {f} llamada {}: clase {k} con efecto {e:?}", l.n),
                }
                vistas.insert(f);
                n += 1;
            }
        }
    }
    eprintln!("powerup_init_potenciadores: {n} llamadas de {vistas:?}");
    if con_datos() {
        assert!(vistas.len() >= 10, "{vistas:?}");
    }
}
