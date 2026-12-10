//! Modelos con esqueleto (enemigos y objetos animados): la simulación lleva su animación y su
//! fotograma, y aquí su malla se rehace en CPU cuando cambian. Sin los programas de animación
//! (`AnimDef.cmds`): solo las poses.

use std::f32::consts::{PI, TAU};

use assets::bsd::pose::{frame_pose, skin};
use assets::bsd::{Bsd, ClassExt, ObjDef};
use game::Nivel;
use render::glam::{Mat4, Vec3};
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
}

#[derive(Default)]
pub struct Personajes {
    list: Vec<Animado>,
}

/// La malla del modelo `def` en el fotograma `frame` de su animación número `anim`. La animación
/// puede pedir la malla de otro modelo (`PoseAnim.alt_model`, como `AnimCmd_Frame`); los huesos son
/// siempre los suyos.
fn malla(bsd: &Bsd, def: &ObjDef, anim: usize, frame: usize) -> Option<MeshData> {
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
    Some(render::escena::skin_mesh(mesh, &s))
}

impl Personajes {
    /// Añade el modelo de la entidad `entidad` en `model`, con la pose `(animación, fotograma)`.
    /// `false` si no se puede dibujar.
    pub fn add(
        &mut self,
        gpu: &mut Gpu,
        bsd: &Bsd,
        def: &ObjDef,
        entidad: Handle,
        model: Mat4,
        pose: (u16, u16),
    ) -> bool {
        let Some(data) = malla(bsd, def, usize::from(pose.0), usize::from(pose.1)) else {
            return false;
        };
        log::debug!(
            "con esqueleto: {:08X} en {:?}",
            def.id,
            model.w_axis.truncate()
        );
        self.list.push(Animado {
            entidad,
            def: def.id,
            mesh: gpu.create_mesh(&data),
            model,
            pose,
        });
        true
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Rehace la malla de los que la simulación ha cambiado de animación o de fotograma.
    pub fn sync(&mut self, gpu: &mut Gpu, bsd: &Bsd, mundo: &Mundo) {
        for a in &mut self.list {
            let Some(anim) = mundo.entidades.get(a.entidad).and_then(|e| e.anim.as_ref()) else {
                continue;
            };
            let pose = (anim.numero(), anim.fotograma);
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
        self.list.iter().map(|a| a.mesh)
    }

    pub fn draws(&self) -> impl Iterator<Item = Draw> + '_ {
        self.list.iter().map(|a| Draw {
            mesh: a.mesh,
            model: a.model,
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
