//! Tanda T9 (M08 y M09): los recogibles y los potenciadores de la partida a dos de LEVEL2P (`src/level2p/powerup.c`,
//! `src/level2p/pickup.c`, `SpawnEntityPickup` de `src/level/spawn.c` y `SoundQueue_Push` de `src/level/sound.c`)
//! del port frente al nativo del decomp (`tools/nativo`, `nativo_level2p`), llamada a llamada.
//!
//! Los datos del nativo no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t9`, una
//! subcarpeta por grabación con su `.opgrab` y los `vectores/<función>.txt`). Sin la variable o sin el disco
//! (`OPENPATTERSON_DISC`), las pruebas se saltan con un aviso. Las corridas hechas con `--vectores-ctl` dan el
//! `PickupCtl` de cada recogible (`*obj.ctl.index`, `u`, `timer`, `respawn`…); en las demás la clase del recogible sale
//! de su esfera de límites (`boundLocal`, `boundRadius`), si solo una clase de la partida la tiene.
//!
//! Cada prueba toma las entradas de cada llamada del nativo (los argumentos, lo que señalan antes y el `ctl` del
//! recogible), las pone en el estado del port que crea el juego con el arranque de la grabación
//! (`game::partida::crear`), corre lo que hace el port en su lugar y compara lo que devuelve o deja con lo del nativo
//! después.

use std::path::{Path, PathBuf};

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::fijo::{Angulo, Fx, Vec3Fx};
use sim::recogible::{Efecto, Recogible};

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
/// mínimo de comparaciones.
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

/// Un campo numérico antes de la llamada, si lo trae (los del `ctl` solo salen tipados).
fn antes_si(l: &Llamada, campo: &str) -> Option<i64> {
    let (a, c) = campo.split_once('.').unwrap();
    l.campos_antes(a).get(c).ok()
}

/// Un número de un argumento.
fn num(l: &Llamada, arg: &str) -> i64 {
    l.arg(arg).unwrap().valor.numero().unwrap()
}

/// La vuelta numérica de una llamada (un puntero no nulo cuenta como 1).
fn vuelta(l: &Llamada) -> i64 {
    match l.vuelve.as_ref() {
        Some(Valor::Numero(n)) => *n,
        Some(_) => 1,
        None => panic!("paso {}: sin vuelta", l.paso),
    }
}

/// El valor de un campo puntero o función antes y después (`*obj.onUpdate`, `despues *obj.onUpdate`).
fn funcion_despues(l: &Llamada, campo: &str) -> Option<String> {
    let v = l.despues.get(campo).or_else(|| l.antes.get(campo))?;
    match v {
        Valor::Funcion(f) => Some(f.clone()),
        _ => None,
    }
}

/// El valor que dejó la llamada en una palabra de la memoria por su nombre exacto (`g.g_Texts[4].x`).
fn mem<'a>(l: &'a Llamada, nombre: &str) -> Option<&'a Valor> {
    l.mem
        .iter()
        .find(|m| m.nombre.split(" (").next() == Some(nombre))
        .map(|m| &m.despues)
}

/// La grabación del port de una carpeta (`<carpeta>/<carpeta>.opgrab`).
fn grabacion(g: &str) -> sim::Grabacion {
    let p = carpeta(g).join(format!("{g}.opgrab"));
    sim::Grabacion::from_bytes(
        &std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// El nivel, el escenario y el mundo recién creado del arranque de una grabación, como los hace el juego, tras su
/// primer paso (en el que los jugadores sacan sus armas). None sin disco.
fn partida(g: &str) -> Option<(game::nivel::Nivel, sim::escenario::Escenario, sim::Mundo)> {
    let p = std::env::var_os("OPENPATTERSON_DISC")?;
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let gr = grabacion(g);
    let o = &gr.arranque.partida;
    let nivel = game::nivel::cargar_con(&mut d, &gr.arranque.nivel, o).expect("cargar el nivel");
    let mut mundo = game::partida::crear(&nivel, &gr.arranque);
    let esc = game::escenario::escenario(&nivel);
    mundo.paso(&esc, &[sim::Comando::default(); 2]);
    Some((nivel, esc, mundo))
}

/// El jugador del objeto `obj[H]` de un argumento: el 0 es `g_pPlayerObj` (el primero que se crea) y el 1 el otro.
fn jugador_de(l: &Llamada, arg: &str, primero: &str) -> usize {
    let Valor::Puntero(t) = &l.arg(arg).unwrap().valor else {
        panic!("{arg} no es un objeto");
    };
    usize::from(t != primero)
}

/// El handle (`obj[H]`) del jugador 0 en una grabación: el del primer `Player_Init`.
fn primer_jugador(g: &str) -> String {
    let l = llamadas(g, "Player_Init");
    let Valor::Puntero(t) = &l[0].arg("obj").unwrap().valor else {
        panic!("Player_Init sin objeto");
    };
    t.clone()
}

macro_rules! sin_disco {
    () => {{
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }};
}

// ---------------------------------------------------------------------------------------------------------
// Ayudas de los recogibles.

/// Las banderas de `Powerup_CanTake` (powerup.c:114): `OBJ_DELETED | OBJ_DEAD | OBJ_BROKEN`.
const NO_COGE: i64 = 0x8_0000 | 0x2000_0000 | 0x10_0000;
/// `OBJ_DELETED`: lo pone `Obj_Delete`.
const BORRADO: i64 = 0x8_0000;

/// `-1` del nativo (sin fin, no reaparece) frente a `None` del port.
fn opcion(v: i64) -> Option<u16> {
    (v != -1).then_some(v as u16)
}

fn de_opcion(o: Option<u16>) -> i64 {
    o.map_or(-1, i64::from)
}

/// Un recogible de partida del port de la clase `clase` en la posición del objeto `arg` de la llamada.
fn recogible(l: &Llamada, arg: &str, clase: u8) -> Recogible {
    let c = l.campos_antes(arg);
    let k = |e: &str| Fx(c.get(e).unwrap() as i32);
    Recogible {
        clase,
        pos: Vec3Fx::new(k("pos.x"), k("pos.y"), k("pos.z")),
        rot: [Angulo(0); 3],
        cantidad: 0,
        entidad: None,
        modelo: None,
        centro: None,
        partida: true,
        cuenta: None,
        vida: None,
        reaparece: None,
        oculto: 0,
        cayendo: false,
        dueno: None,
        suelta: Vec::new(),
    }
}

/// La clase del recogible `obj` de una llamada: la de su `ctl` (`index`) si está tipado o, si no, la única de las del
/// escenario que cumple `filtro` y tiene su esfera de límites (`boundLocal`, `boundRadius`, que `Pickup_Create` saca
/// del modelo de la clase como `game::escenario`).
fn clase_de(
    l: &Llamada,
    esc: &sim::escenario::Escenario,
    filtro: impl Fn(Efecto) -> bool,
) -> Option<u8> {
    if let Some(k) = antes_si(l, "obj.ctl.index") {
        return Some(k as u8);
    }
    let centro = [
        antes(l, "obj.boundLocal.vx"),
        antes(l, "obj.boundLocal.vy"),
        antes(l, "obj.boundLocal.vz"),
    ];
    let radio = antes(l, "obj.boundRadius");
    let mut v = esc.recogibles.iter().enumerate().filter(|(_, c)| {
        filtro(c.efecto) && c.centro.map(i64::from) == centro && i64::from(c.radio) == radio
    });
    match (v.next(), v.next()) {
        (Some((k, _)), None) => Some(k as u8),
        _ => None,
    }
}

/// Lo que deja en `PickupCtl.timer` el recogible del port: lo que le queda escondido o, a la vista, de vida (−1, sin
/// fin). Borrado (`Powerup_Taken` sin reaparición), ninguno.
fn temporizador(m: &sim::Mundo) -> Option<i64> {
    let r = m.recogibles.first()?;
    Some(if r.oculto > 0 {
        i64::from(r.oculto)
    } else {
        de_opcion(r.cuenta)
    })
}

// ---------------------------------------------------------------------------------------------------------
// Las voces que encienden (`g_Voices`).

/// Los campos de una voz de `g_Voices` que escribe `Sound_Play` (sound.c:299-320) y que el port lleva en su
/// [`sim::sonido::Sonido`]. Lo demás es de la voz y no del sonido: `volume` es `baseVolume << 7` con tope
/// (sound.c:301-304); `age`, `fadeN`, `fadeOut` y `fadeI` se ponen a 0, o a lo que dice la voz libre
/// (`Sound_FindFreeVoice`); `x`, `y` y `z` son la posición del emisor (`pos >> 16`, sound.c:323), que `Sound_Update`
/// vuelve a tomar de él en cada paso (sound.c:111-115).
const CAMPOS_VOZ: [&str; 10] = [
    "snd",
    "bank",
    "baseVolume",
    "volRand",
    "pitch",
    "pitchRand",
    "loop",
    "range",
    "flags",
    "obj",
];

/// Las voces que hace sonar la llamada (las de los bits que enciende en `g_KeyOnMask` o, sin ellos, las entradas de
/// `g_Voices` cuya muestra cambia), cada una con los [`CAMPOS_VOZ`] que trae la memoria: solo lo que cambia, así que
/// una voz que vuelve a sonar con la misma muestra no trae `snd`.
fn voces_escritas(l: &Llamada) -> Vec<Vec<(&'static str, i64)>> {
    let nombre = |x: &oraculo::vectores::Mem| x.nombre.split(" (").next().unwrap_or("").to_string();
    let mascara = l
        .mem
        .iter()
        .find(|x| nombre(x) == "g.g_KeyOnMask")
        .and_then(|x| Some(x.despues.numero()? & !x.antes.numero()?))
        .unwrap_or(0);
    let mut indices: Vec<String> = (0..32)
        .filter(|i| mascara >> i & 1 != 0)
        .map(|i| i.to_string())
        .collect();
    if indices.is_empty() {
        indices = l
            .mem
            .iter()
            .filter_map(|x| {
                nombre(x)
                    .strip_prefix("g.g_Voices[")?
                    .strip_suffix("].snd")
                    .map(str::to_string)
            })
            .collect();
    }
    indices
        .iter()
        .map(|i| {
            let prefijo = format!("g.g_Voices[{i}].");
            l.mem
                .iter()
                .filter_map(|x| {
                    let n = nombre(x);
                    let c = CAMPOS_VOZ
                        .iter()
                        .find(|&&c| n.strip_prefix(&prefijo) == Some(c))?;
                    Some((*c, x.despues.numero()?))
                })
                .collect()
        })
        .collect()
}

/// Compara las voces que enciende el nativo en la llamada ([`voces_escritas`]) con los sonidos del port `port`: tantas
/// como sonidos, y cada voz con un sonido distinto en todos los campos que trae (el orden de las voces en `g_Voices`
/// no es el de los `Sound_Play`: se busca el emparejamiento). El emisor (`obj`, el handle del objeto) se compara como
/// el jugador: el del nativo con `jugador_nativo` y el del port, el de `entidades` (la entidad de cada jugador) que
/// es su emisor. Suma a `campos` los campos comparados y devuelve las voces.
fn comparar_voces(
    port: &[sim::sonido::Sonido],
    l: &Llamada,
    entidades: &[sim::entidad::Handle],
    jugador_nativo: &dyn Fn(i64) -> usize,
    donde: &str,
    campos: &mut std::collections::BTreeMap<&'static str, usize>,
) -> usize {
    let nativo: Vec<Vec<(&str, i64)>> = voces_escritas(l)
        .into_iter()
        .map(|v| {
            v.into_iter()
                .map(|(c, x)| {
                    if c == "obj" {
                        (c, jugador_nativo(x) as i64)
                    } else {
                        (c, x)
                    }
                })
                .collect()
        })
        .collect();
    let del_port: Vec<[(&str, i64); 10]> = port
        .iter()
        .map(|s| {
            let j = s
                .emisor
                .and_then(|h| entidades.iter().position(|&e| e == h))
                .map_or(-1, |j| j as i64);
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
                ("obj", j),
            ]
        })
        .collect();
    assert_eq!(
        nativo.len(),
        del_port.len(),
        "{donde}: las voces del nativo {nativo:?} y los sonidos del port {del_port:?}"
    );
    let casa = |i: usize, j: usize| {
        nativo[i]
            .iter()
            .all(|(c, x)| del_port[j].iter().any(|(k, p)| k == c && p == x))
    };
    fn emparejar(i: usize, asig: &mut Vec<usize>, casa: &dyn Fn(usize, usize) -> bool) -> bool {
        let n = asig.len();
        if i == n {
            return true;
        }
        for j in 0..n {
            if !asig[..i].contains(&j) && casa(i, j) {
                asig[i] = j;
                if emparejar(i + 1, asig, casa) {
                    return true;
                }
            }
        }
        false
    }
    let mut asig = vec![usize::MAX; nativo.len()];
    assert!(
        emparejar(0, &mut asig, &casa),
        "{donde}: las voces del nativo {nativo:?} no casan con los sonidos del port {del_port:?}"
    );
    for v in &nativo {
        for &(c, _) in v {
            *campos.entry(c).or_insert(0) += 1;
        }
    }
    nativo.len()
}

// ---------------------------------------------------------------------------------------------------------
// Al tocarlos: `Powerup_OnTouchHealth`, `Powerup_OnTouchAmmo`, `Powerup_CanTake`, `Powerup_Taken`,
// `Powerup_Announce`.

/// `Powerup_OnTouchHealth` (powerup.c:118): con el que lo toca vivo (`Powerup_CanTake`) y sin la salud llena, le suma
/// la del recogible (`u.health`) hasta 0x200000 (32, powerup.c:131, el tope fijo del C, que es el `maxHealth` de la
/// partida: se comprueba en cada llamada) y lo coge (vuelve 1); con la salud llena no lo coge (vuelve 0) y no la
/// toca. El port: [`sim::Mundo::tocar_partida`] con el jugador de la llamada (su salud y su salud llena de antes) y un
/// recogible de la clase del de la llamada; lo coge si lo esconde o lo borra (`Powerup_Taken`), y entonces su
/// temporizador es la reaparición del `ctl`. Los muertos no llegan a tocarlo en el port
/// ([`sim::recogible::puede_coger`] en `Mundo::recoger`). Se exige que haya llamadas que lo cogen, alguna que llega
/// al tope y alguna con la salud llena. Y la voz del anuncio (la del `Powerup_Announce` anidado) que suena en el port
/// al tocarlo frente a la que enciende el nativo en `g_Voices` ([`comparar_voces`], todos los campos que trae la
/// memoria), o que ninguno suena si no lo coge (con el muerto, que el nativo no suena); tiene que haber 10 o más.
#[test]
fn powerup_on_touch_health() {
    let (mut n, mut cogidos, mut topes, mut llenos, mut muertos, mut sin_clase) =
        (0, 0, 0, 0, 0, 0);
    let mut voces = 0;
    let mut campos = std::collections::BTreeMap::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_OnTouchHealth");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let vuelve = vuelta(l);
            let (vida, vida_max) = (antes(l, "other.health"), antes(l, "other.maxHealth"));
            assert_eq!(
                vida_max, 0x20_0000,
                "{donde}: el tope fijo del C es la salud llena"
            );
            if antes(l, "other.flags") & NO_COGE != 0 {
                assert!(
                    !sim::recogible::puede_coger(true, Efecto::Salud(0)),
                    "{donde}"
                );
                assert_eq!(
                    (vuelve, despues(l, "other.health")),
                    (0, vida),
                    "{donde}: muerto"
                );
                assert!(voces_escritas(l).is_empty(), "{donde}: muerto, sin voz");
                muertos += 1;
                n += 1;
                continue;
            }
            let k = jugador_de(l, "other", &p0);
            // Con la salud llena el port no mira la clase: cualquiera de salud vale.
            let clase = clase_de(l, &esc, |e| matches!(e, Efecto::Salud(_))).or_else(|| {
                (vida == vida_max)
                    .then(|| {
                        esc.recogibles
                            .iter()
                            .position(|c| matches!(c.efecto, Efecto::Salud(_)))
                    })
                    .flatten()
                    .map(|k| k as u8)
            });
            let Some(clase) = clase else {
                sin_clase += 1;
                continue;
            };
            let Efecto::Salud(s) = esc.recogibles[usize::from(clase)].efecto else {
                panic!("{donde}: la clase {clase} no es de salud");
            };
            // Tipado, la salud que da (`u.health`, que el nativo escribe como `u.fx`) es la de la clase.
            if let (Some(t), Some(p)) = (
                antes_si(l, "obj.ctl.u.fx.time"),
                antes_si(l, "obj.ctl.u.fx.param"),
            ) {
                assert_eq!(i64::from(s), (p << 16) | (t & 0xFFFF), "{donde}: u.health");
            }
            let respawn = antes_si(l, "obj.ctl.respawn");
            let mut mm = m.clone();
            let mut r = recogible(l, "obj", clase);
            r.reaparece = respawn.map_or(Some(1), opcion);
            mm.recogibles = vec![r];
            let j = &mut mm.jugadores[k];
            (j.vida, j.vida_max, j.muerte) = (vida as i32, vida_max as i32, 0);
            mm.sonidos.clear();
            let sigue = mm.tocar_partida(&esc, k, 0);
            let cogido = !sigue || mm.recogibles[0].oculto > 0;
            assert_eq!(
                (i64::from(cogido), i64::from(mm.jugadores[k].vida)),
                (vuelve, despues(l, "other.health")),
                "{donde}: salud {vida:#x}/{vida_max:#x} + {s:#x} (clase {clase})"
            );
            // La voz del anuncio (`Powerup_Announce` anidado), o ninguna si no lo coge.
            let h = antes(l, "other.handle");
            let entidades: Vec<_> = mm.jugadores.iter().map(|j| j.entidad).collect();
            voces += comparar_voces(
                &mm.sonidos,
                l,
                &entidades,
                &|x| if x == h { k } else { 1 - k },
                &donde,
                &mut campos,
            );
            if cogido && let Some(rs) = respawn {
                if rs == -1 {
                    assert!(mm.recogibles.is_empty(), "{donde}: se borra");
                } else {
                    assert_eq!(
                        temporizador(&mm),
                        Some(despues(l, "obj.ctl.timer")),
                        "{donde}"
                    );
                }
            }
            if vuelve == 1 {
                cogidos += 1;
                if vida + i64::from(s) > 0x20_0000 {
                    topes += 1;
                }
            }
            if vida == vida_max {
                llenos += 1;
            }
            n += 1;
        }
    }
    eprintln!(
        "powerup_on_touch_health: {n} llamadas ({cogidos} lo cogen, {topes} llegan al tope, {llenos} con la salud \
         llena, {muertos} muertos; {sin_clase} sin clase; {voces} voces comparadas); campos de la voz escritos y \
         comparados: {campos:?}"
    );
    if con_datos() {
        assert!(
            n >= 90 && cogidos >= 1 && topes >= 1 && llenos >= 50,
            "{n} {cogidos} {topes} {llenos}"
        );
        let c = |k: &str| campos.get(k).copied().unwrap_or(0);
        assert!(
            voces >= 10
                && c("snd") >= 10
                && c("bank") >= 5
                && c("baseVolume") >= 8
                && c("pitchRand") >= 10
                && c("obj") >= 10,
            "{voces} {campos:?}"
        );
    }
}

/// `Powerup_OnTouchAmmo` (powerup.c:145): da la munición de la clase (`u.ammo.count`) a la ranura de la partida con su
/// arma (`Player_AddAmmo`: sin el arma, la cantidad tal cual; con ella, sumada hasta el máximo), aunque esté llena, y
/// lo coge. El port: [`sim::Mundo::tocar_partida`] con la munición, la munición máxima, los cargadores y la ranura del
/// jugador de antes de la llamada; se comparan la vuelta y la munición de todas las ranuras después. Y las voces que
/// suenan en el port al tocarlo (la de recargar el arma de esa ranura, de `Player_AddAmmo`: `Sound_Play(bank,
/// reloadSnd, obj, 0x10000, 0, 0x7FFF, 0, 0, 0, 0, flags)`, projectile.c:72; y la del anuncio, del `Powerup_Announce`
/// anidado) frente a las que enciende el nativo en `g_Voices` ([`comparar_voces`], todos los campos que trae la
/// memoria); tiene que haber 300 o más. La recarga es la del `g_Weapons` de LEVEL2P (`Tables2p::weapons`): con la de
/// LEVEL, las armas 6 y 8 sonaban la muestra 1 del banco del modelo y no la 11 o la 3 del banco 2.
#[test]
fn powerup_on_touch_ammo() {
    let (mut n, mut cogidos, mut sin_clase, mut voces) = (0, 0, 0, 0);
    let mut campos = std::collections::BTreeMap::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_OnTouchAmmo");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let vuelve = vuelta(l);
            if antes(l, "other.flags") & NO_COGE != 0 {
                assert!(
                    !sim::recogible::puede_coger(true, Efecto::Municion(0)),
                    "{donde}"
                );
                assert_eq!(vuelve, 0, "{donde}: muerto");
                assert!(voces_escritas(l).is_empty(), "{donde}: muerto, sin voz");
                n += 1;
                continue;
            }
            let Some(clase) = clase_de(l, &esc, |e| matches!(e, Efecto::Municion(_))) else {
                sin_clase += 1;
                continue;
            };
            let c = &esc.recogibles[usize::from(clase)];
            let Efecto::Municion(t) = c.efecto else {
                panic!("{donde}: la clase {clase} no es de munición");
            };
            if let (Some(cuenta), Some(p)) = (
                antes_si(l, "obj.ctl.u.fx.time"),
                antes_si(l, "obj.ctl.u.fx.param"),
            ) {
                assert_eq!(
                    (i64::from(c.cantidad), i64::from(t)),
                    (cuenta, p & 0xFF),
                    "{donde}: u.ammo"
                );
            }
            let k = jugador_de(l, "other", &p0);
            let mut mm = m.clone();
            let mut r = recogible(l, "obj", clase);
            r.reaparece = antes_si(l, "obj.ctl.respawn").map_or(Some(1), opcion);
            mm.recogibles = vec![r];
            let a = &mut mm.jugadores[k].armas;
            for i in 0..a.municion.len() {
                a.municion[i] = antes(l, &format!("other.ctl.ammo[{i}]")) as i16;
                a.municion_max[i] = antes(l, &format!("other.ctl.ammoMax[{i}]")) as i16;
                a.cargador[i] = antes(l, &format!("other.ctl.clip[{i}]")) as i16;
            }
            a.ranura = antes(l, "other.ctl.slot") as u8;
            mm.jugadores[k].muerte = 0;
            mm.sonidos.clear();
            let sigue = mm.tocar_partida(&esc, k, 0);
            let cogido = !sigue || mm.recogibles[0].oculto > 0;
            assert_eq!(i64::from(cogido), vuelve, "{donde}");
            let h = antes(l, "other.handle");
            let entidades: Vec<_> = mm.jugadores.iter().map(|j| j.entidad).collect();
            voces += comparar_voces(
                &mm.sonidos,
                l,
                &entidades,
                &|x| if x == h { k } else { 1 - k },
                &donde,
                &mut campos,
            );
            let a = &mm.jugadores[k].armas;
            for (i, &m) in a.municion.iter().enumerate() {
                assert_eq!(
                    i64::from(m),
                    despues(l, &format!("other.ctl.ammo[{i}]")),
                    "{donde}: munición de la ranura {i} (clase {clase}, arma {t})"
                );
            }
            if vuelve == 1 {
                cogidos += 1;
            }
            n += 1;
        }
    }
    eprintln!(
        "powerup_on_touch_ammo: {n} llamadas ({cogidos} lo cogen; {sin_clase} sin clase; {voces} voces comparadas); \
         campos de la voz escritos y comparados: {campos:?}"
    );
    if con_datos() {
        assert!(n >= 8 && cogidos >= 5, "{n} {cogidos}");
        let c = |k: &str| campos.get(k).copied().unwrap_or(0);
        assert!(
            voces >= 300
                && c("snd") >= 280
                && c("bank") >= 150
                && c("baseVolume") >= 250
                && c("pitch") >= 200
                && c("pitchRand") >= 240
                && c("range") >= 60
                && c("obj") >= 290,
            "{voces} {campos:?}"
        );
    }
}

/// `Powerup_CanTake` (powerup.c:113): puede coger el que no está borrado, muerto ni roto (`OBJ_DELETED | OBJ_DEAD |
/// OBJ_BROKEN` en `flags`). El port no tiene esas banderas: lo que las da es estar muerto (`Jugador::muerte`), y la
/// regla es [`sim::recogible::puede_coger`] con el efecto de un recogible de partida (lo de salud, el de la llamada
/// sea el que sea: ninguno de partida es de mensaje). Se exigen llamadas de las dos clases.
#[test]
fn powerup_can_take() {
    let (mut n, mut no) = (0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "Powerup_CanTake") {
            let muerto = antes(&l, "obj.flags") & NO_COGE != 0;
            let port = sim::recogible::puede_coger(muerto, Efecto::Salud(0));
            assert_eq!(
                i64::from(port),
                vuelta(&l),
                "{g} llamada {} paso {}: flags {:#x}",
                l.n,
                l.paso,
                antes(&l, "obj.flags")
            );
            if !port {
                no += 1;
            }
            n += 1;
        }
    }
    eprintln!("powerup_can_take: {n} llamadas ({no} no pueden)");
    if con_datos() {
        assert!(n >= 140 && no >= 1, "{n} {no}");
    }
}

/// `Powerup_Taken` (powerup.c:101): sin reaparición (`respawn` −1) se borra (`Obj_Delete`, `OBJ_DELETED`); si no, se
/// esconde con el temporizador a la reaparición. El port: [`sim::Mundo::tomar`] con un recogible de partida con la
/// reaparición del `PickupCtl` de la llamada.
#[test]
fn powerup_taken() {
    let (mut n, mut borrados) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_Taken");
        if ls.is_empty() {
            continue;
        }
        let Some((_, _, m)) = partida(&g) else {
            sin_disco!()
        };
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let respawn = antes(l, "pickup.respawn");
            let mut mm = m.clone();
            let mut r = recogible(l, "obj", 0);
            r.reaparece = opcion(respawn);
            mm.recogibles = vec![r];
            let sigue = mm.tomar(0);
            if respawn == -1 {
                assert!(!sigue && mm.recogibles.is_empty(), "{donde}: se borra");
                assert_ne!(despues(l, "obj.flags") & BORRADO, 0, "{donde}: OBJ_DELETED");
                borrados += 1;
            } else {
                assert!(sigue, "{donde}: se esconde");
                assert_eq!(
                    temporizador(&mm),
                    Some(despues(l, "pickup.timer")),
                    "{donde}: reaparición {respawn}"
                );
                assert_eq!(despues(l, "obj.collideMask"), 0, "{donde}: no choca");
            }
            n += 1;
        }
    }
    eprintln!("powerup_taken: {n} llamadas ({borrados} se borran)");
    if con_datos() {
        assert!(n >= 10, "{n}");
    }
}

/// `Powerup_Announce` (powerup.c:69): el nombre del recogible en (0x8C, 0x12) o, con `inList`, una fila (10) más abajo
/// y a la derecha por cada potenciador que ya lleva el jugador menos uno; y su voz (`announceSnd` del bloque) si la
/// tiene. El port: [`sim::Mundo::anunciar`] con la clase del `pickup` de la llamada y tantos potenciadores como
/// `numPowerups`; se comparan el sitio del texto con el que deja el nativo en `g_Texts` (la entrada cuyo `src` pasa a
/// ser el nombre del bloque, si cambia), la voz con la de la clase y su tono, y la voz que suena en el port frente a
/// la que enciende el nativo en `g_Voices` ([`comparar_voces`]: `snd`, `bank`, `baseVolume`, `volRand`, `pitch`,
/// `pitchRand`, `loop`, `range`, `flags` y `obj`, los que trae la memoria); tiene que haber 180 o más. Esta voz es
/// también la que encienden los `Powerup_OnTouch*` por su `Powerup_Announce` anidado, que la comparan otra vez con
/// lo que suena en el port al tocar.
#[test]
fn powerup_announce() {
    let (mut n, mut textos, mut voces, mut bajados) = (0, 0, 0, 0);
    let mut campos = std::collections::BTreeMap::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_Announce");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let clase = antes(l, "pickup.index") as u8;
            let k = jugador_de(l, "obj", &p0);
            let c = &esc.recogibles[usize::from(clase)];
            assert_eq!(
                i64::from(c.anuncio),
                antes(l, "pickup.announceSnd"),
                "{donde}: la voz de la clase {clase}"
            );
            let mut mm = m.clone();
            let lista = antes(l, "obj.ctl.numPowerups") as usize;
            mm.jugadores[k].partida.potenciadores = vec![
                sim::partida::Potenciador {
                    poder: sim::partida::Poder::Cadencia,
                    tiempo: 1
                };
                lista
            ];
            mm.sonidos.clear();
            mm.anunciar(&esc, k, clase, num(l, "inList") != 0);
            let a = mm.jugadores[k].partida.anuncio.expect("anuncio");
            assert_eq!(a.clase, Some(clase), "{donde}");
            // La entrada de `g_Texts` que pasa a tener el nombre del bloque.
            let nombre = l.antes.get("pickup.name").cloned();
            let entrada = l.mem.iter().find_map(|x| {
                let i = x.nombre.strip_prefix("g.g_Texts[")?.strip_suffix("].src")?;
                (Some(&x.despues) == nombre.as_ref()).then(|| i.to_string())
            });
            if let Some(i) = entrada {
                for (campo, port) in [("x", a.x), ("y", a.y)] {
                    if let Some(v) = mem(l, &format!("g.g_Texts[{i}].{campo}")) {
                        assert_eq!(v.numero(), Some(i64::from(port)), "{donde}: texto.{campo}");
                        // Con otros en la lista, el texto baja `(num − 1) · 0xA`.
                        if campo == "y" && lista >= 2 {
                            bajados += 1;
                        }
                    }
                }
                textos += 1;
            }
            if c.anuncio >= 0 {
                let s = mm.sonidos.last().expect("la voz");
                assert_eq!((s.banco, s.muestra), (0, c.anuncio), "{donde}");
                let tono = if antes(l, "pickup.kind") < 3 {
                    0x1_0000
                } else {
                    0x8000
                };
                assert_eq!(s.tono, tono, "{donde}: el tono de la clase");
            } else {
                assert!(mm.sonidos.is_empty(), "{donde}: sin voz");
            }
            // La voz (`Sound_Play(0, announceSnd, obj, 0x20000, 0, pitch, 0x1999, 0, 0, 0, 0)`, powerup.c:95): la del
            // port frente a la que enciende el nativo, campo a campo; el emisor, el jugador `obj` de la llamada.
            let h = antes(l, "obj.handle");
            let entidades: Vec<_> = mm.jugadores.iter().map(|j| j.entidad).collect();
            voces += comparar_voces(
                &mm.sonidos,
                l,
                &entidades,
                &|x| if x == h { k } else { 1 - k },
                &donde,
                &mut campos,
            );
            n += 1;
        }
    }
    eprintln!(
        "powerup_announce: {n} llamadas ({textos} con el texto, {bajados} bajado por la lista, {voces} voces \
         comparadas); campos de la voz escritos y comparados: {campos:?}"
    );
    if con_datos() {
        assert!(n >= 9 && textos >= 5, "{n} {textos}");
        // pausa_12_5_2075: el que coge lleva ya dos.
        assert!(bajados > 0, "{n} {bajados}");
        let c = |k: &str| campos.get(k).copied().unwrap_or(0);
        assert!(
            voces >= 180
                && c("snd") >= 170
                && c("bank") >= 50
                && c("baseVolume") >= 140
                && c("pitch") >= 80
                && c("pitchRand") >= 170
                && c("range") >= 40
                && c("obj") >= 170,
            "{voces} {campos:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------
// Al crearlos: `Powerup_InitAmmo`, `Powerup_InitWeaponAmmo`, `Pickup_Create`, `Pickup_CreateForEntity`,
// `SpawnEntityPickup`.

/// `Powerup_InitAmmo` (powerup.c:510): la vida sin fin (−1) y, si el arma de la clase (`param`) está en las ranuras
/// de la partida, la munición y el arma de la clase en `u.ammo`; si no, vida 0 y sin reaparición: no se crea. El port:
/// la clase `index` del escenario es de munición de esa arma con esa cantidad, y
/// [`sim::Mundo::poner_recogible_partida`] la crea solo si el arma está en la partida.
#[test]
fn powerup_init_ammo() {
    let (mut n, mut no) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_InitAmmo");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let clase = antes(l, "pickup.index") as u8;
            let c = &esc.recogibles[usize::from(clase)];
            let Efecto::Municion(t) = c.efecto else {
                panic!("{donde}: la clase {clase} es {:?}", c.efecto);
            };
            let mut mm = m.clone();
            let creado = mm
                .poner_recogible_partida(&esc, clase, [0; 3], [Angulo(0); 3], None)
                .is_some();
            let vida = despues(l, "pickup.life");
            assert_eq!(vida != 0, creado, "{donde}: arma {t}");
            if creado {
                assert_eq!(vida, -1, "{donde}");
                assert_eq!(
                    (i64::from(c.cantidad), i64::from(t)),
                    (
                        despues(l, "pickup.u.fx.time"),
                        despues(l, "pickup.u.fx.param") & 0xFF
                    ),
                    "{donde}: u.ammo"
                );
            } else {
                assert_eq!(despues(l, "pickup.respawn"), -1, "{donde}");
                no += 1;
            }
            n += 1;
        }
    }
    eprintln!("powerup_init_ammo: {n} llamadas ({no} sin el arma en la partida)");
    if con_datos() {
        assert!(n >= 8, "{n}");
    }
}

/// `Powerup_InitWeaponAmmo` (powerup.c:628): no se crea (vida 0, sin reaparición) y la munición de la clase pasa a ser
/// la inicial de su arma si está en las ranuras (`g_Weapons[arma].ammo`). El port: la clase es de munición inicial
/// ([`Efecto::MunicionInicial`], que [`sim::Mundo::poner_recogible_partida`] no crea) y la munición de la ranura de esa
/// arma en el escenario del juego (`game::escenario`, `municion_inicial`) es la que deja el nativo, cuando la cambia.
#[test]
fn powerup_init_weapon_ammo() {
    let (mut n, mut municiones) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_InitWeaponAmmo");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let clase = antes(l, "pickup.index") as u8;
            assert_eq!(
                esc.recogibles[usize::from(clase)].efecto,
                Efecto::MunicionInicial,
                "{donde}: clase {clase}"
            );
            let mut mm = m.clone();
            assert!(
                mm.poner_recogible_partida(&esc, clase, [0; 3], [Angulo(0); 3], None)
                    .is_none(),
                "{donde}: no se crea"
            );
            assert_eq!(
                (despues(l, "pickup.life"), despues(l, "pickup.respawn")),
                (0, -1),
                "{donde}"
            );
            for x in &l.mem {
                let Some(w) = x
                    .nombre
                    .strip_prefix("g.g_Weapons[")
                    .and_then(|r| r.strip_suffix("].ammo"))
                else {
                    continue;
                };
                let w: u8 = w.parse().unwrap();
                let d = esc
                    .armas
                    .iter()
                    .find(|d| d.tipo == w)
                    .unwrap_or_else(|| panic!("{donde}: el arma {w} no está en la partida"));
                assert_eq!(
                    Some(i64::from(d.municion)),
                    x.despues.numero(),
                    "{donde}: munición inicial del arma {w}"
                );
                municiones += 1;
            }
            n += 1;
        }
    }
    eprintln!("powerup_init_weapon_ammo: {n} llamadas ({municiones} municiones)");
    if con_datos() {
        assert!(n >= 10 && municiones >= 5, "{n} {municiones}");
    }
}

/// `Pickup_Create` (level2p/pickup.c:26): la clase del tipo `hash`; en la posición de la entidad 10 más arriba; con
/// suelo debajo (`Obj_FloorHeight`), a 6 sobre él y si no, donde está y lo buscará (`Powerup_UpdateFalling`); vida 900
/// (o la de su clase: sin fin la salud y la munición, 0 y no se crea la munición de un arma que no está y la munición
/// inicial) y reaparición `var18` si la entidad reaparece (`ENTITYDEF_RESPAWNS`) o −1. El port:
/// [`sim::Mundo::poner_recogible_partida`] con la clase, la posición de la entidad y la reaparición; se comparan si se
/// crea, la posición, si cae, y (tipado) el temporizador y la reaparición del bloque. Las del paso 0 (las de las
/// entidades de la escena, al cargar) no encuentran suelo: aún no hay zonas de suelo (`g_NumFloorZones` pasa de 0 a 4
/// en la primera) y se quedan cayendo a 10 sobre la entidad (en el port, el mundo en el paso de la llamada).
#[test]
fn pickup_create() {
    let (mut n, mut creados, mut cayendo, mut paso0) = (0, 0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Pickup_Create");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let hash = num(l, "hash") as u32;
            let Some(clase) = esc.clase_recogible(hash) else {
                panic!("{donde}: tipo {hash:#x} sin clase");
            };
            let pos = [
                antes(l, "edef.hdr.pos.vx") as i16,
                antes(l, "edef.hdr.pos.vy") as i16,
                antes(l, "edef.hdr.pos.vz") as i16,
            ];
            let reaparece =
                (antes(l, "edef.hdr.respawns") != 0).then(|| antes(l, "edef.hdr.var18") as u16);
            let mut mm = m.clone();
            mm.paso = l.paso;
            let r = mm.poner_recogible_partida(&esc, clase, pos, [Angulo(0); 3], reaparece);
            let vuelve = vuelta(l);
            assert_eq!(
                i64::from(r.is_some()),
                vuelve,
                "{donde}: se crea (clase {clase})"
            );
            let Some(r) = r else {
                n += 1;
                continue;
            };
            let r = &mm.recogibles[r];
            let v = l.campos_antes("vuelve");
            let cae =
                funcion_despues(l, "vuelve.onUpdate").as_deref() == Some("Powerup_UpdateFalling");
            assert_eq!(
                (i64::from(r.pos.x.0), i64::from(r.pos.z.0)),
                (v.get("pos.x").unwrap(), v.get("pos.z").unwrap()),
                "{donde}"
            );
            assert_eq!(
                (r.cayendo, i64::from(r.pos.y.0)),
                (cae, v.get("pos.y").unwrap()),
                "{donde}: cae y altura"
            );
            if l.paso == 0 {
                paso0 += 1;
            }
            if let Ok(t) = v.get("ctl.timer") {
                assert_eq!(
                    (de_opcion(r.cuenta), de_opcion(r.reaparece)),
                    (t, v.get("ctl.respawn").unwrap()),
                    "{donde}: temporizador y reaparición"
                );
            }
            if cae {
                cayendo += 1;
            }
            creados += 1;
            n += 1;
        }
    }
    eprintln!(
        "pickup_create: {n} llamadas ({creados} se crean, {paso0} en el paso 0, {cayendo} cayendo)"
    );
    if con_datos() {
        assert!(n >= 25 && creados >= 20, "{n} {creados}");
    }
}

/// Una entidad de recogible del nivel del port: su tipo, su posición, sus ángulos y sus listas.
type EntidadRecogible<'a> = (u32, [i16; 3], [i16; 3], &'a assets::bsd::ScriptLists);

/// La entidad `j` del nivel del port (`SceneCtl.entityList`), si es de recogible.
fn entidad_recogible(nivel: &game::nivel::Nivel, j: usize) -> Option<EntidadRecogible<'_>> {
    let d = &nivel.bsd.entities.as_ref()?.list.get(j)?.def;
    let s = d.script.as_ref()?;
    let assets::bsd::ClassExt::Pickup { kind, .. } = &s.class else {
        return None;
    };
    Some((
        *kind,
        [d.pos[0], d.pos[1], d.pos[2]],
        [d.rot[0], d.rot[1], d.rot[2]],
        s,
    ))
}

/// La dirección de la `Entity` del argumento `entity` de una llamada.
fn direccion(l: &Llamada) -> u32 {
    let Valor::Puntero(t) = &l.arg("entity").unwrap().valor else {
        panic!("paso {}: entity no es un puntero", l.paso);
    };
    u32::from_str_radix(t.strip_prefix("ram:").unwrap(), 16).unwrap()
}

/// Las entidades del port de las llamadas con un argumento `entity`: las `Entity` (8 bytes) son una tabla, así que la
/// de cada llamada es la `(dirección − base) / 8` del nivel del port. La base es la única con la que todas las
/// llamadas caen en una entidad de recogible del tipo del argumento `tipo`; si no hay una sola, falla.
fn entidades_de<'a>(
    g: &str,
    ls: &[Llamada],
    nivel: &'a game::nivel::Nivel,
    tipo: &str,
) -> Vec<EntidadRecogible<'a>> {
    let total = nivel.bsd.entities.as_ref().map_or(0, |e| e.list.len());
    let de = |base: u32, l: &Llamada| {
        let d = direccion(l).checked_sub(base)?;
        entidad_recogible(nivel, (d / 8) as usize)
            .filter(|e| d % 8 == 0 && e.0 == num(l, tipo) as u32)
    };
    let bases: Vec<u32> = (0..total)
        .filter_map(|j| direccion(&ls[0]).checked_sub(8 * j as u32))
        .filter(|&b| ls.iter().all(|l| de(b, l).is_some()))
        .collect();
    assert_eq!(
        bases.len(),
        1,
        "{g}: las entidades de las llamadas ({bases:x?})"
    );
    ls.iter().map(|l| de(bases[0], l).unwrap()).collect()
}

/// `Pickup_CreateForEntity` (level2p/pickup.c:106): crea el recogible de la entidad si es del juego de armas de la
/// partida (`var5` su índice + 1, o 100) y `Pickup_Create` lo crea. La entidad del port es la de la misma
/// posición en la tabla (`entidades_de`). El port: `game::escenario::del_juego_de_armas` con sus listas y
/// [`sim::Mundo::poner_recogible_partida`], como `game::partida::crear`.
#[test]
fn pickup_create_for_entity() {
    let (mut n, mut creados) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Pickup_CreateForEntity");
        if ls.is_empty() {
            continue;
        }
        let Some((nivel, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        for (l, (kind, pos, _, s)) in ls.iter().zip(entidades_de(&g, &ls, &nivel, "hash")) {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            assert_eq!(num(l, "hash") as u32, kind, "{donde}: la entidad");
            let mut mm = m.clone();
            let port = game::escenario::del_juego_de_armas(&nivel, s)
                && esc.clase_recogible(kind).is_some_and(|c| {
                    mm.poner_recogible_partida(
                        &esc,
                        c,
                        pos,
                        [Angulo(0); 3],
                        game::escenario::reaparece(s),
                    )
                    .is_some()
                });
            assert_eq!(i64::from(port), vuelta(l), "{donde}: var5 {}", s.var5);
            if port {
                creados += 1;
            }
            n += 1;
        }
    }
    eprintln!("pickup_create_for_entity: {n} llamadas ({creados} se crean)");
    if con_datos() {
        // No está en todas las listas de vectores: se exige donde está.
        let hay: usize = grabaciones()
            .iter()
            .map(|g| llamadas(g, "Pickup_CreateForEntity").len())
            .sum();
        assert!(
            hay == 0 || (n >= 70 && creados >= 10),
            "{n} de {hay}, {creados}"
        );
    }
}

/// Lo que hace el port con el recogible de una entidad de recogible en un mapa de partida (`SpawnEntityPickup`):
/// `game::partida::crear` sin guiones y `crear_entidad` de `sim::guion` con ellos.
fn crear_de_entidad(
    m: &mut sim::Mundo,
    esc: &sim::escenario::Escenario,
    clase: u8,
    pos: [i16; 3],
    rot: [i16; 3],
    s: &assets::bsd::ScriptLists,
) -> Option<usize> {
    let rot = rot.map(|r| Angulo::de_unidades(i32::from(r)));
    m.poner_recogible_entidad(esc, clase, pos, rot, game::escenario::reaparece(s))
}

/// `SpawnEntityPickup` (spawn.c:111, la de LEVEL2P): crea el recogible de la entidad (`Pickup_CreateForEntity`), lo
/// coloca en ella (`Obj_PlaceAtEntity`) y vuelve siempre 0. La entidad del port es la de la misma posición en la
/// tabla (`entidades_de`). El port (`crear_de_entidad`, lo que hacen `game::partida::crear` y `crear_entidad` de
/// `sim::guion` en un mapa de partida, en el paso de la llamada) no tiene vuelta: se comparan si se crea (el objeto
/// nuevo en la memoria), su posición y sus ángulos, los de la entidad (`Obj_PlaceAtEntity`, spawn.c:26-27), y si cae.
#[test]
fn spawn_entity_pickup() {
    let (mut n, mut creados, mut cayendo) = (0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "SpawnEntityPickup");
        if ls.is_empty() {
            continue;
        }
        let Some((nivel, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        for (l, (kind, pos, rot, s)) in ls.iter().zip(entidades_de(&g, &ls, &nivel, "kind")) {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            assert_eq!(num(l, "kind") as u32, kind, "{donde}: la entidad");
            assert_eq!(vuelta(l), 0, "{donde}");
            let mut mm = m.clone();
            mm.paso = l.paso;
            let r = if game::escenario::del_juego_de_armas(&nivel, s) {
                esc.clase_recogible(kind)
                    .and_then(|c| crear_de_entidad(&mut mm, &esc, c, pos, rot, s))
            } else {
                None
            };
            // El objeto nuevo: el que pasa a tener esta entidad.
            let obj = l.mem.iter().find_map(|x| {
                let o = x.nombre.strip_suffix(".entity")?;
                (x.despues == l.arg("entity").unwrap().valor).then(|| o.to_string())
            });
            assert_eq!(r.is_some(), obj.is_some(), "{donde}: se crea");
            let (Some(r), Some(o)) = (r, obj) else {
                n += 1;
                continue;
            };
            let r = &mm.recogibles[r];
            let campo = |c: &str| {
                mem(l, &format!("{o}.{c}"))
                    .and_then(Valor::numero)
                    .unwrap_or(0)
            };
            let port: Vec<i64> = [r.pos.x.0, r.pos.y.0, r.pos.z.0]
                .into_iter()
                .chain(r.rot.iter().map(|a| a.0))
                .map(i64::from)
                .collect();
            let nativo: Vec<i64> = ["pos.x", "pos.y", "pos.z", "rot.x", "rot.y", "rot.z"]
                .iter()
                .map(|c| campo(c))
                .collect();
            assert_eq!(
                port, nativo,
                "{donde}: posición y ángulos (entidad {pos:?} {rot:?})"
            );
            let cae = mem(l, &format!("{o}.onUpdate"))
                == Some(&Valor::Funcion("Powerup_UpdateFalling".into()));
            assert_eq!(r.cayendo, cae, "{donde}: cae");
            if cae {
                cayendo += 1;
            }
            creados += 1;
            n += 1;
        }
    }
    eprintln!("spawn_entity_pickup: {n} llamadas ({creados} se crean, {cayendo} cayendo)");
    if con_datos() {
        assert!(n >= 70 && creados >= 10, "{n} {creados}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// En cada paso: `Powerup_Update`, `Powerup_UpdateFalling`, `Powerup_UpdateHidden`.

/// Un recogible de partida del port con el `PickupCtl` de la llamada (`timer`, `life`, `respawn`): a la vista o, con
/// `oculto`, escondido con lo que le queda en `timer`.
fn recogible_ctl(l: &Llamada, oculto: bool) -> Option<Recogible> {
    let timer = antes_si(l, "obj.ctl.timer")?;
    let mut r = recogible(l, "obj", 0);
    r.vida = opcion(antes(l, "obj.ctl.life"));
    r.reaparece = opcion(antes(l, "obj.ctl.respawn"));
    if oculto {
        r.oculto = timer as u16;
    } else {
        r.cuenta = opcion(timer);
    }
    Some(r)
}

/// Lo que deja el paso del port en el recogible frente al nativo: el temporizador y, si sigue, si se ve
/// (`onUpdate`: `Powerup_Update` o `Powerup_UpdateFalling` frente a `Powerup_UpdateHidden`).
fn comparar_paso(l: &Llamada, mm: &sim::Mundo, donde: &str) {
    if despues(l, "obj.flags") & BORRADO != 0 {
        assert!(mm.recogibles.is_empty(), "{donde}: se borra");
        return;
    }
    assert_eq!(
        temporizador(mm),
        Some(despues(l, "obj.ctl.timer")),
        "{donde}: el temporizador"
    );
    let escondido = funcion_despues(l, "obj.onUpdate").as_deref() == Some("Powerup_UpdateHidden");
    assert_eq!(mm.recogibles[0].oculto > 0, escondido, "{donde}: escondido");
}

/// `Powerup_Update` (powerup.c:9): sin fin (−1), nada; si no, descuenta la vida y al llegar a 0 `Powerup_Taken`. El
/// port: [`sim::Mundo::paso_recogibles`] con un recogible a la vista con el `PickupCtl` de la llamada. Los recogibles
/// del mapa no caducan y llenan las 300 llamadas de cada corrida: la vida que cuenta y llega a 0 sale en
/// `caduca_12_1_301` (pasos 1795 a 1806, alrededor del `Powerup_Taken` desde `Powerup_Update` del 1805), y se exige.
#[test]
fn powerup_update() {
    let (mut n, mut cuentan, mut acaban) = (0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_Update");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let Some(r) = recogible_ctl(l, false) else {
                continue;
            };
            let cuenta = r.cuenta.is_some();
            cuentan += usize::from(cuenta);
            let mut mm = m.clone();
            mm.recogibles = vec![r];
            mm.paso = l.paso;
            mm.paso_recogibles(&esc);
            comparar_paso(l, &mm, &donde);
            if cuenta && despues(l, "obj.ctl.timer") == 0 {
                // Llega a 0: `Powerup_Taken` lo esconde o lo borra (lo compara `comparar_paso`).
                assert!(
                    mm.recogibles.is_empty() || mm.recogibles[0].oculto > 0,
                    "{donde}: al llegar a 0 sigue a la vista"
                );
                acaban += 1;
            }
            n += 1;
        }
    }
    eprintln!("powerup_update: {n} llamadas ({cuentan} con vida que cuenta, {acaban} llegan a 0)");
    assert!(
        !con_datos() || (cuentan > 0 && acaban > 0),
        "{cuentan} {acaban}"
    );
    if con_datos() {
        let hay: usize = grabaciones()
            .iter()
            .map(|g| llamadas(g, "Powerup_Update").len())
            .sum();
        assert!(n * 2 >= hay, "{n} de {hay}");
    }
}

/// `Powerup_UpdateFalling` (powerup.c:27): en los pasos múltiplos de 32 busca suelo bajo el recogible y, si lo hay, lo
/// posa a 6 sobre él y deja de caer; después, `Powerup_Update`. El port: [`sim::Mundo::paso_recogibles`] en el paso de
/// la llamada con un recogible que cae en la posición del de la llamada (y, tipado, su `PickupCtl`); se comparan la
/// altura, si sigue cayendo y (tipado) el temporizador. Se exigen llamadas que se posan.
#[test]
fn powerup_update_falling() {
    let (mut n, mut posados, mut buscan) = (0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_UpdateFalling");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let tipado = antes_si(l, "obj.ctl.timer").is_some();
            let mut r = recogible_ctl(l, false).unwrap_or_else(|| recogible(l, "obj", 0));
            r.cayendo = true;
            let mut mm = m.clone();
            mm.recogibles = vec![r];
            mm.paso = l.paso;
            mm.paso_recogibles(&esc);
            if tipado {
                comparar_paso(l, &mm, &donde);
            }
            let Some(r) = mm.recogibles.first() else {
                n += 1;
                continue;
            };
            let cae =
                funcion_despues(l, "obj.onUpdate").as_deref() == Some("Powerup_UpdateFalling");
            assert_eq!(
                (r.cayendo, i64::from(r.pos.y.0)),
                (cae, despues(l, "obj.pos.y")),
                "{donde}: cae y altura"
            );
            if l.paso % 32 == 0 {
                buscan += 1;
            }
            if !cae {
                posados += 1;
            }
            n += 1;
        }
    }
    eprintln!("powerup_update_falling: {n} llamadas ({buscan} buscan suelo, {posados} se posan)");
    if con_datos() {
        let hay: usize = grabaciones()
            .iter()
            .map(|g| llamadas(g, "Powerup_UpdateFalling").len())
            .sum();
        // Las que buscan suelo (pasos múltiplos de 32) tienen que posarse.
        assert!(
            n * 2 >= hay && (buscan < 5 || posados >= 5),
            "{n} de {hay}, {buscan} {posados}"
        );
    }
}

/// `Powerup_UpdateFalling` en la partida que juega el juego: los recogibles de las entidades se crean al cargar
/// cayendo a la altura de su entidad (`Pickup_Create` sin suelo en el paso 0 y `Obj_PlaceAtEntity`) y se posan en el
/// primer paso múltiplo de 32 de `g_TickCount`. El port: el mundo que crea el juego con el arranque de la grabación
/// juega sus mandos; en cada llamada del paso P, el recogible del port en la misma x y z tiene, tras P − 1 pasos, la
/// altura de antes de la llamada y, tras P pasos, la de después y si sigue cayendo.
#[test]
fn powerup_update_falling_partida() {
    let (mut n, mut posados) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_UpdateFalling");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = std::env::var_os("OPENPATTERSON_DISC") else {
            sin_disco!()
        };
        let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
        let gr = grabacion(&g);
        let o = &gr.arranque.partida;
        let nivel =
            game::nivel::cargar_con(&mut d, &gr.arranque.nivel, o).expect("cargar el nivel");
        let mut m = game::partida::crear(&nivel, &gr.arranque);
        let esc = game::escenario::escenario(&nivel);
        let hasta = ls.iter().map(|l| l.paso).max().unwrap();
        let buscar = |m: &sim::Mundo, l: &Llamada| {
            let (x, z) = (antes(l, "obj.pos.x"), antes(l, "obj.pos.z"));
            m.recogibles
                .iter()
                .find(|r| i64::from(r.pos.x.0) == x && i64::from(r.pos.z.0) == z)
                .cloned()
        };
        for (i, c) in gr.comandos.iter().enumerate().take(hasta as usize) {
            let paso = i as u32 + 1;
            let antes_del_paso = m.clone();
            m.paso(&esc, c);
            for l in ls.iter().filter(|l| l.paso == paso) {
                let donde = format!("{g} llamada {} paso {paso}", l.n);
                let a = buscar(&antes_del_paso, l)
                    .unwrap_or_else(|| panic!("{donde}: sin recogible en el port"));
                let r = buscar(&m, l).unwrap_or_else(|| panic!("{donde}: se ha ido"));
                assert_eq!(
                    (a.cayendo, i64::from(a.pos.y.0)),
                    (true, antes(l, "obj.pos.y")),
                    "{donde}: antes"
                );
                let cae =
                    funcion_despues(l, "obj.onUpdate").as_deref() == Some("Powerup_UpdateFalling");
                assert_eq!(
                    (r.cayendo, i64::from(r.pos.y.0)),
                    // Cogido más tarde en el mismo paso (`Powerup_Taken`), ya no cae.
                    (cae && r.oculto == 0, despues(l, "obj.pos.y")),
                    "{donde}: después"
                );
                if !cae {
                    posados += 1;
                }
                n += 1;
            }
        }
    }
    eprintln!("powerup_update_falling_partida: {n} llamadas ({posados} se posan)");
    if con_datos() {
        let hay: usize = grabaciones()
            .iter()
            .map(|g| llamadas(g, "Powerup_UpdateFalling").len())
            .sum();
        assert!(n * 2 >= hay, "{n} de {hay}");
    }
}

/// `Powerup_UpdateHidden` (powerup.c:42): descuenta la reaparición y al llegar a 0 se ve otra vez, con el temporizador
/// a su vida (`life`). El port: [`sim::Mundo::paso_recogibles`] con un recogible escondido con el `PickupCtl` de la
/// llamada. Tiene que haber alguno que vuelva a verse (las corridas `oculto_*`, sacadas en los pasos en que pasa: las
/// demás gastan sus 300 llamadas descontando).
#[test]
fn powerup_update_hidden() {
    let (mut n, mut vuelven) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_UpdateHidden");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let Some(r) = recogible_ctl(l, true) else {
                continue;
            };
            let mut mm = m.clone();
            mm.recogibles = vec![r];
            mm.paso = l.paso;
            mm.paso_recogibles(&esc);
            comparar_paso(l, &mm, &donde);
            if mm.recogibles[0].oculto == 0 {
                vuelven += 1;
            }
            n += 1;
        }
    }
    eprintln!("powerup_update_hidden: {n} llamadas ({vuelven} vuelven a verse)");
    assert!(!con_datos() || vuelven > 0, "ninguno vuelve a verse");
    if con_datos() {
        let hay: usize = grabaciones()
            .iter()
            .map(|g| llamadas(g, "Powerup_UpdateHidden").len())
            .sum();
        assert!(n * 2 >= hay, "{n} de {hay}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Los potenciadores del jugador: `Powerups_Resume`, `Powerups_Update`.

/// Los potenciadores del `PlayerCtl` del objeto `obj` de la llamada (`numPowerups`, `powerups[i].kind` y `time`),
/// antes o después.
fn potenciadores(l: &Llamada, despues_: bool) -> Vec<sim::partida::Potenciador> {
    let c = if despues_ {
        l.campos_despues("obj")
    } else {
        l.campos_antes("obj")
    };
    let n = c.get("ctl.numPowerups").unwrap() as usize;
    (0..n)
        .map(|i| sim::partida::Potenciador {
            poder: sim::partida::Poder::de_clase(
                c.get(&format!("ctl.powerups[{i}].kind")).unwrap() as u16,
            )
            .unwrap_or_else(|| panic!("paso {}: potenciador {i} sin clase", l.paso)),
            tiempo: c.get(&format!("ctl.powerups[{i}].time")).unwrap() as i16,
        })
        .collect()
}

/// `Powerups_Resume` (powerup.c:1030): los potenciadores en pausa (tiempo negativo) vuelven a contar. El port:
/// [`sim::partida::DelJugador::reanudar`] con los potenciadores del jugador de la llamada.
#[test]
fn powerups_resume() {
    let (mut n, mut pausados) = (0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "Powerups_Resume") {
            let mut d = sim::partida::DelJugador {
                potenciadores: potenciadores(&l, false),
                ..Default::default()
            };
            pausados += d.potenciadores.iter().filter(|p| p.tiempo < 0).count();
            d.reanudar();
            assert_eq!(
                d.potenciadores,
                potenciadores(&l, true),
                "{g} llamada {} paso {}",
                l.n,
                l.paso
            );
            n += 1;
        }
    }
    eprintln!("powerups_resume: {n} llamadas ({pausados} potenciadores en pausa)");
    if con_datos() {
        assert!(n >= 10, "{n}");
    }
}

/// `Powerups_Update` (powerup.c:1052): descuenta los que corren (tiempo ≥ 0) y quita los que llegan a 0 o, con
/// `flag`, todos los que corren; el último ocupa el hueco. El port, con los del jugador de la llamada: con `flag`
/// (`Player_Reset`), [`sim::Mundo::contar_potenciadores`]; sin él (al final de `Player_Update`), lo que hace la partida
/// al cerrar el paso del jugador, [`sim::Mundo::cerrar_paso_jugador`]. Las llamadas con la lista llena salen de las
/// corridas `expira_*` (los pasos en que se quita alguno: las demás corridas gastan sus 300 llamadas con la lista
/// vacía). Tiene que haber llamadas que descuenten, alguna en que uno llegue a 0 y se quite, alguna con `flag` que
/// quite uno que corre (`Player_Reset`) y alguna con dos.
///
/// Se compara también lo que deshace `Powerup_Expire` (powerup.c:957) dentro de la llamada
/// ([`sim::Mundo::acabar_potenciador`]): el jugador del port empieza con los mandos cambiados si su lista tiene un
/// REVERSE o un RANDOM, y con el empujón de antes de la memoria (`g_PushDir`). Después, los mandos vuelven a los suyos
/// en el port si y solo si el nativo vuelve a cargar su esquema (`CtlLoadSchemeAltered`: cambian `g_CtlAxes` o
/// `g_CtlDigital`), y el empujón es el `g_PushDir` del nativo. Tiene que haber alguna llamada en que vuelvan los mandos.
#[test]
fn powerups_update() {
    let (mut n, mut con) = (0, 0);
    let (mut cuentan, mut acaban, mut con_flag, mut dos) = (0, 0, 0, 0);
    let mut vuelven = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerups_Update");
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            sin_disco!()
        };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let mut mm = m.clone();
            mm.jugadores[k].partida.potenciadores = potenciadores(l, false);
            let antes = mm.jugadores[k].partida.potenciadores.clone();
            if !antes.is_empty() {
                con += 1;
            }
            let corren = antes.iter().filter(|p| p.tiempo >= 0).count();
            let flag = num(l, "flag") != 0;
            let cambiados = antes
                .iter()
                .any(|p| matches!(p.poder, Poder::Reves | Poder::Azar));
            if cambiados {
                mm.jugadores[k].partida.mandos = Some(MandosCambiados::REVES);
            }
            let empuje = mem_antes(l, "g_PushDir").unwrap_or(0);
            mm.partida.empuje = empuje as u8;
            // Sin `flag`, la del final de `Player_Update`: lo que hace la partida al cerrar el paso del jugador.
            if flag {
                mm.contar_potenciadores(k, true);
            } else {
                mm.cerrar_paso_jugador(&esc, k);
            }
            let donde = format!(
                "{g} llamada {} paso {} (flag {})",
                l.n,
                l.paso,
                num(l, "flag")
            );
            assert_eq!(
                mm.jugadores[k].partida.potenciadores,
                potenciadores(l, true),
                "{donde}"
            );
            let esquema = l.mem.iter().any(|m| {
                let n = nombre_mem(m);
                n.starts_with("g_CtlAxes") || n.starts_with("g_CtlDigital")
            });
            let vuelve = cambiados && mm.jugadores[k].partida.mandos.is_none();
            assert_eq!(vuelve, esquema, "{donde}: los mandos vuelven a los suyos");
            vuelven += usize::from(esquema);
            let nativo = mem(l, "g_PushDir")
                .and_then(Valor::numero)
                .unwrap_or(empuje);
            assert_eq!(i64::from(mm.partida.empuje), nativo, "{donde}: g_PushDir");
            let quedan = mm.jugadores[k].partida.potenciadores.len();
            if corren > 0 {
                cuentan += 1;
                if quedan < antes.len() {
                    if flag {
                        con_flag += 1;
                    } else {
                        acaban += 1;
                    }
                }
            }
            dos += usize::from(antes.len() >= 2);
            n += 1;
        }
    }
    eprintln!(
        "powerups_update: {n} llamadas ({con} con potenciadores, {cuentan} con alguno que corre, {acaban} en que \
         uno llega a 0, {con_flag} con flag que quitan uno que corre, {dos} con dos o más, {vuelven} en que vuelven \
         los mandos)"
    );
    assert!(
        !con_datos() || (cuentan > 0 && acaban > 0 && con_flag > 0 && dos > 0 && vuelven > 0),
        "{cuentan} {acaban} {con_flag} {dos} {vuelven}"
    );
    if con_datos() {
        let hay: usize = grabaciones()
            .iter()
            .map(|g| llamadas(g, "Powerups_Update").len())
            .sum();
        assert!(n * 2 >= hay, "{n} de {hay}, {con}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// El locutor: `SoundQueue_Push`.

/// `SoundQueue_Push` (sound.c:503): la voz va a la entrada de la cola `g_SoundQueueTail` (8, en círculo, sin mirar si
/// está llena) y la cola avanza; vuelve la cola nueva. El port: [`sim::partida::Locutor::meter`] con la cola de antes
/// (la de la memoria) y la voz de los argumentos; se comparan la cola nueva y las palabras de la entrada que escribe
/// el nativo (banco y muestra, volumen, tono y su azar, ocupada y retardo). Lo que el port no guarda (`fadeN`, `loop`,
/// `volRand`, `range`, `flags`, el dueño) tiene que ser 0 en el nativo.
#[test]
fn sound_queue_push() {
    let mut n = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "SoundQueue_Push") {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            for a in ["obj", "fadeN", "loop", "volRand", "range", "flags"] {
                assert_eq!(num(&l, a), 0, "{donde}: {a}");
            }
            let cola = l
                .mem
                .iter()
                .find(|x| x.nombre.starts_with("g_SoundQueueTail"))
                .expect("la cola")
                .antes
                .numero()
                .unwrap();
            let mut loc = sim::partida::Locutor {
                cola: cola as u8,
                ..Default::default()
            };
            loc.meter(sim::partida::VozLocutor {
                retardo: num(&l, "delay") as i32,
                banco: num(&l, "bank") as i16,
                muestra: num(&l, "snd") as i16,
                volumen: num(&l, "volume") as i32,
                tono: num(&l, "pitch") as i32,
                tono_azar: num(&l, "pitchRand") as i32,
            });
            assert_eq!(i64::from(loc.cola), vuelta(&l), "{donde}: la cola");
            let v = loc.voces[cola as usize].unwrap();
            // Las palabras de `SoundQueueEntry` (0x24 bytes) que escribe.
            let palabras = [
                (
                    0x0,
                    i64::from(v.banco as u8) | i64::from(v.muestra as u8) << 8,
                ),
                (0x8, i64::from(v.volumen)),
                (0xC, 0),
                (0x10, i64::from(v.tono)),
                (0x14, i64::from(v.tono_azar)),
                (0x20, 1 | i64::from(v.retardo as u16) << 16),
            ];
            for x in &l.mem {
                let Some(r) = x.nombre.strip_prefix("g_SoundQueue") else {
                    continue;
                };
                // Las otras globales de la cola (`g_SoundQueueTail`, `…Head`, `…Voice`, `…Waiting`…).
                if r.starts_with(|c: char| c.is_alphabetic()) {
                    continue;
                }
                let off = r
                    .split(' ')
                    .next()
                    .and_then(|o| o.strip_prefix("+0x"))
                    .map_or(0, |o| i64::from_str_radix(o, 16).unwrap())
                    - i64::from(cola as u8) * 0x24;
                let palabra = x.despues.numero().unwrap() as u32 as i64;
                let port = palabras
                    .iter()
                    .find(|(o, _)| *o == off)
                    .unwrap_or_else(|| panic!("{donde}: escribe {} ({off:#x})", x.nombre))
                    .1;
                assert_eq!(port as u32 as i64, palabra, "{donde}: {}", x.nombre);
            }
            n += 1;
        }
    }
    eprintln!("sound_queue_push: {n} llamadas");
    if con_datos() {
        assert!(n >= 3, "{n}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Los potenciadores al cogerlos: `Powerup_Grant`, `Powerup_Expire`, los `Powerup_OnTouch*` de los potenciadores y los
// mandos cambiados (`CtlLoadSchemeAltered`, `CtlAxisSetStick`, `CtlDigitalSetButtons`).

use sim::partida::{MandosCambiados, Poder, Potenciador};
use std::collections::HashMap;

/// `OBJ_DEAD | OBJ_BROKEN`: muerto para `Powerup_Grant` (powerup.c:937) y para el dueño de `Powerup_OnTouchDrop`.
const MUERTO: i64 = 0x2000_0000 | 0x10_0000;

/// Los campos de los jugadores que hacen falta de la traza: las banderas y lo de los potenciadores del `PlayerCtl`.
const CAMPOS_CTL: [&str; 7] = [
    "numPowerups",
    "powerups[",
    "powerFlags",
    "fireShift",
    "damageUpShift",
    "damageDownShift",
    "slowShift",
];
/// Los campos de las armas del `PlayerCtl` que cambian lo que se suelta y el cambio de munición
/// (`Powerup_OnTouchDrop`, `Powerup_OnTouchSwapAmmo`): la ranura en la mano, la reserva, su máximo, el cargador, las
/// banderas (`PL_HOLSTERING`) y el cambio de arma en marcha (`Player_HolsterWeapon`).
const CAMPOS_MUNICION: [&str; 6] = [
    "slot=",
    "ammo[",
    "ammoMax[",
    "clip[",
    "flags=",
    "switching=",
];

/// Los dos jugadores en la traza y en la memoria: el 0 es `jugador` (`g_pPlayerObj`) y el 1 su objeto `obj[H]`.
struct Jugadores {
    p0: String,
    p1: String,
}

impl Jugadores {
    fn de(g: &str) -> Self {
        let p0 = primer_jugador(g);
        let p1 = llamadas(g, "Player_Init")
            .iter()
            .find_map(|l| match &l.arg("obj")?.valor {
                Valor::Puntero(t) if *t != p0 => Some(t.clone()),
                _ => None,
            })
            .unwrap_or_default();
        Self { p0, p1 }
    }

    /// El prefijo de los campos del `PlayerCtl` del jugador `k` en la traza y en la memoria.
    fn ctl(&self, k: usize) -> String {
        if k == 0 {
            "jugador.ctl.".into()
        } else {
            format!("{}.ctl.", self.p1)
        }
    }

    /// Las banderas del objeto del jugador `k` en la traza.
    fn flags(&self, k: usize) -> String {
        if k == 0 {
            "jugador.obj.flags".into()
        } else {
            format!("{}.flags", self.p1)
        }
    }

    /// Los prefijos de la traza que hacen falta.
    fn prefijos(&self) -> Vec<String> {
        (0..2)
            .flat_map(|k| {
                let c = self.ctl(k);
                CAMPOS_CTL
                    .iter()
                    .chain(CAMPOS_MUNICION.iter())
                    .map(move |x| format!("{c}{x}"))
                    .chain([self.flags(k)])
            })
            .collect()
    }

    /// El jugador de un handle (`PickupCtl.hPlayer`: el número de su `obj[H]`).
    fn de_handle(&self, h: i64) -> usize {
        usize::from(format!("obj[{h:08X}]") != self.p0)
    }

    /// El jugador de un argumento objeto.
    fn de_arg(&self, l: &Llamada, arg: &str) -> usize {
        match &l.arg(arg).unwrap().valor {
            Valor::Puntero(t) => usize::from(*t != self.p0),
            v => panic!("paso {}: {arg} = {v:?}", l.paso),
        }
    }
}

/// El estado de la traza del nativo (`<g>.traza.txt`) al acabar el paso anterior a cada uno de `pasos` (lo último
/// que escribió antes de su bloque): los campos que empiezan por `prefijos`.
fn traza_antes(g: &str, pasos: &[u32], prefijos: &[String]) -> HashMap<u32, HashMap<String, i64>> {
    use std::io::BufRead;
    let mut pasos = pasos.to_vec();
    pasos.sort_unstable();
    pasos.dedup();
    let f = std::fs::File::open(carpeta(g).join(format!("{g}.traza.txt"))).expect("la traza");
    let (mut cur, mut out, mut k) = (HashMap::new(), HashMap::new(), 0);
    for l in std::io::BufReader::new(f).lines() {
        let l = l.unwrap();
        if let Some(n) = l.strip_prefix("@ ") {
            let n: u32 = n.trim().parse().unwrap();
            while k < pasos.len() && pasos[k] <= n {
                out.insert(pasos[k], cur.clone());
                k += 1;
            }
            if k == pasos.len() {
                break;
            }
            continue;
        }
        if !prefijos.iter().any(|p| l.starts_with(p.as_str())) {
            continue;
        }
        if let Some((c, v)) = l.split_once('=')
            && let Ok(v) = v.parse::<i64>()
        {
            cur.insert(c.to_string(), v);
        }
    }
    for &p in &pasos[k..] {
        out.insert(p, cur.clone());
    }
    out
}

/// Si entre las grabaciones está `g`: las que tienen los potenciadores cogidos de verdad (`mata2_12_2`,
/// `recoger_12_2`, `recoger_12_3`), para exigirlos solo con ellas.
fn hay_grabacion(g: &str) -> bool {
    grabaciones().iter().any(|x| x == g)
}

/// Un nombre de la memoria sin su dirección (`g_PushDir (ram:80099400)` → `g_PushDir`).
fn nombre_mem(m: &oraculo::vectores::Mem) -> &str {
    m.nombre.split(" (").next().unwrap()
}

/// El valor antes de la llamada de una palabra de la memoria que cambió.
fn mem_antes(l: &Llamada, nombre: &str) -> Option<i64> {
    l.mem
        .iter()
        .find(|m| nombre_mem(m) == nombre)
        .and_then(|m| m.antes.numero())
}

/// El estado `c` con los cambios de la memoria de la llamada: lo de antes o lo de después.
fn con_mem(mut c: HashMap<String, i64>, l: &Llamada, despues_: bool) -> HashMap<String, i64> {
    for m in &l.mem {
        let v = if despues_ { &m.despues } else { &m.antes };
        if let Some(v) = v.numero() {
            c.insert(nombre_mem(m).to_string(), v);
        }
    }
    c
}

/// El estado `c` con el `PlayerCtl` del argumento `arg` (tipado) como el del jugador `k`, y sus banderas.
fn con_arg(
    mut c: HashMap<String, i64>,
    l: &Llamada,
    arg: &str,
    js: &Jugadores,
    k: usize,
) -> HashMap<String, i64> {
    let pfx = js.ctl(k);
    for (campo, v) in l.campos_antes(arg).0 {
        if let Some(x) = campo.strip_prefix("ctl.") {
            c.insert(format!("{pfx}{x}"), v);
        } else if campo == "flags" {
            c.insert(js.flags(k), v);
        }
    }
    c
}

/// Los potenciadores de un `PlayerCtl` del estado `c` (prefijo `pfx`).
fn lista(c: &HashMap<String, i64>, pfx: &str) -> Vec<Potenciador> {
    let n = c.get(&format!("{pfx}numPowerups")).copied().unwrap_or(0);
    (0..n)
        .map(|i| {
            let kind = c[&format!("{pfx}powerups[{i}].kind")];
            Potenciador {
                poder: Poder::de_clase(kind as u16)
                    .unwrap_or_else(|| panic!("{pfx}powerups[{i}]: clase {kind}")),
                tiempo: c[&format!("{pfx}powerups[{i}].time")] as i16,
            }
        })
        .collect()
}

/// Los parámetros de los potenciadores (`fireShift`, `damageUpShift`, `damageDownShift`, `slowShift`) del port.
fn parametros(d: &sim::partida::DelJugador) -> [(&'static str, u8); 4] {
    [
        ("fireShift", d.cadencia),
        ("damageUpShift", d.mas_dano),
        ("damageDownShift", d.menos_dano),
        ("slowShift", d.lento),
    ]
}

/// Pone en los dos jugadores del port lo del estado `c` del nativo: sus potenciadores, sus parámetros y si están
/// muertos (`OBJ_DEAD | OBJ_BROKEN`: `muerte`).
fn poner_jugadores(m: &mut sim::Mundo, js: &Jugadores, c: &HashMap<String, i64>) {
    for (k, j) in m.jugadores.iter_mut().enumerate().take(2) {
        let pfx = js.ctl(k);
        let muerto = c.get(&js.flags(k)).is_some_and(|f| f & MUERTO != 0);
        j.muerte = u16::from(muerto);
        j.partida.potenciadores = lista(c, &pfx);
        let d = &mut j.partida;
        let p = |x: &str| c.get(&format!("{pfx}{x}")).map(|&v| v as u8);
        d.cadencia = p("fireShift").unwrap_or(d.cadencia);
        d.mas_dano = p("damageUpShift").unwrap_or(d.mas_dano);
        d.menos_dano = p("damageDownShift").unwrap_or(d.menos_dano);
        d.lento = p("slowShift").unwrap_or(d.lento);
    }
}

/// Los dos jugadores del port frente al estado `c` del nativo después: sus potenciadores (ranura, clase y tiempo,
/// negativo en pausa), cuántos y los parámetros que cambian.
fn comparar_jugadores(m: &sim::Mundo, js: &Jugadores, c: &HashMap<String, i64>, donde: &str) {
    for (k, j) in m.jugadores.iter().enumerate().take(2) {
        let pfx = js.ctl(k);
        let d = &j.partida;
        assert_eq!(
            d.potenciadores,
            lista(c, &pfx),
            "{donde}: los potenciadores del jugador {k}"
        );
        for (campo, v) in parametros(d) {
            if let Some(&x) = c.get(&format!("{pfx}{campo}")) {
                assert_eq!(i64::from(v), x, "{donde}: {campo} del jugador {k}");
            }
        }
    }
}

/// `PL_HOLSTERING` (`PlayerCtl.flags`): guardando el arma (`Player_HolsterWeapon`).
const GUARDANDO: i64 = 0x800;

/// Pone en las armas de los dos jugadores del port las del estado `c` del nativo que trae: la ranura en la mano
/// (`slot`), la reserva y su máximo (`ammo`, `ammoMax`), el cargador (`clip`) y si está cambiando de arma
/// (`switching`).
fn poner_municion(m: &mut sim::Mundo, js: &Jugadores, c: &HashMap<String, i64>) {
    for (k, j) in m.jugadores.iter_mut().enumerate().take(2) {
        let pfx = js.ctl(k);
        let a = &mut j.armas;
        if let Some(&s) = c.get(&format!("{pfx}slot")) {
            a.ranura = s as u8;
        }
        for (campo, v) in [
            ("ammo", &mut a.municion),
            ("ammoMax", &mut a.municion_max),
            ("clip", &mut a.cargador),
        ] {
            for (r, x) in v.iter_mut().enumerate() {
                if let Some(&n) = c.get(&format!("{pfx}{campo}[{r}]")) {
                    *x = n as i16;
                }
            }
        }
        if let Some(&s) = c.get(&format!("{pfx}switching")) {
            a.cambiando = s != 0;
        }
    }
}

/// Las armas de los dos jugadores del port frente al estado `c` del nativo después: la reserva y el cargador de cada
/// ranura, la ranura en la mano y, si alguno guarda el arma (`Player_HolsterWeapon`: `PL_HOLSTERING` y `switching`),
/// que el port también la guarda. Devuelve cuántas ranuras compara.
fn comparar_municion(
    m: &sim::Mundo,
    js: &Jugadores,
    c: &HashMap<String, i64>,
    donde: &str,
) -> usize {
    let mut n = 0;
    for (k, j) in m.jugadores.iter().enumerate().take(2) {
        let pfx = js.ctl(k);
        let a = &j.armas;
        for (campo, v) in [("ammo", &a.municion), ("clip", &a.cargador)] {
            for (r, &x) in v.iter().enumerate() {
                if let Some(&y) = c.get(&format!("{pfx}{campo}[{r}]")) {
                    assert_eq!(i64::from(x), y, "{donde}: {campo}[{r}] del jugador {k}");
                    n += 1;
                }
            }
        }
        if let Some(&s) = c.get(&format!("{pfx}slot")) {
            assert_eq!(i64::from(a.ranura), s, "{donde}: slot del jugador {k}");
        }
        if let (Some(&f), Some(&s)) = (
            c.get(&format!("{pfx}flags")),
            c.get(&format!("{pfx}switching")),
        ) {
            assert_eq!(
                a.cambiando,
                f & GUARDANDO != 0 && s != 0,
                "{donde}: guarda el arma el jugador {k}"
            );
        }
    }
    n
}

/// La semilla de `rand` del nativo: la palabra tras `g_CrtSavedRa` (la `seed` de la libc de PSY-Q), si la llamada la
/// cambia. Se ha comprobado que la de después es la de antes tras las llamadas a `rand` (7 en el `Powerup_Grant` del
/// azar de `recoger_12_2`).
const SEMILLA: &str = "g_CrtSavedRa+0x4";

/// Pone la semilla de `rand` y el empujón del nativo de antes de la llamada en el mundo del port.
fn poner_globales(m: &mut sim::Mundo, l: &Llamada) {
    if let Some(s) = mem_antes(l, SEMILLA) {
        m.rand = sim::rand::Rand::new(s as u32);
    }
    if let Some(e) = mem_antes(l, "g_PushDir") {
        m.partida.empuje = e as u8;
    }
}

/// La semilla de `rand` y el empujón (`g_PushDir`) del port después frente a los del nativo, si los cambia.
fn comparar_globales(m: &sim::Mundo, l: &Llamada, donde: &str) {
    if let Some(s) = mem(l, SEMILLA).and_then(Valor::numero) {
        assert_eq!(i64::from(m.rand.estado()), s, "{donde}: la semilla de rand");
    }
    if let Some(e) = mem(l, "g_PushDir").and_then(Valor::numero) {
        assert_eq!(i64::from(m.partida.empuje), e, "{donde}: g_PushDir");
    }
}

/// `Powerup_Grant` (powerup.c:842): el potenciador `kind` va al dueño del recogible (`hPlayer`) o, si perjudica, a su
/// rival; si ya tiene uno de esa clase lo renueva en su ranura, si no va a la siguiente y, con las 4 ocupadas, no se
/// lo da (NULL); el tiempo es el del bloque (`u.fx.time`), negativo si él o su rival están muertos; los parámetros
/// (`fireShift`…) y, en el empujón, `g_PushDir` al azar (`rand`); en los de mandos, `CtlLoadSchemeAltered`. El port:
/// [`sim::Mundo::conceder`] con los potenciadores, los parámetros y la muerte de los dos jugadores del nativo (de su
/// traza al acabar el paso anterior, con lo que la llamada cambia en la memoria) y la semilla de `rand` del nativo; se
/// comparan a quién se lo da, los potenciadores y los parámetros de los dos después, `g_PushDir` y la semilla. En los
/// de mandos, los mandos del port son los de la `CtlLoadSchemeAltered` que llama el nativo en el mismo paso
/// (`mandos_del_port`: al revés, o al azar con la semilla de antes de esa llamada), que `ctl_axis_set_stick` y
/// `ctl_digital_set_buttons` comparan con los ejes y los botones que pone el nativo; tiene que haber uno al revés y uno
/// al azar.
#[test]
fn powerup_grant() {
    let (mut n, mut reves, mut azar) = (0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_Grant");
        if ls.is_empty() {
            continue;
        }
        let esquemas = llamadas(&g, "CtlLoadSchemeAltered");
        let Some((_, _, m)) = partida(&g) else {
            sin_disco!()
        };
        let js = Jugadores::de(&g);
        let pasos: Vec<u32> = ls.iter().map(|l| l.paso).collect();
        let traza = traza_antes(&g, &pasos, &js.prefijos());
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let poder = Poder::de_clase(num(l, "kind") as u16).expect("potenciador");
            assert_eq!(
                i64::from(poder.duracion()),
                antes(l, "pickup.u.fx.time"),
                "{donde}: lo que dura"
            );
            let dueno = js.de_handle(antes(l, "pickup.hPlayer"));
            let param = antes(l, "pickup.u.fx.param") as u8;
            let antes_ = con_mem(traza[&l.paso].clone(), l, false);
            let mut mm = m.clone();
            poner_jugadores(&mut mm, &js, &antes_);
            poner_globales(&mut mm, l);
            let a = mm.conceder(dueno, poder, param);
            let nativo = match l.vuelve.as_ref() {
                Some(Valor::Numero(0)) => None,
                _ => Some(js.de_arg_vuelta(l)),
            };
            assert_eq!(a, nativo, "{donde}: a quién ({poder:?}, dueño {dueno})");
            comparar_jugadores(&mm, &js, &con_mem(antes_, l, true), &donde);
            comparar_globales(&mm, l, &donde);
            if matches!(poder, Poder::Reves | Poder::Azar)
                && let Some(a) = a
            {
                let es: Vec<&Llamada> = esquemas
                    .iter()
                    .filter(|e| e.paso == l.paso && num(e, "effect") != 0)
                    .collect();
                assert_eq!(es.len(), 1, "{donde}: el CtlLoadSchemeAltered del nativo");
                let (mc, _) = mandos_del_port(es[0]);
                assert_eq!(mm.jugadores[a].partida.mandos, Some(mc), "{donde}: mandos");
                if poder == Poder::Reves {
                    reves += 1;
                } else {
                    azar += 1;
                }
            }
            n += 1;
        }
    }
    eprintln!(
        "powerup_grant: {n} llamadas ({reves} con los mandos al revés y {azar} al azar comparados)"
    );
    assert!(!con_datos() || (reves > 0 && azar > 0), "{reves} {azar}");
    if con_datos() && (hay_grabacion("mata2_12_2") || hay_grabacion("recoger_12_2")) {
        assert!(n >= 1, "{n}");
    }
}

impl Jugadores {
    /// El jugador que devuelve una llamada (`vuelve=obj[H]`).
    fn de_arg_vuelta(&self, l: &Llamada) -> usize {
        match l.vuelve.as_ref() {
            Some(Valor::Puntero(t)) => usize::from(*t != self.p0),
            v => panic!("paso {}: vuelve {v:?}", l.paso),
        }
    }
}

/// `Powerup_Expire` (powerup.c:962): deshace el efecto del potenciador `kind`: los mandos vuelven a los del jugador
/// (`CtlLoadSchemeAltered` con el efecto 0) y el empujón para (`SetPushDir(0)`) solo si el otro jugador no lo tiene
/// también. Las banderas (`powerFlags`) el port no las tiene: salen de la lista, de la que lo quita
/// `Powerups_Update`. El port: [`sim::Mundo::acabar_potenciador`] con los potenciadores de los dos jugadores (el del
/// `ctl` de la llamada y el otro de la traza); se comparan los mandos y `g_PushDir`.
#[test]
fn powerup_expire() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerup_Expire");
        if ls.is_empty() {
            continue;
        }
        let Some((_, _, m)) = partida(&g) else {
            sin_disco!()
        };
        let js = Jugadores::de(&g);
        let pasos: Vec<u32> = ls.iter().map(|l| l.paso).collect();
        let traza = traza_antes(&g, &pasos, &js.prefijos());
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let poder = Poder::de_clase(num(l, "kind") as u16).expect("potenciador");
            let k = js.de_arg(l, "obj");
            let mut antes_ = traza[&l.paso].clone();
            for (campo, v) in l.campos_antes("ctl").0 {
                antes_.insert(format!("{}{campo}", js.ctl(k)), v);
            }
            let antes_ = con_mem(antes_, l, false);
            let mut mm = m.clone();
            poner_jugadores(&mut mm, &js, &antes_);
            let otro_empuja = mm.jugadores[1 - k].partida.tiene(Poder::Empuje);
            // El empujón de antes: el de la memoria si cambia; si no, sigue (con el del otro, uno cualquiera).
            mm.partida.empuje = mem_antes(l, "g_PushDir").map_or(
                if otro_empuja && poder == Poder::Empuje {
                    2
                } else {
                    0
                },
                |e| e as u8,
            );
            let empuje = mm.partida.empuje;
            if matches!(poder, Poder::Reves | Poder::Azar) {
                mm.jugadores[k].partida.mandos = Some(MandosCambiados::REVES);
            }
            mm.acabar_potenciador(k, poder);
            if matches!(poder, Poder::Reves | Poder::Azar) {
                assert_eq!(mm.jugadores[k].partida.mandos, None, "{donde}: mandos");
            }
            let nativo = mem(l, "g_PushDir")
                .and_then(Valor::numero)
                .unwrap_or(i64::from(empuje));
            assert_eq!(
                i64::from(mm.partida.empuje),
                nativo,
                "{donde}: g_PushDir ({poder:?}, el otro empuja {otro_empuja})"
            );
            n += 1;
        }
    }
    eprintln!("powerup_expire: {n} llamadas");
    if con_datos() && (hay_grabacion("mata2_12_2") || hay_grabacion("recoger_12_2")) {
        assert!(n >= 1, "{n}");
    }
}

/// Los `Powerup_OnTouch*` de los potenciadores y de lo que se suelta (powerup.c:168-490): con el que lo toca muerto
/// (`Powerup_CanTake`), no lo coge (vuelve 0) y no cambia nada; vivo, `Powerup_Grant` (lo que se suelta: la munición
/// de sus cuatro armas con `Player_AddAmmo` al que lo toca; el cambio de munición: el cargador y la reserva mayores de
/// cada ranura para el que lo coge y los menores para el otro, y guarda el arma quien se queda sin la de la mano; en
/// los dos, con el dueño muerto y el truco de soltar, el rechazo) y, si se lo queda, `Powerup_Announce` y
/// `Powerup_Taken`. El port: [`sim::recogible::puede_coger`] con el muerto y, vivo, [`sim::Mundo::tocar_partida`] con
/// un recogible de la clase del de la llamada, su dueño (`hPlayer`) y, lo que se suelta, la munición de su `DropCtl`
/// (`*obj.ctl.drop.*`), los dos jugadores del nativo (el que lo toca, de la llamada; el otro, de la traza) con sus
/// potenciadores y sus armas, la semilla de `rand` y el truco de la grabación; se comparan si lo coge, los
/// potenciadores y los parámetros de los dos después, la reserva, el cargador, la ranura y el guardar el arma de los
/// dos, a quién se anuncia (el `obj` de su `Powerup_Announce`), `g_PushDir` y la semilla. Y las voces que suenan en
/// el port al tocarlo (la del anuncio, del `Powerup_Announce` anidado; en lo que se suelta, la de recargar de cada
/// `Player_AddAmmo`, `Sound_Play(bank, reloadSnd, obj, 0x10000, 0, 0x7FFF, 0, 0, 0, 0, flags)`, projectile.c:72; en el
/// cambio de munición, la de guardar el arma de `Player_HolsterWeapon` de quien la guarda, que el port hace sonar en
/// su paso: [`sim::mundo::sonidos_guardar_recargar`]) frente a las que enciende el nativo en `g_Voices`
/// ([`comparar_voces`], todos los campos que trae la memoria), o que ninguno suena (el muerto y el rechazo). Devuelve
/// las llamadas, las del muerto, las que lo cogen y las voces comparadas.
fn on_touch_potenciador(funcion: &str, otro: &str, efecto: Efecto) -> (usize, usize, usize, usize) {
    let (mut n, mut muertos, mut cogidos, mut anunciados) = (0, 0, 0, 0);
    let mut voces = 0;
    let mut campos = std::collections::BTreeMap::new();
    let mut a_otro = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, funcion);
        if ls.is_empty() {
            continue;
        }
        let Some((_, esc, m)) = partida(&g) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return (0, 0, 0, 0);
        };
        let js = Jugadores::de(&g);
        let anuncios = llamadas(&g, "Powerup_Announce");
        let vivos: Vec<u32> = ls
            .iter()
            .filter(|l| antes(l, &format!("{otro}.flags")) & NO_COGE == 0)
            .map(|l| l.paso)
            .collect();
        let traza = if vivos.is_empty() {
            HashMap::new()
        } else {
            traza_antes(&g, &vivos, &js.prefijos())
        };
        for l in &ls {
            let donde = format!("{g} {funcion} llamada {} paso {}", l.n, l.paso);
            let vuelve = vuelta(l);
            if antes(l, &format!("{otro}.flags")) & NO_COGE != 0 {
                assert!(!sim::recogible::puede_coger(true, efecto), "{donde}");
                assert_eq!(vuelve, 0, "{donde}: muerto");
                assert!(
                    !l.mem.iter().any(|x| x.nombre.contains(".ctl.powerups")),
                    "{donde}: muerto, no da nada"
                );
                assert!(voces_escritas(l).is_empty(), "{donde}: muerto, sin voz");
                muertos += 1;
                n += 1;
                continue;
            }
            let clase = antes(l, "obj.ctl.index") as u8;
            let c = &esc.recogibles[usize::from(clase)];
            assert_eq!(
                std::mem::discriminant(&c.efecto),
                std::mem::discriminant(&efecto),
                "{donde}: la clase {clase} es {:?}",
                c.efecto
            );
            if let (Efecto::Potenciador(p, _), Efecto::Potenciador(q, _)) = (c.efecto, efecto) {
                assert_eq!(p, q, "{donde}: la clase {clase}");
            }
            let k = js.de_arg(l, otro);
            let antes_ = con_mem(con_arg(traza[&l.paso].clone(), l, otro, &js, k), l, false);
            let mut mm = m.clone();
            poner_jugadores(&mut mm, &js, &antes_);
            poner_municion(&mut mm, &js, &antes_);
            poner_globales(&mut mm, l);
            let mut r = recogible(l, "obj", clase);
            r.reaparece = opcion(antes(l, "obj.ctl.respawn"));
            r.dueno = Some(js.de_handle(antes(l, "obj.ctl.hPlayer")) as u8);
            // Lo que se suelta lleva, en su `DropCtl` (el nativo lo saca aparte: `*obj.ctl.drop.*`), la ranura y la
            // munición de las cuatro armas del que murió, que `Powerup_OnTouchDrop` da con `Player_AddAmmo`.
            if efecto == Efecto::Suelta {
                r.suelta = (0..4)
                    .map(|i| {
                        (
                            antes(l, &format!("obj.ctl.drop.slots[{i}]")) as u8,
                            antes(l, &format!("obj.ctl.drop.ammo[{i}]")) as i16,
                        )
                    })
                    .collect();
            }
            mm.recogibles = vec![r];
            mm.sonidos.clear();
            for j in &mut mm.jugadores {
                j.armas.guardada = false;
            }
            let sigue = mm.tocar_partida(&esc, k, 0);
            let cogido = !sigue || mm.recogibles.first().is_some_and(|r| r.oculto > 0);
            assert_eq!(i64::from(cogido), vuelve, "{donde}: lo coge");
            let mut sonidos = mm.sonidos.clone();
            for j in &mm.jugadores {
                if j.armas.guardada
                    && let Some(d) = j.armas.arma(&esc.armas)
                {
                    sonidos.extend(sim::mundo::sonidos_guardar_recargar(
                        d,
                        true,
                        false,
                        j.entidad,
                        Vec3Fx::CERO,
                    ));
                }
            }
            let entidades: Vec<_> = mm.jugadores.iter().map(|j| j.entidad).collect();
            voces += comparar_voces(
                &sonidos,
                l,
                &entidades,
                &|x| js.de_handle(x),
                &donde,
                &mut campos,
            );
            let despues_ = con_mem(antes_, l, true);
            comparar_jugadores(&mm, &js, &despues_, &donde);
            let ranuras = comparar_municion(&mm, &js, &despues_, &donde);
            assert!(
                ranuras >= 8,
                "{donde}: las armas de los dos ({ranuras} ranuras)"
            );
            // A quién se anuncia (el que lo toca o, con el truco de soltar, en lo que se suelta y el cambio de munición,
            // el dueño; en los demás, al que `Powerup_Grant` da el potenciador): el `obj` de la llamada a
            // `Powerup_Announce` que hace esta en el mismo paso.
            if cogido
                && let Some(a) = anuncios
                    .iter()
                    .find(|a| a.paso == l.paso && a.desde.as_deref() == Some(funcion))
            {
                let port = mm.jugadores.iter().take(2).position(|j| {
                    j.partida
                        .anuncio
                        .as_ref()
                        .is_some_and(|x| x.clase == Some(clase))
                });
                assert_eq!(
                    port,
                    Some(js.de_arg(a, "obj")),
                    "{donde}: a quién se anuncia"
                );
                anunciados += 1;
                a_otro += usize::from(js.de_arg(a, "obj") != k);
            }
            // Divergencia que se descuenta (docs/divergencias.md, «Dos generadores aleatorios»): al cogerlo, la voz
            // del anuncio (`Powerup_Announce` → `Sound_Play`) gasta un `rand` del nativo para el tono
            // (sound.c:268-269), y el port no gasta el de la partida en el tono.
            if cogido && let Some(s) = mem(l, SEMILLA).and_then(Valor::numero) {
                let mut r = mm.rand.clone();
                r.rand();
                assert_eq!(
                    i64::from(r.estado()),
                    s,
                    "{donde}: la semilla de rand (con el del tono de la voz)"
                );
                mm.rand = sim::rand::Rand::new(s as u32);
            }
            comparar_globales(&mm, l, &donde);
            if cogido {
                cogidos += 1;
            }
            n += 1;
        }
    }
    eprintln!(
        "{funcion}: {n} llamadas ({muertos} con el que lo toca muerto, {cogidos} lo cogen, {anunciados} con su anuncio, \
         {a_otro} anunciados al otro, {voces} voces comparadas); campos de la voz escritos y comparados: {campos:?}"
    );
    // Los vectores de `Powerup_Announce` llegan hasta 300 llamadas por corrida (`--vectores-max`): en las largas, las
    // cogidas del final pueden quedarse sin la suya.
    assert!(
        cogidos == 0 || anunciados >= 1,
        "{funcion}: ninguna cogida con su Powerup_Announce"
    );
    (n, muertos, cogidos, voces)
}

/// Las pruebas de los `Powerup_OnTouch*`: la función, su argumento del que lo toca, el efecto de su clase y lo que se
/// exige con los datos de T9: con llamadas, alguna con el que lo toca muerto y, si está la grabación `$viva`, alguna
/// que lo coge y `$voces` voces comparadas o más.
macro_rules! on_touch {
    ($prueba:ident, $funcion:literal, $otro:literal, $efecto:expr, $viva:expr, $voces:expr) => {
        #[doc = concat!(
            "`", $funcion, "`: ver `on_touch_potenciador`; con los datos, ", stringify!($voces),
            " voces comparadas o más."
        )]
        #[test]
        fn $prueba() {
            let (n, muertos, cogidos, voces) = on_touch_potenciador($funcion, $otro, $efecto);
            if con_datos() {
                let viva: Option<&str> = $viva;
                assert!(n == 0 || muertos >= 1, "{n} {muertos}");
                assert!(
                    viva.is_none_or(|g| !hay_grabacion(g) || (cogidos >= 1 && voces >= $voces)),
                    "{cogidos} {voces}"
                );
            }
        }
    };
}

on_touch!(
    powerup_on_touch_drop,
    "Powerup_OnTouchDrop",
    "other",
    Efecto::Suelta,
    Some("suelta_12_2"),
    10
);
on_touch!(
    powerup_on_touch_fire_rate,
    "Powerup_OnTouchFireRate",
    "other",
    Efecto::Potenciador(Poder::Cadencia, 0),
    Some("mata2_12_2"),
    1
);
on_touch!(
    powerup_on_touch_achilles,
    "Powerup_OnTouchAchilles",
    "other",
    Efecto::Potenciador(Poder::Aquiles, 0),
    Some("mata2_12_5"),
    1
);
on_touch!(
    powerup_on_touch_blink,
    "Powerup_OnTouchBlink",
    "other",
    Efecto::Potenciador(Poder::Transporte, 0),
    Some("muere1_12_2"),
    1
);
on_touch!(
    powerup_on_touch_ricochet,
    "Powerup_OnTouchRicochet",
    "other",
    Efecto::Potenciador(Poder::Rebote, 0),
    Some("rebote_12_2"),
    1
);
on_touch!(
    powerup_on_touch_damage_up,
    "Powerup_OnTouchDamageUp",
    "other",
    Efecto::Potenciador(Poder::MasDano, 0),
    Some("recoger_12_3"),
    2
);
on_touch!(
    powerup_on_touch_damage_down,
    "Powerup_OnTouchDamageDown",
    "other",
    Efecto::Potenciador(Poder::MenosDano, 0),
    Some("toma_12_2_633"),
    1
);
on_touch!(
    powerup_on_touch_air,
    "Powerup_OnTouchAir",
    "other",
    Efecto::Potenciador(Poder::Aire, 0),
    Some("aire_12_5_2849"),
    1
);
on_touch!(
    powerup_on_touch_swap_ammo,
    "Powerup_OnTouchSwapAmmo",
    "player",
    Efecto::Potenciador(Poder::CambioMunicion, 0),
    Some("cambio_12_2"),
    1
);
on_touch!(
    powerup_on_touch_freeze,
    "Powerup_OnTouchFreeze",
    "other",
    Efecto::Potenciador(Poder::Parado, 0),
    Some("parado_12_2"),
    1
);
on_touch!(
    powerup_on_touch_slow,
    "Powerup_OnTouchSlow",
    "other",
    Efecto::Potenciador(Poder::Lento, 0),
    Some("lento_12_2"),
    1
);
on_touch!(
    powerup_on_touch_reverse,
    "Powerup_OnTouchReverse",
    "other",
    Efecto::Potenciador(Poder::Reves, 0),
    Some("mata2_12_5"),
    1
);
on_touch!(
    powerup_on_touch_random,
    "Powerup_OnTouchRandom",
    "other",
    Efecto::Potenciador(Poder::Azar, 0),
    Some("recoger_12_2"),
    2
);
on_touch!(
    powerup_on_touch_force,
    "Powerup_OnTouchForce",
    "other",
    Efecto::Potenciador(Poder::Empuje, 0),
    Some("mata2_12_2"),
    1
);

/// Los mandos que tiene el port tras una llamada a `CtlLoadSchemeAltered` (control.c:514) con el efecto `effect`:
/// los del jugador, el esquema 1 sin cambiar ([`MandosCambiados::NORMAL`]), al revés ([`MandosCambiados::REVES`]) o
/// al azar ([`MandosCambiados::azar`] con la semilla de `rand` del nativo de antes de la llamada).
fn mandos_del_port(l: &Llamada) -> (MandosCambiados, Option<sim::rand::Rand>) {
    match num(l, "effect") {
        2 => {
            let mut r = sim::rand::Rand::new(mem_antes(l, SEMILLA).expect("la semilla") as u32);
            (MandosCambiados::azar(&mut r), Some(r))
        }
        1 => (MandosCambiados::REVES, None),
        _ => (MandosCambiados::NORMAL, None),
    }
}

/// `CtlLoadSchemeAltered` (control.c:514): el esquema del jugador (`ctlScheme`, `ctlInvert`) cambiado por el efecto:
/// 1, al revés (todo invertido, el cabeceo al contrario que `ctlInvert`); 2, al azar (`flip`, `inv` y los cuatro ejes
/// sin repetir, con `rand`); 0, el del jugador. El port solo tiene el esquema 1: sus mandos ([`MandosCambiados`])
/// cambian el stick y los botones de cada control sobre él. Se comparan la vuelta, que el jugador del port no invierte el cabeceo
/// (`flip` 0 en las del efecto 0 y 1), que su esquema es el 1 (el del port, `sim::mando`; los ejes los compara
/// `ctl_axis_set_stick`) y, en las del azar, que `rand` avanza igual que en el port (la semilla de después).
#[test]
fn ctl_load_scheme_altered() {
    let (mut n, mut azar, mut reves) = (0, 0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "CtlLoadSchemeAltered") {
            reves += usize::from(num(&l, "effect") == 1);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            assert_eq!(vuelta(&l), 0, "{donde}");
            assert_eq!(num(&l, "scheme"), 1, "{donde}: el esquema del jugador");
            let (_, r) = mandos_del_port(&l);
            match r {
                Some(r) => {
                    assert_eq!(
                        Some(i64::from(r.estado())),
                        mem(&l, SEMILLA).and_then(Valor::numero),
                        "{donde}: la semilla de después"
                    );
                    azar += 1;
                }
                None => assert_eq!(num(&l, "flip"), 0, "{donde}: ctlInvert"),
            }
            n += 1;
        }
    }
    eprintln!("ctl_load_scheme_altered: {n} llamadas ({azar} al azar, {reves} al revés)");
    if con_datos() && hay_grabacion("recoger_12_2") {
        assert!(n >= 2 && azar >= 1, "{n} {azar}");
    }
    if con_datos() && hay_grabacion("mata2_12_5") {
        assert!(reves >= 1, "{reves}");
    }
}

/// Las llamadas de `funcion` de cada `CtlLoadSchemeAltered` de una grabación: las 4 de su paso y su mando, por eje.
fn por_esquema<'a>(
    esquemas: &'a [Llamada],
    ls: &'a [Llamada],
) -> impl Iterator<Item = (&'a Llamada, [&'a Llamada; 4])> {
    esquemas.iter().filter_map(|e| {
        let de: Vec<&Llamada> = ls
            .iter()
            .filter(|l| l.paso == e.paso && num(l, "pad") == num(e, "port"))
            .collect();
        let v: Vec<&Llamada> = (0..4)
            .filter_map(|i| de.iter().copied().find(|l| num(l, "i") == i))
            .collect();
        <[&Llamada; 4]>::try_from(v).ok().map(|v| (e, v))
    })
}

/// `CtlAxisSetStick` (control.c:183) desde `CtlLoadSchemeAltered` (control.c:686-689): el stick y la inversión de
/// cada control (andar, de lado, el cabeceo y el giro: `inv`, `inv`, `flip`, `inv`). El port: el stick
/// ([`MandosCambiados::sticks`]) y la inversión de sus mandos (`mandos_del_port`).
#[test]
fn ctl_axis_set_stick() {
    let mut n = 0;
    for g in grabaciones() {
        let esquemas = llamadas(&g, "CtlLoadSchemeAltered");
        let ls = llamadas(&g, "CtlAxisSetStick");
        for (e, ejes) in por_esquema(&esquemas, &ls) {
            let (mc, _) = mandos_del_port(e);
            for (i, l) in ejes.iter().enumerate() {
                let donde = format!(
                    "{g} llamada {} paso {} (efecto {})",
                    l.n,
                    l.paso,
                    num(e, "effect")
                );
                let inv = if i == 2 { mc.flip } else { mc.inv };
                assert_eq!(
                    (num(l, "stick"), num(l, "invert")),
                    (i64::from(mc.sticks[i]), i64::from(inv)),
                    "{donde}: control {i}: (stick, invertido)"
                );
                n += 1;
            }
        }
    }
    eprintln!("ctl_axis_set_stick: {n} llamadas");
    if con_datos() && hay_grabacion("recoger_12_2") {
        assert!(n >= 8, "{n}");
    }
}

/// `CtlDigitalSetButtons` (control.c:56) desde `CtlLoadSchemeAltered` (control.c:690-693): los botones del sentido
/// negativo y del positivo y la inversión de cada control. El port: los botones ([`MandosCambiados::botones`]) y la
/// inversión de sus mandos (`mandos_del_port`).
#[test]
fn ctl_digital_set_buttons() {
    let mut n = 0;
    for g in grabaciones() {
        let esquemas = llamadas(&g, "CtlLoadSchemeAltered");
        let ls = llamadas(&g, "CtlDigitalSetButtons");
        for (e, ejes) in por_esquema(&esquemas, &ls) {
            let (mc, _) = mandos_del_port(e);
            for (i, l) in ejes.iter().enumerate() {
                let donde = format!(
                    "{g} llamada {} paso {} (efecto {})",
                    l.n,
                    l.paso,
                    num(e, "effect")
                );
                let inv = if i == 2 { mc.flip } else { mc.inv };
                let [neg, pos] = mc.botones[i];
                assert_eq!(
                    (num(l, "btnNeg"), num(l, "btnPos"), num(l, "invert")),
                    (i64::from(neg), i64::from(pos), i64::from(inv)),
                    "{donde}: control {i}: (negativo, positivo, invertido)"
                );
                n += 1;
            }
        }
    }
    eprintln!("ctl_digital_set_buttons: {n} llamadas");
    if con_datos() && hay_grabacion("recoger_12_2") {
        assert!(n >= 8, "{n}");
    }
}

/// Los textos (`g.g_TextCount`, `g.g_Texts[k].*`) de la traza del nativo al acabar el paso anterior a cada uno de
/// `pasos`, como [`Valor`].
fn traza_textos(g: &str, pasos: &[u32]) -> HashMap<u32, HashMap<String, Valor>> {
    use std::io::BufRead;
    // Al acabar el paso P − 1: lo último antes del bloque de P (o del primero de después).
    let mut pasos = pasos.to_vec();
    pasos.sort_unstable();
    pasos.dedup();
    let f = std::fs::File::open(carpeta(g).join(format!("{g}.traza.txt"))).expect("la traza");
    let (mut cur, mut out, mut k) = (HashMap::new(), HashMap::new(), 0);
    for l in std::io::BufReader::new(f).lines() {
        let l = l.unwrap();
        if let Some(n) = l.strip_prefix("@ ") {
            let n: u32 = n.trim().parse().unwrap();
            while k < pasos.len() && pasos[k] <= n {
                out.insert(pasos[k], cur.clone());
                k += 1;
            }
            if k == pasos.len() {
                break;
            }
            continue;
        }
        if !l.starts_with("g.g_Text") {
            continue;
        }
        if let Some((c, v)) = l.split_once('=') {
            cur.insert(c.to_string(), Valor::leer(v));
        }
    }
    for &p in &pasos[k..] {
        out.insert(p, cur.clone());
    }
    out
}

/// La dirección de un puntero `ram:XXXXXXXX`.
fn direccion_ram(v: &Valor) -> Option<u32> {
    match v {
        Valor::Puntero(t) => u32::from_str_radix(t.strip_prefix("ram:")?, 16).ok(),
        _ => None,
    }
}

/// `Powerups_ShowList` (powerup.c:775): quita los textos de la lista del jugador (`TEXT_ID_POWERUPS + pad`) y pone uno
/// por potenciador, desde (0x50, 0x12) y 10 más a la derecha y abajo cada uno: con el tiempo negativo, gris (0x20,
/// `Text_Add`); de 0 a 0xC8, del color del tiempo y apagándose (`Text_AddFading`); si no, 0xC8. El texto es el
/// nombre de su ranura (`ctl->powerups[i].name`, que copia `Powerup_Grant`). El port: [`app::lista_potenciadores`]
/// con los potenciadores del `ctl` de la llamada y las tablas de LEVEL2P del nivel. Los textos del nativo después de
/// la llamada: los de la traza al acabar el paso anterior con lo que cambia la llamada en la memoria (al acabar su paso ya
/// se han apagado un paso: 199 en vez de 200 en `mata2_12_2`, paso 2713). Se comparan cuántos, la
/// posición, el color, si se apaga (`f`), el nombre (el de la tabla del port frente al de la ranura del nativo) y que
/// el texto apunta al nombre de su ranura (`src`: el de la primera más 12, `sizeof(PowerupSlot)`, por ranura, y a la
/// misma distancia del `PlayerCtl` en todas las llamadas).
#[test]
fn powerups_show_list() {
    const TEXT_ID_POWERUPS: i64 = 6;
    let (mut n, mut textos, mut apagandose, mut grises) = (0, 0, 0, 0);
    let mut nombres = std::collections::BTreeMap::new();
    let mut desplazamiento = None;
    for g in grabaciones() {
        let ls = llamadas(&g, "Powerups_ShowList");
        if ls.is_empty() {
            continue;
        }
        let Some((nivel, _, _)) = partida(&g) else {
            sin_disco!()
        };
        let pasos: Vec<u32> = ls.iter().map(|l| l.paso).collect();
        let traza = traza_textos(&g, &pasos);
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let id = TEXT_ID_POWERUPS + antes(l, "obj.ctl.pad");
            let lista: Vec<(Potenciador, String)> = (0..antes(l, "obj.ctl.numPowerups"))
                .map(|i| {
                    let kind = antes(l, &format!("obj.ctl.powerups[{i}].kind"));
                    let nombre: String = (0..4)
                        .map(|c| antes(l, &format!("obj.ctl.powerups[{i}].name[{c}]")) as u8)
                        .take_while(|&b| b != 0)
                        .map(char::from)
                        .collect();
                    let q = Potenciador {
                        poder: Poder::de_clase(kind as u16).expect("potenciador"),
                        tiempo: antes(l, &format!("obj.ctl.powerups[{i}].time")) as i16,
                    };
                    (q, nombre)
                })
                .collect();
            let potenciadores: Vec<Potenciador> = lista.iter().map(|(q, _)| *q).collect();
            let port = app::lista_potenciadores(&potenciadores, &nivel.tablas2p);
            // Los textos del nativo después.
            let mut t = traza[&l.paso].clone();
            for m in &l.mem {
                t.insert(nombre_mem(m).to_string(), m.despues.clone());
            }
            let campo = |k: i64, c: &str| t.get(&format!("g.g_Texts[{k}].{c}")).cloned();
            let numero = |k: i64, c: &str| campo(k, c).and_then(|v| v.numero()).unwrap_or(0);
            // Si la llamada no cambia `g_TextCount`, al acabar hay tantos como al empezar, y al menos uno más que el
            // último que escribe: otra llamada del mismo paso, antes, puede haber añadido textos que la traza del paso
            // anterior no tiene (en `pausa_12_5_2075`, paso 2075, los de la muerte del jugador 0). De los textos de más
            // allá de los que había al acabar el paso anterior, la traza solo tiene restos viejos: cuentan los que
            // escribe la llamada.
            let previos = traza[&l.paso]
                .get("g.g_TextCount")
                .and_then(|v| v.numero())
                .unwrap_or(0);
            let tocados: std::collections::BTreeSet<i64> = l
                .mem
                .iter()
                .filter_map(|m| {
                    let r = nombre_mem(m).strip_prefix("g.g_Texts[")?;
                    r[..r.find(']')?].parse::<i64>().ok()
                })
                .collect();
            let mut cuantos = t["g.g_TextCount"].numero().unwrap();
            if !l.mem.iter().any(|m| nombre_mem(m) == "g.g_TextCount") {
                cuantos = cuantos.max(tocados.last().map_or(0, |u| u + 1));
            }
            let mut nativo: Vec<i64> = (0..cuantos)
                .filter(|&k| numero(k, "id") == id && (k < previos || tocados.contains(&k)))
                .collect();
            nativo.sort_by_key(|&k| numero(k, "x"));
            assert_eq!(nativo.len(), port.len(), "{donde}: cuántos textos");
            let ctl = direccion_ram(l.arg("obj").map_or(&Valor::Numero(0), |_| {
                l.antes.get("obj.ctl").unwrap_or(&Valor::Numero(0))
            }));
            let src0 = nativo
                .first()
                .and_then(|&k| campo(k, "src"))
                .and_then(|v| direccion_ram(&v));
            for (i, (&k, (pos, nombre, color, semi))) in nativo.iter().zip(&port).enumerate() {
                let donde = format!("{donde}: ranura {i}");
                assert_eq!(
                    [numero(k, "x"), numero(k, "y")],
                    pos.map(i64::from),
                    "{donde}: posición"
                );
                assert_eq!(
                    [numero(k, "r"), numero(k, "g"), numero(k, "b")],
                    color.map(i64::from),
                    "{donde}: color"
                );
                assert_eq!(numero(k, "f") != 0, *semi, "{donde}: se apaga");
                assert_eq!(
                    *nombre, lista[i].1,
                    "{donde}: el nombre ({:?})",
                    lista[i].0.poder
                );
                nombres.insert(lista[i].0.poder.clase(), nombre.clone());
                let src = campo(k, "src")
                    .and_then(|v| direccion_ram(&v))
                    .expect("src");
                assert_eq!(src, src0.unwrap() + 12 * i as u32, "{donde}: src");
                if let (Some(c), 0) = (ctl, i) {
                    let d = src - c;
                    assert_eq!(*desplazamiento.get_or_insert(d), d, "{donde}: src − ctl");
                }
                textos += 1;
                apagandose += usize::from(*semi);
                grises += usize::from(lista[i].0.tiempo < 0);
            }
            n += 1;
        }
    }
    eprintln!(
        "powerups_show_list: {n} llamadas, {textos} textos ({grises} grises, {apagandose} apagándose); nombres {nombres:?}; \
         src − ctl {desplazamiento:x?}"
    );
    if con_datos() && hay_grabacion("mata2_12_2") {
        assert!(
            n >= 8 && textos >= 4 && grises >= 1 && apagandose >= 1,
            "{n} {textos}"
        );
    }
}
