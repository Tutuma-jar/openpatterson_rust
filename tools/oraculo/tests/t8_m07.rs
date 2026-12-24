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

/// Si `ORACULO_VECTORES` es la carpeta de los datos de T8 (sus grabaciones traen `camara.txt`): solo entonces se
/// exige un mínimo de comparaciones (con la carpeta de otra tanda las pruebas no encuentran nada y no fallan).
fn con_datos() -> bool {
    grabaciones()
        .iter()
        .any(|g| carpeta(g).join("camara.txt").exists())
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
    if con_datos() {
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
    if con_datos() {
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
    if con_datos() {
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
    if con_datos() {
        assert!(n > 1500, "{n}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Vectores de funciones.

use oraculo::vectores::{Llamada, Vectores};

/// Las llamadas de una función en la carpeta de una grabación (vacío si no hay archivo).
fn llamadas(g: &str, funcion: &str) -> Vec<Llamada> {
    let c = carpeta(g);
    if !c.join(format!("{funcion}.txt")).exists() {
        return Vec::new();
    }
    Vectores::de_carpeta(&c, funcion).unwrap().llamadas
}

/// Un campo numérico de un argumento después de la llamada (el de antes si no cambió).
fn despues(l: &Llamada, campo: &str) -> i64 {
    let (a, c) = campo.split_once('.').unwrap();
    l.campos_despues(a).get(c).unwrap()
}

/// El nivel de una grabación, por su nombre (`nivel_1_3`, `arma_fija_9_4`…: los dos últimos números).
fn nivel_de(g: &str) -> String {
    let v: Vec<&str> = g.rsplitn(3, '_').collect();
    format!("{}_{}", v[1], v[0])
}

/// Un nivel, desde la imagen de `OPENPATTERSON_DISC` (None sin ella).
fn cargar_nivel(nivel: &str) -> Option<game::nivel::Nivel> {
    let p = std::env::var_os("OPENPATTERSON_DISC")?;
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    Some(game::nivel::cargar(&mut d, nivel).expect("cargar el nivel"))
}

/// El escenario de un nivel, desde la imagen de `OPENPATTERSON_DISC` (None sin ella).
fn escenario(nivel: &str) -> Option<sim::escenario::Escenario> {
    Some(game::escenario::escenario(&cargar_nivel(nivel)?))
}

/// Una palabra de memoria que cambió, por su nombre (`g_StarPos+0x4`): antes y después.
fn mem_palabra(l: &Llamada, nombre: &str) -> Option<(u32, u32)> {
    let m = l
        .mem
        .iter()
        .find(|m| m.nombre.split(" (").next() == Some(nombre))?;
    Some((m.antes.numero()? as u32, m.despues.numero()? as u32))
}

/// Las palabras que cambiaron de una tabla (`g_StarPos`, `g_StarPos+0x4`…): desplazamiento y valor después.
fn mem_tabla(l: &Llamada, tabla: &str) -> Vec<(usize, u32)> {
    l.mem
        .iter()
        .filter_map(|m| {
            let r = m.nombre.split(" (").next()?.strip_prefix(tabla)?;
            let off = if r.is_empty() {
                0
            } else {
                usize::from_str_radix(r.strip_prefix("+0x")?, 16).ok()?
            };
            Some((off, m.despues.numero()? as u32))
        })
        .collect()
}

/// `Camera_FromAnim`: las metas del ojo, la mirada y el punto de al lado desde la articulación de cámara (su
/// posición, `jointPos`, y su giro, la matriz de su cuaternión que queda en el GTE) y los dos puntos del modelo
/// (`throwPoint`), con [`sim::camara::metas`]. Qué articulación toma la compara [`camera_pose_model`].
#[test]
fn camera_from_anim() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Camera_FromAnim");
        if ls.is_empty() {
            continue;
        }
        let Some(esc) = escenario(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let modelo = esc.camara.as_ref().expect("MODEL_CAMERA");
        for l in &ls {
            let meta = |k: &str| {
                ["x", "y", "z"].map(|c| despues(l, &format!("obj.ctl.{k}Goal.{c}")) as i32)
            };
            let rot = l.gte_despues.as_ref().unwrap().rot;
            let j = sim::escenario::Junta {
                pos: meta("eye").map(|c| (c >> 16) as i16),
                m: std::array::from_fn(|i| std::array::from_fn(|k| rot[i * 3 + k] as i16)),
            };
            assert_eq!(
                sim::camara::metas(modelo, &j),
                [meta("eye"), meta("look"), meta("side")],
                "{g} llamada {} paso {}",
                l.n,
                l.paso
            );
            n += 1;
        }
    }
    eprintln!("camera_from_anim: {n} llamadas");
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(n > 1500, "{n}");
    }
}

/// El handle de un argumento `obj[H]`, leído como en `camara.txt` (las cifras del handle como número decimal).
fn handle(l: &Llamada, arg: &str) -> i64 {
    let oraculo::vectores::Valor::Puntero(t) = &l.arg(arg).unwrap().valor else {
        panic!("{arg} no es un objeto");
    };
    t.trim_start_matches("obj[")
        .trim_end_matches(']')
        .parse()
        .unwrap()
}

/// Un número de un argumento.
fn num(l: &Llamada, arg: &str) -> i64 {
    l.arg(arg).unwrap().valor.numero().unwrap()
}

/// `Camera_Shake` y la sacudida de `Camera_Update`: tras cada sacudida que pide el nativo (su amplitud y sus pasos,
/// con [`sim::jugador::Jugador::sacudir`]), la amplitud que queda y los pasos que faltan al final de cada paso
/// siguiente, con [`sim::jugador::Jugador::temblar`] (la amplitud que se aplica, `temblor`, es la que había), hasta
/// que acaba o llega otra. La de `Player_OnDamage` es [`sim::proyectil::SACUDIDA`].
#[test]
fn camera_shake() {
    let (mut n, mut pasos) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Camera_Shake");
        if ls.is_empty() {
            continue;
        }
        let cam = lineas(&g, "camara.txt", "camara");
        let estado = |h: i64, paso: u32| {
            cam.iter()
                .find(|c| c.paso == paso && i64::from(c.n("handle")) == h)
                .map(|c| (c.n("ctl.shakeAmp"), c.n("ctl.shakeFrames")))
        };
        for (i, l) in ls.iter().enumerate() {
            let (h, amp, cuantos) = (handle(l, "obj"), num(l, "shakeAmp"), num(l, "shakeFrames"));
            if l.desde.as_deref() == Some("Player_OnDamage") {
                assert_eq!(
                    (amp, cuantos),
                    (
                        i64::from(sim::proyectil::SACUDIDA.0),
                        i64::from(sim::proyectil::SACUDIDA.1)
                    )
                );
            }
            let sigue = ls
                .get(i + 1)
                .filter(|s| handle(s, "obj") == h)
                .map(|s| s.paso);
            // Otra en el mismo paso la pisa.
            if sigue == Some(l.paso) {
                n += 1;
                continue;
            }
            let mut j = sim::jugador::Jugador::new(
                sim::entidad::Handle {
                    indice: 0,
                    generacion: 0,
                },
                Default::default(),
            );
            j.sacudir(amp as i16, cuantos as u8);
            assert_eq!(
                estado(h, l.paso),
                Some((amp as i32, cuantos as i32)),
                "{g} paso {}",
                l.paso
            );
            let mut paso = l.paso;
            while j.sacudida_pasos > 0 && sigue != Some(paso + 1) {
                paso += 1;
                let Some((a, f)) = estado(h, paso) else { break };
                let antes = j.sacudida;
                j.temblar();
                assert_eq!(
                    (j.sacudida, i32::from(j.sacudida_pasos), j.temblor),
                    (a as i16, f, antes),
                    "{g} sacudida del paso {}, en el paso {paso}",
                    l.paso
                );
                pasos += 1;
            }
            n += 1;
        }
    }
    eprintln!("camera_shake: {n} sacudidas, {pasos} pasos");
    if con_datos() {
        assert!(n > 300 && pasos > 2000, "{n} {pasos}");
    }
}

/// `Camera_ResetOffsets`: los desplazamientos y las metas que deja ([`sim::camara::desplazamientos_iniciales`]); y los
/// que tiene la cámara en el paso de cada `Player_Die`, con los que empieza la cámara de la muerte: los de la primera
/// persona con el ojo a su altura (`eyeHeight` del paso anterior), [`sim::camara::desplazamientos_al_morir`]. En las
/// grabaciones `agachado_*` el jugador muere agachado (el ojo a −0x50).
#[test]
fn camera_reset_offsets() {
    let ini = sim::camara::desplazamientos_iniciales();
    let (mut n, mut muertes, mut agachado) = (0, 0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "Camera_ResetOffsets") {
            let v = |k: &str| ["x", "y", "z"].map(|c| despues(&l, &format!("cam.{k}.{c}")) as i32);
            assert_eq!(
                [v("eyeOff"), v("lookOff"), v("sideOff")],
                ini,
                "{g} paso {}",
                l.paso
            );
            assert_eq!(
                [v("eyeGoal"), v("lookGoal"), v("sideGoal")],
                ini,
                "{g} paso {}",
                l.paso
            );
            n += 1;
        }
        let cam = lineas(&g, "camara.txt", "camara");
        for w in cam.windows(2) {
            if w[1].n("ctl.mode") & CAM_ANIM != 0 && w[0].n("ctl.mode") & CAM_ANIM == 0 {
                let (q, c) = (&w[0], &w[1]);
                let ojo = q.n("ctl.eyeHeight");
                assert_eq!(
                    [c.v3("ctl.eyeOff"), c.v3("ctl.lookOff"), c.v3("ctl.sideOff")],
                    sim::camara::desplazamientos_al_morir(ojo),
                    "{g} paso {}: ojo a {ojo}",
                    c.paso
                );
                muertes += 1;
                if ojo != -0xF0 {
                    agachado += 1;
                }
            }
        }
    }
    eprintln!(
        "camera_reset_offsets: {n} llamadas, {muertes} muertes ({agachado} con el ojo bajado)"
    );
    if con_datos() {
        assert!(
            n > 70 && muertes > 10 && agachado >= 4,
            "{n} {muertes} {agachado}"
        );
    }
}

/// `Stars_Init` (desde `InitMoon`, al cargar y en cada vida nueva): el sitio de las 255 estrellas (`g_StarPos`) y el
/// `rand` que gasta, con [`sim::cielo::estrellas`] desde la semilla del nativo y la altura de la escena. El color no
/// (divergencia declarada: el original lo lee de más allá de su tabla).
#[test]
fn stars_init() {
    let (mut n, mut palabras) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Stars_Init");
        if ls.is_empty() {
            continue;
        }
        let Some(nivel) = cargar_nivel(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        for l in &ls {
            assert_eq!(num(l, "n"), 255);
            let (s0, s1) = mem_palabra(l, "g_CrtSavedRa+0x4").expect("sin rand");
            let mut r = sim::rand::Rand::new(s0);
            let e = sim::cielo::estrellas(nivel.bsd.scene.stars, &mut r);
            assert_eq!(r.estado(), s1, "{g} paso {}: semilla", l.paso);
            let w = |k: usize| {
                let p = e[k / 8];
                if k % 8 == 0 {
                    u32::from(p[0] as u16) | u32::from(p[1] as u16) << 16
                } else {
                    u32::from(p[2] as u16)
                }
            };
            for (off, v) in mem_tabla(l, "g_StarPos") {
                assert_eq!(w(off), v, "{g} paso {}: g_StarPos+{off:#x}", l.paso);
                palabras += 1;
            }
            n += 1;
        }
    }
    eprintln!("stars_init: {n} llamadas, {palabras} palabras");
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(n > 30 && palabras > 10000, "{n} {palabras}");
    }
}

/// El estado del jugador (`jugador.txt`, sacado de la traza) al final del paso `paso`: el último que lo traiga.
fn jugador_en(js: &[Linea], paso: u32) -> &Linea {
    let i = js.partition_point(|l| l.paso <= paso);
    &js[i.checked_sub(1).expect("sin jugador")]
}

/// Los colores de una banda del cielo (`POLY_G4` de 0x24 bytes) que dejó el nativo: las palabras de color que
/// cambiaron (`rgb0` a `rgb3`, con el código en el byte alto de la primera).
fn banda_nativa(l: &Llamada, tabla: &str, base: usize) -> Vec<(usize, u32)> {
    mem_tabla(l, tabla)
        .into_iter()
        .filter(|(off, _)| (base..base + 8 * 0x24).contains(off))
        .map(|(off, v)| (off - base, v))
        .collect()
}

/// El color de 24 bits (`r | g << 8 | b << 16`).
fn rgb(c: [u8; 3]) -> u32 {
    u32::from(c[0]) | u32::from(c[1]) << 8 | u32::from(c[2]) << 16
}

/// La palabra de color de la banda que el port pone en el desplazamiento `off` (dentro de las 8 bandas de un búfer):
/// arriba de la banda en `rgb0` y `rgb1`, abajo en `rgb2` y `rgb3`; `None` si no es una palabra de color.
fn palabra_banda(b: &render::cielo::SkyBands, off: usize) -> Option<u32> {
    let [abajo, arriba] = b[off / 0x24];
    match off % 0x24 {
        4 | 0xC => Some(rgb(arriba)),
        0x14 | 0x1C => Some(rgb(abajo)),
        _ => None,
    }
}

/// `Sky_FillGradient`: los colores de las 8 bandas del búfer `idx` (`g_SkyBands`), con
/// [`render::cielo::sky_bands`] desde el color de la escena y el cabeceo del jugador del nativo (`PlayerCtl.pitch`
/// al final del paso). Con ninguna banda abajo, el original no escribe la de arriba (queda la del fotograma anterior
/// en ese búfer): no está en lo que cambió y no se compara.
#[test]
fn sky_fill_gradient() {
    let (mut n, mut palabras) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Sky_FillGradient");
        if ls.is_empty() {
            continue;
        }
        let Some(nivel) = cargar_nivel(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let js = lineas(&g, "jugador.txt", "jugador");
        for l in &ls {
            let idx = num(l, "idx") as usize;
            let pitch = jugador_en(&js, l.paso).n("ctl.pitch") >> 16;
            let b = render::cielo::sky_bands(nivel.bsd.scene.sky_color, pitch, 0);
            for (off, v) in banda_nativa(l, "g_SkyBands", idx * 8 * 0x24) {
                let p = palabra_banda(&b, off)
                    .unwrap_or_else(|| panic!("{g} paso {}: {off:#x}", l.paso));
                assert_eq!(
                    p,
                    v & 0xFF_FFFF,
                    "{g} paso {} búfer {idx}: banda {} {off:#x}",
                    l.paso,
                    off / 0x24
                );
                palabras += 1;
            }
            n += 1;
        }
    }
    eprintln!("sky_fill_gradient: {n} llamadas, {palabras} palabras");
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(n > 20000 && palabras > 2000, "{n} {palabras}");
    }
}

/// `Sky_FillGradientAlt` (la misión 2, nivel 3): el relámpago de cada llamada con [`render::cielo::Relampagos::paso`]
/// (el `rand` desde la semilla del nativo cuando la gasta; su temporizador y su gris, los que deja el nativo, el
/// byte bajo de `g_LightningLevel` y la media palabra baja de `g_LightningTimer`) y, con su gris de base, los colores
/// de las bandas con [`render::cielo::sky_bands`].
#[test]
fn sky_fill_gradient_alt() {
    let (mut n, mut palabras, mut relampagos, mut truenos) = (0, 0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Sky_FillGradientAlt");
        if ls.is_empty() {
            continue;
        }
        let Some(nivel) = cargar_nivel(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let js = lineas(&g, "jugador.txt", "jugador");
        let mut r = render::cielo::Relampagos::default();
        for l in &ls {
            let semilla = mem_palabra(l, "g_CrtSavedRa+0x4");
            let mut rng = render::cielo::Rand::new(semilla.map_or(0, |s| s.0));
            let antes = r.pasos;
            let (base, trueno) = r.paso(&mut rng);
            if antes != 0 {
                // Con el relámpago en marcha no gasta `rand`; el que gasta el nativo al final es el del trueno
                // (`Sound_Play`, su tono y su volumen al azar: «Dos generadores aleatorios»).
                assert_eq!(
                    rng.estado(),
                    semilla.map_or(0, |s| s.0),
                    "{g} paso {}",
                    l.paso
                );
                assert_eq!(trueno, semilla.is_some(), "{g} paso {}: trueno", l.paso);
                truenos += usize::from(trueno);
            } else {
                let (_, s1) = semilla.expect("sin rand");
                assert_eq!(rng.estado(), s1, "{g} paso {}: semilla", l.paso);
            }
            if let Some((_, t)) = mem_palabra(l, "g_LightningTimer") {
                assert_eq!(
                    u32::from(r.pasos),
                    t & 0xFFFF,
                    "{g} paso {}: temporizador",
                    l.paso
                );
            }
            if let Some((_, v)) = mem_palabra(l, "g_LightningLevel") {
                assert_eq!(u32::from(r.nivel), v & 0xFF, "{g} paso {}: gris", l.paso);
            }
            relampagos += usize::from(base == 0xFF);
            let idx = num(l, "idx") as usize;
            let pitch = jugador_en(&js, l.paso).n("ctl.pitch") >> 16;
            let b = render::cielo::sky_bands(nivel.bsd.scene.sky_color, pitch, base);
            for (off, v) in banda_nativa(l, "g_SkyBands", idx * 8 * 0x24) {
                let p = palabra_banda(&b, off)
                    .unwrap_or_else(|| panic!("{g} paso {}: {off:#x}", l.paso));
                assert_eq!(
                    p,
                    v & 0xFF_FFFF,
                    "{g} paso {} búfer {idx}: banda {} {off:#x}",
                    l.paso,
                    off / 0x24
                );
                palabras += 1;
            }
            n += 1;
        }
    }
    eprintln!(
        "sky_fill_gradient_alt: {n} llamadas, {palabras} palabras, {relampagos} relámpagos, {truenos} truenos"
    );
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(
            n > 1500 && relampagos > 5 && truenos > 5,
            "{n} {relampagos} {truenos}"
        );
    }
}

/// Lo cerca que deja el nativo la luna del borde del alcance de la GTE en `Moon_Draw`, con su matriz `rot` (sin
/// traslación, H = 0x190 y el centro de la pantalla en (256, 120)) y los tres puntos de `Moon_InitPrims` para la luna
/// en (0, `y`, `z`): de los límites de `rtpt` (`IR1` e `IR2` en 16 bits, `SZ` en 0..0xFFFF y por encima de H/2 para dividir,
/// `SX` y `SY` en −1024..1023), la menor distancia relativa de un punto a uno de ellos.
fn borde_luna(rot: &[i32; 9], y: i16, z: i16) -> f64 {
    let d = (i32::from(z) << 5) / 200;
    let w = (d * 0xAAB) >> 12;
    let (y, z) = (i32::from(y), i32::from(z));
    let mut menor = f64::MAX;
    for p in [[0, y, z], [w, y, z], [0, y + d, z]] {
        let ir: [f64; 3] = std::array::from_fn(|i| {
            ((0..3)
                .map(|j| i64::from(rot[i * 3 + j]) * i64::from(p[j]))
                .sum::<i64>()
                >> 12) as f64
        });
        let cerca = |v: f64, lim: f64| ((v.abs() - lim) / lim).abs();
        menor = menor.min(cerca(ir[0], 32768.0)).min(cerca(ir[1], 32768.0));
        menor = menor.min(cerca(ir[2], 201.0)).min(cerca(ir[2], 65536.0));
        if ir[2] > 0.0 {
            let (sx, sy) = (256.0 + 400.0 * ir[0] / ir[2], 120.0 + 400.0 * ir[1] / ir[2]);
            menor = menor.min(cerca(sx, 1024.0)).min(cerca(sy, 1024.0));
        }
    }
    menor
}

/// `Moon_Draw` (con `Moon_InitPrims`): en cada llamada de las grabaciones, si la luna se dibuja y dónde, con
/// [`render::cielo::moon_mesh`] y la cámara del port ([`app::camara_de_puntos`]) desde el ojo, la mirada y el punto de
/// al lado del nativo en ese paso, y su proyección (`view_proj`):
/// - el nativo la dibuja (la enlaza al fondo de la tabla de ordenación: cambia `g_DrawCtx.ots[][510]`): el port la ve, y
///   en la pantalla de 512 × 240 la esquina de arriba a la izquierda (`x0`/`y0` de `g_MoonPrims` del búfer), el borde
///   derecho (`x1`) y el de abajo (`y2`) son los del nativo;
/// - no la dibuja (la GTE da error al proyectarla: `flag` < 0): el port tampoco la ve.
///
/// Si el nativo queda a menos del 1 % del borde del alcance de la GTE ([`borde_luna`]), el port, con su cámara en
/// `f32`, puede caer al otro lado: esas no se exigen y se cuentan.
#[test]
fn moon_draw() {
    use render::glam::{Vec3, Vec4};
    let (mut n, mut no, mut peor, mut sin_camara, mut en_borde) = (0, 0, 0.0f32, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Moon_Draw");
        if ls.is_empty() {
            continue;
        }
        let Some(nivel) = cargar_nivel(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let (y, z) = (nivel.bsd.scene.moon_y, nivel.bsd.scene.moon_z);
        let cam = lineas(&g, "camara.txt", "camara");
        let mut prims: HashMap<usize, u32> = HashMap::new();
        for l in &ls {
            prims.extend(mem_tabla(l, "g_MoonPrims"));
            let dibuja = l
                .mem
                .iter()
                .any(|m| m.nombre.starts_with("g.g_DrawCtx.ots["));
            // El estado de la cámara de ese paso (la traza no trae el del dibujo de después del último).
            let Some(c) = cam.iter().find(|c| c.paso == l.paso) else {
                sin_camara += 1;
                continue;
            };
            // La matriz con que proyecta el nativo es la de la vista de ese paso.
            let rot = l.gte.as_ref().unwrap().rot;
            let m = c.matriz("ctl.xform.m");
            assert_eq!(
                rot,
                std::array::from_fn(|i| m[i / 3][i % 3]),
                "{g} paso {}",
                l.paso
            );
            let camara = app::camara_de_puntos(
                c.a3("ctl.xform.eye"),
                c.a3("ctl.xform.look"),
                c.v3("ctl.side").map(|v| v >> 16),
                render::TAN_HALF_FOV_Y,
            );
            let malla = render::cielo::moon_mesh(y, z, &camara);
            if malla.is_some() != dibuja && borde_luna(&rot, y, z) < 0.01 {
                en_borde += 1;
                continue;
            }
            if !dibuja {
                assert!(
                    malla.is_none(),
                    "{g} paso {}: el port ve la luna y el nativo no",
                    l.paso
                );
                no += 1;
                continue;
            }
            let malla =
                malla.unwrap_or_else(|| panic!("{g} paso {}: el port no ve la luna", l.paso));
            let base = num(l, "bufIdx") as usize * 0x28;
            let xy = |off: usize| {
                let w = prims[&(base + off)];
                (
                    f32::from(w as u16 as i16),
                    f32::from((w >> 16) as u16 as i16),
                )
            };
            let ((x0, y0), (x1, _), (_, y2)) = (xy(8), xy(0x10), xy(0x18));
            let largo = |k: usize| (0..3).map(|j| (m[k][j] as f32).powi(2)).sum::<f32>().sqrt();
            let aniso = (largo(1) / (0.625 * largo(0)) - 1.0).abs();
            let vp = camara.view_proj(4.0 / 3.0);
            let pantalla = |p: [i16; 3]| {
                let w = camara.pos + Vec3::from_array(p.map(f32::from));
                let s = vp * Vec4::new(w.x, w.y, w.z, 1.0);
                (256.0 + s.x / s.w * 256.0, 120.0 - s.y / s.w * 120.0)
            };
            // El primer triángulo: arriba a la izquierda, arriba a la derecha y abajo a la izquierda.
            let t: Vec<[i16; 3]> = malla
                .vertices()
                .take(3)
                .map(|v| [v.pos[0], v.pos[1], v.pos[2]])
                .collect();
            let ((px0, py0), (px1, _), (_, py2)) = (pantalla(t[0]), pantalla(t[1]), pantalla(t[2]));
            for (p, q, que) in [
                (px0, x0, "x0"),
                (py0, y0, "y0"),
                (px1, x1, "x1"),
                (py2, y2, "y2"),
            ] {
                // El píxel que trunca la GTE y un cuarto más por los enteros de en medio (`IR`, la división), más
                // lo que mueve el redondeo de las filas enteras de la matriz lejos del centro.
                // En vertical, también lo que la fila de abajo del nativo no mide 5/8 de la de la derecha (la mirada
                // que normaliza `VectorNormal` no mide 4096 justos, hasta un 0,7 %): la cámara del port tiene una sola
                // escala.
                let (centro, desvio) = if que.starts_with('x') {
                    (256.0, 0.0)
                } else {
                    (120.0, aniso)
                };
                let e = (p - q).abs() / (1.25 + (q - centro).abs() * (1.0 / 400.0 + desvio));
                peor = peor.max(e);
                assert!(
                    e < 1.0,
                    "{g} paso {}: {que}: port {p:.1}, nativo {q}",
                    l.paso
                );
            }
            n += 1;
        }
    }
    eprintln!(
        "moon_draw: {n} llamadas con la luna dibujada (el peor al {:.0} % del margen) y {no} sin ella; {en_borde} en el \
         borde; {sin_camara} sin la cámara en la traza",
        peor * 100.0
    );
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(n > 500 && no > 10_000, "{n} {no}");
    }
}

/// `ObjDef_InitFromTSP` (desde `Compartment_LoadNow`): lo que lee del TSP del compartimento `slot` frente a lo que
/// lee el port ([`assets::tsp::Tsp::parse`], en `game::nivel::Nivel::tsps`): cuántos vértices tiene y la zona de
/// colisión que registra (`Zone_Register`: su rectángulo y cuántos nodos, índices, triángulos, vértices y normales).
#[test]
fn objdef_init_from_tsp() {
    let (mut n, mut zonas) = (0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "ObjDef_InitFromTSP");
        if ls.is_empty() {
            continue;
        }
        let Some(nivel) = cargar_nivel(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        for l in &ls {
            let slot = num(l, "slot") as usize;
            assert_eq!(
                l.vuelve.as_ref().and_then(|v| v.numero()),
                Some(1),
                "{g} paso {}",
                l.paso
            );
            let t = &nivel.tsps[slot];
            assert_eq!(
                despues(l, "def.numVerts"),
                t.vertices.len() as i64,
                "{g} slot {slot}"
            );
            let z = |c: &str| {
                l.mem
                    .iter()
                    .find(|m| m.nombre == format!("g.g_Zones[{slot}].{c}"))
                    .and_then(|m| m.despues.numero())
            };
            // La primera vez que se carga el compartimento (luego la zona ya tiene esos números y no cambia).
            if let Some(x0) = z("x0") {
                let zona = t.zone.as_ref().expect("sin zona");
                let port = [
                    zona.x0.into(),
                    zona.z0.into(),
                    zona.x1.into(),
                    zona.z1.into(),
                    zona.nodes.len() as i64,
                    zona.indices.len() as i64,
                    zona.tris.len() as i64,
                    zona.vertices.len() as i64,
                    zona.normals.len() as i64,
                ];
                let nativo = [
                    x0,
                    z("z0").unwrap(),
                    z("x1").unwrap(),
                    z("z1").unwrap(),
                    z("numNodes").unwrap(),
                    z("numIndices").unwrap(),
                    z("numTris").unwrap(),
                    z("numVerts").unwrap(),
                    z("numNormals").unwrap(),
                ];
                assert_eq!(port, nativo, "{g} slot {slot}");
                zonas += 1;
            }
            n += 1;
        }
    }
    eprintln!("objdef_init_from_tsp: {n} llamadas, {zonas} zonas");
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(n > 100 && zonas > 80, "{n} {zonas}");
    }
}

/// `Camera_Init` (al crear la cámara y en cada vida nueva): la distancia de visión que deja (`viewDist`) con
/// [`app::distancia_vision`] desde la de la escena; sus desplazamientos los compara `camera_reset_offsets`.
#[test]
fn camera_init() {
    let mut n = 0;
    for g in grabaciones() {
        let ls = llamadas(&g, "Camera_Init");
        if ls.is_empty() {
            continue;
        }
        let Some(nivel) = cargar_nivel(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        for l in &ls {
            assert_eq!(
                despues(l, "obj.ctl.viewDist"),
                i64::from(app::distancia_vision(nivel.bsd.scene.view_dist)),
                "{g} paso {}",
                l.paso
            );
            n += 1;
        }
    }
    eprintln!("camera_init: {n} llamadas");
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(n > 70, "{n}");
    }
}

/// `Flash_Init` desde `Player_SelectWeapon` (player.c:1878): la articulación y la posición del fogonazo del arma que
/// se saca (`g_Weapons[weapon].flashJoint` y `flashPos`) son las del arma del port de ese número (`DefArma`, que lee
/// `LEVEL.BIN`). El arma es la del jugador en la traza al final del paso (las del paso 0, con el primero de la
/// traza). En las de dos jugadores la traza solo trae
/// al primero: se saltan.
#[test]
fn flash_init() {
    let (mut n, mut saltadas) = (0, 0);
    for g in grabaciones() {
        let ls: Vec<_> = llamadas(&g, "Flash_Init")
            .into_iter()
            .filter(|l| l.desde.as_deref() == Some("Player_SelectWeapon"))
            .collect();
        if ls.is_empty() {
            continue;
        }
        if g.contains("level2p") {
            saltadas += ls.len();
            continue;
        }
        let Some(esc) = escenario(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let js = lineas(&g, "jugador.txt", "jugador");
        for l in &ls {
            // Las del paso 0 (la primera arma, en `Player_Init`), con el estado del primer paso de la traza.
            let arma = jugador_en(&js, l.paso.max(js[0].paso)).n("ctl.weapon");
            let d = esc
                .armas
                .iter()
                .find(|d| i32::from(d.tipo) == arma)
                .unwrap_or_else(|| panic!("{g} paso {}: el port no tiene el arma {arma}", l.paso));
            assert_eq!(
                num(l, "point"),
                i64::from(d.fogonazo_hueso),
                "{g} paso {}: articulación del fogonazo del arma {arma}",
                l.paso
            );
            let pos = ["vx", "vy", "vz"].map(|c| despues(l, &format!("flash.offset.{c}")) as i16);
            assert_eq!(
                pos, d.fogonazo_pos,
                "{g} paso {}: posición del fogonazo del arma {arma}",
                l.paso
            );
            n += 1;
        }
    }
    eprintln!("flash_init: {n} llamadas comparadas, {saltadas} de dos jugadores saltadas");
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(n > 30, "{n}");
    }
}

/// `Decal_InitPrim` (tsp.c:228): la primitiva de una marca que rehace `Decals_Draw` (su código, el gris, las UV de las
/// cuatro esquinas, la CLUT y la página) es la que pone el port en las marcas (`app::primitiva_marca`).
#[test]
fn decal_init_prim() {
    let (uv, clut, tpage, gris) = app::primitiva_marca();
    let mut n = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "Decal_InitPrim") {
            let p = |c: &str| despues(&l, &format!("prim.{c}"));
            let que = format!("{g} paso {}", l.paso);
            // `setPolyFT4`: 9 palabras, código 0x2C (con textura, opaca, sin modular).
            assert_eq!((p("tag") >> 24, p("code")), (9, 0x2C), "{que}");
            assert_eq!(
                [p("r0"), p("g0"), p("b0")],
                [i64::from(gris); 3],
                "{que}: gris"
            );
            let nativas: [[u8; 2]; 4] =
                std::array::from_fn(|k| [p(&format!("u{k}")) as u8, p(&format!("v{k}")) as u8]);
            assert_eq!(nativas, uv, "{que}: UV");
            assert_eq!(
                (p("clut"), p("tpage")),
                (i64::from(clut), i64::from(tpage)),
                "{que}"
            );
            n += 1;
        }
    }
    eprintln!("decal_init_prim: {n} primitivas");
    if con_datos() {
        assert!(n > 500, "{n}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// La cámara de la muerte del juego, paso a paso: Player_Die y Camera_Update en CAM_ANIM.

/// `PL_CROUCHED` de `PlayerCtl.flags`.
const PL_CROUCHED: i32 = 0x2;

/// La amplitud de la sacudida que `Camera_Update` aplica en el paso siguiente a la fila `c` (la que quedaba, si
/// quedaban pasos).
fn sacudida(c: &Linea) -> i32 {
    if c.n("ctl.shakeFrames") > 0 {
        c.n("ctl.shakeAmp")
    } else {
        0
    }
}

/// Un vector de 16.16 del nativo en una posición del port.
fn fx3(v: [i32; 3]) -> sim::fijo::Vec3Fx {
    sim::fijo::Vec3Fx {
        x: sim::fijo::Fx(v[0]),
        y: sim::fijo::Fx(v[1]),
        z: sim::fijo::Fx(v[2]),
    }
}

/// La pose que tiene el objeto cámara del nativo, de la que `Camera_FromAnim` saca las metas: la que calculó
/// `Obj_PoseSkeleton` en el último `Camera_PoseModel` que posó, por lo que había en el objeto al llamarlo:
/// - `SinPose`: ninguna (`render.pose` nulo al llamar a `Camera_FromAnim`: la primera muerte del nivel, antes de que la
///   cámara se haya posado nunca; lee `prevPose` y `jointPos` sin escribir);
/// - `Mezclada`: quedaban fotogramas de mezcla (`render.blend` > 0) con una pose anterior (`sel[0].shownAnim` ≥ 0,
///   `render.pose` no nulo): está entre la guardada al cambiar de animación y la nueva;
/// - `Fotograma(anim, frame)`: la de ese fotograma (`sel[0]`).
///
/// Sin animación (`sel[0].anim` < 0) o con el mismo fotograma sin mezcla, no posa y la pose sigue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PoseNativa {
    SinPose,
    Mezclada,
    Fotograma(i16, i16),
}

/// El objeto de una llamada (`obj[H]`), como texto.
fn objeto(l: &Llamada) -> String {
    match &l.arg("obj").unwrap().valor {
        oraculo::vectores::Valor::Puntero(t) => t.clone(),
        v => panic!("obj: {v:?}"),
    }
}

fn pose_nula(l: &Llamada) -> bool {
    l.antes.get("obj.render.pose") == Some(&oraculo::vectores::Valor::Numero(0))
}

/// La pose del objeto cámara del nativo al acabar el dibujo de cada paso, por paso y objeto, siguiendo las llamadas de
/// `Camera_PoseModel` de la grabación ([`PoseNativa`]).
fn poses_dibujadas(g: &str) -> HashMap<(u32, String), PoseNativa> {
    let mut actual: HashMap<String, PoseNativa> = HashMap::new();
    let mut out = HashMap::new();
    for d in llamadas(g, "Camera_PoseModel") {
        let o = objeto(&d);
        let c = d.campos_antes("obj");
        let v = |k: &str| c.get(k).unwrap();
        let (anim, frame) = (v("render.sel[0].anim"), v("render.sel[0].frame"));
        let (blend, visto) = (v("render.blend"), v("render.sel[0].shownAnim"));
        let p = actual.entry(o.clone()).or_insert(PoseNativa::SinPose);
        if anim < 0 || (blend == 0 && anim == visto && frame == v("render.sel[0].shownFrame")) {
            // No posa.
        } else if blend > 0 && visto != -1 && !pose_nula(&d) {
            *p = PoseNativa::Mezclada;
        } else {
            *p = PoseNativa::Fotograma(anim as i16, frame as i16);
        }
        out.insert((d.paso, o), *p);
    }
    out
}

/// La pose de la que saca las metas la llamada `fa` de `Camera_FromAnim`: la del dibujo del paso anterior.
fn pose_nativa(fa: &Llamada, poses: &HashMap<(u32, String), PoseNativa>) -> PoseNativa {
    if pose_nula(fa) {
        return PoseNativa::SinPose;
    }
    *poses
        .get(&(fa.paso - 1, objeto(fa)))
        .unwrap_or_else(|| panic!("paso {}: sin el dibujo del paso anterior", fa.paso))
}

/// `Camera_PoseModel`: la articulación de cámara de la que `Camera_FromAnim` saca las metas es la que da
/// [`sim::escenario::ModeloCamara::junta`] para la animación y el fotograma que posó el nativo en el último dibujo
/// ([`pose_nativa`]): su sitio (`jointPos[throwJoint]`, el `eyeGoal` que deja) y su giro (la matriz de la GTE al
/// volver). Se saltan, por lo que había en el objeto, las que no toman la pose de un fotograma: sin pose, y con la pose
/// mezclada (divergencia declarada «La simulación coloca con la pose sin mezclar»).
#[test]
fn camera_pose_model() {
    let (mut n, mut sin_pose, mut mezcla) = (0, 0, 0);
    for g in grabaciones() {
        let ls = llamadas(&g, "Camera_FromAnim");
        if ls.is_empty() {
            continue;
        }
        let Some(esc) = escenario(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let modelo = esc.camara.as_ref().expect("MODEL_CAMERA");
        let ps = poses_dibujadas(&g);
        for l in &ls {
            let (anim, foto) = match pose_nativa(l, &ps) {
                PoseNativa::SinPose => {
                    sin_pose += 1;
                    continue;
                }
                PoseNativa::Mezclada => {
                    mezcla += 1;
                    continue;
                }
                PoseNativa::Fotograma(a, f) => (a, f),
            };
            let rot = l.gte_despues.as_ref().unwrap().rot;
            let nativa = sim::escenario::Junta {
                pos: ["x", "y", "z"]
                    .map(|c| (despues(l, &format!("obj.ctl.eyeGoal.{c}")) >> 16) as i16),
                m: std::array::from_fn(|i| std::array::from_fn(|k| rot[i * 3 + k] as i16)),
            };
            assert_eq!(
                modelo.junta(anim, foto),
                Some(&nativa),
                "{g} llamada {} paso {}: animación {anim}, fotograma {foto}",
                l.n,
                l.paso
            );
            n += 1;
        }
    }
    eprintln!(
        "camera_pose_model: {n} llamadas; saltadas {sin_pose} sin pose y {mezcla} con la pose mezclada"
    );
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(n > 1500, "{n}");
    }
}

/// La cámara de la muerte del juego (`sim::camara::CamaraMuerte`) frente al objeto cámara del nativo en cada muerte de
/// las grabaciones (las de `agachado_*`, agachado):
/// - `Player_Die` ([`CamaraMuerte::new`]): con el jugador del paso anterior (la altura del ojo, si va agachado, la
///   sacudida que queda) y el giro que tenía el objeto cámara, los desplazamientos y las metas del ojo, la mirada y el
///   punto de al lado, la animación de muerte si va agachado (la 30), y la matriz del objeto (`obj->m`) que deja la
///   primera persona en ese paso (`Camera_Update` corre antes que `Player_Update`), con la que se pone la vista en el
///   primer paso animado. La animación de muerte que sale al azar o por la causa (que no está en la traza) se toma del
///   nativo.
/// - cada paso siguiente en `CAM_ANIM` ([`CamaraMuerte::paso`], con la sacudida que le queda al objeto cámara): la
///   animación y el fotograma que deja (`sel[0]`, que posa `Camera_PoseModel` al
///   dibujar), las metas (`Camera_FromAnim`, con la pose de antes de avanzar), los desplazamientos
///   (`Camera_StepOffsets`) y el ojo, la mirada y el punto de al lado en el mundo (`Camera_UpdateLookAt`,
///   `Camera_Follow`), y su sitio y su giro (`Obj_Move`).
///
/// En los pasos en que el nativo no saca las metas de la pose de un fotograma ([`pose_nativa`]) las metas, los
/// desplazamientos y la vista no se comparan, y la cámara del juego sigue con los del nativo. Al acabar, la animación y
/// el giro siguen a la muerte siguiente (`Camera_Create` va una vez por nivel), y el giro se compara con el que tiene el
/// objeto cámara del nativo antes de ella.
#[test]
fn camera_update_muerte() {
    use sim::camara::{CamaraMuerte, VAR_MUERTE};
    let (mut muertes, mut agachado, mut pasos, mut metas, mut saltados, mut poses, mut paradas) =
        (0, 0, 0, 0, 0, 0, 0);
    for g in grabaciones() {
        let cam = lineas(&g, "camara.txt", "camara");
        let inicios: Vec<usize> = (1..cam.len())
            .filter(|&i| {
                cam[i].n("ctl.mode") & CAM_ANIM != 0 && cam[i - 1].n("ctl.mode") & CAM_ANIM == 0
            })
            .collect();
        if inicios.is_empty() {
            continue;
        }
        let Some(esc) = escenario(&nivel_de(&g)) else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let modelo = esc.camara.as_ref().expect("MODEL_CAMERA");
        let js = lineas(&g, "jugador.txt", "jugador");
        let fa: HashMap<u32, Llamada> = llamadas(&g, "Camera_FromAnim")
            .into_iter()
            .map(|l| (l.paso, l))
            .collect();
        let ps = poses_dibujadas(&g);
        // Los pasos en que la cámara se posa en el suelo y se para (`Obj_StopOnHit`, desde `Obj_Move`).
        let para: std::collections::HashSet<u32> = llamadas(&g, "Obj_StopOnHit")
            .iter()
            .map(|l| l.paso)
            .collect();
        let dibujos: HashMap<u32, Llamada> = llamadas(&g, "Camera_PoseModel")
            .into_iter()
            .map(|l| (l.paso, l))
            .collect();
        let mut rand = sim::rand::Rand::new(1);
        let mut anterior: Option<CamaraMuerte> = None;
        for &i in &inicios {
            let (q, r) = (&cam[i - 1], &cam[i]);
            let ctx = format!("{g} paso {}", r.paso);
            assert_eq!(q.n("handle"), r.n("handle"), "{ctx}: una sola cámara");
            if let Some(c) = &anterior {
                assert_eq!(
                    c.rot,
                    q.v3("rot"),
                    "{ctx}: el giro que le quedó a la cámara"
                );
            }
            let jq = jugador_en(&js, q.paso);
            let mut j = sim::jugador::Jugador::new(
                sim::entidad::Handle {
                    indice: 0,
                    generacion: 0,
                },
                Default::default(),
            );
            j.ojo = q.n("ctl.eyeHeight");
            j.temblor = sacudida(q) as i16;
            j.rot_camara = q.v3("rot");
            j.pose_camara = anterior.as_ref().and_then(|c| c.posada);
            j.altura = jq.n("obj.height") >> 16;
            j.agachado = jq.n("ctl.flags") & PL_CROUCHED != 0;
            j.en_suelo = r.n("onGround") != 0;
            let e = sim::entidad::Entidad {
                pos: fx3(r.v3("pos")),
                rot: [0, r.n("rot.y"), 0].map(sim::fijo::Angulo),
                modelo: None,
                anim: None,
                blanco: None,
            };
            // La cámara parte del giro del cuerpo (`cameraObj->rot = obj->rot`).
            j.giro.poner([0, r.n("rot.y")]);
            let anim = anterior
                .take()
                .map_or_else(|| CamaraMuerte::preparar(modelo, &mut rand), |c| c.anim);
            let mut c = CamaraMuerte::new(anim, &j, &e, &mut rand);
            let n_nativo = r.n("vars[2]");
            if j.agachado {
                assert_eq!(c.anim.vars[VAR_MUERTE], 30, "{ctx}: agachado");
                agachado += 1;
            }
            c.anim.vars[VAR_MUERTE] = n_nativo;
            let offs = |l: &Linea| [l.v3("ctl.eyeOff"), l.v3("ctl.lookOff"), l.v3("ctl.sideOff")];
            let goals = |l: &Linea| {
                [
                    l.v3("ctl.eyeGoal"),
                    l.v3("ctl.lookGoal"),
                    l.v3("ctl.sideGoal"),
                ]
            };
            assert_eq!([c.ojo, c.mira, c.lado], offs(r), "{ctx}: desplazamientos");
            assert_eq!(
                [c.meta_ojo, c.meta_mira, c.meta_lado],
                goals(r),
                "{ctx}: metas"
            );
            assert_eq!(
                c.matriz_previa,
                Some((r.matriz("m"), r.a3("m.t"))),
                "{ctx}: matriz del objeto"
            );
            muertes += 1;
            let mut a = r;
            for b in cam[i + 1..].iter() {
                if b.paso != a.paso + 1 || b.n("ctl.mode") & CAM_ANIM == 0 {
                    break;
                }
                let ctx = format!("{g} paso {}", b.paso);
                c.paso(&esc, modelo, sacudida(a) as i16, &mut rand);
                // La pose que deja el programa en este paso es la que posa el nativo al dibujarlo (`sel[0]`).
                if let Some(d) = dibujos.get(&b.paso) {
                    let k = d.campos_antes("obj");
                    assert_eq!(
                        (
                            i64::from(c.anim.pose.anim),
                            i64::from(c.anim.pose.fotograma)
                        ),
                        (
                            k.get("render.sel[0].anim").unwrap(),
                            k.get("render.sel[0].frame").unwrap()
                        ),
                        "{ctx}: pose"
                    );
                    poses += 1;
                }
                match fa.get(&b.paso).map(|l| pose_nativa(l, &ps)) {
                    Some(PoseNativa::Fotograma(..)) => {
                        assert_eq!(
                            [c.meta_ojo, c.meta_mira, c.meta_lado],
                            goals(b),
                            "{ctx}: metas"
                        );
                        assert_eq!([c.ojo, c.mira, c.lado], offs(b), "{ctx}: desplazamientos");
                        assert_eq!(
                            [c.vista_ojo, c.vista_mira, c.vista_lado],
                            [
                                b.v3("ctl.animEye").map(|v| v >> 16),
                                b.v3("ctl.look").map(|v| v >> 16),
                                b.v3("ctl.side").map(|v| v >> 16)
                            ],
                            "{ctx}: vista"
                        );
                        metas += 1;
                    }
                    _ => {
                        [c.meta_ojo, c.meta_mira, c.meta_lado] = goals(b);
                        [c.ojo, c.mira, c.lado] = offs(b);
                        saltados += 1;
                    }
                }
                assert_eq!(
                    (c.pos, c.rot),
                    (fx3(b.v3("pos")), b.v3("rot")),
                    "{ctx}: sitio y giro"
                );
                paradas += usize::from(para.contains(&b.paso));
                pasos += 1;
                a = b;
            }
            anterior = Some(c);
        }
    }
    eprintln!(
        "camera_update_muerte: {muertes} muertes ({agachado} agachado), {pasos} pasos: {metas} con las metas de la pose \
         de un fotograma, {saltados} sin ella; {poses} poses; {paradas} con Obj_StopOnHit"
    );
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(
            muertes >= 17 && agachado >= 4 && metas > 1500 && paradas >= 10,
            "{muertes} {agachado} {metas} {paradas}"
        );
    }
}

/// En qué paso da la cámara de la muerte su primer paso: en el nativo, `Camera_Update` corre antes que
/// `Player_Update`, así que en el paso de `Player_Die` (la primera fila de `camara.txt` en `CAM_ANIM`) la cámara aún
/// actualizó en primera persona, y el primer `Camera_FromAnim` es el paso siguiente: la distancia es 1 en todas las
/// muertes de las grabaciones. El juego, jugando la grabación de `grabaciones/oraculo` hasta su primera muerte (el
/// port se separa del nativo y muere en otro paso): en el paso en que crea su cámara de la muerte (`Player_Die`) esta
/// aún no ha dado ningún paso (la vista es la de la primera persona), y en el siguiente sí.
#[test]
fn camera_update_primer_paso() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let (mut nativas, mut port) = (0, 0);
    for g in grabaciones() {
        let cam = lineas(&g, "camara.txt", "camara");
        let fa: Vec<u32> = llamadas(&g, "Camera_FromAnim")
            .iter()
            .map(|l| l.paso)
            .collect();
        let muertes: Vec<u32> = cam
            .windows(2)
            .filter(|w| w[1].n("ctl.mode") & CAM_ANIM != 0 && w[0].n("ctl.mode") & CAM_ANIM == 0)
            .map(|w| w[1].paso)
            .collect();
        for &r in &muertes {
            let primero = fa.iter().copied().find(|&p| p > r - 1);
            assert_eq!(primero, Some(r + 1), "{g}: Player_Die en el paso {r}");
            nativas += 1;
        }
        let archivo = repo.join(format!("{g}.opgrab"));
        if muertes.is_empty() || !archivo.exists() {
            continue;
        }
        let gr = sim::Grabacion::from_bytes(&std::fs::read(&archivo).unwrap()).unwrap();
        let mut d = disc::open_path(Path::new(&path)).expect("abrir la imagen");
        let o = &gr.arranque.partida;
        let nivel = game::nivel::cargar_con(&mut d, &gr.arranque.nivel, o).unwrap();
        let esc = game::escenario::escenario(&nivel);
        if esc.camara.is_none() {
            continue;
        }
        let mut m = game::partida::crear(&nivel, &gr.arranque);
        let mut creada = None;
        for (paso, cs) in gr.comandos.iter().enumerate() {
            m.paso(&esc, cs);
            let c = m.jugadores[0].camara.as_ref();
            match (creada, c) {
                (None, Some(c)) => {
                    assert!(
                        !c.animada,
                        "{g}: el port, en su Player_Die (paso {})",
                        paso + 1
                    );
                    creada = Some(paso);
                }
                (Some(_), Some(c)) => {
                    assert!(
                        c.animada,
                        "{g}: el port, el paso después de su Player_Die (paso {})",
                        paso + 1
                    );
                    port += 1;
                    break;
                }
                _ => {}
            }
        }
    }
    eprintln!("camera_update_primer_paso: {nativas} muertes del nativo, {port} del port");
    if con_datos() && std::env::var_os("OPENPATTERSON_DISC").is_some() {
        assert!(nativas >= 17 && port >= 1, "{nativas} {port}");
    }
}
