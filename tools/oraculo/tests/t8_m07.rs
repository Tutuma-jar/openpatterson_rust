//! Tanda T8 (M07): la cámara (`camera.c`), el cielo (`sky.c`), el fogonazo (`particles.c`), las marcas de bala y
//! la carga de los compartimentos (`tsp.c`) y la pose de las mallas (`skin_asm.h`) del port frente al nativo del
//! decomp (`tools/nativo`).
//!
//! Los datos del nativo no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t8`, una
//! subcarpeta por grabación con los `<función>.txt` y los archivos sacados de las trazas; su `LEEME.md` dice cómo se
//! hacen). Sin la variable, las pruebas se saltan con un aviso.
//!
//! Cada prueba llama a la función del port que usa el juego con los datos del nativo antes de la llamada y compara
//! lo que devuelve o deja con lo del nativo después.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------------------------------------
// Datos del nativo.

/// La carpeta de una grabación en `ORACULO_VECTORES`.
fn carpeta(grabacion: &str) -> PathBuf {
    Path::new(&std::env::var_os("ORACULO_VECTORES").unwrap()).join(grabacion)
}

/// Las grabaciones de `ORACULO_VECTORES` (sus subcarpetas), en orden.
fn grabaciones() -> Vec<String> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return Vec::new();
    };
    let mut v: Vec<String> = std::fs::read_dir(raiz)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Una línea `clase clave=valor …` con sus campos numéricos (los punteros y las funciones, fuera).
#[derive(Debug, Clone)]
struct Linea {
    paso: u32,
    c: HashMap<String, i64>,
}

impl Linea {
    fn n(&self, k: &str) -> i32 {
        *self
            .c
            .get(k)
            .unwrap_or_else(|| panic!("paso {}: falta {k}", self.paso)) as i32
    }

    fn v3(&self, base: &str) -> [i32; 3] {
        ["x", "y", "z"].map(|c| self.n(&format!("{base}.{c}")))
    }

    fn a3(&self, base: &str) -> [i32; 3] {
        std::array::from_fn(|i| self.n(&format!("{base}[{i}]")))
    }

    fn matriz(&self, base: &str) -> [[i32; 3]; 3] {
        std::array::from_fn(|i| std::array::from_fn(|j| self.n(&format!("{base}.m[{i}][{j}]"))))
    }
}

/// Las líneas de clase `clase` de un archivo de la carpeta de la grabación (vacío si no está).
fn lineas(g: &str, archivo: &str, clase: &str) -> Vec<Linea> {
    let Ok(t) = std::fs::read_to_string(carpeta(g).join(archivo)) else {
        return Vec::new();
    };
    t.lines()
        .filter(|l| l.split_whitespace().next() == Some(clase))
        .map(|l| {
            let c: HashMap<String, i64> = l
                .split_whitespace()
                .skip(1)
                .filter_map(|c| c.split_once('='))
                .filter_map(|(k, v)| v.parse().ok().map(|v| (k.to_string(), v)))
                .collect();
            Linea {
                paso: c["paso"] as u32,
                c,
            }
        })
        .collect()
}

/// `CAM_ANIM`: la cámara de la muerte.
const CAM_ANIM: i32 = 0x800;

// ---------------------------------------------------------------------------------------------------------
// Camera_BuildMatrix.

/// `Camera_BuildMatrix`: en cada paso de las grabaciones, la matriz de la vista que deja el nativo
/// (`CameraCtl.xform.m`) desde su ojo y su mirada (`xform.eye`, `xform.look`) y el punto de al lado
/// (`CameraCtl.side`, que la función lee en unidades) es la que da `sim::camara::matriz_vista`, filas y traslación.
/// Están las de la primera persona, las de LEVEL2P y las de la cámara de la muerte, cuyas filas derecha y vertical
/// encogen hasta el 39 %.
#[test]
fn camera_build_matrix() {
    let (mut n, mut anim, mut menor) = (0, 0, f32::MAX);
    for g in grabaciones() {
        for c in lineas(&g, "camara.txt", "camara") {
            let m = c.matriz("ctl.xform.m");
            // Antes de la primera `Camera_BuildMatrix` del nivel, la matriz es 0.
            if m == [[0; 3]; 3] {
                continue;
            }
            let lado = c.v3("ctl.side").map(|v| v >> 16);
            let v = sim::camara::matriz_vista(c.a3("ctl.xform.eye"), c.a3("ctl.xform.look"), lado);
            assert_eq!(
                (v.m, v.t),
                (m, c.a3("ctl.xform.m.t")),
                "{g} paso {}: ojo {:?}, mirada {:?}, lado {lado:?}",
                c.paso,
                c.a3("ctl.xform.eye"),
                c.a3("ctl.xform.look")
            );
            n += 1;
            if c.n("ctl.mode") & CAM_ANIM != 0 {
                anim += 1;
            }
            menor = menor.min(v.escala());
        }
    }
    eprintln!(
        "camera_build_matrix: {n} matrices ({anim} de la cámara de la muerte); la derecha encoge hasta {:.0} %",
        menor * 100.0
    );
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(n > 50_000 && anim > 1500, "{n} {anim}");
    }
}

/// Lo que se dibuja con la cámara de la muerte (`Camera_BuildMatrix`, `Camera_UpdateView`) y con qué ejes se oye
/// (`Sound_ToListener`): en cada paso de las grabaciones en `CAM_ANIM`, la cámara que monta el juego desde el ojo, la
/// mirada y el punto de al lado del nativo (`app::camara_de_puntos`):
/// - da a `Sound_ToListener` (`app::matriz_oyente`) las filas de la matriz del nativo, en dirección y en largo, a
///   menos del 1 % (el port la lleva en `f32`);
/// - pone los puntos del mundo en el píxel en que los pone el nativo (la GTE con esa matriz y H = 0x190: `x · H / z`,
///   en la pantalla de 512 × 240), en una pantalla de 4:3, a menos de un píxel más lo que mueven 2 unidades del
///   espacio de la vista (el nativo trunca la traslación de `ApplyMatrixLV` y el resultado de la GTE).
#[test]
fn camara_de_la_muerte() {
    use render::glam::{Vec3, Vec4};
    let (mut n, mut puntos, mut peor) = (0, 0, 0f32);
    for g in grabaciones() {
        for c in lineas(&g, "camara.txt", "camara") {
            if c.n("ctl.mode") & CAM_ANIM == 0 {
                continue;
            }
            let (ojo, mira) = (c.a3("ctl.xform.eye"), c.a3("ctl.xform.look"));
            let lado = c.v3("ctl.side").map(|v| v >> 16);
            let m = c.matriz("ctl.xform.m");
            let t = c.a3("ctl.xform.m.t");
            let cam = app::camara_de_puntos(ojo, mira, lado, render::TAN_HALF_FOV_Y);
            let p = app::matriz_oyente(&cam);
            let fila = |m: &[[i32; 3]; 3], k: usize| {
                Vec3::new(m[k][0] as f32, m[k][1] as f32, m[k][2] as f32)
            };
            for k in 0..3 {
                let (a, b) = (fila(&p, k), fila(&m, k));
                let dir = (a.normalize() - b.normalize()).abs().max_element();
                let largo = (a.length() / b.length() - 1.0).abs();
                assert!(
                    dir < 0.01 && largo < 0.01,
                    "{g} paso {}: fila {k}: port {p:?}, nativo {m:?}",
                    c.paso
                );
            }
            // Puntos delante del ojo, a los lados y arriba y abajo.
            let vp = cam.view_proj(4.0 / 3.0);
            let o = Vec3::from_array(ojo.map(|v| v as f32));
            let (d, r, u) = (
                fila(&m, 2).normalize(),
                fila(&m, 0).normalize(),
                fila(&m, 1).normalize(),
            );
            for (a, b, z) in [
                (0.0, 0.0, 300.0),
                (120.0, 0.0, 300.0),
                (0.0, -80.0, 400.0),
                (-150.0, 60.0, 500.0),
                (60.0, 90.0, 250.0),
            ] {
                let w = o + d * z + r * a + u * b;
                let q = w.to_array().map(|v| v.round() as i32);
                // La GTE: el punto con la matriz y la traslación (`rtps`), y x · H / z.
                let v: [i64; 3] = std::array::from_fn(|i| {
                    ((0..3)
                        .map(|j| i64::from(m[i][j]) * i64::from(q[j]))
                        .sum::<i64>()
                        + (i64::from(t[i]) << 12))
                        >> 12
                });
                let (sx, sy) = (
                    400.0 * v[0] as f32 / v[2] as f32,
                    400.0 * v[1] as f32 / v[2] as f32,
                );
                let s = vp * Vec4::new(q[0] as f32, q[1] as f32, q[2] as f32, 1.0);
                let (px, py) = (s.x / s.w * 256.0, -s.y / s.w * 120.0);
                // El nativo trunca cada componente de la traslación y del resultado (hasta 2 unidades
                // de error), y eso pesa más cuanto más cerca: el margen es lo que mueven 2 unidades en x, y
                // y z, más un píxel.
                let z = v[2] as f32;
                let margen = |s: f32| 1.0 + 800.0 / z * (1.0 + s.abs() / 400.0);
                let e = ((px - sx).abs() / margen(sx)).max((py - sy).abs() / margen(sy));
                peor = peor.max(e);
                assert!(
                    e < 1.0,
                    "{g} paso {}: punto {q:?}: port ({px:.1}, {py:.1}), nativo ({sx:.1}, {sy:.1})",
                    c.paso
                );
                puntos += 1;
            }
            n += 1;
        }
    }
    eprintln!(
        "camara_de_la_muerte: {n} pasos de la cámara de la muerte, {puntos} puntos, el peor al {:.0} % del margen",
        peor * 100.0
    );
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(n > 1500, "{n}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// La cámara de la muerte: Camera_StepOffsets, Camera_UpdateLookAt, Camera_Follow y la sacudida de Camera_Update.

/// Los pasos seguidos de la cámara de la muerte (`CAM_ANIM` en este paso y en el anterior), con el estado del nativo
/// al final del paso anterior y de este.
fn pasos_de_la_muerte(g: &str) -> Vec<(Linea, Linea)> {
    let c = lineas(g, "camara.txt", "camara");
    c.windows(2)
        .filter(|w| {
            w[1].paso == w[0].paso + 1
                && w[0].n("ctl.mode") & CAM_ANIM != 0
                && w[1].n("ctl.mode") & CAM_ANIM != 0
        })
        .map(|w| (w[0].clone(), w[1].clone()))
        .collect()
}

/// `Camera_StepOffsets`: en cada paso de la cámara de la muerte del nativo, los desplazamientos del ojo, la mirada y
/// el punto de al lado del paso anterior, acercados con `sim::camara::acercar` a las metas de este paso (las de
/// `Camera_FromAnim`, que corre antes en el mismo `Camera_Update`), son los del nativo al final del paso.
#[test]
fn camera_step_offsets() {
    let mut n = 0;
    for g in grabaciones() {
        for (a, b) in pasos_de_la_muerte(&g) {
            for (off, meta) in [
                ("eyeOff", "eyeGoal"),
                ("lookOff", "lookGoal"),
                ("sideOff", "sideGoal"),
            ] {
                let mut v = a.v3(&format!("ctl.{off}"));
                sim::camara::acercar(&mut v, b.v3(&format!("ctl.{meta}")));
                assert_eq!(v, b.v3(&format!("ctl.{off}")), "{g} paso {}: {off}", b.paso);
            }
            n += 1;
        }
    }
    eprintln!("camera_step_offsets: {n} pasos");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(n > 1500, "{n}");
    }
}

/// `Camera_UpdateLookAt` y `Camera_Follow` en `CAM_ANIM`: en cada paso de la cámara de la muerte del nativo, el ojo
/// (`animEye`), la mirada (`look`) y el punto de al lado (`side`) que da `sim::camara::vista_animada` con los
/// desplazamientos de este paso y el giro, el sitio y el suelo de la cámara al final del anterior (con los que se
/// montó su matriz, `Obj.m`) son los del nativo. La mirada y el punto de al lado se comparan antes de la sacudida
/// (`Camera_Update` les suma después la amplitud del paso anterior, si quedaban pasos), y el ojo, que no se sacude,
/// tal cual. Antes, los desplazamientos pasan del 16.16 a unidades (`>> 16`) y el resultado vuelve a 16.16 (`<< 16`).
#[test]
fn camera_vista_animada() {
    let mut n = 0;
    for g in grabaciones() {
        for (a, b) in pasos_de_la_muerte(&g) {
            // La matriz del objeto cámara al final del paso anterior: en el primero tras `Player_Die`, la que le
            // quedó de antes de morir.
            let v = sim::camara::vista_animada(
                &a.matriz("m"),
                a.a3("m.t"),
                a.n("floorY"),
                [b.v3("ctl.eyeOff"), b.v3("ctl.lookOff"), b.v3("ctl.sideOff")],
            );
            let sacude = if a.n("ctl.shakeFrames") > 0 {
                a.n("ctl.shakeAmp")
            } else {
                0
            };
            let quita = |v: [i32; 3]| [v[0] >> 16, (v[1] >> 16) - sacude, v[2] >> 16];
            assert_eq!(
                v,
                [
                    b.v3("ctl.animEye").map(|c| c >> 16),
                    quita(b.v3("ctl.look")),
                    quita(b.v3("ctl.side"))
                ],
                "{g} paso {}",
                b.paso
            );
            n += 1;
        }
    }
    eprintln!("camera_vista_animada: {n} pasos");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(n > 1500, "{n}");
    }
}
