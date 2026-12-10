//! Modelos con esqueleto (enemigos y objetos animados): reproducen en bucle una animación de pose
//! y su malla se rehace en cada paso de lógica, en CPU. Sin los programas de animación
//! (`AnimDef.cmds`): solo las poses.

use assets::bsd::pose::{frame_pose, skin};
use assets::bsd::{Bsd, ObjDef};
use render::glam::Mat4;
use render::{Draw, Gpu, MeshData, MeshId};

/// Un modelo animado de la escena.
struct Animado {
    /// Id de su `ObjDef`.
    def: u32,
    mesh: MeshId,
    model: Mat4,
    /// Sus animaciones que existen: índices en `ObjDef.anim` (el número de animación).
    anims: Vec<usize>,
    /// La que se reproduce, en `anims`, y su fotograma.
    cur: usize,
    frame: usize,
}

#[derive(Default)]
pub struct Personajes {
    list: Vec<Animado>,
}

/// Si el modelo tiene esqueleto: animaciones, huesos y malla con piel.
pub fn tiene_esqueleto(def: &ObjDef) -> bool {
    def.anim.is_some() && def.bones.is_some() && def.skin_mesh.is_some()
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

/// Cuántos fotogramas tiene la animación número `anim` del modelo.
fn fotogramas(bsd: &Bsd, def: &ObjDef, anim: usize) -> usize {
    def.anim
        .as_ref()
        .and_then(|a| *a.get(anim)?)
        .and_then(|i| bsd.anims.get(i))
        .map_or(0, |pa| pa.frames(&bsd.anim_keys).len())
}

impl Personajes {
    /// Añade un modelo con esqueleto en `model`, con su primera animación con fotogramas (la del
    /// fotograma 0 que copia `InitRenderObject` es la 0). `false` si no se puede dibujar.
    pub fn add(&mut self, gpu: &mut Gpu, bsd: &Bsd, def: &ObjDef, model: Mat4) -> bool {
        let n = def.anim.as_ref().map_or(0, Vec::len);
        let anims: Vec<usize> = (0..n).filter(|&a| fotogramas(bsd, def, a) > 0).collect();
        let Some(data) = anims.first().and_then(|&a| malla(bsd, def, a, 0)) else {
            return false;
        };
        log::debug!(
            "con esqueleto: {:08X} en {:?}, {} animaciones",
            def.id,
            model.w_axis.truncate(),
            anims.len()
        );
        self.list.push(Animado {
            def: def.id,
            mesh: gpu.create_mesh(&data),
            model,
            anims,
            cur: 0,
            frame: 0,
        });
        true
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Un fotograma más de cada uno (`Obj_UpdateAnim` avanza uno por fotograma de juego), en bucle.
    pub fn tick(&mut self, gpu: &mut Gpu, bsd: &Bsd) {
        for a in &mut self.list {
            let Some(def) = bsd.obj_def(a.def) else {
                continue;
            };
            let anim = a.anims[a.cur];
            a.frame += 1;
            if a.frame >= fotogramas(bsd, def, anim) {
                a.frame = 0;
            }
            if let Some(data) = malla(bsd, def, anim, a.frame) {
                gpu.update_mesh(a.mesh, &data);
            }
        }
    }

    /// Pone a todos los que la tienen la animación número `anim`.
    pub fn poner(&mut self, gpu: &mut Gpu, bsd: &Bsd, anim: usize) {
        for a in &mut self.list {
            let Some(cur) = a.anims.iter().position(|&n| n == anim) else {
                continue;
            };
            a.cur = cur;
            a.frame = 0;
            if let Some(data) = bsd.obj_def(a.def).and_then(|def| malla(bsd, def, anim, 0)) {
                gpu.update_mesh(a.mesh, &data);
            }
        }
    }

    /// Pasa todos a su siguiente animación.
    pub fn siguiente(&mut self, gpu: &mut Gpu, bsd: &Bsd) {
        for a in &mut self.list {
            a.cur = (a.cur + 1) % a.anims.len();
            a.frame = 0;
            if let Some(data) = bsd
                .obj_def(a.def)
                .and_then(|def| malla(bsd, def, a.anims[a.cur], 0))
            {
                gpu.update_mesh(a.mesh, &data);
            }
        }
        if let Some(a) = self.list.first() {
            log::info!(
                "animación {} de {} (el primero: número {})",
                a.cur + 1,
                a.anims.len(),
                a.anims[a.cur]
            );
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
