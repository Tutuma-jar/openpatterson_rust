//! El escenario de la simulación desde un nivel: las zonas de colisión de sus compartimentos y lo
//! que depende del nivel.

use assets::tsp::{Axis, FloorNode, Zone};
use sim::escenario::{Eje, Escalera, Escenario, Nodo, Tri, Zona};

use crate::nivel::Nivel;

/// El escenario del nivel: una zona por compartimento, en su orden (`g_Zones`; los que no tienen, con
/// una vacía para no mover los índices), y el ojo agachado más alto de la misión 5, nivel 4
/// (`Player_Update`).
pub fn escenario(nivel: &Nivel) -> Escenario {
    Escenario {
        zonas: nivel
            .tsps
            .iter()
            .map(|t| t.zone.as_ref().map(zona).unwrap_or_default())
            .collect(),
        escaleras: escaleras(nivel),
        ojo_agachado: if nivel.id == "5_4" {
            -0x96
        } else {
            sim::jugador::OJO_AGACHADO
        },
    }
}

/// `EntityDef.type` de una escalera de mano (decomp: ETYPE_LADDER).
const ETYPE_LADDER: u32 = 0x3011_B913;

/// Las escaleras de mano del nivel. Son entidades de clase 0, sin la parte de guion: su volumen
/// (`sizeX`, `sizeY`, `sizeZ` en +0x2A) se lee de la definición.
pub fn escaleras(nivel: &Nivel) -> Vec<Escalera> {
    let Some(ents) = nivel.bsd.entities.as_ref() else {
        return Vec::new();
    };
    ents.list
        .iter()
        .filter(|e| e.def.kind == ETYPE_LADDER)
        .filter_map(|e| {
            let r = &e.def.raw;
            let h = |o: usize| Some(i16::from_le_bytes([*r.get(o)?, *r.get(o + 1)?]));
            Some(Escalera {
                pos: [e.def.pos[0], e.def.pos[1], e.def.pos[2]],
                radio: h(0x2A)?,
                alto: h(0x2C)?,
                bajo: h(0x2E)?,
            })
        })
        .collect()
}

/// La zona de colisión de un TSP en los tipos de la simulación.
pub fn zona(z: &Zone) -> Zona {
    Zona {
        x0: z.x0,
        z0: z.z0,
        x1: z.x1,
        z1: z.z1,
        nodos: z
            .nodes
            .iter()
            .map(|n| match n {
                FloorNode::Leaf { indices, cell } => Nodo::Hoja {
                    desde: indices.start as u32,
                    cuenta: indices.len() as u32,
                    celda: *cell,
                },
                FloorNode::Split {
                    axis,
                    split,
                    lo,
                    hi,
                } => Nodo::Corte {
                    eje: match axis {
                        Axis::X => Eje::X,
                        Axis::Z => Eje::Z,
                    },
                    corte: *split,
                    lo: *lo as u32,
                    hi: *hi as u32,
                },
            })
            .collect(),
        indices: z.indices.clone(),
        vertices: z.vertices.iter().map(|v| [v.x, v.y, v.z]).collect(),
        normales: z.normals.iter().map(|v| [v.x, v.y, v.z]).collect(),
        tris: z
            .tris
            .iter()
            .map(|t| Tri {
                v: t.verts,
                normal: t.normal,
                d: t.d,
            })
            .collect(),
    }
}
