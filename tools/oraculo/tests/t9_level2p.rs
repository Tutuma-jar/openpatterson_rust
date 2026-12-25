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
    let nivel = game::nivel::cargar_con(&mut d, &gr.arranque.nivel, o).expect("cargar el nivel");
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
/// [`sim::jugador::Jugador::reglas_partida`] en un mapa de partida). También la altura de pie (0xF00000) y la mira:
/// dónde empieza y cuánto puede apartarse del centro.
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
            // La altura de pie y la mira: dónde empieza (`crossX`, `crossY`, por el modo de control) y cuánto puede
            // apartarse (`crossRangeX`, `crossRangeY`, de `inl_SetupPlayer` y `PlayerApplyOptions`).
            let donde = format!("{g} llamada {}", l.n);
            assert_eq!(
                i64::from(j.altura) << 16,
                despues(l, "obj.height"),
                "{donde}: height"
            );
            assert_eq!(
                j.cruz.map(i64::from),
                [despues(l, "obj.ctl.crossX"), despues(l, "obj.ctl.crossY")],
                "{donde}: crossX, crossY"
            );
            assert_eq!(
                j.rango_mira.map(i64::from),
                [
                    despues(l, "obj.ctl.crossRangeX"),
                    despues(l, "obj.ctl.crossRangeY")
                ],
                "{donde}: crossRangeX, crossRangeY"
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
                    assert!(
                        l.mem.is_empty(),
                        "{g} {f} llamada {}: escribe {:?}",
                        l.n,
                        l.mem
                    );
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

// ---------------------------------------------------------------------------------------------------------
// A2. Agachado en la partida (`Player_SetCrouching`, `Player_SetStanding`).

/// `Player_SetCrouching` (player.c:139): sin padre (`hParent` caducado), la altura de colisión pasa a 0x960000 (150)
/// y el centro de la esfera de límites (`boundLocal.vy`) a los pies; la meta del ojo, que acaba de poner
/// `Player_Update`, es −0x96. El port: [`sim::jugador::Jugador::agacharse`] con la altura de agachado del escenario
/// del juego, el centro de [`sim::objetos::limites`] y la altura del ojo agachado del escenario.
#[test]
fn player_set_crouching() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_SetCrouching");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let mut j = m.jugadores[k].clone();
            let e = m.entidad_jugador(k).unwrap().clone();
            // La única entrada: si cuelga de otro objeto.
            j.sobre = antes(l, "obj.hParent") != 0;
            j.agacharse(esc.altura_agachado);
            assert_eq!(
                (j.agachado, false),
                (
                    despues(l, "obj.ctl.flags") & 2 != 0,
                    despues(l, "obj.ctl.flags") & 0x10 != 0
                ),
                "{g} llamada {} paso {}: PL_CROUCHED, PL_PITCH_LOCK",
                l.n,
                l.paso
            );
            let centro = sim::objetos::limites(&j, &e)[1] - sim::objetos::unidades(e.pos)[1];
            assert_eq!(
                (j.altura << 16, i64::from(centro), esc.ojo_agachado),
                (
                    despues(l, "obj.height") as i32,
                    despues(l, "obj.boundLocal.vy"),
                    antes(l, "obj.ctl.eyeHeightGoal") as i32
                ),
                "{g} llamada {} paso {}",
                l.n,
                l.paso
            );
            n += 1;
        }
    }
    eprintln!("player_set_crouching: {n} llamadas");
    if con_datos() {
        assert!(n >= 30, "{n}");
    }
}

/// `Player_SetStanding` (player.c:95): la altura de pie (`standHeight`) y el centro de los límites a −100; con mando
/// (`port` ≥ 0), la meta del ojo a −0xF0. Se comparan las llamadas con la altura de pie ya puesta (las de
/// `Player_Reset` la ponen antes de que `Player_Init` la fije; el port la tiene desde que crea el jugador). El port:
/// [`sim::jugador::Jugador::levantarse`] sobre el jugador agachado y [`sim::objetos::limites`].
#[test]
fn player_set_standing() {
    let (mut n, mut sin_altura) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_SetStanding");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            if antes(l, "obj.ctl.standHeight") == 0 {
                sin_altura += 1;
                continue;
            }
            let k = jugador_de(l, "obj", &p0);
            let mut j = m.jugadores[k].clone();
            let e = m.entidad_jugador(k).unwrap().clone();
            j.sobre = false;
            j.agacharse(esc.altura_agachado);
            j.levantarse();
            let centro = sim::objetos::limites(&j, &e)[1] - sim::objetos::unidades(e.pos)[1];
            assert_eq!(
                (j.altura << 16, i64::from(centro)),
                (
                    despues(l, "obj.height") as i32,
                    despues(l, "obj.boundLocal.vy")
                ),
                "{g} llamada {} paso {}",
                l.n,
                l.paso
            );
            // `PL_CROUCHED` (2) y `PL_PITCH_LOCK` (0x10) quitados: el port, de pie y sin cabeceo bloqueado.
            assert_eq!(
                (j.agachado, false),
                (
                    despues(l, "obj.ctl.flags") & 2 != 0,
                    despues(l, "obj.ctl.flags") & 0x10 != 0
                ),
                "{g} llamada {} paso {}: PL_CROUCHED, PL_PITCH_LOCK",
                l.n,
                l.paso
            );
            if num(l, "port") >= 0 {
                assert_eq!(
                    sim::jugador::OJO,
                    despues(l, "obj.ctl.eyeHeightGoal") as i32,
                    "{g} llamada {}",
                    l.n
                );
            }
            n += 1;
        }
    }
    eprintln!(
        "player_set_standing: {n} llamadas ({sin_altura} sin altura de pie, de Player_Reset)"
    );
    if con_datos() {
        assert!(n >= 50, "{n}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// A3 y A4. El culatazo de la partida y la altura del modelo del arma (`Player_SelectWeapon`).

/// `Player_SelectWeapon` (player.c:2554): la pieza 0 del arma (la del culatazo) queda con daño y daño base 0x80000, y
/// el jugador toma la altura del modelo del arma (`InitRenderObject`: `def->height`, 188 en todas), o la de agachado si
/// lo está (player.c:2606). El port: [`sim::armas::Armas::reiniciar`] (que saca el arma con `seleccionar`) sobre las
/// armas del jugador que crea el juego en el mapa de partida, y la altura que toma el jugador con ellas
/// ([`sim::jugador::Jugador::alto_del_arma`] con [`sim::armas::Armas::alto_nuevo`]), agachado o no como en la llamada
/// (`PL_CROUCHED`, 2, en `ctl.flags`). Y lo que deja la llamada en el jugador: sale de la mira (`PL_SCOPE`,
/// `PL_SMOOTH_ZOOM`: el zum a la cuarta parte, 400 como mínimo), deja de apuntar (`PL_AIMING`), toma el arma de la
/// ranura (`weapon`, `fireDelay`), `PVAR_EMPTY` (`vars[16]`) según el cargador, `PVAR_NEXT_WEAPON` (`vars[17]`) a 0 y
/// `switching` a 0. El port: [`sim::armas::Armas::seleccionar`] con las armas del jugador puestas como antes de la
/// llamada (ranura, cargadores, zum, banderas, esas dos variables y `switching`). Y el sonido de sacar el arma
/// ([`sim::mundo::sonido_sacar`] con el arma que saca el port) frente a la voz que enciende el nativo (`g_Voices`):
/// `snd`, `bank`, `baseVolume`, `volRand`, `pitch`, `pitchRand`, `loop`, `range`, `flags` y `obj`, los que trae la
/// memoria; tiene que haber 540 o más. `Player_NewLife`, `Player_Restart` y `Player_Respawn` encienden la misma voz
/// por la `Player_SelectWeapon` anidada: la compara esta prueba, en esa llamada anidada.
#[test]
fn player_select_weapon() {
    let mut n = 0;
    let (mut altos, mut agachado, mut con_mira, mut vacias, mut suenan) = (0, 0, 0, 0, 0);
    let mut campos = std::collections::BTreeMap::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_SelectWeapon");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let mut j = m.jugadores[k].clone();
            let s = j.armas.sistema(&esc.armas, false, false);
            let mut rand = sim::rand::Rand::new(0);
            j.armas
                .reiniciar(&esc.armas, &s, &mut rand, &j.dotacion.clone());
            let p = j.armas.piezas.first().expect("pieza del culatazo");
            assert_eq!(
                (p.dano, p.dano_base),
                (
                    despues(l, "obj.parts[0].damage") as i32,
                    despues(l, "obj.parts[0].baseDamage") as i32
                ),
                "{g} llamada {} paso {}",
                l.n,
                l.paso
            );
            // La altura que toma: la del modelo, o la de agachado si lo está (`PL_CROUCHED`, 2).
            j.agachado = antes(l, "obj.ctl.flags") & 2 != 0;
            j.alto_del_arma(&esc);
            assert_eq!(
                i64::from(j.altura) << 16,
                despues(l, "obj.height"),
                "{g} llamada {} paso {}: la altura (agachado {})",
                l.n,
                l.paso,
                j.agachado
            );
            if j.agachado {
                agachado += 1;
            } else {
                altos += 1;
            }
            // Lo que deja la llamada, desde las armas como estaban antes.
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let mut a = m.jugadores[k].armas.clone();
            a.ranura = antes(l, "obj.ctl.slot") as u8;
            a.cargador = (0..esc.armas.len())
                .map(|i| antes(l, &format!("obj.ctl.clip[{i}]")) as i16)
                .collect();
            a.zoom = antes(l, "obj.ctl.zoom") as i32;
            let flags = antes(l, "obj.ctl.flags");
            a.mira = flags & PL_SCOPE != 0;
            a.zoom_suave = flags & PL_SMOOTH_ZOOM != 0;
            a.apuntando = flags & PL_AIMING != 0;
            a.cambiando = antes(l, "obj.ctl.switching") != 0;
            for v in [sim::anim::pvar::VACIO, sim::anim::pvar::SIGUIENTE_ARMA] {
                a.anim
                    .poner_var(i32::from(v), antes(l, &format!("obj.vars[{v}]")) as i32);
            }
            let s = a.sistema(&esc.armas, false, false);
            a.seleccionar(&esc.armas, &s, &mut rand);
            let d = a.arma(&esc.armas).expect("el arma de la ranura");
            for (campo, port) in [
                (
                    "obj.vars[16]",
                    a.anim.var(i32::from(sim::anim::pvar::VACIO), &s),
                ),
                (
                    "obj.vars[17]",
                    a.anim.var(i32::from(sim::anim::pvar::SIGUIENTE_ARMA), &s),
                ),
                ("obj.ctl.zoom", a.zoom),
                ("obj.ctl.weapon", i32::from(d.tipo)),
                ("obj.ctl.fireDelay", i32::from(d.espera)),
                ("obj.ctl.switching", i32::from(a.cambiando)),
            ] {
                assert_eq!(i64::from(port), despues(l, campo), "{donde}: {campo}");
            }
            let bits = |f: i64| f & (PL_SCOPE | PL_SMOOTH_ZOOM | PL_AIMING);
            let port = i64::from(a.mira) * PL_SCOPE
                + i64::from(a.zoom_suave) * PL_SMOOTH_ZOOM
                + i64::from(a.apuntando) * PL_AIMING;
            assert_eq!(port, bits(despues(l, "obj.ctl.flags")), "{donde}: flags");
            con_mira += usize::from(flags & PL_SCOPE != 0);
            vacias += usize::from(despues(l, "obj.vars[16]") != 0);
            // El sonido de sacar el arma (`Sound_Play(bank, drawSnd, obj, 0x10000, 0, 0x8000, 0x3334, 0, 0, 0, fl)`,
            // player.c:2601): lo que suena en el port al sacarla ([`sim::mundo::sonido_sacar`], lo que hace
            // `Mundo::paso` con `PideArma::Sacar`) frente a la voz que escribe el nativo en `g_Voices` ([`voz_escrita`]).
            assert!(
                a.ha_pedido(sim::armas::PideArma::Sacar),
                "{donde}: el port saca el arma"
            );
            let h = m.jugadores[k].entidad;
            let s = sim::mundo::sonido_sacar(d, h, sim::fijo::Vec3Fx::CERO);
            match voz_escrita(l) {
                Some(v) => {
                    let s = s.unwrap_or_else(|| panic!("{donde}: el port no suena"));
                    // El emisor: el nativo, el objeto del jugador (su handle); el port, su entidad.
                    assert_eq!(s.emisor, Some(h), "{donde}: el emisor del port");
                    for (c, p) in campos_de_la_voz(&s, antes(l, "obj.handle")) {
                        if let Some(x) = v.campo(c) {
                            assert_eq!(p, x, "{donde}: {c} de la voz");
                            *campos.entry(c).or_insert(0) += 1;
                        }
                    }
                    suenan += 1;
                }
                None => assert!(s.is_none(), "{donde}: el port suena y el nativo no"),
            }
            n += 1;
        }
    }
    eprintln!(
        "player_select_weapon: {n} llamadas ({altos} de pie y {agachado} agachado, {con_mira} con la mira telescópica, \
         {vacias} con el cargador vacío, {suenan} con su sonido comparado); campos de la voz escritos y comparados: \
         {campos:?}"
    );
    if con_datos() {
        assert!(
            n >= 50 && altos >= 50 && agachado >= 20 && con_mira >= 2 && vacias >= 5,
            "{n} {altos} {agachado} {con_mira} {vacias}"
        );
        let c = |k: &str| campos.get(k).copied().unwrap_or(0);
        assert!(
            suenan >= 540
                && c("snd") >= 520
                && c("bank") >= 100
                && c("baseVolume") >= 400
                && c("pitch") >= 400
                && c("pitchRand") >= 400
                && c("range") >= 70
                && c("obj") >= 520,
            "{suenan} {campos:?}"
        );
    }
}

/// Los campos de la voz que lleva el port en su [`sim::sonido::Sonido`], con el nombre del campo de `g_Voices` del
/// nativo; `obj` (el handle del emisor) es el del objeto del jugador de la llamada, `h`.
fn campos_de_la_voz(s: &sim::sonido::Sonido, h: i64) -> [(&'static str, i64); 10] {
    [
        ("snd", i64::from(s.muestra)),
        ("bank", i64::from(s.banco)),
        ("baseVolume", i64::from(s.volumen)),
        ("volRand", i64::from(s.volumen_azar)),
        ("pitch", i64::from(s.tono)),
        ("pitchRand", i64::from(s.tono_azar)),
        ("loop", i64::from(s.bucle)),
        ("range", i64::from(s.alcance)),
        ("flags", i64::from(s.banderas)),
        ("obj", h),
    ]
}

/// La voz que hace sonar la llamada (la del bit que enciende en `g_KeyOnMask` o, sin él, la entrada de `g_Voices`
/// cuya muestra cambia), con lo que escribe de ella `Sound_Play` (sound.c:299-320) y la memoria trae: solo lo que
/// cambia, así que una voz que vuelve a sonar con la misma muestra no trae `snd`.
///
/// Lo que se compara es lo que el port lleva en su [`sim::sonido::Sonido`] ([`campos_de_la_voz`]). Lo demás es de
/// la voz y no del sonido:
/// - `volume` es `baseVolume << 7` con tope (sound.c:301-304);
/// - `age`, `fadeN`, `fadeOut` y `fadeI` se ponen a 0, o a lo que dice la voz libre (`Sound_FindFreeVoice`); las
///   demás voces del jugador que cambian en `Player_SelectWeapon` son las que apaga `Sound_FadeOutObj(obj, 0xA)`
///   (player.c:2590), y no son de este sonido;
/// - `x`, `y` y `z` son la posición del emisor (`pos >> 16`, sound.c:323), que `Sound_Update` vuelve a tomar de él en
///   cada paso (sound.c:111-115).
struct Voz(Vec<(String, i64)>);

impl Voz {
    fn campo(&self, c: &str) -> Option<i64> {
        self.0.iter().find(|(k, _)| k == c).map(|&(_, v)| v)
    }
}

fn voz_escrita(l: &Llamada) -> Option<Voz> {
    let mascara = l
        .mem
        .iter()
        .find(|x| x.nombre.split(" (").next() == Some("g.g_KeyOnMask"))
        .and_then(|x| Some(x.despues.numero()? & !x.antes.numero()?))
        .filter(|&m| m != 0)
        .map(|m| m.trailing_zeros().to_string());
    let i = mascara.or_else(|| {
        l.mem.iter().find_map(|x| {
            let n = x.nombre.split(" (").next()?;
            n.strip_prefix("g.g_Voices[")?
                .strip_suffix("].snd")
                .map(str::to_string)
        })
    })?;
    let prefijo = format!("g.g_Voices[{i}].");
    Some(Voz(l
        .mem
        .iter()
        .filter_map(|x| {
            let c = x.nombre.split(" (").next()?.strip_prefix(&prefijo)?;
            Some((c.to_string(), x.despues.numero()?))
        })
        .collect()))
}

/// `Player_Restart` (main_loop.c:282) al volver a la vida: saca el arma (`Player_SelectWeapon`), con el culatazo de
/// la partida en la pieza 0 (0x80000) y la altura del modelo del arma. El port: el jugador del mundo que crea el juego,
/// muerto, vuelve a la vida ([`sim::jugador::Jugador::reaparecer`]) y se rearma en su primer paso
/// ([`sim::jugador::Jugador::rearmar`]). En las del paso 0 (al empezar) solo el culatazo: el port deja la altura de
/// pie de `Player_Init`, que en el original llega después. También la semilla, con el `rand()` del tono del sonido de
/// sacar el arma contado aparte. Al volver a la vida, además, la salud llena, la munición de cada ranura (`ammo`,
/// `ammoMax`; sin el truco de munición, la de la tabla de armas), el cargador vacío y la ranura en la mano (la primera
/// con munición) del jugador del port frente a los del nativo después. La voz de sacar el arma que enciende la
/// `Player_SelectWeapon` anidada no se compara aquí: la compara `player_select_weapon` en esa llamada.
#[test]
fn player_restart() {
    let (mut n, mut vueltas, mut tonos) = (0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_Restart");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let mut j = m.jugadores[k].clone();
            let mut e = m.entidad_jugador(k).unwrap().clone();
            let vuelve = l.paso > 0;
            if vuelve {
                j.muerte = 1;
                j.reaparecer(&mut e);
            }
            // La semilla (`ram:800CA2A4`): el port no gasta nada al rearmar; el nativo gasta un `rand()` en el tono
            // del sonido de sacar el arma (`Player_SelectWeapon`, `Sound_Play(…, 0x8000, 0x3334, …)` y
            // `Sound_StartVoice`, sound.c:269), que el port pone en la aplicación (divergencia declarada «Dos
            // generadores aleatorios»): se cuenta.
            let semilla = l
                .mem
                .iter()
                .find(|x| x.nombre.contains("800CA2A4"))
                .and_then(|x| Some((x.antes.numero()? as u32, x.despues.numero()? as u32)));
            let mut rand = sim::rand::Rand::new(semilla.map_or(0, |s| s.0));
            j.rearmar(&esc, &mut rand);
            let p = j.armas.piezas.first().expect("pieza del culatazo");
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            if let Some((_, despues)) = semilla {
                let mut con_tono = rand.clone();
                con_tono.rand();
                if rand.estado() != despues {
                    assert_eq!(con_tono.estado(), despues, "{donde}: la semilla");
                    tonos += 1;
                }
            }
            assert_eq!(
                (p.dano, p.dano_base),
                (
                    despues(l, "obj.parts[0].damage") as i32,
                    despues(l, "obj.parts[0].baseDamage") as i32
                ),
                "{donde}: el culatazo"
            );
            if vuelve {
                assert_eq!(
                    i64::from(j.altura) << 16,
                    despues(l, "obj.height"),
                    "{donde}: la altura"
                );
                assert_eq!(
                    i64::from(j.vida),
                    despues(l, "obj.health"),
                    "{donde}: health"
                );
                assert_eq!(
                    i64::from(j.armas.ranura),
                    despues(l, "obj.ctl.slot"),
                    "{donde}: slot"
                );
                for (i, ((&m, &mx), &c)) in j
                    .armas
                    .municion
                    .iter()
                    .zip(&j.armas.municion_max)
                    .zip(&j.armas.cargador)
                    .enumerate()
                {
                    assert_eq!(
                        [m, mx, c].map(i64::from),
                        [
                            despues(l, &format!("obj.ctl.ammo[{i}]")),
                            despues(l, &format!("obj.ctl.ammoMax[{i}]")),
                            despues(l, &format!("obj.ctl.clip[{i}]"))
                        ],
                        "{donde}: ranura {i} (ammo, ammoMax, clip)"
                    );
                }
                vueltas += 1;
            }
            n += 1;
        }
    }
    eprintln!(
        "player_restart: {n} llamadas ({vueltas} al volver a la vida, {tonos} con el rand() del tono del arma)"
    );
    if con_datos() {
        assert!(vueltas >= 5, "{n} {vueltas}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// La partida paso a paso: los dos jugadores.

/// Las líneas `jugador paso=P k=K campo=valor …` de `jugadores.txt` (de la traza del nativo, `t9/jugadores.py`):
/// los dos jugadores al final de cada paso (el 0 es `g_pPlayerObj`, el 1 `g_pPlayerObj2`).
fn jugadores_nativos(
    g: &str,
) -> std::collections::HashMap<(u32, usize), std::collections::HashMap<String, i64>> {
    let mut m = std::collections::HashMap::new();
    let Ok(t) = std::fs::read_to_string(carpeta(g).join("jugadores.txt")) else {
        return m;
    };
    for l in t.lines() {
        let mut c: std::collections::HashMap<String, i64> = l
            .split_whitespace()
            .skip(1)
            .filter_map(|kv| {
                let (k, v) = kv.split_once('=')?;
                Some((k.to_string(), v.parse().ok()?))
            })
            .collect();
        let paso = c.remove("paso").unwrap() as u32;
        let k = c.remove("k").unwrap() as usize;
        m.insert((paso, k), c);
    }
    m
}

/// El modo de control y el giro del cuerpo (`rot.x`, `rot.y`, `spin.x` y `spin.y`) del primer jugador
/// (`jugador.ctl.ctlMode` y `jugador.obj.…` de la traza) al final de cada paso. La traza solo apunta lo que cambia: cada campo vale lo
/// último que apuntó.
fn giro_del_primero(g: &str) -> std::collections::HashMap<u32, (i64, [i64; 4])> {
    use std::io::BufRead;
    let mut r = std::collections::HashMap::new();
    let Some(t) = std::fs::read_dir(carpeta(g)).ok().and_then(|d| {
        d.filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|p| p.to_string_lossy().ends_with(".traza.txt"))
    }) else {
        return r;
    };
    let (mut paso, mut modo, mut giro) = (None, None, [0; 4]);
    let mut apuntar = |paso: Option<u32>, modo: Option<i64>, giro: [i64; 4]| {
        if let (Some(p), Some(m)) = (paso, modo) {
            r.insert(p, (m, giro));
        }
    };
    for l in std::io::BufReader::new(std::fs::File::open(t).unwrap()).lines() {
        let l = l.unwrap();
        if let Some(p) = l.strip_prefix("@ ") {
            apuntar(paso, modo, giro);
            paso = p.trim().parse().ok();
        } else if let Some(v) = l.strip_prefix("jugador.ctl.ctlMode=") {
            modo = v.trim().parse().ok();
        } else if let Some((k, v)) = l
            .strip_prefix("jugador.obj.")
            .and_then(|l| l.split_once('='))
            && let Some(k) = ["rot.x", "rot.y", "spin.x", "spin.y"]
                .iter()
                .position(|c| *c == k)
        {
            giro[k] = v.trim().parse().unwrap_or(0);
        }
    }
    apuntar(paso, modo, giro);
    r
}

/// `PL_SCOPE` y `PL_ON_ENEMY` (level.h): la mira telescópica puesta y un enemigo bajo la mira.
const PL_SCOPE: i64 = 0x40;
const PL_ON_ENEMY: i64 = 0x10_0000;
/// `PL_SMOOTH_ZOOM` (level.h): el zum suave de apuntar.
const PL_SMOOTH_ZOOM: i64 = 0x20_0000;
/// `PL_AIMING` (level.h): apuntando.
const PL_AIMING: i64 = 0x20;

/// Hasta qué paso (sin él) van juntos el port y el nativo en una grabación (`acuerdo.txt`: el paso y el porqué de
/// la primera diferencia, que no es de esta tanda).
fn acuerdo(g: &str) -> u32 {
    // Con las balas en dieciseisavos (F12) el port saca otros números al azar desde el 3157, y con ellos la dirección en
    // que el potenciador del empuje lleva al otro jugador (`rand() & 3`): divergencia «Dos generadores aleatorios».
    if g == "recoger_12_3" {
        return 4938;
    }
    std::fs::read_to_string(carpeta(g).join("acuerdo.txt"))
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse().ok())
        .unwrap_or(u32::MAX)
}

/// La partida paso a paso (`MainLoop`, `Level_Run`, `Player_Update` de los dos jugadores, `Player_Control`,
/// `Player_UpdateDead`, `Player_StartDeath`, `Player_Respawn`, `Player_Restart`, `Player_AddKills`, los recogibles de
/// la partida…): el juego juega las grabaciones sin sticks (`dig_*`, solo botones y cruceta, con CHEAT_DROPS) desde su
/// arranque y, al final de cada paso, los dos jugadores tienen la posición, la guiñada, la salud, la salud llena, la
/// altura, las bajas, la ranura del arma, la mira telescópica (`PL_SCOPE`) y, si `jugadores.txt` los trae, la altura
/// del ojo, el zum y su meta (`ctl.zoom`, `ctl.zoomGoal`) que tienen en el nativo (la guiñada, la de la vista); tras un paso con el zum de la
/// mira por encima de 0x190, el enemigo bajo la mira (`PL_ON_ENEMY`) no cambia en ninguno de los dos; hasta el paso de
/// `acuerdo.txt` (la primera diferencia, de otra tanda o de una divergencia
/// declarada). Las corridas `ojo_*` se agachan girando apuntando (modos 0 y 1) y sin apuntar (modo 7): el vaivén del
/// ojo (A5). El giro del cuerpo del primer jugador ([`sim::giro::Giro`]: `rot` y `spin`) también es el del nativo.
#[test]
fn partida_dos_jugadores() {
    let mut n = 0u64;
    // Pasos del primero en los modos que miran, y en los que gira.
    let (mut mirando, mut girando) = (0, 0);
    let mut cabeceando = 0u64;
    let (mut con_zum, mut con_mira, mut con_zum_marca, mut con_meta) = (0u64, 0u64, 0u64, 0u64);
    let mut con_esfera = 0u64;
    for g in grabaciones() {
        let nat = jugadores_nativos(&g);
        if nat.is_empty() {
            continue;
        }
        let giro = giro_del_primero(&g);
        let Some((_, esc, mut m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let gr = grabacion(&g);
        let hasta = acuerdo(&g);
        // La marca del enemigo bajo la mira del paso anterior (port, nativo) y si tenía el zum de la mira.
        let mut marcas: [Option<(bool, bool, bool)>; 2] = [None; 2];
        for (i, c) in gr.comandos.iter().enumerate() {
            let muertos: Vec<bool> = m.jugadores.iter().map(|j| j.muerte > 0).collect();
            m.paso(&esc, c);
            let paso = i as u32 + 1;
            if paso >= hasta {
                break;
            }
            for k in 0..2 {
                let Some(v) = nat.get(&(paso, k)) else {
                    marcas[k] = None;
                    continue;
                };
                let j = &m.jugadores[k];
                let e = m.entidad_jugador(k).unwrap();
                // El paso en que vuelve a la vida: la traza del nativo se toma al acabar `MainLoop`, antes de
                // `Level_Respawn`, y lo trae aún muerto; el port ya lo ha colocado. Desde el siguiente se compara todo.
                if muertos.get(k) == Some(&true) && j.muerte == 0 {
                    assert_eq!(v["health"], 0, "{g} paso {paso} jugador {k}: vuelve antes");
                    marcas[k] = None;
                    n += 1;
                    continue;
                }
                let port = [
                    ("pos.x", i64::from(e.pos.x.0)),
                    ("pos.y", i64::from(e.pos.y.0)),
                    ("pos.z", i64::from(e.pos.z.0)),
                    // La guiñada de la vista (`ctl.yaw`; `obj.rot.y` es la del arma en los modos que la giran
                    // hacia la mira, `Player_UpdateAim`), en la vuelta de 4096.
                    ("ctl.yaw", i64::from(e.rot[1].0) & 0x0FFF_FFFF),
                    // El cabeceo de la vista (`ctl.pitch`): lo que lo mueve, lo topa y lo vuelve al centro.
                    ("ctl.pitch", i64::from(j.cabeceo.0)),
                    ("health", i64::from(j.vida)),
                    ("maxHealth", i64::from(j.vida_max)),
                    ("height", i64::from(j.altura) << 16),
                    ("ctl.kills", i64::from(j.partida.bajas)),
                    ("ctl.slot", i64::from(j.armas.ranura)),
                    // La altura del ojo (`CameraCtl.eyeHeight` de su cámara), con el vaivén agachado que sigue a
                    // `spin.y` (`Player_UpdateAim`). La cámara del muerto está en su cuerpo (`CAM_BODY`), no a la
                    // altura del ojo.
                    (
                        "ojo",
                        if j.muerte > 1 {
                            v["ojo"]
                        } else {
                            i64::from(j.ojo)
                        },
                    ),
                ];
                for (campo, valor) in port {
                    let nativo = v.get(campo).map(|&x| {
                        if campo == "ctl.yaw" {
                            x & 0x0FFF_FFFF
                        } else {
                            x
                        }
                    });
                    assert_eq!(Some(valor), nativo, "{g} paso {paso} jugador {k}: {campo}");
                }
                // El zum (`ctl.zoom`, si `jugadores.txt` lo trae: las `modos_*`), la mira telescópica (`PL_SCOPE`) y el
                // enemigo bajo la mira (`PL_ON_ENEMY`).
                if let Some(&z) = v.get("ctl.zoom") {
                    assert_eq!(
                        i64::from(j.armas.zoom),
                        z,
                        "{g} paso {paso} jugador {k}: ctl.zoom"
                    );
                    con_zum += u64::from(z != 0x190);
                }
                // El centro de la esfera de límites (`Obj.bound`), si lo trae (`f11b/jugadores.py`), mientras los dos la
                // hayan puesto en su sitio en el mismo paso (`hace`): desde ahí solo la mueve `Obj_TrackBounds`. El paso
                // en que se pone puede ser otro, porque depende de las balas y los recogibles que la tocan.
                if let Some(&hace) = v.get("hace") {
                    let l = j.partida.limites.unwrap();
                    if hace > 0 && i64::from(m.paso - l.paso) == hace {
                        assert_eq!(
                            l.centro.map(i64::from),
                            ["bound.vx", "bound.vy", "bound.vz"].map(|c| v[c]),
                            "{g} paso {paso} jugador {k}: la esfera de límites, puesta en su sitio hace {hace}"
                        );
                        con_esfera += 1;
                    }
                }
                // La meta del zum (`ctl.zoomGoal`: 0x98F al poner la mira telescópica, y se queda), si la trae.
                if let Some(&z) = v.get("ctl.zoomGoal") {
                    assert_eq!(
                        i64::from(j.armas.zoom_meta),
                        z,
                        "{g} paso {paso} jugador {k}: ctl.zoomGoal"
                    );
                    con_meta += u64::from(z != 0);
                }
                let flags = v["ctl.flags"];
                assert_eq!(
                    j.armas.mira,
                    flags & PL_SCOPE != 0,
                    "{g} paso {paso} jugador {k}: PL_SCOPE"
                );
                // Con la mira telescópica a más de 0x190 (`Player_UpdateAim`) el enemigo bajo la mira no se vuelve a
                // buscar: la marca del paso anterior se queda, en el nativo y en el port.
                let marca = (
                    j.sobre_enemigo & sim::jugador::bajo_mira::ENEMIGO != 0,
                    flags & PL_ON_ENEMY != 0,
                );
                if let Some((port, nativo, true)) = marcas[k] {
                    assert_eq!(
                        nativo, marca.1,
                        "{g} paso {paso} jugador {k}: PL_ON_ENEMY con zum"
                    );
                    assert_eq!(
                        port, marca.0,
                        "{g} paso {paso} jugador {k}: la marca del port con zum"
                    );
                    con_zum_marca += 1;
                }
                let zum =
                    v.get("ctl.zoom").is_some_and(|&z| z > 0x190) && flags & PL_SMOOTH_ZOOM == 0;
                marcas[k] = Some((marca.0, marca.1, zum));
                con_mira += u64::from(j.armas.mira);
                cabeceando += u64::from(j.cabeceo.0 != 0);
                // El giro del cuerpo (solo el del primer jugador sale en la traza).
                if let (0, Some(&(modo, nativo))) = (k, giro.get(&paso)) {
                    let c = &j.giro;
                    let vuelta = |[x, y, sx, sy]: [i64; 4]| [x, y & 0x0FFF_FFFF, sx, sy];
                    assert_eq!(
                        vuelta([c.rot[0], c.rot[1], c.spin[0], c.spin[1]].map(i64::from)),
                        vuelta(nativo),
                        "{g} paso {paso}: rot y spin en el modo {modo}"
                    );
                    if matches!(modo, 0 | 1 | 7 | 8) {
                        mirando += 1;
                        girando += usize::from(c.spin[1] != 0);
                    }
                }
                n += 1;
            }
        }
    }
    eprintln!(
        "partida_dos_jugadores: {n} pasos de jugador; {mirando} del primero en los modos que miran, {girando} girando; \
         {cabeceando} con cabeceo; {con_zum} con zum y {con_mira} con la mira telescópica ({con_zum_marca} tras uno \
         con el zum de la mira); {con_meta} con la meta del zum; {con_esfera} \
         con la esfera"
    );
    if con_datos() {
        assert!(n > 5000, "{n}");
        // modos_12_2 y modos_12_3: el francotirador entra y sale de la mira.
        assert!(
            con_zum > 40 && con_mira > 40 && con_zum_marca > 40 && con_meta > 40,
            "{con_zum} {con_mira} {con_zum_marca} {con_meta}"
        );
        assert!(cabeceando > 0, "{cabeceando}");
        assert!(con_esfera > 1000, "{con_esfera}");
        assert!(girando > 0 && mirando > girando, "{mirando} {girando}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Funciones puras de LEVEL2P frente al código del juego.

/// La vuelta numérica de una llamada.
fn vuelta(l: &Llamada) -> i64 {
    l.vuelve
        .as_ref()
        .and_then(|v| v.numero())
        .unwrap_or_else(|| panic!("paso {}: sin vuelta", l.paso))
}

/// `Obj_ApproxDistXZ` (objects.c:1977): la distancia aproximada en planta entre dos objetos, `dx + dz − min/2`. En
/// LEVEL2P la llaman el radar (`Radar_DrawBlip`) y el rival más cercano. El port: [`sim::partida::distancia_xz`] con
/// las posiciones de los dos objetos.
#[test]
fn obj_approx_dist_xz() {
    use sim::fijo::{Fx, Vec3Fx};
    let pos = |c: &oraculo::vectores::Campos| {
        let k = |e: &str| Fx(c.get(e).unwrap() as i32);
        Vec3Fx::new(k("pos.x"), k("pos.y"), k("pos.z"))
    };
    let mut n = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "Obj_ApproxDistXZ") {
            let d = sim::partida::distancia_xz(
                pos(&l.campos_antes("obj")),
                pos(&l.campos_antes("other")),
            );
            assert_eq!(
                i64::from(d),
                vuelta(&l),
                "{g} llamada {} (paso {})",
                l.n,
                l.paso
            );
            n += 1;
        }
    }
    eprintln!("obj_approx_dist_xz: {n} llamadas");
    if con_datos() {
        assert!(n >= 1000, "{n}");
    }
}

/// `Player_NextSlot` (player.c:903): la siguiente ranura con arma (munición distinta de −1) tras la actual, dando la
/// vuelta; −1 si no hay. El port: [`sim::armas::Armas::siguiente`] con la munición y la ranura de la llamada en las
/// armas del jugador del mundo que crea el juego tras su primer paso (con las ranuras de la partida).
#[test]
fn player_next_slot() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_NextSlot");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, mut m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        // Las armas se ponen en el primer paso (`Player_Restart`).
        m.paso(&esc, &[sim::Comando::default(); 2]);
        for l in &ls {
            let c = l.campos_antes("obj");
            let mut a = m.jugadores[0].armas.clone();
            for (k, x) in a.municion.iter_mut().enumerate() {
                *x = c.get(&format!("ctl.ammo[{k}]")).unwrap() as i16;
            }
            a.ranura = c.get("ctl.slot").unwrap() as u8;
            assert_eq!(
                a.siguiente().map_or(-1, i64::from),
                vuelta(l),
                "{g} llamada {} (paso {}): munición {:?}, ranura {}",
                l.n,
                l.paso,
                a.municion,
                a.ranura
            );
            n += 1;
        }
    }
    eprintln!("player_next_slot: {n} llamadas");
    if con_datos() {
        assert!(n >= 20, "{n}");
    }
}

/// `Player_GetCtlMode` (player.c:1596): el modo de control del arma (`ctl->weapon`) apuntando o no (`PL_AIMING`,
/// 0x20). El port: [`sim::jugador::Jugador::modo`] del jugador del mundo que crea el juego tras su primer paso (con
/// las armas del juego de la partida), con la ranura (`ctl.slot`) y el apuntar de la llamada; antes se comprueba que
/// esa ranura lleva el arma de la llamada. Las corridas `modos_*` (una por juego de armas) pasan por todas las armas
/// de la partida, apuntando y sin apuntar.
#[test]
fn player_get_ctl_mode() {
    let mut n = 0;
    let mut vistos = std::collections::BTreeSet::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_GetCtlMode");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, mut m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        // La de `Player_Init` (paso 0) va antes de `Player_Restart`: sin armas todavía (`ctl.weapon` 0).
        m.paso(&esc, &[sim::Comando::default(); 2]);
        for l in &ls {
            let arma = antes(l, "ctl.weapon") as u8;
            let apunta = antes(l, "ctl.flags") & 0x20 != 0;
            let inicial = l.paso == 0;
            let mut j = m.jugadores[0].clone();
            j.armas.ranura = antes(l, "ctl.slot") as u8;
            j.armas.apuntando = apunta;
            let donde = format!(
                "{g} llamada {} (paso {}): arma {arma}, apunta {apunta}",
                l.n, l.paso
            );
            let tipo = j.armas.arma(&esc.armas).map(|d| d.tipo);
            // El port ya tiene las armas al crear al jugador (en la ranura 0 una pistola: el modo es el mismo).
            if !inicial {
                assert_eq!(tipo, Some(arma), "{donde}: el arma de la ranura");
            }
            assert_eq!(i64::from(j.modo(&esc)), vuelta(l), "{donde}");
            vistos.insert((arma, apunta));
            n += 1;
        }
    }
    eprintln!(
        "player_get_ctl_mode: {n} llamadas, {} armas y apuntar: {vistos:?}",
        vistos.len()
    );
    if con_datos() {
        // Las 11 armas de los juegos de la partida, apuntando y sin apuntar (las pistolas 0 y 8 apuntando no salen).
        assert!(vistos.len() >= 20, "{vistos:?}");
    }
}

/// `Pickup_FindKind` (pickup.c:5): el índice de la clase de recogible del tipo `hash` en `g_PickupKinds` y su modelo.
/// El port: [`sim::escenario::Escenario::clase_recogible`] en el escenario del juego, y el modelo de esa clase.
#[test]
fn pickup_find_kind() {
    let palabra = |b: &[u8]| i64::from(i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Pickup_FindKind");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, _)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        for l in &ls {
            let tipo = num(l, "hash") as u32;
            // Lo de después solo sale si cambió.
            let despues = |k: &str| l.bytes_despues.get(k).unwrap_or(&l.bytes[k]);
            let (idx, modelo) = (despues("outIdx"), despues("outModel"));
            let k = esc.clase_recogible(tipo);
            let donde = format!("{g} llamada {} (paso {}), tipo {tipo:#x}", l.n, l.paso);
            match k {
                Some(k) => {
                    assert_eq!(i64::from(k), palabra(idx), "{donde}");
                    let m = esc.recogibles[usize::from(k)].modelo.map_or(0, i64::from);
                    assert_eq!(m as i32 as i64, palabra(modelo), "{donde}: el modelo");
                }
                None => assert_eq!(
                    (&l.bytes["outIdx"], &l.bytes["outModel"]),
                    (idx, modelo),
                    "{donde}: no está y no los toca"
                ),
            }
            n += 1;
        }
    }
    eprintln!("pickup_find_kind: {n} llamadas");
    if con_datos() {
        assert!(n >= 100, "{n}");
    }
}

/// `Match_ReadLimits` (main_loop.c:542): los límites de bajas y de tiempo de la opción de la shell (`g_MultLimit`),
/// de las tablas del nivel. El port: [`sim::Mundo::configurar_partida`] con las opciones de la grabación y la opción
/// con la que corrió el nativo (la 0 si el port no tiene límite: `oraculo::entrada::opciones_nativo`).
#[test]
fn match_read_limits() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Match_ReadLimits");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, mut m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut o = grabacion(&g).arranque.partida;
        o.limite = Some(o.limite.unwrap_or(0));
        m.configurar_partida(&esc, &o);
        for l in &ls {
            let mem = |nombre: &str| {
                l.mem
                    .iter()
                    .find(|x| x.nombre == nombre)
                    .and_then(|x| x.despues.numero())
                    .unwrap_or_else(|| panic!("{g}: no escribe {nombre}"))
            };
            assert_eq!(
                (
                    i64::from(m.partida.limite_bajas),
                    i64::from(m.partida.limite_tiempo)
                ),
                (mem("g.g_MatchKillLimit"), mem("g.g_MatchTimeLimit")),
                "{g} (opción {:?})",
                o.limite
            );
            n += 1;
        }
    }
    eprintln!("match_read_limits: {n} llamadas");
    if con_datos() {
        assert!(n >= 8, "{n}");
    }
}

/// `inl_Rival` (radar.c:78): el rival de un jugador, el otro. El port: [`sim::Mundo::rival`] en el mundo que crea el
/// juego (con dos jugadores, el más cercano en planta es el otro).
#[test]
fn inl_rival() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "inl_Rival");
        if ls.is_empty() {
            continue;
        }
        let Some((_, _, m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let p = primer_jugador(&g);
        for l in &ls {
            let i = jugador_de(l, "obj", &p);
            let Some(oraculo::vectores::Valor::Puntero(r)) = &l.vuelve else {
                panic!("{g} llamada {}: sin rival", l.n);
            };
            assert_eq!(
                m.rival(i),
                Some(usize::from(*r != p)),
                "{g} llamada {}",
                l.n
            );
            n += 1;
        }
    }
    eprintln!("inl_rival: {n} llamadas");
    if con_datos() {
        assert!(n >= 1000, "{n}");
    }
}

/// `Radar_Draw` (radar.c:160): el anillo de salud de un jugador, `0x20 − salud` segmentos casi negros (1, 1, 1) y el
/// resto en degradado de verde a rojo. Cada color que deja en `g_RadarRing` (la palabra 4 de cada `POLY_F4` de 0x18
/// bytes, 32 por anillo y un anillo por mando y búfer: 0x300 bytes) tiene que ser el del segmento del port,
/// [`app::colores_anillo`] con la salud y la salud llena del jugador (solo salen las palabras que cambian). Se cuentan
/// los segmentos negros que deja cada llamada: hacen falta llamadas con el jugador herido.
#[test]
fn radar_draw() {
    let (mut n, mut colores, mut negros, mut heridos) = (0, 0, 0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "Radar_Draw") {
            let vida = antes(&l, "obj.health") as i32;
            let vida_max = antes(&l, "obj.maxHealth") as i32;
            let port = app::colores_anillo(vida, vida_max);
            let mut negros_aqui = 0;
            for m in &l.mem {
                let Some(off) = m.nombre.strip_prefix("g_RadarRing+0x") else {
                    continue;
                };
                let off = u32::from_str_radix(off.split(' ').next().unwrap(), 16).unwrap();
                if off % 0x18 != 4 {
                    continue;
                }
                let i = ((off % 0x300) / 0x18) as usize;
                let [r, gr, b] = port[i].map(i64::from);
                let palabra = m.despues.numero().unwrap();
                assert_eq!(
                    palabra,
                    0x2800_0000 | b << 16 | gr << 8 | r,
                    "{g} llamada {} (paso {}), salud {:#x}/{:#x}, segmento {i}",
                    l.n,
                    l.paso,
                    vida,
                    vida_max
                );
                colores += 1;
                if palabra == 0x2801_0101 {
                    negros_aqui += 1;
                }
            }
            if negros_aqui > 0 {
                heridos += 1;
                negros += negros_aqui;
            }
            n += 1;
        }
    }
    eprintln!("radar_draw: {n} llamadas, {colores} colores, {negros} negros en {heridos}");
    if con_datos() {
        assert!(heridos >= 6 && negros >= 40, "{heridos} {negros}");
    }
}

/// `PlayerPitchCenter` (player.c:3076): con `CTL_FREE_AIM` mantenido en el modo de mira 1 (L3 en el esquema 1),
/// el cabeceo vuelve al centro. El port: [`sim::jugador::cabeceo_al_centro`], que usa `mira_fija`. Las corridas
/// `centro_*` miran arriba y abajo y mantienen L3, con el cabeceo lejos (un octavo) y cerca (un cuarto).
#[test]
fn player_pitch_center() {
    let (mut n, mut lejos) = (0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "PlayerPitchCenter") {
            let p = antes(&l, "ctl.pitch") as i32;
            assert_eq!(
                i64::from(sim::jugador::cabeceo_al_centro(p)),
                despues(&l, "ctl.pitch"),
                "{g} llamada {} (paso {}), cabeceo {p:#x}",
                l.n,
                l.paso
            );
            if (p >> 2).abs() > 0x27_FFFF {
                lejos += 1;
            }
            n += 1;
        }
    }
    eprintln!("player_pitch_center: {n} llamadas ({lejos} lejos)");
    if con_datos() {
        assert!(n >= 60 && lejos >= 10, "{n} {lejos}");
    }
}

/// El cuerpo gira con la mira (`spin.y`, lo que hace el vaivén del ojo agachado, A5) en los modos de control de
/// [`sim::jugador::gira_con_la_mira`]: en las trazas del nativo, el primer jugador con `spin.y` distinto de 0 solo está
/// en esos modos, y en cada uno de ellos lo está alguna vez (en los demás, como el 9, `Player_Control` lo deja a 0).
/// Así se ve el modo 1 (`APUNTAR_AUTOMATICA`), que las corridas `ojo_*` no comparan paso a paso (cortan antes). La
/// traza solo apunta lo que cambia: cada campo vale lo último que apuntó.
#[test]
fn spin_y_por_modo() {
    use std::io::BufRead;
    let mut con_giro = [0usize; 16];
    let mut pasos = [0usize; 16];
    for g in grabaciones() {
        let Some(t) = std::fs::read_dir(carpeta(&g)).ok().and_then(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.path())
                .find(|p| p.to_string_lossy().ends_with(".traza.txt"))
        }) else {
            continue;
        };
        let (mut modo, mut giro): (Option<usize>, Option<i64>) = (None, None);
        let f = std::io::BufReader::new(std::fs::File::open(t).unwrap());
        for l in f.lines() {
            let l = l.unwrap();
            if l.starts_with("@ ") {
                if let (Some(m), Some(s)) = (modo, giro) {
                    pasos[m] += 1;
                    con_giro[m] += usize::from(s != 0);
                }
                continue;
            }
            if let Some(v) = l.strip_prefix("jugador.ctl.ctlMode=") {
                modo = v.trim().parse().ok().filter(|&m: &usize| m < 16);
            } else if let Some(v) = l.strip_prefix("jugador.obj.spin.y=") {
                giro = v.trim().parse().ok();
            }
        }
    }
    eprintln!(
        "spin_y_por_modo: pasos con spin.y distinto de 0 por modo {con_giro:?}, de {pasos:?}"
    );
    for m in 0..16u8 {
        let (n, total) = (con_giro[usize::from(m)], pasos[usize::from(m)]);
        if sim::jugador::gira_con_la_mira(m) {
            assert!(
                !con_datos() || n > 0,
                "modo {m}: el nativo nunca gira con la mira ({total} pasos)"
            );
        } else {
            assert_eq!(
                n, 0,
                "modo {m}: el nativo gira con la mira en {n} de {total} pasos"
            );
        }
    }
}

/// Los recogibles de la escena tal como los crea el juego al cargar un mapa de partida (`game::partida::crear`: el
/// camino de verdad, sin guiones `Pickup_CreateForEntity` o con ellos `Func_Spawn`), frente a los que crea el nativo
/// en el paso 0 (`Entity_Spawn` → `SpawnEntityPickup`, level/spawn.c:111-123): la posición de su entidad 10 más arriba
/// y, con `Obj_PlaceAtEntity` (spawn.c:20-29), sus ángulos. Cada recogible del nativo tiene que estar en el mundo del
/// port, con su posición y sus tres ángulos, con los guiones y sin ellos.
#[test]
fn recogibles_de_la_escena() {
    let (mut n, mut girados) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "SpawnEntityPickup");
        if ls.is_empty() {
            continue;
        }
        let Some((nivel, esc, m)) = partida(&g) else {
            eprintln!("prueba saltada: falta el disco");
            return;
        };
        // Sin guiones (`Pickup_CreateForEntity` al empezar, el otro camino de `game::partida::crear`): los mapas de
        // la partida los tienen todos, así que se quitan para ver que salen los mismos.
        let mut sin = esc.clone();
        sin.guion.guiones.clear();
        let m2 = game::partida::crear_con(&nivel, &sin, &grabacion(&g).arranque);
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            // El objeto nuevo: el que pasa a tener esta entidad (si no se crea, no hay nada que buscar).
            let Some(o) = l.mem.iter().find_map(|x| {
                let o = x.nombre.strip_suffix(".entity")?;
                (x.despues == l.arg("entity").unwrap().valor).then(|| o.to_string())
            }) else {
                continue;
            };
            let campo = |c: &str| {
                l.mem
                    .iter()
                    .find(|x| x.nombre == format!("{o}.{c}"))
                    .and_then(|x| x.despues.numero())
                    .unwrap_or(0)
            };
            let nativo: Vec<i64> = ["pos.x", "pos.y", "pos.z", "rot.x", "rot.y", "rot.z"]
                .iter()
                .map(|c| campo(c))
                .collect();
            let buscar = |m: &sim::Mundo| {
                m.recogibles.iter().find_map(|r| {
                    let v: Vec<i64> = [r.pos.x.0, r.pos.y.0, r.pos.z.0]
                        .into_iter()
                        .chain(r.rot.iter().map(|a| a.0))
                        .map(i64::from)
                        .collect();
                    (v[0] == nativo[0] && v[2] == nativo[2]).then_some(v)
                })
            };
            assert_eq!(
                buscar(&m).as_ref(),
                Some(&nativo),
                "{donde}: el recogible de {o}, posición y ángulos"
            );
            assert_eq!(
                buscar(&m2).as_ref(),
                Some(&nativo),
                "{donde}: sin guiones, el recogible de {o}, posición y ángulos"
            );
            girados += usize::from(nativo[3..].iter().any(|&a| a != 0));
            n += 1;
        }
    }
    eprintln!("recogibles_de_la_escena: {n} recogibles ({girados} con algún ángulo)");
    assert!(!con_datos() || (n > 0 && girados > 0), "{n} {girados}");
}

/// De lado en la escalera, en LEVEL2P se sube un poco más: `Player_Control` suma 0x1000 a `vel.y` con el eje de lado
/// distinto de 0 y un tope de escalera (level2p/player.c:3122-3123; LEVEL no lo hace, level/player.c:2388-2389). La
/// grabación `escalera_level2p_12_3` (la `dig_12_3` de T9, en el repo) sube al jugador 1 por una escalera de lado desde
/// el paso 627: su posición es la del nativo (`jugadores.txt` de T9) en los pasos 620 a 640. Sin la suma, en el 627
/// sube 0x118000 en vez de 0x117000. Necesita `OPENPATTERSON_DISC`.
#[test]
fn escalera_de_lado_level2p() {
    let Some(p) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let ruta = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../grabaciones/oraculo/escalera_level2p_12_3.opgrab");
    let gr = sim::Grabacion::from_bytes(&std::fs::read(ruta).unwrap()).unwrap();
    let nivel = game::nivel::cargar_con(&mut d, &gr.arranque.nivel, &gr.arranque.partida)
        .expect("cargar el nivel");
    let mut m = game::partida::crear(&nivel, &gr.arranque);
    let esc = game::escenario::escenario(&nivel);
    // `jugadores.txt` de `dig_12_3`, el jugador 1 (`g_pPlayerObj2`) al final de cada paso: x, y, z.
    const NATIVO: [(u32, [i32; 3]); 21] = [
        (620, [-281903448, 57475072, 256252901]),
        (621, [-283369816, 57475072, 256238053]),
        (622, [-285094232, 57475072, 256238565]),
        (623, [-287064408, 57475072, 256224997]),
        (624, [-289263960, 57475072, 256208869]),
        (625, [-291672408, 57475072, 256205797]),
        (626, [-294269272, 57475072, 256190693]),
        (627, [-296501592, 56332288, 255654117]),
        (628, [-298676568, 55189504, 254916837]),
        (629, [-299410235, 54046720, 253977602]),
        (630, [-299418059, 52903936, 252847474]),
        (631, [-299434376, 51761152, 251537589]),
        (632, [-299475442, 50618368, 250060363]),
        (633, [-299492233, 49475584, 248427956]),
        (634, [-299504591, 48332800, 246652782]),
        (635, [-299533378, 47190016, 244751355]),
        (636, [-299522365, 47321088, 243850240]),
        (637, [-299510219, 47583232, 242662770]),
        (638, [-299502709, 47976448, 241205448]),
        (639, [-299498950, 48500736, 241720951]),
        (640, [-299487430, 49156096, 242027383]),
    ];
    let mut vistos = 0;
    for (i, c) in gr.comandos.iter().enumerate() {
        m.paso(&esc, c);
        let paso = i as u32 + 1;
        if let Some((_, pos)) = NATIVO.iter().find(|(p, _)| *p == paso) {
            let e = m.entidad_jugador(1).unwrap();
            assert_eq!(
                [e.pos.x.0, e.pos.y.0, e.pos.z.0],
                *pos,
                "paso {paso}: el jugador 1"
            );
            vistos += 1;
        }
        if paso >= 640 {
            break;
        }
    }
    assert_eq!(vistos, NATIVO.len());
}
