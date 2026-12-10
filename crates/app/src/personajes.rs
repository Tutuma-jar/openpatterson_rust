//! Modelos con esqueleto (enemigos y objetos animados): la simulación lleva su animación y su
//! fotograma, y aquí su malla se rehace en CPU cuando cambian. Sin los programas de animación
//! (`AnimDef.cmds`): solo las poses.

use assets::bsd::pose::{frame_pose, skin};
use assets::bsd::{Bsd, ObjDef};
use render::glam::Mat4;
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
