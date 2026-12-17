//! Tanda T7 (M06): los efectos (`explosion.c`, `particles.c`, `debris.c`), el sonido (`sound.c`,
//! `delayed_sound.c`), los textos (`text.c`) y el indicador de golpes (`hit_indicator.c`) del port frente al nativo
//! del decomp (`tools/nativo`).
//!
//! Los vectores no están en el repo: se leen de `ORACULO_VECTORES` (la carpeta `oraculo_moh\vectores_t7`, una
//! subcarpeta por grabación con los `<función>.txt` y la traza del nativo; su `LEEME.md` dice cómo se hacen). Sin la
//! variable o sin el disco (`OPENPATTERSON_DISC`), las pruebas se saltan con un aviso. Las que solo usan lo que hay
//! en `grabaciones/oraculo` (números del nativo) necesitan solo el disco.
//!
//! Cada prueba llama a la función del port que usa el juego con los datos del nativo antes de la llamada y compara
//! lo que devuelve o deja con lo del nativo después.

use std::path::{Path, PathBuf};

use oraculo::presentacion;

// ---------------------------------------------------------------------------------------------------------
// Disco y grabaciones.

/// El disco, si está (`OPENPATTERSON_DISC`).
fn disco() -> Option<disc::Disc<std::io::BufReader<std::fs::File>>> {
    let Some(p) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return None;
    };
    Some(disc::open_path(Path::new(&p)).expect("abrir la imagen"))
}

/// Un archivo de `grabaciones/oraculo`.
fn oraculo(nombre: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../grabaciones/oraculo")
        .join(nombre)
}

// ---------------------------------------------------------------------------------------------------------
// Nota (b) de T7: el sonido del «paso 3».

/// N3 vio en 1_1, 4_1, 5_1 y 7_1 un sonido en el paso 3 del nativo (banco 2, muestra 1, volumen 0x20000, tono
/// 0x7FFF: la recarga sola del jugador, `Player_Reload`) que el port no pedía. Es el comparador: tras la carga, el
/// nativo pasa de `g_TickCount` 1 a 3 y en ese fotograma corre dos pasos de lógica (`Obj_UpdateAll` dos veces), y el
/// port recarga en el segundo de los dos (su paso 2), que el comparador no miraba. Con los dos pasos del port juntos,
/// los diez primeros pasos de las cuatro grabaciones piden lo mismo.
#[test]
fn recarga_del_principio() {
    let Some(mut d) = disco() else {
        return;
    };
    const PASOS: u32 = 10;
    for g in ["nivel_1_1", "nivel_4_1", "nivel_5_1", "nivel_7_1"] {
        let texto = std::fs::read_to_string(oraculo(&format!("{g}.presentacion"))).unwrap();
        let nativo: Vec<_> = presentacion::leer(&texto)
            .unwrap()
            .into_iter()
            .filter(|p| p.paso <= PASOS)
            .collect();
        let mut gr =
            sim::Grabacion::from_bytes(&std::fs::read(oraculo(&format!("{g}.opgrab"))).unwrap())
                .unwrap();
        gr.comandos.truncate(PASOS as usize);
        let port = presentacion::port(&mut d, &gr).unwrap();
        let inf = presentacion::comparar(&nativo, &port);
        // La recarga, en el paso 3 del nativo y en el 2 del port.
        let recarga = |s: &presentacion::SonidoP| {
            (s.banco, s.muestra, s.vol, s.tono) == (2, 1, 0x2_0000, 0x7FFF)
        };
        assert!(
            nativo
                .iter()
                .any(|p| p.paso == 3 && p.sonidos.iter().any(recarga)),
            "{g}: el nativo no recarga en el paso 3"
        );
        assert!(
            port[1].iter().any(recarga),
            "{g}: el port no recarga en el paso 2"
        );
        assert!(
            inf.primera.is_none(),
            "{g}: {}",
            inf.texto().lines().take(4).collect::<Vec<_>>().join(" | ")
        );
        eprintln!("{g}: {} pasos con los mismos sonidos", inf.iguales);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Vectores del nativo.

/// La carpeta de una grabación en `ORACULO_VECTORES`, si están la variable y la carpeta.
fn carpeta(grabacion: &str) -> Option<PathBuf> {
    let Some(raiz) = std::env::var_os("ORACULO_VECTORES") else {
        eprintln!("prueba saltada: falta ORACULO_VECTORES");
        return None;
    };
    let c = Path::new(&raiz).join(grabacion);
    c.is_dir().then_some(c)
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

/// Los campos `clave=valor` de una línea.
fn campos(l: &str) -> std::collections::HashMap<&str, &str> {
    l.split_whitespace()
        .skip(1)
        .filter_map(|c| c.split_once('='))
        .collect()
}

// ---------------------------------------------------------------------------------------------------------
// Explosion_Create, Explosion_Update e inl_DistAbs: cuánto daña y cuándo tiembla la cámara.

/// Cada explosión del nativo (`explosiones.txt`, de la traza y los vectores de `Explosion_Create` e `inl_DistAbs`):
/// la traza le quita la pieza de daño (`numParts = 0`) 9 pasos después de nacer, en su 9.ª actualización, y hace
/// temblar la cámara en la primera, la del paso siguiente, con `(3000 − d) >> 4` durante 10 pasos. El port crea la
/// explosión con `Mundo::estallar` (la de un proyectil, como todas las de las grabaciones salvo las de `SpawnEffect`,
/// que se miran solo para la ventana de daño: la del original es la misma, sale del fuego) y la avanza con
/// `Mundo::paso_proyectiles`; el jugador está en planta donde estaba el del nativo respecto de la explosión y lejos
/// en altura, para que no lo dañe. El temblor se compara en los pasos en los que el nativo no hiere al jugador
/// (`Player_OnDamage`, cuyo temblor manda sobre el de la explosión).
#[test]
fn explosion_dano_y_temblor() {
    use sim::fijo::{Angulo, Fx, Vec3Fx};
    let mut vistas = 0;
    let mut temblores = 0;
    for g in grabaciones() {
        let Ok(texto) = std::fs::read_to_string(carpeta(&g).unwrap().join("explosiones.txt"))
        else {
            continue;
        };
        let lineas: Vec<&str> = texto.lines().collect();
        let mut distancias: Vec<std::collections::HashMap<&str, &str>> = lineas
            .iter()
            .filter(|l| l.starts_with("distancia "))
            .map(|l| campos(l))
            .collect();
        // El temblor de la cámara al final de cada paso (las líneas dicen solo lo que cambia).
        let mut temblor: Vec<(u32, i32, i32)> = Vec::new();
        let (mut amp, mut pasos) = (0, 0);
        for l in lineas.iter().filter(|l| l.starts_with("temblor ")) {
            let c = campos(l);
            amp = c["amp"].parse().unwrap_or(amp);
            pasos = c["pasos"].parse().unwrap_or(pasos);
            temblor.push((c["paso"].parse().unwrap(), amp, pasos));
        }
        let temblor_en = |q: u32| {
            temblor
                .iter()
                .rev()
                .find(|t| t.0 <= q)
                .map_or((0, 0), |t| (t.1, t.2))
        };
        for l in lineas.iter().filter(|l| l.starts_with("explosion ")) {
            let c = campos(l);
            let s: u32 = c["paso"].parse().unwrap();
            let spread: i32 = c["spread"].parse().unwrap();
            let sin: u32 = c["sin_piezas"].parse().unwrap();
            let k = distancias
                .iter()
                .position(|d| d["paso"].parse::<u32>().unwrap() == s + 1)
                .unwrap_or_else(|| panic!("{g}: sin inl_DistAbs de la explosión del paso {s}"));
            let d = distancias.remove(k);
            let (dx, dz): (i32, i32) = (d["dx"].parse().unwrap(), d["dz"].parse().unwrap());
            let mut m = sim::Mundo::new(1);
            m.add_jugador(sim::Inicio {
                pos: Vec3Fx::new(Fx::ent(dx), Fx::ent(-20000), Fx::ent(dz)),
                guinada: Angulo(0),
                cabeceo: Angulo(0),
            });
            let esc = sim::Escenario::default();
            let mut con_pieza = 0;
            for q in s..s + 12 {
                m.paso = q;
                if q == s {
                    m.estallar(&esc, Vec3Fx::de_unidades([0, 0, 0]), spread, false);
                }
                m.paso_proyectiles(&esc);
                if m.explosiones[0].con_pieza() {
                    con_pieza += 1;
                }
                let j = &m.jugadores[0];
                let port = (i32::from(j.sacudida), i32::from(j.sacudida_pasos));
                if q == s {
                    assert_eq!(
                        port,
                        (0, 0),
                        "{g} paso {q}: el port tiembla al crear la explosión"
                    );
                } else if q == s + 1 && c["desde"] == "Projectile_Update" && d["herido"] == "0" {
                    assert_eq!(
                        port,
                        temblor_en(q),
                        "{g} paso {q}: temblor de la explosión del paso {s}"
                    );
                    temblores += 1;
                }
            }
            assert_eq!(
                con_pieza,
                sin - s,
                "{g}: pasos con pieza de daño de la explosión del paso {s}"
            );
            vistas += 1;
        }
    }
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!((vistas, temblores), (13, 9));
    }
}

// ---------------------------------------------------------------------------------------------------------
// Explosion_Create y Explosion_UpdateParts: las imágenes de fuego y de humo (app, `estallidos.rs`).

use app::estallidos::{Estallidos, Grupo, Imagen, clase};
use oraculo::vectores::{Llamada, Valor, Vectores};

/// Las llamadas de una función en la carpeta de una grabación (vacío si no hay archivo).
fn llamadas(g: &str, funcion: &str) -> Vec<Llamada> {
    let Some(c) = carpeta(g) else {
        return Vec::new();
    };
    if !c.join(format!("{funcion}.txt")).exists() {
        return Vec::new();
    }
    Vectores::de_carpeta(&c, funcion).unwrap().llamadas
}

/// La dirección de un puntero `ram:800XXXXX` (o de un nombre con `(ram:800XXXXX)`).
fn ram(t: &str) -> Option<u32> {
    let i = t.find("ram:")?;
    u32::from_str_radix(t[i + 4..].trim_end_matches(')').get(..8)?, 16).ok()
}

/// Un valor del nativo como palabra de 32 bits.
fn palabra(v: &Valor) -> u32 {
    v.numero().unwrap() as u32
}

/// La semilla de `rand()` antes y después de la llamada, si la cambió.
fn semilla(l: &Llamada) -> Option<(u32, u32)> {
    l.mem
        .iter()
        .find(|m| m.nombre.starts_with("g_CrtSavedRa+0x4"))
        .map(|m| (palabra(&m.antes), palabra(&m.despues)))
}

/// Un cambio de memoria por su nombre.
fn mem<'a>(l: &'a Llamada, nombre: &str) -> Option<&'a oraculo::vectores::Mem> {
    l.mem.iter().find(|m| m.nombre == nombre)
}

/// Lo que se compara de una imagen: el ángulo y el giro, en los 16 bits del `SprPart` (el port los lleva en 32).
fn comparable(i: &Imagen) -> Imagen {
    Imagen {
        angulo: i32::from(i.angulo as i16),
        giro: i32::from(i.giro as i16),
        ..i.clone()
    }
}

/// La imagen (`SprPart`, 0x3C bytes) de la memoria del nativo en `base`. La velocidad en planta es siempre 0
/// (`Explosion_Create` la pone a 0 y nada la cambia) y el port no la lleva: se comprueba aquí.
fn imagen_nativa(m: &std::collections::HashMap<u32, u32>, base: u32) -> Imagen {
    let w = |k: u32| *m.get(&(base + 4 * k)).unwrap_or(&0);
    assert_eq!(
        (w(12), w(14)),
        (0, 0),
        "velocidad en planta de la imagen en {base:08X}"
    );
    Imagen {
        pos: [w(9) as i32, w(10) as i32, w(11) as i32],
        vel_y: w(13) as i32,
        angulo: i32::from((w(2) >> 16) as i16),
        giro: i32::from(w(2) as u16 as i16),
        brillo: w(8) as i32,
        crece: w(4) as i32,
        maximo: w(6) as i32,
        queda: ((w(0) >> 16) & 0xFF) as i32,
        apaga: w(7) as i32,
        ancho: (w(3) & 0xFFFF) as i32,
        alto: (w(3) >> 16) as i32,
        espera: i32::from((w(1) >> 16) as i16),
        estado: (w(0) & 0xFF) as u8,
    }
}

/// Un grupo de una explosión del nativo (`SprGroup`): dónde está su primera imagen, cuántas tiene, su escala y su
/// gravedad (si la llamada las cambió: un objeto que reusa la memoria de otro no las cambia), si es el fuego y de qué
/// objeto es.
#[derive(Clone)]
struct GrupoNativo {
    base: u32,
    cuantas: usize,
    escala: Option<i32>,
    gravedad: Option<i32>,
    fuego: bool,
    obj: String,
}

/// Una llamada de las explosiones del nativo, con las imágenes de su grupo antes y después.
enum Suceso {
    /// `Explosion_Create`: dónde, la dispersión, la semilla, sus dos grupos y sus imágenes al acabar.
    Creada {
        l: Llamada,
        pos: [i32; 3],
        spread: i32,
        semilla: (u32, u32),
        grupos: [GrupoNativo; 2],
        imagenes: [Vec<Imagen>; 2],
    },
    /// `Explosion_UpdateParts`: su grupo y sus imágenes antes y después.
    Actualiza {
        l: Llamada,
        grupo: GrupoNativo,
        antes: Vec<Imagen>,
        despues: Vec<Imagen>,
    },
}

/// Las llamadas a `Explosion_Create` y `Explosion_UpdateParts` de una grabación, en orden, con la memoria de las
/// imágenes seguida de una a otra: la de cada llamada es la de antes con sus cambios (`mem`), y el valor de antes de
/// cada cambio tiene que ser el que se lleva. El bloque de una explosión es de `calloc` y una explosión nueva puede
/// caer donde estaba otra: lo que no cambia es lo que había (0 la primera vez).
fn explosiones_nativas(g: &str) -> Vec<Suceso> {
    let creadas = llamadas(g, "Explosion_Create");
    if creadas.is_empty() {
        return Vec::new();
    }
    let mut sucesos: Vec<(u32, u8, Llamada)> =
        creadas.into_iter().map(|l| (l.paso, 1, l)).collect();
    sucesos.extend(
        llamadas(g, "Explosion_UpdateParts")
            .into_iter()
            .map(|l| (l.paso, 0, l)),
    );
    // En un paso, las actualizaciones (`Obj_UpdateAll`) van antes que lo que crea un proyectil, que puede usar la
    // memoria de una explosión que se acaba de borrar.
    sucesos.sort_by_key(|s| (s.0, s.1));
    let mut memoria: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut grupos: std::collections::HashMap<u32, GrupoNativo> = std::collections::HashMap::new();
    let aplicar = |memoria: &mut std::collections::HashMap<u32, u32>,
                   l: &Llamada,
                   rango: std::ops::Range<u32>| {
        for m in &l.mem {
            if m.nombre.starts_with("ram:")
                && let Some(a) = ram(&m.nombre)
                && rango.contains(&a)
            {
                assert_eq!(
                    *memoria.get(&a).unwrap_or(&0),
                    palabra(&m.antes),
                    "{g} paso {}: la memoria en {a:08X} no es la que se lleva",
                    l.paso
                );
                memoria.insert(a, palabra(&m.despues));
            }
        }
    };
    let leer = |memoria: &std::collections::HashMap<u32, u32>, gr: &GrupoNativo| -> Vec<Imagen> {
        (0..gr.cuantas)
            .map(|i| imagen_nativa(memoria, gr.base + 0x3C * i as u32))
            .collect()
    };
    let mut out = Vec::new();
    for (paso, tipo, l) in sucesos {
        if tipo == 1 {
            let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap();
            let Some(Valor::Puntero(obj)) = l.vuelve.clone() else {
                panic!("{g} paso {paso}: Explosion_Create sin objeto");
            };
            let v = |c: &str| {
                l.antes
                    .get(&format!("vuelve.{c}"))
                    .unwrap_or_else(|| panic!("{g} paso {paso}: vuelve.{c}"))
            };
            let Valor::Puntero(ctl) = v("ctl") else {
                panic!("{g} paso {paso}: ctl");
            };
            // Las imágenes van tras el `ExplosionCtl` (0x64 bytes): las del fuego y luego las del humo.
            let base = ram(ctl).unwrap() + 0x64;
            let campo =
                |c: &str| mem(&l, &format!("{obj}.ctl.{c}")).map(|m| palabra(&m.despues) as i32);
            let (nf, nh) = (n("numFire") as usize, n("numSmoke") as usize);
            let grupo = |fuego: bool, base: u32, cuantas: usize| {
                let k = if fuego { "fire" } else { "smoke" };
                GrupoNativo {
                    base,
                    cuantas,
                    escala: campo(&format!("{k}.scale")),
                    gravedad: campo(&format!("{k}.gravity")),
                    fuego,
                    obj: obj.clone(),
                }
            };
            let gr = [
                grupo(true, base, nf),
                grupo(false, base + 0x3C * nf as u32, nh),
            ];
            // El bloque, de `calloc`, puede ser el de otra cosa que ya no está: lo que cambia trae lo que había y lo
            // que no se toma por 0 (si no lo fuera, las imágenes no casarían con las del port).
            let rango = base..base + 0x3C * (nf + nh) as u32;
            for a in rango.clone().step_by(4) {
                memoria.insert(a, 0);
            }
            for m in &l.mem {
                if m.nombre.starts_with("ram:")
                    && let Some(a) = ram(&m.nombre)
                    && rango.contains(&a)
                {
                    memoria.insert(a, palabra(&m.antes));
                }
            }
            aplicar(&mut memoria, &l, rango);
            let dir = ram(ctl).unwrap();
            grupos.insert(dir + 0xC, gr[0].clone());
            grupos.insert(dir + 0x38, gr[1].clone());
            let imagenes = [leer(&memoria, &gr[0]), leer(&memoria, &gr[1])];
            out.push(Suceso::Creada {
                pos: ["pos.x", "pos.y", "pos.z"].map(|c| v(c).numero().unwrap() as i32),
                spread: n("spread") as i32,
                semilla: semilla(&l).expect("Explosion_Create sin rand"),
                grupos: gr,
                imagenes,
                l,
            });
            continue;
        }
        let Some(Valor::Puntero(p)) = l.arg("grp").map(|a| &a.valor) else {
            panic!("{g} paso {paso}: sin grupo");
        };
        let grupo = grupos
            .get(&ram(p).unwrap())
            .cloned()
            .unwrap_or_else(|| panic!("{g} paso {paso}: grupo {p} sin Explosion_Create"));
        let antes = leer(&memoria, &grupo);
        aplicar(
            &mut memoria,
            &l,
            grupo.base..grupo.base + 0x3C * grupo.cuantas as u32,
        );
        let despues = leer(&memoria, &grupo);
        out.push(Suceso::Actualiza {
            l,
            grupo,
            antes,
            despues,
        });
    }
    out
}

/// `Explosion_Create`: con la semilla del nativo, `Estallidos::crear` (la de `Estallidos::paso`) deja las mismas
/// imágenes de fuego y de humo, con la escala y la gravedad de sus grupos, y gasta los mismos números (9 por fuego:
/// el retardo que suma `rand() >> 15`, siempre 0, también gasta el suyo). Y `clase` da los mismos fuegos, humos y
/// escala que los argumentos del nativo para la dispersión de cada caso.
#[test]
fn explosion_crear() {
    let mut vistas = 0;
    for g in grabaciones() {
        for s in explosiones_nativas(&g) {
            let Suceso::Creada {
                l,
                pos,
                spread,
                semilla,
                grupos,
                imagenes,
            } = s
            else {
                continue;
            };
            let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap();
            assert_eq!(
                clase(spread),
                (
                    n("numFire") as usize,
                    n("numSmoke") as usize,
                    n("scale") as i32
                ),
                "{g} paso {}: clase de la dispersión {spread}",
                l.paso
            );
            let mut e = Estallidos::new();
            e.sembrar(semilla.0);
            let x = e.crear(pos, spread);
            for (k, grupo) in [&x.fuego, &x.humo].into_iter().enumerate() {
                let gr = &grupos[k];
                assert_eq!(
                    grupo.imagenes.len(),
                    gr.cuantas,
                    "{g} paso {}: grupo {k}",
                    l.paso
                );
                if let Some(e) = gr.escala {
                    assert_eq!(grupo.escala, e, "{g} paso {}: escala del grupo {k}", l.paso);
                }
                if let Some(v) = gr.gravedad {
                    assert_eq!(
                        grupo.gravedad, v,
                        "{g} paso {}: gravedad del grupo {k}",
                        l.paso
                    );
                }
                assert_eq!(grupo.fuego, gr.fuego);
                for (i, im) in grupo.imagenes.iter().enumerate() {
                    assert_eq!(
                        comparable(im),
                        imagenes[k][i],
                        "{g} paso {}: grupo {k}, imagen {i}",
                        l.paso
                    );
                }
            }
            assert_eq!(e.semilla(), semilla.1, "{g} paso {}: semilla", l.paso);
            vistas += 1;
        }
    }
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!(vistas, 13);
    }
}

/// `Explosion_UpdateParts`: todas las llamadas de las grabaciones (1479). El grupo del port se hace de la memoria del
/// nativo antes de la llamada (la escala y la gravedad, las de su `Explosion_Create`); `Estallidos::avanzar` (el de
/// `Estallidos::paso`) lo avanza con la semilla del nativo y tiene que dejar las imágenes de después, gastar los
/// mismos números (o ninguno, si el nativo no llamó a `rand()`) y seguir vivo si el grupo sigue en `state` 1.
#[test]
fn explosion_actualizar_imagenes() {
    let mut vistas = 0;
    for g in grabaciones() {
        // La escala y la gravedad de cada grupo, de la explosión que lo creó.
        let mut datos: std::collections::HashMap<u32, (i32, i32)> =
            std::collections::HashMap::new();
        for s in explosiones_nativas(&g) {
            match s {
                Suceso::Creada { l, grupos, .. } => {
                    let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
                    // Sin cambio en la memoria (un objeto que reusa la de otro), las de `Explosion_Create`.
                    datos.insert(
                        grupos[0].base,
                        (
                            grupos[0].escala.unwrap_or(n("scale")),
                            grupos[0].gravedad.unwrap_or(-0x200),
                        ),
                    );
                    datos.insert(
                        grupos[1].base,
                        (
                            grupos[1].escala.unwrap_or(2 * n("scale")),
                            grupos[1].gravedad.unwrap_or(-0x2000),
                        ),
                    );
                }
                Suceso::Actualiza {
                    l,
                    grupo: gr,
                    antes,
                    despues,
                } => {
                    let (escala, gravedad) = datos[&gr.base];
                    let mut grupo = Grupo {
                        imagenes: antes,
                        escala,
                        gravedad,
                        fuego: gr.fuego,
                        vivo: true,
                    };
                    let mut e = Estallidos::new();
                    let s = semilla(&l).unwrap_or((0x1234_5678, 0x1234_5678));
                    e.sembrar(s.0);
                    e.avanzar(&mut grupo);
                    assert_eq!(e.semilla(), s.1, "{g} paso {}: semilla", l.paso);
                    for (i, im) in grupo.imagenes.iter().enumerate() {
                        assert_eq!(
                            comparable(im),
                            despues[i],
                            "{g} paso {}: imagen {i}",
                            l.paso
                        );
                    }
                    let campo = if gr.fuego { "fire" } else { "smoke" };
                    let estado = mem(&l, &format!("{}.ctl.{campo}.state", gr.obj))
                        .map(|m| palabra(&m.despues))
                        .or_else(|| l.antes.get("grp.state").map(palabra))
                        .unwrap();
                    assert_eq!(grupo.vivo, estado != 2, "{g} paso {}: vivo", l.paso);
                    vistas += 1;
                }
            }
        }
    }
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!(vistas, 1479);
    }
}

/// `Explosion_Update` (la luz) y `Burst_Spawn`/`Burst_Update` (las estelas), con `Estallidos::paso` desde el paso
/// en que nace cada explosión del nativo (con su semilla, de la que salen cuánto tarda en apagarse su fuego y así su
/// luz): en ese paso la luz es la de `Explosion_Create` (0x50, 0x28, 0xA, radio 0x96) y desde el siguiente crece
/// (`g_DynLight` de la traza, mientras la luz sea de esa explosión; cuando el nativo la suelta, el port no tiene
/// luz); las estelas salen en la primera actualización y se ven mientras el nativo tiene vivo su `Burst` (de
/// `Burst_Create` a su última `Burst_Update`), en los pasos sin otro `Burst` cerca.
#[test]
fn explosion_luz_y_estelas() {
    use sim::fijo::{Fx, Vec3Fx};
    let (mut luces, mut estelas) = (0, 0);
    for g in grabaciones() {
        let Ok(texto) = std::fs::read_to_string(carpeta(&g).unwrap().join("explosiones.txt"))
        else {
            continue;
        };
        // La luz al final de cada paso en que cambia.
        let luz: Vec<(u32, String, [u8; 3], i32)> = texto
            .lines()
            .filter(|l| l.starts_with("luz "))
            .map(|l| {
                let c = campos(l);
                let n = |k: &str| c[k].parse::<i32>().unwrap();
                (
                    n("paso") as u32,
                    c["dueno"].to_string(),
                    [n("r") as u8, n("g") as u8, n("b") as u8],
                    n("radio"),
                )
            })
            .collect();
        let luz_en = |q: u32| luz.iter().rev().find(|t| t.0 <= q).cloned().unwrap();
        // Los `Burst` vivos al final de cada paso: de su creación a su última actualización (la que lo borra).
        let creados: Vec<u32> = llamadas(&g, "Burst_Create")
            .iter()
            .map(|l| l.paso)
            .collect();
        let mut ultima: std::collections::BTreeMap<String, u32> = Default::default();
        for l in llamadas(&g, "Burst_Update") {
            if let Some(Valor::Puntero(o)) = l.arg("obj").map(|a| a.valor.clone()) {
                ultima.insert(o, l.paso);
            }
        }
        let vivos = |q: u32| {
            creados.iter().filter(|&&p| p <= q).count() as i32
                - ultima.values().filter(|&&p| p <= q).count() as i32
        };
        for s in explosiones_nativas(&g) {
            let Suceso::Creada {
                l,
                pos,
                spread,
                semilla,
                ..
            } = s
            else {
                continue;
            };
            let paso = l.paso;
            let Some(Valor::Puntero(obj)) = l.vuelve.clone() else {
                unreachable!()
            };
            let normal = ["vx", "vy", "vz"].map(|k| {
                l.antes
                    .get(&format!("vuelve.hitNormal.{k}"))
                    .and_then(|v| v.numero())
                    .unwrap() as i32
            });
            let mut e = Estallidos::new();
            e.sembrar(semilla.0);
            let m = sim::Mundo::new(1);
            let nueva = sim::proyectil::Estallido {
                pos: Vec3Fx::new(Fx(pos[0]), Fx(pos[1]), Fx(pos[2])),
                dispersion: spread,
                normal,
            };
            let solo = !creados
                .iter()
                .any(|&p| p + 4 > paso && p < paso + 7 && p != paso + 1);
            let mut con_luz = true;
            for q in paso..paso + 60 {
                if q == paso {
                    e.paso(std::slice::from_ref(&nueva), &[]);
                } else {
                    e.paso(&[], &[]);
                }
                let (_, dueno, color, radio) = luz_en(q);
                if con_luz && dueno == obj {
                    let l = e.luz(&m).unwrap_or_else(|| panic!("{g} paso {q}: sin luz"));
                    assert_eq!(
                        (l.color, l.radio2),
                        (color, (radio * radio) as f32),
                        "{g} paso {q}: luz de la explosión del paso {paso}"
                    );
                    luces += 1;
                } else if con_luz {
                    if dueno == "0" {
                        assert!(e.luz(&m).is_none(), "{g} paso {q}: el nativo suelta la luz");
                    }
                    con_luz = false;
                }
                if solo && q < paso + 7 {
                    assert_eq!(
                        e.estelas().count() as i32,
                        10 * vivos(q),
                        "{g} paso {q}: estelas de la explosión del paso {paso}"
                    );
                    estelas += 1;
                }
            }
        }
    }
    eprintln!("explosion_luz_y_estelas: {luces} pasos de luz, {estelas} de estelas");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(luces > 200 && estelas > 50, "{luces} {estelas}");
    }
}
