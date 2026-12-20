//! Carga de un nivel desde el disco: la escena (`.BSD`), las texturas y los sonidos (`.TAF`) y los compartimentos
//! (`.TSP`).

use std::io::{Read, Seek};

use assets::armas::Tables;
use assets::bsd::{Bsd, ObjDef};
use assets::dos_jugadores::Tables2p;
use assets::tim::Vram;
use assets::tsp::Tsp;
use assets::vab::Vab;
use disc::Disc;

/// `EntityDef.kind` del punto de inicio de un jugador (decomp: ETYPE_START, FindPlayerStart).
const ETYPE_START: u32 = 0x8877_B646;

/// Altura del ojo sobre la posición del jugador, en unidades del mundo (+Y abajo; decomp:
/// Camera_ResetOffsets, `CameraCtl.eyeHeight`).
pub const EYE_HEIGHT: i16 = -0xF0;

/// Un nivel cargado.
pub struct Nivel {
    /// `misión_nivel`, como en los nombres de archivo (`1_1`).
    pub id: String,
    pub bsd: Bsd,
    pub vram: Vram,
    /// Los compartimentos, del 1 a `SceneDef.num_files`.
    pub tsps: Vec<Tsp>,
    /// Las tablas de armas y recogibles de `LEVEL.BIN`.
    pub tablas: Tables,
    /// Las de `LEVEL2P.BIN` (recogibles de partida, límites, personajes y textos), que valen también
    /// en los niveles de la campaña para lo que suelta un jugador al morir.
    pub tablas2p: Tables2p,
    /// Si es un mapa de partida (`DATA\MSN12`; `main` carga LEVEL2P con la misión 11 o más), con los
    /// recogibles de LEVEL2P y las armas del juego elegido.
    pub partida: bool,
    /// El juego de armas de la partida (`g_MatchWeaponSet`): de sus recogibles salen los que tienen
    /// su número más uno en la variable 5, o 100.
    pub juego_armas: u8,
    /// Los bancos de sonido del `.TAF`, en el orden en que se cargan (`SceneDef_LoadSoundBanks`).
    pub bancos: Vec<Vab>,
}

/// `Match_CharacterName` (load_scene.c:860): el nombre del personaje del jugador `k` (`g_CharNames[g_MatchChar1]` o
/// `[g_MatchChar2]`); los demás jugadores llevan el de su paridad. Vacío si la tabla no lo tiene.
pub fn nombre_personaje(tablas2p: &Tables2p, personajes: [u8; 2], k: usize) -> String {
    tablas2p
        .char_names
        .get(usize::from(personajes[k % 2]))
        .cloned()
        .unwrap_or_default()
}

/// Los archivos (sin la extensión) de los dos personajes `personajes` y del juego de armas `armas` de un mapa de
/// partida con el banco de sonidos desde el que van los suyos: los que `LoadScene` de LEVEL2P carga detrás del
/// nivel (`LoadExtraObjDefs`, `SceneDef_LoadSoundBanks`). Pública para las pruebas del oráculo.
pub fn extras_partida(tablas2p: &Tables2p, armas: u8, personajes: [u8; 2]) -> [(String, usize); 3] {
    let char_file = |k: u8| {
        tablas2p
            .char_files
            .get(usize::from(k))
            .or(tablas2p.char_files.first())
            .cloned()
            .unwrap_or_default()
    };
    let set = tablas2p
        .weapon_sets
        .get(usize::from(armas))
        .or(tablas2p.weapon_sets.first())
        .cloned()
        .unwrap_or_default();
    [
        (
            format!("{}{}_p1", tablas2p.players_dir, char_file(personajes[0])),
            4,
        ),
        (
            format!("{}{}_p2", tablas2p.players_dir, char_file(personajes[1])),
            5,
        ),
        (format!("{}{set}", tablas2p.weapons_dir), 1),
    ]
}

/// El archivo del compartimento `n` (de 1 a `SceneDef.num_files`) de la escena `escena` (`SceneDef.name`):
/// el que lee `Compartment_LoadNow`. Pública para las pruebas del oráculo.
pub fn ruta_compartimento(escena: &str, n: i32) -> String {
    format!("{escena}{n}.tsp")
}

/// Instala en libgte la tabla de arcotangentes de `ratan2` leída del SLUS del disco (no sale de ninguna
/// fórmula: ver [`sim::trig::instalar_tabla_atan`]). La hace [`cargar_con`] antes de nada; se puede llamar
/// más veces.
pub fn instalar_libgte<R: Read + Seek>(disc: &mut Disc<R>) -> Result<(), String> {
    if sim::trig::tabla_atan_instalada() {
        return Ok(());
    }
    let path = disc
        .files()
        .into_iter()
        .map(|(p, _)| p)
        .find(|p| p.to_ascii_uppercase().starts_with("SLUS_"))
        .ok_or("no está el SLUS en el disco")?;
    let data = leer(disc, &path)?;
    let exe = assets::exe::PsxExe::parse(&data).map_err(|e| format!("{path}: {e}"))?;
    let img = exe.image();
    let off = img
        .offset(sim::trig::TABLA_ATAN_SLUS)
        .filter(|o| o + 2 * sim::trig::TABLA_ATAN_LARGO <= img.bytes.len())
        .ok_or_else(|| format!("{path}: sin la tabla de ratan2"))?;
    let t = std::array::from_fn(|i| {
        i16::from_le_bytes([img.bytes[off + 2 * i], img.bytes[off + 2 * i + 1]])
    });
    sim::trig::instalar_tabla_atan(t)
}

/// Los niveles del disco (`1_1`, `1_2`…), en orden de misión y nivel.
pub fn ids<R: Read + Seek>(disc: &Disc<R>) -> Vec<String> {
    let mut out: Vec<(u32, u32)> = disc
        .files()
        .into_iter()
        .filter_map(|(path, _)| {
            let parts: Vec<&str> = path.split('\\').collect();
            let [data, msn, lvl, file] = parts.as_slice() else {
                return None;
            };
            let m: u32 = msn.strip_prefix("MSN")?.parse().ok()?;
            let l: u32 = lvl.strip_prefix("LVL")?.parse().ok()?;
            (data.eq_ignore_ascii_case("DATA") && *file == format!("{m}_{l}.BSD")).then_some((m, l))
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out.into_iter().map(|(m, l)| format!("{m}_{l}")).collect()
}

pub(crate) fn leer<R: Read + Seek>(disc: &mut Disc<R>, path: &str) -> Result<Vec<u8>, String> {
    disc.read_file(path).map_err(|e| format!("{path}: {e}"))
}

/// La música del nivel `id` (`\data\msn<m>\lvl<l>\m<m>_<l>.vb`, `s_MusicVbPath`): ADPCM de la SPU
/// en crudo, sin cabecera, que suena en bucle a tono 0x800 (22 050 Hz).
pub fn musica<R: Read + Seek>(disc: &mut Disc<R>, id: &str) -> Result<Vec<i16>, String> {
    let (m, l) = id
        .split_once('_')
        .ok_or_else(|| format!("nivel no válido: {id}"))?;
    let path = format!(r"DATA\MSN{m}\LVL{l}\M{m}_{l}.VB");
    Ok(assets::adpcm::decode(&leer(disc, &path)?, false))
}

/// Una imagen del disco (`.TIM` de una sola imagen, como las de fin de nivel), en RGBA: ancho, alto y
/// píxeles.
pub fn imagen<R: Read + Seek>(
    disc: &mut Disc<R>,
    ruta: &str,
) -> Result<(u32, u32, Vec<u8>), String> {
    let ruta = ruta.trim_start_matches(['\\', '/']);
    let (tim, _) =
        assets::tim::Tim::parse(&leer(disc, ruta)?).map_err(|e| format!("{ruta}: {e}"))?;
    let mut rgba = tim.to_rgba(0);
    // Pantalla fija: sin transparencia.
    for p in rgba.chunks_exact_mut(4) {
        p[3] = 255;
    }
    Ok((tim.width() as u32, tim.height() as u32, rgba))
}

/// La imagen de fin del nivel `id` (`Level_ShowEndScreen`): victoria al acabar 9_4, éxito con los
/// objetivos principales cumplidos y fracaso sin ellos. Su ruta, de [`assets::armas::Tables::end_tims`].
/// También el color de su barra de carga (`g_ScreenColor`).
pub fn imagen_de_fin<'a>(
    tablas: &'a assets::armas::Tables,
    id: &str,
    completo: bool,
) -> Option<(&'a str, [u8; 3])> {
    let (k, color) = match (completo, id) {
        (true, "9_4") => (0, [0x9B, 0x60, 0x27]),
        (true, _) => (1, [0xC5, 0x58, 0x0A]),
        (false, _) => (2, [0xA3, 0x3F, 0x30]),
    };
    tablas.end_tims.get(k).map(|s| (s.as_str(), color))
}

/// La imagen de salir al menú (`Level_ShowEndScreen(EXIT_MENU)`, «return») y el color de su barra.
pub fn imagen_de_salida(tablas: &assets::armas::Tables) -> Option<(&str, [u8; 3])> {
    tablas
        .end_tims
        .get(3)
        .map(|s| (s.as_str(), [0x4F, 0x4C, 0x5E]))
}

/// Carga el nivel `id` (`1_1`); un mapa de partida, con el primer juego de armas y los dos primeros
/// personajes por defecto ([`cargar_con`]).
pub fn cargar<R: Read + Seek>(disc: &mut Disc<R>, id: &str) -> Result<Nivel, String> {
    let o = sim::OpcionesPartida::default();
    cargar_con(disc, id, &o)
}

/// Si `id` es un mapa de partida: de la misión 11 en adelante (`main` del SLUS carga LEVEL2P con
/// `GameOpts.mission >= 11`).
pub fn es_partida(id: &str) -> bool {
    id.split_once('_')
        .and_then(|(m, _)| m.parse::<u32>().ok())
        .is_some_and(|m| m >= 11)
}

/// Carga el nivel `id` (`1_1`) con las opciones de la partida `o`: con el truco de texturas
/// ([`sim::grabacion::truco::TAF`]), la variante 1 de su `.TAF`. En un mapa de partida (`LoadScene` de
/// LEVEL2P), además, el juego de armas `o.armas` (`g_MatchWeaponSet`: sus texturas, su banco de sonidos
/// en el 1 y sus `ObjDef`) y los bancos de voz de los personajes `o.personajes` en el 4 y el 5 (los
/// `_p1` y `_p2`).
pub fn cargar_con<R: Read + Seek>(
    disc: &mut Disc<R>,
    id: &str,
    o: &sim::OpcionesPartida,
) -> Result<Nivel, String> {
    let (armas, personajes) = (o.armas, o.personajes);
    instalar_libgte(disc)?;
    let (m, l) = id
        .split_once('_')
        .ok_or_else(|| format!("nivel no válido: {id} (se espera misión_nivel, como 1_1)"))?;
    let dir = format!("DATA\\MSN{m}\\LVL{l}");

    let path = format!("{dir}\\{id}.BSD");
    let mut bsd = Bsd::parse(&leer(disc, &path)?).map_err(|e| format!("{path}: {e}"))?;
    bsd.inherit();

    // Texturas y sonidos: la variante 0, o la 1 con el truco de texturas alternativas (`level_entry`,
    // main_loop.c:1005: `g_TafVariant`; `LoadScene`, load_scene.c:592: `{id}{variante}.TAF`). Sus bancos de
    // sonido no son iguales en casi ningún nivel: la variante va en el arranque, como la simulación.
    let variante = u8::from(o.trucos & sim::grabacion::truco::TAF != 0);
    let path = format!("{dir}\\{id}{variante}.TAF");
    let taf = assets::taf::Taf::parse(&leer(disc, &path)?).map_err(|e| format!("{path}: {e}"))?;
    let mut bancos = taf.banks;
    let mut vram = Vram::new();
    for tim in &taf.tims {
        vram.put(tim);
    }
    let path = "LEVEL2P.BIN";
    let exe = leer(disc, path)?;
    let tablas2p = assets::exe::Overlay::parse(&exe)
        .and_then(|ov| Tables2p::read(&ov.image()))
        .map_err(|e| format!("{path}: {e}"))?;
    let partida = es_partida(id);
    if partida {
        // Los dos personajes (bancos 4 y 5) y el juego de armas (banco 1), como `LoadScene`.
        let extras = extras_partida(&tablas2p, armas, personajes);
        for (base, banco) in &extras {
            let path = format!("{base}.TAF");
            let t =
                assets::taf::Taf::parse(&leer(disc, &path)?).map_err(|e| format!("{path}: {e}"))?;
            for tim in &t.tims {
                vram.put(tim);
            }
            // `SceneDef_LoadSoundBanks(…, banco)`: sus bancos desde ese número.
            for (k, b) in t.banks.into_iter().enumerate() {
                let n = banco + k;
                if bancos.len() <= n {
                    bancos.resize_with(n + 1, assets::vab::Vab::vacio);
                }
                bancos[n] = b;
            }
        }
        // `LoadExtraObjDefs`: los modelos de los personajes y de las armas, detrás de los del nivel.
        for (base, _) in &extras {
            let path = format!("{base}.BSD");
            let extra = Bsd::parse(&leer(disc, &path)?).map_err(|e| format!("{path}: {e}"))?;
            bsd.anadir_extra(extra);
        }
        bsd.inherit();
    }

    let scene = &bsd.scene;
    let mut tsps = Vec::new();
    for n in 1..=scene.num_files.max(0) {
        let path = ruta_compartimento(&scene.name, n);
        tsps.push(Tsp::parse(&leer(disc, &path)?).map_err(|e| format!("{path}: {e}"))?);
    }
    let path = "LEVEL.BIN";
    let exe = leer(disc, path)?;
    let tablas = assets::exe::Overlay::parse(&exe)
        .and_then(|ov| Tables::read(&ov.image()))
        .map_err(|e| format!("{path}: {e}"))?;
    Ok(Nivel {
        id: id.to_string(),
        bsd,
        vram,
        tsps,
        tablas,
        tablas2p,
        partida,
        juego_armas: armas,
        bancos,
    })
}

impl Nivel {
    /// Dónde empieza el jugador `jugador`: posición de su entidad de inicio (la de `ETYPE_START` con
    /// `var5` igual a su número, `FindPlayerStart`) y sus ángulos (4096 por vuelta).
    pub fn inicio(&self, jugador: usize) -> Option<([i16; 3], [i16; 3])> {
        let ents = self.bsd.entities.as_ref()?;
        ents.list.iter().find_map(|e| {
            let d = &e.def;
            let var5 = d.script.as_ref().map(|s| s.var5);
            (d.kind == ETYPE_START && var5.and_then(|v| usize::try_from(v).ok()) == Some(jugador))
                .then_some((
                    [d.pos[0], d.pos[1], d.pos[2]],
                    [d.rot[0], d.rot[1], d.rot[2]],
                ))
        })
    }

    /// Centro de la caja de todos los compartimentos, por si no hay inicio.
    pub fn centro(&self) -> [i16; 3] {
        let mut min = [i32::MAX; 3];
        let mut max = [i32::MIN; 3];
        for node in self.tsps.iter().filter_map(|t| t.nodes.first()) {
            for i in 0..3 {
                min[i] = min[i].min(i32::from(node.min[i]));
                max[i] = max[i].max(i32::from(node.max[i]));
            }
        }
        if min[0] > max[0] {
            return [0; 3];
        }
        [0, 1, 2].map(|i| ((min[i] + max[i]) / 2) as i16)
    }
}

/// Si el modelo tiene esqueleto: animaciones, huesos y malla con piel.
pub fn tiene_esqueleto(def: &ObjDef) -> bool {
    def.anim.is_some() && def.bones.is_some() && def.skin_mesh.is_some()
}

/// Cuántos fotogramas tiene la animación número `anim` del modelo.
pub fn fotogramas(bsd: &Bsd, def: &ObjDef, anim: usize) -> usize {
    def.anim
        .as_ref()
        .and_then(|a| *a.get(anim)?)
        .and_then(|i| bsd.anims.get(i))
        .map_or(0, |pa| pa.frames(&bsd.anim_keys).len())
}

/// Un objeto del escenario que se dibuja.
pub struct Objeto {
    /// Su entidad en la lista de la escena.
    pub entidad: usize,
    /// Es un objeto del escenario (clases 2 y 6): existe mientras su guion lo tiene creado.
    pub del_escenario: bool,
    /// Id de su `ObjDef`.
    pub def: u32,
    pub pos: [i16; 3],
    pub rot: [i16; 3],
    /// Un enemigo: se le puede disparar.
    pub blanco: Option<sim::entidad::Blanco>,
}

/// Los modelos de casco del equipo de un enemigo (`MODEL_HELMET`, `MODEL_HELMET2`).
const CASCOS: [u32; 2] = [0x8A52_2920, 0xAA17_14FE];

impl Nivel {
    /// Los objetos del escenario y los enemigos: las entidades de las clases 2, 3 y 6 con el primer
    /// `ObjDef` de su lista, el que crean (en los enemigos, los demás son su equipo).
    pub fn objetos(&self) -> Vec<Objeto> {
        use assets::bsd::ClassExt;
        let Some(ents) = &self.bsd.entities else {
            return Vec::new();
        };
        ents.list
            .iter()
            .enumerate()
            .filter_map(|(entidad, e)| {
                let d = &e.def;
                let (ClassExt::Prop { obj_defs, .. } | ClassExt::Enemy { obj_defs, .. }) =
                    &d.script.as_ref()?.class
                else {
                    return None;
                };
                let del_escenario = matches!(&d.script.as_ref()?.class, ClassExt::Prop { .. });
                let blanco = match &d.script.as_ref()?.class {
                    ClassExt::Enemy {
                        health,
                        drop_amount,
                        drop_kind,
                        ..
                    } => Some(sim::entidad::Blanco {
                        vida: i32::from(*health) << 16,
                        casco: obj_defs.iter().skip(1).any(|k| CASCOS.contains(k)),
                        muerto: false,
                        suelta: *drop_kind,
                        cantidad: *drop_amount,
                    }),
                    _ => None,
                };
                Some(Objeto {
                    entidad,
                    del_escenario,
                    def: *obj_defs.first()?,
                    pos: [d.pos[0], d.pos[1], d.pos[2]],
                    rot: [d.rot[0], d.rot[1], d.rot[2]],
                    blanco,
                })
            })
            .collect()
    }
}
