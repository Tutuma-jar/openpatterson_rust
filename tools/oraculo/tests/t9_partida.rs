//! Tanda T9 (M08 y M09): los golpes, la muerte y la vuelta a la vida de la partida a dos de LEVEL2P
//! (`src/level2p/player.c`, `main_loop.c`, `powerup.c` y lo de `src/level` que corre en ella) y lo del control, el
//! disparo y la carga de la partida, del port frente al nativo del decomp (`tools/nativo`, `nativo_level2p`), llamada
//! a llamada.
//!
//! Los datos del nativo no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t9`, una
//! subcarpeta por grabación con su `.opgrab`, los `vectores/<función>.txt` y la traza del nativo; su `LEEME.md` dice
//! cómo se hacen). Sin la variable o sin el disco (`OPENPATTERSON_DISC`), las pruebas se saltan con un aviso.
//!
//! Cada prueba toma las entradas de cada llamada del nativo (los argumentos, lo que señalan antes, el `ctl` tipado y,
//! si la función lo gasta, la semilla del `rand` de antes, `ram:800CA2A4`), las pone en el estado del port que crea el
//! juego con el arranque de la grabación (`game::partida::crear`), corre lo que hace el port en su lugar y compara lo
//! que devuelve o deja con lo del nativo después. Lo que la llamada no trae (dónde está el otro jugador, sus
//! potenciadores) sale de la traza del nativo al final del paso (`<g>.traza.txt`).
//!
//! Las funciones de la lista de T9 que no se pueden comparar llamada a llamada llevan el porqué al final del archivo
//! (`SIN_PRUEBA`).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::fijo::{Angulo, Fx, Vec3Fx};
use sim::partida::{DelJugador, Poder, Potenciador};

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

/// Cuántas llamadas de `funcion` hay en todas las grabaciones.
fn total(funcion: &str) -> usize {
    grabaciones()
        .iter()
        .map(|g| llamadas(g, funcion).len())
        .sum()
}

/// El mínimo de comparaciones que se exige con los datos de T9: la mitad de las llamadas que hay.
fn minimo(nombre: &str, funcion: &str, n: usize) {
    eprintln!("{nombre}: {n} llamadas");
    if con_datos() {
        let hay = total(funcion);
        assert!(n * 2 >= hay, "{nombre}: {n} de {hay}");
    }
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

/// Un campo numérico antes de la llamada, si está.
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

/// La línea `mem` de una palabra por su nombre exacto (`g.g_pDropOwner`, `jugador.ctl.lastHitBy`).
fn mem<'a>(l: &'a Llamada, nombre: &str) -> Option<&'a oraculo::vectores::Mem> {
    l.mem
        .iter()
        .find(|m| m.nombre.split(" (").next() == Some(nombre))
}

/// La semilla del `rand` de la libc antes y después de la llamada (la palabra `ram:800CA2A4`, que el nativo nombra
/// por el símbolo de antes, `g_CrtSavedRa+0x4`), si la llamada la cambió.
fn semilla(l: &Llamada) -> Option<(u32, u32)> {
    let m = l.mem.iter().find(|m| m.nombre.contains("800CA2A4"))?;
    Some((m.antes.numero()? as u32, m.despues.numero()? as u32))
}

/// El texto de los primeros bytes que señala un argumento puntero (`*name[0..32]`), hasta el primer 0.
fn texto(l: &Llamada, arg: &str) -> String {
    let b = l
        .bytes
        .get(arg)
        .unwrap_or_else(|| panic!("paso {}: {arg} sin bytes", l.paso));
    let fin = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..fin]).into_owned()
}

/// La grabación del port de una carpeta (`<carpeta>/<carpeta>.opgrab`).
fn grabacion(g: &str) -> sim::Grabacion {
    let p = carpeta(g).join(format!("{g}.opgrab"));
    sim::Grabacion::from_bytes(
        &std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
    )
    .unwrap()
}

/// El nivel del arranque de una grabación, como lo carga el juego. None sin disco.
fn nivel(g: &str) -> Option<game::nivel::Nivel> {
    let p = std::env::var_os("OPENPATTERSON_DISC")?;
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let gr = grabacion(g);
    let o = &gr.arranque.partida;
    Some(game::nivel::cargar_con(&mut d, &gr.arranque.nivel, o).expect("cargar el nivel"))
}

type Partida = Arc<(sim::escenario::Escenario, sim::Mundo)>;

/// El escenario y el mundo recién creado del arranque de una grabación, como los hace el juego
/// (`oraculo::correr::port`), una vez por grabación. None sin disco.
fn partida(g: &str) -> Option<Partida> {
    static HECHAS: OnceLock<Mutex<HashMap<String, Partida>>> = OnceLock::new();
    let h = HECHAS.get_or_init(Default::default);
    if let Some(p) = h.lock().unwrap().get(g) {
        return Some(p.clone());
    }
    let nivel = nivel(g)?;
    let gr = grabacion(g);
    let mundo = game::partida::crear(&nivel, &gr.arranque);
    let esc = game::escenario::escenario(&nivel);
    let p = Arc::new((esc, mundo));
    h.lock().unwrap().insert(g.to_string(), p.clone());
    Some(p)
}

macro_rules! sin_disco {
    () => {{
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    }};
}

/// El handle (`obj[H]`) del jugador 0 (`g_pPlayerObj`, el primero que se crea) de una grabación: el del primer
/// `Player_Init` o, sin sus vectores, `obj[00040003]`, el que tiene en todas las corridas de LEVEL2P.
fn primer_jugador(g: &str) -> String {
    llamadas(g, "Player_Init")
        .first()
        .and_then(|l| match &l.arg("obj")?.valor {
            Valor::Puntero(t) => Some(t.clone()),
            _ => None,
        })
        .unwrap_or_else(|| "obj[00040003]".to_string())
}

/// El jugador de un valor puntero `obj[H]`: el 0 es `g_pPlayerObj` y el 1 el otro.
fn jugador_ptr(v: &Valor, primero: &str) -> Option<usize> {
    match v {
        Valor::Puntero(t) if t.starts_with("obj[") => Some(usize::from(t != primero)),
        _ => None,
    }
}

/// El jugador del objeto de un argumento.
fn jugador_de(l: &Llamada, arg: &str, primero: &str) -> usize {
    jugador_ptr(&l.arg(arg).unwrap().valor, primero)
        .unwrap_or_else(|| panic!("paso {}: {arg} no es un objeto", l.paso))
}

/// Una posición de los campos `pos.x`, `pos.y`, `pos.z` de un argumento, antes o después.
fn pos_de(l: &Llamada, arg: &str, desp: bool) -> Vec3Fx {
    let k = |e: &str| {
        let c = format!("{arg}.{e}");
        Fx(if desp { despues(l, &c) } else { antes(l, &c) } as i32)
    };
    Vec3Fx::new(k("pos.x"), k("pos.y"), k("pos.z"))
}

/// Los potenciadores del `PlayerCtl` del objeto `arg` de la llamada (`numPowerups`, `powerups[i].kind` y `time`),
/// antes o después.
fn potenciadores(l: &Llamada, arg: &str, desp: bool) -> Vec<Potenciador> {
    let c = if desp {
        l.campos_despues(arg)
    } else {
        l.campos_antes(arg)
    };
    let n = c.get("ctl.numPowerups").unwrap() as usize;
    (0..n)
        .map(|i| Potenciador {
            poder: Poder::de_clase(c.get(&format!("ctl.powerups[{i}].kind")).unwrap() as u16)
                .unwrap_or_else(|| panic!("paso {}: potenciador {i} sin clase", l.paso)),
            tiempo: c.get(&format!("ctl.powerups[{i}].time")).unwrap() as i16,
        })
        .collect()
}

/// Lo de la partida del port con los potenciadores de daño de `powerFlags` (bits `POWER_DAMAGE_UP` y
/// `POWER_DAMAGE_DOWN`) y sus `damageUpShift` y `damageDownShift`.
fn con_potenciadores_de_dano(bits: i64, arriba: i64, abajo: i64) -> DelJugador {
    let mut p = DelJugador::default();
    for (b, poder) in [(6, Poder::MasDano), (7, Poder::MenosDano)] {
        if bits & (1 << b) != 0 {
            p.potenciadores.push(Potenciador { poder, tiempo: 1 });
        }
    }
    p.mas_dano = arriba as u8;
    p.menos_dano = abajo as u8;
    p
}

// ---------------------------------------------------------------------------------------------------------
// La traza del nativo: lo que la llamada no trae.

/// Unos campos de los dos jugadores al final de cada paso, de la traza del nativo (`*.traza.txt` de la carpeta): la
/// posición, las bajas y los potenciadores de daño.
struct Traza {
    pasos: BTreeMap<u32, [HashMap<String, i64>; 2]>,
}

const CAMPOS_TRAZA: [&str; 20] = [
    "ctl.knockFrames",
    "ctl.yaw",
    "ctl.flags",
    "ctl.bodyAnim",
    "ctl.bodyAnimFlags",
    "pos.x",
    "pos.y",
    "pos.z",
    "ctl.kills",
    "ctl.powerFlags",
    "ctl.damageUpShift",
    "ctl.damageDownShift",
    "health",
    "ctl.weapon",
    "ctl.recoil",
    "ctl.recoilAdd",
    "ctl.throwCharge",
    "ctl.fireHeld",
    "ctl.fireWait",
    "ctl.throwTimer",
];

impl Traza {
    /// Lee la traza de una carpeta (una vez por carpeta). None si no hay.
    fn de(g: &str) -> Option<Arc<Traza>> {
        static HECHAS: OnceLock<Mutex<HashMap<String, Option<Arc<Traza>>>>> = OnceLock::new();
        let h = HECHAS.get_or_init(Default::default);
        if let Some(t) = h.lock().unwrap().get(g) {
            return t.clone();
        }
        let t = Self::leer(g).map(Arc::new);
        h.lock().unwrap().insert(g.to_string(), t.clone());
        t
    }

    fn leer(g: &str) -> Option<Traza> {
        use std::io::BufRead;
        let archivo = std::fs::read_dir(carpeta(g))
            .ok()?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .find(|p| p.to_string_lossy().ends_with(".traza.txt"))?;
        let f = std::io::BufReader::new(std::fs::File::open(archivo).ok()?);
        let mut pasos = BTreeMap::new();
        let mut ahora: [HashMap<String, i64>; 2] = Default::default();
        let mut paso = None;
        let mut otro: Option<String> = None;
        for l in f.lines() {
            let l = l.ok()?;
            if let Some(p) = l.strip_prefix("@ ") {
                if let Some(p) = paso {
                    pasos.insert(p, ahora.clone());
                }
                paso = p.trim().parse().ok();
                continue;
            }
            let Some((k, v)) = l.split_once('=') else {
                continue;
            };
            let (j, campo) = if let Some(c) = k.strip_prefix("jugador.obj.") {
                (0, c.to_string())
            } else if let Some(c) = k.strip_prefix("jugador.ctl.") {
                (0, format!("ctl.{c}"))
            } else if k.starts_with("obj[") {
                let Some((h, c)) = k.split_once("].") else {
                    continue;
                };
                // El otro jugador es el objeto que tiene `PlayerCtl` (sus bajas).
                if otro.is_none() && c == "ctl.kills" {
                    otro = Some(h.to_string());
                }
                if otro.as_deref() != Some(h) {
                    continue;
                }
                (1, c.to_string())
            } else {
                continue;
            };
            if CAMPOS_TRAZA.contains(&campo.as_str())
                && let Ok(v) = v.parse()
            {
                ahora[j].insert(campo, v);
            }
        }
        if let Some(p) = paso {
            pasos.insert(p, ahora);
        }
        Some(Traza { pasos })
    }

    /// Un campo del jugador `k` al final del paso `paso` (o del último anterior que haya).
    fn campo(&self, paso: u32, k: usize, campo: &str) -> Option<i64> {
        self.pasos
            .range(..=paso)
            .next_back()
            .and_then(|(_, j)| j[k].get(campo).copied())
    }

    /// Un contador del jugador `k` al final del paso `paso`: 0 hasta que la traza lo cambia por primera vez.
    fn cuenta(&self, paso: u32, k: usize, campo: &str) -> i64 {
        self.campo(paso, k, campo).unwrap_or(0)
    }

    /// El primer y el último paso de la traza.
    fn pasos(&self) -> Option<(u32, u32)> {
        Some((*self.pasos.keys().next()?, *self.pasos.keys().next_back()?))
    }

    /// La posición del jugador `k` al final del paso `paso`.
    fn pos(&self, paso: u32, k: usize) -> Option<Vec3Fx> {
        let c = |e: &str| self.campo(paso, k, e).map(|v| Fx(v as i32));
        Some(Vec3Fx::new(c("pos.x")?, c("pos.y")?, c("pos.z")?))
    }
}

// ---------------------------------------------------------------------------------------------------------
// Las voces que enciende el nativo (`g_Voices`, lo que escribe `Sound_Play`, sound.c:283-337).

/// Los campos de una voz que escribe la llamada (los que cambian: en los vectores solo sale lo que cambia).
struct Voz(Vec<(String, i64)>);

impl Voz {
    fn campo(&self, c: &str) -> Option<i64> {
        self.0.iter().find(|(k, _)| k == c).map(|&(_, v)| v)
    }
}

/// Las voces que enciende la llamada, en el orden en que suenan: las de los bits nuevos de `g_KeyOnMask` (los
/// enciende `Sound_StartVoice`) y las que tienen algún campo escrito, por su número (`Sound_FindFreeVoice` da la
/// primera libre, así que la segunda que suena en la llamada va detrás de la primera).
fn voces_escritas(l: &Llamada) -> Vec<Voz> {
    let mut is = std::collections::BTreeSet::new();
    if let Some(x) = mem(l, "g.g_KeyOnMask")
        && let (Some(a), Some(d)) = (x.antes.numero(), x.despues.numero())
    {
        let nuevos = d & !a;
        is.extend((0..32).filter(|b| nuevos & (1 << b) != 0));
    }
    for x in &l.mem {
        if let Some(i) = x
            .nombre
            .split(" (")
            .next()
            .and_then(|n| n.strip_prefix("g.g_Voices["))
            .and_then(|n| n.split_once(']'))
            .and_then(|(i, _)| i.parse::<i64>().ok())
        {
            is.insert(i);
        }
    }
    is.into_iter()
        .map(|i| {
            let prefijo = format!("g.g_Voices[{i}].");
            Voz(l
                .mem
                .iter()
                .filter_map(|x| {
                    let c = x.nombre.split(" (").next()?.strip_prefix(&prefijo)?;
                    Some((c.to_string(), x.despues.numero()?))
                })
                .collect())
        })
        .collect()
}

/// El handle (el número de `obj[H]`) del objeto de un argumento.
fn handle_de(l: &Llamada, arg: &str) -> i64 {
    match &l.arg(arg).unwrap().valor {
        Valor::Puntero(t) => i64::from_str_radix(&t[4..12], 16).unwrap(),
        v => panic!("paso {}: {arg} no es un objeto: {v:?}", l.paso),
    }
}

/// Las voces comparadas de una prueba: cuántas, cuántas veces cada campo y las diferencias.
#[derive(Default)]
struct Voces {
    n: usize,
    campos: BTreeMap<&'static str, usize>,
    distintas: Vec<String>,
}

impl Voces {
    /// Compara las voces que enciende la llamada `l` con los sonidos del port (en el orden en que suenan), campo a
    /// campo con los que trae la memoria: `snd` (muestra), `bank` (banco), `baseVolume` (volumen), `volRand`, `pitch`
    /// (tono), `pitchRand`, `loop` (bucle), `range` (alcance), `flags` (banderas) y `obj` (el handle del emisor; `obj`
    /// da el del nativo para cada emisor del port). No se comparan `volume` (sale de `baseVolume`), `age`, `fadeN`,
    /// `fadeOut`, `fadeI` (los de la voz libre) ni `x`/`y`/`z` (la posición del emisor, que `Sound_Update` vuelve a
    /// tomar en cada paso). `salta` dice qué campo de qué voz del nativo (en su orden) no se compara.
    fn comparar(
        &mut self,
        donde: &str,
        l: &Llamada,
        port: &[sim::sonido::Sonido],
        obj: impl Fn(Option<sim::entidad::Handle>) -> i64,
        salta: impl Fn(usize, &str) -> bool,
    ) {
        let nat = voces_escritas(l);
        if nat.len() != port.len() {
            // Sin saber qué voz del nativo es qué sonido del port, no se comparan sus campos.
            let port: Vec<String> = port
                .iter()
                .map(|s| {
                    format!(
                        "snd {} bank {} baseVolume {} pitch {} pitchRand {}",
                        s.muestra, s.banco, s.volumen, s.tono, s.tono_azar
                    )
                })
                .collect();
            let nat: Vec<_> = nat.iter().map(|v| &v.0).collect();
            self.distintas.push(format!(
                "{donde}: {} voces en el nativo {nat:?}, {} en el port {port:?}",
                nat.len(),
                port.len()
            ));
            return;
        }
        // Cada voz del nativo con el primer sonido del port aún sin pareja de su muestra y su banco (si la memoria los
        // trae; si no, el primero sin pareja): el port puede tocarlos en otro orden.
        let mut usados = vec![false; port.len()];
        for (k, v) in nat.iter().enumerate() {
            let libres = || (0..port.len()).filter(|&j| !usados[j]);
            let j = libres()
                .find(|&j| {
                    v.campo("snd")
                        .is_none_or(|n| n == i64::from(port[j].muestra))
                        && v.campo("bank")
                            .is_none_or(|b| b == i64::from(port[j].banco))
                })
                .or_else(|| libres().next())
                .unwrap();
            usados[j] = true;
            let s = &port[j];
            let campos = [
                ("snd", i64::from(s.muestra)),
                ("bank", i64::from(s.banco)),
                ("baseVolume", i64::from(s.volumen)),
                ("volRand", i64::from(s.volumen_azar)),
                ("pitch", i64::from(s.tono)),
                ("pitchRand", i64::from(s.tono_azar)),
                ("loop", i64::from(s.bucle)),
                ("range", i64::from(s.alcance)),
                ("flags", i64::from(s.banderas)),
                ("obj", obj(s.emisor)),
            ];
            for (c, p) in campos {
                let Some(n) = v.campo(c) else { continue };
                if salta(k, c) {
                    continue;
                }
                if p != n {
                    self.distintas
                        .push(format!("{donde}: voz {k}, {c}: nativo {n}, port {p}"));
                }
                *self.campos.entry(c).or_insert(0) += 1;
            }
            self.n += 1;
        }
    }

    /// Saca cuántas voces y campos se han comparado y las diferencias, y falla con la primera.
    fn acabar(&self, nombre: &str, minimo: usize) {
        eprintln!(
            "{nombre}: {} voces comparadas, por campo {:?}, {} diferencias",
            self.n,
            self.campos,
            self.distintas.len()
        );
        for d in &self.distintas {
            eprintln!("  {d}");
        }
        assert!(self.distintas.is_empty(), "{}", self.distintas[0]);
        if con_datos() {
            assert!(self.n >= minimo, "{nombre}: {} voces", self.n);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Constantes del decomp (`src/level/level.h`).

const OBJ_PLAYER: i64 = 0x1;
const OBJ_DEAD: i64 = 0x2000_0000;
const OBJ2_PLAYER1: i64 = 0x1000;
const OBJ2_PLAYER2: i64 = 0x2000;
const ST_DIED: i64 = 0x4000;
const PL_CROUCHED: i64 = 0x2;
const PL_SCOPE: i64 = 0x40;
const PL_HURT_HARD: i64 = 0x400;
const PL_FALL_SOUND: i64 = 0x4000_0000;
const ST_HIT_WALL: i64 = 0x8000;
const ST_SNAP_FLOOR: i64 = 0x1_0000;
const PL_SMOOTH_ZOOM: i64 = 0x20_0000;
const PL_CAN_TAUNT: i64 = 0x800_0000;
const LVL_RESPAWN_P1: i64 = 0x200;
const TYPE_PLAYER: i64 = 0x1;
const TYPE_EXPLOSION: i64 = 0x31;
const POWER_FIRE_RATE: i64 = 3;
const POWER_ACHILLES: i64 = 4;

/// `IS_PROJECTILE` (level.h:865): los tipos 0x13F0 a 0x13F9.
fn es_proyectil(tipo: i64) -> bool {
    (0x13F0..0x13FA).contains(&tipo)
}

// ---------------------------------------------------------------------------------------------------------
// Los golpes: `Player_OnDamage`, `Obj_Hurt`, `Player_AddKills`.

/// El empujón que el port da al jugador con la dirección `dir` (4.12) del golpe (`Player_OnDamage`,
/// `knock = ((a << 16) >> 11) * 3`: `dir · 96`, como `danar_jugador` de `sim::proyectil`).
fn empujon(dir: [i32; 3]) -> [i64; 3] {
    dir.map(|c| i64::from(c * 96))
}

/// `Player_OnDamage` (player.c:2029) con lo que no es una explosión (esas, en [`player_on_damage_explosion`]): sus
/// propios proyectiles no le hacen nada (vuelve 0); si no, vuelve 1 y, si la salud cambió (el daño lo pone `Obj_Hurt`,
/// en [`obj_hurt`]), la esfera de límites vuelve a 200 y el tipo del causante pasa a ser `lastHitBy`
/// ([`sim::jugador::Jugador::perdio_vida`] con la salud de antes y la de después), recibe el empujón de la dirección
/// del causante (`src->m` columna 2 · 96) durante [`sim::proyectil::PASOS_EMPUJE`] pasos, su cámara tiembla
/// ([`sim::proyectil::SACUDIDA`]) y, si lo causa el otro jugador, la pieza que le dio pasa a `PART_NORMAL`. La
/// dirección es la del port: con el otro jugador, la del eje de su vista (`rot_yxz` del cabeceo y la guiñada, como
/// `golpe_entre_jugadores`); con un proyectil, la de su velocidad (`unitario(unidades_vel(vel))`, como `golpe_en`).
/// `hurtAccum`, `PL_HURT_HARD` y `hitFrom`, en [`player_on_damage_herida`]; `PL_HURT` solo elige la animación del cuerpo
/// vivo (`PlayerBody_PickHurtAnim`), que el port no tiene.
#[test]
fn player_on_damage() {
    let (mut n, mut perdidas, mut propios) = (0, 0, 0);
    let mut empujes = 0;
    let mut aprox = Vec::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_OnDamage");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let m = &p.1;
        let p0 = primer_jugador(&g);
        for l in &ls {
            let tipo = antes(l, "src.type");
            if tipo == TYPE_EXPLOSION {
                continue;
            }
            let k = jugador_de(l, "self", &p0);
            let donde = format!("{g} llamada {} paso {} (tipo {tipo:#X})", l.n, l.paso);
            let hb = antes(l, "self.health") as i32;
            let ha = despues(l, "self.health") as i32;
            let yo = match &l.arg("self").unwrap().valor {
                Valor::Puntero(t) => i64::from_str_radix(&t[4..12], 16).unwrap(),
                _ => unreachable!(),
            };
            if es_proyectil(tipo) && antes_si(l, "src.ctl.hShooter") == Some(yo) {
                assert_eq!(vuelta(l), 0, "{donde}: su propio proyectil");
                assert_eq!(ha, hb, "{donde}: su propio proyectil");
                propios += 1;
                n += 1;
                continue;
            }
            assert_eq!(vuelta(l), 1, "{donde}");
            let mut j = m.jugadores[k].clone();
            j.armas.radio_limites = antes(l, "self.boundRadius") as i32;
            j.causa = antes(l, "self.ctl.lastHitBy") as i32;
            j.vida = ha;
            let perdio = j.perdio_vida(hb, tipo as i32);
            assert_eq!(perdio, ha != hb, "{donde}");
            assert_eq!(
                i64::from(j.armas.radio_limites),
                despues(l, "self.boundRadius"),
                "{donde}: boundRadius"
            );
            assert_eq!(
                i64::from(j.causa),
                despues(l, "self.ctl.lastHitBy"),
                "{donde}: lastHitBy"
            );
            if !perdio {
                n += 1;
                continue;
            }
            perdidas += 1;
            let dir = if tipo == TYPE_PLAYER {
                let r = sim::gte::rot_yxz([
                    (antes(l, "src.rot.x") >> 16) as i32,
                    (antes(l, "src.rot.y") >> 16) as i32,
                    0,
                ]);
                Some([r[0][2], r[1][2], r[2][2]])
            } else if es_proyectil(tipo) {
                // La velocidad del proyectil en el mundo: la del nativo va en sus ejes (`vel` y `speed` hacia
                // delante, que `Obj_Move` gira con `src->m`), la del port en el mundo.
                let mut v = ["x", "y", "z"].map(|e| antes(l, &format!("src.vel.{e}")));
                v[2] += antes(l, "src.speed");
                let fila = |i: usize| -> i64 {
                    (0..3)
                        .map(|c| antes(l, &format!("src.m.m[{i}][{c}]")) * v[c])
                        .sum::<i64>()
                        >> 12
                };
                let vel = Vec3Fx::new(Fx(fila(0) as i32), Fx(fila(1) as i32), Fx(fila(2) as i32));
                Some(sim::proyectil::unitario(sim::proyectil::unidades_vel(vel)).map(i32::from))
            } else {
                None
            };
            if let Some(d) = dir {
                let nativo = ["x", "y", "z"].map(|e| despues(l, &format!("self.ctl.knock.{e}")));
                let port = empujon(d);
                if es_proyectil(tipo) && port != nativo {
                    // La dirección del proyectil: el port la saca de su velocidad hecha unitaria y el nativo de
                    // la columna de su matriz, que no mide justo 4096 (hallazgo, aproximación del port).
                    let dif = (0..3)
                        .map(|c| (port[c] - nativo[c]).abs() / 96)
                        .max()
                        .unwrap();
                    assert!(dif <= 8, "{donde}: knock {port:?} {nativo:?}");
                    aprox.push((donde.clone(), port, nativo));
                } else {
                    assert_eq!(port, nativo, "{donde}: knock");
                }
                empujes += 1;
            }
            assert_eq!(
                despues(l, "self.ctl.knockFrames"),
                i64::from(sim::proyectil::PASOS_EMPUJE),
                "{donde}: knockFrames"
            );
            // La cámara del jugador (`Camera_Shake`): solo sale si cambió.
            for (c, v) in [
                ("shakeAmp", i64::from(sim::proyectil::SACUDIDA.0)),
                ("shakeFrames", i64::from(sim::proyectil::SACUDIDA.1)),
            ] {
                if let Some(x) = l
                    .mem
                    .iter()
                    .find(|x| x.nombre.ends_with(&format!(".ctl.{c}")))
                {
                    assert_eq!(x.despues.numero(), Some(v), "{donde}: {c}");
                }
            }
            if tipo == TYPE_PLAYER {
                let parte = num(l, "part");
                assert_eq!(
                    despues(l, &format!("src.parts[{parte}].kind")),
                    1,
                    "{donde}: la pieza del otro pasa a PART_NORMAL"
                );
            }
            n += 1;
        }
    }
    eprintln!(
        "player_on_damage: {perdidas} con daño, {propios} de su propio proyectil, {empujes} empujones ({} de un \
         proyectil con la dirección a unas unidades de 4096 de la del nativo)",
        aprox.len()
    );
    if let Some((d, p, n)) = aprox.first() {
        eprintln!("player_on_damage: p. ej. {d}: port {p:?}, nativo {n:?}");
    }
    minimo("player_on_damage", "Player_OnDamage", n);
}

/// El golpe de la llamada `l` (un `Player_OnDamage` que quita salud al jugador `k`) por el camino del juego del port:
/// en el mundo del arranque, el jugador `k` está donde está en el nativo, con la salud de antes, vivo, sin pasos de
/// invulnerabilidad ni potenciadores (para que pierda salud), y le da lo que le da en el nativo:
/// - un proyectil: [`sim::Mundo::proyectil_da_al_jugador`], con una bala que va del `prevPos` al `pos` del nativo y
///   hace el daño que el nativo le quita;
/// - una explosión: [`sim::Mundo::explosion_da_al_jugador`], en el `pos` del nativo con el daño de su pieza;
/// - el otro jugador: [`sim::Mundo::golpe_entre_jugadores`], con él en su `pos` del nativo, `prevPos` como dónde estaba
///   al empezar el paso y una pieza que golpea con el daño que el nativo quita.
///
/// Vuelve lo que el jugador del port guarda en `golpe_desde` (lo que `danar_jugador` pasa a `sumar_herida`) o None si
/// no pierde salud.
fn golpe_del_port(pa: &Partida, l: &Llamada, k: usize, p0: &str) -> Option<Golpe> {
    use sim::proyectil::{Clase, Explosion, Proyectil, Tirador, parte};
    let esc = &pa.0;
    let mut m = pa.1.clone();
    // Con la semilla de `rand` de antes de la llamada (la de los sonidos), y sin sonidos de antes.
    if let Some((s, _)) = semilla(l) {
        m.rand = sim::rand::Rand::new(s);
    }
    m.sonidos.clear();
    let (hb, ha) = (
        antes(l, "self.health") as i32,
        despues(l, "self.health") as i32,
    );
    let tipo = antes(l, "src.type");
    let otro = 1 - k;
    let nada = Vec3Fx::new(Fx(i32::MIN), Fx(i32::MIN), Fx(i32::MIN));
    let h = m.jugadores[k].entidad;
    m.entidades.get_mut(h)?.pos = pos_de(l, "self", false);
    for (i, j) in m.jugadores.iter_mut().enumerate() {
        j.partida.potenciadores.clear();
        j.truco_dano = false;
        if i == k {
            j.vida = hb;
            j.muerte = 0;
            j.armas.anim.invulnerable = 0;
            j.partida.golpe_desde = nada;
            for p in &mut j.armas.piezas {
                p.clase = parte::NORMAL;
            }
        }
    }
    // Con bajas de sobra, para que una menos se vea (con 0 se queda en 0: `sumar_bajas`).
    for j in &mut m.jugadores {
        j.partida.bajas = 10;
    }
    let bajas_antes = [0, 1].map(|i| m.jugadores.get(i).map_or(0, |j| j.partida.bajas));
    let pieza = 1.min(m.jugadores[k].armas.piezas.len().saturating_sub(1));
    // El dueño del proyectil o de la explosión (`OBJ2_PLAYER1`/`2`): puede ser el mismo jugador (su granada).
    let flags2 = antes_si(l, "src.flags2").unwrap_or(0);
    let dueno = if flags2 & OBJ2_PLAYER1 != 0 {
        Some(0u8)
    } else if flags2 & OBJ2_PLAYER2 != 0 {
        Some(1)
    } else {
        None
    };
    if tipo == TYPE_PLAYER {
        let a = jugador_de(l, "src", p0);
        assert_eq!(
            a, otro,
            "paso {}: el golpe de un jugador a sí mismo",
            l.paso
        );
        let ha_ = m.jugadores[a].entidad;
        let ea = m.entidades.get_mut(ha_)?;
        ea.pos = pos_de(l, "src", false);
        // Hacia dónde mira el que golpea: el empujón va por el eje de su cuerpo.
        let giro = ["src.rot.x", "src.rot.y"].map(|c| antes(l, c) as i32);
        m.jugadores[a].giro.poner(giro);
        // En el mundo del arranque el arma aún no tiene piezas: una que golpea.
        m.jugadores[a].armas.piezas = vec![sim::armas::PiezaArma {
            clase: parte::GOLPEA,
            radio: 0,
            dano: hb - ha,
            dano_base: hb - ha,
        }];
        let mut previos = vec![Vec3Fx::default(); m.jugadores.len()];
        previos[a] = Vec3Fx::new(
            Fx(antes(l, "src.prevPos.x") as i32),
            Fx(antes(l, "src.prevPos.y") as i32),
            Fx(antes(l, "src.prevPos.z") as i32),
        );
        m.golpe_entre_jugadores(esc, k, pieza, a, 0, &previos);
    } else if tipo == TYPE_EXPLOSION {
        let parte_ex = num(l, "part");
        let dano = if parte_ex >= 0 {
            antes(l, &format!("src.parts[{parte_ex}].damage")) as i32
        } else {
            hb - ha
        };
        let ex = Explosion {
            pos: pos_de(l, "src", false),
            radio: 0,
            dispersion: 0,
            radio_pieza: 0,
            a_jugadores: true,
            dano,
            fuego: 1,
            edad: 0,
            nacio: 0,
            arma: None,
            contado: false,
            autor: dueno,
        };
        m.explosion_da_al_jugador(esc, k, &ex, pieza);
    } else {
        assert!(
            es_proyectil(tipo),
            "paso {}: causante de tipo {tipo:#X}",
            l.paso
        );
        let p = Proyectil {
            clase: Clase::Bala,
            tirador: Tirador::Jugador(dueno.unwrap_or(otro as u8)),
            arma: sim::armas::tipo::PISTOLA,
            pos: pos_de(l, "src", false),
            previo: Vec3Fx::new(
                Fx(antes(l, "src.prevPos.x") as i32),
                Fx(antes(l, "src.prevPos.y") as i32),
                Fx(antes(l, "src.prevPos.z") as i32),
            ),
            vel: Vec3Fx::default(),
            vida: 0,
            dano: hb - ha,
            sin_choque: 0,
            espoleta: 0,
            gravedad: 0,
            rodando: false,
            choco: false,
            humo: None,
            salida: None,
            contado: false,
            rebota: false,
            granada: Default::default(),
            quieto: false,
        };
        m.proyectil_da_al_jugador(esc, k, &p, pieza);
    }
    let j = &m.jugadores[k];
    if j.vida == hb {
        return None;
    }
    assert_ne!(
        j.partida.golpe_desde, nada,
        "paso {}: pierde salud sin guardar de dónde",
        l.paso
    );
    let bajas = [0, 1].map(|i| m.jugadores.get(i).map_or(0, |j| j.partida.bajas) - bajas_antes[i]);
    Some(Golpe {
        sonidos: m.sonidos.clone(),
        desde: j.partida.golpe_desde,
        bajas,
        murio: j.muerte > 0,
        empuje: [j.empuje.x.0, j.empuje.y.0, j.empuje.z.0].map(i64::from),
        empuje_pasos: i64::from(j.empuje_pasos),
        pieza_otro: (tipo == TYPE_PLAYER)
            .then(|| {
                m.jugadores[otro]
                    .armas
                    .piezas
                    .first()
                    .map(|p| i64::from(p.clase))
            })
            .flatten(),
    })
}

/// Lo que deja en el port un golpe de [`golpe_del_port`].
struct Golpe {
    /// Lo que suena (`Mundo::sonidos`), con la semilla de `rand` de antes de la llamada.
    sonidos: Vec<sim::sonido::Sonido>,
    /// De dónde venía (`golpe_desde`, el `hitFrom`).
    desde: Vec3Fx,
    /// Cuánto cambian las bajas de cada jugador.
    bajas: [i16; 2],
    murio: bool,
    /// El empujón (`knock`) y sus pasos (`knockFrames`).
    empuje: [i64; 3],
    empuje_pasos: i64,
    /// Con el otro jugador, la clase en que queda la pieza que le dio.
    pieza_otro: Option<i64>,
}

/// Las voces de `Player_OnDamage` (player.c:2101-2114) cuando el golpe quita salud: un quejido el 30 % de las veces
/// (`Sound_Play(ctl->pad + 4, (rand() * 3) >> 15, self, 0x10000, 0, 0x8000, 0x1999, …)`, la voz del personaje) y el
/// golpe: el de cuerpo a cuerpo si lo da el otro jugador (`SND0_MELEE`, 0x20000, 0x10000, 0x3333) o, si no, uno de los
/// dos de la carne al azar (`SND0_HIT_A`/`B`, 0x20000, 0x10000, 0x7FFF); sin perder salud (y con su propio proyectil),
/// ninguna. El port: lo que suena por el camino del juego ([`golpe_del_port`], `danar_jugador`, con la semilla de
/// `rand` de antes de la llamada) frente a las voces que enciende el nativo, campo a campo ([`Voces::comparar`]). Con
/// las dos voces, la muestra de la segunda no se compara: el nativo gasta un `rand()` más en el tono al azar de la
/// primera (`Sound_StartVoice`, sound.c:268), que el port pone en la aplicación (divergencia declarada «Dos
/// generadores aleatorios»), así que la elige con otro.
#[test]
fn player_on_damage_voces() {
    let (mut n, mut golpes, mut sin_camino, mut segunda) = (0, 0, 0, 0);
    let mut voces = Voces::default();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_OnDamage");
        if ls.is_empty() {
            continue;
        }
        let Some(pa) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "self", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let h = pa.1.jugadores[k].entidad;
            let obj = handle_de(l, "self");
            let pierde = vuelta(l) != 0 && despues(l, "self.health") != antes(l, "self.health");
            let sonidos = if pierde {
                let Some(gp) = golpe_del_port(&pa, l, k, &p0) else {
                    // Lo que el camino del juego no reproduce lo cuenta `player_on_damage_herida`.
                    sin_camino += 1;
                    continue;
                };
                golpes += 1;
                gp.sonidos
            } else {
                Vec::new()
            };
            let dos = voces_escritas(l).len() == 2;
            segunda += usize::from(dos);
            voces.comparar(
                &donde,
                l,
                &sonidos,
                |e| if e == Some(h) { obj } else { 0 },
                |k, c| dos && k == 1 && c == "snd",
            );
            n += 1;
        }
    }
    eprintln!(
        "player_on_damage_voces: {n} llamadas, {golpes} golpes con daño por el camino del juego ({sin_camino} sin \
         él), {segunda} con dos voces"
    );
    // 172 llamadas encienden voz, algunas dos.
    voces.acabar("player_on_damage_voces", 220);
}

/// La salud perdida que se acumula (`hurtAccum`) y el golpe fuerte (`PL_HURT_HARD`), que deciden cómo cae el cuerpo al
/// morir. En cada `Player_OnDamage` (player.c:2029) que le quita salud, explosiones incluidas: se suma lo que pierde
/// y, por encima de 0x5FFFF, el golpe es fuerte ([`sim::partida::DelJugador::sumar_herida`]); `hitFrom` pasa a ser
/// `src->prevPos` (player.c:2088-2095 y 2115-2120). El `hitFrom` sale del camino del juego ([`golpe_del_port`]): el
/// proyectil, la explosión o el otro jugador de la llamada le dan al jugador del port, que guarda en `golpe_desde` lo
/// que `danar_jugador` le pasa a `sumar_herida`, y eso se compara con el `hitFrom` del nativo. Y al acabar cada
/// `Player_Update` vivo, el golpe fuerte se olvida y lo acumulado se queda en la mitad (player.c:1342-1345,
/// [`sim::partida::DelJugador::acabar_paso_vivo`]): entre dos llamadas al mismo jugador sin que muera entre medias,
/// lo de antes de la segunda es lo de después de la primera pasado por un final de paso por cada paso entre ellas
/// (los golpes llegan tras el `Player_Update` del paso: los proyectiles y el otro jugador van detrás en la lista).
/// En los golpes que matan, la baja que suma el port por ese camino (con el dueño de verdad del proyectil o de la
/// explosión, `OBJ2_PLAYER1`/`2`: al otro, una más; a sí mismo, una menos) frente a la llamada a `Player_AddKills`
/// que hace `Obj_Hurt` en ese paso. Y por ese mismo camino, los pasos del empujón (`knockFrames`) de todos y, con el
/// otro jugador (mirando hacia donde miraba), el empujón (`knock`) y la clase en que queda la pieza que le dio.
#[test]
fn player_on_damage_herida() {
    let (mut n, mut golpes, mut fuertes, mut mitades, mut sin_perder) = (0, 0, 0, 0, 0);
    let (mut bajas_comparadas, mut propias, mut bajas_sin_morir) = (0, 0, 0);
    let mut empujes_otro = 0;
    let mut por_tipo = std::collections::BTreeMap::new();
    let mut por_camino = std::collections::BTreeMap::new();
    let mut movidos = std::collections::BTreeMap::new();
    let mut distintas = Vec::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_OnDamage");
        if ls.is_empty() {
            continue;
        }
        let p0 = primer_jugador(&g);
        let muertes = llamadas(&g, "Player_StartDeath");
        let llamadas_bajas = llamadas(&g, "Player_AddKills");
        let mut ultima: [Option<&Llamada>; 2] = [None; 2];
        for l in &ls {
            let k = jugador_de(l, "self", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            // Lo que quedó de la anterior, pasos después.
            if let Some(a) = ultima[k]
                && !muertes
                    .iter()
                    .any(|d| jugador_de(d, "obj", &p0) == k && d.paso >= a.paso && d.paso <= l.paso)
            {
                let mut p = DelJugador {
                    herida: despues(a, "self.ctl.hurtAccum") as i32,
                    herida_fuerte: despues(a, "self.ctl.flags") & PL_HURT_HARD != 0,
                    ..Default::default()
                };
                for _ in a.paso..l.paso {
                    p.acabar_paso_vivo();
                }
                let nativo = (
                    antes(l, "self.ctl.hurtAccum"),
                    antes(l, "self.ctl.flags") & PL_HURT_HARD != 0,
                );
                if (i64::from(p.herida), p.herida_fuerte) != nativo {
                    distintas.push(format!(
                        "{donde}: tras la llamada del paso {}, hurtAccum y PL_HURT_HARD {nativo:?} en el nativo, \
                         {:?} en el port",
                        a.paso,
                        (p.herida, p.herida_fuerte)
                    ));
                }
                if p.herida != despues(a, "self.ctl.hurtAccum") as i32 && p.herida != 0 {
                    mitades += 1;
                }
            }
            ultima[k] = Some(l);
            let (hb, ha) = (antes(l, "self.health"), despues(l, "self.health"));
            n += 1;
            if ha == hb {
                // Sin daño no cambia nada.
                assert_eq!(
                    despues(l, "self.ctl.hurtAccum"),
                    antes(l, "self.ctl.hurtAccum"),
                    "{donde}: hurtAccum sin daño"
                );
                continue;
            }
            let mut p = DelJugador {
                herida: antes(l, "self.ctl.hurtAccum") as i32,
                herida_fuerte: antes(l, "self.ctl.flags") & PL_HURT_HARD != 0,
                ..Default::default()
            };
            let tipo = antes(l, "src.type");
            p.sumar_herida((hb - ha) as i32, Vec3Fx::default());
            assert_eq!(
                i64::from(p.herida),
                despues(l, "self.ctl.hurtAccum"),
                "{donde}: hurtAccum"
            );
            assert_eq!(
                p.herida_fuerte,
                despues(l, "self.ctl.flags") & PL_HURT_HARD != 0,
                "{donde}: PL_HURT_HARD"
            );
            // El `hitFrom` por el camino del juego: lo que guarda el jugador del port tras el golpe.
            let Some(pa) = partida(&g) else { sin_disco!() };
            let nativo = ["x", "y", "z"].map(|c| despues(l, &format!("self.ctl.hitFrom.{c}")));
            let v = |c: &str| ["x", "y", "z"].map(|e| antes(l, &format!("src.{c}.{e}")));
            match golpe_del_port(&pa, l, k, &p0) {
                Some(Golpe {
                    desde: d,
                    bajas,
                    murio,
                    empuje,
                    empuje_pasos,
                    pieza_otro,
                    ..
                }) => {
                    // El empujón y sus pasos, y la pieza del otro jugador, por el camino del juego. El empujón
                    // solo con el otro jugador: el de un proyectil sale de su velocidad, que aquí no lleva (la
                    // compara `player_on_damage`), y el de una explosión, en `player_on_damage_explosion`.
                    assert_eq!(
                        empuje_pasos,
                        despues(l, "self.ctl.knockFrames"),
                        "{donde}: knockFrames"
                    );
                    if tipo == TYPE_PLAYER {
                        let nativo =
                            ["x", "y", "z"].map(|e| despues(l, &format!("self.ctl.knock.{e}")));
                        assert_eq!(empuje, nativo, "{donde}: knock");
                        let parte = num(l, "part");
                        assert_eq!(
                            pieza_otro,
                            Some(despues(l, &format!("src.parts[{parte}].kind"))),
                            "{donde}: la pieza del otro"
                        );
                        empujes_otro += usize::from(empuje != [0; 3]);
                    }
                    // La baja que suma el port (`danar_jugador`: al causante, o una menos si se mata él mismo) frente
                    // a la llamada a `Player_AddKills` que hace `Obj_Hurt` en ese paso.
                    if ha <= 0 && hb > 0 && !murio {
                        // El golpe del port no mata (la explosión con el daño de su pieza): sin baja que comparar.
                        bajas_sin_morir += 1;
                    }
                    if ha <= 0 && hb > 0 && murio {
                        let nativo = llamadas_bajas
                            .iter()
                            .filter(|b| b.paso == l.paso && b.desde.as_deref() == Some("Obj_Hurt"))
                            .map(|b| (jugador_de(b, "obj", &p0), num(b, "kills") as i16))
                            .collect::<Vec<_>>();
                        let port: Vec<_> = (0..2)
                            .filter(|&i| bajas[i] != 0)
                            .map(|i| (i, bajas[i]))
                            .collect();
                        if nativo.len() <= 1 {
                            assert_eq!(port, nativo, "{donde}: Player_AddKills");
                            if port.iter().any(|&(i, b)| i == k && b < 0) {
                                propias += 1;
                            }
                            bajas_comparadas += 1;
                        }
                    }
                    assert_eq!(
                        [d.x.0, d.y.0, d.z.0].map(i64::from),
                        nativo,
                        "{donde}: hitFrom (tipo {tipo:#X})"
                    );
                    *por_camino.entry(tipo).or_insert(0usize) += 1;
                    // Los golpes en que el `prevPos` del causante no es su `pos`: los que distinguen de dónde
                    // venía de dónde da.
                    if v("prevPos") != v("pos") {
                        *movidos.entry(tipo).or_insert(0usize) += 1;
                    }
                }
                None => sin_perder += 1,
            }
            *por_tipo.entry(tipo).or_insert(0usize) += 1;
            fuertes += usize::from(p.herida_fuerte);
            golpes += 1;
        }
    }
    eprintln!(
        "player_on_damage_herida: {golpes} golpes con daño ({fuertes} fuertes), {mitades} veces lo acumulado a medias \
         entre dos golpes, {} distintas",
        distintas.len()
    );
    for x in &distintas {
        eprintln!("  {x}");
    }
    assert!(distintas.is_empty(), "{}", distintas[0]);
    eprintln!(
        "player_on_damage_herida: golpes por tipo del causante {por_tipo:?}; hitFrom por el camino del juego \
         {por_camino:?} ({sin_perder} en que el jugador del port no pierde salud), con prevPos distinto de pos \
         {movidos:?}"
    );
    assert!(
        !con_datos() || (fuertes > 0 && mitades > 0),
        "sin golpes fuertes o sin restos a medias"
    );
    // El hitFrom de un proyectil y el del otro jugador, con su `prevPos` distinto de su `pos`, y el de una
    // explosión; todos los golpes pasan por el port.
    let es = |m: &std::collections::BTreeMap<i64, usize>, t: i64| m.get(&t).copied().unwrap_or(0);
    assert!(
        !con_datos()
            || (movidos.keys().any(|&t| es_proyectil(t))
                && es(&movidos, TYPE_PLAYER) > 0
                && es(&por_camino, TYPE_EXPLOSION) > 0
                && sin_perder == 0),
        "{por_camino:?} {movidos:?} {sin_perder} de {golpes}"
    );
    // Las bajas de los golpes que matan, por el camino del juego, con alguna en que el jugador se mata él mismo.
    eprintln!(
        "player_on_damage_herida: {empujes_otro} empujones del otro jugador por el camino del juego"
    );
    assert!(!con_datos() || empujes_otro > 0, "{empujes_otro}");
    eprintln!(
        "player_on_damage_herida: {bajas_comparadas} bajas comparadas, {propias} propias ({bajas_sin_morir} en que el \
         golpe del port no mata)"
    );
    assert!(
        !con_datos() || (bajas_comparadas > 0 && propias > 0),
        "{bajas_comparadas} {propias}"
    );
    minimo("player_on_damage_herida", "Player_OnDamage", n);
}

/// `Player_OnDamage` (player.c:2029) con una explosión (`TYPE_EXPLOSION`, player.c:2073-2083): en LEVEL2P el daño de la
/// pieza de la explosión se divide por 2 cada 128 de distancia en planta (`src->parts[part].damage >> (Obj_DistXZ >>
/// 7)`) y luego va por `Obj_DefaultOnDamage` (la escala de la pieza golpeada, `inl_ScaleDamage`; con Aquiles, 1). El
/// port: [`sim::proyectil::dano_a_jugador`] (lo que hace `danar_jugador` con el golpe de la explosión, antes de los
/// potenciadores del causante) con el daño de la pieza, la clase de la pieza golpeada (`self.parts[hit].kind`), el
/// centro de la explosión y si tiene fuego (`ExplosionCtl.fire.live`), en la partida, y luego los potenciadores de
/// daño del que la causó (`Obj_Hurt`: [`sim::proyectil::dano_con_potenciadores`], con los de la traza al final del
/// paso anterior), frente a la salud que pierde en el nativo.
#[test]
fn player_on_damage_explosion() {
    let (mut n, mut iguales) = (0, 0);
    let mut distintas = Vec::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_OnDamage");
        for l in &ls {
            if antes(l, "src.type") != TYPE_EXPLOSION {
                continue;
            }
            let hb = antes(l, "self.health") as i32;
            let ha = despues(l, "self.health") as i32;
            let parte = num(l, "part");
            let golpe = num(l, "hit").max(1);
            if parte < 0 || antes(l, "self.invulnFrames") > 0 {
                continue;
            }
            let dano = antes(l, &format!("src.parts[{parte}].damage")) as i32;
            let clase = antes(l, &format!("self.parts[{golpe}].kind")) as i32;
            let fuego = antes_si(l, "src.ctl.fire.live").is_none_or(|v| v > 0);
            let aquiles =
                (antes(l, "self.ctl.powerFlags") & (1 << POWER_ACHILLES) != 0).then_some(0);
            let port = sim::proyectil::dano_a_jugador(
                dano,
                clase,
                TYPE_EXPLOSION as i32,
                Some((pos_de(l, "src", false), fuego)),
                pos_de(l, "self", false),
                aquiles,
                true,
            );
            // El que la causó (`OBJ2_PLAYER1`/`2`, que hereda del proyectil) y sus potenciadores de daño.
            let flags2 = antes(l, "src.flags2");
            let autor = if flags2 & OBJ2_PLAYER1 != 0 {
                Some(0)
            } else if flags2 & OBJ2_PLAYER2 != 0 {
                Some(1)
            } else {
                None
            };
            let port = match (autor, Traza::de(&g)) {
                (Some(a), Some(t)) => {
                    let c = |e: &str| t.campo(l.paso - 1, a, e).unwrap_or(0);
                    let p = con_potenciadores_de_dano(
                        c("ctl.powerFlags"),
                        c("ctl.damageUpShift"),
                        c("ctl.damageDownShift"),
                    );
                    sim::proyectil::dano_con_potenciadores(&p, port)
                }
                _ => port,
            };
            // La salud que pierde (a 0, todo lo que tenía o más).
            let nativo = hb - ha;
            let igual = if ha == 0 { port >= hb } else { port == nativo };
            if igual {
                iguales += 1;
            } else {
                distintas.push(format!(
                    "{g} llamada {} paso {}: daño de la pieza {dano:#X}, salud {hb:#X} -> {ha:#X} (pierde {nativo:#X}), \
                     el port quita {port:#X}",
                    l.n, l.paso
                ));
            }
            n += 1;
        }
    }
    eprintln!(
        "player_on_damage_explosion: {n} llamadas, {iguales} iguales, {} distintas",
        distintas.len()
    );
    assert!(distintas.is_empty(), "{}", distintas[0]);
}

/// El jugador que causa un golpe en `Obj_Hurt` (obj_collide.c:166-172): el propio causante si es un jugador
/// (`OBJ_PLAYER`) o el dueño de lo que lleva `OBJ2_PLAYER1`/`OBJ2_PLAYER2`.
fn causante(l: &Llamada, p0: &str) -> Option<usize> {
    let flags = antes_si(l, "other.flags")?;
    let flags2 = antes(l, "other.flags2");
    if flags & OBJ_PLAYER != 0 {
        Some(jugador_de(l, "other", p0))
    } else if flags2 & OBJ2_PLAYER1 != 0 {
        Some(0)
    } else if flags2 & OBJ2_PLAYER2 != 0 {
        Some(1)
    } else {
        None
    }
}

/// `Obj_Hurt` de LEVEL2P (obj_collide.c:159): con pasos de invulnerabilidad, nada; si no, el daño sube o baja con los
/// potenciadores de daño del causante, se resta de la salud y, a 0 o menos, muere (`ST_DIED`, `OBJ_DEAD`, la salud a
/// 0) y, si no lo estaba, el causante suma una baja o, si es él mismo, la pierde (`Player_AddKills`). El port: la
/// salud con [`sim::jugador::Jugador::herir`] (`sim::objetos::herir`) y el daño con
/// [`sim::proyectil::dano_con_potenciadores`] de los potenciadores del causante (los de su `ctl` si es el `other` de
/// la llamada; si no, los de la traza al final del paso anterior); la baja, a quien la suma `danar_jugador` (el autor
/// del golpe, ±1), frente a la llamada a `Player_AddKills` del nativo desde `Obj_Hurt` en ese paso.
/// `Player_CountHit` (el acierto del causante con `OBJ_HIT_COUNTED`) no tiene equivalente (`SIN_PRUEBA`).
#[test]
fn obj_hurt() {
    let (mut n, mut muertes, mut invulnerables, mut cambiado) = (0, 0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Obj_Hurt");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let m = &p.1;
        let p0 = primer_jugador(&g);
        let bajas = llamadas(&g, "Player_AddKills");
        for l in &ls {
            let Some(k) = jugador_ptr(&l.arg("obj").unwrap().valor, &p0) else {
                continue;
            };
            if antes(l, "obj.flags") & OBJ_PLAYER == 0 {
                continue;
            }
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let autor = causante(l, &p0);
            let dmg = num(l, "dmg") as i32;
            // Los potenciadores del causante: los del `ctl` del `other` solo si es el jugador (un proyectil no lleva
            // `PlayerCtl`); si no, los de la traza.
            let pot = match autor {
                Some(_)
                    if antes(l, "other.flags") & OBJ_PLAYER != 0
                        && antes_si(l, "other.ctl.powerFlags").is_some() =>
                {
                    con_potenciadores_de_dano(
                        antes(l, "other.ctl.powerFlags"),
                        antes(l, "other.ctl.damageUpShift"),
                        antes(l, "other.ctl.damageDownShift"),
                    )
                }
                Some(a) => {
                    let t = Traza::de(&g).expect("sin traza");
                    let c = |e: &str| t.campo(l.paso - 1, a, e).unwrap_or(0);
                    con_potenciadores_de_dano(
                        c("ctl.powerFlags"),
                        c("ctl.damageUpShift"),
                        c("ctl.damageDownShift"),
                    )
                }
                None => DelJugador::default(),
            };
            let dano = if autor.is_some() {
                sim::proyectil::dano_con_potenciadores(&pot, dmg)
            } else {
                dmg
            };
            if dano != dmg {
                cambiado += 1;
            }
            let mut j = m.jugadores[k].clone();
            j.vida = antes(l, "obj.health") as i32;
            j.armas.anim.invulnerable = antes(l, "obj.invulnFrames") as i32;
            let muerto = antes(l, "obj.flags") & OBJ_DEAD != 0;
            j.muerte = if muerto { 2 } else { 0 };
            let herido = j.herir(dano);
            assert_eq!(
                herido,
                antes(l, "obj.invulnFrames") <= 0,
                "{donde}: invulnerable"
            );
            if !herido {
                invulnerables += 1;
            }
            assert_eq!(
                i64::from(j.vida),
                despues(l, "obj.health"),
                "{donde}: salud"
            );
            let murio = !muerto && j.muerte > 0;
            assert_eq!(
                murio,
                despues(l, "obj.flags") & OBJ_DEAD != 0 && !muerto,
                "{donde}: OBJ_DEAD"
            );
            if murio {
                assert_ne!(despues(l, "obj.state") & ST_DIED, 0, "{donde}: ST_DIED");
                muertes += 1;
            }
            // La baja: a quien la suma el port (`danar_jugador`: el autor, +1, o él mismo, −1).
            let port = match autor {
                Some(a) if murio => Some(if a == k { (k, -1) } else { (a, 1) }),
                _ => None,
            };
            let nativo = bajas
                .iter()
                .find(|b| b.paso == l.paso && b.desde.as_deref() == Some("Obj_Hurt"))
                .map(|b| (jugador_de(b, "obj", &p0), num(b, "kills")));
            assert_eq!(port, nativo, "{donde}: Player_AddKills");
            n += 1;
        }
    }
    eprintln!(
        "obj_hurt: {muertes} muertes, {invulnerables} invulnerables, {cambiado} con el daño cambiado por un potenciador"
    );
    minimo("obj_hurt", "Obj_Hurt", n);
}

/// Si la partida ya ha acabado (`g_MatchOver`) cuando se llama a `l` en la grabación `g`: hay un `Match_ShowResults`
/// de un paso anterior.
fn acabada_antes(g: &str, l: &Llamada) -> bool {
    llamadas(g, "Match_ShowResults")
        .iter()
        .any(|r| r.paso < l.paso)
}

/// `Player_AddKills` (player.c:3414): nada con la partida acabada; tras quedar por debajo de 0, durante 150 pasos la
/// primera baja no cuenta (solo acaba la espera); si no, suma las bajas y una positiva le deja burlarse
/// (`PL_CAN_TAUNT`); por debajo de 0 se queda en 0 con la espera; al llegar al límite de bajas, los resultados
/// (`Match_ShowResults`). El port: [`sim::Mundo::sumar_bajas`] en el mundo del arranque (con sus límites) en el paso
/// de la llamada, con las bajas, la espera y la burla del `ctl` y la partida acabada si ya salieron los resultados.
#[test]
fn player_add_kills() {
    let (mut n, mut limites) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_AddKills");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        let resultados = llamadas(&g, "Match_ShowResults");
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let mut m = p.1.clone();
            m.paso = l.paso;
            m.partida.acabada = acabada_antes(&g, l);
            let d = &mut m.jugadores[k].partida;
            d.bajas = antes(l, "obj.ctl.kills") as i16;
            d.bloqueo = antes(l, "obj.ctl.killsBlockUntil") as u32;
            d.burla = antes(l, "obj.ctl.flags") & PL_CAN_TAUNT != 0;
            let acabada = m.partida.acabada;
            m.sumar_bajas(k, num(l, "kills") as i16);
            let d = &m.jugadores[k].partida;
            assert_eq!(
                i64::from(d.bajas),
                despues(l, "obj.ctl.kills"),
                "{donde}: kills"
            );
            assert_eq!(
                i64::from(d.bloqueo),
                despues(l, "obj.ctl.killsBlockUntil"),
                "{donde}: killsBlockUntil"
            );
            assert_eq!(
                d.burla,
                despues(l, "obj.ctl.flags") & PL_CAN_TAUNT != 0,
                "{donde}: PL_CAN_TAUNT"
            );
            let nativo = resultados
                .iter()
                .any(|r| r.paso == l.paso && r.desde.as_deref() == Some("Player_AddKills"));
            assert_eq!(m.partida.acabada && !acabada, nativo, "{donde}: resultados");
            if nativo {
                limites += 1;
            }
            n += 1;
        }
    }
    eprintln!("player_add_kills: {limites} llegan al límite");
    minimo("player_add_kills", "Player_AddKills", n);
}

/// Las bajas que escribe `Match_ShowResults` en el texto de resultados `g_ResultText1` o `g_ResultText2` (`"%s %d"`):
/// el número del final de las palabras que deja la llamada.
fn bajas_del_texto(l: &Llamada, texto: &str) -> Option<i64> {
    let mut b = Vec::new();
    for o in (0..0x20).step_by(4) {
        let n = if o == 0 {
            texto.to_string()
        } else {
            format!("{texto}+{o:#X}")
        };
        let Some(v) = mem(l, &n).and_then(|x| x.despues.numero()) else {
            break;
        };
        b.extend_from_slice(&(v as u32).to_le_bytes());
    }
    let fin = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..fin])
        .split_whitespace()
        .last()?
        .parse()
        .ok()
}

/// `Match_ShowResults` (main_loop.c:1067): una sola vez, quita el marcador de los dos, pone los resultados con las
/// bajas de cada uno y el locutor dice quién va por delante (`AnnounceLeader`, player.c:3493: tres voces por la cola si
/// no empatan) y la partida acaba (`g_MatchOver`). El port: [`sim::Mundo::resultados`] con las bajas de los dos que
/// escribe el nativo en sus textos (`g_ResultText1`, `g_ResultText2`), frente a las voces que mete en la cola (lo que
/// avanza `g_SoundQueueTail`) y a la partida acabada.
#[test]
fn match_show_results() {
    let (mut n, mut voces, mut cuales) = (0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Match_ShowResults");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let mut m = p.1.clone();
            m.paso = l.paso;
            for (k, t) in ["g_ResultText1", "g_ResultText2"].iter().enumerate() {
                m.jugadores[k].partida.bajas =
                    bajas_del_texto(l, t).unwrap_or_else(|| panic!("{donde}: {t}")) as i16;
                m.jugadores[k].partida.marcador = true;
            }
            let cola = m.partida.locutor.cola;
            m.resultados();
            assert!(m.partida.acabada, "{donde}");
            assert_eq!(
                mem(l, "g.g_MatchOver").and_then(|x| x.despues.numero()),
                Some(1),
                "{donde}"
            );
            assert!(
                m.jugadores.iter().all(|j| !j.partida.marcador),
                "{donde}: el marcador"
            );
            let nativo = mem(l, "g_SoundQueueTail").map_or(0, |x| {
                (x.despues.numero().unwrap() - x.antes.numero().unwrap()).rem_euclid(8)
            });
            let port = i64::from(m.partida.locutor.cola.wrapping_sub(cola) & 7);
            assert_eq!(port, nativo, "{donde}: voces del locutor");
            voces += port;
            // Cuáles: el banco y la muestra de cada entrada nueva de `g_SoundQueue` (0x24 bytes cada una; el banco en
            // el byte 0 y la muestra en el 1), frente a las del port (las del que gana, `GANA` y las del que pierde).
            // La cola del nativo empieza donde la dejó el anuncio del comienzo; la del port, recién creada, en 0.
            let base = mem(l, "g_SoundQueueTail").map_or(0, |x| x.antes.numero().unwrap() as u8);
            for i in 0..port as u8 {
                let k = (base + i) & 7;
                let nombre = format!("g_SoundQueue+0x{:X}", usize::from(k) * 0x24);
                let Some(x) = mem(l, &nombre).and_then(|x| x.despues.numero()) else {
                    continue;
                };
                let v =
                    m.partida.locutor.voces[usize::from((cola + i) & 7)].expect("la voz del port");
                assert_eq!(
                    (i64::from(v.banco), i64::from(v.muestra)),
                    (x & 0xFF, (x >> 8) & 0xFF),
                    "{donde}: voz {i} del locutor"
                );
                cuales += 1;
            }
            n += 1;
        }
    }
    eprintln!("match_show_results: {voces} voces, {cuales} con banco y muestra comparados");
    minimo("match_show_results", "Match_ShowResults", n);
    if con_datos() {
        assert!(cuales > 0, "{voces} {cuales}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// La muerte: `Player_StartDeath`, `Player_DropPowerup`, `Powerups_Pause`, `Player_UpdateDead`.

/// El mundo del arranque de una grabación preparado para la muerte del jugador `k` de la llamada `l` (su objeto en
/// `arg`): en el paso de la llamada, con la semilla de `rand` de antes (o una cualquiera si la llamada no la gasta), el
/// dueño de lo último que se soltó (`g_pDropOwner` de antes) y la munición que lleva (`ctl.ammo`, `ctl.clip`).
fn mundo_para_morir(p: &Partida, l: &Llamada, arg: &str, k: usize, p0: &str) -> sim::Mundo {
    let mut m = p.1.clone();
    m.paso = l.paso;
    m.rand = sim::rand::Rand::new(semilla(l).map_or(0x1234_5678, |s| s.0));
    if let Some(x) = mem(l, "g.g_pDropOwner") {
        m.partida.dueno_suelta = jugador_ptr(&x.antes, p0).map(|d| d as u8);
    }
    let esc = &p.0;
    let a = &mut m.jugadores[k].armas;
    a.municion = (0..esc.armas.len())
        .map(|i| antes_si(l, &format!("{arg}.ctl.ammo[{i}]")).unwrap_or(-1) as i16)
        .collect();
    a.cargador = (0..esc.armas.len())
        .map(|i| antes_si(l, &format!("{arg}.ctl.clip[{i}]")).unwrap_or(0) as i16)
        .collect();
    m
}

/// Pone en el mundo `m` lo que decide cómo cae el cuerpo del jugador `k` de la llamada `l` (su objeto en `obj`): dónde
/// está y hacia dónde mira, su altura, si el último golpe fue fuerte (`PL_HURT_HARD`), de dónde venía (`hitFrom`) y sus
/// potenciadores (el del aire).
fn preparar_cuerpo(m: &mut sim::Mundo, l: &Llamada, k: usize) {
    let h = m.jugadores[k].entidad;
    let e = m.entidades.get_mut(h).unwrap();
    e.pos = pos_de(l, "obj", false);
    e.rot[1] = Angulo(antes(l, "obj.rot.y") as i32);
    let j = &mut m.jugadores[k];
    j.giro.poner([j.giro.rot[0], antes(l, "obj.rot.y") as i32]);
    j.altura = (antes(l, "obj.height") >> 16) as i32;
    j.partida.herida_fuerte = antes(l, "obj.ctl.flags") & PL_HURT_HARD != 0;
    j.partida.golpe_desde = Vec3Fx::new(
        Fx(antes(l, "obj.ctl.hitFrom.x") as i32),
        Fx(antes(l, "obj.ctl.hitFrom.y") as i32),
        Fx(antes(l, "obj.ctl.hitFrom.z") as i32),
    );
    j.partida.potenciadores = potenciadores(l, "obj", false);
}

/// La semilla del port tras la llamada frente a la del nativo: la de después si la llamada la cambió y, si no, la que
/// se puso al empezar ([`mundo_para_morir`]).
fn comparar_semilla(l: &Llamada, m: &sim::Mundo, donde: &str) {
    let esperada = semilla(l).map_or(0x1234_5678, |s| s.1);
    assert_eq!(m.rand.estado(), esperada, "{donde}: la semilla de rand");
}

/// El recogible que crea la llamada (el objeto nuevo de la tabla, `g_ObjectTable[i]`): su handle y, si su `ctl` cambia
/// (si no, el objeto aprovecha el `PickupCtl` del que ocupaba su hueco y no se sabe dónde está), la dirección de su
/// `PickupCtl`.
fn recogible_nuevo(l: &Llamada) -> Option<(String, Option<u32>)> {
    let h = l.mem.iter().find_map(|x| {
        x.nombre.strip_prefix("g.g_ObjectTable[")?;
        match &x.despues {
            Valor::Puntero(h) if h.starts_with("obj[") => Some(h.clone()),
            _ => None,
        }
    })?;
    let ctl = mem(l, &format!("{h}.ctl")).and_then(|x| match &x.despues {
        Valor::Puntero(d) => u32::from_str_radix(d.strip_prefix("ram:")?, 16).ok(),
        _ => None,
    });
    Some((h, ctl))
}

/// La palabra que deja la llamada en `ram:XXXXXXXX`.
fn palabra(l: &Llamada, dir: u32) -> Option<i64> {
    mem(l, &format!("ram:{dir:08X}")).and_then(|x| x.despues.numero())
}

/// `Player_StartDeath` (player.c:265): si el jugador no ha muerto (`ST_DIED`) vuelve 0; si no, vuelve 1, reaparecerá
/// a los 300 pasos como mucho (`respawnTime`, [`sim::jugador::ESPERA_REAPARECER`]), suelta su recogible
/// (`Player_DropPowerup`, en [`player_drop_powerup`]), enseña el marcador (`scoreShown`), pausa los potenciadores del
/// rival (`Powerups_Pause`, en [`powerups_pause`]) y grita (`inl_Rand(2)`). El port: [`sim::Mundo::empezar_muerte`] (lo
/// que hace la partida con el que acaba de morir, el paso siguiente al de `Obj_Hurt`) con la semilla de antes, frente a
/// la semilla de después (lo que gastan lo que suelta y el grito, en ese orden), el marcador, el dueño de lo que suelta
/// (`g_pDropOwner`) y si suelta algo. Los potenciadores del rival: los de antes de su `Powerups_Pause` del mismo paso
/// (la que llama `Player_StartDeath`), frente a los de después; tiene que pausarse alguno que corre. Y lo que suena:
/// el grito (`Sound_Play(ctl->pad + 4, inl_Rand(2) + 3, obj, 0x20000, 0, 0x8000, 0x1999, …)`, player.c:317, en el
/// banco de la voz de su personaje) y, si `PlayerBody_StartDeath` lanza el cuerpo con el potenciador del aire,
/// `SND0_AIR` (player.c:579): lo que deja en `Mundo::sonidos` el port ([`sim::Mundo::empezar_muerte`]) frente a las
/// voces que enciende el nativo, campo a campo ([`Voces::comparar`]; sin morir, ninguna).
#[test]
fn player_start_death() {
    let (mut n, mut muertes, mut de_pie, mut tono) = (0, 0, 0, 0);
    let (mut con_pausa, mut pausa_rival) = (0, 0);
    let mut voces = Voces::default();
    let mut alturas = Vec::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_StartDeath");
        if ls.is_empty() {
            continue;
        }
        let pausas = llamadas(&g, "Powerups_Pause");
        let Some(p) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let murio = antes(l, "obj.state") & ST_DIED != 0;
            assert_eq!(vuelta(l), i64::from(murio), "{donde}");
            let h = p.1.jugadores[k].entidad;
            let obj = handle_de(l, "obj");
            if !murio {
                voces.comparar(&donde, l, &[], |_| 0, |_, _| false);
                n += 1;
                continue;
            }
            assert_eq!(
                despues(l, "obj.ctl.respawnTime") - i64::from(l.paso),
                i64::from(sim::jugador::ESPERA_REAPARECER),
                "{donde}: respawnTime"
            );
            let mut m = mundo_para_morir(&p, l, "obj", k, &p0);
            // El cuerpo (`PlayerBody_StartDeath`): el golpe fuerte, de dónde venía, dónde está y su altura.
            let fuerte = antes(l, "obj.ctl.flags") & PL_HURT_HARD != 0;
            preparar_cuerpo(&mut m, l, k);
            {
                let h = m.jugadores[k].entidad;
                let j = &m.jugadores[k];
                // Lo que deja `PlayerBody_StartDeath` antes de moverse: la animación, su último fotograma y la
                // velocidad del lanzado.
                let mut jj = j.clone();
                let e = m.entidades.get(h).unwrap();
                if fuerte {
                    let alto = jj.golpe_relativo(e)[1];
                    alturas.push(alto);
                    // El borde de `PlayerBody_StartDeath` (player.c:558, `out.vy > 0`): en los datos solo hay un golpe
                    // fuerte por debajo del pecho (218), así que en cada muerte de verdad se sube o se baja el punto
                    // del golpe hasta 1 (derribado) y 0 (lanzado). Girar sobre Y no cambia `out[1]`.
                    use sim::partida::banim;
                    for (t, derribado) in [(1, true), (0, false)] {
                        let mut jb = jj.clone();
                        jb.partida.golpe_desde.y.0 -= (t - alto) << 16;
                        assert_eq!(jb.golpe_relativo(e)[1], t, "{donde}");
                        jb.empezar_cuerpo(&p.0, e, k, &mut m.rand.clone());
                        let a = jb.partida.cuerpo.expect("sin cuerpo").anim;
                        assert_eq!(
                            matches!(a, banim::DERRIBADO_ATRAS | banim::DERRIBADO_DELANTE),
                            derribado,
                            "{donde}: con el golpe a {t} del pecho, la animación {a:#X}"
                        );
                    }
                }
                jj.empezar_cuerpo(&p.0, e, k, &mut m.rand.clone());
                let c = jj.partida.cuerpo.expect("sin cuerpo");
                assert_eq!(
                    (i64::from(c.anim), i64::from(c.ultimo)),
                    (
                        despues(l, "obj.ctl.bodyAnim"),
                        despues(l, "obj.ctl.bodyLastFrame")
                    ),
                    "{donde}: la animación del cuerpo"
                );
                assert_eq!(
                    [jj.vel.x.0, jj.avance.0, jj.vel.y.0].map(i64::from),
                    [
                        despues(l, "obj.vel.x"),
                        despues(l, "obj.speed"),
                        despues(l, "obj.vel.y")
                    ],
                    "{donde}: la velocidad del cuerpo"
                );
            }
            if !fuerte {
                de_pie += 1;
            }
            let pausa = del_rival(&pausas, l.paso, k, &p0);
            if let Some(x) = pausa {
                m.jugadores[1 - k].partida.potenciadores = potenciadores(x, "obj", false);
            }
            m.sonidos.clear();
            m.empezar_muerte(&p.0, k, pos_de(l, "obj", false));
            // Lo que suena: el grito y, con el potenciador del aire y el cuerpo lanzado, `SND0_AIR`.
            voces.comparar(
                &donde,
                l,
                &m.sonidos,
                |e| if e == Some(h) { obj } else { 0 },
                |_, _| false,
            );
            if let Some(x) = pausa {
                let despues_ = potenciadores(x, "obj", true);
                assert_eq!(
                    m.jugadores[1 - k].partida.potenciadores,
                    despues_,
                    "{donde}: los potenciadores del rival"
                );
                con_pausa += 1;
                pausa_rival += usize::from(despues_ != potenciadores(x, "obj", false));
            }
            // El grito sale con tono al azar (`Sound_Play(…, 0x8000, 0x1999, …)`): si tiene voz, el nativo gasta otro
            // `rand()` en `Sound_StartVoice` (sound.c:269), que el port pone en la aplicación (divergencia declarada
            // «Dos generadores aleatorios»).
            let esperada = semilla(l).map_or(0x1234_5678, |s| s.1);
            let mut con_tono = m.rand.clone();
            con_tono.rand();
            if m.rand.estado() != esperada && con_tono.estado() == esperada {
                m.rand = con_tono;
                tono += 1;
            }
            comparar_semilla(l, &m, &donde);
            // Con la partida acabada `Player_ShowScore` no hace nada; el port pone el marcador y la aplicación no
            // lo enseña con la partida acabada (`app::lib`, tras `Mundo::paso`).
            assert_eq!(
                m.jugadores[k].partida.marcador && !acabada_antes(&g, l),
                despues(l, "obj.ctl.scoreShown") != 0,
                "{donde}: scoreShown"
            );
            if let Some(x) = mem(l, "g.g_pDropOwner") {
                assert_eq!(
                    m.partida.dueno_suelta.map(usize::from),
                    jugador_ptr(&x.despues, &p0),
                    "{donde}: g_pDropOwner"
                );
            }
            assert_eq!(
                m.recogibles.len() - p.1.recogibles.len(),
                usize::from(recogible_nuevo(l).is_some()),
                "{donde}: lo que suelta"
            );
            muertes += 1;
            n += 1;
        }
    }
    eprintln!(
        "player_start_death: {muertes} muertes, {de_pie} de pie (una de tres al azar), {tono} con el rand() del \
         tono del grito"
    );
    alturas.sort_unstable();
    eprintln!("player_start_death: altura del golpe fuerte (out[1]) {alturas:?}");
    eprintln!(
        "player_start_death: {con_pausa} con la pausa del rival a la vista, {pausa_rival} en que se pausa alguno suyo"
    );
    minimo("player_start_death", "Player_StartDeath", n);
    assert!(
        !con_datos() || pausa_rival > 0,
        "no se pausa ningún potenciador del rival"
    );
    // 49 llamadas encienden el grito.
    voces.acabar("player_start_death", 49);
}

/// `Player_DropPowerup` (powerup.c:650): con el truco de soltar (`CHEAT_DROPS`), un potenciador al azar (`rand() &
/// 0x1F`); si no, la munición que llevaba (`PICKUP_DROP`); el recogible sale donde está el muerto (`Pickup_Create`),
/// con el modelo del dueño con el truco, y su dueño (`hPlayer`, `g_pDropOwner`) es el rival la primera vez y luego
/// pasa de un jugador al otro. El port: [`sim::Mundo::soltar_al_morir`] con la semilla de antes, frente a la semilla de
/// después, la clase (`PickupCtl.index`), el modelo (`model`), el dueño, la vida (`timer`) y la posición del recogible.
/// En la munición (`PICKUP_DROP`), también lo que escribe en el `DropCtl` ([`sim::recogible::Recogible::suelta`]): la
/// munición de reserva más la del cargador de cada arma (`ammo[4]`, +0x24) y su ranura (`slots[4]`, +0x2C), o 0 en las
/// dos si no le queda; tiene que haber alguna comparada.
#[test]
fn player_drop_powerup() {
    let (mut n, mut potenciadores, mut con_ctl, mut municion) = (0, 0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_DropPowerup");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let mut m = mundo_para_morir(&p, l, "obj", k, &p0);
            m.soltar_al_morir(&p.0, k, pos_de(l, "obj", false));
            comparar_semilla(l, &m, &donde);
            let nuevo = recogible_nuevo(l);
            let antes_n = p.1.recogibles.len();
            assert_eq!(
                m.recogibles.len() - antes_n,
                usize::from(nuevo.is_some()),
                "{donde}"
            );
            let Some((h, d)) = nuevo else {
                n += 1;
                continue;
            };
            let r = &m.recogibles[antes_n];
            if !matches!(
                p.0.recogibles[usize::from(r.clase)].efecto,
                sim::recogible::Efecto::Suelta
            ) {
                potenciadores += 1;
            }
            let c = |e: &str| mem(l, &format!("{h}.pos.{e}")).and_then(|x| x.despues.numero());
            assert_eq!(
                [r.pos.x.0, r.pos.y.0, r.pos.z.0].map(|v| Some(i64::from(v))),
                [c("x"), c("y"), c("z")],
                "{donde}: pos"
            );
            let Some(d) = d else {
                n += 1;
                continue;
            };
            // Las palabras del `PickupCtl` que cambian (las que no, se quedan como estaban en el hueco y no se ven).
            if let Some(v) = palabra(l, d + 4) {
                assert_eq!(i64::from(r.clase), v, "{donde}: index");
            }
            if let (Some(x), Some(v)) = (r.modelo, palabra(l, d + 8)) {
                assert_eq!(i64::from(x), v, "{donde}: model");
            }
            if let Some(v) = palabra(l, d + 0x20) {
                let dueno = Valor::Puntero(format!("obj[{:08X}]", v as u32));
                assert_eq!(
                    r.dueno.map(usize::from),
                    jugador_ptr(&dueno, &p0),
                    "{donde}: hPlayer"
                );
            }
            if let Some(v) = palabra(l, d + 0xC) {
                assert_eq!(r.cuenta.map_or(-1, i64::from), v, "{donde}: timer");
            }
            if !r.suelta.is_empty() {
                let am = |i: usize| r.suelta.get(i).map_or(0, |x| u32::from(x.1 as u16));
                let ra = |i: usize| r.suelta.get(i).map_or(0, |x| u32::from(x.0));
                let palabras = [
                    am(0) | am(1) << 16,
                    am(2) | am(3) << 16,
                    ra(0) | ra(1) << 8 | ra(2) << 16 | ra(3) << 24,
                ];
                for (j, &w) in palabras.iter().enumerate() {
                    if let Some(v) = palabra(l, d + 0x24 + 4 * j as u32) {
                        assert_eq!(i64::from(w), v, "{donde}: DropCtl +{:#X}", 0x24 + 4 * j);
                        municion += 1;
                    }
                }
            }
            con_ctl += 1;
            n += 1;
        }
    }
    eprintln!(
        "player_drop_powerup: {potenciadores} potenciadores, {con_ctl} con el PickupCtl a la vista, {municion} palabras \
         de la munición del DropCtl"
    );
    minimo("player_drop_powerup", "Player_DropPowerup", n);
    assert!(
        !con_datos() || municion > 0,
        "ninguna munición del DropCtl comparada"
    );
}

/// `Powerups_Pause` (powerup.c:1008): los potenciadores que corren del jugador (tiempo positivo) pasan a negativo y
/// dejan de contar (`Player_StartDeath` la llama con el rival del que muere). El port:
/// [`sim::partida::DelJugador::pausar`] (lo que hace `empezar_muerte` con el rival) con los del `ctl` de la llamada.
/// Tiene que pausarse alguno que corre: el de `pausa_12_5_2075` (el rival lleva un FORCE con 1038 cuando muere el
/// jugador 0 en el paso 2075, y queda en −1038); en las demás corridas el rival muere sin potenciadores.
#[test]
fn powerups_pause() {
    let (mut n, mut pausados) = (0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "Powerups_Pause") {
            let mut d = DelJugador {
                potenciadores: potenciadores(&l, "obj", false),
                ..Default::default()
            };
            pausados += d.potenciadores.iter().filter(|x| x.tiempo > 0).count();
            d.pausar();
            assert_eq!(
                d.potenciadores,
                potenciadores(&l, "obj", true),
                "{g} llamada {} paso {}",
                l.n,
                l.paso
            );
            n += 1;
        }
    }
    eprintln!("powerups_pause: {n} llamadas, {pausados} potenciadores pausados");
    minimo("powerups_pause", "Powerups_Pause", n);
    assert!(
        !con_datos() || pausados > 0,
        "ningún potenciador que corre se pausa"
    );
}

/// El retroceso de la vista y el gatillo de la granada de `Player_Update` (player.c:1144-1183), paso a paso con la traza
/// del jugador 0 (la del 1 empieza tarde: la traza lo reconoce por sus bajas). El retroceso: `recoil` sube lo que pide
/// `recoilAdd` y baja, y `recoilAdd` baja 0x2000; luego `Player_Fire` puede volver a subir `recoilAdd`. El gatillo de
/// la granada, con una granada en la mano: con la espera corriendo (`fireWait`) se suelta (`fireHeld` a 0); sin un
/// lanzamiento en marcha (`throwTimer`), mantener el disparo sube la carga (`throwCharge`) o la empieza en 0. El port:
/// [`sim::armas::Armas::retroceder`] y [`sim::armas::Armas::gatillo_granada`] con lo del paso anterior, frente a lo
/// del paso; el disparo mantenido es el `fireHeld` del paso (lo que leyó `CtlActionHeld`), así que se comprueba la
/// carga. Se saltan los pasos con el jugador muerto o vuelto a la vida (`Player_UpdateDead` no los toca y
/// `Player_Reset` los pone a 0), y los de la granada en que cambia el arma.
#[test]
fn player_update_retroceso_y_carga() {
    use sim::armas::tipo;
    let (mut retrocesos, mut con_retroceso, mut cargas, mut sube) = (0, 0, 0, 0);
    for g in grabaciones() {
        let Some(t) = Traza::de(&g) else {
            continue;
        };
        let Some((a, b)) = t.pasos() else {
            continue;
        };
        let Some(p) = partida(&g) else { sin_disco!() };
        let k = 0;
        for paso in a + 1..=b {
            let antes = |c: &str| t.cuenta(paso - 1, k, c);
            let ahora = |c: &str| t.cuenta(paso, k, c);
            let (salud0, salud1) = (t.campo(paso - 1, k, "health"), t.campo(paso, k, "health"));
            if salud0.is_none_or(|s| s <= 0) || salud1.is_none_or(|s| s <= 0 || s > salud0.unwrap())
            {
                continue;
            }
            let donde = format!("{g} paso {paso}");
            let mut armas = p.1.jugadores[k].armas.clone();
            armas.retroceso = antes("ctl.recoil") as i32;
            armas.retroceso_add = antes("ctl.recoilAdd") as i32;
            armas.retroceder();
            assert_eq!(
                i64::from(armas.retroceso),
                ahora("ctl.recoil"),
                "{donde}: recoil"
            );
            // `Player_Fire`, después, solo lo sube.
            assert!(
                i64::from(armas.retroceso_add) <= ahora("ctl.recoilAdd"),
                "{donde}: recoilAdd {} en el port, {} en el nativo",
                armas.retroceso_add,
                ahora("ctl.recoilAdd")
            );
            if armas.retroceso != 0 {
                con_retroceso += 1;
            }
            retrocesos += 1;
            let arma = antes("ctl.weapon") as u8;
            if !matches!(arma, tipo::GRANADA | tipo::GRANADA_ALEMANA)
                || ahora("ctl.weapon") != i64::from(arma)
            {
                continue;
            }
            armas.espera = antes("ctl.fireWait") as i16;
            armas.lanzamiento = antes("ctl.throwTimer") as u8;
            armas.mantenido = antes("ctl.fireHeld") != 0;
            armas.carga = antes("ctl.throwCharge") as u8;
            armas.gatillo_granada(ahora("ctl.fireHeld") != 0);
            assert_eq!(
                i64::from(armas.carga),
                ahora("ctl.throwCharge"),
                "{donde}: throwCharge"
            );
            assert_eq!(
                i64::from(armas.mantenido),
                ahora("ctl.fireHeld"),
                "{donde}: fireHeld"
            );
            if i64::from(armas.carga) > antes("ctl.throwCharge") {
                sube += 1;
            }
            cargas += 1;
        }
    }
    eprintln!(
        "player_update_retroceso_y_carga: {retrocesos} pasos ({con_retroceso} con retroceso), {cargas} con la granada \
         ({sube} en que sube la carga)"
    );
    if con_datos() {
        assert!(con_retroceso > 100 && sube > 50, "{con_retroceso} {sube}");
    }
}

/// El empujón del último golpe en `Player_Update` (player.c:1286-1301), entre `Player_Control` y `PlayerBody_Update`:
/// mientras quedan pasos (`knockFrames`), el movimiento (`move`) pierde un cuarto de la velocidad y gana el empujón
/// (`ctl.knock`); agachado (`PL_CROUCHED`), se acaba. El port: [`sim::jugador::Jugador::empujon`]. Con las llamadas de
/// los dos (la ventana `empujon_12_2_553`): desde lo que deja `Player_Control` (el movimiento, el empujón y sus pasos)
/// con la velocidad y el agacharse de `PlayerBody_Update` del mismo paso y jugador, frente al movimiento y los pasos con
/// que llega a `PlayerBody_Update`. Y paso a paso con la traza del jugador 0: los pasos del empujón (un golpe nuevo los
/// pone a 8 y se salta), de pie y agachado.
#[test]
fn player_update_empujon() {
    let (mut llamadas_n, mut empujadas, mut de_pie, mut agachado) = (0, 0, 0, 0);
    for g in grabaciones() {
        let controles = llamadas(&g, "Player_Control");
        if !controles.is_empty() {
            let cuerpos = llamadas(&g, "PlayerBody_Update");
            let Some(p) = partida(&g) else { sin_disco!() };
            let p0 = primer_jugador(&g);
            for c in &controles {
                let k = jugador_de(c, "obj", &p0);
                let Some(b) = cuerpos
                    .iter()
                    .find(|b| b.paso == c.paso && jugador_de(b, "obj", &p0) == k)
                else {
                    continue;
                };
                let donde = format!("{g} paso {} jugador {k}", c.paso);
                let v3 = |l: &Llamada, campo: &str| {
                    Vec3Fx::new(
                        Fx(despues(l, &format!("{campo}.x")) as i32),
                        Fx(despues(l, &format!("{campo}.y")) as i32),
                        Fx(despues(l, &format!("{campo}.z")) as i32),
                    )
                };
                let mut j = p.1.jugadores[k].clone();
                j.mov = v3(c, "obj.move");
                j.empuje = v3(c, "obj.ctl.knock");
                j.empuje_pasos = despues(c, "obj.ctl.knockFrames") as u8;
                j.vel = v3(b, "obj.vel");
                j.agachado = antes(b, "obj.ctl.flags") & PL_CROUCHED != 0;
                j.empujon();
                assert_eq!(j.mov, v3(b, "obj.move"), "{donde}: move");
                assert_eq!(
                    i64::from(j.empuje_pasos),
                    antes(b, "obj.ctl.knockFrames"),
                    "{donde}: knockFrames"
                );
                if j.empuje != Vec3Fx::CERO && despues(c, "obj.ctl.knockFrames") > 0 {
                    empujadas += 1;
                }
                llamadas_n += 1;
            }
        }
        let Some(t) = Traza::de(&g) else {
            continue;
        };
        let Some((a, b)) = t.pasos() else {
            continue;
        };
        let Some(p) = partida(&g) else { sin_disco!() };
        let k = 0;
        for paso in a + 1..=b {
            let (salud0, salud1) = (t.campo(paso - 1, k, "health"), t.campo(paso, k, "health"));
            if salud0.is_none_or(|s| s <= 0) || salud1.is_none_or(|s| s <= 0 || s > salud0.unwrap())
            {
                continue;
            }
            let (antes_n, ahora_n) = (
                t.cuenta(paso - 1, k, "ctl.knockFrames"),
                t.cuenta(paso, k, "ctl.knockFrames"),
            );
            if antes_n == 0 || ahora_n == 8 {
                continue;
            }
            let mut j = p.1.jugadores[k].clone();
            j.empuje_pasos = antes_n as u8;
            j.agachado = t.cuenta(paso, k, "ctl.flags") & PL_CROUCHED != 0;
            j.empujon();
            assert_eq!(
                i64::from(j.empuje_pasos),
                ahora_n,
                "{g} paso {paso}: knockFrames (agachado {})",
                j.agachado
            );
            if j.agachado {
                agachado += 1;
            } else {
                de_pie += 1;
            }
        }
    }
    eprintln!(
        "player_update_empujon: {llamadas_n} pasos con las llamadas ({empujadas} con empujón); en la traza, {de_pie} de pie \
         y {agachado} agachado"
    );
    if con_datos() {
        assert!(
            empujadas >= 8 && de_pie > 100 && agachado >= 3,
            "{empujadas} {de_pie} {agachado}"
        );
    }
}

/// `PlayerBody_UpdateDead` (player.c:604) cuando el cuerpo da contra el suelo o la pared: suena una de las dos muestras
/// de la caída al azar (`Sound_Play(0, inl_Rand(2) + SND0_FALL_A, obj, imp, 0, 0x8000, 0x3333, …)`, player.c:669-672,
/// con la semilla de antes de la llamada), con `imp` 0x20000 si el lanzado toca el suelo o la pared y 0x10000 en las
/// muertes de pie (una vez, `PL_FALL_SOUND`). El port: [`sim::jugador::Jugador::paso_cuerpo`] con el cuerpo de la
/// llamada (`bodyAnim`, `bodyAnimFlags`, `bodyFrame`, `bodyAnimSpeed`, `bodyLastFrame`, el fotograma que se ve
/// `body.sel[0].frame`, `PL_FALL_SOUND`, si toca el suelo `onGround` y si chocó con una pared `ST_HIT_WALL` o
/// `ST_SNAP_FLOOR`) y el `rand` sembrado con esa semilla; lo que suena ([`sim::jugador::muestra_caida`] y su volumen,
/// en `sonidos_cuerpo`, con [`sim::partida::sonido_cuerpo`]) frente a la voz que enciende el nativo, campo a campo
/// ([`Voces::comparar`]; en las llamadas sin golpe, ninguna). Las ventanas `caida_*` traen la llamada del golpe con la
/// memoria.
#[test]
fn player_body_update_dead_caida() {
    let mut muestras = BTreeMap::new();
    let mut voces = Voces::default();
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "PlayerBody_UpdateDead");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let esc = &p.0;
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let mut j = p.1.jugadores[k].clone();
            let h = j.entidad;
            let mut e = p.1.entidades.get(h).unwrap().clone();
            e.pos = pos_de(l, "obj", false);
            j.en_suelo = antes(l, "obj.onGround") != 0;
            j.partida.cuerpo = Some(sim::partida::Cuerpo {
                jugador: k as u8,
                anim: antes(l, "ctl.bodyAnim") as u8,
                cuadro: antes(l, "ctl.bodyFrame") as i32,
                rapidez: antes(l, "ctl.bodyAnimSpeed") as i32,
                ultimo: antes(l, "ctl.bodyLastFrame") as i32,
                visto: antes(l, "ctl.body.sel[0].frame") as i32,
                banderas: antes(l, "ctl.bodyAnimFlags") as u32,
                sono: antes(l, "obj.ctl.flags") & PL_FALL_SOUND != 0,
                pared: antes(l, "obj.state") & (ST_HIT_WALL | ST_SNAP_FLOOR) != 0,
                ..Default::default()
            });
            j.partida.sonidos_cuerpo.clear();
            let mut rand = sim::rand::Rand::new(semilla(l).map_or(0x1234_5678, |s| s.0));
            j.paso_cuerpo(esc, &mut e, &mut rand);
            let sonidos: Vec<_> = j
                .partida
                .sonidos_cuerpo
                .drain(..)
                .map(|c| sim::partida::sonido_cuerpo(c, h, e.pos))
                .collect();
            let obj = handle_de(l, "obj");
            voces.comparar(
                &donde,
                l,
                &sonidos,
                |x| if x == Some(h) { obj } else { 0 },
                |_, _| false,
            );
            for s in &sonidos {
                *muestras.entry(s.muestra).or_insert(0) += 1;
            }
            n += 1;
        }
    }
    eprintln!("player_body_update_dead_caida: {n} llamadas, muestra → golpes {muestras:?}");
    // Cuatro golpes (uno en cada ventana `caida_*`).
    voces.acabar("player_body_update_dead_caida", 4);
    if con_datos() {
        // caida_12_2_1647 y caida_12_5_1607 suenan la primera; caida_12_2_1418 y caida_12_2_1684, la segunda.
        assert!(muestras.len() == 2, "{muestras:?}");
    }
}

/// `Player_UpdateDead` (player.c:184), el `onUpdate` del jugador muerto: tirado en el suelo (`OBJ_BROKEN`) pide la vida
/// nueva (`LVL_RESPAWN`, con `LVL_RESPAWN_P1`/`P2`) a los 300 pasos (`respawnTime`) o antes con un botón (`g_PadButtons
/// & 0xF0FF`) si el cuerpo acabó su animación (`BODY_ENDED`). El port: el jugador del mundo del arranque, muerto en el
/// paso de su `Player_StartDeath` (`muerte` 1, lo que deja `Obj_Hurt`), da sus pasos de muerto con los comandos de la
/// grabación como en `sim::Mundo::paso` ([`sim::jugador::Jugador::paso`] y, con varios jugadores,
/// [`sim::jugador::Jugador::reaparece_antes`] y [`sim::jugador::Jugador::reaparecer`]); en cada llamada del nativo se
/// compara si pide la vida nueva en ese paso (el bit de su jugador en `g_LevelFlags`) con si el port vuelve en él. El
/// cuerpo de la partida (`PlayerBody_StartDeath` en [`sim::Mundo::empezar_muerte`] y `PlayerBody_UpdateDead` en el paso
/// del muerto) se compara además paso a paso con la traza (`bodyAnim` y `BODY_ENDED`). Las vueltas distintas cuentan
/// como del vuelo cuando la primera diferencia del cuerpo es con el lanzado (`BANIM_BLOWN_*`, 0x25-0x2A en uno de los
/// dos): el cuerpo lanzado no sigue el mismo camino que en el nativo (llega a la pared o al suelo en otro paso, y su
/// animación acaba en otro); la prueba falla con cualquier otra. Y lo que suena el cuerpo en cada paso
/// (`PlayerBody_UpdateDead`, la caída: `sonidos_cuerpo` con [`sim::partida::sonido_cuerpo`], con la semilla de `rand`
/// de antes de la llamada que la gasta) frente a las voces que enciende la llamada de ese paso, campo a campo
/// ([`Voces::comparar`]), mientras el cuerpo va igual que en el nativo.
#[test]
fn player_update_dead() {
    let (mut n, mut vueltas, mut fuera) = (0, 0, 0);
    let mut distintas = Vec::new();
    let (mut voces, mut sin_comparar) = (Voces::default(), 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_UpdateDead");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let esc = &p.0;
        let gr = grabacion(&g);
        let p0 = primer_jugador(&g);
        let muertes = llamadas(&g, "Player_StartDeath");
        for d in muertes
            .iter()
            .filter(|d| antes(d, "obj.state") & ST_DIED != 0)
        {
            let k = jugador_de(d, "obj", &p0);
            let mut m = mundo_para_morir(&p, d, "obj", k, &p0);
            preparar_cuerpo(&mut m, d, k);
            let h = m.jugadores[k].entidad;
            m.jugadores[k].muerte = 1;
            let traza = Traza::de(&g);
            let mut primera_dif: Option<String> = None;
            // Las llamadas de este muerto hasta su vida nueva (o la muerte siguiente).
            let siguiente = muertes
                .iter()
                .find(|x| x.paso > d.paso && jugador_de(x, "obj", &p0) == k)
                .map_or(u32::MAX, |x| x.paso);
            let suyas: Vec<&Llamada> = ls
                .iter()
                .filter(|l| l.paso > d.paso && l.paso < siguiente && jugador_de(l, "obj", &p0) == k)
                .collect();
            let Some(ultima) = suyas.iter().map(|l| l.paso).max() else {
                continue;
            };
            let comando = |paso: u32| {
                gr.comandos
                    .get(paso as usize - 1)
                    .and_then(|c| c.get(k))
                    .copied()
                    .unwrap_or_default()
            };
            let mut vuelve_port = None;
            // El empujón del potenciador de fuerza (`g_PushDir`), el de la última `SetPushDir` de antes del
            // paso.
            let empujes: Vec<(u32, i64)> = llamadas(&g, "SetPushDir")
                .iter()
                .map(|l| (l.paso, l.arg("dir").unwrap().valor.numero().unwrap()))
                .collect();
            // Hasta la muerte siguiente o el final de la grabación, para ver cuándo vuelve el port.
            let hasta = (d.paso + sim::jugador::ESPERA_REAPARECER as u32 + 100)
                .min(siguiente - 1)
                .min(gr.comandos.len() as u32)
                .max(ultima);
            for paso in d.paso..=hasta {
                let c = comando(paso);
                let pulsadas = c.acciones & !comando(paso - 1).acciones;
                m.paso = paso;
                m.partida.empuje = empujes
                    .iter()
                    .rfind(|x| x.0 < paso)
                    .map_or(0, |x| x.1 as u8);
                // Sus potenciadores, los del nativo en el paso (el cuerpo aún puede coger uno en el paso en
                // que muere), y lo de la partida antes del paso del jugador (el empujón), como en
                // `Mundo::paso`.
                if let Some(l) = suyas.iter().find(|l| l.paso == paso) {
                    m.jugadores[k].partida.potenciadores = potenciadores(l, "obj", false);
                }
                let cm = m.partida_mandos(k, c);
                let llamada = suyas.iter().find(|l| l.paso == paso);
                // La caída del cuerpo sale al azar (`inl_Rand(2)`): con la semilla de antes de la llamada que la
                // gasta.
                if let Some((s, _)) = llamada.and_then(|l| semilla(l)) {
                    m.rand = sim::rand::Rand::new(s);
                }
                {
                    let j = &mut m.jugadores[k];
                    let e = m.entidades.get_mut(h).unwrap();
                    j.previo = cm;
                    j.partida.sonidos_cuerpo.clear();
                    j.paso(esc, e, &cm, pulsadas, None, &mut m.rand);
                    // Lo que suena el cuerpo (`PlayerBody_UpdateDead`, anidada) frente a las voces que enciende la
                    // llamada, mientras el cuerpo va igual que en el nativo.
                    let sonidos: Vec<_> = j
                        .partida
                        .sonidos_cuerpo
                        .drain(..)
                        .map(|x| sim::partida::sonido_cuerpo(x, h, e.pos))
                        .collect();
                    if let Some(l) = llamada {
                        if primera_dif.is_none() {
                            let obj = handle_de(l, "obj");
                            voces.comparar(
                                &format!("{g} llamada {} paso {paso}", l.n),
                                l,
                                &sonidos,
                                |x| if x == Some(h) { obj } else { 0 },
                                |_, _| false,
                            );
                        } else if !voces_escritas(l).is_empty() || !sonidos.is_empty() {
                            sin_comparar += 1;
                        }
                    }
                    if j.reaparece_antes(&c) {
                        j.reaparecer(e);
                    }
                }
                // En el paso en que muere, tras los jugadores, `Player_StartDeath`: cómo cae el cuerpo
                // (`PlayerBody_StartDeath`) y su primer `Obj_Move`. El original los gira distinto: la caída,
                // con el cuerpo (`obj->rot.y`), y el movimiento del jugador, con la vista (`ctl->yaw`,
                // objects.c:1607-1611). El port también (`Jugador::giro` y la vista): la vista del nativo, que
                // no está en los vectores de la muerte, sale aquí de su traza. El
                // movimiento suma lo que el objeto ya llevaba en ese paso (`obj->move`: el empujón de la
                // explosión que lo mata, de antes de `Player_Update`).
                if paso == d.paso {
                    let j = &mut m.jugadores[k];
                    let e = m.entidades.get_mut(h).unwrap();
                    j.empezar_cuerpo(esc, e, k, &mut m.rand);
                    if let Some(y) = traza.as_ref().and_then(|t| t.campo(paso, k, "ctl.yaw")) {
                        e.rot[1] = Angulo(y as i32);
                    }
                    j.mov = Vec3Fx::new(
                        Fx(antes(d, "obj.move.x") as i32),
                        Fx(antes(d, "obj.move.y") as i32),
                        Fx(antes(d, "obj.move.z") as i32),
                    );
                    j.mover_cuerpo(esc, e);
                }
                if m.jugadores[k].muerte == 0 {
                    vuelve_port = Some(paso);
                    break;
                }
                // El cuerpo frente a la traza del nativo al final del paso: su animación y si acabó.
                if let (Some(t), Some(cu), None) =
                    (&traza, m.jugadores[k].partida.cuerpo, &primera_dif)
                {
                    let anim = t.campo(paso, k, "ctl.bodyAnim");
                    let acabada = t.campo(paso, k, "ctl.bodyAnimFlags").map(|f| f & 2 != 0);
                    let port = (
                        i64::from(cu.anim),
                        cu.banderas & sim::partida::cuerpo_bit::ACABADA != 0,
                    );
                    if anim.zip(acabada).is_some_and(|n| n != port) {
                        primera_dif = Some(format!(
                            "paso {paso}: cuerpo nativo {anim:?} (acabada {acabada:?}), port {port:?}"
                        ));
                    }
                    // Si ya sonó la caída (`PL_FALL_SOUND`).
                    let sono = t
                        .campo(paso, k, "ctl.flags")
                        .map(|f| f & PL_FALL_SOUND != 0);
                    if primera_dif.is_none() && sono.is_some_and(|s| s != cu.sono) {
                        primera_dif = Some(format!(
                            "paso {paso}: la caída {} sonado en el nativo y no en el port",
                            if cu.sono { "no ha" } else { "ha" }
                        ));
                    }
                    // Y dónde está: el camino del cuerpo (su velocidad, la raíz de sus fotogramas, el suelo y
                    // las paredes), a menos de una unidad. En recoger_12_2 (muerto en el 1417) el cuerpo
                    // lanzado choca con una pared en el paso en que muere y el port acaba 0,75 más allá en z:
                    // es el deslizamiento por la pared de `Obj_Move` (objects.c, de T2), y desde ahí el
                    // camino sigue igual con esa diferencia.
                    let e = m.entidades.get(h).unwrap();
                    let nat = ["pos.x", "pos.y", "pos.z"].map(|c| t.campo(paso, k, c));
                    let port = [e.pos.x.0, e.pos.y.0, e.pos.z.0].map(i64::from);
                    if primera_dif.is_none()
                        && nat
                            .iter()
                            .zip(port)
                            .any(|(n, p)| n.is_some_and(|n| (n - p).abs() >= 0x1_0000))
                    {
                        primera_dif = Some(format!(
                            "paso {paso}: el cuerpo en {nat:?} en el nativo, {port:?} en el port"
                        ));
                    }
                }
            }
            let bit = LVL_RESPAWN_P1 << k;
            let vuelve_nativo = suyas
                .iter()
                .find(|l| {
                    mem(l, "g.g_LevelFlags").is_some_and(|x| {
                        x.despues.numero().unwrap() & bit != 0
                            && x.antes.numero().unwrap() & bit == 0
                    })
                })
                .map(|l| l.paso);
            n += suyas
                .iter()
                .filter(|l| vuelve_port.is_none_or(|v| l.paso <= v))
                .count();
            if vuelve_nativo.is_some() {
                vueltas += 1;
            }
            // En las corridas con los vectores de unos pocos pasos (`ventana.txt`), si el nativo no pide la vida
            // nueva dentro de la ventana y el port vuelve después, no se sabe cuándo la pide el nativo.
            let cortada = vuelve_nativo.is_none()
                && primera_dif.is_none()
                && fin_de_ventana(&g).is_some_and(|f| vuelve_port.is_none_or(|v| v > f));
            if cortada {
                fuera += 1;
            } else if vuelve_port != vuelve_nativo || primera_dif.is_some() {
                distintas.push(format!(
                    "{g} jugador {k}, muerto en el paso {}: el nativo pide la vida nueva en el paso {vuelve_nativo:?}, \
                     el port vuelve en el {vuelve_port:?} ({})",
                    d.paso,
                    primera_dif.as_deref().unwrap_or("el cuerpo igual")
                ));
            }
        }
    }
    eprintln!(
        "player_update_dead: {n} llamadas, {vueltas} vueltas, {} distintas, {fuera} que vuelven después de la ventana \
         de los vectores",
        distintas.len()
    );
    for x in &distintas {
        eprintln!("  {x}");
    }
    assert!(distintas.is_empty(), "{}", distintas[0]);
    eprintln!(
        "player_update_dead: {sin_comparar} llamadas con voz con el cuerpo ya distinto (sin comparar)"
    );
    // 20 llamadas encienden la caída del cuerpo.
    voces.acabar("player_update_dead", 18);
}

/// La llamada de `ls` (a una función con el jugador en `obj`) del mismo paso que la del jugador `k`, con su rival.
fn del_rival<'a>(ls: &'a [Llamada], paso: u32, k: usize, p0: &str) -> Option<&'a Llamada> {
    ls.iter()
        .find(|x| x.paso == paso && jugador_de(x, "obj", p0) == 1 - k)
}

/// El último paso de los vectores de una corrida sacados solo en unos pasos (`--vectores-pasos A-B`), de su
/// `ventana.txt` («A B»); None si los vectores son de toda la corrida.
fn fin_de_ventana(g: &str) -> Option<u32> {
    std::fs::read_to_string(carpeta(g).join("ventana.txt"))
        .ok()?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

// ---------------------------------------------------------------------------------------------------------
// La vida nueva: `Player_PickSpawnPoint`, `Player_Respawn`, `Player_NewLife`, `Player_Reset`.

/// El mundo del arranque con el jugador `k` de la llamada `l` (su objeto en `arg`) en su posición de antes y el otro
/// donde está al final del paso en la traza del nativo, en el paso de la llamada y con la semilla de antes. None sin
/// traza.
fn mundo_para_volver(g: &str, p: &Partida, l: &Llamada, arg: &str, k: usize) -> Option<sim::Mundo> {
    let t = Traza::de(g)?;
    let mut m = p.1.clone();
    m.paso = l.paso;
    m.rand = sim::rand::Rand::new(semilla(l).map_or(0x1234_5678, |s| s.0));
    let otro = t.pos(l.paso, 1 - k)?;
    let h = m.jugadores[1 - k].entidad;
    m.entidades.get_mut(h)?.pos = otro;
    let h = m.jugadores[k].entidad;
    m.entidades.get_mut(h)?.pos = pos_de(l, arg, false);
    let c = |c: &str| antes(l, &format!("{arg}.{c}")) as i32;
    m.jugadores[k].giro.spin = [c("spin.x"), c("spin.y")];
    m.jugadores[k].giro.desfase = [c("ctl.pitchOff"), c("ctl.yawOff")];
    Some(m)
}

/// La semilla de `rand` con la que empieza el `Player_PickSpawnPoint` del jugador del objeto `arg` de la llamada `l`
/// (en su paso, desde `Player_NewLife`): `Player_Restart` gasta antes un `rand()` que aquí no se compara (la vida
/// nueva del port, `Jugador::reaparecer` y `Mundo::reiniciar_potenciadores`, no gasta ninguno).
fn semilla_de_la_salida(g: &str, l: &Llamada, arg: &str) -> Option<u32> {
    let obj = &l.arg(arg)?.valor;
    llamadas(g, "Player_PickSpawnPoint")
        .iter()
        .find(|x| x.paso == l.paso && x.arg("obj").map(|a| &a.valor) == Some(obj))
        .and_then(semilla)
        .map(|s| s.0)
}

/// Compara dónde deja el port al jugador `k` con lo que deja el nativo en el objeto `arg`: la posición, la guiñada
/// (`rot.y`), el cabeceo de la vista (`ctl.pitch`) y el desfase del cuerpo (`ctl.pitchOff`, `ctl.yawOff`).
fn comparar_salida(l: &Llamada, m: &sim::Mundo, arg: &str, k: usize, donde: &str) {
    let e = m.entidad_jugador(k).unwrap();
    let port = [e.pos.x.0, e.pos.y.0, e.pos.z.0].map(i64::from);
    let nativo = ["x", "y", "z"].map(|c| despues(l, &format!("{arg}.pos.{c}")));
    assert_eq!(port, nativo, "{donde}: pos");
    assert_eq!(
        i64::from(e.rot[1].0),
        despues(l, &format!("{arg}.rot.y")),
        "{donde}: rot.y"
    );
    assert_eq!(
        i64::from(m.jugadores[k].cabeceo.0),
        despues(l, &format!("{arg}.ctl.pitch")),
        "{donde}: ctl.pitch"
    );
    assert_eq!(
        m.jugadores[k].giro.desfase.map(i64::from),
        ["pitchOff", "yawOff"].map(|c| despues(l, &format!("{arg}.ctl.{c}"))),
        "{donde}: pitchOff y yawOff"
    );
}

/// `Player_PickSpawnPoint` (spawn.c:433, la de LEVEL2P): de los puntos de salida, uno al azar (`inl_Rand`) de los que
/// quedan a 2000 o más en planta de los dos jugadores o, si no hay ninguno, el primero; posado en el suelo
/// (`Coll_WorldFloorAt`) y con la vista en su orientación. El port: [`sim::Mundo::elegir_salida`] con el jugador donde
/// estaba (su `pos` de antes), el otro donde lo deja la traza al final del paso y la semilla de antes, frente a la
/// posición, la guiñada, el cabeceo y la semilla de después.
#[test]
fn player_pick_spawn_point() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_PickSpawnPoint");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let Some(mut m) = mundo_para_volver(&g, &p, l, "obj", k) else {
                continue;
            };
            m.elegir_salida(&p.0, k, pos_de(l, "obj", false));
            comparar_salida(l, &m, "obj", k, &donde);
            comparar_semilla(l, &m, &donde);
            assert_eq!(vuelta(l), 1, "{donde}");
            n += 1;
        }
    }
    minimo("player_pick_spawn_point", "Player_PickSpawnPoint", n);
}

/// La burla del rival del jugador `k` (`PL_CAN_TAUNT` en el `ctl.flags` del objeto del otro jugador, uno de los dos
/// de `Player_Init`) antes y después del `Player_UpdateDead` de `k` del paso `paso` que pide la vida nueva (el que la
/// quita, player.c:230-237), si esa llamada la escribe. Los `ctl.flags` de otros objetos (los recogibles) no cuentan.
fn burla_del_rival(g: &str, ls: &[Llamada], paso: u32, k: usize, p0: &str) -> Option<(bool, bool)> {
    let l = ls
        .iter()
        .find(|l| l.paso == paso && jugador_de(l, "obj", p0) == k)?;
    let Valor::Puntero(yo) = &l.arg("obj")?.valor else {
        return None;
    };
    let rival = llamadas(g, "Player_Init")
        .iter()
        .find_map(|i| match &i.arg("obj")?.valor {
            Valor::Puntero(t) if t != yo => Some(format!("{t}.ctl.flags")),
            _ => None,
        })?;
    let x = l
        .mem
        .iter()
        .find(|m| m.nombre.split(" (").next() == Some(rival.as_str()))?;
    let bit = |v: &Valor| v.numero().map(|f| f & PL_CAN_TAUNT != 0);
    Some((bit(&x.antes)?, bit(&x.despues)?))
}

/// `Player_Respawn` (main_loop.c:478): la vida nueva del jugador en un punto de salida (`Player_NewLife` con
/// `respawn`: `Player_Restart` y `Player_PickSpawnPoint`), su cámara y fuera las banderas de reaparición. El port: lo
/// que hace `sim::Mundo::paso` con el que vuelve: [`sim::jugador::Jugador::reaparecer`] y lo de la partida
/// (`SucesoJugador::Vuelve`, [`sim::Mundo::volver`]: los potenciadores, la burla del rival y el punto de salida) desde
/// donde estaba, frente a la posición, la guiñada, el cabeceo, la salud y los potenciadores que deja el nativo. Y la
/// burla del rival: la que tenía antes del `Player_UpdateDead` del mismo paso que pide la vida nueva, frente a la de
/// después (el nativo se la quita en esa llamada; el port, al volver); tiene que quitarse alguna. Tiene que haber
/// vueltas que cambien los potenciadores (`Player_Reset`).
#[test]
fn player_respawn() {
    let (mut n, mut burlas, mut quitadas, mut con_potenciadores) = (0, 0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_Respawn");
        if ls.is_empty() {
            continue;
        }
        let muertos = llamadas(&g, "Player_UpdateDead");
        let Some(p) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let Some(mut m) = mundo_para_volver(&g, &p, l, "obj", k) else {
                continue;
            };
            if let Some(s) = semilla_de_la_salida(&g, l, "obj") {
                m.rand = sim::rand::Rand::new(s);
            }
            m.jugadores[k].partida.potenciadores = potenciadores(l, "obj", false);
            m.jugadores[k].muerte = 2;
            m.jugadores[k].vida = antes(l, "obj.health") as i32;
            let h = m.jugadores[k].entidad;
            let mut e = m.entidades.get(h).unwrap().clone();
            m.jugadores[k].reaparecer(&mut e);
            *m.entidades.get_mut(h).unwrap() = e;
            let burla = burla_del_rival(&g, &muertos, l.paso, k, &p0);
            if let Some((antes_, _)) = burla {
                m.jugadores[1 - k].partida.burla = antes_;
            }
            m.volver(&p.0, k, pos_de(l, "obj", false));
            comparar_salida(l, &m, "obj", k, &donde);
            let j = &m.jugadores[k];
            assert_eq!(
                i64::from(j.vida),
                despues(l, "obj.health"),
                "{donde}: salud"
            );
            assert_eq!(
                j.partida.potenciadores,
                potenciadores(l, "obj", true),
                "{donde}: potenciadores"
            );
            if potenciadores(l, "obj", true) != potenciadores(l, "obj", false) {
                con_potenciadores += 1;
            }
            if let Some((antes_, despues_)) = burla {
                assert_eq!(
                    m.jugadores[1 - k].partida.burla,
                    despues_,
                    "{donde}: la burla del rival (PL_CAN_TAUNT)"
                );
                burlas += 1;
                quitadas += usize::from(antes_ && !despues_);
            }
            n += 1;
        }
    }
    eprintln!(
        "player_respawn: {n} vueltas, {con_potenciadores} que cambian los potenciadores, {burlas} con la burla del \
         rival a la vista ({quitadas} que se la quitan)"
    );
    minimo("player_respawn", "Player_Respawn", n);
    assert!(
        !con_datos() || (quitadas > 0 && con_potenciadores > 0),
        "{quitadas} {con_potenciadores}"
    );
}

/// `Player_NewLife` (main_loop.c:349): `Player_Restart` (en `t9_level2p.rs::player_restart`) y, con `respawn`, un
/// punto de salida (`Player_PickSpawnPoint`); sin él (al empezar), el punto de inicio (`Player_PlaceAtStart`). El port:
/// sin `respawn`, el jugador del mundo que crea el juego con el arranque ([`sim::Mundo::add_jugador`] en su
/// [`sim::Inicio`]); con él, [`sim::jugador::Jugador::reaparecer`] y lo de la partida ([`sim::Mundo::volver`]) como en
/// [`player_respawn`]. Se comparan la posición, la guiñada, el cabeceo y la salud llena.
#[test]
fn player_new_life() {
    let (mut n, mut vueltas) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_NewLife");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let m = if num(l, "respawn") != 0 {
                let Some(mut m) = mundo_para_volver(&g, &p, l, "obj", k) else {
                    continue;
                };
                if let Some(s) = semilla_de_la_salida(&g, l, "obj") {
                    m.rand = sim::rand::Rand::new(s);
                }
                let h = m.jugadores[k].entidad;
                let mut e = m.entidades.get(h).unwrap().clone();
                m.jugadores[k].muerte = 2;
                m.jugadores[k].reaparecer(&mut e);
                *m.entidades.get_mut(h).unwrap() = e;
                m.volver(&p.0, k, pos_de(l, "obj", false));
                vueltas += 1;
                m
            } else {
                p.1.clone()
            };
            comparar_salida(l, &m, "obj", k, &donde);
            let j = &m.jugadores[k];
            assert_eq!(
                (i64::from(j.vida), i64::from(j.vida_max)),
                (despues(l, "obj.health"), despues(l, "obj.maxHealth")),
                "{donde}: salud"
            );
            n += 1;
        }
    }
    eprintln!("player_new_life: {vueltas} con respawn");
    minimo("player_new_life", "Player_NewLife", n);
}

/// `Player_Reset` (player.c:1679): las banderas, la primera ranura, la causa de la muerte a −1 (`lastHitBy`), la esfera
/// de límites a 200, el cabeceo a 0 (`inl_ResetPlayer`), los potenciadores (los suyos que corren se acaban,
/// `Powerups_Update(obj, 1)`, y los pausados vuelven a contar, `Powerups_Resume`) y fuera el marcador. El port: el
/// jugador del mundo del arranque, con lo de la llamada, vuelve ([`sim::jugador::Jugador::reaparecer`]) y la partida
/// le reinicia los potenciadores ([`sim::Mundo::reiniciar_potenciadores`]). Los del rival: los de antes de su
/// `Powerups_Resume` del mismo paso (la que llama `Player_Reset`), frente a los de después; tiene que volver a contar
/// alguno (`vuelta_12_2_1291`).
#[test]
fn player_reset() {
    let (mut n, mut con_rival, mut reanuda_rival) = (0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_Reset");
        if ls.is_empty() {
            continue;
        }
        let vueltas = llamadas(&g, "Powerups_Resume");
        let Some(p) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let mut m = p.1.clone();
            m.paso = l.paso;
            let h = m.jugadores[k].entidad;
            let mut e = m.entidades.get(h).unwrap().clone();
            let j = &mut m.jugadores[k];
            j.partida.potenciadores = potenciadores(l, "obj", false);
            j.partida.marcador = antes(l, "obj.ctl.scoreShown") != 0;
            j.causa = antes(l, "obj.ctl.lastHitBy") as i32;
            j.armas.radio_limites = antes(l, "obj.boundRadius") as i32;
            j.armas.ranura = antes(l, "obj.ctl.slot") as u8;
            j.cabeceo = Angulo(antes(l, "obj.ctl.pitch") as i32);
            j.reaparecer(&mut e);
            let vuelta_rival = del_rival(&vueltas, l.paso, k, &p0);
            if let Some(x) = vuelta_rival {
                m.jugadores[1 - k].partida.potenciadores = potenciadores(x, "obj", false);
            }
            m.reiniciar_potenciadores(k);
            if let Some(x) = vuelta_rival {
                let despues_ = potenciadores(x, "obj", true);
                assert_eq!(
                    m.jugadores[1 - k].partida.potenciadores,
                    despues_,
                    "{donde}: los potenciadores del rival"
                );
                con_rival += 1;
                reanuda_rival += usize::from(despues_ != potenciadores(x, "obj", false));
            }
            let j = &m.jugadores[k];
            assert_eq!(
                i64::from(j.causa),
                despues(l, "obj.ctl.lastHitBy"),
                "{donde}: lastHitBy"
            );
            assert_eq!(
                i64::from(j.armas.radio_limites),
                despues(l, "obj.boundRadius"),
                "{donde}: boundRadius"
            );
            assert_eq!(
                i64::from(j.armas.ranura),
                despues(l, "obj.ctl.slot"),
                "{donde}: slot"
            );
            assert_eq!(
                i64::from(j.cabeceo.0),
                despues(l, "obj.ctl.pitch"),
                "{donde}: pitch"
            );
            assert_eq!(
                j.partida.marcador,
                despues(l, "obj.ctl.scoreShown") != 0,
                "{donde}: scoreShown"
            );
            assert_eq!(
                j.partida.potenciadores,
                potenciadores(l, "obj", true),
                "{donde}: potenciadores"
            );
            n += 1;
        }
    }
    eprintln!(
        "player_reset: {n} llamadas, {con_rival} con la vuelta de los potenciadores del rival a la vista, \
         {reanuda_rival} en que vuelve a contar alguno suyo"
    );
    minimo("player_reset", "Player_Reset", n);
    assert!(
        !con_datos() || reanuda_rival > 0,
        "no vuelve a contar ningún potenciador del rival"
    );
}

// ---------------------------------------------------------------------------------------------------------
// El control y el disparo: `Player_AimCamera`, `inl_ResetPlayer`, `Player_Fire`, `Projectile_Create`,
// `inl_LadderCheck`, `inl_SetupPlayer`.

/// `Player_AimCamera` (player.c:1643): la altura del punto al que mira la cámara (`lookGoal.y`) es `−(d · rsin /
/// rcos) + lookHeight` del cabeceo de la vista (`ctl->pitch`), con `d` la distancia en planta de `lookGoal`. El port:
/// [`sim::proyectil::altura_mira_camara`] (la que usa la mira del jugador, `angulos_mira`), que toma `d` 200 y
/// `lookHeight` 2 por debajo del ojo: se comprueba que la llamada los trae y que la altura, sobre el ojo
/// (`eyeHeight`), es la del nativo.
#[test]
fn player_aim_camera() {
    let (mut n, mut cabeceos) = (0, std::collections::BTreeSet::new());
    for g in grabaciones() {
        for l in llamadas(&g, "Player_AimCamera") {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let (x, z) = (
                antes(&l, "cam.lookGoal.x") >> 16,
                antes(&l, "cam.lookGoal.z") >> 16,
            );
            let d = x.abs() + z.abs() - (x.abs().min(z.abs()) >> 1);
            let ojo = antes(&l, "cam.eyeHeight");
            assert_eq!(d, 200, "{donde}: la distancia de lookGoal");
            assert_eq!(antes(&l, "cam.lookHeight") - ojo, 2, "{donde}: lookHeight");
            let cabeceo = antes(&l, "ctl.pitch") as i32;
            let port = sim::proyectil::altura_mira_camara(Angulo(cabeceo));
            assert_eq!(
                (i64::from(port) + ojo) << 16,
                despues(&l, "cam.lookGoal.y"),
                "{donde}: lookGoal.y con el cabeceo {cabeceo:#X}"
            );
            cabeceos.insert(cabeceo);
            n += 1;
        }
    }
    eprintln!("player_aim_camera: {} cabeceos distintos", cabeceos.len());
    minimo("player_aim_camera", "Player_AimCamera", n);
    if con_datos() {
        // mirada_12_1_210: el jugador cabecea (apuntar_level2p_12_1).
        assert!(cabeceos.iter().any(|&c| c != 0), "{cabeceos:?}");
    }
}

/// `inl_ResetPlayer` (player.c:1669, desde `Player_Reset`): el cabeceo del cuerpo y de la vista a 0 (`rot.x`,
/// `pitch`, `aimPitch`, `pitchOff`) y la cámara a esa altura (`Player_AimCamera`). El port: el jugador que vuelve
/// ([`sim::jugador::Jugador::reaparecer`]) con el cabeceo de la llamada, y la altura de la mira de su cabeceo
/// ([`sim::proyectil::altura_mira_camara`]) con la `lookHeight` de la cámara.
#[test]
fn inl_reset_player() {
    let (mut n, mut cabeceo) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "inl_ResetPlayer");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let mut j = p.1.jugadores[k].clone();
            let mut e = p.1.entidad_jugador(k).unwrap().clone();
            j.cabeceo = Angulo(antes(l, "ctl.pitch") as i32);
            if j.cabeceo.0 != 0 {
                cabeceo += 1;
            }
            j.reaparecer(&mut e);
            assert_eq!(
                i64::from(j.cabeceo.0),
                despues(l, "ctl.pitch"),
                "{donde}: pitch"
            );
            assert_eq!(despues(l, "obj.rot.x"), 0, "{donde}: rot.x");
            // Con el cabeceo a 0 la altura no depende de la distancia: `lookHeight` (la del port, 2 sobre el ojo;
            // con la cámara de la muerte del nativo, la suya).
            let port = sim::proyectil::altura_mira_camara(j.cabeceo) - 2;
            assert_eq!(
                (i64::from(port) + antes(l, "cam.lookHeight")) << 16,
                despues(l, "cam.lookGoal.y"),
                "{donde}: lookGoal.y"
            );
            n += 1;
        }
    }
    eprintln!("inl_reset_player: {n} llamadas, {cabeceo} con cabeceo");
    minimo("inl_reset_player", "inl_ResetPlayer", n);
    if con_datos() {
        // reinicio_12_1_2524: Player_Reset con el jugador mirando arriba o abajo.
        assert!(cabeceo > 0, "{n} {cabeceo}");
    }
}

/// `Player_Fire` (player.c:2402): con `fire` y balas en el cargador, una menos (con 0, `PVAR_EMPTY`), el retroceso de
/// los subfusiles (`recoilAdd`, hasta 0x10000) y la espera al siguiente (`autoFire`, `fireWait`: `fireDelay`, acortada
/// `>> fireShift` con el potenciador de cadencia). El port: [`sim::armas::Armas::disparar`] con el arma de la ranura de
/// la llamada (`esc.armas[slot]`, cuya espera tiene que ser el `fireDelay` del nativo), su cargador, el retroceso, la
/// mira (`PL_SCOPE`, `PL_SMOOTH_ZOOM`) y la cadencia (`POWER_FIRE_RATE`, `fireShift`). Y el sonido del disparo
/// (`Sound_Play(fireBank o el banco del modelo, fireSnd, obj, vol, 0, 0x10000, 0x1800, 0, 0, 0, (flags >> 3) & 2)`,
/// player.c:2508-2520; `vol` 0x20000 con la escopeta, el francotirador y el BAR, si no 0x17FFF): el que suena en el port
/// al disparar ([`sim::proyectil::sonido_de_disparo`], lo que hace `Mundo::sonido_disparo` tras crear los proyectiles;
/// suena si su muestra existe, `Escenario::duracion`) frente a la voz que enciende el nativo, campo a campo
/// ([`Voces::comparar`]). Y el ruido de los casquillos (`DelayedSound_Create(obj, &obj->pos, 0x14000)` si el arma no es
/// el saludo ni silenciosa y `(rand() * 100) >> 15 > 0x32`, player.c:2521-2524; como mucho 5 a la vez): si el nativo
/// lo crea (`g_NumDelayedSounds` sube), el disparo del port tiene que poder soltarlo
/// ([`sim::proyectil::casquillo_al_disparar`]) y había menos de 5; con un arma que no puede, nunca sube. La tirada
/// no se compara: antes de ella el nativo gasta un `rand()` en el tono al azar de la voz del disparo
/// (`Sound_StartVoice`, sound.c:268), que el port pone en la aplicación (divergencia declarada «Dos generadores
/// aleatorios»); se exige que salgan las dos cosas, con casquillo y sin él. La espera (8 a 23 pasos) tampoco: es
/// otra tirada. El casquillo no enciende voz en la llamada.
#[test]
fn player_fire() {
    let (mut n, mut disparos, mut ranuras) = (0, 0, std::collections::BTreeSet::new());
    let (mut casquillos, mut sin_casquillo, mut no_pueden) = (0, 0, 0);
    let mut voces = Voces::default();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_Fire");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let esc = &p.0;
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let ranura = antes(l, "obj.ctl.slot") as usize;
            let d = &esc.armas[ranura];
            assert_eq!(
                i64::from(d.espera),
                antes(l, "obj.ctl.fireDelay"),
                "{donde}: fireDelay"
            );
            let mut a = p.1.jugadores[k].armas.clone();
            a.ranura = ranura as u8;
            a.cargador = (0..esc.armas.len())
                .map(|i| antes(l, &format!("obj.ctl.clip[{i}]")) as i16)
                .collect();
            a.retroceso_add = antes(l, "obj.ctl.recoilAdd") as i32;
            a.auto = antes(l, "obj.ctl.autoFire") as i16;
            a.espera = antes(l, "obj.ctl.fireWait") as i16;
            let flags = antes(l, "obj.ctl.flags");
            a.mira = flags & PL_SCOPE != 0;
            a.zoom_suave = flags & PL_SMOOTH_ZOOM != 0;
            a.cadencia = (antes(l, "obj.ctl.powerFlags") & (1 << POWER_FIRE_RATE) != 0)
                .then(|| antes(l, "obj.ctl.fireShift") as u8);
            let fuego = (num(l, "fire") & 0xFF) as u8;
            let r = a.disparar(d, fuego);
            let h = p.1.jugadores[k].entidad;
            let sonidos: Vec<_> = r
                .iter()
                .map(|_| sim::proyectil::sonido_de_disparo(d, d.tipo, h, pos_de(l, "obj", false)))
                .filter(|s| esc.duracion(s.banco, s.muestra, s.tono) > 0)
                .collect();
            let obj = handle_de(l, "obj");
            voces.comparar(
                &format!(
                    "{donde} (arma del nativo {}, del port {}, su sonido {:?} y el banco del modelo {})",
                    antes(l, "obj.ctl.weapon"),
                    d.tipo,
                    d.sonido_disparo,
                    d.banco
                ),
                l,
                &sonidos,
                |e| if e == Some(h) { obj } else { 0 },
                |_, _| false,
            );
            let nativo = despues(l, &format!("obj.ctl.clip[{ranura}]"));
            assert_eq!(i64::from(a.cargador[ranura]), nativo, "{donde}: clip");
            assert_eq!(
                r.is_some(),
                nativo != antes(l, &format!("obj.ctl.clip[{ranura}]")),
                "{donde}"
            );
            assert_eq!(
                i64::from(a.auto),
                despues(l, "obj.ctl.autoFire"),
                "{donde}: autoFire"
            );
            assert_eq!(
                i64::from(a.espera),
                despues(l, "obj.ctl.fireWait"),
                "{donde}: fireWait"
            );
            assert_eq!(
                i64::from(a.retroceso_add),
                despues(l, "obj.ctl.recoilAdd"),
                "{donde}: recoilAdd"
            );
            let cola = mem(l, "g_NumDelayedSounds");
            let cola_antes = cola.and_then(|m| m.antes.numero());
            let creado =
                cola.and_then(|m| Some(m.despues.numero()? - m.antes.numero()?)) == Some(1);
            let puede = sim::proyectil::casquillo_al_disparar(d, d.tipo);
            if creado {
                assert!(
                    r.is_some() && puede && cola_antes.is_some_and(|c| c < 5),
                    "{donde}: el nativo suelta casquillo (cola {cola_antes:?}) y el port no puede (arma {}, \
                     dispara {})",
                    d.tipo,
                    r.is_some()
                );
                casquillos += 1;
            } else if r.is_some() && puede {
                sin_casquillo += 1;
            } else if r.is_some() {
                no_pueden += 1;
            }
            if r.is_some() {
                disparos += 1;
                ranuras.insert(ranura);
            }
            n += 1;
        }
    }
    eprintln!(
        "player_fire: {disparos} disparos, de las ranuras {ranuras:?}; casquillos: {casquillos} sueltos, \
         {sin_casquillo} sin soltar pudiendo, {no_pueden} con un arma que no puede"
    );
    minimo("player_fire", "Player_Fire", n);
    // 81 llamadas encienden la voz del disparo.
    voces.acabar("player_fire", 80);
    if con_datos() {
        // bazuca_12_3_1432 (azar_12_3): un arma que no es la pistola.
        assert!(ranuras.len() > 1, "{ranuras:?}");
        assert!(
            casquillos >= 30 && sin_casquillo >= 10,
            "{casquillos} {sin_casquillo}"
        );
    }
}

/// `Projectile_Create` (projectile.c:1038) de lo que dispara un jugador (`Bullet_Create`, `Pellet_Create`,
/// `Rocket_Create`, `Grenade_Create`): el daño, la vida y la rapidez que le pasa quien lo crea según el arma. El port:
/// los proyectiles de `Mundo::crear_proyectiles` (sim::proyectil) con el arma de la ranura del que dispara
/// (`esc.armas[slot]`): la bala y los perdigones de los subfusiles con el daño del arma y la vida
/// [`sim::proyectil::VIDA_BALA`] a 0x258 más `rand() % 70`; los de la escopeta con
/// [`sim::proyectil::DANO_PERDIGON`] a 350 más `inl_Rand(400)`; en la partida, el cohete con
/// [`sim::proyectil::DANO_COHETE_2P`] (projectile.c:1259), [`sim::proyectil::VIDA_COHETE`] y 200, y la granada con
/// [`sim::proyectil::DANO_GRANADA_2P`] (projectile.c:1167) y [`sim::proyectil::VIDA_GRANADA`]; el Garand, 0x28000
/// (player.c:2457; no sale en las grabaciones). Los de los soldados son de otra tanda. Los daños distintos se cuentan
/// por arma y la prueba falla al final con ellos.
#[test]
fn projectile_create() {
    use sim::armas::tipo;
    use sim::proyectil as pr;
    let (mut n, mut tipos) = (0, std::collections::BTreeSet::new());
    let mut distintos = std::collections::BTreeMap::new();
    for g in grabaciones() {
        let ls = llamadas(&g, "Projectile_Create");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let esc = &p.0;
        for l in &ls {
            if antes_si(l, "shooter.flags").is_none_or(|f| f & OBJ_PLAYER == 0) {
                continue;
            }
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let d = &esc.armas[antes(l, "shooter.ctl.slot") as usize];
            let (dano, vida, rapidez) = (num(l, "damage"), num(l, "life"), num(l, "speed") >> 16);
            // El daño, la vida y las rapideces que da el port a lo que dispara con esa arma.
            let (port, vida_port, rapideces) = match d.tipo {
                tipo::ESCOPETA => (pr::DANO_PERDIGON, pr::VIDA_BALA, 350..750),
                tipo::BAZOOKA => (pr::DANO_COHETE_2P, pr::VIDA_COHETE, 200..201),
                tipo::GRANADA | tipo::GRANADA_ALEMANA => {
                    (pr::DANO_GRANADA_2P, pr::VIDA_GRANADA, 0x37..0x37 + 0x200)
                }
                tipo::GARAND => (pr::DANO_GARAND, pr::VIDA_BALA, 0x258..0x258 + 70),
                _ => (d.dano, pr::VIDA_BALA, 0x258..0x258 + 70),
            };
            assert_eq!(
                vida,
                i64::from(vida_port),
                "{donde}: vida del arma {}",
                d.tipo
            );
            assert!(
                rapideces.contains(&(rapidez as i32)),
                "{donde}: rapidez {rapidez} del arma {}",
                d.tipo
            );
            if dano != i64::from(port) {
                *distintos.entry((d.tipo, dano, port)).or_insert(0) += 1;
            }
            tipos.insert(d.tipo);
            n += 1;
        }
    }
    eprintln!("projectile_create: armas {tipos:?}");
    // En LEVEL2P todo lo que se crea es de los jugadores.
    minimo("projectile_create", "Projectile_Create", n);
    for ((t, nativo, port), c) in &distintos {
        eprintln!(
            "projectile_create: arma {t}: daño {nativo:#X} en el nativo, {port:#X} en el port ({c} llamadas)"
        );
    }
    assert!(distintos.is_empty(), "daños distintos: {distintos:?}");
}

/// `Projectile_Create` (projectile.c:1114-1127) con un arma de `WEAPON_PULL_BACK` (en LEVEL2P, el bazooka): el
/// proyectil nace en la boca (`prevPos`, que se copia antes del retroceso) y vuelve tres cuartos de lo que dista en
/// planta del que dispara por la columna del eje de su matriz, que lleva la escala de su modelo (la del cohete, 1,8:
/// `Obj_UpdateMatrix`). El port: [`sim::proyectil::retrasar`] desde la boca del nativo, con el eje de su giro
/// ([`sim::proyectil::direccion`] de `rot`) y la escala del arma de la ranura del que dispara
/// ([`sim::armas::DefArma::escala_disparo`]), frente a la posición que devuelve.
#[test]
fn projectile_create_retroceso() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Projectile_Create");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let esc = &p.0;
        for l in &ls {
            if antes_si(l, "shooter.flags").is_none_or(|f| f & OBJ_PLAYER == 0) {
                continue;
            }
            let d = &esc.armas[antes(l, "shooter.ctl.slot") as usize];
            if d.banderas & sim::armas::banderas::RETRASAR == 0 {
                continue;
            }
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let v3 = |campo: &str| {
                Vec3Fx::new(
                    Fx(antes(l, &format!("{campo}.x")) as i32),
                    Fx(antes(l, &format!("{campo}.y")) as i32),
                    Fx(antes(l, &format!("{campo}.z")) as i32),
                )
            };
            let giro = |c: &str| ((antes(l, &format!("vuelve.rot.{c}")) >> 16) & 0xFFF) as i32;
            let eje = sim::proyectil::direccion(giro("y"), giro("x"));
            let port = sim::proyectil::retrasar(
                v3("vuelve.prevPos"),
                eje,
                d.escala_disparo,
                v3("shooter.pos"),
            );
            assert_eq!(port, v3("vuelve.pos"), "{donde}: la posición retrocedida");
            n += 1;
        }
    }
    eprintln!("projectile_create_retroceso: {n} cohetes");
    if con_datos() {
        // azar_12_3, azar_12_4, azar_12_5, tipo_12_1_301 y tipo_12_5_305: seis cohetes.
        assert!(n >= 6, "{n}");
    }
}

/// `Player_ThrowGrenade` (player.c:2310-2377) tras crear la granada en la mano (`Grenade_Create`, que llama a
/// `Projectile_Create` en el mismo paso): si nace bajo el suelo del que la lanza (`floorY`), sube a 0x20 sobre él con
/// la subida limitada a 0x37; luego se traza desde el punto de atrás (`prevPos`) hacia la mano por si hay pared
/// (`World_TraceLine(&grenade->pos, &pos, …)` mide desde `pos`), y si hay alguien en el tramo empieza atrás. El port: [`sim::proyectil::colocar_granada`] con la granada en la posición que devuelve
/// `Projectile_Create`, la rapidez de la carga en la dirección del giro y el cabeceo del que la lanza, frente a la
/// posición, el punto de atrás y la subida que deja la memoria de la llamada. Los demás jugadores están donde los
/// pone la partida al empezar.
#[test]
fn player_throw_grenade_colocar() {
    use sim::proyectil as pr;
    let (mut n, mut bajo_suelo) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_ThrowGrenade");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let esc = &p.0;
        let creados = llamadas(&g, "Projectile_Create");
        let objetivos = p.1.objetivos(esc);
        let p0 = primer_jugador(&g);
        for l in &ls {
            // La granada nueva: el objeto cuya posición escribe la llamada, y su creación en el mismo paso.
            let Some((h, c)) = l.mem.iter().find_map(|m| {
                let h = m.nombre.strip_prefix("obj[")?.strip_suffix("].pos.x")?;
                let h = i64::from_str_radix(h, 16).ok()?;
                let c = creados
                    .iter()
                    .find(|c| c.paso == l.paso && antes_si(c, "vuelve.handle") == Some(h))?;
                Some((h, c))
            }) else {
                continue;
            };
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let k = jugador_de(l, "obj", &p0);
            let v3 = |campo: &str| {
                Vec3Fx::new(
                    Fx(antes(c, &format!("{campo}.x")) as i32),
                    Fx(antes(c, &format!("{campo}.y")) as i32),
                    Fx(antes(c, &format!("{campo}.z")) as i32),
                )
            };
            let guinada = Angulo(antes(l, "obj.rot.y") as i32).unidades();
            let cabeceo = Angulo(antes(l, "obj.ctl.pitch") as i32).unidades();
            let rapidez = (num(c, "speed") >> 16) as i32;
            let mut q = pr::Proyectil {
                clase: pr::Clase::Granada,
                tirador: pr::Tirador::Jugador(k as u8),
                arma: sim::armas::tipo::GRANADA,
                pos: v3("vuelve.pos"),
                previo: v3("vuelve.pos"),
                vel: pr::velocidad(pr::direccion(guinada, cabeceo), rapidez),
                vida: pr::VIDA_GRANADA,
                dano: 0,
                sin_choque: 0,
                espoleta: 0,
                gravedad: 0,
                rodando: false,
                choco: false,
                humo: None,
                salida: None,
                contado: false,
                rebota: false,
                granada: Default::default(),
                quieto: false,
            };
            let suelo = Fx(antes(l, "obj.floorY") as i32);
            if suelo.0 < q.pos.y.0 {
                bajo_suelo += 1;
            }
            let cuerpo = pos_de(l, "obj", false);
            pr::colocar_granada(esc, &objetivos, &mut q, cuerpo, suelo, guinada, cabeceo);
            let escrito = |campo: &str| {
                mem(l, &format!("obj[{h:08X}].{campo}")).and_then(|m| m.despues.numero())
            };
            for (campo, port) in [
                ("pos.x", q.pos.x),
                ("pos.y", q.pos.y),
                ("pos.z", q.pos.z),
                ("prevPos.x", q.previo.x),
                ("prevPos.y", q.previo.y),
                ("prevPos.z", q.previo.z),
            ] {
                assert_eq!(
                    Some(i64::from(port.0)),
                    escrito(campo),
                    "{donde}: {campo} (creada en {:?}, suelo {})",
                    v3("vuelve.pos"),
                    suelo.0
                );
            }
            // La subida limitada a 0x37 (la velocidad sin limitar no es la del nativo: la granada del port no
            // lleva el rumbo de `Obj_Move`, docs/divergencias.md).
            if let Some(vy) = escrito("vel.y")
                && (vy == 0x37_0000 || q.vel.y.0 == 0x37_0000)
            {
                assert_eq!(i64::from(q.vel.y.0), vy, "{donde}: vel.y");
            }
            n += 1;
        }
    }
    eprintln!("player_throw_grenade_colocar: {n} granadas, {bajo_suelo} bajo el suelo");
    if con_datos() {
        // azar_12_1 paso 2413 y azar_12_2 paso 3199: nacen bajo el suelo.
        assert!(n >= 10 && bajo_suelo >= 2, "{n} {bajo_suelo}");
    }
}

/// El sonido de lanzar la granada de `Player_ThrowGrenade` (player.c:2387-2394: `Sound_Play(fireBank o el banco del
/// modelo, fireSnd, obj, 0x20000, 0, 0x10000, 0x1800, 0, 0, 0, 0)`), en las llamadas en que sale de la mano (acaba la
/// espera, `throwTimer` pasa a 0; en las demás no suena). El port: [`sim::proyectil::sonido_de_disparo`] con el arma de
/// la ranura de la llamada (`esc.armas[slot]`), lo que hace `Mundo::sonido_disparo` tras crear la granada (suena si
/// su muestra existe, `Escenario::duracion`), frente a la voz que enciende el nativo, campo a campo
/// ([`Voces::comparar`]).
#[test]
fn player_throw_grenade_voz() {
    let (mut n, mut lanzadas) = (0, 0);
    let mut voces = Voces::default();
    for g in grabaciones() {
        let ls = llamadas(&g, "Player_ThrowGrenade");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let esc = &p.0;
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let sale = antes(l, "obj.ctl.throwTimer") != 0 && despues(l, "obj.ctl.throwTimer") == 0;
            let d = &esc.armas[antes(l, "obj.ctl.slot") as usize];
            let h = p.1.jugadores[k].entidad;
            let sonidos: Vec<_> = sale
                .then(|| sim::proyectil::sonido_de_disparo(d, d.tipo, h, pos_de(l, "obj", false)))
                .into_iter()
                .filter(|s| esc.duracion(s.banco, s.muestra, s.tono) > 0)
                .collect();
            let obj = handle_de(l, "obj");
            voces.comparar(
                &donde,
                l,
                &sonidos,
                |e| if e == Some(h) { obj } else { 0 },
                |_, _| false,
            );
            lanzadas += usize::from(sale);
            n += 1;
        }
    }
    eprintln!("player_throw_grenade_voz: {n} llamadas, {lanzadas} lanzadas");
    // 15 llamadas encienden la voz de lanzar.
    voces.acabar("player_throw_grenade_voz", 15);
}

/// El `alt` con que `Player_Fire` (player.c:2427-2442) crea las balas y los perdigones: en los modos de mira libre (0,
/// 1, 7 y 8) van hacia la mira, y `Projectile_Aim` les pone `noCollide` (los pasos sin chocar hasta ella); en los
/// demás, por el eje del arma y sin `noCollide`. El port: [`sim::proyectil::a_la_mira`] del modo de control del que
/// dispara (`ctlMode`), frente al `alt` de la llamada y a si el proyectil que devuelve lleva `noCollide`. El cohete y
/// la granada no van a la mira.
#[test]
fn projectile_create_a_la_mira() {
    use sim::armas::tipo;
    let (mut n, mut modos) = (0, BTreeMap::new());
    for g in grabaciones() {
        let ls = llamadas(&g, "Projectile_Create");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let esc = &p.0;
        for l in &ls {
            if antes_si(l, "shooter.flags").is_none_or(|f| f & OBJ_PLAYER == 0) {
                continue;
            }
            let d = &esc.armas[antes(l, "shooter.ctl.slot") as usize];
            if matches!(
                d.tipo,
                tipo::BAZOOKA | tipo::GRANADA | tipo::GRANADA_ALEMANA
            ) {
                continue;
            }
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let modo = antes(l, "shooter.ctl.ctlMode");
            let port = sim::proyectil::a_la_mira(modo as u8);
            assert_eq!(port, num(l, "alt") != 0, "{donde}: alt en el modo {modo}");
            assert_eq!(
                port,
                antes(l, "vuelve.ctl.noCollide") != 0,
                "{donde}: noCollide en el modo {modo}"
            );
            *modos.entry((modo, port)).or_insert(0) += 1;
            n += 1;
        }
    }
    eprintln!("projectile_create_a_la_mira: (modo, a la mira) → llamadas {modos:?}");
    minimo("projectile_create_a_la_mira", "Projectile_Create", n);
    if con_datos() {
        // Los cuatro modos de mira libre (las grabaciones no disparan balas en los demás).
        for m in [0, 1, 7, 8] {
            assert!(modos.contains_key(&(m, true)), "{modos:?}");
        }
    }
}

/// `inl_LadderCheck` (builtin.c:48, desde `Ladder_Update` con cada jugador): si el jugador está a menos del radio de la
/// escalera en planta (`Obj_DistXZ`) y a la altura de su tope o por debajo, le deja el tope en `ladderTop`. El port:
/// [`sim::jugador::alcanza`] con la escalera del escenario que está donde el objeto de la llamada (`esc.escaleras`,
/// con su radio y su tope, que tienen que ser los del `LadderCtl`) y la posición del jugador.
#[test]
fn inl_ladder_check() {
    let (mut n, mut dentro) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "inl_LadderCheck");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let esc = &p.0;
        for l in &ls {
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let pos = pos_de(l, "obj", false);
            let Some(e) = esc
                .escaleras
                .iter()
                .find(|e| Vec3Fx::de_unidades(e.pos) == pos)
            else {
                panic!("{donde}: sin escalera en {pos:?}");
            };
            assert_eq!(
                i64::from(e.radio),
                antes(l, "obj.ctl.radius"),
                "{donde}: radio"
            );
            assert_eq!(
                i64::from(pos.y.0) - (i64::from(e.alto) << 16),
                antes(l, "obj.ctl.top"),
                "{donde}: tope"
            );
            let alcanza = sim::jugador::alcanza(e, pos_de(l, "pl", false));
            let tope = antes(l, "obj.ctl.top");
            let antes_tope = antes(l, "pl.ctl.ladderTop");
            assert_eq!(
                despues(l, "pl.ctl.ladderTop"),
                if alcanza { tope } else { antes_tope },
                "{donde}: ladderTop"
            );
            if alcanza {
                dentro += 1;
            }
            n += 1;
        }
    }
    eprintln!("inl_ladder_check: {dentro} al alcance");
    minimo("inl_ladder_check", "inl_LadderCheck", n);
}

/// `inl_SetupPlayer` (player.c:1861, desde `Player_Init`): el modo de control y los ejes del mando, la altura de los
/// ojos (`eyeHeightGoal`, −240 de pie) y el recorrido de la mira en la pantalla partida (`crossRangeX`,
/// `crossRangeY`). El port: el jugador nuevo del mundo del arranque (`ojo_meta`) y
/// [`sim::jugador::RANGO_MIRA_2P`].
#[test]
fn inl_setup_player() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "inl_SetupPlayer");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let p0 = primer_jugador(&g);
        for l in &ls {
            let k = jugador_de(l, "obj", &p0);
            let donde = format!("{g} llamada {} paso {}", l.n, l.paso);
            let j = &p.1.jugadores[k];
            assert_eq!(
                i64::from(j.ojo_meta),
                despues(l, "ctl.eyeHeightGoal"),
                "{donde}: eyeHeightGoal"
            );
            assert_eq!(
                sim::jugador::RANGO_MIRA_2P.map(i64::from),
                [despues(l, "ctl.crossRangeX"), despues(l, "ctl.crossRangeY")],
                "{donde}: crossRange"
            );
            n += 1;
        }
    }
    minimo("inl_setup_player", "inl_SetupPlayer", n);
}

// ---------------------------------------------------------------------------------------------------------
// La carga y el arranque: `LoadExtraObjDefs`, `ObjDef_InitFromTSP`, `Compartment_LoadNow`, `ResetLevelStats`,
// `Decals_Reset`, `SoundQueue_Update`.

/// `LoadExtraObjDefs` (load_scene.c:465, desde `LoadScene` de LEVEL2P): lee los `.BSD` de los dos personajes y del
/// juego de armas, por ese orden, y añade sus `ObjDef` a los del nivel. El port: los archivos de
/// [`game::nivel::extras_partida`] (los que `game::nivel::cargar_con` añade con `Bsd::anadir_extra`) con los
/// personajes y el juego de armas del arranque, frente a la ruta de cada llamada (sus primeros 32 bytes), y las `ObjDef`
/// que añade cada uno (`g_NumExtraObjDefs` antes y después) frente a las del `.BSD` que lee el port.
#[test]
fn load_extra_obj_defs() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "LoadExtraObjDefs");
        if ls.is_empty() {
            continue;
        }
        let Some(nv) = nivel(&g) else { sin_disco!() };
        let gr = grabacion(&g);
        let o = &gr.arranque.partida;
        let extras = game::nivel::extras_partida(&nv.tablas2p, o.armas, o.personajes);
        assert_eq!(ls.len(), extras.len(), "{g}");
        let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
        let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
        let mut anadidas = 0;
        for (l, (base, _)) in ls.iter().zip(&extras) {
            let ruta = texto(l, "path");
            let port = format!("{base}.BSD");
            assert!(
                port.to_ascii_uppercase()
                    .starts_with(&ruta.to_ascii_uppercase()),
                "{g} llamada {}: {ruta} frente a {port}",
                l.n
            );
            // Las ObjDef que añade (`g_NumExtraObjDefs += n`): las del .BSD que el port lee y pone detrás de las del
            // nivel (`Bsd::anadir_extra`).
            let extra = assets::bsd::Bsd::parse(&d.read_file(&port).expect("leer el .BSD"))
                .expect("el .BSD");
            let cuenta = mem(l, "g.g_NumExtraObjDefs").expect("g_NumExtraObjDefs");
            assert_eq!(
                (anadidas, anadidas + extra.obj_defs.len() as i64),
                (
                    cuenta.antes.numero().unwrap(),
                    cuenta.despues.numero().unwrap()
                ),
                "{g} llamada {}: g_NumExtraObjDefs",
                l.n
            );
            anadidas += extra.obj_defs.len() as i64;
            n += 1;
        }
        // Y el nivel del port acaba con todas ellas detrás de las suyas.
        let solo: usize = nv.bsd.obj_defs.len() - anadidas as usize;
        assert!(solo > 0, "{g}: {solo}");
    }
    minimo("load_extra_obj_defs", "LoadExtraObjDefs", n);
}

/// `ObjDef_InitFromTSP` (tsp.c:327 de LEVEL2P, desde `Compartment_LoadNow`): vuelve 1 con el TSP del compartimento
/// `slot` cargado y deja sus vértices y normales (`numVerts`, `numNormals`); recorre los nodos del árbol de cajas
/// (`tspNodes`) y cambia los hijos de los interiores (los tres desplazamientos de `+0x18`) por punteros. El port: el TSP
/// de ese compartimento que lee `game::nivel::cargar_con` ([`assets::tsp::Tsp`] en `Nivel::tsps`), con sus nodos en el
/// orden del archivo (0x24 bytes los interiores y 0x1C las hojas): cada hijo que escribe la memoria de la llamada tiene
/// que ser, en ese orden, el nodo que el port pone en el mismo lugar de los hijos.
#[test]
fn obj_def_init_from_tsp() {
    use assets::tsp::NodeKind;
    let (mut n, mut hijos) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "ObjDef_InitFromTSP");
        if ls.is_empty() {
            continue;
        }
        let Some(nv) = nivel(&g) else { sin_disco!() };
        for l in &ls {
            let slot = num(l, "slot") as usize;
            let donde = format!("{g} llamada {} (compartimento {slot})", l.n);
            assert_eq!(vuelta(l), 1, "{donde}");
            let t = &nv.tsps[slot];
            assert_eq!(
                despues(l, "def.numVerts"),
                t.vertices.len() as i64,
                "{donde}: numVerts"
            );
            assert_eq!(
                despues(l, "def.numNormals"),
                t.normals.len() as i64,
                "{donde}: numNormals"
            );
            // Dónde empieza cada nodo, desde `tspNodes`.
            let base = match l.despues.get("def.tspNodes") {
                Some(Valor::Puntero(t)) => t
                    .strip_prefix("ram:")
                    .and_then(|h| i64::from_str_radix(h, 16).ok())
                    .unwrap_or_else(|| panic!("{donde}: tspNodes {t}")),
                v => panic!("{donde}: tspNodes {v:?}"),
            };
            let mut desde = Vec::with_capacity(t.nodes.len());
            let mut off = 0;
            for nodo in &t.nodes {
                desde.push(off);
                off += match nodo.kind {
                    NodeKind::Internal { .. } => 0x24,
                    NodeKind::Leaf { .. } => 0x1C,
                };
            }
            for (nodo, &o) in t.nodes.iter().zip(&desde) {
                let NodeKind::Internal { children } = nodo.kind else {
                    continue;
                };
                for (k, hijo) in children.iter().enumerate() {
                    let dir = (base + o + 0x18 + 4 * k as i64) as u32;
                    let Some(m) = mem(l, &format!("ram:{dir:08X}")) else {
                        continue;
                    };
                    // Sin hijo, −1, que queda en NULL.
                    let a = m.antes.numero().map(|a| i64::from(a as u32 as i32));
                    let d = m.despues.numero().map(|d| i64::from(d as u32));
                    assert_eq!(
                        hijo.map_or(-1, |h| desde[h]),
                        a.unwrap_or(-2),
                        "{donde}: el hijo {k} del nodo en +0x{o:X}"
                    );
                    assert_eq!(
                        d,
                        a.map(|a| if a < 0 { 0 } else { base + a }),
                        "{donde}: el puntero al hijo {k}"
                    );
                    hijos += 1;
                }
            }
            n += 1;
        }
    }
    eprintln!("obj_def_init_from_tsp: {hijos} hijos");
    minimo("obj_def_init_from_tsp", "ObjDef_InitFromTSP", n);
    if con_datos() {
        assert!(hijos > 1000, "{hijos}");
    }
}

/// `Compartment_LoadNow` (tsp.c:455, desde `Compartments_LoadInitial`): lee el TSP del compartimento `i` (el archivo
/// `name`). El port: [`game::nivel::ruta_compartimento`] con la escena del nivel (`SceneDef.name`) y `i + 1`, la ruta
/// de la que `game::nivel::cargar_con` lee cada compartimento.
#[test]
fn compartment_load_now() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Compartment_LoadNow");
        if ls.is_empty() {
            continue;
        }
        let Some(nv) = nivel(&g) else { sin_disco!() };
        for l in &ls {
            let i = num(l, "i") as i32;
            let ruta = texto(l, "name");
            let port = game::nivel::ruta_compartimento(&nv.bsd.scene.name, i + 1);
            assert!(
                port.to_ascii_uppercase()
                    .starts_with(&ruta.to_ascii_uppercase()),
                "{g} llamada {}: {ruta} frente a {port}",
                l.n
            );
            n += 1;
        }
    }
    minimo("compartment_load_now", "Compartment_LoadNow", n);
}

/// `ResetLevelStats` (main_loop.c:243, desde `Player_Restart`): todas las estadísticas del nivel (`g_Level*`) y las
/// bajas de cada arma a 0. El port: con varios jugadores, `sim::Mundo::paso` las deja en
/// `sim::estadisticas::Estadisticas::default()` al final de cada paso (en LEVEL2P nada las suma: mundo.rs). Se
/// comprueba que cada palabra que cambia la llamada queda en 0 y que el mundo del arranque, tras un paso, las tiene a
/// cero.
#[test]
fn reset_level_stats() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "ResetLevelStats");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let mut m = p.1.clone();
        m.paso(&p.0, &[sim::Comando::default(); 2]);
        assert_eq!(
            m.estadisticas,
            sim::estadisticas::Estadisticas::default(),
            "{g}"
        );
        for l in &ls {
            for x in &l.mem {
                assert_eq!(
                    x.despues.numero(),
                    Some(0),
                    "{g} llamada {}: {}",
                    l.n,
                    x.nombre
                );
            }
            n += 1;
        }
    }
    minimo("reset_level_stats", "ResetLevelStats", n);
}

/// `Decals_Reset` (main_loop.c:368, desde `InitNewLife`): las 100 marcas de impacto vacías (`flags` 0) y la siguiente,
/// la primera (`g_DecalIdx` −1). El port: las marcas del mundo del arranque (`sim::proyectil::Marcas`), vacías y con la
/// siguiente en la 0.
#[test]
fn decals_reset() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Decals_Reset");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        for l in &ls {
            assert!(p.1.marcas.lista.is_empty(), "{g}");
            assert_eq!(p.1.marcas.siguiente, 0, "{g}");
            for x in &l.mem {
                let v = x.despues.numero();
                if x.nombre.starts_with("g.g_DecalIdx") {
                    assert_eq!(v, Some(-1), "{g}: g_DecalIdx");
                } else if x.nombre.contains(".flags") {
                    assert_eq!(v, Some(0), "{g}: {}", x.nombre);
                }
            }
            n += 1;
        }
    }
    minimo("decals_reset", "Decals_Reset", n);
}

/// `SoundQueue_Update` (sound.c:533, desde `MainLoop` antes de contar el paso): la cola del locutor; en el paso 0 (la
/// única llamada que se guarda: no tiene argumentos y las demás se repiten) empieza a contar el retardo de la primera
/// voz del anuncio del comienzo (`AnnounceMatchStart`, 0x19 pasos: `g_SoundQueueWaiting` 1 y `g_SoundQueueTime` 25).
/// El port: `Mundo::partida_antes` en el primer paso del mundo del arranque (el locutor, `sim::partida::Locutor`).
/// Además, con todas las llamadas de los pasos 1 a 200 (`locutor_12_2_25`), la cola paso a paso jugando la grabación,
/// con las voces que toca (las tres del anuncio del comienzo, que esperan a ver acabada la anterior:
/// [`sim::partida::FIN_DE_VOZ`]). Cada voz (`Sound_Play` con lo de la entrada de la cola y sin objeto: plana,
/// `VOICE_NOT_3D`, sound.c:323-327), campo a campo con la que deja el port en `Mundo::sonidos` (la plana y sin emisor
/// del locutor) ([`Voces::comparar`]; en los demás pasos, ninguna).
#[test]
fn sound_queue_update() {
    let (mut n, mut seguidos, mut voces) = (0, 0, 0);
    let mut comparadas = Voces::default();
    for g in grabaciones() {
        let ls = llamadas(&g, "SoundQueue_Update");
        if ls.is_empty() {
            continue;
        }
        let Some(p) = partida(&g) else { sin_disco!() };
        let mut m = p.1.clone();
        m.paso(&p.0, &[sim::Comando::default(); 2]);
        let loc = &m.partida.locutor;
        for l in ls.iter().filter(|l| l.paso == 0) {
            let v = |nombre: &str| mem(l, nombre).and_then(|x| x.despues.numero());
            assert_eq!(
                v("g_SoundQueueWaiting"),
                Some(i64::from(loc.esperando)),
                "{g}"
            );
            assert_eq!(v("g_SoundQueueTime"), Some(i64::from(loc.cuando)), "{g}");
            n += 1;
        }
        // Con todas las llamadas (`--vectores-repetidas`, una por paso: `locutor_12_2_25`), paso a paso: la cabeza,
        // si cuenta el retardo y hasta cuándo, del nativo (lo que cambia cada llamada sobre lo de la anterior)
        // frente al locutor del port tras el mismo paso de la grabación; y cuando el nativo toca la voz
        // (`g_SoundQueueVoice` deja de ser −1), el port la toca también.
        let seguidas: Vec<_> = ls.iter().filter(|l| l.paso > 0).collect();
        if seguidas.len() < 2 || seguidas.windows(2).any(|w| w[1].paso != w[0].paso + 1) {
            continue;
        }
        let gr = grabacion(&g);
        let mut m = p.1.clone();
        let mut nat = (0i64, i64::from(m.partida.locutor.esperando), 0i64);
        // Como en el paso 0: el paso `i + 1` del port (con el comando `i`) es el `i` del nativo, en el que
        // `SoundQueue_Update` corre antes de contarlo.
        for (i, c) in gr.comandos.iter().enumerate() {
            let paso = i as u32;
            let Some(l) = seguidas.iter().find(|l| l.paso == paso) else {
                if paso > seguidas.last().unwrap().paso {
                    break;
                }
                m.paso(&p.0, c);
                continue;
            };
            let antes_sonando = m.partida.locutor.sonando;
            m.paso(&p.0, c);
            let loc = &m.partida.locutor;
            if paso == seguidas[0].paso {
                nat = (
                    i64::from(loc.cabeza),
                    i64::from(loc.esperando),
                    i64::from(loc.cuando),
                );
            }
            let v = |nombre: &str| mem(l, nombre).and_then(|x| x.despues.numero());
            if let Some(x) = v("g_SoundQueueHead") {
                nat.0 = x;
            }
            if let Some(x) = v("g_SoundQueueWaiting") {
                nat.1 = x;
            }
            if let Some(x) = v("g_SoundQueueTime") {
                nat.2 = x;
            }
            let donde = format!("{g} paso {paso}");
            assert_eq!(
                (
                    i64::from(loc.cabeza),
                    i64::from(loc.esperando),
                    i64::from(loc.cuando)
                ),
                nat,
                "{donde}: cabeza, esperando, cuándo"
            );
            // Las voces que toca la cola: los sonidos planos y sin emisor del paso del port (los del locutor,
            // `Mundo::partida_antes`), frente a las que enciende el nativo, campo a campo.
            let del_locutor: Vec<_> = m
                .sonidos
                .iter()
                .filter(|s| s.emisor.is_none() && s.banderas & sim::sonido::voz::PLANO != 0)
                .copied()
                .collect();
            comparadas.comparar(&donde, l, &del_locutor, |_| 0, |_, _| false);
            let toca = v("g_SoundQueueVoice").is_some_and(|x| x as u32 != u32::MAX);
            if toca {
                assert!(
                    loc.sonando.is_some() && loc.sonando != antes_sonando,
                    "{donde}: la voz"
                );
                voces += 1;
            }
            seguidos += 1;
        }
    }
    eprintln!(
        "sound_queue_update: {n} en el paso 0, {seguidos} pasos seguidos, {voces} voces tocadas"
    );
    minimo("sound_queue_update", "SoundQueue_Update", n + seguidos);
    if con_datos() {
        assert!(voces > 0, "{seguidos} {voces}");
    }
    // Las tres voces del anuncio del comienzo.
    comparadas.acabar("sound_queue_update", 3);
}

// ---------------------------------------------------------------------------------------------------------
// SIN_PRUEBA: las funciones de la lista de T9 que no se comparan llamada a llamada, y por qué.
//
// - `Player_CountHit` (player.c:3441) y `Player_CountMelee` (player.c:3450; la llama la orden 12 de la animación,
//   anim_cmd.c:377): solo suman `PlayerCtl.hits` y `meleeCount` (`Player_CountMelee` pone además `OBJ_HIT_COUNTED`, con
//   el que `Obj_Hurt`, obj_collide.c:207, llama a `Player_CountHit`); en LEVEL2P nadie lee esos contadores
//   (level.h:2726-2727). El port no los
//   guarda por jugador: los golpes que cuenta `sim::armas` (`EntornoArma::golpes`, armas.rs) van a las estadísticas,
//   que `Mundo::paso` pone a cero con varios jugadores (mundo.rs, `estadisticas = Default`; [`reset_level_stats`]).
// - `Level_Respawn` (main_loop.c:577): solo llama a `Player_Respawn` con el jugador cuyo bit está en `g_LevelFlags`
//   (`LVL_RESPAWN_P1`/`P2`); no tiene estado propio. El port lo hace en `Mundo::paso` (mundo.rs: `reaparece_antes` y
//   `reaparecer` de cada jugador). El bit lo compara [`player_update_dead`] y la vida nueva [`player_respawn`].
// - `InitNewLife` (main_loop.c:396): para los sonidos, borra todos los objetos menos el jugador, la cámara y la escena,
//   reinicia los sistemas (`Decals_Reset`, …) y crea la vida (`Player_NewLife`); la llamada no trae nada que el port
//   tenga como estado (sus efectos son la RAM del nativo entero). El port: `game::partida::crear` (el mundo nuevo) y
//   en la aplicación el fundido (`app::fundido`). Lo que deja se compara en [`decals_reset`], [`reset_level_stats`],
//   [`player_new_life`] y en `t9_level2p.rs` (el mundo del arranque frente a la traza desde el paso 1).
// - `inl_PadPressed` (player.c:1021): su única llamada (player.c:1077) mira SELECT (0x100) para enseñar y quitar el
//   marcador con un flanco de `g_PadButtons` frente a `g_PadPrevButtons`, globales que la llamada no trae (las dos
//   llamadas guardadas solo tienen el mando y la máscara). En el port SELECT es de la aplicación (`app::lib`, el
//   marcador del propio jugador), fuera de la simulación.
// - `Player_OnCollide` (player.c:1372): el `onCollide` del jugador al chocar con el suelo o una pared en `Obj_Move`;
//   para la caída (`vel.y`, `ST_BUMPED`) con el `hit` del choque. El port no tiene el choque como llamada: lo hace
//   dentro del movimiento del jugador (`Jugador::mover`, jugador.rs, «Aterriza (y Player_OnCollide lo para…»). Lo que
//   deja (posición, velocidad, en el suelo) se compara paso a paso en `t9_level2p.rs` (`partida_dos_jugadores`) y en
//   `t9_jugador.rs`.
// - `Obj_CollideAll` (obj_collide.c): la pasada de choques de todos los objetos; cada pareja va por su `onTouch` y
//   `onDamage`. El port: `Mundo::choques` (mundo.rs) y los golpes de `sim::proyectil`. Lo que deja se compara en
//   [`player_on_damage`], [`obj_hurt`] y en `t9_jugador.rs` (`player_on_touch`).
// - `Ladder_Update` (builtin.c:71): el `onUpdate` de la escalera; llama a `inl_LadderCheck` con cada jugador, que se
//   compara en [`inl_ladder_check`]; no tiene más.
// - `Player_ClimbLadder` (player.c:2961): su única entrada es el eje de andar del mando (`CtlDigitalUpdate(pad,
//   AXIS_WALK)` o `CtlAxisValue`, con el estado de su aceleración), que la llamada no trae; lo demás es copiarlo a
//   `vel.y` (hasta el suelo al bajar). El port: `Jugador::trepar` (jugador.rs) con `Eje::leer`; los ejes se comparan
//   en `t9_jugador.rs` (`CtlDigitalUpdate`) y la subida paso a paso en `t9_level2p.rs`.
// - `CreateCamerasAndPlayers` (load_scene.c:449) y `Player_Create` (player.c:1836): crean los objetos de las dos
//   cámaras y de los jugadores (sus handles, su `ctl` en el montón). El port crea los jugadores en
//   `game::partida::crear` (`Mundo::add_jugador`); lo que les pone `Player_Init` se compara en `t9_level2p.rs`
//   (`player_init`) y lo de `inl_SetupPlayer` en [`inl_setup_player`].
// - `Level_InitSystems` (main_loop.c:93), `InitLevel` (main_loop.c:553), `MainLoop` (main_loop.c:139), `Level_Run`
//   (main_loop.c:881) y `level2p_entry` (main_loop.c:943): el arranque y el bucle del nivel (cargar, iniciar los
//   sistemas, un paso por vuelta); no devuelven nada que comparar y una llamada es toda la partida. El port:
//   `game::nivel::cargar_con`, `game::partida::crear` y `Mundo::paso`; lo que dejan se compara en `t9_level2p.rs` (la
//   traza paso a paso) y aquí la carga ([`load_extra_obj_defs`], [`obj_def_init_from_tsp`],
//   [`compartment_load_now`]).
// - `Pause_Update` (main_loop.c:703): el menú de pausa; su única llamada guardada es la que lo abre y solo cambia
//   globales del menú. En el port es de la aplicación (`app::pausa`), fuera de la simulación.
