//! Tanda T3 (M01): el jugador, sus armas y el mando (`player.c`, `control.c`, `pad.c`, `builtin.c` y la parte del
//! jugador de `projectile.c`) del port frente a los vectores del nativo del decomp (`tools/nativo --vectores`).
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t3`, una
//! subcarpeta por nivel con los `<función>.txt`; su `LEEME.md` dice cómo se hacen). Sin la variable, o sin la
//! función en ninguna corrida, la prueba se salta con un aviso.
//!
//! Lo que el jugador hace paso a paso (la vista, la mira, el zum, la munición, el empujón y la causa del último
//! daño: el adaptador `CtlJugador`) se compara además en `replay oraculo` con las trazas de `grabaciones/oraculo`,
//! entre ellas `apuntar_1_1`, la de 1_1 con el jugador apuntando.

use std::path::PathBuf;

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::entidad::Handle;
use sim::jugador::{Inicio, Jugador, bajo_mira};

/// Las corridas con vectores de `nombre` (el archivo `nombre.txt`), por nombre de la carpeta (el nivel).
fn vectores(nombre: &str) -> Vec<(String, Vectores)> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&raiz)
        .map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    dirs.sort();
    for d in dirs {
        for sub in [d.join("vectores"), d.clone()] {
            if sub.join(format!("{nombre}.txt")).is_file() {
                let v = Vectores::de_carpeta(&sub, nombre).unwrap();
                out.push((d.file_name().unwrap().to_string_lossy().into_owned(), v));
                break;
            }
        }
    }
    if out.is_empty() {
        eprintln!("prueba saltada: no hay vectores de {nombre}");
    }
    out
}

/// El argumento `nombre` como entero de 32 bits.
fn arg(l: &Llamada, nombre: &str) -> i32 {
    l.arg(nombre)
        .and_then(|a| a.valor.numero())
        .unwrap_or_else(|| panic!("llamada {}: sin el argumento {nombre}", l.n)) as i32
}

/// La vuelta como entero de 32 bits.
fn vuelve(l: &Llamada) -> i32 {
    l.vuelve
        .as_ref()
        .and_then(Valor::numero)
        .unwrap_or_else(|| panic!("llamada {}: sin vuelta", l.n)) as i32
}

/// Los bytes a los que apunta el argumento `a`, antes o después (si no cambiaron, los de antes).
fn bytes<'a>(l: &'a Llamada, a: &str, despues: bool) -> &'a [u8] {
    let antes = l
        .bytes
        .get(a)
        .unwrap_or_else(|| panic!("llamada {}: sin los bytes de {a}", l.n));
    if despues {
        l.bytes_despues.get(a).unwrap_or(antes)
    } else {
        antes
    }
}

fn s32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Un campo numérico de un argumento estructura (`ctl.flags`), antes o después.
fn campo(l: &Llamada, nombre: &str, despues: bool) -> i64 {
    let (a, resto) = nombre.split_once('.').unwrap();
    let c = if despues {
        l.campos_despues(a)
    } else {
        l.campos_antes(a)
    };
    c.get(resto)
        .unwrap_or_else(|e| panic!("llamada {}: {e} ({nombre})", l.n))
}

/// Lo que dejó la llamada en la palabra `nombre` de la RAM (`mem nombre: a -> b`), si cambió.
fn mem(l: &Llamada, nombre: &str) -> Option<i64> {
    l.mem
        .iter()
        .find(|m| m.nombre == nombre)
        .and_then(|m| m.despues.numero())
}

fn jugador() -> Jugador {
    Jugador::new(
        Handle {
            indice: 0,
            generacion: 0,
        },
        Inicio::default(),
    )
}

/// Cuenta las llamadas comparadas y falla si no hubo ninguna con vectores.
fn hechas(nombre: &str, n: usize, hay: bool) {
    eprintln!("{nombre}: {n} llamadas comparadas");
    if hay {
        assert!(n > 0, "{nombre}: ninguna llamada comparada");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Daño.

/// `Player_OnDamage` (`player.c:1352-1354`): con la salud que le dejó el golpe, la esfera de límites vuelve a
/// 200 (el programa del arma la sube a 400 con el culatazo) y el tipo del causante pasa a `lastHitBy`, solo si
/// perdió salud; sin perderla, ninguna de las dos cambia. Lo hace `Jugador::perdio_vida`, que es lo que llama
/// `danar_jugador`. La causa de antes no sale en los vectores (no es del `Obj`): se pone una que no puede ser.
/// Con la ametralladora fija (los vectores de `fija_9_4`, la grabación `arma_fija_9_4`), lo de
/// `Jugador::toca_arma_fija`: la causa es el arma y la pieza 1 se apaga, sin daño.
#[test]
fn player_on_damage() {
    const NINGUNA: i32 = -12345;
    let todas = vectores("Player_OnDamage");
    let mut n = 0;
    let mut radio = 0;
    let mut fija = 0;
    for (corrida, v) in &todas {
        for l in &v.llamadas {
            let antes = campo(l, "self.health", false) as i32;
            let despues = mem(l, "jugador.health").map_or(antes, |x| x as i32);
            let tipo = campo(l, "src.type", false) as i32;
            let donde = format!("{corrida} llamada {} (paso {})", l.n, l.paso);
            if tipo == sim::arma_fija::TIPO {
                // La ametralladora fija (`player.c:1293-1310`, `1381-1383`): sin daño, la causa pasa a ser el
                // arma y la pieza 1 del jugador se apaga, se suba o no.
                let piezas = campo(l, "self.numParts", false) as usize;
                let mut j = jugador();
                j.causa = NINGUNA;
                j.armas.piezas = (0..piezas)
                    .map(|k| sim::armas::PiezaArma {
                        clase: campo(l, &format!("self.parts[{k}].kind"), false) as i32,
                        ..Default::default()
                    })
                    .collect();
                j.toca_arma_fija();
                assert_eq!(despues, antes, "{donde}: salud");
                assert_eq!(j.causa, sim::arma_fija::TIPO, "{donde}: lastHitBy");
                // Solo sale si cambió; si no, ya era el arma.
                if let Some(c) = mem(l, "jugador.ctl.lastHitBy") {
                    assert_eq!(c as i32, sim::arma_fija::TIPO, "{donde}: lastHitBy");
                }
                for (k, p) in j.armas.piezas.iter().enumerate() {
                    let nativo = campo(l, &format!("self.parts[{k}].kind"), true) as i32;
                    assert_eq!(p.clase, nativo, "{donde}: parts[{k}].kind");
                }
                fija += 1;
                n += 1;
                continue;
            }
            let mut j = jugador();
            j.armas.radio_limites = campo(l, "self.boundRadius", false) as i32;
            j.causa = NINGUNA;
            j.vida = despues;
            let perdio = j.perdio_vida(antes, tipo);
            let radio_c = mem(l, "jugador.boundRadius")
                .unwrap_or_else(|| campo(l, "self.boundRadius", false))
                as i32;
            let causa_c = mem(l, "jugador.ctl.lastHitBy").map_or(NINGUNA, |x| x as i32);
            assert_eq!(perdio, despues != antes, "{donde}");
            assert_eq!(j.armas.radio_limites, radio_c, "{donde}: boundRadius");
            // `lastHitBy` solo sale si cambió: con la misma causa que ya tenía no hay línea `mem`.
            if causa_c != NINGUNA || !perdio {
                assert_eq!(j.causa, causa_c, "{donde}: lastHitBy");
            } else {
                assert_eq!(j.causa, tipo, "{donde}: lastHitBy");
            }
            if campo(l, "self.boundRadius", false) != 200 && perdio {
                radio += 1;
            }
            n += 1;
        }
    }
    eprintln!("player_on_damage: {radio} con la esfera a 400, {fija} con la ametralladora fija");
    hechas("Player_OnDamage", n, !todas.is_empty());
}

// ---------------------------------------------------------------------------------------------------------
// Giro.

/// `PlayerScale` (`player.c:2323`): el giro rebajado por la mira telescópica (`PL_SCOPE_MASK`), la mira móvil
/// (`PlayerScaleAim` en los modos 0 y 1, con `PL_SLOW_AIM`) o el enemigo bajo la mira (`PL_ON_ENEMY`, más con
/// `PL_ENEMY_FAR`), con `Jugador::escala`. El port no tiene FAST AIM: `PL_SLOW_AIM` va siempre (lo pone
/// `PlayerApplyOptions` con las opciones de serie).
#[test]
fn player_scale() {
    let todas = vectores("PlayerScale");
    let mut n = 0;
    for (corrida, v) in &todas {
        for l in &v.llamadas {
            let flags = campo(l, "ctl.flags", false) as i32;
            let modo = campo(l, "ctl.ctlMode", false) as u8;
            assert_ne!(
                flags & 0x8_0000,
                0,
                "{corrida} llamada {}: sin PL_SLOW_AIM",
                l.n
            );
            let entra = s32(bytes(l, "v", false), 0);
            let sale = s32(bytes(l, "v", true), 0);
            let mut j = jugador();
            j.armas.mira = flags & 0x100 != 0;
            j.sobre_enemigo = if flags & 0x10_0000 != 0 {
                bajo_mira::ENEMIGO | if flags < 0 { bajo_mira::LEJOS } else { 0 }
            } else {
                0
            };
            assert_eq!(
                j.escala(modo, entra),
                sale,
                "{corrida} llamada {} (paso {}): modo {modo} flags {flags:#X} v {entra}",
                l.n,
                l.paso
            );
            n += 1;
        }
    }
    hechas("PlayerScale", n, !todas.is_empty());
}

// ---------------------------------------------------------------------------------------------------------
// Distancias.

/// `inl_DistXZ` (`player.c`): |dx| + |dz| − mín/2, con `proyectil::distancia_xz`.
#[test]
fn inl_dist_xz() {
    let todas = vectores("inl_DistXZ");
    let mut n = 0;
    for (corrida, v) in &todas {
        for l in &v.llamadas {
            let (dx, dz) = (arg(l, "dx"), arg(l, "dz"));
            assert_eq!(
                sim::proyectil::distancia_xz([0; 3], [dx, 0, dz]),
                vuelve(l),
                "{corrida} llamada {}",
                l.n
            );
            n += 1;
        }
    }
    hechas("inl_DistXZ", n, !todas.is_empty());
}

/// `inl_DistVec` (`player.c`): el eje mayor más un cuarto de los otros dos, con `proyectil::distancia_aprox`.
#[test]
fn inl_dist_vec() {
    let todas = vectores("inl_DistVec");
    let mut n = 0;
    for (corrida, v) in &todas {
        for l in &v.llamadas {
            let b = bytes(l, "d", false);
            let d = [s32(b, 0), s32(b, 4), s32(b, 8)];
            assert_eq!(
                sim::proyectil::distancia_aprox(d),
                vuelve(l),
                "{corrida} llamada {}: {d:?}",
                l.n
            );
            n += 1;
        }
    }
    hechas("inl_DistVec", n, !todas.is_empty());
}

/// `inl_ToSV` (`player.c:36`): el `VECTOR` 16.16 a unidades en un `SVECTOR` (`>> 16`, y `setVector` se queda con
/// los 16 bits bajos), con `proyectil::unidades`; el cuarto `s16` (`pad`) no se toca.
#[test]
fn inl_to_sv() {
    let todas = vectores("inl_ToSV");
    let mut n = 0;
    for (corrida, v) in &todas {
        for l in &v.llamadas {
            let b = bytes(l, "v", false);
            let p = sim::fijo::Vec3Fx {
                x: sim::fijo::Fx(s32(b, 0)),
                y: sim::fijo::Fx(s32(b, 4)),
                z: sim::fijo::Fx(s32(b, 8)),
            };
            let (antes, despues) = (bytes(l, "s", false), bytes(l, "s", true));
            let s16 = |b: &[u8], o: usize| i16::from_le_bytes([b[o], b[o + 1]]);
            let u = sim::proyectil::unidades(p);
            assert_eq!(
                u.map(|c| c as i16),
                [s16(despues, 0), s16(despues, 2), s16(despues, 4)],
                "{corrida} llamada {}",
                l.n
            );
            assert_eq!(
                s16(despues, 6),
                s16(antes, 6),
                "{corrida} llamada {}: pad",
                l.n
            );
            n += 1;
        }
    }
    hechas("inl_ToSV", n, !todas.is_empty());
}

/// La mira de la partida a dos (LEVEL2P: `Player_Control`, `Player_CenterCrosshair`, `PlayerApplyOptions`): con
/// la grabación `apuntar_level2p_12_1` (`level2p_12_1` con el jugador 0 apuntando, moviendo la mira con la cruceta
/// y con el stick izquierdo), el `crossX`, `crossY`, `crossRangeX` y `crossRangeY` del port son los del
/// `PlayerCtl` del nativo en todos los pasos. Necesita `OPENPATTERSON_DISC`.
#[test]
fn mira_level2p() {
    let Some(inf) = frente_al_nativo("apuntar_level2p_12_1") else {
        return;
    };
    let mira = campos(&inf, "jugador.ctl.");
    assert!(inf.pasos > 1700, "{} pasos", inf.pasos);
    assert!(
        mira.is_empty(),
        "{}",
        mira.join(
            "
"
        )
    );
    eprintln!("mira_level2p: {} pasos con la mira igual", inf.pasos);
}

/// El stick de andar mueve la mira o la vista apuntando, sin triángulo. Con la cruceta y el stick del cabeceo a 0,
/// `CtlAxisValueWith(pad, 0, 2, 1)` lee el stick de andar con la configuración del cabeceo, que no lleva botón
/// (`CtlLoadScheme`, `control.c:415`). Lo hacen `PlayerAxisWith` (`player.c:2285-2293`), con la mira móvil, y
/// `PlayerAxisWithFlag` (:2296-2305), en los demás modos con `PL_AIMING`. Dos grabaciones de `nivel_1_1`, con R2
/// y el stick izquierdo al tope, adelante y atrás, sin triángulo:
/// - `apuntar_stick_1_1`: apuntando como `apuntar_1_1` y, entre los pasos 630 y 690, con el stick. La mira sube,
///   llega al borde y la vista cabecea.
/// - `lanzar_stick_1_1`: 400 pasos quieto; cambia a la granada (paso 60) y apunta (120 a 260), con el stick entre
///   150 y 230. La vista cabecea (`PlayerAxisWithFlag`, modo de lanzar).
///
/// En el nativo `pitch` cambia en el tramo del stick; el port da la misma mira y la misma vista en todos los pasos
/// (`crossX/Y`, `pitch` y `yaw`). Necesita `OPENPATTERSON_DISC`.
#[test]
fn mira_stick() {
    for (nombre, tramo, pasos) in [
        ("apuntar_stick_1_1", 630..690, 1700),
        ("lanzar_stick_1_1", 150..230, 390),
    ] {
        let Some(inf) = frente_al_nativo(nombre) else {
            return;
        };
        let carpeta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
        let nativo = std::fs::read_to_string(carpeta.join(format!("{nombre}.nativo"))).unwrap();
        // Los pasos del tramo del stick en que el nativo cambia el cabeceo de la vista.
        let mut paso = 0;
        let mut cabecea = 0;
        for l in nativo.lines() {
            if let Some(p) = l.strip_prefix("@ ") {
                paso = p.trim().parse().unwrap_or(0);
            } else if tramo.contains(&paso) && l.starts_with("jugador.ctl.pitch=") {
                cabecea += 1;
            }
        }
        assert!(
            cabecea > 40,
            "{nombre}: el stick no cabecea la vista en el nativo ({cabecea} pasos)"
        );
        let mut mira = Vec::new();
        for c in ["cross", "pitch", "yaw"] {
            mira.extend(campos(&inf, &format!("jugador.ctl.{c}")));
        }
        // En `apuntar_stick_1_1` el soldado de delante ya va distinto desde el paso 395 (en el nativo lanza una
        // granada; en el port, no): en el nativo, agachado, su esfera baja a 60 sobre los pies al dibujarse (paso
        // 560) y la recta de la mira (`Player_UpdateAim`) no la corta; en el port, de pie, la corta en el 573 y
        // `PL_ON_ENEMY` frena el giro desde el 574. La guiñada de después no es de la mira: la mira y el cabeceo
        // siguen iguales en toda la grabación.
        if nombre == "apuntar_stick_1_1" {
            mira.retain(|m| {
                !m.starts_with("jugador.ctl.yaw:")
                    || m.split_whitespace()
                        .nth(2)
                        .and_then(|p| p.parse::<u32>().ok())
                        .is_none_or(|p| p < 574)
            });
        }
        assert!(inf.pasos > pasos, "{nombre}: {} pasos", inf.pasos);
        assert!(
            mira.is_empty(),
            "{nombre}: {}",
            mira.join(
                "
"
            )
        );
        eprintln!(
            "mira_stick: {nombre}, {} pasos con la mira y la vista iguales ({cabecea} cabeceando con el stick)",
            inf.pasos
        );
    }
}

/// En LEVEL2P las estadísticas del nivel (`g_LevelShots`, `g_LevelMelee`, `g_LevelKills`, `g_LevelHitsTaken`…) se
/// quedan en 0: `Player_CountMelee` no suma `g_LevelMelee`, `Player_AddKills` solo lleva las bajas de cada jugador
/// y `Obj_Hurt` no llama a `Player_CountHitTaken`. En `level2p_12_1` y `apuntar_level2p_12_1` el jugador dispara
/// y golpea, y ninguna cambia. Necesita `OPENPATTERSON_DISC`.
#[test]
fn estadisticas_level2p() {
    for nombre in ["level2p_12_1", "apuntar_level2p_12_1"] {
        let Some(inf) = frente_al_nativo(nombre) else {
            return;
        };
        let g = campos(&inf, "g.g_Level");
        assert!(
            g.is_empty(),
            "{nombre}: {}",
            g.join(
                "
"
            )
        );
    }
}

/// La comparación del port con el nativo en la grabación `nombre` de `grabaciones/oraculo` (como `replay oraculo`),
/// si hay `OPENPATTERSON_DISC`.
fn frente_al_nativo(nombre: &str) -> Option<oraculo::comparar::Informe> {
    let Some(imagen) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return None;
    };
    let carpeta = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let g = sim::Grabacion::from_bytes(
        &std::fs::read(carpeta.join(format!("{nombre}.opgrab"))).unwrap(),
    )
    .unwrap();
    let nativo = std::fs::read_to_string(carpeta.join(format!("{nombre}.nativo"))).unwrap();
    let mut disco = disc::open_path(std::path::Path::new(&imagen)).unwrap();
    let port = oraculo::correr::port(&mut disco, &g).unwrap();
    Some(oraculo::comparar::comparar(&nativo, &port).unwrap())
}

/// Los campos que empiezan por `prefijo` que difieren en algún paso, con su primera diferencia.
fn campos(inf: &oraculo::comparar::Informe, prefijo: &str) -> Vec<String> {
    inf.por_campo
        .iter()
        .filter(|(k, _)| k.starts_with(prefijo))
        .map(|(k, (d, n))| format!("{k}: {d} ({n} pasos)"))
        .collect()
}

/// `Player_Stand` (`player.c:47-90`): las 99 llamadas del nativo son de `Player_Reset` y `PlayerApplyOptions`,
/// con el jugador de pie. Con `pad` ≥ 0, la altura queda en la de pie (240), el centro de la esfera de límites
/// en −100 y el ojo en −240: lo de `Jugador::levantarse` (`ALTURA`, `CENTRO_DE_PIE` y `OJO`), con los ejes de
/// andar y de lado a su escala de siempre. Con `pad` −1 (el primer `Player_Reset`, antes de `Player_Init`) la
/// altura queda en `standHeight`, que aún es 0: en la siguiente llamada, del mismo paso, ya es 240 (el port la
/// pone de una vez en `Jugador::new`).
#[test]
fn player_stand() {
    let todas = vectores("Player_Stand");
    let mut n = 0;
    for (corrida, v) in &todas {
        // El ojo solo sale si cambia: el último que se vio.
        let mut ojo: Option<i32> = None;
        for (k, l) in v.llamadas.iter().enumerate() {
            let donde = format!("{corrida} llamada {} (paso {})", l.n, l.paso);
            let alto = campo(l, "obj.height", true) as i32;
            let centro = campo(l, "obj.boundLocal.vy", true) as i32;
            if let Some(o) = mem(l, "jugador.ctl.eyeHeightGoal") {
                ojo = Some(o as i32);
            }
            assert_eq!(
                centro,
                sim::objetos::CENTRO_DE_PIE,
                "{donde}: boundLocal.vy"
            );
            if arg(l, "pad") < 0 {
                assert_eq!(alto, 0, "{donde}: height");
                let s = v.llamadas.get(k + 1).expect("otra llamada");
                assert_eq!(s.paso, l.paso, "{donde}: la siguiente");
                assert_eq!(
                    campo(s, "obj.height", false) as i32 >> 16,
                    sim::jugador::ALTURA,
                    "{donde}: la siguiente"
                );
                n += 1;
                continue;
            }
            let mut j = jugador();
            // Agachado antes, para que levantarse tenga qué cambiar.
            j.agachado = true;
            j.altura = sim::jugador::ALTURA_AGACHADO;
            j.ojo_meta = sim::jugador::OJO_AGACHADO;
            let base = j.ejes.map(|e| e.max);
            for e in &mut j.ejes[..2] {
                e.max >>= 2;
            }
            j.levantarse();
            assert!(!j.agachado, "{donde}");
            assert_eq!(j.altura, alto >> 16, "{donde}: height");
            assert_eq!(
                j.ojo_meta,
                ojo.expect("eyeHeightGoal"),
                "{donde}: eyeHeightGoal"
            );
            assert_eq!(j.ejes.map(|e| e.max), base, "{donde}: escala de los ejes");
            let pie = sim::objetos::limites(
                &j,
                &sim::entidad::Entidad {
                    pos: Default::default(),
                    rot: Default::default(),
                    modelo: None,
                    anim: None,
                    blanco: None,
                },
            );
            assert_eq!(i32::from(pie[1]), centro, "{donde}: boundLocal.vy");
            n += 1;
        }
    }
    hechas("Player_Stand", n, !todas.is_empty());
}
