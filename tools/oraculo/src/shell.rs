//! La shell del port frente al volcado de `nativo_shell` (`tools/nativo/FORMATO.md`, «Volcado»): estado de
//! los menús por fotograma.
//!
//! El volcado del nativo trae, en cada fotograma de la shell (`g_ShellFrame`), la pantalla, el elemento
//! elegido, su opción, lo que se lanza y los botones del mando 1 que leyó `Pad_Update` (`mando`). La línea
//! `n` se escribe en el primer VSync del fotograma `n`, tras su `Menu_RunFrame` (en un vídeo, mientras se
//! reproduce): su estado es el que deja el fotograma `n` con esos botones. El port parte de [`Shell::new`],
//! da un [`Shell::paso`] por fotograma con los botones de la línea `n` y se compara con la línea `n` ([`port`]).
//!
//! Lo que el port pide fuera se contesta como el modelo del nativo (`tools/nativo/src/shell_sdk.rs`): cada
//! vídeo acaba al momento (el STR del nativo acaba en su primer fotograma) y la tarjeta, vacía al empezar, está en
//! memoria (una transferencia falla si el nativo enseña su mensaje de error en ese fotograma); la voz que vigila el título suena mientras el volcado lo diga (`voz`).

use game::shell::Elemento;
use game::shell::flujo::{PadShell, Razon, Salida, Shell};
use game::shell::progreso::Progreso;
use game::shell::tarjeta::{self, BLOQUES, Bloque};

/// El estado de los menús en un fotograma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EstadoShell {
    pub paso: u32,
    pub menu: String,
    pub cursor: String,
    pub opcion: Option<u32>,
    pub mision: u32,
    pub nivel: u32,
    pub hecho: bool,
    /// Los botones del mando 1 leídos en este fotograma (solo el nativo).
    pub mando: u16,
    /// El progreso y las opciones (`g_GameOpts` y lo que lo acompaña); los volcados de antes no lo traen.
    pub progreso: Option<ProgresoShell>,
    /// La voz que vigila el título suena al acabar el fotograma (`voz`, solo el nativo; sin el campo, no).
    pub voz: bool,
    /// La galería (F5): la serie elegida (`GalleryData.set`, -1 sin serie), `g_SlideSet` y `g_SlideIndex`; los
    /// volcados de antes no la traen.
    pub galeria: Option<[u32; 3]>,
    /// El nombre (F6); los volcados de antes no lo traen.
    pub nombre: Option<NombreShell>,
    /// Lo que leyó `Pad_Update` de los dos mandos (F7, solo el nativo); los volcados de antes no lo traen.
    pub mandos: Option<MandosShell>,
    /// Las opciones del mando y la calibración (F7); los volcados de antes no las traen.
    pub control: Option<ControlShell>,
    /// El título (F8): `g_TitleCount` y la variante (`g_TitleVariant`); los volcados de antes no lo traen.
    pub titulo: Option<[u32; 2]>,
    /// Las pantallas de dos jugadores (F10b); los volcados de antes no las traen.
    pub dos: Option<DosShell>,
    /// Las pantallas de guardar y de cargar (F13); los volcados de antes no las traen.
    pub tarjeta: Option<TarjetaShell>,
    /// Lo que se ve de la pantalla (F13); los volcados de antes no lo traen.
    pub visible: Option<VisibleShell>,
}

/// Los campos de las pantallas de guardar y de cargar que trae cada línea del volcado de `nativo_shell`, en el orden
/// en que se escriben.
pub const CAMPOS_TARJETA: [&str; 6] = [
    "tar_paso",
    "tar_mensaje",
    "tar_lista",
    "tar_elegida",
    "tar_esperas",
    "tar_lineas",
];

/// La pantalla de guardar o la de cargar (F13), campo a campo como [`CAMPOS_TARJETA`] (ceros fuera de ellas y hasta
/// que entran): el paso (`g_SaveStep`, `g_LoadStep`), el mensaje (`g_SavePrompt`), si se dibuja la lista
/// (`g_SaveListOn`), la línea elegida (`g_SaveSlot`), las esperas (`g_SaveStepDelay` en los 16 bits de abajo y
/// `g_SaveDelay` en los de arriba) y las quince líneas (nombre y número, en FNV-1a; cero sin la lista a la vista).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TarjetaShell(pub [u32; 6]);

/// Los campos de lo que se ve de la pantalla actual, en el orden en que se escriben.
pub const CAMPOS_VISIBLE: [&str; 3] = ["deshabilitados", "ocultos", "imagenes"];

/// Lo que se ve de la pantalla actual (F13), campo a campo como [`CAMPOS_VISIBLE`]: los elementos deshabilitados y los
/// ocultos (un bit por elemento) y las imágenes ocultas del fondo y de cada elemento (FNV-1a, un byte por imagen).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleShell(pub [u32; 3]);

fn leer_visible(l: &str) -> Result<Option<VisibleShell>, String> {
    if campo(l, CAMPOS_VISIBLE[0]).is_none() {
        return Ok(None);
    }
    let mut v = [0; 3];
    for (k, d) in CAMPOS_VISIBLE.iter().zip(&mut v) {
        *d = hex(l, k)?;
    }
    Ok(Some(VisibleShell(v)))
}

/// Lo que se ve de la pantalla actual del port como lo vuelca el nativo.
fn visible_port(s: &Shell) -> VisibleShell {
    let p = &s.menus.pantallas[s.actual];
    let bits = |f: fn(&Elemento) -> bool| {
        let v = p.elementos.iter().enumerate();
        v.fold(0, |v, (i, e)| v | u32::from(f(e)) << (i & 31))
    };
    let imagenes = p
        .fondo
        .iter()
        .chain(&p.elementos)
        .flat_map(|e| &e.opciones)
        .fold(0x811C_9DC5, |h, o| fnv(h, u32::from(o.oculta), 1));
    VisibleShell([bits(|e| e.deshabilitado), bits(|e| e.oculto), imagenes])
}

fn leer_tarjeta(l: &str) -> Result<Option<TarjetaShell>, String> {
    if campo(l, CAMPOS_TARJETA[0]).is_none() {
        return Ok(None);
    }
    let mut v = [0; 6];
    for (k, d) in CAMPOS_TARJETA.iter().zip(&mut v) {
        *d = hex(l, k)?;
    }
    Ok(Some(TarjetaShell(v)))
}

/// Las pantallas de guardar y de cargar del port como las vuelca el nativo.
fn tarjeta_port(s: &Shell) -> TarjetaShell {
    let p = &s.menus.pantallas[s.actual];
    if !["m_save", "m_load"].contains(&p.nombre.as_str()) || s.por_entrar() {
        return TarjetaShell([0; 6]);
    }
    let t = &s.tarjeta;
    let mut lineas = if t.lista { 0x811C_9DC5 } else { 0 };
    for i in (0..BLOQUES).filter(|_| t.lista) {
        let l = t.lineas.get(i);
        for &c in l.map_or(&[0; 10], |l| l.nombre()) {
            lineas = fnv(lineas, u32::from(c), 1);
        }
        let n = l.and_then(|l| l.titulo);
        lineas = fnv(lineas, n.map_or(u32::MAX, |t| t.porcentaje.into()), 4);
    }
    TarjetaShell([
        t.paso as u32,
        t.mensaje as u32,
        u32::from(t.lista),
        t.elegida as u32,
        t.espera_paso as u32 | (t.espera_mando as u32) << 16,
        lineas,
    ])
}

/// Los campos de las pantallas de dos jugadores que trae cada línea del volcado de `nativo_shell`, en el orden en
/// que se escriben.
pub const CAMPOS_DOS: [&str; 8] = [
    "limite",
    "armas",
    "escenario",
    "personajes",
    "fijados",
    "marcados",
    "jugar",
    "razon_dos",
];

/// Las pantallas de dos jugadores (F10b), campo a campo como [`CAMPOS_DOS`]: lo elegido (`g_MultLimit`,
/// `g_MultWeapons`, `g_MultStage` y los personajes, el del jugador 1 en los 16 bits de abajo), quién ha fijado el suyo
/// (un nibble por jugador), el uniforme que marca cada uno en `m_uniform` (como los personajes), las imágenes que se
/// ven del fondo de `m_play` (los bits 3 a 8, el ventilador; el 9 y el 10, el aviso) y `g_MultExitReason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DosShell(pub [u32; 8]);

fn leer_dos(l: &str) -> Result<Option<DosShell>, String> {
    if campo(l, CAMPOS_DOS[0]).is_none() {
        return Ok(None);
    }
    let mut v = [0; 8];
    for (k, d) in CAMPOS_DOS.iter().zip(&mut v) {
        *d = hex(l, k)?;
    }
    Ok(Some(DosShell(v)))
}

/// Las pantallas de dos jugadores del port como las vuelca el nativo.
fn dos_port(s: &Shell) -> DosShell {
    let pantalla = |n: &str| s.menus.pantallas.iter().find(|p| p.nombre == n);
    let par = |a: u32, b: u32| a | (b << 16);
    let marcado = |j: usize| {
        pantalla("m_uniform")
            .and_then(|p| p.elementos.get(j))
            .map_or(0, |e| e.opcion as u32)
    };
    let jugar = pantalla("m_play")
        .and_then(|p| p.fondo.as_ref())
        .map_or(0, |f| {
            (3..11)
                .filter(|&i| f.opciones.get(i).is_some_and(|o| !o.oculta))
                .fold(0, |v, i| v | 1u32 << i)
        });
    let (d, p) = (&s.dos, &s.dos.partida);
    let fijado = |j: usize| u32::from(d.fijados[j].is_some());
    DosShell([
        u32::from(p.limite),
        u32::from(p.armas),
        u32::from(p.escenario),
        par(p.personajes[0].into(), p.personajes[1].into()),
        fijado(0) | (fijado(1) << 4),
        par(marcado(0), marcado(1)),
        jugar,
        numero_de_razon(s.razon_dos),
    ])
}

/// Una razón de salida como la numera el original (`g_LevelExitReason`).
fn numero_de_razon(r: Razon) -> u32 {
    match r {
        Razon::Ganado => 0,
        Razon::Menu => 1,
        Razon::Titulo => 4,
        Razon::Hecho => 5,
    }
}

/// Lo que leyó `Pad_Update` de los dos mandos en un fotograma (F7): `g_PadBits2`, la conexión (`conectados`: un
/// nibble por mando, el primero abajo), el tipo (`g_PadType`, igual) y los sticks de cada uno (izquierdo x e y,
/// derecho x e y).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MandosShell {
    pub mando2: u16,
    pub conectados: u32,
    pub tipos: u32,
    pub sticks: [u8; 8],
}

impl MandosShell {
    /// Los dos mandos de la shell del port, con los botones del primero (`mando`).
    pub fn pads(&self, mando: u16) -> [PadShell; 2] {
        std::array::from_fn(|m| PadShell {
            conectado: (self.conectados >> (4 * m)) & 0xF != 0,
            tipo: ((self.tipos >> (4 * m)) & 0xF) as u8,
            botones: if m == 0 { mando } else { self.mando2 },
            sticks: [
                self.sticks[4 * m],
                self.sticks[4 * m + 1],
                self.sticks[4 * m + 2],
                self.sticks[4 * m + 3],
            ],
        })
    }
}

/// Las opciones del mando (F7): `g_CurPlayer`, los trece `s32` de `g_GameOpts` de `p1InvertY` (0xDC) a `p2Config`
/// (0x10C), los cuatro bloques de calibración (0x114 a 0x13C sin `p2DualShock`) y el estado de la calibración
/// (`calib`: `g_CalibStep`, `g_CalibStick` en el nibble siguiente y `g_CalibLeaving` en el otro).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlShell {
    pub jugador: u32,
    pub control: [u8; 0x34],
    pub calibracion: [u8; 0x28],
    pub calib: u32,
}

impl ControlShell {
    /// Los campos como se escriben y se comparan, en orden.
    fn campos(&self) -> [(&'static str, String); 4] {
        [
            ("jugador", format!("{:08X}", self.jugador)),
            ("control", bytes_hex(&self.control)),
            ("calibracion", bytes_hex(&self.calibracion)),
            ("calib", format!("{:08X}", self.calib)),
        ]
    }
}

fn leer_mandos(l: &str) -> Result<Option<MandosShell>, String> {
    if campo(l, "mando2").is_none() {
        return Ok(None);
    }
    Ok(Some(MandosShell {
        mando2: hex(l, "mando2")? as u16,
        conectados: hex(l, "conectados")?,
        tipos: hex(l, "tipos")?,
        sticks: leer_bytes(l, "sticks")?,
    }))
}

fn leer_control(l: &str) -> Result<Option<ControlShell>, String> {
    if campo(l, "control").is_none() {
        return Ok(None);
    }
    Ok(Some(ControlShell {
        jugador: hex(l, "jugador")?,
        control: leer_bytes(l, "control")?,
        calibracion: leer_bytes(l, "calibracion")?,
        calib: hex(l, "calib")?,
    }))
}

/// Las opciones del mando del port como las vuelca el nativo.
fn control_port(s: &Shell) -> ControlShell {
    let p = &s.progreso;
    let mut control = [0; 0x34];
    let mut v = Vec::new();
    for m in &p.mandos {
        for b in [m.invertir, m.ayuda, m.vibracion, m.rapida, m.zoom] {
            v.push(u32::from(b));
        }
    }
    v.push(u32::from(p.jugador_mando));
    v.extend(p.mandos.iter().map(|m| u32::from(m.config)));
    for (d, x) in control.chunks_mut(4).zip(v) {
        d.copy_from_slice(&x.to_le_bytes());
    }
    let mut calibracion = [0; 0x28];
    for (d, b) in calibracion
        .chunks_mut(10)
        .zip(p.mandos.iter().flat_map(|m| m.calibracion))
    {
        d.copy_from_slice(&b);
    }
    let c = &s.control;
    ControlShell {
        jugador: c.jugador as u32,
        control,
        calibracion,
        calib: u32::from(c.paso) | ((c.stick as u32) << 4) | (u32::from(c.saliendo) << 8),
    }
}

/// El nombre de la partida y la pantalla del nombre (F6): los once bytes de `GameOpts.name`, `g_PlayerNamed`, lo
/// tecleado (`g_PNameText`, once bytes, y `g_PNameLen`) y `g_SaveFromMission`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NombreShell {
    pub nombre: [u8; 11],
    pub con_nombre: u32,
    pub tecleado: [u8; 11],
    pub largo: u32,
    pub desde_mision: u32,
}

impl NombreShell {
    /// Los campos como se escriben y se comparan, en orden.
    fn campos(&self) -> [(&'static str, String); 5] {
        [
            ("nombre", bytes_hex(&self.nombre)),
            ("con_nombre", format!("{:08X}", self.con_nombre)),
            ("tecleado", bytes_hex(&self.tecleado)),
            ("largo", format!("{:08X}", self.largo)),
            ("desde_mision", format!("{:08X}", self.desde_mision)),
        ]
    }
}

fn bytes_hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

fn leer_bytes<const N: usize>(l: &str, k: &str) -> Result<[u8; N], String> {
    let v = campo(l, k).ok_or_else(|| format!("falta {k}"))?;
    let mut b = [0; N];
    if v.len() != 2 * N {
        return Err(format!("{k}: {v}"));
    }
    for (i, d) in b.iter_mut().enumerate() {
        *d = u8::from_str_radix(&v[2 * i..2 * i + 2], 16).map_err(|e| format!("{k}: {e}"))?;
    }
    Ok(b)
}

fn leer_nombre(l: &str) -> Result<Option<NombreShell>, String> {
    if campo(l, "nombre").is_none() {
        return Ok(None);
    }
    Ok(Some(NombreShell {
        nombre: leer_bytes(l, "nombre")?,
        con_nombre: hex(l, "con_nombre")?,
        tecleado: leer_bytes(l, "tecleado")?,
        largo: hex(l, "largo")?,
        desde_mision: hex(l, "desde_mision")?,
    }))
}

/// Los campos del progreso que trae cada línea del volcado de `nativo_shell` (`tools/nativo/FORMATO.md`), en
/// el orden en que se escriben.
pub const CAMPOS_PROGRESO: [&str; 16] = [
    "musica",
    "efectos",
    "estereo",
    "fondo",
    "en_curso",
    "niveles",
    "medallas",
    "trucos",
    "activos",
    "abiertos",
    "escenarios",
    "totales",
    "misiones",
    "sin_guardar",
    "razon",
    "nota",
];

/// El progreso de un fotograma, campo a campo como [`CAMPOS_PROGRESO`]: los volúmenes, el estéreo y el solo
/// ambiente; la misión en curso; el nivel en curso de cada misión (`niveles`, un nibble por misión); medallas,
/// trucos ganados y activos, lo desbloqueado y los escenarios; `totales` y `misiones`, las FNV-1a de los totales
/// de la partida y de los registros de las misiones; si hay algo sin guardar, la razón de salida del nivel
/// (`g_LevelExitReason`) y la nota de la evaluación (`g_OverallRating`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgresoShell(pub [u32; 16]);

fn campo<'a>(l: &'a str, k: &str) -> Option<&'a str> {
    l.split_whitespace()
        .find_map(|c| c.strip_prefix(k)?.strip_prefix('='))
}

fn hex(l: &str, k: &str) -> Result<u32, String> {
    let v = campo(l, k).ok_or_else(|| format!("falta {k}: {l}"))?;
    u32::from_str_radix(v, 16).map_err(|_| format!("{k}={v} no es hexadecimal"))
}

fn fnv(h: u32, v: u32, n: usize) -> u32 {
    (0..n).fold(h, |h, i| {
        (h ^ ((v >> (i * 8)) & 0xFF)).wrapping_mul(0x0100_0193)
    })
}

/// El progreso del port como lo vuelca el nativo (`suma_totales` y `suma_misiones` de
/// `tools/nativo/c/shell/arranque.c`).
fn progreso_port(s: &Shell) -> ProgresoShell {
    let p = &s.progreso;
    let mut t = 0x811C_9DC5;
    let z = &p.zonas;
    for v in [
        p.disparos,
        p.aciertos,
        p.recibidos,
        p.rotos,
        p.bajas,
        z.cabeza,
        z.torso,
        z.pieza8,
        z.piernas_a,
        z.brazos_a,
        z.piernas_b,
        z.brazos_b,
    ]
    .into_iter()
    .chain(p.bajas_arma)
    .chain([u32::from(p.foto_nueva), p.codigo_medalla])
    {
        t = fnv(t, v, 4);
    }
    let mut m = 0x811C_9DC5;
    for r in &p.misiones {
        for l in &r.niveles {
            for a in l.municion {
                m = fnv(m, a as u16 as u32, 2);
            }
            m = fnv(m, l.nota as u16 as u32, 2);
            m = fnv(m, l.salud as u32, 4);
            m = fnv(m, u32::from(l.abierto), 4);
        }
        m = fnv(m, u32::from(r.hecha), 4);
        m = fnv(m, u32::from(r.jugada), 4);
    }
    let niveles = p
        .nivel_de
        .iter()
        .enumerate()
        .fold(0u32, |a, (i, &n)| a | ((n as u32 & 0xF) << (28 - 4 * i)));
    ProgresoShell([
        u32::from(p.volumen_musica),
        u32::from(p.volumen_efectos),
        u32::from(p.sonido_mono),
        u32::from(p.solo_ambiente),
        p.mision as u32,
        niveles,
        p.medallas,
        p.trucos,
        p.trucos_activos,
        p.desbloqueado,
        p.escenarios,
        t,
        m,
        u32::from(s.sin_guardar),
        numero_de_razon(s.razon),
        s.nota() as i32 as u32,
    ])
}

/// Un nombre de pantalla o de elemento como se guarda en `grabaciones/oraculo` (los nombres salen de los
/// guiones del disco, que no entran en el repositorio): `#` y su FNV-1a de 32 bits.
pub fn cifrado(nombre: &str) -> String {
    let h = nombre.bytes().fold(0x811C_9DC5u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    format!("#{h:08X}")
}

/// La primera línea de un volcado filtrado: sus fotogramas iguales al anterior no se escriben ([`leer_nativo`]
/// los repite).
const REPETIDAS: &str = "# repetidas: un fotograma que falta es igual al anterior";

/// El volcado de `nativo_shell` sin nombres: cada pantalla y elemento, [`cifrado`], y solo los campos que se
/// comparan (lo que se guarda en `grabaciones/oraculo`). Un fotograma igual al anterior salvo en `paso` no se
/// escribe.
pub fn filtrar(texto: &str) -> Result<String, String> {
    let v = leer_nativo(texto)?;
    let mut t = format!("{REPETIDAS}\n");
    for (i, e) in v.iter().enumerate() {
        let igual = i > 0
            && i + 1 < v.len()
            && v[i - 1].paso + 1 == e.paso
            && EstadoShell {
                paso: e.paso,
                ..v[i - 1].clone()
            } == *e;
        if !igual {
            t.push_str(&linea_filtrada(e));
        }
    }
    Ok(t)
}

fn linea_filtrada(e: &EstadoShell) -> String {
    let c = |n: &str| {
        if n.starts_with('#') {
            n.to_string()
        } else {
            cifrado(n)
        }
    };
    let mut t = format!(
        "paso={:08X} menu={} cursor={} opcion={:08X} mision={:08X} nivel={:08X} hecho={:08X} mando={:08X}",
        e.paso,
        c(&e.menu),
        c(&e.cursor),
        e.opcion.unwrap_or(0xFFFF_FFFF),
        e.mision,
        e.nivel,
        u32::from(e.hecho),
        e.mando
    );
    if let Some(p) = &e.progreso {
        for (k, v) in CAMPOS_PROGRESO.iter().zip(p.0) {
            t.push_str(&format!(" {k}={v:08X}"));
        }
        t.push_str(&format!(" voz={:08X}", u32::from(e.voz)));
    }
    if let Some([g, s, d]) = e.galeria {
        t.push_str(&format!(
            " galeria={g:08X} diapositivas={s:08X} diapositiva={d:08X}"
        ));
    }
    if let Some(n) = &e.nombre {
        for (k, v) in n.campos() {
            t.push_str(&format!(" {k}={v}"));
        }
    }
    if let Some(m) = &e.mandos {
        t.push_str(&format!(
            " mando2={:08X} conectados={:08X} tipos={:08X} sticks={}",
            m.mando2,
            m.conectados,
            m.tipos,
            bytes_hex(&m.sticks)
        ));
    }
    if let Some(c) = &e.control {
        for (k, v) in c.campos() {
            t.push_str(&format!(" {k}={v}"));
        }
    }
    if let Some([c, v]) = e.titulo {
        t.push_str(&format!(" cuenta_titulo={c:08X} titulo={v:08X}"));
    }
    if let Some(d) = &e.dos {
        for (k, v) in CAMPOS_DOS.iter().zip(d.0) {
            t.push_str(&format!(" {k}={v:08X}"));
        }
    }
    if let Some(d) = &e.tarjeta {
        for (k, v) in CAMPOS_TARJETA.iter().zip(d.0) {
            t.push_str(&format!(" {k}={v:08X}"));
        }
    }
    if let Some(d) = &e.visible {
        for (k, v) in CAMPOS_VISIBLE.iter().zip(d.0) {
            t.push_str(&format!(" {k}={v:08X}"));
        }
    }
    t.push('\n');
    t
}

/// Las líneas de fotograma del volcado del nativo (sin la del paso 0, anterior a los menús, ni la de fin).
///
/// En un volcado filtrado ([`filtrar`]), los fotogramas que faltan entre dos líneas repiten la primera.
pub fn leer_nativo(texto: &str) -> Result<Vec<EstadoShell>, String> {
    let repetidas = texto.lines().next() == Some(REPETIDAS);
    let mut v: Vec<EstadoShell> = Vec::new();
    for l in texto.lines().filter(|l| l.starts_with("paso=")) {
        if repetidas && let Some(a) = v.last().cloned() {
            let paso = hex(l, "paso")?;
            for p in a.paso + 1..paso {
                v.push(EstadoShell {
                    paso: p,
                    ..a.clone()
                });
            }
        }
        let menu = campo(l, "menu").unwrap_or("-");
        if menu == "-" {
            continue;
        }
        let cursor = campo(l, "cursor").unwrap_or("-");
        let cursor = cursor
            .split_once(':')
            .map_or(cursor, |(_, n)| n)
            .to_string();
        let opcion = hex(l, "opcion")?;
        v.push(EstadoShell {
            paso: hex(l, "paso")?,
            menu: menu.to_string(),
            cursor,
            opcion: (opcion != 0xFFFF_FFFF).then_some(opcion),
            mision: hex(l, "mision")?,
            nivel: hex(l, "nivel")?,
            hecho: hex(l, "hecho")? != 0,
            mando: hex(l, "mando")? as u16,
            progreso: leer_progreso(l)?,
            voz: campo(l, "voz").is_some() && hex(l, "voz")? == 1,
            galeria: match campo(l, "galeria") {
                Some(_) => Some([
                    hex(l, "galeria")?,
                    hex(l, "diapositivas")?,
                    hex(l, "diapositiva")?,
                ]),
                None => None,
            },
            nombre: leer_nombre(l)?,
            mandos: leer_mandos(l)?,
            control: leer_control(l)?,
            titulo: match campo(l, "cuenta_titulo") {
                Some(_) => Some([hex(l, "cuenta_titulo")?, hex(l, "titulo")?]),
                None => None,
            },
            dos: leer_dos(l)?,
            tarjeta: leer_tarjeta(l)?,
            visible: leer_visible(l)?,
        });
    }
    if v.is_empty() {
        return Err("el volcado no tiene fotogramas de la shell".into());
    }
    Ok(v)
}

/// El progreso de una línea del volcado, si lo trae (`niveles` es hexadecimal como el resto).
fn leer_progreso(l: &str) -> Result<Option<ProgresoShell>, String> {
    if campo(l, "musica").is_none() {
        return Ok(None);
    }
    let mut v = [0; 16];
    for (k, d) in CAMPOS_PROGRESO.iter().zip(&mut v) {
        *d = hex(l, k)?;
    }
    Ok(Some(ProgresoShell(v)))
}

/// Un nombre como lo escribe el nativo: espacios y lo no imprimible, `_`.
fn nombre(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_graphic() { c } else { '_' })
        .collect()
}

/// Los dos mandos de un fotograma del nativo: los que leyó `Pad_Update` o, en los volcados de antes de F7, el
/// primero digital y conectado con `g_PadBits1` (el arnés sin ejes da un mando digital) y el segundo sin conectar.
fn pads(n: &EstadoShell) -> [PadShell; 2] {
    match &n.mandos {
        Some(m) => m.pads(n.mando),
        None => [PadShell::digital(n.mando), PadShell::default()],
    }
}

fn estado(s: &Shell, paso: u32, hecho: bool) -> EstadoShell {
    let p = &s.menus.pantallas[s.actual];
    let e = p.elementos.get(p.cursor);
    EstadoShell {
        paso,
        menu: nombre(&p.nombre),
        cursor: e.map_or("-".into(), |e| nombre(&e.nombre)),
        opcion: e.and_then(|e| (!e.opciones.is_empty()).then_some(e.opcion as u32)),
        mision: s.lanzado.mision as u32,
        nivel: s.lanzado.nivel as u32,
        hecho,
        mando: 0,
        progreso: Some(progreso_port(s)),
        voz: false,
        galeria: Some([
            s.galeria.serie as u32,
            s.galeria.diapositivas as u32,
            s.galeria.diapositiva as u32,
        ]),
        nombre: Some(NombreShell {
            nombre: s.progreso.nombre,
            con_nombre: u32::from(s.con_nombre),
            tecleado: s.jugador.texto,
            largo: s.jugador.largo as u32,
            desde_mision: u32::from(s.guardar_desde_mision()),
        }),
        mandos: None,
        control: Some(control_port(s)),
        titulo: Some([s.cuenta_titulo, u32::from(s.variante)]),
        dos: Some(dos_port(s)),
        tarjeta: Some(tarjeta_port(s)),
        visible: Some(visible_port(s)),
    }
}

/// La shell del port con los botones del nativo, fotograma a fotograma, hasta que lanza una partida o se
/// acaba el volcado.
///
/// La línea `n` del nativo la escribe el primer VSync tras contar el fotograma `n` (`tools/nativo/src/sistema.rs`,
/// `tick`): de ordinario el de `Gfx_EndFrame`, con el `Menu_RunFrame` del fotograma ya hecho. Un vídeo espera al
/// VSync mientras se reproduce, antes de que `MovieMenu_OnCommand` elija la pantalla siguiente: esa línea aún
/// tiene la pantalla del vídeo. El port da su [`Shell::paso`] con los botones de la línea `n` y se compara con la
/// misma línea; si el paso pidió un vídeo, con el estado de antes de acabarlo.
///
/// Con `vuelta` (el archivo de `--vuelta` de `nativo_shell`), la shell no arranca como al encender sino como al
/// volver de un nivel ([`vuelta`]).
pub fn port<R: std::io::Read + std::io::Seek>(
    disco: &mut disc::Disc<R>,
    nativo: &[EstadoShell],
    vuelta: Option<&str>,
) -> Result<Vec<EstadoShell>, String> {
    port_con(disco, nativo, vuelta, |_, _| {})
}

/// [`port`], dando a `visto` la shell tras cada paso (con lo que dibujó) y el paso del nativo.
pub fn port_con<R: std::io::Read + std::io::Seek>(
    disco: &mut disc::Disc<R>,
    nativo: &[EstadoShell],
    vuelta: Option<&str>,
    mut visto_paso: impl FnMut(&Shell, u32),
) -> Result<Vec<EstadoShell>, String> {
    let menus = game::shell::cargar(disco, 1)?;
    let mut s = Shell::new(menus);
    // Las contraseñas de la pantalla Enigma, como la aplicación (`g_Codes` de SHELL.BIN).
    s.contrasenas = game::shell::enigma::Contrasenas::leer(disco)?;
    if let Some(t) = vuelta {
        self::vuelta(&mut s, t)?;
    }
    let mut v = Vec::new();
    let mut voz = false;
    let mut bloques = vec![Bloque::Libre; BLOQUES];
    for n in nativo {
        // La voz que vigila el título suena si sonaba al acabar el fotograma anterior.
        s.voz_suena = voz;
        voz = n.voz;
        s.paso_con(&pads(n));
        visto_paso(&s, n.paso);
        let mut hecho = false;
        let mut visto = None;
        // El mensaje del nativo dice si la transferencia de este fotograma falla.
        let falla = |mensaje: i32| n.tarjeta.is_some_and(|t| t.0[1] == mensaje as u32);
        // Lo pedido puede encadenar otra petición (un vídeo que acaba en otro vídeo): se atiende hasta que no
        // quede nada.
        let mut salidas = std::mem::take(&mut s.salidas);
        for _ in 0..16 {
            let mut mas = false;
            for o in salidas {
                match o {
                    Salida::Video { .. } => {
                        visto.get_or_insert_with(|| estado(&s, n.paso, false));
                        s.video_acabado(false);
                        mas = true;
                    }
                    Salida::LeerTarjeta => {
                        s.tarjeta_leida(&bloques);
                        mas = true;
                    }
                    Salida::Cargar(b) => {
                        s.cargado(match &bloques[b] {
                            Bloque::Datos(d) if !falla(tarjeta::cargar::FALLO) => Progreso::leer(d),
                            _ => None,
                        });
                        mas = true;
                    }
                    Salida::Guardar(b) => {
                        let ok = !falla(tarjeta::guardar::FALLO);
                        if ok {
                            bloques[b] = Bloque::Datos(s.progreso.guardar());
                        }
                        s.guardado(ok);
                        mas = true;
                    }
                    Salida::Jugar(_) | Salida::JugarDos(_) => hecho = true,
                    _ => {}
                }
            }
            if !mas {
                break;
            }
            salidas = std::mem::take(&mut s.salidas);
        }
        v.push(visto.unwrap_or_else(|| estado(&s, n.paso, hecho)));
        if hecho {
            break;
        }
    }
    Ok(v)
}

/// Lee el archivo de `--vuelta` de `nativo_shell` (`tools/nativo/src/principal.rs`, `VUELTA`): pares «clave
/// valor», `#` comenta, valores decimales o `0x` hexadecimales. Devuelve cada clave con sus índices.
pub fn leer_vuelta(texto: &str) -> Result<Vec<(String, Vec<usize>, i64)>, String> {
    let mut v = Vec::new();
    for (n, l) in texto.lines().enumerate() {
        let l = l.split('#').next().unwrap_or("").trim();
        if l.is_empty() {
            continue;
        }
        let error = |m: &str| format!("vuelta, línea {}: {m}: {l}", n + 1);
        let (k, x) = l
            .split_once(char::is_whitespace)
            .ok_or_else(|| error("clave valor"))?;
        let x = x.trim();
        let x = match x.strip_prefix("0x") {
            Some(h) => i64::from_str_radix(h, 16),
            None => x.parse::<i64>(),
        }
        .map_err(|e| error(&e.to_string()))?;
        let mut partes = k.split('.');
        let nombre = partes.next().unwrap_or("").to_string();
        let ind = partes
            .map(|p| p.parse::<usize>().map_err(|e| error(&e.to_string())))
            .collect::<Result<Vec<_>, _>>()?;
        v.push((nombre, ind, x));
    }
    Ok(v)
}

/// Deja la shell del port como al volver de un nivel con lo que dice el archivo de `--vuelta` (lo que hace
/// `nat_shell_vuelta` en el nativo): una partida nueva con el progreso pedido, lo lanzado y el resultado, y
/// [`Shell::volver`] con él (ganado, `razon 0`) o sin él (abandonado desde la pausa, `razon 1`). Con `modo 2`, de una
/// partida a dos.
///
/// `con_nombre` es [`Shell::con_nombre`] (`g_PlayerNamed`).
pub fn vuelta(s: &mut Shell, texto: &str) -> Result<(), String> {
    use game::partida::ResultadoNivel;
    let mut r = ResultadoNivel {
        municion: vec![-1; 13],
        bajas_arma: vec![0; 13],
        cumplidos: 0,
        objetivos: 0,
        completo: false,
        salud: 0,
        estadisticas: Default::default(),
    };
    let (mut mision, mut nivel, mut razon, mut modo) = (0usize, 0usize, 0i64, 1i64);
    // `g_TitleCount` de antes del nivel: el del SLUS si no se da.
    let mut cuenta = game::shell::flujo::CUENTA_TITULO;
    s.progreso = Default::default();
    let mut razon_dos = Razon::Ganado;
    let p = &mut s.progreso;
    let dos = &mut s.dos.partida;
    for (k, ind, x) in leer_vuelta(texto)? {
        let u = x as u32;
        let i0 = ind.first().copied().unwrap_or(0);
        let i1 = ind.get(1).copied().unwrap_or(0);
        let fuera = || format!("vuelta: {k} {ind:?} fuera de rango");
        match k.as_str() {
            "mision" => mision = x as usize,
            "nivel" => nivel = x as usize,
            "razon" => razon = x,
            "modo" => modo = x,
            "completo" => r.completo = x != 0,
            "salud" => r.salud = x as i32,
            "objetivos" => r.objetivos = x as usize,
            "cumplidos" => r.cumplidos = x as usize,
            "disparos" => r.estadisticas.disparos = u,
            "aciertos" => r.estadisticas.aciertos = u,
            "recibidos" => r.estadisticas.recibidos = u,
            "rotos" => r.estadisticas.rotos = u,
            "bajas" => r.estadisticas.bajas = u,
            "medallas" => p.medallas = u,
            "trucos" => p.trucos = u,
            "codigo_medalla" => p.codigo_medalla = u,
            "sin_guardar" => s.sin_guardar = x != 0,
            "con_nombre" => s.con_nombre = x != 0,
            "cuenta_titulo" => cuenta = u,
            "parte" => *r.estadisticas.zonas.get_mut(i0).ok_or_else(fuera)? = u,
            "bajas_arma" => {
                *r.bajas_arma.get_mut(i0).ok_or_else(fuera)? = u;
                *r.estadisticas.bajas_arma.get_mut(i0).ok_or_else(fuera)? = u;
            }
            "municion" => *r.municion.get_mut(i0).ok_or_else(fuera)? = x as i16,
            "nota" => {
                p.misiones
                    .get_mut(i0)
                    .and_then(|m| m.niveles.get_mut(i1))
                    .ok_or_else(fuera)?
                    .nota = x as i16
            }
            "abierto" => {
                p.misiones
                    .get_mut(i0)
                    .and_then(|m| m.niveles.get_mut(i1))
                    .ok_or_else(fuera)?
                    .abierto = x != 0
            }
            "jugada" => p.misiones.get_mut(i0).ok_or_else(fuera)?.jugada = x != 0,
            "hecha" => p.misiones.get_mut(i0).ok_or_else(fuera)?.hecha = x != 0,
            "nivel_de" => *p.nivel_de.get_mut(i0).ok_or_else(fuera)? = x as usize,
            "limite" => dos.limite = x as u8,
            "armas" => dos.armas = x as u8,
            "escenario" => dos.escenario = x as u8,
            "personaje" => *dos.personajes.get_mut(i0).ok_or_else(fuera)? = x as u8,
            "razon_dos" => {
                let razones = [Razon::Ganado, Razon::Menu, Razon::Titulo, Razon::Hecho];
                razon_dos = razones
                    .into_iter()
                    .find(|&r| numero_de_razon(r) == u)
                    .ok_or_else(fuera)?;
            }
            _ => return Err(format!("vuelta: el port no sabe poner {k}")),
        }
    }
    // Lo lanzado, como lo deja `Game_SetLaunch`.
    p.mision = mision;
    p.nivel = nivel;
    *p.nivel_de
        .get_mut(mision)
        .ok_or("vuelta: misión fuera de rango")? = nivel;
    s.lanzado = game::shell::progreso::Lanzado { mision, nivel };
    s.de_campana = modo == 1;
    s.dos.lanzada = modo == 2;
    s.razon_dos = razon_dos;
    // El nativo arranca la vuelta con un solo `Shell_Init`, que suma uno a `g_TitleCount`; el port ya contó el de
    // [`Shell::new`] y [`Shell::volver`] cuenta otro.
    s.cuenta_titulo = cuenta;
    match razon {
        0 => s.volver(Some(r)),
        1 => s.volver(None),
        _ => return Err(format!("vuelta: el port no vuelve con la razón {razon}")),
    }
    Ok(())
}

/// Lo distinto: el primer fotograma y campo que no coinciden y la secuencia de pantallas de cada lado.
pub struct InformeShell {
    pub primera: Option<String>,
    /// Fotogramas con algún campo distinto.
    pub distintos: usize,
    /// La primera diferencia de cada fotograma distinto, en orden.
    pub diferencias: Vec<String>,
    pub fotogramas: usize,
    pub pantallas_nativo: Vec<String>,
    pub pantallas_port: Vec<String>,
}

impl InformeShell {
    /// El texto que se guarda en el `.estado` de `replay oraculo`.
    pub fn texto(&self) -> String {
        let mut t = format!(
            "fotogramas comparados: {}, distintos: {}\n",
            self.fotogramas, self.distintos
        );
        t.push_str(&format!(
            "primera diferencia: {}\n",
            self.primera.as_deref().unwrap_or("ninguna")
        ));
        t.push_str(&format!(
            "pantallas nativo: {}\n",
            self.pantallas_nativo.join(" ")
        ));
        t.push_str(&format!(
            "pantallas port: {}\n",
            self.pantallas_port.join(" ")
        ));
        t
    }
}

fn pantallas(v: &[EstadoShell]) -> Vec<String> {
    let mut r: Vec<String> = Vec::new();
    for e in v {
        if r.last() != Some(&e.menu) {
            r.push(e.menu.clone());
        }
    }
    r
}

/// El nombre del port, cifrado si el del nativo lo está.
fn como(nativo: &str, port: &str) -> String {
    if nativo.starts_with('#') && !port.starts_with('#') {
        cifrado(port)
    } else {
        port.to_string()
    }
}

fn diferencia(n: &EstadoShell, p: &EstadoShell) -> Option<String> {
    let campos: [(&str, String, String); 6] = [
        ("menu", n.menu.clone(), como(&n.menu, &p.menu)),
        ("cursor", n.cursor.clone(), como(&n.cursor, &p.cursor)),
        (
            "opcion",
            format!("{:?}", n.opcion),
            format!("{:?}", p.opcion),
        ),
        ("hecho", n.hecho.to_string(), p.hecho.to_string()),
        ("mision", n.mision.to_string(), p.mision.to_string()),
        ("nivel", n.nivel.to_string(), p.nivel.to_string()),
    ];
    let progreso = match (&n.progreso, &p.progreso) {
        (Some(a), Some(b)) => CAMPOS_PROGRESO
            .iter()
            .zip(a.0.iter().zip(b.0))
            .map(|(k, (x, y))| (*k, format!("{x:08X}"), format!("{y:08X}")))
            .collect(),
        _ => Vec::new(),
    };
    let galeria: Vec<(&str, String, String)> = match (n.galeria, p.galeria) {
        (Some(a), Some(b)) => ["galeria", "diapositivas", "diapositiva"]
            .into_iter()
            .zip(a.into_iter().zip(b))
            .map(|(k, (x, y))| (k, format!("{x:08X}"), format!("{y:08X}")))
            .collect(),
        _ => Vec::new(),
    };
    let nombre: Vec<(&str, String, String)> = match (&n.nombre, &p.nombre) {
        (Some(a), Some(b)) => a
            .campos()
            .into_iter()
            .zip(b.campos())
            .map(|((k, x), (_, y))| (k, x, y))
            .collect(),
        _ => Vec::new(),
    };
    let control: Vec<(&str, String, String)> = match (&n.control, &p.control) {
        (Some(a), Some(b)) => a
            .campos()
            .into_iter()
            .zip(b.campos())
            .map(|((k, x), (_, y))| (k, x, y))
            .collect(),
        _ => Vec::new(),
    };
    let titulo: Vec<(&str, String, String)> = match (n.titulo, p.titulo) {
        (Some(a), Some(b)) => ["cuenta_titulo", "titulo"]
            .into_iter()
            .zip(a.into_iter().zip(b))
            .map(|(k, (x, y))| (k, format!("{x:08X}"), format!("{y:08X}")))
            .collect(),
        _ => Vec::new(),
    };
    let dos: Vec<(&str, String, String)> = match (&n.dos, &p.dos) {
        (Some(a), Some(b)) => CAMPOS_DOS
            .into_iter()
            .zip(a.0.into_iter().zip(b.0))
            .map(|(k, (x, y))| (k, format!("{x:08X}"), format!("{y:08X}")))
            .collect(),
        _ => Vec::new(),
    };
    let tarjeta: Vec<(&str, String, String)> = match (&n.tarjeta, &p.tarjeta) {
        (Some(a), Some(b)) => CAMPOS_TARJETA
            .into_iter()
            .zip(a.0.into_iter().zip(b.0))
            .map(|(k, (x, y))| (k, format!("{x:08X}"), format!("{y:08X}")))
            .collect(),
        _ => Vec::new(),
    };
    let visible: Vec<(&str, String, String)> = match (&n.visible, &p.visible) {
        (Some(a), Some(b)) => CAMPOS_VISIBLE
            .into_iter()
            .zip(a.0.into_iter().zip(b.0))
            .map(|(k, (x, y))| (k, format!("{x:08X}"), format!("{y:08X}")))
            .collect(),
        _ => Vec::new(),
    };
    campos
        .into_iter()
        .chain(progreso)
        .chain(galeria)
        .chain(nombre)
        .chain(control)
        .chain(titulo)
        .chain(dos)
        .chain(tarjeta)
        .chain(visible)
        .find(|(_, a, b)| a != b)
        .map(|(k, a, b)| format!("fotograma {} campo {k}: nativo {a}, port {b}", n.paso))
}

/// Compara fotograma a fotograma (el port tiene como mucho tantos como el nativo): la primera diferencia
/// y cuántos fotogramas difieren.
pub fn comparar(nativo: &[EstadoShell], port: &[EstadoShell]) -> InformeShell {
    let difs: Vec<String> = nativo
        .iter()
        .zip(port)
        .filter_map(|(n, p)| diferencia(n, p))
        .collect();
    let mut primera = difs.first().cloned();
    let fotogramas = nativo.len().min(port.len());
    // Tras lanzar (`g_ShellDone`), el nativo aún cuenta un fotograma más antes de salir del bucle: su línea
    // sigue lanzada y no es una diferencia.
    let lanzado = port.last().is_some_and(|p| p.hecho);
    if primera.is_none()
        && port.len() < nativo.len()
        && !(lanzado && nativo[port.len()..].iter().all(|n| n.hecho))
    {
        let n = &nativo[port.len()];
        primera = Some(format!(
            "fotograma {}: el port lanzó la partida y el nativo sigue en {}",
            n.paso, n.menu
        ));
    }
    InformeShell {
        primera,
        distintos: difs.len(),
        diferencias: difs.clone(),
        fotogramas,
        pantallas_nativo: pantallas(nativo),
        pantallas_port: pantallas(port)
            .iter()
            .map(|m| como(nativo.first().map_or("", |n| n.menu.as_str()), m))
            .collect(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const VOLCADO: &str = "\
paso=00000000 semilla=00000000 menu=- cursor=- opcion=- hecho=00000000
paso=00000001 semilla=0 menu=m_a cursor=00000000:m_a_uno opcion=FFFFFFFF lanzar=0 mision=00000000 nivel=00000000 dificultad=0 hecho=00000000 opciones=0 mando=00000000
paso=00000002 semilla=0 menu=m_b cursor=00000001:m_b dos opcion=00000002 lanzar=1 mision=00000003 nivel=00000001 dificultad=0 hecho=00000001 opciones=0 mando=00000840
fin shell_entry volvió vsync=9 paso=00000002 menu=m_b
";

    #[test]
    fn lee_el_volcado_sin_la_linea_previa_ni_el_fin() {
        let v = leer_nativo(VOLCADO).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].cursor, "m_b");
        assert_eq!(v[1].opcion, Some(2));
        assert_eq!(
            (v[1].mision, v[1].nivel, v[1].hecho, v[1].mando),
            (3, 1, true, 0x840)
        );
        assert_eq!(v[0].opcion, None);
    }

    #[test]
    fn filtrar_cifra_los_nombres_y_se_vuelve_a_leer() {
        let f = filtrar(VOLCADO).unwrap();
        assert!(!f.contains("m_a"));
        let v = leer_nativo(&f).unwrap();
        assert_eq!(v[0].menu, cifrado("m_a"));
        assert_eq!(v[1].mando, 0x840);
        // Lo cifrado se compara con el nombre del port cifrado.
        let mut p = leer_nativo(VOLCADO).unwrap();
        assert!(comparar(&v, &p).primera.is_none());
        p[1].opcion = Some(1);
        let inf = comparar(&v, &p);
        assert_eq!(inf.distintos, 1);
        assert!(inf.primera.unwrap().contains("campo opcion"));
    }

    #[test]
    fn la_galeria_se_lee_se_filtra_y_se_compara() {
        let l = "paso=00000001 semilla=0 menu=m_gallery cursor=00000000:m_gallery_i_mission opcion=00000000 lanzar=0 mision=00000000 nivel=00000000 dificultad=0 hecho=00000000 opciones=0 mando=00000000 galeria=FFFFFFFF diapositivas=00000001 diapositiva=00000001\n";
        let v = leer_nativo(l).unwrap();
        assert_eq!(v[0].galeria, Some([0xFFFF_FFFF, 1, 1]));
        let f = leer_nativo(&filtrar(l).unwrap()).unwrap();
        assert_eq!(f[0].galeria, v[0].galeria);
        let mut p = v.clone();
        p[0].galeria = Some([2, 1, 1]);
        assert!(comparar(&v, &p).primera.unwrap().contains("campo galeria"));
        // Sin el campo en el nativo (los volcados de antes), no se compara.
        let viejo = leer_nativo(VOLCADO).unwrap();
        assert_eq!(viejo[0].galeria, None);
        let mut p = viejo.clone();
        p[0].galeria = Some([2, 1, 1]);
        assert!(comparar(&viejo, &p).primera.is_none());
    }

    #[test]
    fn el_nombre_se_lee_se_filtra_y_se_compara() {
        let l = "paso=00000001 semilla=0 menu=m_pname cursor=00000000:m_pname_i_keys opcion=00000012 lanzar=0 mision=00000000 nivel=00000000 dificultad=0 hecho=00000000 opciones=0 mando=00000000 nombre=4A494D4D590000544500 con_nombre=00000001 tecleado=4A494D4D59000000000000 largo=00000005 desde_mision=00000001\n";
        // Once bytes: el de `nombre` tiene diez y no vale.
        assert!(leer_nativo(l).is_err());
        let l = l.replace(
            "nombre=4A494D4D590000544500",
            "nombre=4A494D4D59000054450000",
        );
        let v = leer_nativo(&l).unwrap();
        let n = v[0].nombre.clone().unwrap();
        assert_eq!(&n.nombre, b"JIMMY\0\0TE\0\0");
        assert_eq!(&n.tecleado, b"JIMMY\0\0\0\0\0\0");
        assert_eq!((n.con_nombre, n.largo, n.desde_mision), (1, 5, 1));
        let f = leer_nativo(&filtrar(&l).unwrap()).unwrap();
        assert_eq!(f[0].nombre, v[0].nombre);
        for (campo, cambio) in [
            (
                "nombre",
                NombreShell {
                    nombre: [0; 11],
                    ..n.clone()
                },
            ),
            (
                "con_nombre",
                NombreShell {
                    con_nombre: 0,
                    ..n.clone()
                },
            ),
            (
                "tecleado",
                NombreShell {
                    tecleado: [0; 11],
                    ..n.clone()
                },
            ),
            (
                "largo",
                NombreShell {
                    largo: 4,
                    ..n.clone()
                },
            ),
            (
                "desde_mision",
                NombreShell {
                    desde_mision: 0,
                    ..n.clone()
                },
            ),
        ] {
            let mut p = v.clone();
            p[0].nombre = Some(cambio);
            let d = comparar(&v, &p).primera.unwrap();
            assert!(d.contains(&format!("campo {campo}:")), "{d}");
        }
        // Sin el campo en el nativo (los volcados de antes), no se compara.
        let viejo = leer_nativo(VOLCADO).unwrap();
        assert_eq!(viejo[0].nombre, None);
        let mut p = viejo.clone();
        p[0].nombre = Some(n);
        assert!(comparar(&viejo, &p).primera.is_none());
    }

    #[test]
    fn las_pantallas_de_dos_se_leen_se_filtran_y_se_comparan() {
        let l = "paso=00000001 semilla=0 menu=m_uniform cursor=00000000:m_uniform_player1 opcion=00000004 lanzar=0 mision=00000000 nivel=00000000 dificultad=0 hecho=00000000 opciones=0 mando=00000000 limite=00000006 armas=00000003 escenario=00000002 personajes=00020004 fijados=00000010 marcados=00020005 jugar=00000608 razon_dos=00000004\n";
        let v = leer_nativo(l).unwrap();
        let d = v[0].dos.unwrap();
        assert_eq!(d.0, [6, 3, 2, 0x2_0004, 0x10, 0x2_0005, 0x608, 4]);
        let f = leer_nativo(&filtrar(l).unwrap()).unwrap();
        assert_eq!(f[0].dos, v[0].dos);
        for (i, campo) in CAMPOS_DOS.iter().enumerate() {
            let mut p = v.clone();
            let mut otro = d;
            otro.0[i] += 1;
            p[0].dos = Some(otro);
            let dif = comparar(&v, &p).primera.unwrap();
            assert!(dif.contains(&format!("campo {campo}:")), "{dif}");
        }
        // Sin los campos en el nativo (los volcados de antes), no se comparan.
        let viejo = leer_nativo(VOLCADO).unwrap();
        assert_eq!(viejo[0].dos, None);
        let mut p = viejo.clone();
        p[0].dos = Some(d);
        assert!(comparar(&viejo, &p).primera.is_none());
    }

    #[test]
    fn el_port_que_lanza_antes_es_una_diferencia() {
        let v = leer_nativo(VOLCADO).unwrap();
        let inf = comparar(&v, &v[..1]);
        assert!(inf.primera.unwrap().contains("el port lanzó"));
    }

    #[test]
    fn los_mandos_del_volcado() {
        // Sin los campos de F7: el primero, digital y conectado; el segundo, sin conectar.
        let v = leer_nativo(VOLCADO).unwrap();
        let [a, b] = pads(&EstadoShell {
            mando: 0x0840,
            ..v[0].clone()
        });
        assert_eq!(a, PadShell::digital(0x0840));
        assert!(!b.conectado);
        // Con ellos: los dos, con su conexión, su tipo y sus sticks.
        // El AutoAim del jugador 1 (0xE0) a 1.
        let control = format!("{}01{}", "00".repeat(4), "00".repeat(0x34 - 5));
        let calibracion = "80800000FF00FFFF00FF".repeat(4);
        let l = format!(
            "paso=00000001 semilla=0 menu=m_ctrl cursor=00000000:m_ctrl_i_player_sel opcion=00000000 lanzar=0 \
             mision=00000000 nivel=00000000 dificultad=0 hecho=00000000 opciones=0 mando=00000040 mando2=00001000 \
             conectados=00000011 tipos=00000001 sticks=0102030405060708 jugador=00000001 control={control} \
             calibracion={calibracion} calib=00000101\n"
        );
        let e = &leer_nativo(&l).unwrap()[0];
        let [a, b] = pads(e);
        assert_eq!(
            (a.conectado, a.tipo, a.botones, a.sticks),
            (true, 1, 0x40, [1, 2, 3, 4])
        );
        assert_eq!(
            (b.conectado, b.tipo, b.botones, b.sticks),
            (true, 0, 0x1000, [5, 6, 7, 8])
        );
        let c = e.control.as_ref().unwrap();
        assert_eq!(
            (c.jugador, c.calib, c.control[4], c.calibracion[0]),
            (1, 0x101, 1, 0x80)
        );
        // Se filtra y se vuelve a leer igual.
        let f = filtrar(&format!("{l}{l}")).unwrap();
        assert_eq!(leer_nativo(&f).unwrap()[0].control, e.control);
        assert_eq!(leer_nativo(&f).unwrap()[0].mandos, e.mandos);
    }
}
