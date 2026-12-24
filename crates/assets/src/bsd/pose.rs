//! Poses de los esqueletos: interpolación entre fotogramas clave (`RenderObj_UnpackPose`, `pose.c`),
//! matriz de cada cuaternión (`Quat_ToMatrix`) y vértices de cada hueso (`Skin_TransformBones`,
//! `src/main/skin_asm.h`), en el mismo punto fijo que el original.

// Las cuentas de los cuaterniones son de libgte: las mismas que usa la simulación.
use libgte::cuaternion::{self, hijo, por_vector};
pub use libgte::cuaternion::{
    IDENTIDAD as IDENTITY, MEZCLA_IGUALES as SLERP_EPS, MEZCLA_LINEAL as SLERP_LINEAR,
    Matriz as Matrix,
};

use super::{Bone, PoseFrame, Quat, SkinVertSet};

impl Quat {
    /// x, y, z, w.
    pub fn xyzw(self) -> [i16; 4] {
        [self.x, self.y, self.z, self.w]
    }

    /// De x, y, z, w.
    pub fn de_xyzw([x, y, z, w]: [i16; 4]) -> Self {
        Self { x, y, z, w }
    }
}

/// Interpola `quarters` cuartos (1, 2 o 3) del camino de `a` a `b` ([`cuaternion::mezclar`]).
pub fn slerp(a: Quat, b: Quat, quarters: u8) -> Quat {
    Quat::de_xyzw(cuaternion::mezclar(a.xyzw(), b.xyzw(), quarters))
}

/// La pose del fotograma `frame` de una animación (sus fotogramas, de `PoseAnim::frames`), como
/// `RenderObj_UnpackPose` (0x80084C7C, `pose.c`): la de la clave si lo es y, si no, 1/4, 1/2 o 3/4 del
/// camino entre la clave anterior (`blend & 0xF` atrás) y la siguiente (`blend >> 4` adelante); con dos
/// fotogramas entre ellas, siempre la mitad. `None` si el fotograma o sus claves no existen.
pub fn frame_pose(frames: &[PoseFrame], frame: usize) -> Option<Vec<Quat>> {
    let f = frames.get(frame)?;
    let n = f.num_joints as usize;
    if let Some(q) = &f.quats {
        return Some(q.iter().copied().take(n).collect());
    }
    let prev = frame.checked_sub(usize::from(f.blend & 0xF))?;
    let next = frame + usize::from(f.blend >> 4);
    let k = if next - prev == 2 { 2 } else { frame - prev };
    let a = frames.get(prev)?.quats.as_ref()?;
    let b = frames.get(next)?.quats.as_ref()?;
    if a.len() < n || b.len() < n {
        return None;
    }
    Some((0..n).map(|i| slerp(a[i], b[i], k.min(3) as u8)).collect())
}

/// Matriz de giro de un cuaternión ([`cuaternion::matriz`]).
pub fn quat_matrix(q: Quat) -> Matrix {
    cuaternion::matriz(q.xyzw())
}

/// Vértices de una malla con piel ya colocados por la pose.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Skinned {
    /// Por articulación, sus vértices en el espacio del modelo (vacío si su hueso no se recorrió).
    pub groups: Vec<Vec<[i16; 3]>>,
    /// Por articulación, dónde queda (`RenderObj.jointPos`).
    pub joints: Vec<Option<[i16; 3]>>,
    /// El último vértice colocado (en el orden del recorrido, que es el de la lista de vértices del
    /// original): el último que proyecta `RenderObj_DrawSkinMesh`, cuya profundidad da la niebla de toda
    /// la malla.
    pub last: Option<[i16; 3]>,
}

/// Coloca los vértices de `set` con la pose `pose` (un cuaternión por articulación), recorriendo el
/// árbol de huesos desde `root` como `Skin_TransformBones` (SLUS, desde `RenderObj_SkinVerts`):
///
/// - la rotación de cada hueso es la de su cuaternión, sin componer con la del padre;
/// - su posición es la del padre más la rotación del padre por `Bone.pos`, con 19 bits de fracción; la
///   del hueso raíz parte de `root_pos` (la raíz del fotograma, `PoseFrame.root`);
/// - sus vértices son su rotación por cada uno más su posición redondeada.
///
/// Un hueso cuya articulación no tiene cuaternión no hace nada y corta también a sus hermanos
/// siguientes y a sus hijos; si no tiene grupo de vértices, igual. El original deja pasar la
/// articulación igual al número (lee una de más); aquí también se corta.
pub fn skin(
    bones: &[Bone],
    root: usize,
    pose: &[Quat],
    root_pos: [i16; 3],
    set: &SkinVertSet,
) -> Skinned {
    let mut out = Skinned {
        groups: vec![Vec::new(); set.groups.len()],
        joints: vec![None; set.groups.len()],
        last: None,
    };
    let t = cuaternion::raiz_fraccion(root_pos);
    let mut budget = bones.len();
    walk(
        bones,
        Some(root),
        &IDENTITY,
        t,
        pose,
        set,
        &mut out,
        &mut budget,
    );
    out
}

/// Un hueso y sus hermanos siguientes con la matriz `m` y la posición `t` (con 19 bits de fracción) del
/// padre. `budget` corta los árboles con ciclos.
#[allow(clippy::too_many_arguments)]
fn walk(
    bones: &[Bone],
    mut next: Option<usize>,
    m: &Matrix,
    t: [i64; 3],
    pose: &[Quat],
    set: &SkinVertSet,
    out: &mut Skinned,
    budget: &mut usize,
) {
    while let Some(i) = next {
        let Some(bone) = bones.get(i) else { return };
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let joint = usize::from(bone.joint);
        let (Some(&q), Some(group)) = (pose.get(joint), set.groups.get(joint)) else {
            return;
        };
        let own = quat_matrix(q);
        let (pos, tr) = hijo(m, t, bone.pos);
        out.groups[joint] = group
            .iter()
            .map(|v| {
                let r = por_vector(&own, [v[0], v[1], v[2]]);
                std::array::from_fn(|k| ((r[k] >> 12) as i32 + tr[k]) as i16)
            })
            .collect();
        if let Some(&v) = out.groups[joint].last() {
            out.last = Some(v);
        }
        walk(bones, bone.child, &own, pos, pose, set, out, budget);
        out.joints[joint] = Some(tr.map(|c| c as i16));
        next = bone.sibling;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bsd::PoseVec;

    const ID: Quat = Quat {
        x: 0,
        y: 0,
        z: 0,
        w: 0x1000,
    };
    /// 90° alrededor de Y.
    const Y90: Quat = Quat {
        x: 0,
        y: 2896,
        z: 0,
        w: 2896,
    };

    fn cerca(a: Quat, b: Quat, tol: i16) -> bool {
        [a.x - b.x, a.y - b.y, a.z - b.z, a.w - b.w]
            .iter()
            .all(|d| d.abs() <= tol)
    }

    fn key(q: Option<Vec<Quat>>, blend: u8) -> PoseFrame {
        PoseFrame {
            motion: PoseVec::default(),
            root: PoseVec::default(),
            rot: [0; 3],
            blend,
            num_joints: 1,
            quats: q,
        }
    }

    #[test]
    fn matriz_de_un_cuaternion() {
        assert_eq!(quat_matrix(ID), IDENTITY);
        // La traspuesta del giro habitual de 90° en Y: x pasa a −z… al revés.
        let m = quat_matrix(Y90);
        let esperada = [[0, 0, -0x1000], [0, 0x1000, 0], [0x1000, 0, 0]];
        for f in 0..3 {
            for c in 0..3 {
                assert!((m[f][c] - esperada[f][c]).abs() <= 2, "{m:?}");
            }
        }
    }

    #[test]
    fn interpolacion_por_cuartos() {
        // Mitad del camino: 45° en Y.
        let q45 = Quat {
            x: 0,
            y: 1567,
            z: 0,
            w: 3784,
        };
        assert!(cerca(slerp(ID, Y90, 2), q45, 2), "{:?}", slerp(ID, Y90, 2));
        // Un cuarto y tres cuartos: 22,5° y 67,5°.
        let q22 = Quat {
            x: 0,
            y: 799,
            z: 0,
            w: 4017,
        };
        let q67 = Quat {
            x: 0,
            y: 2276,
            z: 0,
            w: 3406,
        };
        assert!(cerca(slerp(ID, Y90, 1), q22, 2), "{:?}", slerp(ID, Y90, 1));
        assert!(cerca(slerp(ID, Y90, 3), q67, 2), "{:?}", slerp(ID, Y90, 3));
        // Con el segundo del otro lado de la esfera sale el mismo giro.
        let menos = Quat {
            x: 0,
            y: -2896,
            z: 0,
            w: -2896,
        };
        assert!(cerca(slerp(ID, menos, 2), q45, 2));
        // Iguales: el de 1/4 copia el primero y los otros, el segundo.
        let casi = Quat { w: 0x0FFF, ..ID };
        assert_eq!(slerp(ID, casi, 1), ID);
        assert_eq!(slerp(ID, casi, 2), casi);
        // Muy cerca: lineal.
        let cerca_y = Quat {
            y: 400,
            w: 4076,
            ..ID
        };
        assert_eq!(
            slerp(ID, cerca_y, 2),
            Quat {
                y: 200,
                w: 4086,
                ..ID
            }
        );
    }

    #[test]
    fn pose_entre_claves() {
        let frames = vec![
            key(Some(vec![ID]), 0),
            key(None, 1 | 3 << 4),
            key(None, 2 | 2 << 4),
            key(None, 3 | 1 << 4),
            key(Some(vec![Y90]), 0),
            key(None, 1 | 1 << 4),
            key(Some(vec![ID]), 0),
        ];
        assert_eq!(frame_pose(&frames, 0), Some(vec![ID]));
        assert_eq!(frame_pose(&frames, 1), Some(vec![slerp(ID, Y90, 1)]));
        assert_eq!(frame_pose(&frames, 2), Some(vec![slerp(ID, Y90, 2)]));
        assert_eq!(frame_pose(&frames, 3), Some(vec![slerp(ID, Y90, 3)]));
        // Con dos fotogramas entre claves, la mitad.
        assert_eq!(frame_pose(&frames, 5), Some(vec![slerp(Y90, ID, 2)]));
        assert_eq!(frame_pose(&frames, 7), None);
        // Claves que no existen.
        assert_eq!(frame_pose(&[key(None, 1 | 1 << 4)], 0), None);
    }

    fn bone(joint: u16, pos: [i16; 3], child: Option<usize>, sibling: Option<usize>) -> Bone {
        Bone {
            joint,
            pos,
            pad: 0,
            child,
            sibling,
        }
    }

    #[test]
    fn vertices_de_cada_hueso() {
        // Raíz (articulación 0) en el origen y un hijo (1) a 100 en x, girado 90° en Y.
        let bones = [
            bone(0, [0, 0, 0], Some(1), None),
            bone(1, [100, 0, 0], None, None),
        ];
        let set = SkinVertSet {
            groups: vec![vec![[1, 2, 3, 0]], vec![[0, 0, 50, 0]]],
        };
        let s = skin(&bones, 0, &[ID, Y90], [10, 20, 30], &set);
        assert_eq!(s.groups[0], vec![[11, 22, 33]]);
        assert_eq!(s.joints[0], Some([10, 20, 30]));
        assert_eq!(s.joints[1], Some([110, 20, 30]));
        // (0, 0, 50) con la matriz traspuesta: hacia −x.
        let v = s.groups[1][0];
        assert!(
            (v[0] - 60).abs() <= 1 && v[1] == 20 && (v[2] - 30).abs() <= 1,
            "{v:?}"
        );

        // El hijo gira con la rotación del padre: con la raíz a 90°, el hijo queda en z.
        let s = skin(&bones, 0, &[Y90, ID], [0, 0, 0], &set);
        let j = s.joints[1].unwrap();
        assert!(j[0].abs() <= 1 && (j[2] - 100).abs() <= 1, "{j:?}");
    }

    #[test]
    fn un_hueso_sin_pose_corta_a_sus_hermanos() {
        let bones = [
            bone(0, [0, 0, 0], Some(1), None),
            bone(5, [0, 0, 0], None, Some(2)),
            bone(1, [0, 0, 0], None, None),
        ];
        let set = SkinVertSet {
            groups: vec![vec![[0, 0, 0, 0]], vec![[1, 1, 1, 0]]],
        };
        let s = skin(&bones, 0, &[ID, ID], [0, 0, 0], &set);
        assert_eq!(s.groups[0].len(), 1);
        assert!(s.groups[1].is_empty());
        assert_eq!(s.joints[1], None);
        // Un ciclo no se recorre para siempre.
        let ciclo = [bone(0, [0, 0, 0], Some(0), None)];
        skin(&ciclo, 0, &[ID], [0, 0, 0], &set);
    }
}
