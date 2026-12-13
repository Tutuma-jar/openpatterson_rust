//! El estado del port en un paso con los nombres de campo del nativo (`tools/nativo/FORMATO.md`).
//!
//! Solo entran los campos del port cuyo equivalente en el decomp está claro (lo dicen sus
//! comentarios: `Obj.vel`, `Obj.speed`…): los de los adaptadores [`ObjJugador`] y [`ObjEnemigo`]
//! ([`crate::adaptador`]), que es donde las tandas añaden los que vayan cuadrando; lo que no está en
//! ellos no se compara.
//!
//! Los objetos del port no tienen el handle del nativo: van en una lista con su tipo (`TYPE_*`),
//! su orden de alta dentro del tipo y su posición, y el comparador los empareja con los del nativo
//! ([`crate::comparar`]). Al escribir la traza del port se llaman `obj[port:TIPO:K]`.

use std::collections::BTreeMap;

use sim::Mundo;
use sim::escenario::{ClaseActor, Escenario};
use sim::proyectil::{Clase, Tirador};

use crate::adaptador::{Adaptador, CtlJugador, ObjEnemigo, ObjJugador};

use crate::traza::Estado;

/// `TYPE_SOLDIER` y `TYPE_DOG` (`level.h`).
pub const TYPE_SOLDIER: u32 = 0x1402;
pub const TYPE_DOG: u32 = 0x1405;

/// Los demás tipos que vuelca el port (fase N3): proyectiles, recogibles, explosiones y objetos del escenario
/// (`level.h`).
pub const TYPE_PICKUP: u32 = 0x65;
pub const TYPE_EXPLOSION: u32 = 0x31;
pub const TYPE_ROCKET: u32 = 0x13F1;
pub const TYPE_GRENADE: u32 = 0x13F3;
pub const TYPE_ENEMY_BULLET: u32 = 0x13F4;
pub const TYPE_BULLET: u32 = 0x13F6;
pub const TYPE_PELLET: u32 = 0x13F7;

/// Los tipos de objeto que el port vuelca (y que el comparador empareja): soldados y perros; proyectiles,
/// recogibles y explosiones; y los objetos del escenario (`TYPE_PROP` 0x1770 a `TYPE_BOX2` 0x177A, el tipo de su
/// `ObjDef`).
pub const TIPOS: [u32; 20] = [
    TYPE_SOLDIER,
    TYPE_DOG,
    TYPE_PICKUP,
    TYPE_EXPLOSION,
    TYPE_ROCKET,
    TYPE_GRENADE,
    TYPE_ENEMY_BULLET,
    TYPE_BULLET,
    TYPE_PELLET,
    0x1770,
    0x1771,
    0x1772,
    0x1773,
    0x1774,
    0x1775,
    0x1776,
    0x1777,
    0x1778,
    0x1779,
    0x177A,
];

/// Las globales: `g_TickCount`, la semilla de `rand` y las estadísticas del nivel que el port lleva
/// ([`sim::estadisticas::Estadisticas`]).
pub const GLOBALES: [&str; 8] = [
    "g.g_TickCount",
    "rand.semilla",
    "g.g_LevelShots",
    "g.g_LevelHits",
    "g.g_LevelHitsTaken",
    "g.g_LevelMelee",
    "g.g_LevelKills",
    "g.g_LevelPropsBroken",
];

/// Los campos de los objetos que no son soldados ni perros: posición (16.16) y, en los del escenario, salud.
pub const CAMPOS_OTROS: [&str; 4] = ["pos.x", "pos.y", "pos.z", "health"];

/// Un objeto del port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjPort {
    /// `TYPE_*`.
    pub tipo: u32,
    /// Su orden de alta entre los del mismo tipo (0 el primero).
    pub orden: usize,
    /// Posición (16.16), para emparejar cuando no cuadra el orden.
    pub pos: [i32; 3],
    /// Los campos de [`ObjEnemigo`], con su nombre dentro del objeto (`pos.x`).
    pub campos: BTreeMap<String, String>,
}

/// El estado del port en un paso.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EstadoPort {
    /// Las globales y el jugador, con el nombre completo del nativo.
    pub globales: BTreeMap<String, String>,
    pub objetos: Vec<ObjPort>,
}

/// El estado de `m` sin los objetos del escenario (su tipo está en el [`Escenario`]: [`estado_con`]).
pub fn estado(m: &Mundo) -> EstadoPort {
    estado_con(m, None)
}

/// Un objeto de posición `pos` (16.16) y, si acaso, salud.
fn otro(tipo: u32, orden: &mut BTreeMap<u32, usize>, pos: [i32; 3], salud: Option<i32>) -> ObjPort {
    let k = orden.entry(tipo).or_default();
    let mut campos: BTreeMap<String, String> = ["x", "y", "z"]
        .iter()
        .zip(pos)
        .map(|(c, v)| (format!("pos.{c}"), v.to_string()))
        .collect();
    if let Some(s) = salud {
        campos.insert("health".into(), s.to_string());
    }
    let o = ObjPort {
        tipo,
        orden: *k,
        pos,
        campos,
    };
    *k += 1;
    o
}

/// Los campos del `PlayerCtl` de LEVEL2P que se comparan: los de la mira.
const MIRA_2P: [&str; 4] = ["crossX", "crossY", "crossRangeX", "crossRangeY"];

/// El estado de `m`; con `esc`, también los objetos del escenario.
pub fn estado_con(m: &Mundo, esc: Option<&Escenario>) -> EstadoPort {
    let mut g = BTreeMap::new();
    g.insert("g.g_TickCount".into(), m.paso.to_string());
    g.insert("rand.semilla".into(), m.rand.estado().to_string());
    let e = &m.estadisticas;
    for (k, v) in [
        ("g.g_LevelShots", e.disparos),
        ("g.g_LevelHits", e.aciertos),
        ("g.g_LevelHitsTaken", e.recibidos),
        ("g.g_LevelMelee", e.golpes),
        ("g.g_LevelKills", e.bajas),
        ("g.g_LevelPropsBroken", e.rotos),
    ] {
        g.insert(k.into(), v.to_string());
    }
    if m.entidad_jugador(0).is_some() {
        for (k, v) in ObjJugador::leer(m).0 {
            g.insert(format!("jugador.obj.{k}"), v.to_string());
        }
        // El `PlayerCtl` de LEVEL; el de LEVEL2P es otra estructura, con los mismos nombres: de él, la
        // mira del jugador 0.
        let dos = m.jugadores.len() > 1;
        for (k, v) in CtlJugador::leer(m).0 {
            if !dos || MIRA_2P.contains(&k.as_str()) {
                g.insert(format!("jugador.ctl.{k}"), v.to_string());
            }
        }
    }
    let mut objetos = Vec::new();
    let mut cuenta: BTreeMap<u32, usize> = BTreeMap::new();
    for en in &m.enemigos {
        let tipo = match en.clase {
            ClaseActor::Soldado => TYPE_SOLDIER,
            ClaseActor::Perro => TYPE_DOG,
        };
        let orden = cuenta.entry(tipo).or_default();
        objetos.push(ObjPort {
            tipo,
            orden: *orden,
            pos: [en.c.pos.x.0, en.c.pos.y.0, en.c.pos.z.0],
            campos: ObjEnemigo::leer(en)
                .0
                .into_iter()
                .map(|(k, v)| (k, v.to_string()))
                .collect(),
        });
        *orden += 1;
    }
    let p3 = |v: &sim::fijo::Vec3Fx| [v.x.0, v.y.0, v.z.0];
    for p in &m.proyectiles {
        let tipo = match (p.clase, p.tirador) {
            (Clase::Bala, Tirador::Jugador(_)) => TYPE_BULLET,
            (Clase::Bala, Tirador::Enemigo(_)) => TYPE_ENEMY_BULLET,
            (Clase::Perdigon, _) => TYPE_PELLET,
            (Clase::Cohete, _) => TYPE_ROCKET,
            (Clase::Granada, _) => TYPE_GRENADE,
        };
        objetos.push(otro(tipo, &mut cuenta, p3(&p.pos), None));
    }
    for r in &m.recogibles {
        objetos.push(otro(TYPE_PICKUP, &mut cuenta, p3(&r.pos), None));
    }
    for x in &m.explosiones {
        objetos.push(otro(TYPE_EXPLOSION, &mut cuenta, p3(&x.pos), None));
    }
    if let Some(esc) = esc {
        for o in &m.objetos {
            let (Some(d), Some(en)) = (
                esc.objetos.get(usize::from(o.def)),
                m.entidades.get(o.entidad),
            ) else {
                continue;
            };
            let tipo = d.tipo as u32;
            if TIPOS.contains(&tipo) {
                objetos.push(otro(tipo, &mut cuenta, p3(&en.pos), Some(o.vida)));
            }
        }
    }
    EstadoPort {
        globales: g,
        objetos,
    }
}

impl EstadoPort {
    /// El nombre de la región de un objeto en la traza del port.
    pub fn region(o: &ObjPort) -> String {
        format!("obj[port:{:04X}:{}]", o.tipo, o.orden)
    }

    /// Como [`Estado`] de una traza, para escribirla con [`crate::traza::Escritor`].
    pub fn a_estado(&self) -> Estado {
        let mut e = Estado {
            campos: self.globales.clone(),
            ..Default::default()
        };
        if self.globales.contains_key("jugador.obj.pos.x") {
            e.regiones.insert("jugador.obj".into());
        }
        for o in &self.objetos {
            let r = Self::region(o);
            e.campos.insert(format!("{r}.type"), o.tipo.to_string());
            for (k, v) in &o.campos {
                e.campos.insert(format!("{r}.{k}"), v.clone());
            }
            e.regiones.insert(r);
        }
        e
    }
}

/// Si el campo `clave` de la traza del nativo es de los que vuelca el port (o hace falta para
/// emparejar los objetos: `obj[H].type` y su posición): con esto se filtran las trazas que se guardan
/// en el repo.
pub fn comparable(clave: &str) -> bool {
    if GLOBALES.contains(&clave) {
        return true;
    }
    if let Some(campo) = clave.strip_prefix("jugador.obj.") {
        return ObjJugador::campos().iter().any(|c| c.nombre == campo);
    }
    if let Some(campo) = clave.strip_prefix("jugador.ctl.") {
        return CtlJugador::campos().iter().any(|c| c.nombre == campo);
    }
    match clave.strip_prefix("obj[").and_then(|r| r.split_once("].")) {
        Some((h, campo)) => {
            !h.contains('.')
                && (campo == "type"
                    || CAMPOS_OTROS.contains(&campo)
                    || ObjEnemigo::campos().iter().any(|c| c.nombre == campo))
        }
        None => false,
    }
}
