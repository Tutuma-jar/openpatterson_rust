//! Las paredes quemadas (`CompTri_Shade` con `g_DynLightOn`, `src/main/comp_draw.h:1349`): en el fotograma en que
//! nace una explosión, los colores de los vértices a su alcance se oscurecen y así se quedan (`ObjDef.tspColors`)
//! hasta que se vuelve a cargar el compartimento, en la vida nueva (`Compartments_LoadInitial`) o con otro nivel.
//! Es solo dibujo: la simulación no lo ve.

use std::collections::BTreeMap;

use assets::tsp::{Color, NodeKind, Tsp};
use render::Camera;
use render::glam::Vec3;

/// Las SZ por debajo de esto no se dibujan si lo están las tres, y la profundidad (`otz` / 4) tiene que quedar por
/// debajo de esta otra (`CompTri_Project`).
const SZ_MIN: i32 = 10;
const OTZ_MAX: i32 = 0x200;
/// La pantalla del original.
const PANTALLA: [i32; 2] = [512, 240];

/// Los colores quemados de cada compartimento tocado (su índice en `Nivel::tsps`).
#[derive(Debug, Default)]
pub struct Quemaduras {
    zonas: BTreeMap<usize, Vec<Color>>,
}

impl Quemaduras {
    /// Los colores de los vértices del compartimento `k`, `tsp`: los quemados o los suyos.
    pub fn colores<'a>(&'a self, k: usize, tsp: &'a Tsp) -> &'a [Color] {
        self.zonas.get(&k).unwrap_or(&tsp.colors)
    }

    /// Quema las paredes al alcance de la luz de una explosión que acaba de nacer en `centro`, de radio al cuadrado
    /// `radio2`, vista desde `camara`. Devuelve los compartimentos que han cambiado.
    pub fn quemar(
        &mut self,
        tsps: &[Tsp],
        centro: [i32; 3],
        radio2: i32,
        camara: &Camera,
    ) -> Vec<usize> {
        let mut tocadas = Vec::new();
        for (k, tsp) in tsps.iter().enumerate() {
            let vertices = quemados(tsp, centro, radio2, camara);
            if vertices.is_empty() {
                continue;
            }
            let colores = self.zonas.entry(k).or_insert_with(|| tsp.colors.clone());
            for (v, d2) in vertices {
                if let Some(c) = colores.get_mut(v) {
                    oscurecer(c, d2, radio2);
                }
            }
            tocadas.push(k);
        }
        tocadas
    }

    /// Todo como en el disco. Devuelve los compartimentos que estaban quemados.
    pub fn limpiar(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.zonas).into_keys().collect()
    }
}

/// Los vértices de `tsp` que se queman, una vez por cada cara dibujada que los usa, y su distancia al cuadrado a la
/// luz: los de las caras que se dibujan (`CompTri_Project`) de los nodos cuya caja toca la de la luz
/// (`Comp_BoxOverlap`), dentro de su radio.
fn quemados(tsp: &Tsp, centro: [i32; 3], radio2: i32, camara: &Camera) -> Vec<(usize, i32)> {
    let radio = radio2.isqrt();
    let mut out = Vec::new();
    for n in &tsp.nodes {
        let NodeKind::Leaf { faces } = &n.kind else {
            continue;
        };
        let toca = (0..3).all(|i| {
            centro[i] - radio < i32::from(n.max[i]) && i32::from(n.min[i]) < centro[i] + radio
        });
        if !toca {
            continue;
        }
        for f in tsp.faces.get(faces.clone()).unwrap_or_default() {
            let v = f.verts.map(usize::from);
            let [Some(a), Some(b), Some(c)] = v.map(|v| tsp.vertices.get(v)) else {
                continue;
            };
            let p = [a, b, c].map(|p| [p.x, p.y, p.z].map(i32::from));
            let d2 = p.map(|p| (0..3).map(|i| (p[i] - centro[i]).pow(2)).sum::<i32>());
            if d2.iter().any(|&d| d <= radio2) && se_dibuja(camara, p) {
                out.extend(v.into_iter().zip(d2).filter(|&(_, d)| d <= radio2));
            }
        }
    }
    out
}

/// Le quita a un color hasta 1/8, según lo cerca que está de la luz; nunca baja de 1.
fn oscurecer(c: &mut Color, d2: i32, radio2: i32) {
    let k = (0x10000 - (d2 << 8) / (radio2 >> 8)) >> 3;
    for v in [&mut c.r, &mut c.g, &mut c.b] {
        let n = i32::from(*v);
        *v = (n - ((n * k) >> 16)).max(1) as u8;
    }
}

/// Si `CompTri_Project` dibuja la cara: de frente (NCLIP > 0), ni demasiado cerca ni demasiado lejos, y sin los tres
/// vértices fuera de la pantalla (la del original, 4:3) por el mismo lado.
fn se_dibuja(camara: &Camera, p: [[i32; 3]; 3]) -> bool {
    let (delante, abajo) = (camara.forward(), camara.down());
    let derecha = abajo.cross(delante);
    let tan = [camara.tan_pantalla() * 4.0 / 3.0, camara.tan_pantalla()];
    // El GTE no divide por menos de media distancia de proyección (h / SZ se queda en 2; SZ es el doble del fondo).
    let cerca = (PANTALLA[0] / 2) as f32 / tan[0] / 4.0;
    let q = p.map(|p| {
        let d = Vec3::from(p.map(|c| c as f32)) - camara.pos;
        let fondo = d.dot(delante);
        let xy = [d.dot(derecha), d.dot(abajo)];
        let xy: [i32; 2] = std::array::from_fn(|i| {
            let medio = (PANTALLA[i] / 2) as f32;
            (medio + medio * xy[i] / (tan[i] * fondo.max(cerca))).clamp(-1024.0, 1023.0) as i32
        });
        (xy, (fondo * 2.0).clamp(0.0, 65535.0) as i32)
    });
    let [a, b, c] = q.map(|q| q.0);
    let nclip = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
    let sz = q.map(|q| q.1);
    let (min, max) = (sz[0].min(sz[1]).min(sz[2]), sz[0].max(sz[1]).max(sz[2]));
    let otz = (max * 3 + min) >> 4;
    let fuera = (0..2).any(|i| {
        [a, b, c].iter().all(|v| v[i] < 0) || [a, b, c].iter().all(|v| v[i] >= PANTALLA[i])
    });
    nclip > 0 && max >= SZ_MIN && (otz >> 2) < OTZ_MAX && !fuera
}

#[cfg(test)]
mod tests {
    use super::*;
    use assets::tsp::{Face, Header, Node, SVector};

    /// Una pared de dos caras en z = 100, de frente a quien mira hacia +Z, con todos los colores a 0x80.
    fn pared() -> Tsp {
        let v = |x, y| SVector {
            x,
            y,
            z: 100,
            pad: 0,
        };
        let cara = |verts| Face {
            verts,
            ..Default::default()
        };
        Tsp {
            header: Header {
                version: 0,
                num_nodes: 0,
                nodes_off: 0,
                max_faces: 0,
                faces_off: 0,
                num_verts: 0,
                verts_off: 0,
                num_normals: 0,
                normals_off: 0,
                num_colors: 0,
                colors_off: 0,
                num_empty: 0,
                empty_off: 0,
                num_tex_anims: 0,
                tex_anims_off: 0,
                zone_off: 0,
            },
            nodes: vec![Node {
                min: [-50, -50, 100],
                max: [50, 50, 101],
                mask0: 0,
                mask1: 0,
                kind: NodeKind::Leaf { faces: 0..2 },
            }],
            faces: vec![cara([0, 1, 2]), cara([1, 3, 2])],
            vertices: vec![v(-50, -50), v(50, -50), v(-50, 50), v(50, 50)],
            normals: Vec::new(),
            colors: vec![
                Color {
                    r: 0x80,
                    g: 0x80,
                    b: 0,
                    pad: 0
                };
                4
            ],
            tex_anims: Vec::new(),
            zone: None,
        }
    }

    /// El radio al cuadrado de la luz de una explosión al nacer (0x96²).
    const RADIO2: i32 = 0x57E4;

    #[test]
    fn la_explosion_oscurece_los_vertices_a_su_alcance() {
        let tsps = [pared()];
        let mut q = Quemaduras::default();
        // En el vértice 1, que usan las dos caras: 1/8 dos veces (0x80 → 0x70 → 0x62), y el azul a 0 sube a 1.
        assert_eq!(
            q.quemar(&tsps, [50, -50, 100], RADIO2, &Camera::default()),
            [0]
        );
        let c = q.colores(0, &tsps[0]);
        assert_eq!([c[1].r, c[1].g, c[1].b], [0x62, 0x62, 1]);
        // El 0, a 100: 1 − 100² / 150², un octavo de eso, una vez.
        let k = (0x10000 - (10000 << 8) / (RADIO2 >> 8)) >> 3;
        assert_eq!(i32::from(c[0].r), 0x80 - ((0x80 * k) >> 16));
        // Se quedan así hasta la vida nueva.
        assert_eq!(q.limpiar(), [0]);
        assert_eq!(q.colores(0, &tsps[0]), tsps[0].colors);
    }

    #[test]
    fn no_quema_lo_que_no_se_dibuja_ni_lo_que_queda_lejos() {
        let tsps = [pared()];
        let mut q = Quemaduras::default();
        let detras = Camera {
            pos: Vec3::new(0.0, 0.0, 300.0),
            yaw: std::f32::consts::PI,
            ..Default::default()
        };
        let de_espaldas = Camera {
            yaw: std::f32::consts::PI,
            ..Default::default()
        };
        for camara in [detras, de_espaldas] {
            assert!(q.quemar(&tsps, [0, 0, 100], RADIO2, &camara).is_empty());
        }
        let c = Camera::default();
        assert!(q.quemar(&tsps, [0, 0, 300], RADIO2, &c).is_empty());
    }
}
