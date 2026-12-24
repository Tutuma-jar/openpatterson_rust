//! Tanda F11b: el cuerpo visible de los jugadores de LEVEL2P (`sim::cuerpo`) frente al nativo del decomp: la animación
//! (`PlayerBody_Update`), la pose que se ve (`Obj_PoseSkeleton` y `Player_PoseBody`), las articulaciones y las piezas de
//! golpe (`Obj_CalcHitPoints`, desde `Obj_UpdateBounds`).
//!
//! Los datos son los de `ORACULO_VECTORES` (la carpeta `vectores_t9`; ver `t9_level2p.rs`). Sin ella o sin el disco
//! (`OPENPATTERSON_DISC`), las pruebas se saltan con un aviso.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use oraculo::vectores::{Llamada, Valor, Vectores};
use sim::armas::tipo;
use sim::cuerpo::{CuerpoVisible, Gesto, Movido, en_sus_ejes};
use sim::escenario::Escenario;
use sim::fijo::{Fx, Vec3Fx};

const PL_CROUCHED: i64 = 0x2;
const PL_HURT: i64 = 0x200;
const PL_HURT_HARD: i64 = 0x400;
const PL_HOLSTERING: i64 = 0x800;
const PL_DEAD_BODY: i64 = 0x1000;
const PL_TAUNT_SHIFT: i64 = 25;

/// Las carpetas de `ORACULO_VECTORES` con llamadas de `funcion`. Vacío (y un aviso) sin los datos o sin el disco.
fn carpetas(funcion: &str) -> Vec<PathBuf> {
    let (Some(raiz), Some(_)) = (
        std::env::var_os("ORACULO_VECTORES"),
        std::env::var_os("OPENPATTERSON_DISC"),
    ) else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES u OPENPATTERSON_DISC");
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = std::fs::read_dir(raiz)
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.join(format!("vectores/{funcion}.txt")).exists())
        .collect();
    v.sort();
    v
}

fn llamadas(c: &Path, funcion: &str) -> Vec<Llamada> {
    let c = c.join("vectores");
    if !c.join(format!("{funcion}.txt")).exists() {
        return Vec::new();
    }
    Vectores::de_carpeta(&c, funcion).unwrap().llamadas
}

/// El escenario de la grabación de una carpeta.
fn escenario(c: &Path) -> Escenario {
    let n = c.file_name().unwrap().to_string_lossy();
    let g =
        sim::Grabacion::from_bytes(&std::fs::read(c.join(format!("{n}.opgrab"))).unwrap()).unwrap();
    let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
    let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
    let o = &g.arranque.partida;
    let nivel = game::nivel::cargar_con(&mut d, &g.arranque.nivel, o).expect("cargar el nivel");
    game::escenario::escenario(&nivel)
}

/// Hasta qué paso (sin él) van juntos el port y el nativo en la grabación de una carpeta (`acuerdo.txt`).
fn acuerdo(c: &Path) -> u32 {
    std::fs::read_to_string(c.join("acuerdo.txt"))
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse().ok())
        .unwrap_or(u32::MAX)
}

/// Los campos de `obj` de una llamada, antes o después.
struct Campos<'a>(&'a Llamada, bool);

impl Campos<'_> {
    fn n(&self, campo: &str) -> i64 {
        let c = if self.1 {
            self.0.campos_despues("obj")
        } else {
            self.0.campos_antes("obj")
        };
        c.get(campo)
            .unwrap_or_else(|e| panic!("paso {}: {e}", self.0.paso))
    }

    fn i(&self, campo: &str) -> i32 {
        self.n(campo) as i32
    }

    fn v(&self, campo: &str) -> Vec3Fx {
        let [x, y, z] = ["x", "y", "z"].map(|k| Fx(self.i(&format!("{campo}.{k}"))));
        Vec3Fx::new(x, y, z)
    }

    fn raiz(&self, campo: &str) -> [i16; 3] {
        ["vx", "vy", "vz"].map(|k| self.i(&format!("ctl.body.{campo}.{k}")) as i16)
    }

    fn pose(&self) -> Vec<[i16; 4]> {
        (0..22)
            .map(|j| ["x", "y", "z", "w"].map(|k| self.i(&format!("ctl.pose[{j}].{k}")) as i16))
            .collect()
    }
}

/// El objeto de una llamada (`obj[H]`).
fn objeto(l: &Llamada) -> String {
    let Valor::Puntero(t) = &l.arg("obj").unwrap().valor else {
        panic!("paso {}: sin objeto", l.paso);
    };
    t.clone()
}

/// El objeto del jugador 0: el del primer `Player_Init`.
fn primero(c: &Path) -> String {
    objeto(&llamadas(c, "Player_Init")[0])
}

/// El estado del cuerpo que deja `c` sin la pose.
fn animacion(c: &Campos) -> CuerpoVisible {
    CuerpoVisible {
        anim: c.i("ctl.bodyAnim") as u8,
        cuadro: c.i("ctl.bodyFrame"),
        visto: c.i("ctl.body.sel[0].frame"),
        rapidez: c.i("ctl.bodyAnimSpeed"),
        ultimo: c.i("ctl.bodyLastFrame"),
        banderas: c.i("ctl.bodyAnimFlags") as u32,
        mezcla: c.i("ctl.body.blend") as u8,
        marca: c.v("ctl.bodyMarkPos"),
        cuadro_marca: c.i("ctl.bodyMarkFrame"),
        estaba_en_suelo: c.i("ctl.wasOnGround") != 0,
        burla: ((c.n("ctl.flags") >> PL_TAUNT_SHIFT) & 3) as u8,
        ..CuerpoVisible::default()
    }
}

/// `PlayerBody_Update` y lo que llama (`PlayerBody_LocalMotion`, `PlayerBody_PickHurtAnim`, `PlayerBody_SetAnim`,
/// `PlayerBody_AnimSpeed`, `PlayerBody_Advance`): de lo que tenía el jugador antes de la llamada, la animación, su
/// fotograma, su velocidad, la mezcla que queda y la marca que deja.
#[test]
fn la_animacion_del_cuerpo() {
    let (mut n, mut vistas, mut cambios) = (0, BTreeSet::new(), 0);
    for c in carpetas("PlayerBody_Update") {
        let esc = escenario(&c);
        let p0 = primero(&c);
        for l in llamadas(&c, "PlayerBody_Update") {
            let donde = format!("{} paso {} {}", c.display(), l.paso, objeto(&l));
            let k = usize::from(objeto(&l) != p0);
            let (a, d) = (Campos(&l, false), Campos(&l, true));
            let mut v = animacion(&a);
            let flags = a.n("ctl.flags");
            let g = Gesto {
                pos: a.v("pos"),
                previa: a.v("prevPos"),
                escalera: a.i("ctl.ladderTop") != 0,
                en_suelo: a.i("onGround") != 0,
                vel_y: a.i("vel.y"),
                herido: flags & (PL_HURT | PL_HURT_HARD) != 0,
                enfunda: flags & PL_HOLSTERING != 0,
                agachado: flags & PL_CROUCHED != 0,
                factores: [1, 3, 8].map(|k| a.i(&format!("ctl.bodySpeedFactors[{k}]"))),
            };
            let m = Movido {
                mov: en_sus_ejes(g.pos, g.previa, a.i("rot.y")),
                giro: [a.i("spin.x"), a.i("spin.y")],
            };
            v.animar(&g, &m, &esc.partida.cuerpos[k]);
            // `wasOnGround` lo pone `Player_Update` después.
            let mut w = animacion(&d);
            w.estaba_en_suelo = g.en_suelo;
            assert_eq!(v, w, "{donde}: {g:?} {m:?}");
            cambios += usize::from(v.anim != a.i("ctl.bodyAnim") as u8);
            vistas.insert(v.anim);
            n += 1;
        }
    }
    eprintln!("PlayerBody_Update: {n} llamadas, {cambios} cambios, animaciones {vistas:X?}");
    if !carpetas("PlayerBody_Update").is_empty() {
        assert!(n >= 60 && cambios >= 5, "{n} llamadas, {cambios} cambios");
    }
}

/// El dibujo del cuerpo y sus piezas en cada paso de una ventana: la pose que deja `Player_PoseBody` (con la de
/// `Obj_PoseSkeleton`) y, con las articulaciones de ese dibujo, los centros de las piezas que calcula
/// `Obj_UpdateBounds` en el paso siguiente.
#[test]
fn la_pose_y_las_piezas_del_cuerpo() {
    let (mut poses, mut mezclas, mut muertos, mut piezas, mut palabras) = (0, 0, 0, 0, 0);
    let mut camaras = 0;
    for c in carpetas("Player_PoseBody") {
        let esc = escenario(&c);
        let p0 = primero(&c);
        // Lo que queda dibujado de cada jugador, por paso.
        let mut dibujos: BTreeMap<(usize, u32), CuerpoVisible> = BTreeMap::new();
        let mut cuerpos: [Option<CuerpoVisible>; 2] = [None, None];
        for l in llamadas(&c, "Player_PoseBody") {
            let k = usize::from(objeto(&l) != p0);
            let donde = format!("{} paso {} jugador {k}", c.display(), l.paso);
            let (a, d) = (Campos(&l, false), Campos(&l, true));
            let muerto = a.n("ctl.flags") & PL_DEAD_BODY != 0;
            let mut v = animacion(&a);
            // La pose y la raíz de las que parte la mezcla y lo último que se vio.
            let antes = cuerpos[k].take();
            let sigue = antes.is_some();
            // Con la animación más lenta que los pasos, la mezcla se queda en 4 más de uno: empieza en el primero.
            let empieza = v.mezcla == 4
                && antes
                    .as_ref()
                    .is_some_and(|b| b.mezcla != 4 || b.anim != v.anim);
            if let Some(b) = antes {
                (v.previa, v.base, v.pose, v.mostrado) = (b.previa, b.base, b.pose, b.mostrado);
            } else if v.mezcla > 0 {
                // Una ventana que empieza a media mezcla: no se sabe desde qué pose.
                continue;
            }
            if empieza {
                v.previa = v.pose.clone();
                v.previa.raiz = a.raiz("prevRootPos");
                mezclas += 1;
            }
            v.brazo = ["armFrame", "armFrameGoal"].map(|x| a.i(&format!("ctl.{x}")) as i16);
            let granada = matches!(
                a.i("ctl.weapon") as u8,
                tipo::GRANADA | tipo::GRANADA_ALEMANA
            );
            v.posar(
                &esc.partida.modelos[k],
                &esc.partida.cuerpos[k],
                a.i("rot.x"),
                granada,
                muerto,
            );
            assert_eq!(v.pose.raiz, a.raiz("rootPos"), "{donde}: la raíz");
            if muerto {
                muertos += 1;
            } else {
                assert_eq!(v.pose.q, d.pose(), "{donde}: la pose (sigue: {sigue})");
            }
            poses += 1;
            dibujos.insert((k, l.paso), v.clone());
            cuerpos[k] = Some(v);
        }
        // La cámara del muerto va antes que él en el paso: con el cuerpo como se dibujó en el anterior.
        let vistas = llamadas(&c, "Camera_FromTargetAnim");
        for (i, l) in vistas.iter().enumerate() {
            let Valor::Puntero(quien) = &l.arg("other").unwrap().valor else {
                panic!("sin jugador");
            };
            let k = usize::from(*quien != p0);
            let Some(v) = dibujos.get(&(k, l.paso - 1)) else {
                continue;
            };
            let donde = format!("{} paso {} jugador {k}", c.display(), l.paso);
            let d = Campos(l, true);
            let metas = ["eyeGoal", "lookGoal", "sideGoal"].map(|m| d.v(&format!("ctl.{m}")));
            assert_eq!(
                v.metas_camara().unwrap().map(Vec3Fx::de_unidades),
                metas,
                "{donde}: las metas de la cámara"
            );
            // Donde queda la vista se ve al entrar en la llamada siguiente.
            let Some(s) = vistas[i + 1..]
                .iter()
                .find(|s| s.paso == l.paso + 1 && objeto(s) == objeto(l))
            else {
                continue;
            };
            let jugador = l.campos_antes("other");
            let otro = |x: &str| jugador.get(x).unwrap() as i32;
            let a = Campos(l, false);
            let mut v = v.clone();
            v.marca = Vec3Fx::new(
                Fx(otro("ctl.bodyMarkPos.x")),
                Fx(otro("ctl.bodyMarkPos.y")),
                Fx(otro("ctl.bodyMarkPos.z")),
            );
            let amplitud = if a.i("ctl.shakeFrames") > 0 {
                a.i("ctl.shakeAmp") as i16
            } else {
                0
            };
            v.mirar_muerto(otro("rot.y") >> 16, amplitud);
            let s = Campos(s, false);
            let nativo = ["animEye", "look", "side"].map(|m| {
                let p = s.v(&format!("ctl.{m}"));
                [p.x.0 >> 16, p.y.0 >> 16, p.z.0 >> 16]
            });
            assert_eq!(
                v.vista,
                Some(nativo),
                "{donde}: la vista (temblor {amplitud})"
            );
            camaras += 1;
        }
        // Las piezas del cuerpo están en el `ObjDef` de su modelo: de 0x48 en 0x48, con el centro en +0x20.
        let limites = llamadas(&c, "Obj_UpdateBounds");
        for (k, modelo) in esc.partida.modelos.iter().enumerate() {
            let del = |l: &Llamada| usize::from(objeto(l) != p0) == k;
            let mias: Vec<&Llamada> = limites
                .iter()
                .filter(|l| del(l) && l.campos_antes("obj").get("ctl.bodyAnim").is_ok())
                .collect();
            let cambia = |l: &Llamada| -> Vec<(u32, i32)> {
                l.mem
                    .iter()
                    .filter_map(|m| {
                        let d = m.nombre.split(" (").next()?.strip_prefix("ram:")?;
                        let d = u32::from_str_radix(d, 16).ok()?;
                        Some((d, m.despues.numero()? as i32))
                    })
                    // Las del arma van en el objeto del jugador, por debajo.
                    .filter(|(d, _)| *d >= 0x8018_0000)
                    .collect()
            };
            let Some(base) = mias.iter().flat_map(|l| cambia(l)).map(|(d, _)| d).min() else {
                continue;
            };
            for l in &mias {
                let Some(v) = dibujos.get(&(k, l.paso - 1)) else {
                    continue;
                };
                let a = Campos(l, false);
                let mut v = v.clone();
                v.marca = a.v("ctl.bodyMarkPos");
                let centros = v.centros(modelo, a.i("rot.y") >> 16);
                for (d, x) in cambia(l) {
                    let (i, resto) = (((d - base) / 0x48) as usize, (d - base) % 0x48);
                    let donde = format!("{} paso {} jugador {k}, pieza {i}", c.display(), l.paso);
                    assert!(i < centros.len() && resto < 12, "{donde}: {d:08X}");
                    let c = centros[i].expect("sin articulaciones");
                    assert_eq!(c[(resto / 4) as usize], x, "{donde}, eje {}", resto / 4);
                    palabras += 1;
                }
                piezas += 1;
            }
        }
    }
    eprintln!(
        "el dibujo del cuerpo: {poses} poses ({mezclas} mezclas, {muertos} de muerto); {piezas} pasos con piezas, \
         {palabras} palabras; {camaras} vistas del muerto"
    );
    if !carpetas("Player_PoseBody").is_empty() {
        assert!(poses >= 40 && muertos >= 5 && palabras >= 500 && camaras >= 5);
    }
}

/// La partida jugada en el port hasta la ventana: el cuerpo de cada jugador vivo tiene en cada paso la animación, el
/// fotograma, la mezcla, la marca, el brazo y la pose que dibuja el nativo.
#[test]
fn el_cuerpo_de_la_partida() {
    let (mut n, mut vistas) = (0, BTreeSet::new());
    for c in carpetas("Player_PoseBody") {
        let nombre = c.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(c.join(format!("{nombre}.opgrab"))).unwrap();
        let g = sim::Grabacion::from_bytes(&bytes).unwrap();
        let p = std::env::var_os("OPENPATTERSON_DISC").unwrap();
        let mut d = disc::open_path(Path::new(&p)).expect("abrir la imagen");
        let nivel = game::nivel::cargar_con(&mut d, &g.arranque.nivel, &g.arranque.partida)
            .expect("cargar el nivel");
        let esc = game::escenario::escenario(&nivel);
        let mut m = game::partida::crear(&nivel, &g.arranque);
        let (p0, fin) = (primero(&c), acuerdo(&c));
        let ls = llamadas(&c, "Player_PoseBody");
        let ultimo = ls.iter().map(|l| l.paso).max().unwrap().min(fin - 1);
        for (paso, comandos) in (1..=ultimo).zip(&g.comandos) {
            m.paso(&esc, comandos);
            for l in ls.iter().filter(|l| l.paso == paso) {
                let k = usize::from(objeto(l) != p0);
                if m.jugadores[k].muerte > 0 {
                    continue;
                }
                let (a, d) = (Campos(l, false), Campos(l, true));
                let v = m.jugadores[k].partida.visible.as_ref().unwrap();
                let donde = format!("{nombre} paso {paso} jugador {k}");
                let nativo = animacion(&a);
                let resumen =
                    |v: &CuerpoVisible| (v.anim, v.cuadro, v.visto, v.rapidez, v.banderas, v.marca);
                assert_eq!(resumen(v), resumen(&nativo), "{donde}");
                let brazo = ["armFrame", "armFrameGoal"].map(|x| a.i(&format!("ctl.{x}")) as i16);
                assert_eq!(v.brazo, brazo, "{donde}: el brazo");
                assert_eq!(v.pose.raiz, a.raiz("rootPos"), "{donde}: la raíz");
                assert_eq!(v.pose.q, d.pose(), "{donde}: la pose");
                vistas.insert(v.anim);
                n += 1;
            }
        }
    }
    eprintln!("el cuerpo en la partida: {n} dibujos, animaciones {vistas:X?}");
    if !carpetas("Player_PoseBody").is_empty() {
        assert!(n >= 20, "{n} dibujos");
        // Las burlas, en el mismo paso y con el mismo gesto (`burla_12_2_*`).
        if carpetas("Player_PoseBody")
            .iter()
            .any(|c| c.to_string_lossy().contains("burla"))
        {
            assert!((0x2B..=0x2D).all(|a| vistas.contains(&a)), "{vistas:X?}");
        }
    }
}

/// El escenario, el mundo y la grabación de una carpeta de partida.
fn partida(c: &Path, disco: &std::ffi::OsStr) -> (Escenario, sim::Mundo, sim::Grabacion) {
    let n = c.file_name().unwrap().to_string_lossy();
    let g =
        sim::Grabacion::from_bytes(&std::fs::read(c.join(format!("{n}.opgrab"))).unwrap()).unwrap();
    let mut d = disc::open_path(Path::new(disco)).expect("abrir la imagen");
    let nivel = game::nivel::cargar_con(&mut d, &g.arranque.nivel, &g.arranque.partida)
        .expect("cargar el nivel");
    let esc = game::escenario::escenario(&nivel);
    let m = game::partida::crear(&nivel, &g.arranque);
    (esc, m, g)
}

/// La posición, la salud, el centro de la esfera de límites y los pasos desde que se puso en su sitio de los dos
/// jugadores en cada paso del nativo (`jugadores.txt`).
fn jugadores(c: &Path) -> BTreeMap<u32, Vec<[i64; 8]>> {
    let mut nativo: BTreeMap<u32, Vec<[i64; 8]>> = BTreeMap::new();
    for l in std::fs::read_to_string(c.join("jugadores.txt"))
        .unwrap()
        .lines()
    {
        let v: BTreeMap<&str, i64> = l
            .split_whitespace()
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (k, v.parse().unwrap()))
            .collect();
        let campos = [
            "pos.x", "pos.y", "pos.z", "health", "bound.vx", "bound.vy", "bound.vz", "hace",
        ];
        let fila = campos.map(|k| v[k]);
        nativo.entry(v["paso"] as u32).or_default().push(fila);
    }
    nativo
}

/// Lo mismo que [`jugadores`], del port.
fn port(m: &sim::Mundo) -> Vec<[i64; 8]> {
    (0..2)
        .map(|i| {
            let (j, e) = (&m.jugadores[i], m.entidad_jugador(i).unwrap());
            let l = j.partida.limites.unwrap();
            let [x, y, z] = l.centro.map(i64::from);
            let p = [e.pos.x, e.pos.y, e.pos.z].map(|c| i64::from(c.0));
            let hace = i64::from(m.paso - l.paso);
            [p[0], p[1], p[2], i64::from(j.vida), x, y, z, hace]
        })
        .collect()
}

/// El cohete que da de lleno en un jugador de LEVEL2P: estalla donde acaba su tramo (`Projectile_OnDamage`), así que el
/// del 384 de `cohete_12_2` lo deja con vida, y lo empuja con la escala 1,8 de su modelo. Y la esfera de los recogibles,
/// que gira con ellos (`girado_12_1`: el jugador 1 pasa junto a dos). Hasta que muere uno, que cae al azar.
#[test]
fn el_cohete_y_los_recogibles_como_el_nativo() {
    let (Some(raiz), Some(disco)) = (
        std::env::var_os("ORACULO_VECTORES"),
        std::env::var_os("OPENPATTERSON_DISC"),
    ) else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES u OPENPATTERSON_DISC");
        return;
    };
    for nombre in ["cohete_12_2", "girado_12_1"] {
        let c = Path::new(&raiz).join(nombre);
        if !c.exists() {
            eprintln!("prueba saltada: falta {nombre}");
            continue;
        }
        let (esc, mut m, g) = partida(&c, &disco);
        let nativo = jugadores(&c);
        for c in &g.comandos {
            m.paso(&esc, c);
            // El paso 2 no sale en la traza del nativo.
            if let Some(n) = nativo.get(&m.paso) {
                assert_eq!(&port(&m), n, "{nombre} paso {}", m.paso);
            }
            if m.jugadores.iter().any(|j| j.muerte > 0) {
                break;
            }
        }
        eprintln!("{nombre}: igual hasta la muerte, en el {}", m.paso);
    }
}

/// Tocar a un muerto en LEVEL2P (`Obj_CollideAll`, level/objects.c:1323-1430): pone en su sitio las esferas de límites
/// de los dos, y su cuerpo para las balas, que no llegan a marcar la pared de detrás. En `muerto_12_2` el jugador 1 pasa
/// por encima del 0 recién muerto; en `cadaver_12_2` le dispara. La caída es una de tres al azar
/// (`PlayerBody_StartDeath`), y el port saca otra: se prueba con otro estado del generador hasta que cae como en el
/// nativo. Desde ahí, hasta el paso dado, los dos jugadores tienen su posición, su salud y su esfera, puesta en su sitio
/// en el mismo paso.
#[test]
fn tocar_a_un_muerto_como_el_nativo() {
    let (Some(raiz), Some(disco)) = (
        std::env::var_os("ORACULO_VECTORES"),
        std::env::var_os("OPENPATTERSON_DISC"),
    ) else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES u OPENPATTERSON_DISC");
        return;
    };
    // Hasta que se coge un potenciador al azar (`muerto_12_2`) o se acaba.
    for (nombre, hasta) in [("muerto_12_2", 1640), ("cadaver_12_2", 1768)] {
        let c = Path::new(&raiz).join(nombre);
        if !c.exists() {
            eprintln!("prueba saltada: falta {nombre}");
            continue;
        }
        let (esc, mut m, g) = partida(&c, &disco);
        let nativo = jugadores(&c);
        let mut pasos = g.comandos.iter();
        let mut previo = m.clone();
        while m.jugadores[0].muerte == 0 {
            previo = m.clone();
            m.paso(&esc, pasos.next().expect("el jugador 0 muere"));
        }
        let muere = m.paso;
        assert_eq!(nativo[&muere][0][3], 0, "{nombre}: muere en el {muere}");
        // Con la caída del nativo: la que lo lleva a donde está a los tres pasos.
        let siguientes: Vec<_> = g.comandos[previo.paso as usize..].to_vec();
        let mut m = (0..500)
            .map(|s| {
                let mut m = previo.clone();
                m.rand = sim::rand::Rand::new(s);
                m
            })
            .find(|m| {
                let mut n = m.clone();
                siguientes[..4].iter().all(|c| {
                    n.paso(&esc, c);
                    let (a, b) = (port(&n), &nativo[&n.paso]);
                    (0..2).all(|i| a[i][..4] == b[i][..4])
                })
            })
            .unwrap_or_else(|| panic!("{nombre}: ninguna caída como la del nativo"));
        let (mut tocan, mut marcas) = (0, None);
        for c in &siguientes {
            m.paso(&esc, c);
            if m.paso > hasta {
                break;
            }
            let (a, b) = (port(&m), &nativo[&m.paso]);
            assert_eq!(&a, b, "{nombre} paso {}", m.paso);
            if m.paso > muere {
                tocan += u32::from(a[0][7] == 0);
                let hay = *marcas.get_or_insert(m.marcas.lista.len());
                // `g_DecalIdx` no cambia en el nativo tras la muerte.
                assert_eq!(m.marcas.lista.len(), hay, "{nombre} paso {}", m.paso);
            }
        }
        eprintln!("{nombre}: {tocan} pasos tocando al muerto");
        assert!(tocan > 0, "{nombre}");
    }
}
