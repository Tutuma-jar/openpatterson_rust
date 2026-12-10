//! El escenario de la simulación desde un nivel: las zonas de colisión de sus compartimentos y lo
//! que depende del nivel.

use assets::bsd::{Bsd, ClassExt, ObjDef};
use assets::tsp::{Axis, FloorNode, Zone};
use sim::anim::{Modelo, Programa};
use sim::armas::{DefArma, ParteJugador};
use sim::escenario::{Caja, Eje, Escalera, Escenario, ModeloGolpe, Nodo, Parte, Tri, Zona};
use sim::fijo::Vec3Fx;
use sim::recogible::{ClaseRecogible, Efecto};

use crate::nivel::Nivel;

/// El escenario del nivel: una zona por compartimento, en su orden (`g_Zones`; los que no tienen, con
/// una vacía para no mover los índices), las escaleras, las cajas de los objetos fijos y el ojo agachado más alto de la misión 5, nivel 4
/// (`Player_Update`), y dónde aparece cada jugador que entra con la partida ya empezada.
pub fn escenario(nivel: &Nivel) -> Escenario {
    let mut esc = Escenario {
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
        inicios: (0..crate::partida::JUGADORES_MAX)
            .map(|j| crate::partida::inicio(nivel, j))
            .collect(),
        armas: armas(nivel),
        golpes: golpes(nivel),
        recogibles: recogibles(nivel),
        ..Default::default()
    };
    esc.cajas = cajas(nivel, &esc);
    esc
}

/// Las clases de recogible (`g_PickupKinds`) con la esfera de límites de su modelo
/// (`Pickup_Create`: el medio de la caja y la mitad de su lado mayor más 15).
pub fn recogibles(nivel: &Nivel) -> Vec<ClaseRecogible> {
    use assets::armas::PickupEffect;
    nivel
        .tablas
        .pickups
        .iter()
        .map(|k| {
            let def = nivel.bsd.obj_def(k.model);
            let (centro, radio) = def.map_or(([0; 3], 0x1E >> 1), |d| {
                let (a, b) = (d.corners[0], d.corners[7]);
                let l: [i32; 3] =
                    std::array::from_fn(|i| (i32::from(b[i]) - i32::from(a[i])).abs());
                (
                    std::array::from_fn(|i| (i32::from(a[i]) + (l[i] >> 1)) as i16),
                    (l[0].max(l[1]).max(l[2]) + 0x1E) >> 1,
                )
            });
            ClaseRecogible {
                tipo: k.kind,
                modelo: def.map(|d| d.id),
                efecto: match k.effect {
                    PickupEffect::Health(i) => {
                        Efecto::Salud(sim::recogible::SALUD[usize::from(i).min(2)])
                    }
                    PickupEffect::Ammo(t) => Efecto::Municion(t),
                    PickupEffect::Message => Efecto::Mensaje,
                },
                centro,
                radio,
            }
        })
        .collect()
}

/// Las piezas de golpe de los modelos de los enemigos, con el centro de cada una en cada fotograma de
/// cada animación (`Obj_CalcHitPoints` sin la matriz del objeto): el punto medio de sus dos
/// articulaciones más el desplazamiento girado con la primera, o el punto fijo.
pub fn golpes(nivel: &Nivel) -> Vec<ModeloGolpe> {
    let bsd = &nivel.bsd;
    let Some(ents) = &bsd.entities else {
        return Vec::new();
    };
    let mut out: Vec<ModeloGolpe> = Vec::new();
    for e in &ents.list {
        let Some(ClassExt::Enemy { obj_defs, .. }) = e.def.script.as_ref().map(|s| &s.class) else {
            continue;
        };
        let Some(&id) = obj_defs.first() else {
            continue;
        };
        if out.iter().any(|g| g.id == id) {
            continue;
        }
        let Some(def) = bsd.obj_def(id) else {
            continue;
        };
        if def.parts.is_empty() || !crate::nivel::tiene_esqueleto(def) {
            continue;
        }
        let n = def.anim.as_ref().map_or(0, Vec::len);
        let centros = (0..n)
            .map(|a| {
                (0..crate::nivel::fotogramas(bsd, def, a))
                    .map(|f| centros(bsd, def, a, f))
                    .collect()
            })
            .collect();
        out.push(ModeloGolpe {
            id,
            partes: def
                .parts
                .iter()
                .map(|p| Parte {
                    clase: p.kind,
                    radio: p.radius,
                })
                .collect(),
            centros,
        });
    }
    out
}

/// Los centros de las piezas de `def` en el fotograma `frame` de su animación número `anim`.
fn centros(bsd: &Bsd, def: &ObjDef, anim: usize, frame: usize) -> Vec<[i16; 3]> {
    use assets::bsd::pose::{frame_pose, quat_matrix, skin};
    let pose = (|| {
        let pa = bsd.anims.get((*def.anim.as_ref()?.get(anim)?)?)?;
        let frames = pa.frames(&bsd.anim_keys);
        let pose = frame_pose(frames, frame)?;
        let r = frames[frame].root;
        let set = bsd.skin_vert_sets.get(def.skin_verts?)?;
        let s = skin(&bsd.bones, def.bones?, &pose, [r.x, r.y, r.z], set);
        Some((pose, s.joints))
    })();
    def.parts
        .iter()
        .map(|p| {
            let o = [p.offset[0], p.offset[1], p.offset[2]];
            match p.joint0 {
                0xFFFE | 0xFFFF => o,
                j0 => {
                    let Some((pose, joints)) = &pose else {
                        return [0; 3];
                    };
                    let punto = |j: u16| joints.get(usize::from(j)).copied().flatten();
                    let (Some(a), Some(b)) = (punto(j0), punto(p.joint1)) else {
                        return [0; 3];
                    };
                    let w = match pose.get(usize::from(j0)) {
                        Some(&q) if o != [0; 3] => {
                            let m = quat_matrix(q);
                            m.map(|r| {
                                ((0..3).map(|k| r[k] * i32::from(o[k])).sum::<i32>() >> 12) as i16
                            })
                        }
                        _ => [0; 3],
                    };
                    std::array::from_fn(|k| {
                        w[k].wrapping_add(((i32::from(a[k]) + i32::from(b[k])) >> 1) as i16)
                    })
                }
            }
        })
        .collect()
}

/// `ObjDef.type` de los modelos del jugador (`TYPE_PLAYER`).
const TYPE_PLAYER: i32 = 1;

/// Las ranuras de arma del nivel (`LoadScene`, `g_SlotWeapons`): cada modelo del jugador de la escena,
/// en su orden, que sea el de un arma de la tabla; con la munición de partida nueva (−1, sin ella).
pub fn armas(nivel: &Nivel) -> Vec<DefArma> {
    let bsd = &nivel.bsd;
    bsd.obj_defs
        .iter()
        .filter(|d| d.kind == TYPE_PLAYER)
        .filter_map(|d| {
            let k = nivel.tablas.weapon_by_def(d.id)?;
            let w = &nivel.tablas.weapons[k];
            Some(DefArma {
                tipo: k as u8,
                modelo: d.id,
                espera: w.fire_delay,
                municion: -1,
                municion_max: w.ammo_max,
                cargador: w.clip_size,
                trasera: w.rear_joint,
                punta: w.tip_joint,
                zoom: w.aim_zoom,
                banderas: w.flags,
                dano: w.damage,
                fogonazo_hueso: w.flash_joint,
                fogonazo_pos: w.flash_pos,
                anim: modelo(bsd, d),
                partes: d
                    .parts
                    .iter()
                    .map(|p| ParteJugador {
                        clase: p.kind,
                        radio: p.radius,
                        junta: p.joint0,
                        offset: [p.offset[0], p.offset[1], p.offset[2]],
                    })
                    .collect(),
            })
        })
        .collect()
}

/// Los programas de animación de un modelo y lo que duran sus animaciones de pose, para la simulación.
pub fn modelo(bsd: &Bsd, def: &ObjDef) -> Modelo {
    let Some(f) = &def.anim_file else {
        return Modelo::default();
    };
    let n = def.anim.as_ref().map_or(0, Vec::len);
    Modelo {
        programas: f
            .anims
            .iter()
            .map(|a| Programa {
                clases: a.classes,
                prob: a.chance,
                ordenes: a.cmds.clone(),
            })
            .collect(),
        primera: f.first_anim as i16,
        fotogramas: (0..n)
            .map(|i| u16::try_from(crate::nivel::fotogramas(bsd, def, i)).unwrap_or(u16::MAX))
            .collect(),
        num_disparadores: def.triggers.len(),
    }
}

/// Tipos de objeto (`ObjDef.type`) con caja de choque (decomp: TYPE_PROP, TYPE_SOLID_PROP, TYPE_BOX,
/// TYPE_BOX2). TYPE_BREAKABLE y TYPE_BOX_GHOST no chocan.
const TYPE_PROP: i32 = 0x1770;
const TYPE_SOLID_PROP: i32 = 0x1776;
const TYPE_BOX: i32 = 0x1777;
const TYPE_BOX2: i32 = 0x177A;

/// Las cajas de choque de los objetos fijos del nivel, con el escenario `esc` ya con sus zonas.
///
/// - Los objetos con modelo (`Prop_Create`, `SolidProp_Create`) usan las esquinas 0 y 7 de su
///   definición; las cajas sin modelo (`BoxProp_Create`), el tamaño de la entidad centrado en ella.
/// - Un `TYPE_PROP` a menos de 55 del suelo se pone en él: el original lo hace en la definición de la
///   entidad al crearlo, así que vale desde que el objeto se vuelve a crear.
/// - Se crean todas al empezar y no se borran fuera de la vista, y un `TYPE_SOLID_PROP` se queda en la
///   pose inicial (no corre su programa de animación).
pub fn cajas(nivel: &Nivel, esc: &Escenario) -> Vec<Caja> {
    let Some(ents) = nivel.bsd.entities.as_ref() else {
        return Vec::new();
    };
    ents.list
        .iter()
        .filter_map(|e| {
            let d = &e.def;
            let (ClassExt::Prop { obj_defs, .. } | ClassExt::Enemy { obj_defs, .. }) =
                &d.script.as_ref()?.class
            else {
                return None;
            };
            let def = nivel.bsd.obj_def(*obj_defs.first()?)?;
            let s = d.script.as_ref()?.size;
            let mut pos = [d.pos[0], d.pos[1], d.pos[2]];
            let rot = [d.rot[0], d.rot[1], d.rot[2]];
            let esquina = |c: [i16; 4]| [c[0], c[1], c[2]];
            let (a, b) = match def.kind {
                TYPE_PROP | TYPE_SOLID_PROP => (esquina(def.corners[0]), esquina(def.corners[7])),
                TYPE_BOX | TYPE_BOX2 => {
                    let h = s.map(|t| (i32::from(t).abs() >> 1) as i16);
                    (h.map(|t| -t), h)
                }
                _ => return None,
            };
            if def.kind == TYPE_PROP
                && let Some(f) = sim::suelo::suelo(esc, Vec3Fx::de_unidades(pos))
                && (i32::from(pos[1]) - f.altura).abs() < 0x37
            {
                pos[1] = f.altura as i16;
            }
            Some(Caja::new(pos, rot, a, b))
        })
        .collect()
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
