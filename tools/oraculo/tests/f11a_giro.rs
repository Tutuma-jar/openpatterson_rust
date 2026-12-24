//! Tanda F11a: el giro del cuerpo del jugador hacia la mira (`Player_UpdateAim`, player.c:1926 y
//! level2p/player.c:2653), con [`sim::giro::Giro`], el que usa el juego, frente a todas las llamadas de las
//! grabaciones de `grabaciones/oraculo` en el nativo.
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_f11a`, una
//! subcarpeta por grabación; su `LEEME.md` dice cómo se hacen). Sin la variable, la prueba se salta con un aviso. La
//! tabla de `ratan2` sale del disco (`OPENPATTERSON_DISC`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use oraculo::vectores::{Llamada, Vectores};
use sim::camara::Vista;
use sim::fijo::{Angulo, Fx, Vec3Fx};
use sim::giro::{Giro, Mira, hacia};

const PL_SMOOTH_ZOOM: i64 = 0x20_0000;
const PL_ANIM_NO_AIM: i64 = 0x80_0000;

/// El campo `nombre` (`obj.rot.x`), antes o después de la llamada.
fn campo(l: &Llamada, nombre: &str, despues: bool) -> i32 {
    let (arg, resto) = nombre.split_once('.').unwrap();
    let c = if despues {
        l.campos_despues(arg)
    } else {
        l.campos_antes(arg)
    };
    c.get(resto)
        .unwrap_or_else(|e| panic!("llamada {}: {e} ({nombre})", l.n)) as i32
}

fn v3(l: &Llamada, nombre: &str, despues: bool) -> Vec3Fx {
    let c = |e: &str| Fx(campo(l, &format!("{nombre}.{e}"), despues));
    Vec3Fx::new(c("x"), c("y"), c("z"))
}

/// Un `SVECTOR` de los bytes de un puntero, después de la llamada.
fn sv(l: &Llamada, arg: &str) -> [i32; 3] {
    let b = l
        .bytes_despues
        .get(arg)
        .or_else(|| l.bytes.get(arg))
        .unwrap();
    std::array::from_fn(|k| i32::from(i16::from_le_bytes([b[k * 2], b[k * 2 + 1]])))
}

/// Las llamadas por paso y objeto.
fn por_paso(v: &Vectores) -> BTreeMap<(u32, i32), &Llamada> {
    v.llamadas
        .iter()
        .map(|l| ((l.paso, campo(l, "obj.handle", false)), l))
        .collect()
}

/// Un ángulo en la media vuelta más cercana a 0.
fn corto(a: i32) -> i32 {
    (a << 4) >> 4
}

/// En cada llamada, lo que gira el arma (`obj->spin`), el desfase respecto a la vista (`pitchOff`, `yawOff`), de dónde
/// salen las balas (`aimFrom`) y si el blanco está cerca (`PL_AIM_NEAR`) son los del nativo, desde su giro, su blanco
/// (`ctl->aim`), los puntos del arma que le da `Weapon_GetBarrelPoints` y la vista de su cámara
/// (`Camera_BuildMatrix`).
#[test]
fn player_update_aim() {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return;
    };
    let Some(p) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut d = disc::open_path(std::path::Path::new(&p)).expect("abrir la imagen");
    game::nivel::instalar_libgte(&mut d).expect("tabla de ratan2");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&raiz)
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|d| d.join("Player_UpdateAim.txt").is_file())
        .collect();
    dirs.sort();
    // Llamadas que miran cerca y lejos, con la animación que suelta la mira y con la mira telescópica.
    let mut n = [0usize; 4];
    let (mut suave, mut movil) = (0, 0);
    let mut mal = Vec::new();
    for d in dirs {
        let corrida = d.file_name().unwrap().to_string_lossy().into_owned();
        let de = |f| Vectores::de_carpeta(&d, f).unwrap();
        let miras = de("Player_UpdateAim");
        let (camaras, armas) = (de("Camera_BuildMatrix"), de("Weapon_GetBarrelPoints"));
        let (camaras, armas) = (por_paso(&camaras), por_paso(&armas));
        for l in &miras.llamadas {
            let c = |f: &str| campo(l, f, false);
            let quien = c("obj.handle");
            let (modo, flags) = (c("ctl.ctlMode") as u8, i64::from(c("ctl.flags")));
            let dos = corrida.contains("level2p");
            let proyeccion = sim::giro::proyeccion(c("ctl.zoom"), dos);
            let vista = [c("ctl.pitch"), c("ctl.yaw")];
            let h = hacia(modo, vista, [c("ctl.aimYaw"), c("ctl.aimPitch")]);
            let mut g = Giro::new(
                v3(l, "obj.pos", false),
                Angulo(c("obj.rot.x")),
                Angulo(c("obj.rot.y")),
            );
            g.spin = [c("obj.spin.x"), c("obj.spin.y")];
            g.desfase = [c("ctl.pitchOff"), c("ctl.yawOff")];
            let s = |f: &str| campo(l, f, true);
            let zoom_suave = flags & PL_SMOOTH_ZOOM != 0;
            if c("ctl.zoom") > 400 && !zoom_suave {
                n[3] += 1;
                continue;
            }
            let mut cerca = None;
            if flags & PL_ANIM_NO_AIM != 0 {
                g.sin_mira(h);
                n[2] += 1;
            } else {
                let cam = camaras[&(l.paso, c("ctl.hCamera"))];
                let w = armas[&(l.paso, quien)];
                let m: [[i32; 3]; 3] = std::array::from_fn(|f| {
                    std::array::from_fn(|k| campo(cam, &format!("xform.m.m[{f}][{k}]"), true))
                });
                let m = Mira {
                    ojo: v3(cam, "obj.pos", false),
                    vista: &Vista {
                        m,
                        t: std::array::from_fn(|k| campo(cam, &format!("xform.m.t[{k}]"), true)),
                    },
                    proyeccion,
                    centro_y: if corrida.contains("level2p") {
                        0x3C
                    } else {
                        0x78
                    },
                    cruz: [c("ctl.crossX"), c("ctl.crossY")],
                    blanco: {
                        let a = v3(l, "ctl.aim", true);
                        [a.x.0 >> 16, a.y.0 >> 16, a.z.0 >> 16]
                    },
                    cola: sv(w, "pRear"),
                    boca: sv(w, "pTip"),
                    zoom_suave,
                };
                let si = g.mirar(&m, h);
                cerca = Some(si);
                n[usize::from(!si)] += 1;
                suave += usize::from(zoom_suave);
                movil += usize::from(modo < 2);
                let a = v3(l, "ctl.aimFrom", true);
                assert_eq!(g.desde, a, "{corrida} llamada {}: aimFrom", l.n);
            }
            let port = (g.spin, g.desfase.map(corto));
            let nat = (
                [s("obj.spin.x"), s("obj.spin.y")],
                [s("ctl.pitchOff"), corto(s("ctl.yawOff"))],
            );
            if port != nat {
                mal.push(format!(
                    "{corrida} paso {} modo {modo} (cerca {cerca:?}): {port:?}, nativo {nat:?}",
                    l.paso
                ));
            }
        }
    }
    eprintln!(
        "Player_UpdateAim: {} llamadas cerca, {} lejos ({suave} con el zum suave, {movil} con la mira móvil), {} con \
         PL_ANIM_NO_AIM y {} con la mira telescópica",
        n[0], n[1], n[2], n[3]
    );
    assert!(
        mal.is_empty(),
        "{} llamadas distintas:\n{}",
        mal.len(),
        mal[..mal.len().min(20)].join("\n")
    );
    assert!(n[0] > 0 && n[1] > 0 && n[2] > 0 && suave > 0 && movil > 0);
}
