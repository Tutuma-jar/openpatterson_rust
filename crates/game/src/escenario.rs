//! El escenario de la simulación desde un nivel: las zonas de colisión de sus compartimentos y lo
//! que depende del nivel.

use assets::tsp::{Axis, FloorNode, Zone};
use sim::escenario::{Eje, Escenario, Nodo, Tri, Zona};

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
        ojo_agachado: if nivel.id == "5_4" {
            -0x96
        } else {
            sim::jugador::OJO_AGACHADO
        },
    }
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
