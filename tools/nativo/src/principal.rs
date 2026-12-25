// Lo común de los tres programas del nativo (`main.rs`, `main_level2p.rs` y `main_shell.rs` lo incluyen con
// `include!` después de fijar `PROGRAMA`): el C del decomp (el SLUS y un overlay) compilado para el x86 con un arnés
// propio, que arranca directamente un nivel (o la shell) y corre sin pantalla. Ver tools/nativo/README.md.
//
// Uso: `nativo_level --disco <imagen.cue> [--mision 1] [--nivel 1] [--dificultad 1] [--semilla 0] [--pasos 10000]
//       [--entrada <archivo>] [--volcado <archivo>] [--registro <archivo>] [--trucos 0]`
//      `nativo_level2p ... [--escenario 0-6] [--personaje1 1] [--personaje2 0] [--limite 0] [--armas 0] [--trucos 0]`
//      `nativo_shell ... [--semilla 0] [--pasos 10000]` (sin misión ni nivel: arranca la shell vacía)

/// Qué overlay lleva el programa.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
enum Programa {
    /// LEVEL.BIN: la campaña de un jugador.
    Level,
    /// LEVEL2P.BIN: la partida a dos con pantalla partida.
    Level2p,
    /// SHELL.BIN: los menús.
    Shell,
}

impl Programa {
    fn nombre(self) -> &'static str {
        match self {
            Programa::Level => "nativo_level",
            Programa::Level2p => "nativo_level2p",
            Programa::Shell => "nativo_shell",
        }
    }
}

// Sin el C del juego solo se compilan las piezas que no lo necesitan (las demás citan sus símbolos).
#[cfg(not(sin_decomp))]
mod cd;
mod disco;
mod entrada;
#[cfg(not(sin_decomp))]
mod gpu;
mod gte;
#[cfg(not(sin_decomp))]
mod llamadas;
mod presentacion;
#[cfg(not(sin_decomp))]
mod mem;
#[cfg(not(sin_decomp))]
mod mips;
#[cfg(not(sin_decomp))]
mod registro;
#[cfg(not(sin_decomp))]
mod sdk;
#[cfg(not(sin_decomp))]
mod shell_sdk;
#[cfg(not(sin_decomp))]
mod sistema;
#[cfg(not(sin_decomp))]
mod spu;
#[cfg(not(sin_decomp))]
mod tabla;
#[cfg(not(sin_decomp))]
mod tablas;
#[cfg(not(sin_decomp))]
mod traza;
#[cfg(not(sin_decomp))]
mod ubsan;
#[cfg(not(sin_decomp))]
mod visor;

use std::path::PathBuf;

struct Opciones {
    disco: PathBuf,
    mision: u32,
    nivel: u32,
    dificultad: u32,
    semilla: u32,
    pasos: u32,
    entrada: Option<PathBuf>,
    volcado: Option<PathBuf>,
    registro: Option<PathBuf>,
    traza: Option<PathBuf>,
    llamadas: Option<PathBuf>,
    cobertura: Option<PathBuf>,
    vectores: Option<PathBuf>,
    vectores_max: u32,
    vectores_repetidas: bool,
    vectores_dir: Option<PathBuf>,
    ubsan: Option<PathBuf>,
    bajas: Option<PathBuf>,
    presentacion: Option<PathBuf>,
    png: Option<(i32, PathBuf)>,
    sdk_prueba: Option<(PathBuf, u32)>,
    angulos_prueba: Option<(PathBuf, u32)>,
    fotogramas: bool,
    /// LEVEL2P: g_MultStage, g_MultChar1, g_MultChar2, g_MultLimit y g_MultWeapons (los de la shell por defecto).
    escenario: u32,
    personaje1: u32,
    personaje2: u32,
    limite: u32,
    armas: u32,
    /// LEVEL y LEVEL2P: `g_GameOpts.cheatsOn` (`CHEAT_*`, `level.h`), los trucos encendidos (`CHEAT_DROPS` 0x1: lo que
    /// suelta el que muere es un potenciador al azar; `CHEAT_AMMO` 0x40, `CHEAT_INVINCIBLE` 0x80…).
    trucos: u32,
    /// LEVEL y LEVEL2P: las opciones del mando de cada jugador en `g_GameOpts`, en el orden de [`MANDO`]: el esquema
    /// (`p1Config`, 0 a 4; con el mando digital `PlayerApplyOptions` carga el 5 sea cual sea), invertir la vista
    /// (`p1InvertY`), la ayuda al apuntar (`p1AutoAim`), la mira rápida (`p1FastAim`) y el zoom (`p1ZoomAim`); las de
    /// serie de `Opts_SetDefaults`: 1, 0, 1, 0 y 0.
    mandos: [[u32; 5]; 2],
    /// Shell: la vuelta de un nivel (`--vuelta`), como pares (clave, valor) de [`VUELTA`].
    vuelta: Option<Vec<i32>>,
}

/// Las claves del archivo de `--vuelta` (`nativo_shell`): una línea «clave valor» por dato, `#` comenta. Lo que se
/// juega y cómo acabó (`mision` y `nivel` desde 0, índices de `g_Missions`; `razon`, `g_LevelExitReason`, 0 ganado y
/// 1 abandonado desde la pausa; `modo`, `g_LaunchMode`), el resultado (`g_LevelResult`: `completo`, `salud`,
/// `objetivos`, `cumplidos`, `bajas_arma.I` y `municion.I` de cada arma), las estadísticas del nivel (`disparos`,
/// `aciertos`, `recibidos`, `rotos`, `bajas`, `parte.P` los golpes en la pieza P del enemigo) y el progreso de antes
/// (`medallas`, `trucos`, `codigo_medalla`, `guardado` el `g_SaveDone`, `sin_guardar`, `con_nombre` el
/// `g_PlayerNamed`, `cuenta_titulo` el `g_TitleCount` que dejó la shell antes del nivel, y por ranura S de `GameOpts.mis` y nivel L, `nota.S.L`,
/// `abierto.S.L`, `jugada.S`, `hecha.S`, y `nivel_de.M`, el `g_Missions[M].level`). De la partida entre jugadores
/// (`modo 2`): `limite`, `armas` y `escenario` (`g_MultLimit`, `g_MultWeapons` y `g_MultStage`), `personaje.J`
/// (`g_MultChar1` y `g_MultChar2`) y `razon_dos` (`g_MultExitReason`). C: `nat_shell_vuelta`.
const VUELTA: [(&str, i32, i32); 33] = [
    ("mision", 1, 1),
    ("nivel", 2, 1),
    ("razon", 3, 1),
    ("completo", 4, 1),
    ("salud", 5, 1),
    ("objetivos", 6, 1),
    ("cumplidos", 7, 1),
    ("disparos", 8, 1),
    ("aciertos", 9, 1),
    ("recibidos", 10, 1),
    ("rotos", 11, 1),
    ("bajas", 12, 1),
    ("modo", 13, 1),
    ("medallas", 14, 1),
    ("trucos", 15, 1),
    ("codigo_medalla", 16, 1),
    ("guardado", 17, 1),
    ("sin_guardar", 18, 1),
    ("con_nombre", 19, 1),
    ("cuenta_titulo", 20, 1),
    ("limite", 21, 1),
    ("armas", 22, 1),
    ("escenario", 23, 1),
    ("personaje", 24, 2),
    ("razon_dos", 26, 1),
    ("parte", 100, 17),
    ("bajas_arma", 200, 13),
    ("municion", 300, 13),
    ("nota", 400, 40),
    ("abierto", 500, 40),
    ("jugada", 600, 10),
    ("hecha", 700, 10),
    ("nivel_de", 800, 8),
];

/// Lee el archivo de `--vuelta` como pares (clave, valor) para `nat_shell_vuelta`.
fn leer_vuelta(ruta: &std::path::Path) -> Result<Vec<i32>, String> {
    let t = std::fs::read_to_string(ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
    let mut kv = Vec::new();
    for (n, l) in t.lines().enumerate() {
        let l = l.split('#').next().unwrap_or("").trim();
        if l.is_empty() {
            continue;
        }
        let error = |m: &str| format!("{}:{}: {m}: {l}", ruta.display(), n + 1);
        let (k, v) = l.split_once(char::is_whitespace).ok_or_else(|| error("clave valor"))?;
        let v = v.trim();
        let v = match v.strip_prefix("0x") {
            Some(h) => u32::from_str_radix(h, 16).map(|x| x as i32),
            None => v.parse::<i32>(),
        }
        .map_err(|e| error(&e.to_string()))?;
        let mut partes = k.split('.');
        let nombre = partes.next().unwrap_or("");
        let (_, base, cuantos) = VUELTA
            .iter()
            .find(|(c, _, _)| *c == nombre)
            .ok_or_else(|| error("clave desconocida"))?;
        let ind: Vec<i32> = partes
            .map(|p| p.parse::<i32>().map_err(|e| error(&e.to_string())))
            .collect::<Result<_, _>>()?;
        let i = match (nombre, ind.as_slice()) {
            ("nota" | "abierto", [s, l]) if (0..4).contains(l) => s * 4 + l,
            (_, [i]) => *i,
            (_, []) if *cuantos == 1 => 0,
            _ => return Err(error("índices de más o de menos")),
        };
        if !(0..*cuantos).contains(&i) {
            return Err(error("índice fuera de rango"));
        }
        kv.extend([base + i, v]);
    }
    Ok(kv)
}

/// Las opciones del mando de [`Opciones::mandos`]: su nombre en la línea de órdenes (con un 2 detrás, las del jugador
/// 2) y su desplazamiento en `g_GameOpts` para el jugador 1 (`GameOpts`, shell.h:1474-1486; las del jugador 2, 0x14
/// más allá, y el esquema, 4).
const MANDO: [(&str, u32); 5] = [
    ("esquema", 0x108),
    ("invertir", 0xDC),
    ("ayuda", 0xE0),
    ("rapida", 0xE8),
    ("zoom", 0xEC),
];
/// Las de `Opts_SetDefaults` (shell_main.c:326-378).
const MANDO_DE_SERIE: [u32; 5] = [1, 0, 1, 0, 0];

/// `--esquema`, `--invertir2`…: el jugador y la opción de [`MANDO`].
fn opcion_de_mando(x: &str) -> Option<(usize, usize)> {
    let x = x.strip_prefix("--")?;
    let (n, j) = match x.strip_suffix('2') {
        Some(n) => (n, 1),
        None => (x, 0),
    };
    MANDO.iter().position(|(m, _)| *m == n).map(|k| (j, k))
}

/// La cabecera de la traza con las opciones del mando que no son las de serie (`mando1=E,I,A,R,Z`); sin ellas, nada,
/// y la cabecera de las trazas de antes no cambia.
fn cabecera_mandos(o: &Opciones) -> String {
    let mut t = String::new();
    for (j, m) in o.mandos.iter().enumerate() {
        if *m != MANDO_DE_SERIE {
            t += &format!(" mando{}={},{},{},{},{}", j + 1, m[0], m[1], m[2], m[3], m[4]);
        }
    }
    t
}

fn opciones() -> Result<Opciones, String> {
    let mut o = Opciones {
        disco: std::env::var_os("OPENPATTERSON_DISC")
            .map(PathBuf::from)
            .unwrap_or_default(),
        mision: 1,
        nivel: 1,
        dificultad: 1,
        semilla: 0,
        pasos: 10_000,
        entrada: None,
        volcado: None,
        registro: None,
        traza: None,
        llamadas: None,
        cobertura: None,
        vectores: None,
        vectores_max: 20,
        vectores_repetidas: false,
        vectores_dir: None,
        ubsan: None,
        bajas: None,
        presentacion: None,
        png: None,
        sdk_prueba: None,
        angulos_prueba: None,
        fotogramas: false,
        escenario: 0,
        personaje1: 1,
        personaje2: 0,
        limite: 0,
        armas: 0,
        trucos: 0,
        mandos: [MANDO_DE_SERIE; 2],
        vuelta: None,
    };
    let mut a = std::env::args().skip(1);
    while let Some(k) = a.next() {
        let mut v = || a.next().ok_or(format!("falta el valor de {k}"));
        let num = |s: String| -> Result<u32, String> {
            if let Some(h) = s.strip_prefix("0x") {
                u32::from_str_radix(h, 16).map_err(|e| e.to_string())
            } else {
                s.parse()
                    .map_err(|e: std::num::ParseIntError| e.to_string())
            }
        };
        match k.as_str() {
            "--disco" => o.disco = v()?.into(),
            "--mision" if PROGRAMA == Programa::Level => o.mision = num(v()?)?,
            "--nivel" if PROGRAMA == Programa::Level => o.nivel = num(v()?)?,
            "--dificultad" => o.dificultad = num(v()?)?,
            "--semilla" => o.semilla = num(v()?)?,
            "--pasos" => o.pasos = num(v()?)?,
            "--entrada" => o.entrada = Some(v()?.into()),
            "--volcado" => o.volcado = Some(v()?.into()),
            "--registro" => o.registro = Some(v()?.into()),
            "--traza" => o.traza = Some(v()?.into()),
            "--llamadas" => o.llamadas = Some(v()?.into()),
            "--cobertura" => o.cobertura = Some(v()?.into()),
            "--vectores" => o.vectores = Some(v()?.into()),
            "--vectores-max" => o.vectores_max = num(v()?)?,
            "--vectores-repetidas" => o.vectores_repetidas = true,
            "--vectores-ctl" => llamadas::CTL.store(true, std::sync::atomic::Ordering::Relaxed),
            "--vectores-jugador" => {
                llamadas::JUGADOR.store(true, std::sync::atomic::Ordering::Relaxed)
            }
            "--vectores-pasos" => {
                let t = v()?;
                let (a, b) = t.split_once('-').ok_or("--vectores-pasos: A-B")?;
                llamadas::DESDE.store(num(a.into())? as i32, std::sync::atomic::Ordering::Relaxed);
                llamadas::HASTA.store(num(b.into())? as i32, std::sync::atomic::Ordering::Relaxed);
            }
            "--vectores-mem" => llamadas::MEM_MAX.store(
                num(v()?)? as usize,
                std::sync::atomic::Ordering::Relaxed,
            ),
            "--vectores-dir" => o.vectores_dir = Some(v()?.into()),
            "--ubsan" => o.ubsan = Some(v()?.into()),
            "--bajas" => o.bajas = Some(v()?.into()),
            "--presentacion" => o.presentacion = Some(v()?.into()),
            "--pausa" => {
                let ruta: PathBuf = v()?.into();
                let mut f = std::fs::File::create(&ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
                use std::io::Write as _;
                let _ = writeln!(
                    f,
                    "# pausa del nativo v2: fotograma vuelve | start lados cruz cruz_abajo analógico lateral giro | pausa confirmar continuar no sostenida armada espera lateral_previo giro_previo | sonidos"
                );
                *sistema::PAUSA.lock().unwrap() = Some(f);
            }
            "--traza-tras-espera" => sistema::TRAZA_TRAS_ESPERA.store(true, std::sync::atomic::Ordering::Relaxed),
            "--retardo-carga" => {}
            "--fotogramas" => o.fotogramas = true,
            "--vuelta" if PROGRAMA == Programa::Shell => {
                o.vuelta = Some(leer_vuelta(std::path::Path::new(&v()?))?)
            }
            "--tarjeta-falla" if PROGRAMA == Programa::Shell => {
                let v = v()?
                    .split(',')
                    .map(|n| num(n.into()))
                    .collect::<Result<_, _>>()?;
                #[cfg(not(sin_decomp))]
                shell_sdk::tarjeta_falla(v);
                #[cfg(sin_decomp)]
                let _: Vec<u32> = v;
            }
            "--escenario" if PROGRAMA == Programa::Level2p => o.escenario = num(v()?)?,
            "--personaje1" if PROGRAMA == Programa::Level2p => o.personaje1 = num(v()?)?,
            "--personaje2" if PROGRAMA == Programa::Level2p => o.personaje2 = num(v()?)?,
            "--limite" if PROGRAMA == Programa::Level2p => o.limite = num(v()?)?,
            "--armas" if PROGRAMA == Programa::Level2p => o.armas = num(v()?)?,
            "--trucos" if PROGRAMA != Programa::Shell => o.trucos = num(v()?)?,
            x if PROGRAMA != Programa::Shell && opcion_de_mando(x).is_some() => {
                let (j, k) = opcion_de_mando(x).unwrap();
                o.mandos[j][k] = num(v()?)?;
            }
            "--sdk-prueba" => {
                let x = v()?;
                let (n, f) = x.split_once(':').ok_or("--sdk-prueba N:ARCHIVO")?;
                o.sdk_prueba = Some((f.into(), num(n.to_string())?));
            }
            "--angulos-prueba" => {
                let x = v()?;
                let (n, f) = x.split_once(':').ok_or("--angulos-prueba N:ARCHIVO")?;
                o.angulos_prueba = Some((f.into(), num(n.to_string())?));
            }
            "--png" => {
                let x = v()?;
                let (p, d) = x.split_once(':').ok_or("--png PASO:CARPETA")?;
                o.png = Some((num(p.to_string())? as i32, d.into()));
            }
            _ => return Err(format!("opción desconocida: {k}")),
        }
    }
    if o.disco.as_os_str().is_empty() {
        return Err("falta la imagen del disco: --disco <imagen.cue> u OPENPATTERSON_DISC".into());
    }
    if !(1..=8).contains(&o.mision) || !(1..=4).contains(&o.nivel) || o.dificultad > 2 {
        return Err("misión 1-8, nivel 1-4, dificultad 0-2".into());
    }
    if o.escenario > 6 || o.personaje1 > 15 || o.personaje2 > 15 || o.limite > 7 || o.armas > 7 {
        return Err("escenario 0-6, personajes 0-15, límite 0-7, armas 0-7".into());
    }
    Ok(o)
}

#[cfg(sin_decomp)]
fn main() {
    eprintln!("{} se compiló sin OPENPATTERSON_DECOMP: no tiene el C del juego", PROGRAMA.nombre());
    std::process::exit(4);
}

#[cfg(not(sin_decomp))]
fn main() {
    let o = match opciones() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{}: {e}", PROGRAMA.nombre());
            std::process::exit(1);
        }
    };
    if let Some(r) = &o.registro {
        registro::abrir(r);
    }
    let entrada = match &o.entrada {
        Some(p) => {
            let t = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            entrada::leer(&t).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
        }
        None => entrada::Entrada::default(),
    };
    let mut entrada = entrada;
    entrada.fotogramas |= o.fotogramas;
    // La partida a dos se pausa sola si falta un mando (Pause_Update, g_PadModeReset2): siempre van los dos.
    entrada.dos_mandos |= PROGRAMA == Programa::Level2p;
    let volcado = o.volcado.as_ref().map(|p| {
        std::io::BufWriter::new(
            std::fs::File::create(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())),
        )
    });
    *sistema::CONTROL.lock().unwrap() = Some(sistema::Control {
        pasos: o.pasos,
        max_vsync: o.pasos.saturating_mul(2).saturating_add(20_000),
        entrada,
        volcado,
        ultimo_tick: -1,
        inicio_visto: false,
        lineas: Vec::new(),
    });
    if let Some(t) = &o.traza {
        traza::abrir(
            t,
            &match PROGRAMA {
                Programa::Level => format!(
                    "mision={} nivel={}{}{} dificultad={} semilla={}",
                    o.mision,
                    o.nivel,
                    if o.trucos != 0 { format!(" trucos={:#x}", o.trucos) } else { String::new() },
                    cabecera_mandos(&o),
                    o.dificultad,
                    o.semilla
                ),
                // Los trucos solo si hay alguno: la cabecera de las trazas de antes no cambia.
                Programa::Level2p => format!(
                    "programa=level2p escenario={} personaje1={} personaje2={} limite={} armas={}{}{} dificultad={} semilla={}",
                    o.escenario,
                    o.personaje1,
                    o.personaje2,
                    o.limite,
                    o.armas,
                    if o.trucos != 0 { format!(" trucos={:#x}", o.trucos) } else { String::new() },
                    cabecera_mandos(&o),
                    o.dificultad,
                    o.semilla
                ),
                Programa::Shell => format!("programa=shell semilla={}", o.semilla),
            },
        );
    }
    let vectores = o.vectores.as_ref().map(|p| {
        let t = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let nombres: Vec<String> = t
            .lines()
            .map(|l| l.split('#').next().unwrap().trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let dir = o
            .vectores_dir
            .clone()
            .unwrap_or_else(|| p.with_extension(""));
        (nombres, o.vectores_max, dir, o.vectores_repetidas)
    });
    llamadas::iniciar(o.llamadas.clone(), o.cobertura.clone(), vectores);
    if let Some(p) = &o.presentacion {
        presentacion::abrir(p, &format!("programa={}", PROGRAMA.nombre()));
    }
    if let Some(b) = &o.bajas {
        *mem::BAJAS_ARCHIVO.lock().unwrap() = Some(b.clone());
    }
    if let Some(u) = &o.ubsan {
        ubsan::abrir(u.clone());
    }
    if let Some((p, d)) = &o.png {
        visor::pedir(*p, d.clone());
    }
    mem::iniciar();
    gpu::iniciar();
    spu::iniciar();
    let d = disco::Disco::abrir(&o.disco).unwrap_or_else(|e| {
        eprintln!("{}: {e}", PROGRAMA.nombre());
        std::process::exit(1);
    });
    let _ = cd::DISCO.set(d);
    arranque::cargar_slus();
    if std::env::args().any(|a| a == "--retardo-carga") {
        print!("{}", sdk::retardo_carga());
        return;
    }
    if let Some((f, n)) = &o.sdk_prueba {
        sdk::prueba(f, *n, o.semilla);
        return;
    }
    if let Some((f, n)) = &o.angulos_prueba {
        sdk::angulos_prueba(f, *n, o.semilla);
        return;
    }
    arranque::correr(&o);
}

#[cfg(not(sin_decomp))]
mod arranque {
    use crate::{Programa, PROGRAMA, cd, mem, registro, tabla};

    /// Rangos de datos del SLUS y de LEVEL (config/*.yaml del decomp): ahí se corrigen los punteros a función.
    const DATOS_SLUS: [(u32, u32); 2] = [(0x8002_D4F8, 0x8003_61E0), (0x8003_7D90, 0x8003_9D90)];
    /// Datos de cada overlay (config/{level,level2p,shell}.yaml): del principio de .data al final del archivo.
    const DATOS_LEVEL: (u32, u32) = (0x8009_0DE4, 0x800C_A2A0);
    const DATOS_LEVEL2P: (u32, u32) = (0x8008_D0B4, 0x800B_63B0);
    const DATOS_SHELL: (u32, u32) = (0x8007_A210, 0x8008_FC38);
    /// Las opciones de la partida a dos del SLUS (las que deja la pantalla de opciones multijugador).
    const G_MULT_LIMIT: u32 = 0x8003_9C6C;
    const G_MULT_WEAPONS: u32 = 0x8003_9C70;
    const G_MULT_STAGE: u32 = 0x8003_9C74;
    const G_MULT_CHAR1: u32 = 0x8003_9C78;
    const G_MULT_CHAR2: u32 = 0x8003_9C7C;
    /// `g_GameOpts.cheatsOn` (`GameOpts` de `level.h`: 0xD8 desde `g_GameOpts`, 0x800385CC).
    const G_CHEATS_ON: u32 = 0x8003_85CC + 0xD8;
    const G_GAME_OPTS: u32 = 0x8003_85CC;

    /// Las opciones del mando (`--esquema`…) en `g_GameOpts`, sobre las de serie de `nat_arranque_opciones`.
    fn poner_mandos(o: &crate::Opciones) {
        for (j, m) in o.mandos.iter().enumerate() {
            for ((_, off), v) in crate::MANDO.iter().zip(m) {
                let salto = if *off == 0x108 { 4 } else { 0x14 };
                mem::w32(G_GAME_OPTS + off + salto * j as u32, *v);
            }
        }
    }
    const AREA_OVERLAY: u32 = 0x8003_9D90;
    const G_OVERLAYS: u32 = 0x8003_85A8;
    const BSS: (u32, u32) = (0x800C_A2A0, 0x800D_17E8);
    const G_CRT_HEAP: (u32, u32) = (0x8002_F27C, 0x8002_F280);
    const RAMSIZE: u32 = 0x8003_9C38;
    const STACKSIZE: u32 = 0x8003_9C3C;
    const G_PAD_BUFS: u32 = 0x8003_8DF0;
    const SEMILLA_RAND: u32 = 0x800C_A2A4;

    type F = unsafe extern "C" fn(u32, u32, u32, u32) -> u32;

    fn nativa(nombre: &str) -> F {
        let f = tabla::por_nombre(nombre)
            .unwrap_or_else(|| panic!("{nombre} no está en la tabla de funciones"));
        unsafe { std::mem::transmute(f.nat) }
    }

    unsafe extern "C" {
        fn nat_arranque_opciones(mision: i32, nivel: i32, dificultad: i32);
        fn nat_shell_vuelta(kv: *const i32, n: i32);
    }

    /// Carga el ejecutable PS-X del disco en su dirección y hace lo del crt0: borra el .bss y deja la base y el
    /// tamaño del heap (de `_ramsize` y `_stacksize`, en el propio SLUS) y la pila.
    pub fn cargar_slus() {
        let disco = cd::DISCO.get().unwrap();
        let cnf = disco.leer("SYSTEM.CNF").expect("SYSTEM.CNF");
        let cnf = String::from_utf8_lossy(&cnf).to_string();
        let boot = cnf
            .lines()
            .find_map(|l| {
                l.trim()
                    .strip_prefix("BOOT")
                    .map(|r| r.trim_start_matches([' ', '=']).trim().to_string())
            })
            .expect("BOOT en SYSTEM.CNF");
        let ruta = boot.trim_start_matches("cdrom:").to_string();
        let exe = disco
            .leer(&ruta)
            .unwrap_or_else(|| panic!("{ruta} no está en el disco"));
        assert_eq!(&exe[..8], b"PS-X EXE", "{ruta} no es un PS-X EXE");
        let le = |o: usize| u32::from_le_bytes([exe[o], exe[o + 1], exe[o + 2], exe[o + 3]]);
        let (t_addr, t_size) = (le(0x18), le(0x1C));
        let ram = mem::ram();
        let o = (t_addr - mem::RAM) as usize;
        ram[o..o + t_size as usize].copy_from_slice(&exe[0x800..0x800 + t_size as usize]);
        registro::apunta(&format!("{ruta}: 0x{t_size:X} bytes en 0x{t_addr:08X}"));
        // crt0.
        ram[(BSS.0 - mem::RAM) as usize..(BSS.1 - mem::RAM) as usize].fill(0);
        let tope = mem::r32(RAMSIZE) - 8;
        let base = BSS.1 & 0x1FFF_FFFF;
        mem::w32(G_CRT_HEAP.1, tope - mem::r32(STACKSIZE) - base);
        mem::w32(G_CRT_HEAP.0, base | mem::RAM);
        crate::sistema::SetSp(tope | mem::RAM);
        corrige_punteros(&DATOS_SLUS);
    }

    /// Cambia en los datos del disco las direcciones de MIPS de funciones por las de sus versiones nativas.
    fn corrige_punteros(rangos: &[(u32, u32)]) {
        let mut n = 0;
        for (a, b) in rangos {
            let mut p = *a;
            while p < *b {
                let v = mem::r32(p);
                if (mem::RAM..mem::RAM + mem::RAM_TAM).contains(&v)
                    && let Some(f) = tabla::nativa(v)
                {
                    mem::w32(p, f.nat as u32);
                    n += 1;
                }
                p += 4;
            }
        }
        registro::apunta(&format!("{n} punteros a función corregidos en {rangos:X?}"));
    }

    /// El nivel de LEVEL2P de cada escenario de la shell (`g_MultStage`), como lo traduce `main` del SLUS.
    pub fn nivel_de_escenario(e: u32) -> u32 {
        [3, 1, 2, 5, 4, 0, 6][e as usize]
    }

    /// La vuelta de `main` del SLUS que carga y corre el overlay del programa: LEVEL con las opciones de una partida
    /// nueva en la misión y el nivel pedidos (lo que dejaría la shell), LEVEL2P con las de una partida a dos (misión
    /// 11 y el nivel del escenario) y la shell tal cual, como al encender la consola.
    pub fn correr(o: &crate::Opciones) {
        let (ov, datos, entrada) = match PROGRAMA {
            Programa::Shell => (0, DATOS_SHELL, "shell_entry"),
            Programa::Level => (1, DATOS_LEVEL, "level_entry"),
            Programa::Level2p => (2, DATOS_LEVEL2P, "level2p_entry"),
        };
        unsafe {
            match PROGRAMA {
                Programa::Level => {
                    nat_arranque_opciones(o.mision as i32 - 1, o.nivel as i32 - 1, o.dificultad as i32);
                    mem::w32(G_CHEATS_ON, o.trucos);
                    poner_mandos(o);
                }
                Programa::Level2p => {
                    // Misión 10 desde 0: la ranura 11 (Game_SetLaunch pone 0xB en multijugador).
                    nat_arranque_opciones(10, nivel_de_escenario(o.escenario) as i32, o.dificultad as i32);
                    mem::w32(G_MULT_LIMIT, o.limite);
                    mem::w32(G_MULT_WEAPONS, o.armas);
                    mem::w32(G_MULT_STAGE, o.escenario);
                    mem::w32(G_MULT_CHAR1, o.personaje1);
                    mem::w32(G_MULT_CHAR2, o.personaje2);
                    mem::w32(G_CHEATS_ON, o.trucos);
                    poner_mandos(o);
                }
                Programa::Shell => {}
            }
            mem::w32(SEMILLA_RAND, o.semilla);
            crate::sistema::ResetCallback();
            crate::gpu::ResetGraph(0);
            crate::gpu::SetGraphDebug(0);
            nativa("InitHeap")(mem::r32(G_CRT_HEAP.0), mem::r32(G_CRT_HEAP.1), 0, 0);
            crate::sistema::PadInitDirect(G_PAD_BUFS, G_PAD_BUFS + 0x24);
            crate::sistema::PadStartCom();
            for _ in 0..5 {
                crate::sistema::VSync(0);
            }
            cd::DsInit();
            cd::CdReadCallback(1);
            crate::sistema::VSync(0);
            let archivo = mem::r32(G_OVERLAYS + 12 * ov + 4);
            registro::apunta(&format!("cargando {}", mem::cadena(archivo)));
            let r = nativa("LoadOverlayFile")(archivo, AREA_OVERLAY, 0, 0);
            assert_eq!(r, 0, "LoadOverlayFile falló");
            corrige_punteros(&[datos]);
            cd::DsFlush();
            cd::DsReset();
            cd::DsClose();
            crate::sistema::VSync(0);
            nativa("ResetHeap")(0, 0, 0, 0);
            crate::sistema::PadStopCom();
            for _ in 0..4 {
                crate::sistema::VSync(0);
            }
            if let Some(kv) = &o.vuelta {
                nat_shell_vuelta(kv.as_ptr(), (kv.len() / 2) as i32);
            }
            nativa(entrada)(0, 0, 0, 0);
        }
        // La shell vuelve al lanzar una partida (g_ShellDone): es su fin normal. LEVEL no vuelve sin salir del nivel.
        let codigo = if PROGRAMA == Programa::Shell { 0 } else { 2 };
        crate::sistema::terminar(&format!("{entrada} volvió"), codigo);
    }
}
