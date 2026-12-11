//! Modelos con esqueleto (soldados, perros y objetos animados): la simulación lleva su animación y
//! su fotograma (los soldados y perros, con su programa de animación), y aquí su malla se rehace en
//! CPU cuando cambian.

use std::f32::consts::{PI, TAU};

use assets::bsd::pose::{frame_pose, skin};
use assets::bsd::{Bsd, ClassExt, ObjDef};
use game::Nivel;
use std::collections::HashMap;

use render::glam::{Mat3, Mat4, Vec3};
use render::{Draw, Gpu, MeshData, MeshId};
use sim::Mundo;
use sim::entidad::Handle;

/// Un modelo animado de la escena.
struct Animado {
    entidad: Handle,
    /// Id de su `ObjDef`.
    def: u32,
    mesh: MeshId,
    model: Mat4,
    /// La animación (número) y el fotograma de la malla que tiene.
    pose: (u16, u16),
    /// Un soldado o perro: se mueve, y dónde estaba en el paso anterior y dónde está (pies y guiñada
    /// en radianes), con la escala de su modelo. `None` si ya no está (borrado).
    cuerpo: Option<Cuerpo>,
    /// Sus acoples a la vista: la malla y dónde va.
    piezas: Vec<(MeshId, Lugar)>,
}

/// Dónde se dibuja un acople.
#[derive(Clone, Copy)]
enum Lugar {
    /// En los ejes del cuerpo (se mueve con él).
    Cuerpo(Mat4),
    /// En el mundo: suelto, o quieto con su dueño muerto.
    Mundo(Mat4),
}

#[derive(Clone, Copy)]
struct Cuerpo {
    escala: Vec3,
    antes: Option<(Vec3, f32)>,
    ahora: Option<(Vec3, f32)>,
}

#[derive(Default)]
pub struct Personajes {
    list: Vec<Animado>,
    /// Las mallas rígidas de los acoples, por modelo (`None`, sin malla).
    acoples: HashMap<u32, Option<MeshId>>,
    /// Los soldados y perros que no se pueden dibujar, para no volver a intentarlo.
    sin_malla: Vec<Handle>,
    /// Dónde están los fogonazos de los que han disparado en este paso: delante de su arma.
    pub fogonazos: Vec<Vec3>,
    /// Y los de las ametralladoras fijas, en la boca del cañón, que llevan la imagen del fogonazo.
    pub fijas: Vec<Vec3>,
}

/// Una matriz de giro de la GTE (4.12, `m · v`).
fn mat3(m: [[i32; 3]; 3]) -> Mat3 {
    let f = |r: usize, c: usize| m[r][c] as f32 / 4096.0;
    Mat3::from_cols(
        Vec3::new(f(0, 0), f(1, 0), f(2, 0)),
        Vec3::new(f(0, 1), f(1, 1), f(2, 1)),
        Vec3::new(f(0, 2), f(1, 2), f(2, 2)),
    )
}

/// Una posición 16.16 en unidades.
fn pos16(p: [i32; 3]) -> Vec3 {
    Vec3::from(p.map(|x| (x >> 16) as f32))
}

/// La malla del modelo `def` en el fotograma `frame` de su animación número `anim`. La animación
/// puede pedir la malla de otro modelo (`PoseAnim.alt_model`, como `AnimCmd_Frame`); los huesos son
/// siempre los suyos.
fn malla(bsd: &Bsd, def: &ObjDef, anim: usize, frame: usize) -> Option<MeshData> {
    malla_y_juntas(bsd, def, anim, frame).map(|(m, _)| m)
}

/// La malla de la pose y dónde queda cada articulación (`RenderObj.jointPos`), en el espacio del modelo.
#[allow(clippy::type_complexity)]
fn malla_y_juntas(
    bsd: &Bsd,
    def: &ObjDef,
    anim: usize,
    frame: usize,
) -> Option<(MeshData, Vec<Option<[i16; 3]>>)> {
    let pa = bsd.anims.get((*def.anim.as_ref()?.get(anim)?)?)?;
    let frames = pa.frames(&bsd.anim_keys);
    let pose = frame_pose(frames, frame)?;
    let r = frames[frame].root;
    let src = match pa.alt_model {
        0 => def,
        k => bsd.obj_def(*def.alt_models.get(usize::from(k) - 1)? as u32)?,
    };
    let mesh = bsd.skin_meshes.get(src.skin_mesh?)?;
    let set = bsd.skin_vert_sets.get(src.skin_verts?)?;
    let s = skin(&bsd.bones, def.bones?, &pose, [r.x, r.y, r.z], set);
    Some((render::escena::skin_mesh(mesh, &s), s.joints))
}

/// La pose de la entidad `h`: la del programa de un soldado o perro, o la de su animación.
fn pose_de(mundo: &Mundo, h: Handle) -> Option<(u16, u16)> {
    if let Some(en) = mundo.enemigo(h) {
        let p = en.anim.pose;
        return (p.anim >= 0 && p.fotograma >= 0).then_some((p.anim as u16, p.fotograma as u16));
    }
    let anim = mundo.entidades.get(h)?.anim.as_ref()?;
    Some((anim.numero(), anim.fotograma))
}

impl Personajes {
    /// Añade el modelo de la entidad `entidad` en `model`, con la pose `(animación, fotograma)`; sin
    /// `model` (un soldado o perro), se mueve con su entidad. `false` si no se puede dibujar.
    pub fn add(
        &mut self,
        gpu: &mut Gpu,
        bsd: &Bsd,
        def: &ObjDef,
        entidad: Handle,
        model: Option<Mat4>,
        pose: (u16, u16),
    ) -> bool {
        let Some(data) = malla(bsd, def, usize::from(pose.0), usize::from(pose.1)) else {
            return false;
        };
        log::debug!(
            "con esqueleto: {:08X} en {:?}",
            def.id,
            model.map(|m| m.w_axis.truncate())
        );
        self.list.push(Animado {
            entidad,
            def: def.id,
            mesh: gpu.create_mesh(&data),
            model: model.unwrap_or(Mat4::IDENTITY),
            pose,
            piezas: Vec::new(),
            cuerpo: model.is_none().then(|| Cuerpo {
                escala: Vec3::from(def.scale.map(|v| v as f32 / 65536.0)),
                antes: None,
                ahora: None,
            }),
        });
        true
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Tras un paso de lógica: dónde están los que se mueven, y la malla de los que la simulación ha
    /// cambiado de animación o de fotograma.
    pub fn sync(
        &mut self,
        gpu: &mut Gpu,
        bsd: &Bsd,
        esc: &sim::escenario::Escenario,
        mundo: &Mundo,
    ) {
        // Los soldados y perros aparecen cuando los crean los guiones y se van cuando los borran.
        self.list.retain(|a| {
            let sigue = a.cuerpo.is_none() || mundo.entidades.get(a.entidad).is_some();
            if !sigue {
                gpu.free_mesh(a.mesh);
            }
            sigue
        });
        for en in &mundo.enemigos {
            let h = en.entidad;
            if self.list.iter().any(|a| a.entidad == h) || self.sin_malla.contains(&h) {
                continue;
            }
            let (Some(def), Some(pose)) = (bsd.obj_def(en.modelo), pose_de(mundo, h)) else {
                continue;
            };
            if !self.add(gpu, bsd, def, h, None, pose) {
                self.sin_malla.push(h);
            }
        }
        self.fogonazos.clear();
        self.fijas.clear();
        // El de las ametralladoras fijas que han disparado en este paso (`Flash_Draw`), en la boca del
        // cañón (el vértice 0x38) con su giro sin el retroceso.
        for o in &mundo.objetos {
            let (Some(f), Some(a), Some(g)) = (
                esc.objetos
                    .get(usize::from(o.def))
                    .and_then(|d| d.arma_fija),
                &o.anim,
                mundo.entidades.get(o.entidad),
            ) else {
                continue;
            };
            use sim::arma_fija::gvar;
            if a.vars[gvar::DISPARA] == 0 || a.vars[gvar::ESPERA] != 2 {
                continue;
            }
            let m = render::escena::obj_matrix(
                g.pos.to_f32().map(|v| v as i16),
                g.rot.map(|r| r.unidades() as i16),
                [0x1_0000; 3],
            );
            self.fijas
                .push(m.transform_point3(Vec3::from(f.boca.map(f32::from))));
        }
        for a in &mut self.list {
            if let Some(c) = &mut a.cuerpo {
                let ahora = mundo
                    .entidades
                    .get(a.entidad)
                    .map(|e| (Vec3::from(e.pos.to_f32()), e.rot[1].radianes()));
                c.antes = c.ahora.or(ahora);
                c.ahora = ahora;
                a.piezas.clear();
                if let Some(en) = mundo.enemigo(a.entidad) {
                    let foto = esc
                        .actor(en.modelo)
                        .and_then(|ac| sim::enemigo::foto_de(ac, &en.anim));
                    for x in &en.c.acoples {
                        use sim::acople::att;
                        if x.flags & att::VISTO == 0 || x.modelo == 0 {
                            continue;
                        }
                        let mesh = *self.acoples.entry(x.modelo).or_insert_with(|| {
                            let data = render::escena::objdef_mesh(bsd.obj_def(x.modelo)?)?;
                            Some(gpu.create_mesh(&data))
                        });
                        let Some(mesh) = mesh else {
                            continue;
                        };
                        // Puesto y vivo, en la pose que se dibuja; si no, donde lo deja la simulación.
                        let en_pose = (x.junta != 0 && x.puesto() && !en.muerto())
                            .then(|| {
                                let f = foto?;
                                let j = f.junta(x.junta)?;
                                let p = f.punto(x.junta, x.offset)?;
                                let m = j.m.map(|r| r.map(i32::from));
                                Some(Lugar::Cuerpo(
                                    Mat4::from_translation(Vec3::from(p.map(|v| v as f32)))
                                        * Mat4::from_mat3(mat3(m)),
                                ))
                            })
                            .flatten();
                        let lugar = en_pose.unwrap_or_else(|| {
                            if x.junta != 0 {
                                Lugar::Mundo(
                                    Mat4::from_translation(pos16(x.pos))
                                        * Mat4::from_mat3(mat3(x.m))
                                        * Mat4::from_scale(c.escala),
                                )
                            } else {
                                let rot = x.rot.map(|r| (r >> 16) as i16);
                                Lugar::Mundo(
                                    Mat4::from_translation(pos16(x.pos))
                                        * Mat4::from_mat3(render::escena::rot_yxz(rot))
                                        * Mat4::from_scale(c.escala),
                                )
                            }
                        });
                        // El fogonazo, delante del arma en la mano (el acople 0) hacia donde mira.
                        if en.c.fogonazo
                            && std::ptr::eq(x, &en.c.acoples[0])
                            && let (Lugar::Cuerpo(m), Some((p, g))) = (lugar, c.ahora)
                        {
                            let cuerpo = Mat4::from_translation(p)
                                * Mat4::from_rotation_y(g)
                                * Mat4::from_scale(c.escala);
                            let arma = (cuerpo * m).transform_point3(Vec3::ZERO);
                            let frente = Vec3::new(g.sin(), 0.0, g.cos());
                            self.fogonazos.push(arma + frente * 80.0);
                        }
                        a.piezas.push((mesh, lugar));
                    }
                }
            }
            let Some(pose) = pose_de(mundo, a.entidad) else {
                continue;
            };
            if pose == a.pose {
                continue;
            }
            a.pose = pose;
            if let Some(data) = bsd
                .obj_def(a.def)
                .and_then(|def| malla(bsd, def, usize::from(pose.0), usize::from(pose.1)))
            {
                gpu.update_mesh(a.mesh, &data);
            }
        }
    }

    pub fn meshes(&self) -> impl Iterator<Item = MeshId> + '_ {
        self.list
            .iter()
            .map(|a| a.mesh)
            .chain(self.acoples.values().flatten().copied())
    }

    /// Un dibujo por modelo y sus acoples; los que se mueven, a `alpha` del paso anterior al actual.
    pub fn draws(&self, alpha: f32) -> impl Iterator<Item = Draw> + '_ {
        self.list.iter().flat_map(move |a| {
            let model = match &a.cuerpo {
                None => Some(a.model),
                Some(c) => (|| {
                    let ((pb, gb), (pa, ga)) = (c.ahora?, c.antes?);
                    let d = (gb - ga + PI).rem_euclid(TAU) - PI;
                    Some(
                        Mat4::from_translation(pa.lerp(pb, alpha))
                            * Mat4::from_rotation_y(ga + d * alpha)
                            * Mat4::from_scale(c.escala),
                    )
                })(),
            };
            let cuerpo = model.map(|model| Draw {
                mesh: a.mesh,
                model,
            });
            let piezas = a.piezas.iter().filter_map(move |&(mesh, lugar)| {
                let model = match lugar {
                    Lugar::Cuerpo(m) => model? * m,
                    Lugar::Mundo(m) => m,
                };
                Some(Draw { mesh, model })
            });
            cuerpo.into_iter().chain(piezas)
        })
    }
}

/// Los cuerpos de los demás jugadores: el modelo del primer enemigo del nivel en su primera pose, en
/// los pies de cada jugador y con su guiñada, interpolado entre el paso anterior y el actual. El
/// propio no se dibuja: la cámara va en su ojo.
#[derive(Default)]
pub struct Cuerpos {
    mesh: Option<MeshId>,
    escala: Vec3,
    /// Por jugador, dónde estaba en el paso anterior y dónde está (pies y guiñada en radianes); `None`
    /// el propio.
    antes: Vec<Option<(Vec3, f32)>>,
    ahora: Vec<Option<(Vec3, f32)>>,
}

impl Cuerpos {
    /// El modelo del primer enemigo con esqueleto del nivel que se pueda dibujar.
    pub fn new(gpu: &mut Gpu, nivel: &Nivel) -> Self {
        let bsd = &nivel.bsd;
        let enemigos = bsd.entities.iter().flat_map(|e| &e.list).filter_map(|e| {
            match &e.def.script.as_ref()?.class {
                ClassExt::Enemy { obj_defs, .. } => bsd.obj_def(*obj_defs.first()?),
                _ => None,
            }
        });
        for def in enemigos.filter(|d| game::nivel::tiene_esqueleto(d)) {
            if let Some(data) = malla(bsd, def, 0, 0) {
                log::info!("cuerpo de los jugadores: modelo {:08X}", def.id);
                return Self {
                    mesh: Some(gpu.create_mesh(&data)),
                    escala: Vec3::from(def.scale.map(|v| v as f32 / 65536.0)),
                    ..Default::default()
                };
            }
        }
        log::warn!("el nivel no tiene un modelo de enemigo para los demás jugadores");
        Self::default()
    }

    /// Lo que se ha movido cada jugador en este paso de lógica; `yo` es el propio.
    pub fn sync(&mut self, mundo: &Mundo, yo: usize) {
        let ahora: Vec<_> = (0..mundo.jugadores.len())
            .map(|j| {
                let e = mundo.entidad_jugador(j).filter(|_| j != yo)?;
                Some((Vec3::from(e.pos.to_f32()), e.rot[1].radianes()))
            })
            .collect();
        self.antes = (0..ahora.len())
            .map(|j| match (self.ahora.get(j).copied().flatten(), ahora[j]) {
                (Some(a), Some(_)) => Some(a),
                (_, b) => b,
            })
            .collect();
        self.ahora = ahora;
    }

    pub fn meshes(&self) -> impl Iterator<Item = MeshId> + '_ {
        self.mesh.iter().copied()
    }

    /// Un dibujo por jugador, a `alpha` del paso anterior al actual.
    pub fn draws(&self, alpha: f32) -> impl Iterator<Item = Draw> + '_ {
        let mesh = self.mesh;
        self.ahora
            .iter()
            .zip(&self.antes)
            .filter_map(move |(b, a)| {
                let ((pb, gb), (pa, ga)) = ((*b)?, (*a)?);
                // La guiñada por el camino corto.
                let d = (gb - ga + PI).rem_euclid(TAU) - PI;
                let pos = pa.lerp(pb, alpha);
                let model = Mat4::from_translation(pos)
                    * Mat4::from_rotation_y(ga + d * alpha)
                    * Mat4::from_scale(self.escala);
                Some(Draw { mesh: mesh?, model })
            })
    }
}

/// Distancia de proyección de las manos y el arma del jugador (`Obj_DefaultDraw`: `SetGeomScreen(0x85)`)
/// y la del mundo (0x190).
const PROYECCION_MANOS: f32 = 133.0;
const PROYECCION: f32 = 400.0;

/// El arma en primera persona del jugador que mira (`Player_Draw`): el modelo del arma de su ranura
/// con la pose de su programa de animación, pegado a la vista.
#[derive(Default)]
pub struct ArmaFp {
    mesh: Option<MeshId>,
    /// El modelo y la pose (animación, fotograma) de la malla que tiene.
    actual: Option<(u32, i16, i16)>,
    /// Si se dibuja.
    visible: bool,
    /// La boca del arma en el espacio del modelo con la pose que tiene (`flashJoint` + `flashPos`).
    boca: Option<Vec3>,
    /// Ha disparado en este paso.
    fogonazo: bool,
    /// Cuánto sube el arma hacia la mira levantada por el retroceso (radianes) y a cuánto va
    /// (`Player_UpdateAim`).
    inclinacion: f32,
    meta: f32,
}

impl ArmaFp {
    /// Rehace la malla si el arma o su pose han cambiado. Sin arma, con la animación de muerte acabada,
    /// apuntando con mira, en vuelo o subido a una ametralladora fija, no se dibuja (`Player_Draw`:
    /// solo con el zum normal y sin `PL_MOUNTED` ni `PL_DEATH_FADE_OUT`).
    pub fn sync(
        &mut self,
        gpu: &mut Gpu,
        bsd: &Bsd,
        esc: &sim::escenario::Escenario,
        mundo: &Mundo,
        yo: usize,
    ) {
        self.visible = false;
        self.fogonazo = false;
        let Some(j) = mundo.jugadores.get(yo) else {
            return;
        };
        let Some(d) = j.armas.arma(&esc.armas) else {
            return;
        };
        if j.arma_caida || j.vuelo || j.montado.is_some() || j.armas.zoom != sim::armas::ZOOM_NORMAL
        {
            return;
        }
        let pose = j.armas.anim.pose;
        if pose.anim < 0 {
            return;
        }
        let clave = (d.modelo, pose.anim, pose.fotograma);
        if self.actual != Some(clave) {
            let Some((data, juntas)) = bsd.obj_def(d.modelo).and_then(|def| {
                malla_y_juntas(
                    bsd,
                    def,
                    usize::try_from(pose.anim).ok()?,
                    usize::try_from(pose.fotograma).ok()?,
                )
            }) else {
                return;
            };
            self.boca = juntas
                .get(usize::from(d.fogonazo_hueso))
                .copied()
                .flatten()
                .map(|j| Vec3::from(j.map(f32::from)) + Vec3::from(d.fogonazo_pos.map(f32::from)));
            match self.mesh {
                Some(m) => gpu.update_mesh(m, &data),
                None => self.mesh = Some(gpu.create_mesh(&data)),
            }
            self.actual = Some(clave);
        }
        self.visible = true;
        self.fogonazo = j.armas.fogonazo;
        // `Player_UpdateAim`: el arma gira hacia el blanco de la mira, que el retroceso sube
        // (crossY − (0x78 + recoil)); el giro llega en el paso siguiente y el cabeceo, a 7/8 cada paso.
        self.inclinacion += (self.meta - self.inclinacion) * 7.0 / 8.0;
        let zoom = j.armas.zoom.max(1) as f32;
        let alto = |r: i32| ((r + 0x78 - i32::from(sim::armas::MIRA.1)) * 64) as f32 / 25.0 / zoom;
        self.meta = alto(j.armas.retroceso >> 16).atan() - alto(0).atan();
    }

    pub fn mesh(&self) -> Option<MeshId> {
        self.mesh
    }

    /// El arma vista desde `camera`: el modelo (+Y abajo) con su origen en el ojo, en el espacio de la
    /// vista y con x e y escaladas como en `Gte_SetPlayerMatrix`: las dos primeras filas de la matriz de
    /// la cámara × 3 y proyectado a 0x85 en vez de 0x190.
    pub fn draw(&self, camera: &render::Camera) -> Option<Draw> {
        let mesh = self.mesh.filter(|_| self.visible)?;
        Some(Draw {
            mesh,
            model: self.a_mundo(camera),
        })
    }

    /// Dónde está en el mundo la boca del arma si ha disparado en este paso (`Flash_Draw`, con la
    /// cámara a la altura del ojo).
    pub fn fogonazo(&self, camera: &render::Camera) -> Option<Vec3> {
        let boca = self.boca.filter(|_| self.visible && self.fogonazo)?;
        Some(self.a_mundo(camera).transform_point3(boca))
    }

    /// Del espacio del modelo del arma al mundo.
    fn a_mundo(&self, camera: &render::Camera) -> Mat4 {
        let k = 3.0 * PROYECCION_MANOS / PROYECCION;
        camera.view().inverse()
            * Mat4::from_scale(Vec3::new(k, -k, 1.0))
            * Mat4::from_rotation_x(self.inclinacion)
    }
}
