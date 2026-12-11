//! Poses de los esqueletos: interpolación entre fotogramas clave (`RenderObj_UnpackPose`, `pose.c`),
//! matriz de cada cuaternión (`Quat_ToMatrix`) y vértices de cada hueso (`Skin_TransformBones`,
//! `src/main/skin_asm.h`), en el mismo punto fijo que el original.

use super::{Bone, PoseFrame, Quat, SkinVertSet};

/// Por debajo de este `1 − coseno` (4.12) entre dos cuaterniones la interpolación es lineal
/// (`k_SlerpLinear`, 0x8009EAAC en LEVEL.BIN).
pub const SLERP_LINEAR: i32 = 140;

/// Margen alrededor de 0x1000 del coseno (4.12) en el que dos cuaterniones se toman por iguales
/// (`k_SlerpEps`, 0x8009EAB0 en LEVEL.BIN).
pub const SLERP_EPS: i32 = 8;

/// Matriz de giro en 4.12: `m[fila][columna]`, que se aplica como `m · v`.
pub type Matrix = [[i32; 3]; 3];

/// La identidad en 4.12.
pub const IDENTITY: Matrix = [[0x1000, 0, 0], [0, 0x1000, 0], [0, 0, 0x1000]];

/// `rsin` de libgte: seno en 4.12 de un ángulo de 4096 por vuelta. La original sale de una tabla; aquí
/// se calcula y se redondea (la diferencia, si la hay, es de una unidad).
fn rsin(a: i32) -> i32 {
    ((f64::from(a) * std::f64::consts::TAU / 4096.0).sin() * 4096.0).round() as i32
}

/// `ratan2` de libgte: ángulo de (x, y) en 4096 por vuelta (calculado, como [`rsin`]).
fn ratan2(y: i32, x: i32) -> i32 {
    (f64::from(y).atan2(f64::from(x)) * 2048.0 / std::f64::consts::PI).round() as i32
}

/// `SquareRoot12` de libgte: raíz cuadrada de un 4.12 en 4.12 (calculada, como [`rsin`]).
fn sqrt12(x: i32) -> i32 {
    if x <= 0 {
        return 0;
    }
    ((i64::from(x) << 12) as f64).sqrt() as i32
}

/// Interpola `quarters` cuartos (1, 2 o 3) del camino de `a` a `b`, como `inl_SlerpQuarter`,
/// `inl_SlerpHalf` e `inl_Slerp3Quarters` (`pose.c`): por el camino corto, lineal si están muy cerca y,
/// si no, con los pesos sen((1−t)·θ)/sen θ y sen(t·θ)/sen θ. Si casi coinciden, el de 1/4 copia `a` y
/// los otros dos copian `b`. Con otro número de cuartos devuelve `a`.
pub fn slerp(a: Quat, b: Quat, quarters: u8) -> Quat {
    if !(1..=3).contains(&quarters) {
        return a;
    }
    let a = [a.x, a.y, a.z, a.w].map(i32::from);
    let b = [b.x, b.y, b.z, b.w].map(i32::from);
    let quat = |v: [i32; 4]| Quat {
        x: v[0] as i16,
        y: v[1] as i16,
        z: v[2] as i16,
        w: v[3] as i16,
    };
    let mut d = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3] + 0x800) >> 12;
    if (0x1000 - SLERP_EPS..=0x1000 + SLERP_EPS).contains(&d) {
        return quat(if quarters == 1 { a } else { b });
    }
    let neg = d < 0;
    if neg {
        d = -d;
    }
    // Lineal: el de 1/2 con el signo de `b` cambiado da (a − b + 1) >> 1, y así los demás.
    let s = sqrt12((0x0100_0800 - d * d) >> 12);
    if 0x1000 - d < SLERP_LINEAR || s <= 0 {
        let nb = b.map(|c| if neg { -c } else { c });
        return quat(std::array::from_fn(|i| match quarters {
            1 => a[i] + ((nb[i] - a[i] + 2) >> 2),
            2 => (a[i] + nb[i] + 1) >> 1,
            _ => nb[i] + ((a[i] - nb[i] + 2) >> 2),
        }));
    }
    let ang = ratan2(s, d);
    let h = if quarters == 2 {
        (ang + 1) >> 1
    } else {
        (ang + 2) >> 2
    };
    let ka = (rsin(ang - h) << 17) / s;
    let mut kb = (rsin(h) << 17) / s;
    if neg {
        kb = -kb;
    }
    // El de 3/4 cambia los pesos de sitio (y con el signo de `b` cambiado da el cuaternión opuesto, que
    // es el mismo giro).
    let (ka, kb) = if quarters == 3 { (kb, ka) } else { (ka, kb) };
    quat(std::array::from_fn(|i| {
        ((i64::from(ka) * i64::from(a[i]) + i64::from(kb) * i64::from(b[i]) + 0x10000) >> 17) as i32
    }))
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

/// Matriz de giro de un cuaternión (`Quat_ToMatrix`, SLUS; `inl_QuatToMatrix`, `inlines.h`): los
/// productos van en 4.12 con el redondeo del GTE, y sale la traspuesta de la matriz habitual (gira con
/// el conjugado).
pub fn quat_matrix(q: Quat) -> Matrix {
    let [x, y, z, w] = [q.x, q.y, q.z, q.w].map(i32::from);
    // Cada término es la suma de dos productos desplazada 12 bits de una vez, como el GTE (rtv0 con sf).
    let p = |a: i32, b: i32, c: i32, d: i32| (2 * (a * b + c * d)) >> 12;
    [
        [p(x, x, w, w) - 0x1000, p(x, y, z, w), p(x, z, -w, y)],
        [p(x, y, -z, w), p(y, y, w, w) - 0x1000, p(y, z, w, x)],
        [
            p(x, z, y, w),
            p(y, z, -x, w),
            ((((z * z) >> 12) + ((w * w) >> 12)) << 1) - 0x1000,
        ],
    ]
}

/// `m · v` en 4.12, sin desplazar.
fn mul(m: &Matrix, v: [i32; 3]) -> [i64; 3] {
    m.map(|r| (0..3).map(|i| i64::from(r[i]) * i64::from(v[i])).sum())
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
    let t = root_pos.map(|c| i64::from(c) << 19);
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
        let d = mul(m, bone.pos.map(i32::from));
        let pos: [i64; 3] = std::array::from_fn(|k| t[k] + (d[k] << 7));
        // (t·2 + 0x80000) >> 20: la posición redondeada.
        let tr = pos.map(|c| ((c * 2 + 0x80000) >> 20) as i32);
        out.groups[joint] = group
            .iter()
            .map(|v| {
                let r = mul(&own, [v[0], v[1], v[2]].map(i32::from));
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
