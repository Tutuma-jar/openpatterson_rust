//! Tanda T6 (M05): los guiones (`script.c`, `event.c`), los volúmenes (`trigger.c`), las entidades (`spawn.c`) y la
//! escena (`scene.c`) del port frente a los vectores del nativo del decomp (`tools/nativo --vectores`).
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t6`, una
//! subcarpeta por grabación con los `<función>.txt` y `entidades.txt`; su `LEEME.md` dice cómo se hacen). Sin la
//! variable o sin el disco (`OPENPATTERSON_DISC`), las pruebas se saltan con un aviso.
//!
//! Cada prueba llama a la función del port que usa el juego con los datos del nativo antes de la llamada y compara
//! lo que devuelve o deja con lo del nativo después; la de los eventos de guion corre la grabación entera en el
//! port y compara los eventos que corren sus guiones con los `Script_Run` del nativo.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use oraculo::vectores::{Llamada, Valor, Vectores};

// ---------------------------------------------------------------------------------------------------------
// Vectores, disco y niveles.

/// Las corridas con vectores de `nombre` (el archivo `nombre.txt`): el nombre de la carpeta (la grabación) y la
/// carpeta.
fn vectores(nombre: &str) -> Vec<(String, PathBuf)> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    if std::env::var_os("OPENPATTERSON_DISC").is_none() {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&raiz)
        .map(|r| r.filter_map(|e| Some(e.ok()?.path())).collect())
        .unwrap_or_default();
    dirs.sort();
    for d in dirs {
        if d.join(format!("{nombre}.txt")).is_file() {
            out.push((d.file_name().unwrap().to_string_lossy().into_owned(), d));
        }
    }
    if out.is_empty() {
        eprintln!("prueba saltada: no hay vectores de {nombre}");
    }
    out
}

fn leer(dir: &Path, nombre: &str) -> Vectores {
    Vectores::de_carpeta(dir, nombre).unwrap()
}

/// La tabla de `ratan2` del disco, una vez por proceso.
fn libgte() {
    static HECHO: OnceLock<()> = OnceLock::new();
    HECHO.get_or_init(|| {
        let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
        let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
        game::nivel::instalar_libgte(&mut d).expect("tabla de ratan2");
    });
}

/// El escenario de una corrida (`1_1`, `arma_fija_9_4`, `level2p_12_1`: los dos últimos números), como lo monta el
/// juego, una vez por proceso.
fn escenario(corrida: &str) -> Arc<sim::escenario::Escenario> {
    static NIVELES: OnceLock<Mutex<HashMap<String, Arc<sim::escenario::Escenario>>>> =
        OnceLock::new();
    let partes: Vec<&str> = corrida.split('_').collect();
    let id = partes[partes.len().saturating_sub(2)..].join("_");
    let m = NIVELES.get_or_init(Default::default);
    if let Some(n) = m.lock().unwrap().get(&id) {
        return n.clone();
    }
    libgte();
    let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let n = game::nivel::cargar(&mut d, &id).expect("cargar el nivel");
    let esc = Arc::new(game::escenario::escenario(&n));
    m.lock().unwrap().insert(id, esc.clone());
    esc
}

/// La grabación de una corrida (`1_1` → `grabaciones/oraculo/nivel_1_1.opgrab`).
fn grabacion(corrida: &str) -> PathBuf {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let nombre = if corrida.as_bytes()[0].is_ascii_digit() {
        format!("nivel_{corrida}")
    } else {
        corrida.to_string()
    };
    raiz.join(format!("{nombre}.opgrab"))
}

// ---------------------------------------------------------------------------------------------------------
// Lectura de las llamadas.

/// La cuenta de una prueba: comparadas, saltadas por motivo y fallos.
#[derive(Default)]
struct Cuenta {
    hechas: usize,
    saltadas: BTreeMap<&'static str, usize>,
    fallos: Vec<String>,
}

impl Cuenta {
    fn saltar(&mut self, motivo: &'static str) {
        *self.saltadas.entry(motivo).or_default() += 1;
    }

    fn cerrar(self, nombre: &str, hay: bool) {
        eprintln!(
            "{nombre}: {} llamadas comparadas; saltadas {:?}",
            self.hechas, self.saltadas
        );
        let n = std::env::var("ORACULO_FALLOS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(10);
        for f in self.fallos.iter().take(n) {
            eprintln!("  {f}");
        }
        assert!(
            self.fallos.is_empty(),
            "{nombre}: {} de {} llamadas distintas",
            self.fallos.len(),
            self.hechas
        );
        if hay {
            assert!(self.hechas > 0, "{nombre}: ninguna llamada comparada");
        }
    }
}

fn num(v: &Valor) -> i64 {
    v.numero()
        .unwrap_or_else(|| panic!("se esperaba un número: {v:?}"))
}

fn arg(l: &Llamada, n: &str) -> i64 {
    num(&l
        .arg(n)
        .unwrap_or_else(|| panic!("falta el argumento {n}"))
        .valor)
}

/// La dirección de un puntero del nativo (`ram:8016CA6C`; 0 el nulo).
fn dir(v: &Valor) -> u32 {
    match v {
        Valor::Numero(n) => *n as u32,
        Valor::Puntero(p) => p
            .strip_prefix("ram:")
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .unwrap_or_else(|| panic!("puntero sin dirección: {p}")),
        Valor::Funcion(f) => panic!("se esperaba un puntero: &{f}"),
    }
}

/// Las entidades de una corrida del nativo: de la dirección de la definición (`EntityDef`) de cada una a su índice
/// (`entidades.txt`, sacado de la traza: `ent[i].def`) y la dirección de `entityList` (la de `ent[0]`), que sale de
/// la primera llamada con un `Entity *` y su `def`.
struct Entidades {
    por_def: HashMap<u32, u16>,
    base: Option<u32>,
}

impl Entidades {
    fn de(dir_corrida: &Path) -> Self {
        let t = std::fs::read_to_string(dir_corrida.join("entidades.txt")).expect("entidades.txt");
        let por_def = t
            .lines()
            .filter_map(|l| {
                let (i, d) = l.split_once(' ')?;
                Some((u32::from_str_radix(d, 16).ok()?, i.parse().ok()?))
            })
            .collect();
        Self {
            por_def,
            base: None,
        }
    }

    /// Aprende la base con un `Entity *` (`arg`) de `l` y su `*arg.def`.
    fn aprender(&mut self, l: &Llamada, a: &str) {
        if self.base.is_some() {
            return;
        }
        let (Some(e), Some(d)) = (l.arg(a), l.antes.get(&format!("{a}.def"))) else {
            return;
        };
        let e = dir(&e.valor);
        if e == 0 {
            return;
        }
        if let Some(&i) = self.por_def.get(&dir(d)) {
            self.base = Some(e - 8 * u32::from(i));
        }
    }

    /// El índice de la entidad en la dirección `e` (0: ninguna).
    fn indice(&self, e: u32) -> Option<u16> {
        if e == 0 {
            return None;
        }
        let b = self.base.expect("sin la base de entityList");
        assert!(e >= b && (e - b) % 8 == 0, "no es una entidad: {e:08X}");
        Some(((e - b) / 8) as u16)
    }
}

// ---------------------------------------------------------------------------------------------------------
// Eventos de los guiones (`Script_Run`).

/// Un evento que corrió un guion, en los dos lados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Evento {
    paso: u32,
    msg: i32,
    obj: Option<sim::guion::Ident>,
    ent: Option<u16>,
    envia_obj: Option<sim::guion::Ident>,
    envia_ent: Option<u16>,
    otro: Option<sim::guion::Ident>,
}

impl Evento {
    /// Lo que se compara (todo salvo el paso).
    fn clave(&self) -> impl PartialEq + std::fmt::Debug {
        (
            self.msg,
            self.obj,
            self.ent,
            self.envia_obj,
            self.envia_ent,
            self.otro,
        )
    }
}

/// Los eventos del nativo de una corrida, directos y de la cola, en su orden (`Script_Run`), con los objetos como
/// los ve el port: los jugadores por su orden de creación (`SpawnEntity` desde `CreateCameraAndPlayer`) y los
/// demás por su entidad (`Obj_PlaceAtEntity`, que coloca todo objeto que nace de una entidad).
fn eventos_nativo(dir_corrida: &Path) -> (Vec<Evento>, Vec<Evento>) {
    use sim::guion::Ident;
    let mut ents = Entidades::de(dir_corrida);
    let mut quien: HashMap<u32, Ident> = HashMap::new();
    let mut jugadores = 0;
    for l in &leer(dir_corrida, "SpawnEntity").llamadas {
        ents.aprender(l, "ent");
        if l.desde
            .as_deref()
            .is_some_and(|d| d.starts_with("CreateCamera"))
        {
            let h = num(&l.antes["vuelve.handle"]) as u32;
            quien.insert(h, Ident::Jugador(jugadores));
            jugadores += 1;
        }
    }
    for l in &leer(dir_corrida, "Obj_PlaceAtEntity").llamadas {
        ents.aprender(l, "ent");
        // El handle del objeto, de sus campos: un objeto que aún no está en la lista no tiene nombre.
        let h = num(&l.antes["p.handle"]) as u32;
        if let Some(e) = ents.indice(dir(&l.arg("ent").unwrap().valor)) {
            quien.entry(h).or_insert(Ident::Entidad(e));
        }
    }
    let ident = |h: i64| -> Option<Ident> {
        let h = h as u32;
        (h != 0).then(|| {
            quien
                .get(&h)
                .copied()
                .unwrap_or(Ident::Objeto(sim::entidad::Handle {
                    indice: (h & 0xFFFF) as u16,
                    generacion: (h >> 16) as u16,
                }))
        })
    };
    // Los mensajes directos, en el orden en que se mandan (`Msg_SendMessageDirectly`): su `MsgEvent` no lleva el
    // número del mensaje (`event.msg` queda a 0), así que cada directo de `Script_Run` toma el del primer envío
    // pendiente a su mismo objeto o entidad; los envíos a quien no tiene manejador no corren nada y se saltan.
    let mut envios = leer(dir_corrida, "Msg_SendMessageDirectly").llamadas;
    envios.sort_by_key(|l| l.n);
    let envios: Vec<(u32, u32, u32, i32)> = envios
        .iter()
        .map(|l| {
            let h = l.antes.get("obj.handle").map_or(0, |v| num(v) as u32);
            let e = dir(&l.arg("ent").unwrap().valor);
            (l.paso, h, e, num(&l.arg("msg").unwrap().valor) as i32)
        })
        .collect();
    let mut siguiente = 0;
    let (mut directos, mut cola) = (Vec::new(), Vec::new());
    // En el orden en que se entra (el número de llamada): el archivo va en el de vuelta, y un `MSG_INIT` que manda
    // un guion al crear un objeto vuelve antes que el guion que lo crea.
    let mut llamadas = leer(dir_corrida, "Script_Run").llamadas;
    llamadas.sort_by_key(|l| l.n);
    for l in &llamadas {
        let c = l.campos_antes("event");
        let g = |k: &str| c.get(k).unwrap();
        let ev = Evento {
            paso: l.paso,
            msg: g("msg") as i32,
            obj: ident(g("hObj")),
            ent: ents.indice(dir(&l.antes["event.pTrig"])),
            envia_obj: ident(g("hSender")),
            envia_ent: ents.indice(dir(&l.antes["event.senderTrig"])),
            otro: ident(g("hOther")),
        };
        match l.desde.as_deref() {
            Some("Msg_SendMessageDirectly") => {
                let h = g("hObj") as u32;
                let e = dir(&l.antes["event.pTrig"]);
                let k = envios[siguiente..]
                    .iter()
                    .position(|&(p, eh, ee, _)| {
                        p == l.paso && if h != 0 { eh == h } else { ee == e }
                    })
                    .map(|k| siguiente + k)
                    .unwrap_or_else(|| {
                        panic!("directo sin envío: llamada {} paso {}", l.n, l.paso)
                    });
                siguiente = k + 1;
                directos.push(Evento {
                    msg: envios[k].3,
                    ..ev
                });
            }
            _ => cola.push(ev),
        }
    }
    // `InitNewLife` borra los objetos (`Obj_Delete`) antes de vaciar los mensajes (`MsgSys_Shutdown`), así que el
    // guion de cada uno corre su `MSG_REMOVED`; lo que mandan (mensajes a la cola, registros) se pierde, y el port no
    // los corre (declarado «La vida nueva no manda `MSG_REMOVED`»). Fuera los `MSG_REMOVED` seguidos que van justo
    // antes del `MSG_INIT` del jugador de una vida nueva (paso > 0), en su mismo paso.
    let mut k = 0;
    while k < directos.len() {
        let e = directos[k];
        if e.paso > 0 && e.msg == 0 && matches!(e.obj, Some(Ident::Jugador(_))) {
            let mut i = k;
            while i > 0 && directos[i - 1].paso == e.paso && directos[i - 1].msg == 0x1A {
                i -= 1;
            }
            directos.drain(i..k);
            k = i;
        }
        k += 1;
    }
    (directos, cola)
}

/// Reproduce en el port la grabación de una corrida (como `oraculo::correr::port`: [`game::partida::seguir`] tras
/// cada paso) con la [`sim::guion::Guiones::bitacora`] puesta, y llama a `cada` al crear el mundo, tras cada paso
/// y tras cada `seguir` (`true` en los que cierran un paso).
fn correr_port(
    corrida: &str,
    mut cada: impl FnMut(&mut sim::Mundo, &sim::escenario::Escenario, bool),
) {
    libgte();
    let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut disco = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let g = sim::Grabacion::from_bytes(&std::fs::read(grabacion(corrida)).expect("la grabación"))
        .expect("leer la grabación");
    let o = &g.arranque.partida;
    sim::guion::con_bitacora(true);
    let mut nivel = game::nivel::cargar_con(&mut disco, &g.arranque.nivel, o.armas, o.personajes)
        .expect("cargar el nivel");
    let mut mundo = game::partida::crear(&nivel, &g.arranque);
    let mut esc = game::escenario::escenario(&nivel);
    cada(&mut mundo, &esc, false);
    for c in &g.comandos {
        mundo.paso(&esc, c);
        cada(&mut mundo, &esc, false);
        game::partida::seguir(&mut disco, &g.arranque, &mut nivel, &mut esc, &mut mundo)
            .expect("seguir");
        cada(&mut mundo, &esc, true);
    }
    sim::guion::con_bitacora(false);
}

/// Los eventos del port al reproducir la grabación de una corrida, directos y de la cola, de la
/// [`sim::guion::Guiones::bitacora`].
fn eventos_port(corrida: &str) -> (Vec<Evento>, Vec<Evento>) {
    let (mut directos, mut cola) = (Vec::new(), Vec::new());
    correr_port(corrida, |m, _, _| {
        for c in m.guiones.bitacora.iter_mut().flat_map(std::mem::take) {
            let ev = Evento {
                paso: c.paso,
                msg: c.msg,
                obj: c.obj,
                ent: c.ent,
                envia_obj: c.envia_obj,
                envia_ent: c.envia_ent,
                otro: c.otro,
            };
            if c.directo {
                directos.push(ev);
            } else {
                cola.push(ev);
            }
        }
    });
    (directos, cola)
}

/// Hasta dónde se comparan los eventos de una corrida: los del nativo antes del paso `hasta`, porque desde ahí el
/// mundo ya no es el mismo por algo de fuera de los guiones (`motivo`); con `vida`, el jugador muere en los dos lados
/// pero en pasos distintos: el paso del evento de su vida nueva (el objeto que se crea al acabar la cámara de la
/// muerte) en el nativo y en el port; desde ese paso el del port se corre en la diferencia.
struct Corte {
    corrida: &'static str,
    hasta: u32,
    vida: Option<(u32, u32)>,
    #[allow(dead_code)]
    motivo: &'static str,
}

/// Las corridas que no se comparan enteras. El resto, sí.
const CORTES: &[Corte] = &[
    Corte {
        corrida: "1_3",
        hasta: 420,
        vida: None,
        motivo: "MSG_OFFSCREEN: el nativo borra fuera de la vista las cajas 0x1778 (Obj_TickOffscreen); declarado \
                 «Nada se borra fuera de la vista»",
    },
    Corte {
        corrida: "4_1",
        hasta: 1718,
        vida: None,
        motivo: "el jugador muere en el nativo y no en el port: su salud difiere desde el paso 404 (combate)",
    },
    Corte {
        corrida: "4_2",
        hasta: 1576,
        vida: None,
        motivo: "MSG_HURT al objeto de la entidad 83, que solo en el port toca la bala del jugador: su camino \
                 difiere desde el paso 9",
    },
    Corte {
        corrida: "4_3",
        hasta: 790,
        vida: Some((789, 780)),
        motivo: "el jugador vuelve a la vida (el evento de su objeto nuevo) en el paso 789 en el nativo y en el 780 en \
                 el port: su salud difiere desde el 284 y llega a 0 en el 678 y en el 669, y la cámara de la muerte dura \
                 lo mismo en los dos (111 pasos); tras la vida nueva, el mundo ya es otro",
    },
    Corte {
        corrida: "5_1",
        hasta: 448,
        vida: None,
        motivo: "MSG_HURT al objeto de la entidad 48: la bala del jugador da en un soldado en el nativo y en el objeto \
                 en el port; el jugador va por otro sitio desde el paso 3",
    },
    Corte {
        corrida: "5_3",
        hasta: 1181,
        vida: Some((1180, 386)),
        motivo: "el jugador vuelve a la vida en el paso 1180 en el nativo y en el 386 en el port (su salud difiere \
                 desde el 80)",
    },
    Corte {
        corrida: "5_4",
        hasta: 908,
        vida: Some((907, 654)),
        motivo: "el jugador vuelve a la vida en el paso 907 en el nativo y en el 654 en el port (su salud difiere desde \
                 el 108 y llega a 0 en el 735 y en el 543)",
    },
    Corte {
        corrida: "7_1",
        hasta: 517,
        vida: None,
        motivo: "el jugador va por otro sitio desde el paso 134 (la mira encuentra al soldado un paso antes que en el \
                 nativo: su recta sale de la vista de la cámara, que el port no tiene exacta) y entra en el volumen de \
                 las entidades 21 y 22 en el paso 519, no en el 517; después muere en el 858 en el nativo",
    },
    Corte {
        corrida: "7_2",
        hasta: 1508,
        vida: None,
        motivo: "el jugador muere en el nativo y no en el port: su salud difiere desde el paso 114 (combate)",
    },
    Corte {
        corrida: "9_2",
        hasta: 427,
        vida: Some((426, 719)),
        motivo: "el jugador vuelve a la vida en el paso 426 en el nativo y en el 719 en el port: su salud difiere desde \
                 el 51 y llega a 0 en el 315 y en el 608, y la cámara de la muerte dura lo mismo en los dos (111 pasos)",
    },
    Corte {
        corrida: "arma_fija_9_4",
        hasta: 135,
        vida: None,
        motivo: "las entidades 11 y 12 esperan en la cola del nativo (5 soldados vivos como mucho, SpawnQueue_Push) y \
                 el port las crea; declarado «Sin límite de soldados vivos»",
    },
];

/// Cuántos pasos puede ir el port por delante del nativo (o por detrás, si es negativo) en un evento directo: el
/// nativo crea las entidades con la cola (`SpawnQueue_Step` en `Frame_IdleStep`); declarado «Nada depende del
/// tiempo de CPU».
const HOLGURA_DIRECTOS: (i64, i64) = (0, 2);

/// Lo mismo en los de la cola: el nativo corre un mensaje por cada paso libre (`MsgSys_ProcessNextMessage` en
/// `Frame_IdleStep`), así que una ráfaga de cinco acaba cuatro pasos después; y el port los corre en el paso
/// siguiente al que los manda el reloj de los guiones, que en el nativo puede caer antes de la cola del mismo
/// fotograma (un paso).
const HOLGURA_COLA: (i64, i64) = (-1, 4);

/// Compara dos listas de eventos en su orden: lo que llevan y el paso, con la holgura y la diferencia de la vida
/// nueva del corte. Devuelve cuántos cuadran y la primera diferencia.
fn comparar_eventos(
    nat: &[Evento],
    port: &[Evento],
    corte: Option<&Corte>,
    holgura: (i64, i64),
) -> (usize, Option<String>) {
    let hasta = corte.map_or(u32::MAX, |c| c.hasta);
    let esperado = |p: u32| match corte.and_then(|c| c.vida) {
        Some((n, q)) if p >= n => i64::from(p) + i64::from(q) - i64::from(n),
        _ => i64::from(p),
    };
    let hasta_port = if hasta == u32::MAX {
        i64::MAX
    } else {
        esperado(hasta)
    };
    let nat: Vec<&Evento> = nat.iter().filter(|e| e.paso < hasta).collect();
    let port: Vec<&Evento> = port
        .iter()
        .filter(|e| i64::from(e.paso) < hasta_port)
        .collect();
    let n = nat.len().min(port.len());
    for k in 0..n {
        let (a, b) = (nat[k], port[k]);
        let d = esperado(a.paso) - i64::from(b.paso);
        if a.clave() != b.clave() || !(holgura.0..=holgura.1).contains(&d) {
            return (
                k,
                Some(format!(
                    "evento {k}: nativo paso {} {:?}, port paso {} {:?}",
                    a.paso,
                    a.clave(),
                    b.paso,
                    b.clave()
                )),
            );
        }
    }
    if nat.len() != port.len() {
        let (quien, ev) = if nat.len() > n {
            ("nativo", nat[n])
        } else {
            ("port", port[n])
        };
        return (
            n,
            Some(format!(
                "evento {n}: solo en el {quien}, paso {} {:?}",
                ev.paso,
                ev.clave()
            )),
        );
    }
    (n, None)
}

/// Los eventos que corren los guiones (`Script_Run`, `Msg_SendMessageDirectly`, `MsgSys_ProcessNextMessage`,
/// `SendMessage`, `QueueMessage`, `MsgEvent_HasReceiver`, los disparadores y la creación de entidades): en cada
/// grabación, la lista de los directos y la de los de la cola, en su orden, frente a las del nativo.
#[test]
fn guiones_eventos() {
    let corridas = vectores("Script_Run");
    let mut fallos = Vec::new();
    for (corrida, d) in &corridas {
        let (nd, nc) = eventos_nativo(d);
        let (pd, pc) = eventos_port(corrida);
        // `ORACULO_EVENTOS`: una carpeta donde escribir las cuatro listas (para mirarlas con un diff).
        if let Some(dir) = std::env::var_os("ORACULO_EVENTOS") {
            let dir = Path::new(&dir);
            for (nombre, l) in [("nd", &nd), ("nc", &nc), ("pd", &pd), ("pc", &pc)] {
                let t: String = l
                    .iter()
                    .map(|e| format!("{} {:?}\n", e.paso, e.clave()))
                    .collect();
                std::fs::write(dir.join(format!("{corrida}.{nombre}.txt")), t).unwrap();
            }
        }
        let corte = CORTES.iter().find(|c| c.corrida == corrida.as_str());
        let (kd, fd) = comparar_eventos(&nd, &pd, corte, HOLGURA_DIRECTOS);
        let (kc, fc) = comparar_eventos(&nc, &pc, corte, HOLGURA_COLA);
        eprintln!(
            "{corrida}: directos {kd} de {} (port {}); cola {kc} de {} (port {})",
            nd.len(),
            pd.len(),
            nc.len(),
            pc.len()
        );
        for f in [fd, fc].into_iter().flatten() {
            eprintln!("  {f}");
            fallos.push(format!("{corrida}: {f}"));
        }
    }
    assert!(fallos.is_empty(), "{} diferencias", fallos.len());
}

// ---------------------------------------------------------------------------------------------------------
// El estado de los guiones paso a paso.

/// Los cambios de cada campo: (paso, valor), el primero con el valor de partida.
type Historia = BTreeMap<String, Vec<(u32, i64)>>;

fn apuntar(h: &mut Historia, campo: String, paso: u32, v: i64) {
    let l = h.entry(campo).or_default();
    if l.last().is_none_or(|&(_, x)| x != v) {
        l.push((paso, v));
    }
}

/// El estado de los guiones del nativo, de su traza (`estado_guiones.txt`: los campos que cambian en cada paso).
fn estado_nativo(dir: &Path) -> Historia {
    let mut h = Historia::new();
    let mut paso = 0;
    let t = std::fs::read_to_string(dir.join("estado_guiones.txt")).expect("estado_guiones.txt");
    for l in t.lines() {
        if let Some(p) = l.strip_prefix("@ ") {
            paso = p.parse().unwrap();
        } else if let Some((c, v)) = l.split_once('=') {
            apuntar(&mut h, c.to_string(), paso, v.parse().unwrap());
        }
    }
    h
}

/// Los mismos campos del port, con los nombres del nativo:
///
/// - `ent[i].flags`: `ENT_SPAWNED` (1) si la entidad tiene su objeto creado (`Guiones::creadas`) y `ENT_DEAD` (2)
///   si se borró muerto (`Mundo::muertas`);
/// - `g.g_ObjectiveCount` y los diez `g.g_ObjectiveDone[k]`: los de detrás de los objetivos que hay valen 0 en el
///   original mientras ningún guion quite objetivos (`Objective_Remove` no corre en ninguna grabación);
/// - `g.g_bPrimaryObjectivesComplete`, `g.g_ScriptTextY` (el port guarda 0 hasta el primer texto) y
///   `g.g_AlarmPoint`;
/// - de `g.g_LevelFlags`, `LVL_WON | LVL_QUIT` (el resto es del jugador: `LVL_RESPAWN`).
fn estado_port(m: &sim::Mundo, h: &mut Historia) {
    let g = &m.guiones;
    let p = m.paso;
    for (i, &c) in g.creadas.iter().enumerate() {
        let dead = m.muertas.contains(&(i as u16));
        apuntar(
            h,
            format!("ent[{i}].flags"),
            p,
            i64::from(c) | (i64::from(dead) << 1),
        );
    }
    apuntar(h, "g.g_ObjectiveCount".into(), p, g.objetivos.len() as i64);
    for k in 0..10 {
        let hecho = g.objetivos.get(k).is_some_and(|o| o.hecho);
        apuntar(h, format!("g.g_ObjectiveDone[{k}]"), p, i64::from(hecho));
    }
    apuntar(
        h,
        "g.g_bPrimaryObjectivesComplete".into(),
        p,
        i64::from(g.primarios),
    );
    let y = if g.texto_y == 0 { 0x78 } else { g.texto_y };
    apuntar(h, "g.g_ScriptTextY".into(), p, i64::from(y));
    apuntar(h, "g.g_AlarmPoint".into(), p, i64::from(m.alarma));
    apuntar(
        h,
        "g.g_LevelFlags".into(),
        p,
        if g.ganado { 0x24 } else { 0 },
    );
}

/// Los campos que no se comparan: `g_TextCount` cuenta todos los textos de la pantalla (el marcador, los avisos de
/// los recogibles), no solo los de los guiones; `g_SpawnQueueCount` es la cola de creación del original, que el
/// port no tiene (declarado «Sin límite de soldados vivos»). Tampoco las banderas de las entidades de las escaleras
/// de mano, que en el original crean su objeto al entrar el jugador (`Entity_OnPlayerEnter`, `Ladder_Create`) y aquí
/// no (declarado «Escaleras de mano sin el sistema de volúmenes»).
const SIN_COMPARAR: &[&str] = &["g.g_TextCount", "g.g_SpawnQueueCount"];

/// `EntityDef.type` de una escalera de mano (`ETYPE_LADDER`).
const TIPO_ESCALERA: u32 = 0x3011_B913;

/// El valor de un campo antes de que corra ningún guion.
fn antes_de_los_guiones(campo: &str) -> i64 {
    match campo {
        "g.g_ScriptTextY" => 0x78,
        "g.g_AlarmPoint" => -1,
        _ => 0,
    }
}

/// Campos de una corrida que no se comparan, con su motivo.
const EXCEPCIONES_ESTADO: &[(&str, &str, &str)] = &[
    ("1_1", "ent[104].flags", GIRA),
    ("apuntar_1_1", "ent[104].flags", GIRA),
    ("apuntar_stick_1_1", "ent[104].flags", GIRA),
    ("4_1", "ent[145].flags", COMBATE),
    ("4_1", "ent[146].flags", COMBATE),
    ("4_2", "ent[18].flags", COMBATE),
    ("4_2", "ent[20].flags", COMBATE),
    ("4_2", "ent[21].flags", COMBATE),
    ("5_3", "ent[12].flags", COMBATE),
    ("5_3", "ent[13].flags", COMBATE),
    ("7_1", "ent[19].flags", COMBATE),
];

const GIRA: &str = "el objeto que gira (1771) se borra 4 pasos más tarde en el port: su espera sale de rand() \
                    (AnimCmd_RandomVar), y el rand() del port va por detrás desde la carga (declarado «Dos \
                    generadores aleatorios»)";

const COMBATE: &str = "un soldado muere (ENT_DEAD) en otro paso o solo en un lado: lo mata el jugador, que ya no \
                       está donde en el nativo (su posición difiere desde antes; ver los .estado)";

/// El estado de los guiones paso a paso (`estado_guiones.txt`) frente al del port: para cada campo, la lista de sus
/// cambios, con el paso (con la holgura de la cola y la vida nueva del corte de los eventos) y antes del corte.
#[test]
fn guiones_estado() {
    let corridas = vectores("estado_guiones");
    let mut fallos = Vec::new();
    for (corrida, d) in &corridas {
        let nat = estado_nativo(d);
        let mut port = Historia::new();
        let mut escaleras = Vec::new();
        correr_port(corrida, |m, esc, fin| {
            if fin {
                estado_port(m, &mut port);
            }
            m.guiones.bitacora.iter_mut().for_each(Vec::clear);
            if escaleras.is_empty() {
                escaleras = (esc.guion.entidades.iter().enumerate())
                    .filter(|(_, e)| e.tipo == TIPO_ESCALERA)
                    .map(|(i, _)| format!("ent[{i}].flags"))
                    .collect();
            }
        });
        // Hasta el corte de los eventos o, si el jugador muere en pasos distintos, hasta antes de su muerte: el
        // nativo apunta el estado de la vida nueva en el paso siguiente a sus eventos, y el port en el mismo.
        let corte = CORTES.iter().find(|c| c.corrida == corrida.as_str());
        let hasta = corte.map_or(u32::MAX, |c| c.vida.map_or(c.hasta, |v| v.0));
        let hasta_port = corte.map_or(i64::MAX, |c| i64::from(c.vida.map_or(c.hasta, |v| v.1)));
        let esperado = i64::from;
        let mut campos = 0;
        let mut cambios = 0;
        for (campo, n) in &nat {
            if SIN_COMPARAR.contains(&campo.as_str())
                || escaleras.contains(campo)
                || EXCEPCIONES_ESTADO
                    .iter()
                    .any(|e| e.0 == corrida.as_str() && e.1 == campo.as_str())
            {
                continue;
            }
            // Los dos empiezan con el valor de antes de los guiones (en el paso 0): el port crea en el mismo paso lo
            // que el nativo crea con su cola unos pasos después.
            let antes = antes_de_los_guiones(campo);
            // `LVL_RESPAWN` y las demás banderas del jugador fuera (ver `estado_port`).
            let n: Vec<(u32, i64)> = n
                .iter()
                .filter(|&&(p, _)| p < hasta)
                .map(|&(p, v)| {
                    (
                        p,
                        if campo == "g.g_LevelFlags" {
                            v & 0x24
                        } else {
                            v
                        },
                    )
                })
                .collect();
            let mut n2: Vec<(u32, i64)> = vec![(0, antes)];
            for x in n {
                if n2.last().is_none_or(|y| y.1 != x.1) {
                    n2.push(x);
                }
            }
            let mut q: Vec<(u32, i64)> = vec![(0, antes)];
            for &x in port.get(campo).into_iter().flatten() {
                if i64::from(x.0) < hasta_port && q.last().is_none_or(|y| y.1 != x.1) {
                    q.push(x);
                }
            }
            campos += 1;
            cambios += n2.len();
            let mal = n2.len() != q.len()
                || n2.iter().zip(&q).enumerate().any(|(k, (a, b))| {
                    let d = esperado(a.0) - i64::from(b.0);
                    a.1 != b.1 || (k > 0 && !(HOLGURA_COLA.0..=HOLGURA_COLA.1).contains(&d))
                });
            if mal {
                let f = format!("{corrida}: {campo}: nativo {n2:?}, port {q:?}");
                eprintln!("  {f}");
                fallos.push(f);
            }
        }
        eprintln!("{corrida}: {campos} campos, {cambios} valores");
    }
    assert!(fallos.is_empty(), "{} campos distintos", fallos.len());
}

// ---------------------------------------------------------------------------------------------------------
// Etiquetas y volúmenes de las entidades.

/// La dirección de `ram:XXXXXXXX` dentro del nombre de una línea `mem`.
fn ram(nombre: &str) -> Option<u32> {
    let i = nombre.find("ram:")?;
    u32::from_str_radix(nombre.get(i + 4..i + 12)?, 16).ok()
}

/// `Entity_ShareTag` frente a `sim::guion::comparten_etiqueta` (la de los filtros 5 de `SendMessage`), con las
/// entidades de las dos partes (las de sus objetos si se dan, `obj->entity`).
#[test]
fn entity_share_tag() {
    let corridas = vectores("Entity_ShareTag");
    let mut c = Cuenta::default();
    for (corrida, d) in &corridas {
        let esc = escenario(corrida);
        let mut ents = Entidades::de(d);
        for l in &leer(d, "Entity_ShareTag").llamadas {
            ents.aprender(l, "ent");
            ents.aprender(l, "ent2");
        }
        // Si todas las llamadas llevan objetos, la base de la lista sale de las de los volúmenes.
        for f in ["Trigger_Contains", "Obj_PlaceAtEntity", "SpawnEntity"] {
            if d.join(format!("{f}.txt")).is_file() {
                for l in &leer(d, f).llamadas {
                    ents.aprender(l, "ent");
                }
            }
        }
        for l in &leer(d, "Entity_ShareTag").llamadas {
            let de = |o: &str, e: &str| -> Option<u16> {
                if !matches!(l.arg(o).unwrap().valor, Valor::Numero(0)) {
                    return ents.indice(dir(&l.antes[&format!("{o}.entity")]));
                }
                ents.indice(dir(&l.arg(e).unwrap().valor))
            };
            let (a, b) = (de("obj", "ent"), de("other", "ent2"));
            let (Some(a), Some(b)) = (a, b) else {
                c.saltar("una de las dos sin entidad (el original leería de 0)");
                continue;
            };
            let ea = &esc.guion.entidades[usize::from(a)];
            let eb = &esc.guion.entidades[usize::from(b)];
            let r = sim::guion::comparten_etiqueta(ea, eb, arg(l, "filterArg") as i32);
            c.hechas += 1;
            let v = num(l.vuelve.as_ref().unwrap());
            if i64::from(r) != v {
                c.fallos
                    .push(format!("{corrida} llamada {}: nativo {v} port {r}", l.n));
            }
        }
    }
    c.cerrar("Entity_ShareTag", !corridas.is_empty());
}

/// La posición (`SVECTOR`) de los primeros bytes de un puntero.
fn svector(l: &Llamada, a: &str) -> [i32; 3] {
    let b = &l.bytes[a];
    let h = |k: usize| i32::from(i16::from_le_bytes([b[2 * k], b[2 * k + 1]]));
    [h(0), h(1), h(2)]
}

/// `Trigger_Contains` frente a `sim::guion::contiene` (la de `disparadores`, `Obj_FindTriggers`), con el punto y la
/// entidad de la llamada. El radio siempre es 0 (`Obj_FindTriggers` no da otro).
#[test]
fn trigger_contains() {
    let corridas = vectores("Trigger_Contains");
    let mut c = Cuenta::default();
    for (corrida, d) in &corridas {
        let esc = escenario(corrida);
        let mut ents = Entidades::de(d);
        let v = leer(d, "Trigger_Contains");
        for l in &v.llamadas {
            ents.aprender(l, "ent");
        }
        for l in &v.llamadas {
            assert_eq!(arg(l, "radius"), 0, "{corrida} llamada {}: radio", l.n);
            let e = ents.indice(dir(&l.arg("ent").unwrap().valor)).unwrap();
            let r = sim::guion::contiene(&esc.guion.entidades[usize::from(e)], svector(l, "pos"));
            c.hechas += 1;
            let n = num(l.vuelve.as_ref().unwrap());
            if i64::from(r) != n {
                c.fallos
                    .push(format!("{corrida} llamada {}: nativo {n} port {r}", l.n));
            }
        }
    }
    c.cerrar("Trigger_Contains", !corridas.is_empty());
}

/// `Trigger_InCylinder` frente a `sim::guion::contiene` con un volumen de cilindro de ese centro y esas medidas
/// (`Trigger_Contains` le pasa `def->pos` y los tres tamaños).
#[test]
fn trigger_in_cylinder() {
    let corridas = vectores("Trigger_InCylinder");
    let mut c = Cuenta::default();
    for (corrida, d) in &corridas {
        for l in &leer(d, "Trigger_InCylinder").llamadas {
            let centro = svector(l, "center");
            let e = sim::guion::DefEntidad {
                forma: 1,
                pos: centro.map(|x| x as i16),
                tam: ["sizeX", "sizeY", "sizeZ"].map(|k| arg(l, k) as i16),
                ..Default::default()
            };
            let r = sim::guion::contiene(&e, svector(l, "pos"));
            c.hechas += 1;
            let n = num(l.vuelve.as_ref().unwrap());
            if i64::from(r) != n {
                c.fallos
                    .push(format!("{corrida} llamada {}: nativo {n} port {r}", l.n));
            }
        }
    }
    c.cerrar("Trigger_InCylinder", !corridas.is_empty());
}

/// `Trigger_InBox` frente a `sim::guion::contiene` con la entidad de la llamada (su caja girada).
#[test]
fn trigger_in_box() {
    let corridas = vectores("Trigger_InBox");
    let mut c = Cuenta::default();
    for (corrida, d) in &corridas {
        libgte();
        let esc = escenario(corrida);
        let mut ents = Entidades::de(d);
        let v = leer(d, "Trigger_InBox");
        for l in &v.llamadas {
            ents.aprender(l, "ent");
        }
        for l in &v.llamadas {
            let e = ents.indice(dir(&l.arg("ent").unwrap().valor)).unwrap();
            let def = &esc.guion.entidades[usize::from(e)];
            assert_eq!(def.forma, 2, "{corrida} llamada {}: no es una caja", l.n);
            let r = sim::guion::contiene(def, svector(l, "pos"));
            c.hechas += 1;
            let n = num(l.vuelve.as_ref().unwrap());
            if i64::from(r) != n {
                c.fallos
                    .push(format!("{corrida} llamada {}: nativo {n} port {r}", l.n));
            }
        }
    }
    c.cerrar("Trigger_InBox", !corridas.is_empty());
}

// ---------------------------------------------------------------------------------------------------------
// Objetivos y colores animados.

/// `Objective_Add` frente a `sim::guion::Guiones::objetivo`. La lista del nativo antes de cada llamada se sigue con
/// sus `mem` (desde el principio del nivel; lo que cambia la vida nueva, `g_ObjectiveCount = 0`, sale en el valor de
/// antes de la siguiente); el texto se compara por su número (la dirección de `g_ScriptTexts[k]`).
#[test]
fn objective_add() {
    let corridas = vectores("Objective_Add");
    let mut c = Cuenta::default();
    for (corrida, d) in &corridas {
        let v = leer(d, "Objective_Add");
        let mut ids = [0i64; 10];
        let mut textos = [0u32; 10];
        let mut cuenta = 0i64;
        let mut texto_de: HashMap<u32, i32> = HashMap::new();
        let mut llamadas = v.llamadas.clone();
        llamadas.sort_by_key(|l| l.n);
        for l in &llamadas {
            // El estado de antes: lo seguido, con lo que digan los `mem` de esta llamada.
            for m in &l.mem {
                let (antes, ojo) = (num(&m.antes), m.nombre.as_str());
                if ojo.starts_with("g.g_ObjectiveCount") {
                    cuenta = antes;
                }
            }
            let mut g = sim::guion::Guiones::default();
            for k in 0..cuenta.clamp(0, 10) as usize {
                g.objetivos.push(sim::guion::Objetivo {
                    id: ids[k] as i32,
                    texto: texto_de.get(&textos[k]).copied().unwrap_or(-1),
                    hecho: false,
                });
            }
            let (id, k) = (arg(l, "id") as i32, arg(l, "k") as i32);
            g.objetivo(id, k);
            // Lo de después: los `mem`.
            for m in &l.mem {
                let n = m.nombre.as_str();
                if n.starts_with("g.g_ObjectiveCount") {
                    cuenta = num(&m.despues);
                } else if let Some(i) = n.strip_prefix("g.g_ObjectiveTexts[") {
                    let i: usize = i.trim_end_matches(']').parse().unwrap();
                    textos[i] = dir(&m.despues);
                    texto_de.insert(textos[i], k);
                } else if n.starts_with("g_ObjectiveIds") {
                    // `g_ObjectiveIds+0x4 (ram:…)`: el desplazamiento dice cuál.
                    let off = n.split("+0x").nth(1).map_or(0, |x| {
                        usize::from_str_radix(x.split(' ').next().unwrap(), 16).unwrap()
                    });
                    let i = off / 4;
                    ids[i] = num(&m.despues);
                }
            }
            c.hechas += 1;
            let nat: Vec<(i32, i32)> = (0..cuenta.clamp(0, 10) as usize)
                .map(|i| {
                    (
                        ids[i] as i32,
                        texto_de.get(&textos[i]).copied().unwrap_or(-1),
                    )
                })
                .collect();
            let port: Vec<(i32, i32)> = g.objetivos.iter().map(|o| (o.id, o.texto)).collect();
            let hechos = g.objetivos.iter().any(|o| o.hecho);
            if nat != port || hechos {
                c.fallos.push(format!(
                    "{corrida} llamada {}: nativo {nat:?} port {port:?}",
                    l.n
                ));
            }
        }
    }
    c.cerrar("Objective_Add", !corridas.is_empty());
}

/// `Scene_UpdateAnimColors` (y `Scene_Update`, que solo la llama) frente a `ColoresAnimados::paso`: los colores de
/// la escena del port (sus listas, del disco) con el índice, el color y el contador del nativo antes de cada
/// llamada, seguidos con sus `mem` desde la carga (la tabla del `.bsd`, igual en los dos).
fn colores_animados(funcion: &str) {
    let corridas = vectores(funcion);
    let mut c = Cuenta::default();
    for (corrida, d) in &corridas {
        let g = sim::Grabacion::from_bytes(&std::fs::read(grabacion(corrida)).unwrap()).unwrap();
        libgte();
        let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
        let mut disco = disc::open_path(Path::new(&p)).unwrap();
        let o = &g.arranque.partida;
        let nivel =
            game::nivel::cargar_con(&mut disco, &g.arranque.nivel, o.armas, o.personajes).unwrap();
        let m = game::partida::crear(&nivel, &g.arranque);
        let mut llamadas = leer(d, funcion).llamadas;
        llamadas.sort_by_key(|l| l.n);
        // Sin colores animados (`animColors` 0), el bucle no da ninguna vuelta.
        let Some(base_port) = m.colores.clone() else {
            for l in &llamadas {
                c.hechas += 1;
                if !l.mem.is_empty() {
                    c.fallos.push(format!(
                        "{corrida} llamada {}: el port no tiene colores",
                        l.n
                    ));
                }
            }
            continue;
        };
        // La dirección de la tabla (`g_pScene->animColorTab`): la única que pone cada `mem` en el índice (+8), el
        // color (+0xC) o el contador (+0x10) de una plaza con lista.
        let dirs: Vec<u32> = llamadas
            .iter()
            .flat_map(|l| l.mem.iter().filter_map(|m| ram(&m.nombre)))
            .collect();
        let a0 = dirs[0];
        let base = (0..40u32)
            .flat_map(|k| [8u32, 0xC, 0x10].map(|f| a0.wrapping_sub(f + 0x14 * k)))
            .filter(|&b| {
                dirs.iter().all(|&a| {
                    let o = a.wrapping_sub(b);
                    let (k, f) = ((o / 0x14) as usize, o % 0x14);
                    o < 0x14 * 40 && f >= 8 && !base_port.lista[k].colores.is_empty()
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(
            base.len(),
            1,
            "{corrida}: la tabla no se encuentra: {base:?}"
        );
        let base = base[0];
        let mut nat = base_port.clone();
        for l in &llamadas {
            let mut port = nat.clone();
            port.paso();
            for m in &l.mem {
                let o = ram(&m.nombre).unwrap() - base;
                let (k, f) = ((o / 0x14) as usize, o % 0x14);
                let v = num(&m.despues);
                let x = &mut nat.lista[k];
                match f {
                    8 => x.indice = v as u32,
                    0xC => x.color = v as u32,
                    _ => x.contador = v as i32,
                }
            }
            c.hechas += 1;
            if port != nat {
                c.fallos
                    .push(format!("{corrida} llamada {} (paso {})", l.n, l.paso));
            }
        }
    }
    c.cerrar(funcion, !corridas.is_empty());
}

#[test]
fn scene_update_anim_colors() {
    colores_animados("Scene_UpdateAnimColors");
}

#[test]
fn scene_update() {
    colores_animados("Scene_Update");
}

// ---------------------------------------------------------------------------------------------------------
// La ametralladora fija.

/// `FixedGun_Update` subido al arma (`prop.c:327-357`): el cabeceo con la cruceta sin triángulo
/// (`CtlDigitalUpdate(pad, AXIS_PITCH, 0)`, sin el botón que lo habilita) y, sin ella, el stick derecho y el
/// izquierdo (`CtlAxisValueWith(pad, 0, 2, 0)`). La grabación `arma_cabeceo_9_4` (la de `arma_fija_9_4` con el
/// jugador subido moviendo la vista con la cruceta y con el stick izquierdo) en el port, frente al cabeceo del arma
/// (`obj->rot.x`) y la altura a la que mira la cámara (`CameraCtl.lookGoal.y`) del nativo después de cada llamada,
/// desde que se sube (la primera `lookGoal.y` que escribe) hasta el final.
#[test]
fn fixed_gun_update_cabeceo() {
    let corridas: Vec<_> = vectores("FixedGun_Update")
        .into_iter()
        .filter(|(c, _)| c == "arma_cabeceo_9_4")
        .collect();
    let mut c = Cuenta::default();
    for (corrida, d) in &corridas {
        // El nativo: por paso, el cabeceo del arma y la mirada (seguida con sus `mem`) desde la subida.
        let mut llamadas = leer(d, "FixedGun_Update").llamadas;
        llamadas.sort_by_key(|l| l.n);
        let mut nat: BTreeMap<u32, (i32, i32)> = BTreeMap::new();
        let mut mira = None;
        for l in &llamadas {
            let rot = num(l.despues.get("obj.rot.x").unwrap_or(&l.antes["obj.rot.x"])) as i32;
            for m in &l.mem {
                if m.nombre.ends_with(".ctl.lookGoal.y") {
                    mira = Some(num(&m.despues) as i32);
                }
            }
            if let Some(y) = mira {
                nat.insert(l.paso, (rot, y));
            }
        }
        // El port, después de cada paso.
        let mut port: BTreeMap<u32, (i32, i32)> = BTreeMap::new();
        correr_port(corrida, |m, esc, seguido| {
            if seguido {
                return;
            }
            let Some(o) = m.objetos.iter().find(|o| {
                esc.objetos
                    .get(usize::from(o.def))
                    .is_some_and(|d| d.arma_fija.is_some())
            }) else {
                return;
            };
            let (Some(e), Some(j)) = (m.entidades.get(o.entidad), m.jugadores.first()) else {
                return;
            };
            if let Some(mt) = j.montado.filter(|mt| mt.arma == Some(o.entidad)) {
                port.insert(m.paso, (e.rot[0].0, mt.mira));
            }
        });
        for (&paso, &n) in &nat {
            c.hechas += 1;
            let p = port.get(&paso).copied();
            if p != Some(n) {
                c.fallos.push(format!(
                    "{corrida} paso {paso}: nativo (rot.x, lookGoal.y) {n:?} port {p:?}"
                ));
            }
        }
    }
    c.cerrar("FixedGun_Update (cabeceo)", !corridas.is_empty());
}
