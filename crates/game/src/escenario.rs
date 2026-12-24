//! El escenario de la simulación desde un nivel: las zonas de colisión de sus compartimentos y lo
//! que depende del nivel.

use assets::bsd::{Bsd, ClassExt, ObjDef};
use assets::tsp::{Axis, FloorNode, TexAnimMode, Zone};
use sim::anim::{Modelo, Programa};
use sim::armas::{DefArma, ParteJugador};
use sim::escenario::{
    ArmaEnemigo, Caja, Camino, ClaseActor, DefObjeto, DefSoldado, Eje, Escalera, Escenario, Foto,
    JUNTAS, Junta, ModeloActor, ModeloCamara, ModeloGolpe, Nodo, Parte, PuntoEscena, Suelta, Tri,
    Zona,
};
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
        texturas: nivel
            .tsps
            .iter()
            .enumerate()
            .flat_map(|(z, t)| {
                t.tex_anims
                    .iter()
                    .map(move |a| sim::escenario::AnimTextura {
                        zona: z as u16,
                        id: a.id,
                        modo: match a.mode {
                            TexAnimMode::Once => 0,
                            TexAnimMode::Scatter => 1,
                            TexAnimMode::Loop => 2,
                            TexAnimMode::PingPong => 3,
                            TexAnimMode::Other(v) => v,
                        },
                        fotogramas: a.frames.len() as u16,
                    })
            })
            .collect(),
        ojo_agachado: if nivel.id == "5_4" || nivel.partida {
            -0x96
        } else {
            sim::jugador::OJO_AGACHADO
        },
        altura_agachado: if nivel.partida {
            sim::jugador::ALTURA_AGACHADO_PARTIDA
        } else {
            sim::jugador::ALTURA_AGACHADO
        },
        inicios: (0..crate::partida::JUGADORES_MAX)
            .map(|j| crate::partida::inicio(nivel, j))
            .collect(),
        armas: armas(nivel),
        golpes: golpes(nivel),
        recogibles: recogibles(nivel),
        actores: actores(nivel),
        camara: camara(nivel),
        soldados: soldados(nivel),
        armas_enemigo: armas_enemigo(nivel),
        sueltas: sueltas(nivel),
        puntos: puntos(nivel),
        caminos: nivel
            .bsd
            .paths
            .iter()
            .map(|p| Camino {
                clave: p.key,
                puntos: p.points.iter().map(|q| q.pos).collect(),
            })
            .collect(),
        ..Default::default()
    };
    let (mision, n) = mision_nivel(&nivel.id);
    esc.mision = mision;
    esc.banco_alarma_truco = nivel
        .bsd
        .obj_defs
        .iter()
        .find(|d| d.id == sim::escenario::MODELO_ALARMA_TRUCO)
        .map_or(0, |d| i32::from(d.sound_bank));
    esc.nivel = n;
    (esc.cajas, esc.objetos) = cajas(nivel, &esc);
    esc.guion = guion(nivel, &esc);
    esc.duraciones = duraciones(nivel);
    esc.partida = partida(nivel);
    municion_inicial(nivel, &mut esc);
    esc
}

/// Las variables de clase (19 en adelante) que leen los guiones (`Script_PushVarClass2`…`6`): número,
/// desplazamiento en la definición, bytes y si es sin signo.
const VARS_CLASE: [&[(u8, usize, u8, bool)]; 7] = [
    &[],
    &[],
    &[
        (19, 0x58, 0, false),
        (20, 0x5E, 2, false),
        (21, 0x59, 1, false),
        (23, 0x64, 4, true),
        (24, 0x5A, 1, false),
        (25, 0x5B, 1, false),
        (26, 0x5C, 1, false),
        (27, 0x68, 4, true),
        (28, 0x5D, 1, false),
    ],
    &[
        (19, 0x58, 0, false),
        (20, 0x68, 2, false),
        (21, 0x59, 1, false),
        (23, 0x78, 4, true),
        (24, 0x5F, 1, false),
        (25, 0x60, 1, false),
        (26, 0x61, 1, false),
        (27, 0x7C, 4, true),
        (28, 0x62, 1, false),
        (29, 0x5A, 1, false),
        (30, 0x63, 1, false),
        (31, 0x5B, 1, false),
        (32, 0x64, 1, false),
        (33, 0x5C, 1, false),
        (34, 0x6A, 2, false),
        (35, 0x65, 1, false),
        (36, 0x66, 1, false),
        (37, 0x5D, 1, false),
        (38, 0x6C, 2, false),
        (39, 0x6E, 2, false),
        (40, 0x5E, 1, false),
        (41, 0x70, 2, false),
    ],
    &[
        (19, 0x58, 0, false),
        (20, 0x5E, 2, false),
        (21, 0x59, 1, false),
        (22, 0x60, 4, true),
        (23, 0x64, 4, true),
        (24, 0x5A, 1, false),
        (25, 0x5B, 1, false),
        (26, 0x5C, 1, false),
    ],
    &[(19, 0x58, 4, true)],
    &[
        (19, 0x58, 0, false),
        (20, 0x5E, 2, false),
        (21, 0x59, 1, false),
        (23, 0x64, 4, true),
        (24, 0x5A, 1, false),
        (25, 0x5B, 1, false),
        (26, 0x5C, 1, false),
        (27, 0x68, 4, true),
        (28, 0x5D, 1, false),
        (29, 0x6C, 4, true),
    ],
];

/// Los guiones del nivel (`SceneDef.msgTable`), sus entidades y los volúmenes de cada celda.
pub fn guion(nivel: &Nivel, esc: &Escenario) -> sim::guion::Datos {
    use sim::guion::{Crea, Datos, DefEntidad, DefGuion};
    let bsd = &nivel.bsd;
    let Some(t) = &bsd.msg_table else {
        return Datos::default();
    };
    let entidades = bsd.entities.as_ref().map_or_else(Vec::new, |ents| {
        ents.list
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let d = &e.def;
                let mut x = DefEntidad {
                    tipo: d.kind,
                    clase: d.klass,
                    pos: [d.pos[0], d.pos[1], d.pos[2]],
                    rot: [d.rot[0], d.rot[1], d.rot[2]],
                    guion: -1,
                    guion_objeto: -1,
                    ..DefEntidad::default()
                };
                let Some(s) = &d.script else {
                    // Las de clase 0 también tienen volumen (+0x28 la forma, +0x2A el tamaño): el
                    // fin de nivel se gana al entrar en él (`Entity_OnPlayerEnter`).
                    let h = |o: usize| {
                        d.raw
                            .get(o..o + 2)
                            .map_or(0, |b| i16::from_le_bytes([b[0], b[1]]))
                    };
                    x.forma = h(0x28);
                    x.tam = [h(0x2A), h(0x2C), h(0x2E)];
                    return x;
                };
                x.forma = s.var0;
                x.tam = s.size;
                x.var4 = s.var4;
                x.var5 = s.var5;
                x.var18 = s.var18;
                x.bits = s.bits;
                x.banderas = s.script_flags;
                x.al_entrar_jugador = s.on_enter_player.clone();
                x.al_salir_jugador = s.on_leave_player.clone();
                x.al_entrar_otro = s.on_enter_other.clone();
                x.al_salir_otro = s.on_leave_other.clone();
                x.al_actuar = s.on_action.clone();
                x.etiquetas = s.tags.clone();
                x.guion = s.script;
                let r = &d.raw;
                let b = |o: usize| r.get(o).copied().unwrap_or(0);
                x.vars = VARS_CLASE
                    .get(d.klass.clamp(0, 6) as usize)
                    .copied()
                    .unwrap_or(&[])
                    .iter()
                    .map(|&(n, o, k, u)| {
                        let v = match k {
                            0 => i32::from(b(o) & 1),
                            1 => i32::from(b(o)),
                            2 => i32::from(i16::from_le_bytes([b(o), b(o + 1)])),
                            _ => i32::from_le_bytes([b(o), b(o + 1), b(o + 2), b(o + 3)]),
                        };
                        (n, v, u)
                    })
                    .collect();
                match &s.class {
                    ClassExt::Enemy { script, .. } => {
                        x.guion_objeto = *script;
                        if let Some(k) = esc
                            .soldados
                            .iter()
                            .position(|q| usize::from(q.entidad) == i)
                        {
                            x.crea = Crea::Soldado(k as u16);
                        }
                    }
                    ClassExt::Pickup {
                        script,
                        amount,
                        kind,
                        ..
                    } => {
                        x.guion_objeto = *script;
                        if let Some(c) = esc.clase_recogible(*kind)
                            && del_juego_de_armas(nivel, s)
                        {
                            x.crea = Crea::Recogible {
                                clase: c,
                                cantidad: *amount,
                                reaparece: reaparece(s),
                            };
                        }
                    }
                    ClassExt::Prop { script, .. } => {
                        x.guion_objeto = *script;
                        if let Some(o) =
                            esc.objetos.iter().position(|o| usize::from(o.entidad) == i)
                        {
                            x.crea = Crea::Objeto(o as u16);
                        }
                    }
                    _ => {}
                }
                x
            })
            .collect()
    });
    let celdas = bsd
        .property_sets
        .as_ref()
        .map_or_else(Vec::new, |p| p.iter().map(|s| s.ents.clone()).collect());
    Datos {
        mensajes: t.count,
        guiones: t
            .scripts
            .iter()
            .map(|g| {
                g.as_ref().map(|g| DefGuion {
                    manejadores: g.handlers.clone(),
                    bytes: g.bytes.clone(),
                })
            })
            .collect(),
        entidades,
        celdas,
    }
}

/// Si el recogible de la entidad `s` sale con el juego de armas de la partida
/// (`Pickup_CreateForEntity`: la variable 5 es su número más uno, o 100). En la campaña, todos.
pub fn del_juego_de_armas(nivel: &Nivel, s: &assets::bsd::ScriptLists) -> bool {
    !nivel.partida || s.var5 == 100 || i32::from(s.var5) == i32::from(nivel.juego_armas) + 1
}

/// Los pasos que tarda en reaparecer el recogible de la entidad `s` tras cogerse: los de su variable
/// 18 si vuelve a salir (bit 3, `ENTITYDEF_RESPAWNS`).
pub fn reaparece(s: &assets::bsd::ScriptLists) -> Option<u16> {
    (s.bits & 8 != 0).then_some(s.var18 as u16)
}

/// La esfera de límites de un recogible con el modelo `d` (`Pickup_Create`): el medio de la caja y la
/// mitad de su lado mayor más 15.
fn limites_recogible(d: &ObjDef) -> ([i16; 3], i32) {
    let (a, b) = (d.corners[0], d.corners[7]);
    let l: [i32; 3] = std::array::from_fn(|i| (i32::from(b[i]) - i32::from(a[i])).abs());
    (
        std::array::from_fn(|i| (i32::from(a[i]) + (l[i] >> 1)) as i16),
        (l[0].max(l[1]).max(l[2]) + 0x1E) >> 1,
    )
}

/// Las clases de recogible (`g_PickupKinds`) con la esfera de límites de su modelo
/// (`Pickup_Create`: el medio de la caja y la mitad de su lado mayor más 15).
pub fn recogibles(nivel: &Nivel) -> Vec<ClaseRecogible> {
    use assets::armas::PickupEffect;
    if nivel.partida {
        return recogibles_partida(nivel);
    }
    nivel
        .tablas
        .pickups
        .iter()
        .map(|k| {
            let def = nivel.bsd.obj_def(k.model);
            let (centro, radio) = def.map_or(([0; 3], 0x1E >> 1), limites_recogible);
            ClaseRecogible {
                tipo: k.kind,
                modelo: def.map(|d| d.id),
                efecto: match k.effect {
                    // `pickup_kind` solo da `Health` a las clases 0, 1 y 2.
                    PickupEffect::Health(i) => Efecto::Salud(
                        sim::recogible::salud_de_la_clase(i).unwrap_or(sim::recogible::SALUD[2]),
                    ),
                    PickupEffect::Ammo(t) => Efecto::Municion(t),
                    PickupEffect::Message => Efecto::Mensaje,
                },
                centro,
                radio,
                cantidad: 0,
                anuncio: -1,
            }
        })
        .collect()
}

/// Las clases de recogible de la partida (el `g_PickupKinds` de LEVEL2P): lo que se suelta, la salud
/// (la parte de la llena que da `Powerup_InitHealth`: `>> (8 − param)`), la munición, los
/// potenciadores y la munición inicial de las armas.
fn recogibles_partida(nivel: &Nivel) -> Vec<ClaseRecogible> {
    use assets::dos_jugadores::clase;
    nivel
        .tablas2p
        .pickups
        .iter()
        .map(|k| {
            let def = nivel.bsd.obj_def(k.model);
            let (centro, radio) = def.map_or(([0; 3], 0x1E >> 1), limites_recogible);
            let efecto = match k.class {
                clase::SUELTA => Efecto::Suelta,
                clase::SALUD => {
                    Efecto::Salud(sim::armas::VIDA_PARTIDA >> (8 - u32::from(k.param.min(8))))
                }
                clase::MUNICION => Efecto::Municion(k.param as u8),
                clase::MUNICION_INICIAL => Efecto::MunicionInicial,
                c => match sim::partida::Poder::de_clase(c) {
                    Some(p) => Efecto::Potenciador(p, k.param as u8),
                    None => Efecto::MunicionInicial,
                },
            };
            ClaseRecogible {
                tipo: k.kind,
                modelo: def.map(|d| d.id),
                efecto,
                centro,
                radio,
                cantidad: k.ammo,
                anuncio: i16::try_from(k.announce).unwrap_or(-1),
            }
        })
        .collect()
}

/// Lo de la partida del nivel: si es un mapa de partida, los límites de LEVEL2P y los puntos de
/// salida (`ETYPE_SPAWN`).
fn partida(nivel: &Nivel) -> sim::partida::DefPartida {
    let salidas = nivel.bsd.entities.as_ref().map_or_else(Vec::new, |ents| {
        ents.list
            .iter()
            .filter(|e| e.def.kind == sim::partida::TIPO_SALIDA)
            .map(|e| sim::partida::Salida {
                pos: [e.def.pos[0], e.def.pos[1], e.def.pos[2]],
                rot: [e.def.rot[0], e.def.rot[1], e.def.rot[2]],
            })
            .collect()
    });
    sim::partida::DefPartida {
        activa: nivel.partida,
        limites_bajas: nivel.tablas2p.kill_limits,
        limites_tiempo: nivel.tablas2p.time_limits,
        salidas,
        cuerpos: if nivel.partida {
            MODELOS_CUERPO.map(|m| cuerpo(nivel, m))
        } else {
            Default::default()
        },
        modelos: if nivel.partida {
            MODELOS_CUERPO.map(|m| modelo_cuerpo(&nivel.bsd, m).unwrap_or_default())
        } else {
            Default::default()
        },
    }
}

/// Los modelos del cuerpo visible del primer y del segundo jugador (`Player_Init` de LEVEL2P, según
/// `g_BodyInitCount`: el primero que se crea, el par).
pub const MODELOS_CUERPO: [u32; 2] = [0xB945_37A4, 0x96FE_167F];

/// Las animaciones del cuerpo (`g_BodyAnims`) con el modelo `modelo`: su animación de pose, su último
/// fotograma (`poseAnims[anim]->numFrames − 1`) y la raíz de cada fotograma. Sin el modelo, ninguna.
fn cuerpo(nivel: &Nivel, modelo: u32) -> Vec<sim::partida::AnimCuerpo> {
    let bsd = &nivel.bsd;
    let Some(def) = bsd.obj_def(modelo) else {
        return Vec::new();
    };
    nivel
        .tablas2p
        .body_anims
        .iter()
        .map(|b| {
            let pose = def
                .anim
                .as_ref()
                .and_then(|a| a.get(usize::from(b.anim)).copied().flatten())
                .and_then(|i| bsd.anims.get(i));
            let frames = pose.map_or(1, |a| i32::from(a.num_frames));
            let raices = pose.map_or_else(Vec::new, |a| {
                a.frames(&bsd.anim_keys)
                    .iter()
                    .map(|f| [f.root.x, f.root.y, f.root.z])
                    .collect()
            });
            sim::partida::AnimCuerpo {
                pose: b.anim,
                ultimo: frames - 1,
                // Las del cuerpo muerto tienen la velocidad fija.
                rapidez: b.fixed_speed.max(0),
                mueve: (b.fixed_speed < 0).then_some(sim::partida::Mueve {
                    clase: b.speed_kind,
                    factor: b.factor,
                    escala: b.speed_scale,
                }),
                banderas: b.flags,
                raices,
            }
        })
        .collect()
}

/// El modelo `id` del cuerpo visible: todos los fotogramas de sus animaciones de pose, sus huesos en el orden de
/// `Skin_TransformBones` y sus piezas de golpe. `None` sin el modelo, sin esqueleto o sin malla.
fn modelo_cuerpo(bsd: &Bsd, id: u32) -> Option<sim::cuerpo::ModeloCuerpo> {
    use sim::cuerpo::{Hueso, ParteCuerpo, Postura};
    let def = bsd.obj_def(id)?;
    let poses: Vec<Vec<Postura>> = def
        .anim
        .as_ref()?
        .iter()
        .map(|a| {
            let Some(a) = a.and_then(|i| bsd.anims.get(i)) else {
                return Vec::new();
            };
            let frames = a.frames(&bsd.anim_keys);
            (0..frames.len())
                .map_while(|f| {
                    let r = frames[f].root;
                    Some(Postura {
                        q: assets::bsd::pose::frame_pose(frames, f)?
                            .into_iter()
                            .map(assets::bsd::Quat::xyzw)
                            .collect(),
                        raiz: [r.x, r.y, r.z],
                    })
                })
                .collect()
        })
        .collect();
    // `RenderObj_SkinVerts` recorre tantas articulaciones como tiene el fotograma 0 de la animación 0, y un hueso sin
    // articulación o sin vértices corta la rama.
    let juntas = poses.first()?.first()?.q.len();
    let grupos = bsd.skin_vert_sets.get(def.skin_verts?)?.groups.len();
    let mut huesos: Vec<Hueso> = Vec::new();
    // Por recorrer: el hueso y el sitio de su padre. El hijo va antes que el hermano.
    let mut pila = vec![(def.bones?, None)];
    while let Some((i, padre)) = pila.pop() {
        let Some(b) = bsd.bones.get(i) else { continue };
        let j = usize::from(b.joint);
        if j >= juntas || j >= grupos || huesos.len() >= bsd.bones.len().min(255) {
            continue;
        }
        let yo = huesos.len() as u8;
        huesos.push(Hueso {
            junta: b.joint as u8,
            padre,
            pos: b.pos,
        });
        pila.extend(b.sibling.map(|s| (s, padre)));
        pila.extend(b.child.map(|h| (h, Some(yo))));
    }
    let partes = def
        .parts
        .iter()
        .map(|p| ParteCuerpo {
            clase: p.kind,
            radio: p.radius,
            zonas: p.zone_mask,
            juntas: [p.joint0, p.joint1],
            offset: [p.offset[0], p.offset[1], p.offset[2]],
        })
        .collect();
    Some(sim::cuerpo::ModeloCuerpo {
        poses,
        huesos,
        partes,
    })
}

/// `Powerup_InitWeaponAmmo`: en un mapa de partida, la munición con la que empieza cada arma es la de
/// los recogibles de munición inicial del juego de armas.
fn municion_inicial(nivel: &Nivel, esc: &mut Escenario) {
    if !nivel.partida {
        return;
    }
    let Some(ents) = &nivel.bsd.entities else {
        return;
    };
    for e in &ents.list {
        let Some(s) = &e.def.script else {
            continue;
        };
        let ClassExt::Pickup { kind, .. } = &s.class else {
            continue;
        };
        if !del_juego_de_armas(nivel, s) {
            continue;
        }
        let Some(k) = nivel.tablas2p.pickup(*kind) else {
            continue;
        };
        if k.class != assets::dos_jugadores::clase::MUNICION_INICIAL {
            continue;
        }
        if let Some(a) = esc.armas.iter_mut().find(|a| u16::from(a.tipo) == k.param) {
            a.municion = k.ammo as i16;
        }
    }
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
                    zonas: p.zone_mask,
                    dano: p.damage,
                    dano_base: p.base_damage,
                })
                .collect(),
            centros,
        });
    }
    out
}

/// Misión y nivel de un id «m_n».
pub fn mision_nivel(id: &str) -> (i32, i32) {
    let mut it = id.split('_').map(|t| t.parse().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0))
}

/// `ObjDef.type` del perro (`TYPE_DOG`).
const TYPE_DOG: i32 = 0x1405;
/// La clave que en la lista de equipo de un soldado no es una cabeza (`Enemy_Create`).
const SIN_CABEZA: u32 = 0x4CBF_0BA5;

/// Los personajes con programa del nivel (soldados y perros): sus programas, su altura y, por cada
/// fotograma de cada animación, el avance y giro de la pose y dónde quedan el ojo y las manos.
pub fn actores(nivel: &Nivel) -> Vec<ModeloActor> {
    let bsd = &nivel.bsd;
    let Some(ents) = &bsd.entities else {
        return Vec::new();
    };
    let mut out: Vec<ModeloActor> = Vec::new();
    for e in &ents.list {
        let Some(ClassExt::Enemy { obj_defs, .. }) = e.def.script.as_ref().map(|s| &s.class) else {
            continue;
        };
        let Some(&id) = obj_defs.first() else {
            continue;
        };
        if out.iter().any(|a| a.id == id) {
            continue;
        }
        let Some(def) = bsd.obj_def(id) else {
            continue;
        };
        if let Some(a) = modelo_actor(bsd, def, id) {
            out.push(a);
        }
    }
    out
}

/// Un modelo con esqueleto y programa de animación: sus programas y las fotos de cada fotograma.
fn modelo_actor(bsd: &Bsd, def: &ObjDef, id: u32) -> Option<ModeloActor> {
    if def.anim_file.is_none() || !crate::nivel::tiene_esqueleto(def) {
        return None;
    }
    let n = def.anim.as_ref().map_or(0, Vec::len);
    Some(ModeloActor {
        id,
        anim: modelo(bsd, def),
        banco: i32::from(def.sound_bank),
        alto: def.height >> 16,
        fotos: (0..n)
            .map(|a| {
                (0..crate::nivel::fotogramas(bsd, def, a))
                    .map(|f| foto(bsd, def, a, f))
                    .collect()
            })
            .collect(),
    })
}

/// El id del modelo de la cámara animada (`MODEL_CAMERA`).
const MODELO_CAMARA: u32 = (-0x341B_D67D_i32) as u32;

/// La cámara de la muerte (`Camera_Create`): el modelo `MODEL_CAMERA`, si el nivel lo trae con
/// esqueleto y no es el primero de los modelos (`ObjDef_Find` > 0), con su articulación de cámara
/// (`throwJoint`) en cada fotograma.
pub fn camara(nivel: &Nivel) -> Option<ModeloCamara> {
    let i = nivel
        .bsd
        .obj_defs
        .iter()
        .position(|d| d.id == MODELO_CAMARA)?;
    if i == 0 {
        return None;
    }
    let def = &nivel.bsd.obj_defs[i];
    let junta = i32::from(def.throw_joint);
    Some(ModeloCamara {
        actor: modelo_actor(&nivel.bsd, def, MODELO_CAMARA)?,
        junta,
        puntos: def.throw_point.map(|p| [p[0], p[1], p[2]]),
        juntas: juntas_fotos(&nivel.bsd, def, def.throw_joint),
    })
}

/// La articulación `junta` en cada fotograma de cada animación del modelo (`Skin_TransformBones`:
/// `jointPos` y el cuaternión de su pose), en el espacio del modelo; la de los fotogramas en los que
/// falta, en el origen y sin giro.
fn juntas_fotos(bsd: &Bsd, def: &ObjDef, junta: i16) -> Vec<Vec<Junta>> {
    use assets::bsd::pose::{frame_pose, quat_matrix, skin};
    let j = usize::try_from(junta).unwrap_or(usize::MAX);
    let n = def.anim.as_ref().map_or(0, Vec::len);
    (0..n)
        .map(|a| {
            let pa = def
                .anim
                .as_ref()
                .and_then(|x| x.get(a).copied().flatten())
                .and_then(|i| bsd.anims.get(i));
            let Some(pa) = pa else {
                return Vec::new();
            };
            let frames = pa.frames(&bsd.anim_keys);
            (0..crate::nivel::fotogramas(bsd, def, a))
                .map(|f| {
                    let (Some(k), Some(pose), Some(set), Some(huesos)) = (
                        frames.get(f),
                        frame_pose(frames, f),
                        def.skin_verts.and_then(|i| bsd.skin_vert_sets.get(i)),
                        def.bones,
                    ) else {
                        return Junta::default();
                    };
                    let s = skin(
                        &bsd.bones,
                        huesos,
                        &pose,
                        [k.root.x, k.root.y, k.root.z],
                        set,
                    );
                    match (s.joints.get(j).copied().flatten(), pose.get(j)) {
                        (Some(p), Some(&q)) => Junta {
                            pos: p,
                            m: quat_matrix(q).map(|r| r.map(|x| x as i16)),
                        },
                        _ => Junta::default(),
                    }
                })
                .collect()
        })
        .collect()
}

/// Dónde queda el punto `v` en los ejes de la articulación `junta` en cada fotograma de cada animación
/// del modelo del arma (`Obj_JointPos`: la boca de `Weapon_GetBarrelPoints` y la mano de
/// `Player_ThrowGrenade`), en el espacio del modelo. Vacío sin esqueleto.
fn punto_junta(bsd: &Bsd, def: &ObjDef, junta: i16, v: [i16; 4]) -> Vec<Vec<[i16; 3]>> {
    use assets::bsd::pose::{frame_pose, quat_matrix, skin};
    if def.anim_file.is_none() || !crate::nivel::tiene_esqueleto(def) {
        return Vec::new();
    }
    let (Some(huesos), Some(set)) = (
        def.bones,
        def.skin_verts.and_then(|i| bsd.skin_vert_sets.get(i)),
    ) else {
        return Vec::new();
    };
    let j = usize::try_from(junta).unwrap_or(usize::MAX);
    let v = [v[0], v[1], v[2]].map(i32::from);
    let n = def.anim.as_ref().map_or(0, Vec::len);
    (0..n)
        .map(|a| {
            let pa = def
                .anim
                .as_ref()
                .and_then(|x| x.get(a).copied().flatten())
                .and_then(|i| bsd.anims.get(i));
            let Some(pa) = pa else {
                return Vec::new();
            };
            let frames = pa.frames(&bsd.anim_keys);
            (0..frames.len())
                .map(|f| {
                    let k = &frames[f];
                    let Some(pose) = frame_pose(frames, f) else {
                        return [0; 3];
                    };
                    let s = skin(
                        &bsd.bones,
                        huesos,
                        &pose,
                        [k.root.x, k.root.y, k.root.z],
                        set,
                    );
                    let (Some(p), Some(&q)) = (s.joints.get(j).copied().flatten(), pose.get(j))
                    else {
                        return [0; 3];
                    };
                    let m = quat_matrix(q);
                    std::array::from_fn(|r| {
                        let g: i32 = (0..3).map(|c| m[r][c] * v[c]).sum();
                        (((i32::from(p[r]) << 12).wrapping_add(g)) >> 12) as i16
                    })
                })
                .collect()
        })
        .collect()
}

/// El fotograma `frame` de la animación `anim` de un personaje.
fn foto(bsd: &Bsd, def: &ObjDef, anim: usize, frame: usize) -> Foto {
    use assets::bsd::pose::{frame_pose, quat_matrix, skin};
    let mut f = Foto::default();
    let Some(pa) = def
        .anim
        .as_ref()
        .and_then(|a| a.get(anim).copied().flatten())
        .and_then(|i| bsd.anims.get(i))
    else {
        return f;
    };
    let frames = pa.frames(&bsd.anim_keys);
    let Some(k) = frames.get(frame) else {
        return f;
    };
    f.avance = [k.motion.x, k.motion.y, k.motion.z];
    f.giro = k.rot;
    let Some(pose) = frame_pose(frames, frame) else {
        return f;
    };
    let Some(set) = def.skin_verts.and_then(|i| bsd.skin_vert_sets.get(i)) else {
        return f;
    };
    let Some(huesos) = def.bones else {
        return f;
    };
    let s = skin(
        &bsd.bones,
        huesos,
        &pose,
        [k.root.x, k.root.y, k.root.z],
        set,
    );
    for (n, &j) in JUNTAS.iter().enumerate() {
        let j = usize::from(j);
        let (Some(p), Some(&q)) = (s.joints.get(j).copied().flatten(), pose.get(j)) else {
            continue;
        };
        f.juntas[n] = Junta {
            pos: p,
            m: quat_matrix(q).map(|r| r.map(|x| x as i16)),
        };
    }
    f
}

/// Los soldados y perros que coloca el nivel, en el orden de las entidades.
pub fn soldados(nivel: &Nivel) -> Vec<DefSoldado> {
    let bsd = &nivel.bsd;
    let Some(ents) = &bsd.entities else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (i, e) in ents.list.iter().enumerate() {
        let d = &e.def;
        let Some(ClassExt::Enemy {
            aim_skill,
            health,
            drop_amount,
            spread,
            damage,
            fov,
            detect_range,
            sight_range,
            obj_defs,
            drop_kind,
            ..
        }) = d.script.as_ref().map(|s| &s.class)
        else {
            continue;
        };
        let Some(&modelo) = obj_defs.first() else {
            continue;
        };
        let Some(def) = bsd.obj_def(modelo) else {
            continue;
        };
        let r = &d.raw;
        let b = |o: usize| r.get(o).copied().unwrap_or(0);
        let h = |o: usize| i16::from_le_bytes([b(o), b(o + 1)]);
        let arma = obj_defs
            .get(1)
            .and_then(|&m| nivel.tablas.enemy_weapon_by_model(m))
            .unwrap_or(4);
        let cabeza = obj_defs.get(2).copied().filter(|&k| k != SIN_CABEZA);
        out.push(DefSoldado {
            clase: if def.kind == TYPE_DOG {
                ClaseActor::Perro
            } else {
                ClaseActor::Soldado
            },
            entidad: i as u16,
            modelo,
            pos: [d.pos[0], d.pos[1], d.pos[2]],
            rot: [d.rot[0], d.rot[1], d.rot[2]],
            vida: i32::from(*health),
            punteria: *aim_skill,
            x5c: b(0x5C),
            x5e: i32::from(b(0x5E)),
            x65: i32::from(b(0x65)),
            x66: i32::from(b(0x66)),
            x6e: i32::from(h(0x6E)),
            var5: i32::from(h(0x34)),
            dispersion: i32::from(*spread),
            dano: i32::from(*damage),
            fov: i32::from(*fov),
            alcance_oido: i32::from(*detect_range),
            alcance_vista: i32::from(*sight_range),
            arma: arma as u8,
            modelo_arma: obj_defs
                .get(1)
                .copied()
                .filter(|&m| m != u32::MAX)
                .unwrap_or(0),
            cabeza,
            granada: obj_defs.len() >= 4,
            suelta: *drop_kind,
            cantidad: *drop_amount,
        });
    }
    out
}

/// Las armas de los soldados (`g_EnemyWeapons`).
pub fn armas_enemigo(nivel: &Nivel) -> Vec<ArmaEnemigo> {
    nivel
        .tablas
        .enemy_weapons
        .iter()
        .map(|w| ArmaEnemigo {
            modelo: w.model,
            cohete: w.kind == assets::armas::ENEMY_ROCKET,
            atras: w.barrel_rear,
            boca: w.barrel_tip,
            cana: nivel.bsd.obj_def(w.model).and_then(|d| {
                let v = |i: i32| {
                    let v = d.verts.get(usize::try_from(i).ok()?)?;
                    Some([v[0], v[1], v[2]])
                };
                Some([v(w.barrel_rear)?, v(w.barrel_tip)?])
            }),
            espera: i32::from(w.shot_wait),
            espera_azar: w.shot_wait_rnd,
            rafaga: i32::from(w.burst),
            rafaga_azar: w.burst_rnd,
            pausa: i32::from(w.pause),
            pausa_azar: w.pause_rnd,
            sonido: w.snd,
            banco: w.snd_bank,
            limites: nivel.bsd.obj_def(w.model).map(limites_recogible),
        })
        .collect()
}

/// Arma, casco y granada de un soldado al soltarse (`g_AttachmentDefs`).
pub fn sueltas(nivel: &Nivel) -> Vec<Suelta> {
    nivel
        .tablas
        .attachments
        .iter()
        .map(|a| Suelta {
            vida: a.life,
            botes: a.max_bounces,
            roce: a.friction,
            gravedad: a.gravity,
            rapidez: a.speed,
            vel_y: a.vel_y,
            giro: a.spin,
            modelo: a.model,
            sonido: a.sound,
            sonido_azar: a.sound_rnd,
            banco: a.sound_bank,
            reposo: a.rest_rot,
        })
        .collect()
}

/// Los puntos de la escena.
pub fn puntos(nivel: &Nivel) -> Vec<PuntoEscena> {
    let Some(p) = &nivel.bsd.points else {
        return Vec::new();
    };
    let v = |s: &assets::bsd::SVector| [s[0], s[1], s[2]];
    p.points
        .iter()
        .map(|q| PuntoEscena {
            var: q.script_var,
            id: q.id,
            param: q.script_param,
            clase: q.kind,
            lado: q.side,
            pos: v(&q.pos),
            rot: v(&q.rot),
            dir: v(&q.dir),
            entidad: q.entity,
        })
        .collect()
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
/// en su orden, que sea el de un arma de la tabla (`g_Weapons`, la de LEVEL2P en los mapas de partida); con la
/// munición de partida nueva (−1, sin ella).
pub fn armas(nivel: &Nivel) -> Vec<DefArma> {
    let bsd = &nivel.bsd;
    bsd.obj_defs
        .iter()
        .filter(|d| d.kind == TYPE_PLAYER)
        .filter_map(|d| {
            // En un mapa de partida, la tabla de LEVEL2P (otros sonidos de disparo y de recarga y otro daño).
            let tabla = if nivel.partida && !nivel.tablas2p.weapons.is_empty() {
                &nivel.tablas2p.weapons
            } else {
                &nivel.tablas.weapons
            };
            let k = tabla.iter().position(|w| w.def_id == d.id)?;
            let w = &tabla[k];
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
                escala_disparo: if k == usize::from(sim::armas::tipo::BAZOOKA) {
                    bsd.obj_def(sim::proyectil::MODELO_COHETE)
                        .map_or(0x1_0000, |c| c.scale[2])
                } else {
                    0x1_0000
                },
                fogonazo_hueso: w.flash_joint,
                fogonazo_pos: w.flash_pos,
                anim: modelo(bsd, d),
                banco: i32::from(d.sound_bank),
                sonido_disparo: [w.fire_snd.snd, w.fire_snd.bank],
                sonido_recarga: [w.reload_snd.snd, w.reload_snd.bank],
                sonido_sacar: [w.draw_snd.snd, w.draw_snd.bank],
                sonido_guardar: [w.holster_snd.snd, w.holster_snd.bank],
                partes: d
                    .parts
                    .iter()
                    .map(|p| ParteJugador {
                        clase: p.kind,
                        radio: p.radius,
                        junta: p.joint0,
                        offset: [p.offset[0], p.offset[1], p.offset[2]],
                        zonas: p.zone_mask,
                        dano: p.damage,
                        dano_base: p.base_damage,
                    })
                    .collect(),
                centros: if crate::nivel::tiene_esqueleto(d) {
                    let n = d.anim.as_ref().map_or(0, Vec::len);
                    (0..n)
                        .map(|a| {
                            (0..crate::nivel::fotogramas(bsd, d, a))
                                .map(|f| centros(bsd, d, a, f))
                                .collect()
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                boca: punto_junta(bsd, d, d.throw_joint2, d.throw_point[1]),
                cola: punto_junta(bsd, d, d.throw_joint, d.throw_point[0]),
                alto: d.height >> 16,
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

/// Tipos de objeto (`ObjDef.type`, decomp: `TYPE_*`). Con caja de choque: TYPE_PROP, TYPE_SOLID_PROP,
/// TYPE_BOX y TYPE_BOX2; TYPE_BREAKABLE y TYPE_BOX_GHOST no chocan.
const TYPE_PROP: i32 = 0x1770;
const TYPE_SOLID_PROP: i32 = 0x1776;
const TYPE_BOX: i32 = 0x1777;
const TYPE_BOX2: i32 = 0x177A;
const TYPE_BREAKABLE: i32 = 0x1778;
/// Los que corren su programa de animación cada paso (`AnimProp_Update`, `SolidProp_Update`,
/// `V2_Update`, `FixedGun_Update`).
const TYPE_ANIM_PROP: i32 = 0x1775;
const TYPE_V2: i32 = 0x1774;
const TYPE_FIXED_GUN: i32 = 0x1772;
const TYPE_SPIN_PROP: i32 = 0x1771;

/// Las cajas de choque de los objetos del nivel y los objetos del escenario (clases 2 y 6), con el
/// escenario `esc` ya con sus zonas.
///
/// - Los objetos con modelo (`Prop_Create`, `SolidProp_Create`, `V2_Create`) usan las esquinas 0 y 7
///   de su definición; las cajas sin modelo (`BoxProp_Create`), el tamaño de la entidad centrado en ella.
/// - Un `TYPE_PROP` o un `TYPE_BREAKABLE` (los dos de `Prop_Create`) a menos de 55 del suelo se pone
///   en él: el original lo hace en la definición de la entidad al crearlo, así que vale desde que el
///   objeto se vuelve a crear.
/// - La caja de un objeto del escenario solo choca mientras su guion lo tiene creado. Las de los
///   enemigos con un modelo de objeto chocan siempre. La de un `TYPE_SOLID_PROP` sigue a su entidad,
///   que mueve su programa de animación (las puertas), y la del V2, que cae en picado.
pub fn cajas(nivel: &Nivel, esc: &Escenario) -> (Vec<Caja>, Vec<DefObjeto>) {
    let mut cajas = Vec::new();
    let mut objetos = Vec::new();
    let Some(ents) = nivel.bsd.entities.as_ref() else {
        return (cajas, objetos);
    };
    for (i, e) in ents.list.iter().enumerate() {
        let d = &e.def;
        let Some(sc) = d.script.as_ref() else {
            continue;
        };
        let (obj_defs, prop) = match &sc.class {
            ClassExt::Prop { obj_defs, .. } => (obj_defs, true),
            ClassExt::Enemy { obj_defs, .. } => (obj_defs, false),
            _ => continue,
        };
        let Some(def) = obj_defs.first().and_then(|&k| nivel.bsd.obj_def(k)) else {
            continue;
        };
        let s = sc.size;
        let mut pos = [d.pos[0], d.pos[1], d.pos[2]];
        let rot = [d.rot[0], d.rot[1], d.rot[2]];
        let esquina = |c: [i16; 4]| [c[0], c[1], c[2]];
        let lados = match def.kind {
            TYPE_PROP | TYPE_SOLID_PROP | TYPE_V2 => {
                Some((esquina(def.corners[0]), esquina(def.corners[7])))
            }
            TYPE_BOX | TYPE_BOX2 => {
                let h = s.map(|t| (i32::from(t).abs() >> 1) as i16);
                Some((h.map(|t| -t), h))
            }
            _ => None,
        };
        if matches!(def.kind, TYPE_PROP | TYPE_BREAKABLE)
            && let Some(f) = sim::suelo::suelo(esc, Vec3Fx::de_unidades(pos))
            && (i32::from(pos[1]) - f.altura).abs() < 0x37
        {
            pos[1] = f.altura as i16;
        }
        let objeto = prop.then_some(objetos.len() as u16);
        let caja = lados.map(|(a, b)| {
            let mut c = Caja::new(pos, rot, a, b);
            c.objeto = objeto;
            cajas.push(c);
            (cajas.len() - 1) as u16
        });
        if let ClassExt::Prop {
            health,
            drop_amount,
            drop_kind,
            ..
        } = &sc.class
        {
            objetos.push(DefObjeto {
                entidad: i as u16,
                tipo: def.kind,
                modelo: def.id,
                banco: i32::from(def.sound_bank),
                pos,
                rot,
                vida: *health,
                suelta: *drop_kind,
                cantidad: *drop_amount,
                caja,
                danable: matches!(def.kind, TYPE_PROP | TYPE_BOX | TYPE_BOX2),
                programas: def.anim_file.as_ref().map(|_| modelo(&nivel.bsd, def)),
                disparadores: match def.kind {
                    TYPE_ANIM_PROP | TYPE_V2 => 5,
                    TYPE_SOLID_PROP | TYPE_FIXED_GUN => 10,
                    _ => 0,
                },
                anima: matches!(
                    def.kind,
                    TYPE_ANIM_PROP | TYPE_SOLID_PROP | TYPE_V2 | TYPE_FIXED_GUN | TYPE_SPIN_PROP
                ),
                // El V2 no lleva `OBJ_FROZEN` (v2.c:569): `Obj_Move` lo mueve siempre.
                mueve: matches!(
                    def.kind,
                    TYPE_ANIM_PROP | TYPE_SOLID_PROP | TYPE_SPIN_PROP | TYPE_V2
                ),
                gira: def.kind == TYPE_SPIN_PROP,
                arma_fija: (def.kind == TYPE_FIXED_GUN)
                    .then(|| arma_fija(def))
                    .flatten(),
                v2: (def.kind == TYPE_V2).then(|| v2(def)).flatten(),
            });
        }
    }
    (cajas, objetos)
}

/// La tobera del V2: el medio de los vértices 16 y 32 de su modelo (`V2_Create`), y su escala.
fn v2(def: &ObjDef) -> Option<sim::v2::DefV2> {
    let v = |i: usize| def.verts.get(i).map(|v| [v[0], v[1], v[2]]);
    let (a, b) = (v(16)?, v(32)?);
    Some(sim::v2::DefV2 {
        boca: std::array::from_fn(|k| ((i32::from(a[k]) + i32::from(b[k])) >> 1) as i16),
        escala: def.scale,
    })
}

/// La pieza y el cañón de una ametralladora fija, que no tiene esqueleto: el centro de su primera
/// pieza es el punto medio de los dos vértices que nombra (`Obj_CalcHitPoints`), y la culata y la boca
/// son los vértices 0x94 y 0x38 (`FixedGun_Update`: `Bullet_Create(obj, 0x94, 0x38, …)`).
fn arma_fija(def: &ObjDef) -> Option<sim::arma_fija::DefArmaFija> {
    let p = def.parts.first()?;
    let v = |i: usize| def.verts.get(i).map(|v| [v[0], v[1], v[2]]);
    let (a, b) = (v(usize::from(p.joint0))?, v(usize::from(p.joint1))?);
    Some(sim::arma_fija::DefArmaFija {
        pieza: std::array::from_fn(|k| ((i32::from(a[k]) + i32::from(b[k])) >> 1) as i16),
        radio: p.radius,
        zonas: p.zone_mask,
        clase: p.kind,
        culata: v(0x94)?,
        boca: v(0x38)?,
    })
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

/// Lo que suena cada muestra de cada banco con el tono normal, en pasos de 30 Hz: sus muestras de
/// PCM al tono de la SPU (0x1000, 44 100 Hz) de su nota. Las de menos de 13 bloques de 8 bytes no
/// suenan (0).
pub fn duraciones(nivel: &Nivel) -> Vec<Vec<u16>> {
    nivel
        .bancos
        .iter()
        .map(|b| {
            (0..b.vags.len())
                .map(|k| {
                    let bytes = b.vags[k].len();
                    if bytes / 8 < 13 {
                        return 0;
                    }
                    let muestras = (bytes / 16 * 28) as u64;
                    let tono = u64::from(b.tone_pitch(k, &nivel.tablas.vab_pitch).max(1));
                    (muestras * 0x1000 * 30 / (44_100 * tono)).clamp(1, 0xFFFF) as u16
                })
                .collect()
        })
        .collect()
}
