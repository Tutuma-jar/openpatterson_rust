//! Tanda F12: el vuelo de las granadas (`Projectile_Update`, `Obj_Move` con `OBJ2_TRACE_WALLS` y `Projectile_OnCollide`)
//! frente al nativo del decomp. De cada granada de las trazas de `grabaciones/oraculo` se toma cómo quedó al final del
//! paso en que nace, se pone en el port y se compara paso a paso hasta que desaparece o un personaje la coge.
//!
//! Con `ORACULO_VECTORES`, también las de las trazas de esa carpeta. Sin el disco (`OPENPATTERSON_DISC`), la prueba se
//! salta con un aviso.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use oraculo::traza::{Estado, recorrer};
use sim::fijo::{Fx, Vec3Fx};
use sim::proyectil::{Clase, Proyectil, Tirador};

/// Las trazas del nativo que hay, cada una con su grabación.
fn trazas() -> Vec<(PathBuf, PathBuf)> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../grabaciones/oraculo");
    let mut v = Vec::new();
    for e in std::fs::read_dir(repo).unwrap().filter_map(|e| e.ok()) {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "nativo") && p.with_extension("opgrab").exists() {
            v.push((p.with_extension("opgrab"), p));
        }
    }
    if let Some(raiz) = std::env::var_os("ORACULO_VECTORES") {
        for e in std::fs::read_dir(raiz).unwrap().filter_map(|e| e.ok()) {
            let n = e.file_name().to_string_lossy().into_owned();
            let (g, t) = (format!("{n}.opgrab"), format!("{n}.traza.txt"));
            let (g, t) = (e.path().join(g), e.path().join(t));
            if g.exists() && t.exists() {
                v.push((g, t));
            }
        }
    }
    v.sort();
    v
}

/// Los handles de los objetos de un estado que son de los `tipos`.
fn de_tipo(e: &Estado, tipos: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = e
        .campos
        .iter()
        .filter_map(|(k, v)| {
            let h = k.strip_suffix("].type")?.strip_prefix("obj[")?;
            tipos.contains(&v.as_str()).then(|| h.to_string())
        })
        .collect();
    v.sort();
    v
}

struct Nativa<'a>(&'a Estado, &'a str);

impl Nativa<'_> {
    fn n(&self, campo: &str) -> i32 {
        let k = format!("obj[{}].{campo}", self.1);
        self.0.numero(&k).unwrap_or_else(|| panic!("falta {k}")) as i32
    }
    fn v(&self, campo: &str) -> [i32; 3] {
        ["x", "y", "z"].map(|c| self.n(&format!("{campo}.{c}")))
    }
}

/// Lo que se compara, con el nombre del nativo.
fn del_nativo(g: &Nativa) -> Vec<(&'static str, [i32; 3])> {
    vec![
        ("pos", g.v("pos")),
        ("rot", g.v("rot")),
        (
            "vel.y, speed, onGround",
            [g.n("vel.y"), g.n("speed"), i32::from(g.n("onGround") != 0)],
        ),
    ]
}

fn del_port(p: &Proyectil) -> Vec<(&'static str, [i32; 3])> {
    vec![
        ("pos", [p.pos.x.0, p.pos.y.0, p.pos.z.0]),
        ("rot", p.rot),
        (
            "vel.y, speed, onGround",
            [p.granada.vel_y, p.rapidez, i32::from(p.granada.en_suelo)],
        ),
    ]
}

/// Un mundo con la granada del nativo `n` como quedó al final del paso en que nace. Las de la partida son de un jugador;
/// las de los niveles, de un soldado.
fn nacida(n: &Nativa, partida: bool) -> sim::Mundo {
    let v = |c: &str| {
        let [x, y, z] = n.v(c);
        Vec3Fx::new(Fx(x), Fx(y), Fx(z))
    };
    let tirador = if partida {
        Tirador::Jugador(0)
    } else {
        Tirador::Enemigo(sim::entidad::Handle {
            indice: 9999,
            generacion: 0,
        })
    };
    let mut p = Proyectil::nuevo(Clase::Granada, tirador, 0, v("pos"), [0; 3], 0, 0, u16::MAX);
    p.hacer_granada(&mut sim::rand::Rand::new(1));
    p.espoleta = 0;
    p.previo = v("prevPos");
    p.dirigir(n.v("rot"), n.n("speed"));
    p.granada.vel_y = n.n("vel.y");
    p.granada.rapidez_previa = p.rapidez;
    p.granada.en_suelo = n.n("onGround") != 0;
    p.granada.suelo_y = n.n("floorY");
    p.granada.segura = p.pos;
    // Nace con la rapidez en unidades: si no lo está, ya ha chocado en ese paso con una pared (pierde un tercio).
    if p.rapidez & 0xFFFF != 0 {
        p.choco = true;
        p.gravedad = 0xA_0000;
    }
    // La matriz, si la traza la trae (las de `grabaciones/oraculo`, no): la recién creada tiene aún el cabeceo.
    let eje = [0, 1, 2].map(|f| n.0.numero(&format!("obj[{}].m.m[{f}][2]", n.1)));
    if let [Some(x), Some(y), Some(z)] = eje {
        p.eje = [x, y, z].map(|c| c as i32);
    }
    let mut m = sim::Mundo::new(1);
    m.proyectiles.push(p);
    m
}

#[test]
fn las_granadas_vuelan_como_en_el_nativo() {
    let Some(imagen) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut d = disc::open_path(Path::new(&imagen)).expect("abrir la imagen");
    let (mut total, mut chocan, mut pasos, mut cogidas, mut mal) = (0, 0, 0, 0, Vec::new());
    for (g, t) in trazas() {
        let texto = std::fs::read_to_string(&t).unwrap();
        if !texto.contains(".type=5107") {
            continue;
        }
        let nombre = g.file_stem().unwrap().to_string_lossy().into_owned();
        let grab = sim::Grabacion::from_bytes(&std::fs::read(&g).unwrap()).unwrap();
        let o = &grab.arranque.partida;
        let nivel =
            game::nivel::cargar_con(&mut d, &grab.arranque.nivel, o).expect("cargar el nivel");
        let esc = game::escenario::escenario(&nivel);
        // Las del port por el handle del nativo, con el paso en que nacen; `None`, las que ya no se siguen.
        let mut vivas: BTreeMap<String, Option<(u32, sim::Mundo)>> = BTreeMap::new();
        recorrer(&texto, |paso, e| {
            let hay = de_tipo(e, &["5107"]);
            vivas.retain(|h, _| hay.contains(h));
            for h in hay {
                let n = Nativa(e, &h);
                let Some(viva) = vivas.get_mut(&h) else {
                    total += 1;
                    // De la que choca al nacer no se sabe el estado (la normal, `PROJ_HIT_NOW`, la gravedad).
                    let choca = n.n("pos.y") == n.n("floorY");
                    chocan += u32::from(choca);
                    let m = (!choca).then(|| (paso, nacida(&n, esc.partida.activa)));
                    vivas.insert(h, m);
                    continue;
                };
                let Some((nace, m)) = viva else {
                    continue;
                };
                let p = &m.proyectiles[0];
                let quieta = p.granada.en_suelo && p.rapidez == 0;
                m.paso_proyectiles(&esc);
                pasos += 1;
                let (nat, port) = (del_nativo(&n), del_port(&m.proyectiles[0]));
                if nat != port && quieta {
                    // Parada en el suelo, solo la mueve el personaje que la coge o la despide.
                    cogidas += 1;
                    *viva = None;
                } else if nat != port {
                    let dif: Vec<_> = nat.iter().zip(&port).filter(|(a, b)| a != b).collect();
                    let edad = paso - *nace;
                    mal.push(format!(
                        "{nombre} obj[{h}] paso {paso} (edad {edad}): {dif:?}"
                    ));
                    *viva = None;
                }
            }
            true
        })
        .unwrap();
    }
    eprintln!(
        "{total} granadas ({chocan} chocan al nacer), {pasos} pasos, {cogidas} cogidas, {} distintas",
        mal.len()
    );
    for l in &mal {
        eprintln!("  {l}");
    }
    assert!(mal.is_empty() && total >= 17 && pasos >= 1000);
}

/// Los avances de las balas y los cohetes de una traza: iguales, con el empujón, sin moverse y los distintos.
fn avances(t: &Path) -> (u32, u32, u32, Vec<String>) {
    let (mut iguales, mut empujadas, mut quietas, mut mal) = (0, 0, 0, Vec::new());
    let nombre = t.file_name().unwrap().to_string_lossy().into_owned();
    let texto = std::fs::read_to_string(t).unwrap();
    let mut antes: BTreeSet<String> = BTreeSet::new();
    recorrer(&texto, |paso, e| {
        let cohetes = de_tipo(e, &["5105"]);
        for h in de_tipo(e, &["5105", "5108", "5110", "5111"]) {
            let n = Nativa(e, &h);
            let (a, b) = (n.v("prevPos"), n.v("pos"));
            // El cohete recién creado trae en `prevPos` la boca, por delante de donde sale.
            if a == b || cohetes.contains(&h) && !antes.contains(&h) {
                quietas += 1;
                continue;
            }
            let mut p = Proyectil::nuevo(
                Clase::Bala,
                Tirador::Jugador(0),
                0,
                Vec3Fx::default(),
                [0; 3],
                0,
                0,
                1,
            );
            p.dirigir(n.v("rot"), n.n("speed"));
            let port = [p.vel.x.0, p.vel.y.0, p.vel.z.0];
            let nat = [0, 1, 2].map(|k| b[k].wrapping_sub(a[k]));
            // El potenciador del empujón también lleva las de su jugador, 10 unidades (`Obj_Move` de LEVEL2P).
            let empujon = (2..6)
                .map(sim::partida::empujon)
                .any(|v| nat == [port[0] + v.x.0, port[1] + v.y.0, port[2] + v.z.0]);
            if nat == port {
                iguales += 1;
            } else if empujon && nombre.contains("_12_") {
                empujadas += 1;
            } else {
                mal.push(format!("{nombre} obj[{h}] paso {paso}: {nat:?} {port:?}"));
            }
        }
        antes = cohetes.into_iter().collect();
        true
    })
    .unwrap();
    (iguales, empujadas, quietas, mal)
}

/// Las balas y los cohetes del nativo (`TYPE_ROCKET`, `TYPE_ENEMY_BULLET`, `TYPE_BULLET`, `TYPE_PELLET`) avanzan en cada
/// paso lo que los del port con el mismo giro y la misma rapidez, bit a bit: en dieciseisavos, girados con la GTE.
#[test]
fn las_balas_avanzan_como_en_el_nativo() {
    let (mut iguales, mut empujadas, mut quietas, mut mal) = (0, 0, 0, Vec::new());
    let trazas = trazas();
    // Las trazas de una carpeta de vectores son cientos de megas: de cuatro en cuatro.
    std::thread::scope(|s| {
        let hilos: Vec<_> = (0..4)
            .map(|k| {
                let trazas = &trazas;
                s.spawn(move || {
                    let mias = trazas.iter().skip(k).step_by(4);
                    mias.map(|(_, t)| avances(t)).collect::<Vec<_>>()
                })
            })
            .collect();
        for (a, b, c, d) in hilos.into_iter().flat_map(|h| h.join().unwrap()) {
            iguales += a;
            empujadas += b;
            quietas += c;
            mal.extend(d);
        }
    });
    eprintln!(
        "{iguales} avances iguales, {empujadas} con el empujón, {quietas} sin moverse, {} distintos",
        mal.len()
    );
    for l in mal.iter().take(20) {
        eprintln!("  {l}");
    }
    assert!(mal.is_empty() && iguales >= 100);
}

/// Las explosiones que piden los guiones: el paso y el sitio.
type Pedidas = Vec<(u32, [i32; 3])>;

/// Las explosiones del nativo en los sitios y pasos `explosiones`, en el port (con el nivel como empieza, sin jugar, y los
/// objetos de las `entidades` que en el nativo ya había creado algún guion): los pasos en que se rompe algún objeto, cuántos lleva y las explosiones que piden los guiones.
fn romper(
    d: &mut disc::Disc<std::io::BufReader<std::fs::File>>,
    grabacion: &str,
    entidades: &[u16],
    explosiones: &[(u32, [i16; 3])],
) -> (Vec<(u32, u32)>, Pedidas) {
    /// La dispersión de la explosión de una granada (`Projectile_Update`, projectile.c:583).
    const DISPERSION: i32 = 0x55;
    let g = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../grabaciones/oraculo")
        .join(grabacion);
    let grab = sim::Grabacion::from_bytes(&std::fs::read(&g).unwrap()).unwrap();
    let nivel = game::nivel::cargar_con(d, &grab.arranque.nivel, &grab.arranque.partida)
        .expect("cargar el nivel");
    let esc = game::escenario::escenario(&nivel);
    let mut m = game::partida::crear_con(&nivel, &esc, &grab.arranque);
    for &k in entidades {
        m.crear_entidad(&esc, k);
    }
    let (mut rotos, mut pedidas) = (Vec::new(), Vec::new());
    let ultimo = explosiones.last().unwrap().0 + 20;
    for paso in explosiones[0].0..ultimo {
        m.paso = paso;
        for e in explosiones.iter().filter(|e| e.0 == paso) {
            m.estallar(&esc, Vec3Fx::de_unidades(e.1), DISPERSION, false);
        }
        let (antes, n) = (m.estadisticas.rotos, m.explosiones.len());
        m.paso_proyectiles(&esc);
        if m.estadisticas.rotos != antes {
            rotos.push((paso, m.estadisticas.rotos));
        }
        for e in m.explosiones.iter().skip(n) {
            pedidas.push((paso, [e.pos.x, e.pos.y, e.pos.z].map(|c| c.0 >> 16)));
        }
    }
    (rotos, pedidas)
}

/// Con las explosiones del nativo en `nivel_4_2` y `nivel_5_1`, el port rompe los mismos objetos en los mismos pasos: lo
/// que difiere en sus `.estado` (`g_LevelPropsBroken`) viene de que la partida va por otro camino.
#[test]
fn las_explosiones_del_nativo_rompen_los_mismos_objetos() {
    let Some(imagen) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut d = disc::open_path(Path::new(&imagen)).expect("abrir la imagen");
    // En 5_1 una granada rompe en el paso siguiente el primer objeto, y las explosiones de los guiones, los demás.
    let (a, b) = ([-1855, 156, -3660], [-2033, 151, -3705]);
    let (rotos, pedidas) = romper(
        &mut d,
        "nivel_5_1.opgrab",
        &[49, 48],
        &[(1359, [-1550, 172, -4017])],
    );
    assert_eq!(rotos, [(1360, 1), (1361, 2)]);
    assert_eq!(
        pedidas,
        [(1360, a.map(i32::from)), (1361, b.map(i32::from))]
    );
    eprintln!("{rotos:?} {pedidas:?}");
    // En 4_2, ninguna.
    let (rotos, _) = romper(
        &mut d,
        "nivel_4_2.opgrab",
        &[],
        &[
            (355, [-258, -45, 1514]),
            (557, [-430, -45, 1770]),
            (1471, [-259, -45, 1749]),
        ],
    );
    assert_eq!(rotos, []);
}
