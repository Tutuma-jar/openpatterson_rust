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
use sim::escenario::ClaseActor;

use crate::adaptador::{Adaptador, ObjEnemigo, ObjJugador};

use crate::traza::Estado;

/// `TYPE_SOLDIER` y `TYPE_DOG` (`level.h`).
pub const TYPE_SOLDIER: u32 = 0x1402;
pub const TYPE_DOG: u32 = 0x1405;

/// Los tipos de objeto que el port vuelca (y que el comparador empareja).
pub const TIPOS: [u32; 2] = [TYPE_SOLDIER, TYPE_DOG];

/// Las globales: `g_TickCount` y la semilla de `rand`.
pub const GLOBALES: [&str; 2] = ["g.g_TickCount", "rand.semilla"];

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

/// El estado de `m`.
pub fn estado(m: &Mundo) -> EstadoPort {
    let mut g = BTreeMap::new();
    g.insert("g.g_TickCount".into(), m.paso.to_string());
    g.insert("rand.semilla".into(), m.rand.estado().to_string());
    if m.entidad_jugador(0).is_some() {
        for (k, v) in ObjJugador::leer(m).0 {
            g.insert(format!("jugador.obj.{k}"), v.to_string());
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
    match clave.strip_prefix("obj[").and_then(|r| r.split_once("].")) {
        Some((h, campo)) => {
            !h.contains('.')
                && (campo == "type" || ObjEnemigo::campos().iter().any(|c| c.nombre == campo))
        }
        None => false,
    }
}
