//! Modelos con esqueleto (soldados, perros y objetos animados): la simulación lleva su animación y
//! su fotograma (los soldados y perros, con su programa de animación), y aquí se calcula la pose que
//! se ve, con la mezcla al cambiar de animación (`Obj_PoseSkeleton`), y su malla se rehace en CPU
//! entre un paso y el siguiente.

use std::f32::consts::{PI, TAU};

use assets::bsd::pose::{frame_pose, quat_matrix, skin, slerp};
use assets::bsd::{Bsd, ObjDef, PoseAnim, Quat};
use std::collections::HashMap;

use render::glam::{Mat3, Mat4, Quat as Quat32, Vec3};
use render::{Draw, Gpu, MeshData, MeshId};
use sim::Mundo;
use sim::anim::Pose;
use sim::entidad::Handle;
use sim::fijo::Angulo;

/// Una pose de esqueleto: un cuaternión por articulación y la raíz (`RenderObj.pose`, `rootPos`).
#[derive(Debug, Clone, PartialEq)]
pub struct Postura {
    pub q: Vec<Quat>,
    pub raiz: [i16; 3],
}

/// La animación de pose número `anim` del modelo.
fn pose_anim<'a>(bsd: &'a Bsd, def: &ObjDef, anim: usize) -> Option<&'a PoseAnim> {
    bsd.anims.get((*def.anim.as_ref()?.get(anim)?)?)
}

/// La pose del fotograma `frame` de la animación `anim`, con la raíz del fotograma.
pub fn postura(bsd: &Bsd, def: &ObjDef, anim: usize, frame: usize) -> Option<Postura> {
    let frames = pose_anim(bsd, def, anim)?.frames(&bsd.anim_keys);
    let q = frame_pose(frames, frame)?;
    let r = frames.get(frame)?.root;
    Some(Postura {
        q,
        raiz: [r.x, r.y, r.z],
    })
}

/// `4 − blend` cuartos del camino de `prev` a `t` (`Obj_PoseSkeleton`): 0, la anterior; 1, 2 y 3, ¼,
/// ½ y ¾ con `inl_SlerpQuarter`, `inl_SlerpHalf` e `inl_Slerp3Quarters`, y la raíz igual en enteros.
pub fn mezcla(prev: &Postura, t: &Postura, k: i8) -> Postura {
    if k <= 0 {
        return prev.clone();
    }
    let q =
        t.q.iter()
            .enumerate()
            .map(|(i, &b)| prev.q.get(i).map_or(b, |&a| slerp(a, b, k as u8)))
            .collect();
    let raiz = std::array::from_fn(|i| {
        let (p, t) = (i32::from(prev.raiz[i]), i32::from(t.raiz[i]));
        (match k {
            1 => p + ((t - p) >> 2),
            2 => p + ((t - p) >> 1),
            _ => t - ((t - p) >> 2),
        }) as i16
    });
    Postura { q, raiz }
}

/// `t` del camino de `a` a `b`, para dibujar entre dos pasos: cada cuaternión por el camino corto, en
/// línea recta y con la longitud también interpolada, y la raíz en línea recta. Con distinto número de
/// articulaciones, `b`.
fn entre(a: &Postura, b: &Postura, t: f32) -> Postura {
    if t >= 1.0 || a.q.len() != b.q.len() {
        return b.clone();
    }
    if t <= 0.0 {
        return a.clone();
    }
    let v = |q: &Quat| [q.x, q.y, q.z, q.w].map(f32::from);
    let largo = |v: [f32; 4]| v.iter().map(|c| c * c).sum::<f32>().sqrt();
    let q =
        a.q.iter()
            .zip(&b.q)
            .map(|(qa, qb)| {
                let va = v(qa);
                let mut vb = v(qb);
                if (0..4).map(|i| va[i] * vb[i]).sum::<f32>() < 0.0 {
                    vb = vb.map(|c| -c);
                }
                let m: [f32; 4] = std::array::from_fn(|i| va[i] + (vb[i] - va[i]) * t);
                let (la, lb, l) = (largo(va), largo(vb), largo(m));
                let k = if l > 0.0 {
                    (la + (lb - la) * t) / l
                } else {
                    0.0
                };
                let c = |x: f32| (x * k).round() as i16;
                Quat {
                    x: c(m[0]),
                    y: c(m[1]),
                    z: c(m[2]),
                    w: c(m[3]),
                }
            })
            .collect();
    let raiz = std::array::from_fn(|i| {
        let (p, q) = (f32::from(a.raiz[i]), f32::from(b.raiz[i]));
        (p + (q - p) * t).round() as i16
    });
    Postura { q, raiz }
}

/// La malla del modelo `def` con la pose `p` de su animación número `anim`, y dónde queda cada
/// articulación (`RenderObj.jointPos`) en el espacio del modelo. La animación puede pedir la malla de
/// otro modelo (`PoseAnim.alt_model`, como `AnimCmd_Frame`); los huesos son siempre los suyos.
fn vestir(
    bsd: &Bsd,
    def: &ObjDef,
    anim: usize,
    p: &Postura,
    (semi, alfa): (i32, i32),
) -> Option<(MeshData, Vec<Option<[i16; 3]>>)> {
    let src = match pose_anim(bsd, def, anim)?.alt_model {
        0 => def,
        k => bsd.obj_def(*def.alt_models.get(usize::from(k) - 1)? as u32)?,
    };
    let mesh = bsd.skin_meshes.get(src.skin_mesh?)?;
    let set = bsd.skin_vert_sets.get(src.skin_verts?)?;
    // `RenderObj_SkinVerts` recorre tantas articulaciones como tiene el fotograma 0 de la animación 0
    // del modelo, sea cual sea la pose.
    let n = pose_anim(bsd, def, 0)
        .and_then(|a| a.frames(&bsd.anim_keys).first())
        .map_or(p.q.len(), |f| usize::from(f.num_joints));
    let s = skin(
        &bsd.bones,
        def.bones?,
        &p.q[..n.min(p.q.len())],
        p.raiz,
        set,
    );
    Some((
        render::escena::skin_mesh_alpha(mesh, &s, semi, alfa),
        s.joints,
    ))
}

/// La malla del modelo `def` en el fotograma `frame` de su animación número `anim`.
pub(crate) fn malla(bsd: &Bsd, def: &ObjDef, anim: usize, frame: usize) -> Option<MeshData> {
    let p = postura(bsd, def, anim, frame)?;
    vestir(bsd, def, anim, &p, (0, 0x80)).map(|(m, _)| m)
}

/// Lo que se dibuja de un modelo con esqueleto: la pose de cada paso como la calcula
/// `Obj_PoseSkeleton` (con la mezcla de 4 fotogramas desde la que se veía al arrancar una), y entre
/// dos pasos, el camino de la del anterior a la del actual.
#[derive(Default)]
pub(crate) struct Posado {
    /// La pose que se ve en este paso y la del anterior; `None`, sin animación.
    ahora: Option<Postura>,
    antes: Option<Postura>,
    /// La pose desde la que se mezcla (`prevPose`, `prevRootPos`).
    previa: Option<Postura>,
    /// El contador de mezclas arrancadas de la simulación la última vez.
    mezclas: Option<u8>,
    /// No se ha mirado en el paso anterior (no se dibujaba): no hay de dónde interpolar.
    oculto: bool,
    /// La animación del paso (cuya malla se usa) y la semitransparencia y la opacidad del modelo.
    anim: usize,
    semi: (i32, i32),
    /// A qué `alpha` entre los dos pasos está la malla (`None`, hay que rehacerla), y su pose y sus
    /// articulaciones.
    hecho: Option<f32>,
    pose: Vec<Quat>,
    juntas: Vec<Option<[i16; 3]>>,
}

impl Posado {
    /// Tras un paso de lógica, la pose que se ve con la pose `p` de la simulación y su
    /// semitransparencia y opacidad.
    pub(crate) fn paso(&mut self, bsd: &Bsd, def: &ObjDef, p: &Pose, semi: (i32, i32)) {
        // Una mezcla nueva parte de la pose que se veía.
        if self.mezclas.is_some_and(|m| m != p.mezclas) && self.ahora.is_some() {
            self.previa = self.ahora.clone();
        }
        self.mezclas = Some(p.mezclas);
        let nueva = (|| {
            let anim = usize::try_from(p.anim).ok()?;
            let frame = usize::try_from(p.fotograma).ok()?;
            let mezclada = match (&self.previa, &self.ahora) {
                (Some(prev), Some(_)) if p.mezcla > 0 => usize::try_from(p.fotograma_mezcla)
                    .ok()
                    .and_then(|f| postura(bsd, def, anim, f))
                    .map(|t| mezcla(prev, &t, 4 - p.mezcla.min(4))),
                _ => None,
            };
            self.anim = anim;
            mezclada.or_else(|| postura(bsd, def, anim, frame))
        })();
        self.poner(nueva, semi);
    }

    /// Tras un paso de lógica, la pose que se ve, ya hecha (la de los cuerpos de los jugadores, que lleva la
    /// simulación), con la malla de la animación `anim`.
    pub(crate) fn paso_hecho(&mut self, anim: usize, p: &sim::cuerpo::Postura) {
        self.anim = anim;
        let p = Postura {
            q: p.q.iter().map(|&q| Quat::de_xyzw(q)).collect(),
            raiz: p.raiz,
        };
        self.poner(Some(p), (0, 0x80));
    }

    fn poner(&mut self, nueva: Option<Postura>, semi: (i32, i32)) {
        // La malla se rehace si cambia la pose, si la que tiene estaba entre dos pasos o si cambia la
        // semitransparencia.
        let entre_pasos = self.antes.is_some() && self.antes != self.ahora;
        let antes = std::mem::replace(&mut self.ahora, nueva);
        if entre_pasos || self.ahora != antes || self.semi != semi {
            self.hecho = None;
        }
        self.antes = if self.oculto { None } else { antes };
        self.oculto = false;
        self.semi = semi;
    }

    /// La malla a `alpha` del paso anterior al actual, si hay que rehacerla.
    pub(crate) fn posar(&mut self, bsd: &Bsd, def: &ObjDef, alpha: f32) -> Option<MeshData> {
        let ahora = self.ahora.as_ref()?;
        let antes = self.antes.as_ref().filter(|a| *a != ahora);
        if self.hecho.is_some_and(|h| antes.is_none() || h == alpha) {
            return None;
        }
        self.hecho = Some(alpha);
        let p = match antes {
            Some(a) => entre(a, ahora, alpha),
            None => ahora.clone(),
        };
        let (m, juntas) = vestir(bsd, def, self.anim, &p, self.semi)?;
        self.pose = p.q;
        self.juntas = juntas;
        Some(m)
    }

    /// Los ejes de la articulación `j` en la pose dibujada, con el origen en el punto `v` de sus ejes
    /// (`Obj_JointPos` con `RenderObj.pose`: su giro por `v` más su posición, en enteros).
    pub(crate) fn en_junta(&self, j: i32, v: [i16; 3]) -> Option<Mat4> {
        let j = usize::try_from(j).ok()?;
        let pos = (*self.juntas.get(j)?)?;
        let m = quat_matrix(*self.pose.get(j)?).map(|r| r.map(|x| i32::from(x as i16)));
        let p: [f32; 3] = std::array::from_fn(|k| {
            let s: i32 = (0..3).map(|q| m[k][q] * i32::from(v[q])).sum();
            f32::from((((i32::from(pos[k])) << 12).wrapping_add(s) >> 12) as i16)
        });
        Some(Mat4::from_translation(Vec3::from(p)) * Mat4::from_mat3(mat3(m)))
    }
}

/// Un modelo animado de la escena.
struct Animado {
    entidad: Handle,
    /// Id de su `ObjDef`.
    def: u32,
    mesh: MeshId,
    model: Mat4,
    /// La pose que se ve.
    posado: Posado,
    /// Un soldado o perro: se mueve, y dónde estaba en el paso anterior y dónde está (pies y guiñada
    /// en radianes), con la escala de su modelo. `None` si ya no está (borrado).
    cuerpo: Option<Cuerpo>,
    /// Sus acoples a la vista: la malla y dónde va.
    piezas: Vec<(MeshId, Lugar)>,
    /// Ha disparado en este paso: el fogonazo va en la boca del arma de su primer acople.
    fogonazo: bool,
    /// La boca del arma de su primer acople, en el espacio del modelo del arma: su vértice `barrelTip`
    /// (`Flash_Init` con la pieza 0, `Attachment_VertWorldPos`).
    boca: Option<Vec3>,
    /// Su esfera de límites en el mundo (centro y radio), con la que se recorta por distancia.
    limites: Option<(Vec3, f32)>,
}

/// Dónde se dibuja un acople.
#[derive(Clone, Copy)]
enum Lugar {
    /// Puesto en una articulación del cuerpo (se mueve con su pose): la articulación y el punto de
    /// sus ejes donde va.
    Junta(i32, [i16; 3]),
    /// En el mundo: suelto, o quieto con su dueño muerto.
    Mundo(Mat4),
}

#[derive(Clone, Copy)]
struct Cuerpo {
    escala: Vec3,
    antes: Option<(Vec3, f32)>,
    ahora: Option<(Vec3, f32)>,
}

impl Cuerpo {
    /// Los ejes del cuerpo a `alpha` del paso anterior al actual.
    fn ejes(&self, alpha: f32) -> Option<Mat4> {
        let ((pb, gb), (pa, ga)) = (self.ahora?, self.antes?);
        let d = (gb - ga + PI).rem_euclid(TAU) - PI;
        Some(
            Mat4::from_translation(pa.lerp(pb, alpha))
                * Mat4::from_rotation_y(ga + d * alpha)
                * Mat4::from_scale(self.escala),
        )
    }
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

/// La esfera de límites de un modelo rígido por su caja (`Obj_SetBoundsFromBox`): el medio de la caja
/// en el espacio del modelo y la mitad de su lado mayor más 15.
pub fn limites_caja(def: &ObjDef) -> (Vec3, f32) {
    let (a, b) = (def.corners[0], def.corners[7]);
    let l: [i32; 3] = std::array::from_fn(|i| (i32::from(b[i]) - i32::from(a[i])).abs());
    let c: [f32; 3] = std::array::from_fn(|i| (i32::from(a[i]) + (l[i] >> 1)) as f32);
    (
        Vec3::from(c),
        ((l[0].max(l[1]).max(l[2]) + 0x1E) >> 1) as f32,
    )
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

/// La pose de la entidad `h` con su semitransparencia y opacidad: la del programa de un soldado o
/// perro, o la de su animación (sin mezcla).
fn pose_de(mundo: &Mundo, h: Handle) -> Option<(Pose, (i32, i32))> {
    if let Some(en) = mundo.enemigo(h) {
        return Some((en.anim.pose, (en.anim.semitransparente, en.anim.alfa)));
    }
    // Un objeto del escenario con esqueleto, con la pose de su programa.
    if let Some(a) = mundo
        .objetos
        .iter()
        .find(|o| o.entidad == h)
        .and_then(|o| o.anim.as_ref())
    {
        return Some((a.pose, (a.semitransparente, a.alfa)));
    }
    let anim = mundo.entidades.get(h)?.anim.as_ref()?;
    let pose = Pose {
        anim: anim.numero() as i16,
        fotograma: anim.fotograma as i16,
        mezcla: 0,
        fotograma_mezcla: 3,
        mezclas: 0,
    };
    Some((pose, (0, 0x80)))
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
        let mut posado = Posado::default();
        let p = Pose {
            anim: pose.0 as i16,
            fotograma: pose.1 as i16,
            mezcla: 0,
            fotograma_mezcla: 3,
            mezclas: 0,
        };
        posado.paso(bsd, def, &p, (0, 0x80));
        self.list.push(Animado {
            entidad,
            def: def.id,
            mesh: gpu.create_mesh(&data),
            model: model.unwrap_or(Mat4::IDENTITY),
            posado,
            piezas: Vec::new(),
            fogonazo: false,
            boca: None,
            limites: model.map(|m| {
                let (c, r) = limites_caja(def);
                (m.transform_point3(c), r)
            }),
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

    /// Tras un paso de lógica: dónde están los que se mueven, la pose que se ve de cada uno y dónde
    /// van sus acoples.
    pub fn sync(
        &mut self,
        gpu: &mut Gpu,
        bsd: &Bsd,
        esc: &sim::escenario::Escenario,
        mundo: &Mundo,
    ) {
        // Los soldados, los perros y los objetos con esqueleto aparecen cuando los crean los guiones y
        // se van cuando los borran.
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
            let p = en.anim.pose;
            let (Some(def), true) = (bsd.obj_def(en.modelo), p.anim >= 0 && p.fotograma >= 0)
            else {
                continue;
            };
            if !self.add(gpu, bsd, def, h, None, (p.anim as u16, p.fotograma as u16)) {
                self.sin_malla.push(h);
            }
        }
        // Los objetos del escenario con esqueleto, cuando los crean sus guiones (`Entity_Spawn`), con
        // la pose de su programa; se van cuando se borran.
        for o in &mundo.objetos {
            let h = o.entidad;
            if self.list.iter().any(|a| a.entidad == h) || self.sin_malla.contains(&h) {
                continue;
            }
            let (Some(p), Some(def)) = (
                o.anim.as_ref().map(|a| a.pose),
                mundo
                    .entidades
                    .get(h)
                    .and_then(|e| e.modelo)
                    .and_then(|id| bsd.obj_def(id)),
            ) else {
                continue;
            };
            if !game::nivel::tiene_esqueleto(def) || p.anim < 0 || p.fotograma < 0 {
                continue;
            }
            if !self.add(gpu, bsd, def, h, None, (p.anim as u16, p.fotograma as u16)) {
                self.sin_malla.push(h);
            }
        }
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
            a.fogonazo = false;
            if let Some(c) = &mut a.cuerpo {
                let ahora = mundo
                    .entidades
                    .get(a.entidad)
                    .map(|e| (Vec3::from(e.pos.to_f32()), e.rot[1].radianes()));
                c.antes = c.ahora.or(ahora);
                c.ahora = ahora;
                a.piezas.clear();
                if let Some(en) = mundo.enemigo(a.entidad) {
                    a.fogonazo = en.c.fogonazo;
                    a.limites = Some((
                        Vec3::from(en.centro().map(f32::from)),
                        en.c.radio_limites as f32,
                    ));
                    // El vértice de la boca del arma que lleva en la mano.
                    a.boca = en.c.acoples.first().and_then(|x| {
                        let w = esc.armas_enemigo.iter().find(|w| w.modelo == x.modelo)?;
                        let v = bsd
                            .obj_def(x.modelo)?
                            .verts
                            .get(usize::try_from(w.boca).ok()?)?;
                        Some(Vec3::new(f32::from(v[0]), f32::from(v[1]), f32::from(v[2])))
                    });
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
                        let lugar = if x.junta != 0 && x.puesto() && !en.muerto() {
                            Lugar::Junta(x.junta, x.offset)
                        } else if x.junta != 0 {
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
                        };
                        a.piezas.push((mesh, lugar));
                    }
                }
            }
            let (Some(def), Some((pose, semi))) = (bsd.obj_def(a.def), pose_de(mundo, a.entidad))
            else {
                continue;
            };
            a.posado.paso(bsd, def, &pose, semi);
        }
    }

    /// Antes de dibujar: la malla de cada uno a `alpha` del paso anterior al actual, y dónde están
    /// los fogonazos.
    pub fn posar(&mut self, gpu: &mut Gpu, bsd: &Bsd, alpha: f32) {
        self.fogonazos.clear();
        for a in &mut self.list {
            if let Some(data) = bsd
                .obj_def(a.def)
                .and_then(|def| a.posado.posar(bsd, def, alpha))
            {
                gpu.update_mesh(a.mesh, &data);
            }
            // El fogonazo, en la boca del arma que lleva en la mano (el primer acople), como se dibuja.
            let (true, Some(c), Some(&(_, lugar)), Some(boca)) =
                (a.fogonazo, &a.cuerpo, a.piezas.first(), a.boca)
            else {
                continue;
            };
            let m = match lugar {
                Lugar::Junta(j, v) => c
                    .ejes(alpha)
                    .and_then(|cuerpo| Some(cuerpo * a.posado.en_junta(j, v)?)),
                Lugar::Mundo(m) => Some(m),
            };
            if let Some(m) = m {
                self.fogonazos.push(m.transform_point3(boca));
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
    /// Los que `ver` no deja ver por su esfera de límites no se dibujan, ni sus acoples.
    pub fn draws<'a>(
        &'a self,
        alpha: f32,
        ver: &'a dyn Fn(Vec3, f32) -> bool,
    ) -> impl Iterator<Item = Draw> + 'a {
        self.list.iter().flat_map(move |a| {
            let visto = a.limites.is_none_or(|(c, r)| ver(c, r));
            let model = match &a.cuerpo {
                None => Some(a.model),
                Some(c) => c.ejes(alpha),
            };
            let model = model.filter(|_| visto);
            let cuerpo = model.map(|model| Draw {
                mesh: a.mesh,
                model,
            });
            let piezas = a.piezas.iter().filter_map(move |&(mesh, lugar)| {
                let model = match lugar {
                    Lugar::Junta(j, v) => model? * a.posado.en_junta(j, v)?,
                    Lugar::Mundo(m) if visto => m,
                    Lugar::Mundo(_) => return None,
                };
                Some(Draw { mesh, model })
            });
            cuerpo.into_iter().chain(piezas)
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
    /// El modelo del arma y la pose que se ve.
    modelo: Option<u32>,
    posado: Posado,
    /// Si se dibuja.
    visible: bool,
    /// La articulación y el punto de la boca del arma (`flashJoint`, `flashPos`).
    boca_junta: u16,
    boca_pos: [i16; 3],
    /// La boca del arma en el espacio del modelo con la pose dibujada.
    boca: Option<Vec3>,
    /// Ha disparado en este paso.
    fogonazo: bool,
    /// La opacidad del arma (`RenderObj.alpha`), que `Player_Draw` baja hasta 0x40 con
    /// `OBJ2_SEMITRANS` y sube después hasta 0x80, y la última que puso su programa (orden 65).
    alfa: Option<i32>,
    alfa_programa: i32,
    /// El giro del arma en los ejes de la vista (derecha, abajo y adelante) en el paso anterior y en este
    /// ([`giro_en_la_vista`]), y el que se dibuja entre los dos.
    giros: [Quat32; 2],
    giro: Quat32,
    /// El cabeceo y la guiñada de la vista en el paso anterior; ninguna si no hay de dónde venir.
    vista: Option<[Angulo; 2]>,
}

/// El giro del cuerpo `cuerpo` (cabeceo y guiñada, `Obj.rot`) en los ejes de la vista `vista` (derecha, abajo y
/// adelante): lo que `Gte_SetPlayerMatrix` (matrix.c:9) multiplica por el modelo del arma. La cámara monta su vista
/// antes de que el jugador se mueva (`Obj_UpdateAll`), así que el dibujo de un paso junta la vista del anterior con el
/// cuerpo ya girado. La vista mira 2 por debajo de su cabeceo a 200 ([`sim::proyectil::altura_mira_camara`]).
fn giro_en_la_vista(vista: [Angulo; 2], cuerpo: [i32; 2]) -> Quat32 {
    let q = |x: f32, y: f32| Quat32::from_rotation_y(y) * Quat32::from_rotation_x(x);
    let x = (vista[0].radianes().tan() - 2.0 / 200.0).atan();
    let [cx, cy] = cuerpo.map(|c| Angulo(c).radianes());
    q(x, vista[1].radianes()).inverse() * q(cx, cy)
}

impl ArmaFp {
    /// Olvida la vista y los giros anteriores: el jugador aparece en otro sitio y el arma sale ya girada como toca,
    /// sin camino desde lo de antes.
    pub fn olvidar(&mut self) {
        self.vista = None;
    }

    /// El giro del arma tras un paso. Si el jugador aparece en otro sitio, sin contar con la vista de antes: al volver,
    /// el original rehace la cámara (`Player_Respawn`: `Camera_Init`, level2p/main_loop.c:482) antes de dibujar el arma.
    fn girar(&mut self, mundo: &Mundo, j: &sim::jugador::Jugador) {
        if j.aparece {
            self.olvidar();
        }
        // Con la cámara de la muerte el arma no lleva el giro del cuerpo (`Gte_SetPlayerMatrix`).
        let vista = mundo
            .entidades
            .get(j.entidad)
            .filter(|_| j.camara.is_none())
            .filter(|_| {
                let v = j.partida.visible.as_ref();
                v.is_none_or(|v| v.vista.is_none())
            })
            .map(|e| [j.cabeceo, e.rot[1]]);
        let previa = std::mem::replace(&mut self.vista, vista);
        let ahora = vista
            .map(|v| giro_en_la_vista(previa.unwrap_or(v), j.giro.rot))
            .unwrap_or_default();
        let sigue = vista.is_some() && previa.is_some();
        self.giros = [if sigue { self.giros[1] } else { ahora }, ahora];
        self.giro = ahora;
    }

    /// La pose que se ve del arma tras un paso. Sin arma, con la animación de muerte acabada,
    /// apuntando con mira, en vuelo o subido a una ametralladora fija, no se dibuja (`Player_Draw`:
    /// solo con el zum normal y sin `PL_MOUNTED` ni `PL_DEATH_FADE_OUT`).
    pub fn sync(
        &mut self,
        _gpu: &mut Gpu,
        bsd: &Bsd,
        esc: &sim::escenario::Escenario,
        mundo: &Mundo,
        yo: usize,
    ) {
        self.visible = false;
        self.fogonazo = false;
        // Lo que no se dibuja no calcula su pose (`Obj_PoseSkeleton` va en el dibujo).
        self.posado.oculto = true;
        let Some(j) = mundo.jugadores.get(yo) else {
            return;
        };
        self.girar(mundo, j);
        // En una vida nueva, hasta que saca el arma (`Player_Restart`), la de antes ya no se ve.
        let armado = j.armas.armado(&esc.armas);
        let Some(d) = j.armas.arma(&esc.armas).filter(|_| armado) else {
            return;
        };
        if j.arma_caida || j.vuelo || j.montado.is_some() || j.armas.zoom != sim::armas::ZOOM_NORMAL
        {
            return;
        }
        let a = &j.armas.anim;
        if a.pose.anim < 0 {
            return;
        }
        let Some(def) = bsd.obj_def(d.modelo) else {
            return;
        };
        // Otra arma es otro modelo, con su propia pose anterior.
        if self.modelo != Some(d.modelo) {
            self.modelo = Some(d.modelo);
            self.posado = Posado {
                oculto: true,
                ..Posado::default()
            };
        }
        // `Player_Draw`: la opacidad que puso el programa, si la ha cambiado, y 2 por paso hacia 0x40
        // con `OBJ2_SEMITRANS` o hacia 0x80 sin ella.
        let mut alfa = match self.alfa {
            Some(v) if a.alfa == self.alfa_programa => v,
            _ => a.alfa,
        };
        self.alfa_programa = a.alfa;
        if a.flags2 & sim::enemigo::obj2::SEMITRANSPARENTE != 0 {
            if alfa > 0x40 {
                alfa -= 2;
            }
        } else if alfa < 0x80 {
            alfa += 2;
        } else {
            alfa = 0x80;
        }
        self.alfa = Some(alfa);
        self.posado
            .paso(bsd, def, &a.pose, (a.semitransparente, alfa));
        if self.posado.ahora.is_none() {
            return;
        }
        self.boca_junta = d.fogonazo_hueso;
        self.boca_pos = d.fogonazo_pos;
        self.visible = true;
        self.fogonazo = j.armas.fogonazo;
    }

    /// Antes de dibujar: la malla a `alpha` del paso anterior al actual y dónde queda la boca.
    pub fn posar(&mut self, gpu: &mut Gpu, bsd: &Bsd, alpha: f32) {
        if !self.visible {
            return;
        }
        self.giro = self.giros[0].slerp(self.giros[1], alpha);
        let Some(def) = self.modelo.and_then(|m| bsd.obj_def(m)) else {
            return;
        };
        let Some(data) = self.posado.posar(bsd, def, alpha) else {
            return;
        };
        // Su niebla va con la proyección de las manos.
        let mut data = data;
        data.marcar(render::FACE_HANDS);
        match self.mesh {
            Some(m) => gpu.update_mesh(m, &data),
            None => self.mesh = Some(gpu.create_mesh(&data)),
        }
        // `RenderObj_JointToWorld`: `flashPos` girado con su articulación más la articulación.
        self.boca = self
            .posado
            .en_junta(i32::from(self.boca_junta), self.boca_pos)
            .map(|m| m.transform_point3(Vec3::ZERO));
    }

    pub fn mesh(&self) -> Option<MeshId> {
        self.mesh
    }

    /// El arma vista desde `camera`: el modelo (+Y abajo) con su origen en el ojo, en el espacio de la
    /// vista y con x e y escaladas como en `Gte_SetPlayerMatrix`: las dos primeras filas de la matriz de
    /// la cámara × 3 y proyectado a 0x85 en vez de 0x190. Gira con el cuerpo del jugador, que va por detrás de la
    /// vista ([`giro_en_la_vista`]).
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
            * Mat4::from_quat(self.giro)
    }
}

/// Los saltos de un jugador, para las pruebas de lo que se dibuja entre un paso y otro.
#[cfg(test)]
pub(crate) mod saltos {
    use sim::comando::accion;
    use sim::escenario::{Escenario, Nodo, Tri, Zona};
    use sim::fijo::{Angulo, Vec3Fx};
    use sim::{Comando, Mundo};

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Salto {
        Muerte,
        Transporte,
        Reinicio,
    }
    pub const SALTOS: [Salto; 3] = [Salto::Muerte, Salto::Transporte, Salto::Reinicio];

    /// Un suelo llano a la altura 0.
    fn suelo() -> Zona {
        const L: i16 = 8000;
        Zona {
            x0: -L,
            z0: -L,
            x1: L,
            z1: L,
            nodos: vec![Nodo::Hoja {
                desde: 0,
                cuenta: 2,
                celda: 0,
            }],
            indices: vec![0, 1],
            vertices: vec![[-L, 0, -L], [L, 0, L], [L, 0, -L], [-L, 0, L]],
            normales: vec![[0, i16::MIN, 0]],
            tris: [[0, 1, 2], [0, 3, 1]]
                .map(|v| Tri { v, normal: 0, d: 0 })
                .to_vec(),
        }
    }

    /// Dos jugadores en una partida de LEVEL2P con una salida lejos y girada; el primero, mirando a otro lado.
    pub fn mundo() -> (Escenario, Mundo) {
        let mut esc = Escenario {
            zonas: vec![suelo()],
            ..Default::default()
        };
        esc.partida.activa = true;
        esc.partida.salidas = vec![sim::partida::Salida {
            pos: [4000, 0, 4000],
            rot: [0, 512, 0],
        }];
        // Un cuerpo que cambia de fotograma en cada paso: la marca donde se dibuja le sigue.
        let anim = sim::partida::AnimCuerpo {
            ultimo: 7,
            rapidez: 0x1_0000,
            ..Default::default()
        };
        let postura = sim::cuerpo::Postura {
            q: vec![[0, 0, 0, 0x1000]; 22],
            raiz: [0; 3],
        };
        for k in 0..2 {
            esc.partida.cuerpos[k] = vec![anim.clone(); 0x2E];
            esc.partida.modelos[k].poses = vec![vec![postura.clone(); 8]; 25];
        }
        let mut m = Mundo::new(1);
        for x in [0, 3000] {
            m.add_jugador(sim::jugador::Inicio {
                pos: Vec3Fx::de_unidades([x, 0, 0]),
                guinada: Angulo::de_unidades(512),
                cabeceo: Angulo(0),
            });
        }
        let girar = Comando {
            guinada: Angulo::de_unidades(300).0,
            ..Default::default()
        };
        for _ in 0..4 {
            m.paso(&esc, &[girar, Comando::default()]);
        }
        // El transporte conserva lo que gira el cuerpo (`spin`).
        parar(&esc, &mut m);
        parar(&esc, &mut m);
        (esc, m)
    }

    /// Un paso con los dos quietos.
    pub fn parar(esc: &Escenario, m: &mut Mundo) {
        m.paso(esc, &[Comando::default(); 2]);
    }

    /// Un paso con el primero andando y girando.
    pub fn andar(esc: &Escenario, m: &mut Mundo) {
        let sitio = |m: &Mundo| m.entidad_jugador(0).map(|e| (e.pos, e.rot[1]));
        let antes = sitio(m);
        let c = Comando {
            andar: 127,
            guinada: Angulo::de_unidades(100).0,
            ..Default::default()
        };
        m.paso(esc, &[c, Comando::default()]);
        let (a, b) = (antes.unwrap(), sitio(m).unwrap());
        assert!(a.0 != b.0 && a.1 != b.1, "no se mueve");
    }

    /// Da los pasos hasta el del salto del primer jugador, y mira cada uno con `ver`. Devuelve cuántos.
    pub fn dar(salto: Salto, esc: &Escenario, m: &mut Mundo, mut ver: impl FnMut(&Mundo)) -> u32 {
        let acciones = match salto {
            Salto::Muerte => {
                m.jugadores[0].herir(i32::MAX);
                0
            }
            Salto::Transporte => {
                m.conceder(0, sim::partida::Poder::Transporte, 0);
                accion::USAR
            }
            Salto::Reinicio => accion::REINICIAR,
        };
        let c = Comando {
            acciones,
            ..Default::default()
        };
        let antes = m.entidad_jugador(0).unwrap().rot[1];
        for n in 1..1000 {
            m.paso(esc, &[c, Comando::default()]);
            ver(m);
            let j = &m.jugadores[0];
            if j.aparece {
                assert_eq!(j.muerte, 0);
                assert_ne!(m.entidad_jugador(0).unwrap().rot[1], antes);
                return n;
            }
        }
        panic!("{salto:?}: no aparece");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Al volver a la vida en LEVEL2P, transportarse o reiniciar, el arma no se tuerce por la vista de antes: ni en ese
    /// paso ni en el camino al siguiente (`Player_Respawn`: `Camera_Init`, level2p/main_loop.c:482).
    #[test]
    fn el_arma_sale_recta_al_aparecer() {
        use saltos::{SALTOS, andar, dar, mundo, parar};
        let torcida = |g: Quat32| (g * Vec3::Z).angle_between(Vec3::Z).to_degrees();
        for salto in SALTOS {
            let (esc, mut m) = mundo();
            let mut a = ArmaFp::default();
            a.girar(&m, &m.jugadores[0]);
            dar(salto, &esc, &mut m, |m| a.girar(m, &m.jugadores[0]));
            for _ in 0..2 {
                let g = a.giros.map(torcida);
                assert!(g.iter().all(|&g| g < 1.0), "{salto:?} {g:?}");
                parar(&esc, &mut m);
                a.girar(&m, &m.jugadores[0]);
            }
            // Y al girar vuelve a ir de un paso a otro.
            let antes = a.giros[1];
            andar(&esc, &mut m);
            a.girar(&m, &m.jugadores[0]);
            assert!(a.giros[0] == antes && a.giros[1] != antes, "{salto:?}");
        }
    }

    /// Con la cámara en su cuerpo (`CAM_BODY`) no hay vista en primera persona con la que torcer el arma.
    #[test]
    fn el_arma_no_gira_con_la_camara_del_muerto() {
        let (esc, mut m) = saltos::mundo();
        let mut a = ArmaFp::default();
        a.girar(&m, &m.jugadores[0]);
        saltos::andar(&esc, &mut m);
        a.girar(&m, &m.jugadores[0]);
        assert!(a.vista.is_some());
        m.jugadores[0].partida.visible.as_mut().unwrap().vista = Some([[0; 3]; 3]);
        a.girar(&m, &m.jugadores[0]);
        assert!(a.vista.is_none());
    }

    /// Olvidada la vista (vida nueva en LEVEL, cambio de nivel, al ponerse al día en red), tampoco.
    #[test]
    fn el_arma_olvida_la_vista() {
        let mut m = saltos::mundo().1;
        let mut a = ArmaFp::default();
        a.girar(&m, &m.jugadores[0]);
        let e = m.jugadores[0].entidad;
        m.entidades.get_mut(e).unwrap().rot[1] = Angulo::de_unidades(3000);
        m.jugadores[0].giro.rot[1] = Angulo::de_unidades(3000).0;
        a.olvidar();
        a.girar(&m, &m.jugadores[0]);
        assert!(a.giros[0] == a.giros[1]);
        assert!((a.giro * Vec3::Z).angle_between(Vec3::Z).to_degrees() < 1.0);
    }

    fn q(x: i16, w: i16) -> Quat {
        Quat { x, y: 0, z: 0, w }
    }

    #[test]
    fn la_mezcla_va_por_cuartos_y_la_raiz_en_enteros() {
        let prev = Postura {
            q: vec![q(0, 0x1000)],
            raiz: [0, -7, 100],
        };
        let t = Postura {
            q: vec![q(0, 0x1000)],
            raiz: [8, 9, 3],
        };
        assert!(mezcla(&prev, &t, 0) == prev);
        // Desplazamiento aritmético: los negativos redondean hacia abajo.
        assert_eq!(mezcla(&prev, &t, 1).raiz, [2, -3, 75]);
        assert_eq!(mezcla(&prev, &t, 2).raiz, [4, 1, 51]);
        assert_eq!(mezcla(&prev, &t, 3).raiz, [6, 5, 28]);
    }

    #[test]
    fn entre_pasos_los_extremos_son_las_poses() {
        let a = Postura {
            q: vec![q(0, 0x1000)],
            raiz: [0; 3],
        };
        let b = Postura {
            q: vec![q(0x1000, 0)],
            raiz: [10, 0, 0],
        };
        assert!(entre(&a, &b, 0.0) == a);
        assert!(entre(&a, &b, 1.0) == b);
        let m = entre(&a, &b, 0.5);
        assert_eq!(m.raiz, [5, 0, 0]);
        // A medio camino y con la longitud de 1.
        assert_eq!((m.q[0].x, m.q[0].w), (2896, 2896));
        // Por el camino corto: el opuesto es el mismo giro.
        let c = Postura {
            q: vec![q(0, -0x1000)],
            raiz: [0; 3],
        };
        assert_eq!(entre(&a, &c, 0.5).q[0].w, 0x1000);
    }

    /// El arma gira en la pantalla lo que el cuerpo se aparta de la vista (`Gte_SetPlayerMatrix`): va detrás al girar,
    /// sube con el cabeceo y solo le queda lo que la cámara mira por debajo (2 a 200) si van a la par.
    #[test]
    fn el_arma_gira_con_el_cuerpo() {
        let u = |a: i32| Angulo(a << 16);
        // Hacia dónde mira el cañón (+Z del modelo) en los ejes de la vista: derecha, abajo y adelante.
        let canon =
            |vista, cuerpo: [i32; 2]| giro_en_la_vista(vista, cuerpo.map(|c| c << 16)) * Vec3::Z;
        for y in [0, 700, 4000] {
            let c = canon([u(0), u(y)], [0, y]);
            assert!(c.x.abs() < 1e-5 && (c.y + 0.01).abs() < 1e-4, "{c}");
        }
        // La vista gira a la derecha 64 y el cuerpo aún no: el arma queda a la izquierda.
        let c = canon([u(0), u(64)], [0, 0]);
        assert!((c.x + (64.0 * TAU / 4096.0).sin()).abs() < 1e-4, "{c}");
        // El cuerpo 64 más arriba que la vista: el arma sube.
        let c = canon([u(0), u(0)], [64, 0]);
        assert!(c.y < -0.1 && c.x.abs() < 1e-5, "{c}");
    }
}
