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

/// `PlaySfx0`: su única llamada en las grabaciones es el sonido de entrada de 9_4 (`InitNewLife`), en el paso 0, que
/// el comparador P no ve (la presentación empieza en el paso 1). Con el mundo que hace el port para nivel_9_4, el
/// sonido que pide `sonar_entrada` lleva los argumentos de la llamada del nativo y suena desde el jugador.
#[test]
fn play_sfx0() {
    let Some(mut d) = disco() else {
        return;
    };
    let Some(l) = llamadas("nivel_9_4", "PlaySfx0").into_iter().next() else {
        return;
    };
    let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
    let gr =
        sim::Grabacion::from_bytes(&std::fs::read(oraculo("nivel_9_4.opgrab")).unwrap()).unwrap();
    let o = &gr.arranque.partida;
    let nivel = game::nivel::cargar_con(&mut d, &gr.arranque.nivel, o).unwrap();
    let mundo = game::partida::crear(&nivel, &gr.arranque);
    assert_eq!(l.paso, 0);
    let jugador = mundo.jugadores[0].entidad;
    let pedidos: Vec<_> = mundo
        .sonidos
        .iter()
        .map(|s| {
            (
                s.banco as i32,
                s.muestra as i32,
                s.emisor == Some(jugador),
                s.volumen,
                s.volumen_azar,
                s.tono,
                s.tono_azar,
                s.bucle as i32,
                s.alcance as i32,
                s.banderas as i32,
            )
        })
        .collect();
    let nativo = (
        n("bank"),
        n("snd"),
        true,
        n("vol"),
        n("volRand"),
        n("pitch"),
        n("pitchRand"),
        n("loop"),
        n("range"),
        n("flags"),
    );
    assert_eq!(pedidos, vec![nativo], "los sonidos del mundo recién hecho");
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
        assert_eq!((vistas, temblores), (14, 9));
    }
}

// ---------------------------------------------------------------------------------------------------------
// Explosion_Create y Explosion_UpdateParts: las imágenes de fuego y de humo (app, `estallidos.rs`).

use app::estallidos::{Estallidos, Grupo, Imagen, clase, largo_estelas};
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
/// escala que los argumentos del nativo para la dispersión de cada caso, y `largo_estelas` (la de `Estallidos::paso`)
/// el `var0`. Las grabaciones solo traen las dispersiones 0x3C, 0x55 y 0x82 (`var0` 0x1000); las de 0x320 y 0xF son
/// las de `Entity_SpawnEffect` (event.c:157, 166), que no sale en ninguna.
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
            // El largo de las estelas (`var0`, el que lee `Burst_Spawn` con `Obj_GetVar(0, obj)`, explosion.c:219).
            assert_eq!(
                largo_estelas(spread),
                n("var0") as i32,
                "{g} paso {}: largo de las estelas de la dispersión {spread}",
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
        assert_eq!(vistas, 14);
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
        assert_eq!(vistas, 1594);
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
                    e.paso(std::slice::from_ref(&nueva), &[], false);
                } else {
                    e.paso(&[], &[], false);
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

// ---------------------------------------------------------------------------------------------------------
// inl_DistAbs e inl_SetHitNormal.

/// `inl_DistAbs` es `sim::proyectil::distancia_aprox` (la que usa `Mundo::sacudir_cerca`): el eje mayor más un cuarto
/// de los otros dos, con el vector de 16 bits del nativo.
#[test]
fn inl_dist_abs() {
    let mut vistas = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "inl_DistAbs") {
            let b = &l.bytes["d"];
            let v: [i32; 3] =
                std::array::from_fn(|k| i32::from(i16::from_le_bytes([b[2 * k], b[2 * k + 1]])));
            let vuelve = l.vuelve.as_ref().and_then(|v| v.numero()).unwrap() as i32;
            assert_eq!(
                sim::proyectil::distancia_aprox(v),
                vuelve,
                "{g} paso {}: {v:?}",
                l.paso
            );
            vistas += 1;
        }
    }
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!(vistas, 14);
    }
}

/// `inl_SetHitNormal` es `sim::proyectil::normal_hacia` (la normal del estallido de la explosión): con el ángulo del
/// nativo, la misma normal de 0x28.
#[test]
fn inl_set_hit_normal() {
    let mut vistas = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "inl_SetHitNormal") {
            let ang = l.arg("ang").unwrap().valor.numero().unwrap() as i32;
            let c = l.campos_despues("obj");
            let nat =
                ["hitNormal.vx", "hitNormal.vy", "hitNormal.vz"].map(|k| c.get(k).unwrap() as i32);
            assert_eq!(
                sim::proyectil::normal_hacia(ang),
                nat,
                "{g} paso {}: ángulo {ang}",
                l.paso
            );
            vistas += 1;
        }
    }
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!(vistas, 13);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Sonido.

/// `SoundBank_TonePitch`: el tono de cada onda de cada banco que carga el nivel (`Sound_LoadBank`, 256 por banco) es
/// el de `Vab::tone_pitch` (el que usa `Sonidos::nivel`) con el banco que el port lee del disco y la tabla de notas
/// del nivel. Los bancos del disco no traen programas (`ps` 0): el original da siempre 0x800 y el port también.
#[test]
fn sound_bank_tone_pitch() {
    let Some(mut d) = disco() else {
        return;
    };
    let mut vistas = 0;
    let mut niveles = std::collections::HashMap::new();
    for g in grabaciones() {
        let bancos = llamadas(&g, "Sound_LoadBank");
        if bancos.is_empty() {
            continue;
        }
        let gr =
            sim::Grabacion::from_bytes(&std::fs::read(oraculo(&format!("{g}.opgrab"))).unwrap())
                .unwrap();
        let id = gr.arranque.nivel.clone();
        let nivel = niveles
            .entry(id.clone())
            .or_insert_with(|| game::nivel::cargar(&mut d, &id).expect("cargar el nivel"));
        // La dirección de cada VAB cargado, con su banco.
        let banco: std::collections::HashMap<String, usize> = bancos
            .iter()
            .map(|l| {
                let Valor::Puntero(p) = &l.arg("vabv").unwrap().valor else {
                    panic!("vabv")
                };
                (
                    p.clone(),
                    l.arg("k").unwrap().valor.numero().unwrap() as usize,
                )
            })
            .collect();
        // Los mismos bancos: los que el nativo no carga (el 3 en LEVEL2P) están vacíos en el port.
        for (k, b) in nivel.bancos.iter().enumerate() {
            assert_eq!(
                banco.values().any(|&n| n == k),
                !b.vags.is_empty(),
                "{g}: banco {k} del nivel {id}"
            );
        }
        for l in llamadas(&g, "SoundBank_TonePitch") {
            let Valor::Puntero(p) = &l.arg("base").unwrap().valor else {
                panic!("base")
            };
            let k = banco[p];
            let vag = l.arg("vag").unwrap().valor.numero().unwrap() as usize;
            let vuelve = l.vuelve.as_ref().and_then(|v| v.numero()).unwrap() as u16;
            assert_eq!(
                nivel.bancos[k].tone_pitch(vag, &nivel.tablas.vab_pitch),
                vuelve,
                "{g}: banco {k}, onda {vag}"
            );
            vistas += 1;
        }
    }
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!(vistas, 36352);
    }
}

/// `Sound_DistVolume` es `app::volumen_distancia` (la de `volumen_3d`): con la distancia y la curva del nativo, el
/// mismo volumen (con el volumen de efectos de las opciones por defecto, el del nativo).
#[test]
fn sound_dist_volume() {
    let mut vistas = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "Sound_DistVolume") {
            let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
            let vuelve = l.vuelve.as_ref().and_then(|v| v.numero()).unwrap() as i32;
            assert_eq!(
                app::volumen_distancia(n("dist"), n("range") as u8),
                vuelve,
                "{g} paso {}: distancia {}, curva {}",
                l.paso,
                n("dist"),
                n("range")
            );
            vistas += 1;
        }
    }
    eprintln!("sound_dist_volume: {vistas} llamadas");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistas > 10_000);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Debris_Create, Debris_UpdateParts y Debris_Update: los restos (app, `estallidos.rs`).

use app::estallidos::{GrupoRestos, Trozo, avanzar_restos};

/// Un paso atrás del `rand()` del original (la LCG de la PS1): la semilla de antes de sacar un número.
fn semilla_anterior(s: u32) -> u32 {
    // El inverso de 0x41C64E6D módulo 2^32.
    let mut inv: u32 = 1;
    for _ in 0..5 {
        inv = inv.wrapping_mul(2u32.wrapping_sub(0x41C6_4E6Du32.wrapping_mul(inv)));
    }
    s.wrapping_sub(12345).wrapping_mul(inv)
}

/// La clase de restos del port para los argumentos de `Debris_Create` de cada caso, y los números que saca quien la
/// llama antes (el de trozos y, con las esquirlas, el de nubes).
fn clase_restos(l: &Llamada) -> (sim::proyectil::Restos, u32) {
    use sim::proyectil::Restos;
    let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
    match (n("spread"), n("col"), n("smoke")) {
        (5, 0x50, 0) => (Restos::Explosion { escala: n("scale") }, 1),
        (1, 0xF, 1) => (Restos::Esquirlas, 2),
        (5, 0xF, 0) => (Restos::Trozos, 1),
        c => panic!("paso {}: restos sin clase {c:?}", l.paso),
    }
}

/// Las 13 palabras de un trozo (`DebrisPart`, 0x34 bytes) como las deja el original, con la máscara de lo que se
/// compara (sin los rellenos `pad22`, `pad2A` y `pad2F`).
fn palabras_trozo(t: &Trozo, giro: [i32; 3]) -> [(u32, u32); 13] {
    let h = |a: i32, b: i32| (a as u32 & 0xFFFF) | ((b as u32 & 0xFFFF) << 16);
    let flags = if t.muerto { 2 } else { 1 };
    let w0 = flags
        | ((t.espera as u32 & 0xFF) << 8)
        | ((t.vida as u32 & 0xFF) << 16)
        | (u32::from(t.tri) << 24);
    let g = u32::from(t.gris);
    let completa = u32::MAX;
    [
        (w0, completa),
        (t.pos[0] as u32, completa),
        (t.pos[1] as u32, completa),
        (t.pos[2] as u32, completa),
        (t.vel[0] as u32, completa),
        (t.vel[1] as u32, completa),
        (t.vel[2] as u32, completa),
        (h(t.ang[0], t.ang[1]), completa),
        (h(t.ang[2], 0), 0xFFFF),
        (h(giro[0], giro[1]), completa),
        (h(giro[2], 0), 0xFFFF),
        (g | (g << 8) | (g << 16), 0xFF_FFFF),
        (h(t.ancho, t.alto), completa),
    ]
}

/// Compara las palabras del grupo `gr` con las de la memoria del nativo desde `base` que el nativo ha escrito en la
/// llamada (las demás no están en el vector); devuelve cuántas ha comparado.
fn comparar_grupo(
    memoria: &std::collections::HashMap<u32, u32>,
    base: u32,
    gr: &GrupoRestos,
    que: &str,
) -> usize {
    let mut vistas = 0;
    for (i, t) in gr.trozos.iter().enumerate() {
        for (k, (v, m)) in palabras_trozo(t, gr.giro).into_iter().enumerate() {
            let a = base + 0x34 * i as u32 + 4 * k as u32;
            if let Some(&n) = memoria.get(&a) {
                assert_eq!(v & m, n & m, "{que}, trozo {i}, palabra {k}: {t:?}");
                vistas += 1;
            }
        }
    }
    vistas
}

/// Los grupos de restos que crea el port en cada `Debris_Create` del nativo de la grabación `g`, comprobados contra
/// él: (paso, dirección de sus partículas en el nativo, grupo); y las llamadas, las que no crean y las palabras
/// comparadas.
type Creados = Vec<(u32, u32, GrupoRestos)>;

/// Los restos que crea cada `Debris_Create` del nativo: paso, objeto, semilla (la de antes de los números de quien
/// llama), clase y posición.
type Objetos = Vec<(u32, String, u32, sim::proyectil::Restos, [i32; 3])>;

fn restos_creados(g: &str) -> (Creados, Objetos, usize, usize, usize) {
    let (mut vistas, mut rechazadas, mut palabras, mut ambiguas) = (0, 0, 0, 0);
    let mut creados = Creados::new();
    let mut objetos = Objetos::new();
    {
        let dos = g.contains("level2p");
        // El bloque de cada objeto de restos, del `*obj.ctl` que lee `Debris_Update`.
        let actualizaciones: Vec<(u32, String, u32)> = llamadas(g, "Debris_Update")
            .iter()
            .filter_map(|l| {
                match (
                    l.arg("obj").map(|a| a.valor.clone()),
                    l.antes.get("obj.ctl"),
                ) {
                    (Some(Valor::Puntero(o)), Some(Valor::Puntero(c))) => {
                        Some((l.paso, o, ram(c).unwrap()))
                    }
                    _ => None,
                }
            })
            .collect();
        // Los cambios de `g_NumDebris` (los restos vivos) en las creaciones y los borrados: paso → valores después.
        let creaciones = llamadas(g, "Debris_Create");
        let mut cuenta: std::collections::BTreeMap<u32, Vec<usize>> = Default::default();
        for l in llamadas(g, "Debris_Update").iter().chain(&creaciones) {
            if let Some(m) = mem(l, "g_NumDebris (ram:8009A064)") {
                cuenta
                    .entry(l.paso)
                    .or_default()
                    .push(palabra(&m.despues) as usize);
            }
        }
        for l in creaciones {
            let (clase, antes) = clase_restos(&l);
            let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
            // Sin crear, `Debris_Create` no saca números: la semilla de después de los de quien llama es cualquiera.
            let (s0, s1) = semilla(&l).unwrap_or((0x1234_5678, 0x1234_5678));
            let mut s = s0;
            for _ in 0..antes {
                s = semilla_anterior(s);
            }
            let creada = l.vuelve.as_ref().and_then(|v| v.numero()) != Some(0);
            // Sin crear, la cuenta no cambia: la del último cambio de un paso anterior, si en su paso no cambia.
            let vivos = match mem(&l, "g_NumDebris (ram:8009A064)") {
                Some(m) => palabra(&m.antes) as usize,
                None if !dos => 0,
                None if cuenta.contains_key(&l.paso) => {
                    ambiguas += 1;
                    continue;
                }
                None => cuenta
                    .range(..l.paso)
                    .next_back()
                    .and_then(|(_, v)| v.last().copied())
                    .unwrap_or(0),
            };
            let mut e = Estallidos::new();
            if dos {
                let pos = sim::fijo::Vec3Fx::de_unidades([0, 0, 0]);
                e.paso(
                    &[],
                    &vec![(pos, sim::proyectil::Restos::Trozos); vivos],
                    false,
                );
            }
            // El objeto, por lo que la llamada le escribe en su bloque; su bloque, por su `ctl` (que no se escribe si
            // el objeto reutiliza el sitio de otros restos con el mismo bloque: entonces, el de entonces).
            let obj = l.mem.iter().find_map(|m| {
                let (o, resto) = m.nombre.split_once('.')?;
                (o.starts_with("obj[") && (resto == "ctl" || resto.starts_with("ctl.")))
                    .then(|| o.to_string())
            });
            let pos = ["at.x", "at.y", "at.z"].map(|c| l.antes[c].numero().unwrap() as i32);
            e.sembrar(s);
            let r = e.crear_restos(pos, clase, dos);
            assert_eq!(
                r.is_some(),
                creada,
                "{g} paso {}: crea con {vivos} vivos",
                l.paso
            );
            let Some(r) = r else {
                assert_eq!(e.semilla(), s0, "{g} paso {}: semilla sin crear", l.paso);
                rechazadas += 1;
                vistas += 1;
                continue;
            };
            assert_eq!(e.semilla(), s1, "{g} paso {}: semilla", l.paso);
            let o = obj.unwrap();
            objetos.push((l.paso, o.clone(), s, clase, pos));
            let bloque = match mem(&l, &format!("{o}.ctl")).map(|m| m.despues.clone()) {
                Some(Valor::Puntero(c)) => ram(&c).unwrap(),
                _ => {
                    actualizaciones
                        .iter()
                        .find(|(p, ob, _)| *p > l.paso && *ob == o)
                        .unwrap_or_else(|| panic!("{g} paso {}: bloque de {o}", l.paso))
                        .2
                }
            };
            let base = bloque + 0x64;
            let (nt, nh) = (
                n("count") as usize,
                if n("smoke") != 0 {
                    n("numSmoke") as usize
                } else {
                    0
                },
            );
            let rango = base..base + 0x34 * (nt + nh) as u32;
            let mut memoria = std::collections::HashMap::new();
            for m in &l.mem {
                if m.nombre.starts_with("ram:")
                    && let Some(a) = ram(&m.nombre)
                    && rango.contains(&a)
                {
                    memoria.insert(a, palabra(&m.despues));
                }
            }
            let campo =
                |c: &str| mem(&l, &format!("{o}.ctl.{c}")).map(|m| palabra(&m.despues) as i32);
            let grupos: Vec<(&GrupoRestos, u32, usize, &str)> =
                std::iter::once((&r.trozos, base, nt, "chunks"))
                    .chain(
                        r.humo
                            .as_ref()
                            .map(|h| (h, base + 0x34 * nt as u32, nh, "smoke")),
                    )
                    .collect();
            assert_eq!(r.humo.is_some(), nh > 0, "{g} paso {}: humo", l.paso);
            for (gr, b, cuantos, nombre) in grupos {
                assert_eq!(gr.trozos.len(), cuantos, "{g} paso {}: {nombre}", l.paso);
                for (c, v) in [
                    ("scale", gr.escala),
                    ("drag", gr.roce),
                    ("gravity", gr.gravedad),
                    ("maxFall", gr.caida_max),
                ] {
                    if let Some(x) = campo(&format!("{nombre}.{c}")) {
                        assert_eq!(v, x, "{g} paso {}: {nombre}.{c}", l.paso);
                    }
                }
                palabras +=
                    comparar_grupo(&memoria, b, gr, &format!("{g} paso {}: {nombre}", l.paso));
                creados.push((l.paso, b, gr.clone()));
            }
            vistas += 1;
        }
    }
    if ambiguas > 0 {
        eprintln!(
            "{g}: {ambiguas} sin crear en un paso en que cambia la cuenta de restos: no se comparan"
        );
    }
    (creados, objetos, vistas, rechazadas, palabras)
}

/// `Debris_Create`: con la semilla del nativo de antes de que quien llama saque el número de trozos (y de nubes),
/// `Estallidos::crear_restos` (la de `Estallidos::paso`) da los mismos trozos y nubes, con lo de sus grupos, y deja
/// la semilla del nativo. Con dos jugadores y los restos vivos del nativo (`g_NumDebris`; 5 si no crea), crea o no
/// como el nativo y, si no, gasta solo los números de quien llama.
#[test]
fn debris_crear() {
    let (mut vistas, mut rechazadas, mut palabras) = (0, 0, 0);
    for g in grabaciones() {
        let (_, _, v, r, p) = restos_creados(&g);
        (vistas, rechazadas, palabras) = (vistas + v, rechazadas + r, palabras + p);
    }
    eprintln!("debris_crear: {vistas} llamadas, {rechazadas} sin crear, {palabras} palabras");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!((vistas, rechazadas), (418, 34));
    }
}

/// `Debris_UpdateParts`: cada grupo de restos, desde como lo crea el port (comprobado en [`debris_crear`]), avanza con
/// `avanzar_restos` (la de `Estallidos::paso`) y deja en la memoria las mismas palabras que el nativo en cada llamada.
/// Antes de cada una, las palabras que el nativo cambia valían lo que el grupo del port, y el grupo sigue vivo o
/// acaba (`state` 2) como él.
#[test]
fn debris_actualizar() {
    let (mut vistas, mut palabras) = (0, 0);
    for g in grabaciones() {
        let (creados, _, _, _, _) = restos_creados(&g);
        // Las llamadas del paso van antes que las creaciones del mismo paso (`Obj_UpdateAll` y luego
        // `Obj_CollideAll`; los que crea un suceso se meten detrás de la cámara, que ya ha pasado).
        let mut sucesos: Vec<(u32, u8, usize)> = creados
            .iter()
            .enumerate()
            .map(|(i, c)| (c.0, 1, i))
            .collect();
        let act = llamadas(&g, "Debris_UpdateParts");
        sucesos.extend(act.iter().enumerate().map(|(i, l)| (l.paso, 0, i)));
        sucesos.sort();
        let mut vivos: std::collections::HashMap<u32, GrupoRestos> =
            std::collections::HashMap::new();
        for (_, clase, i) in sucesos {
            if clase == 1 {
                vivos.insert(creados[i].1, creados[i].2.clone());
                continue;
            }
            let l = &act[i];
            let Some(Valor::Puntero(p)) = l.antes.get("debris.parts") else {
                panic!("{g} paso {}: sin partículas", l.paso);
            };
            let base = ram(p).unwrap();
            let gr = vivos
                .get_mut(&base)
                .unwrap_or_else(|| panic!("{g} paso {}: grupo {base:X} sin crear", l.paso));
            let que = format!("{g} paso {}: grupo {base:X}", l.paso);
            assert!(gr.vivo, "{que}: el nativo lo avanza acabado");
            let rango = base..base + 0x34 * gr.trozos.len() as u32;
            let (mut antes, mut despues) = (
                std::collections::HashMap::new(),
                std::collections::HashMap::new(),
            );
            for m in &l.mem {
                if m.nombre.starts_with("ram:")
                    && let Some(a) = ram(&m.nombre)
                    && rango.contains(&a)
                {
                    antes.insert(a, palabra(&m.antes));
                    despues.insert(a, palabra(&m.despues));
                }
            }
            palabras += comparar_grupo(&antes, base, gr, &format!("{que}, antes"));
            avanzar_restos(gr);
            palabras += comparar_grupo(&despues, base, gr, &format!("{que}, después"));
            let estado = l
                .antes
                .get("debris.state")
                .and_then(|v| v.numero())
                .unwrap();
            assert_eq!(estado, 1, "{que}: estado");
            // El estado de después: 2 si el nativo lo cambia en esta llamada.
            let acaba = l.despues.get("debris.state").and_then(|v| v.numero()) == Some(2);
            assert_eq!(!gr.vivo, acaba, "{que}: acaba");
            vistas += 1;
        }
    }
    eprintln!("debris_actualizar: {vistas} llamadas, {palabras} palabras");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistas > 20_000, "{vistas}");
    }
}

/// Los restos avanzan por primera vez en el paso siguiente al de crearlos (`Debris_Create` los mete en la lista de
/// objetos detrás de la cámara, ya pasada, o en `Obj_CollideAll`, después de `Obj_UpdateAll`): en el nativo, la primera
/// `Debris_UpdateParts` de cada grupo es la del paso siguiente al de su `Debris_Create`, y en `Estallidos::paso` los
/// que llegan quedan como los crea `crear_restos`, sin avanzar.
#[test]
fn debris_empiezan_el_paso_siguiente() {
    let mut vistos = 0;
    for g in grabaciones() {
        let (creados, _, _, _, _) = restos_creados(&g);
        let act = llamadas(&g, "Debris_UpdateParts");
        for (paso, base, _) in &creados {
            let primera = act
                .iter()
                .filter(|l| l.paso > *paso)
                .find(|l| matches!(l.antes.get("debris.parts"), Some(Valor::Puntero(p)) if ram(p) == Some(*base)))
                .map(|l| l.paso);
            // Los que el fin de la grabación corta antes de avanzar no dicen nada.
            let Some(primera) = primera else { continue };
            assert_eq!(primera, paso + 1, "{g} paso {paso}: grupo {base:X}");
            vistos += 1;
        }
    }
    // En el port: los que llegan en un paso están como los crea `crear_restos` (con la misma semilla) y avanzan en el
    // siguiente.
    use sim::proyectil::Restos;
    for clase in [
        Restos::Esquirlas,
        Restos::Trozos,
        Restos::Explosion { escala: 0x1_7FFF },
    ] {
        let (mut e, mut f) = (Estallidos::new(), Estallidos::new());
        let pos = sim::fijo::Vec3Fx::de_unidades([1, 2, 3]);
        e.sembrar(1);
        f.sembrar(1);
        e.paso(&[], &[(pos, clase)], false);
        let mut creado = f
            .crear_restos([pos.x.0, pos.y.0, pos.z.0], clase, false)
            .unwrap();
        assert_eq!(e.restos()[0].trozos, creado.trozos, "{clase:?}");
        e.paso(&[], &[], false);
        avanzar_restos(&mut creado.trozos);
        assert_eq!(
            e.restos()[0].trozos,
            creado.trozos,
            "{clase:?}, al paso siguiente"
        );
    }
    eprintln!("debris_empiezan_el_paso_siguiente: {vistos} grupos");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistos > 500, "{vistos}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Smoke_Init, Smoke_SetPos y Smoke_Update: la estela del cohete (sim, `proyectil::Humo`). Solo los corre el cohete:
// la grabación cohete_7_1 (fuera del repo, `oraculo_moh\t7\cohete_7_1.opgrab`) dispara los dos del bazuca de 7_1.

use sim::proyectil::{BOCANADAS, Bocanada, Humo};

/// El emisor del port con los campos de un `SmokeEmitter` del nativo (`smoke.*` de `c`).
fn humo_nativo(c: &oraculo::vectores::Campos) -> (Humo, [i32; 3]) {
    use sim::fijo::{Fx, Vec3Fx};
    let n = |k: &str| c.get(k).unwrap_or_else(|e| panic!("{k}: {e}")) as i32;
    let mut h = Humo::nuevo(Vec3Fx::CERO);
    h.vel = [n("vel.x"), n("vel.y"), n("vel.z")];
    h.quedan = n("remaining");
    h.espera = n("emitTimer") as i16;
    for (i, b) in h.bocanadas.iter_mut().enumerate() {
        let p = |k: &str| n(&format!("puffs[{i}].{k}"));
        *b = Bocanada {
            pos: Vec3Fx::new(Fx(p("pos.x")), Fx(p("pos.y")), Fx(p("pos.z"))),
            vel: [p("vel.x"), p("vel.y"), p("vel.z")],
            vida: p("life") as i16,
            viva: p("flags") & 1 != 0,
        };
    }
    (h, [n("pos.x"), n("pos.y"), n("pos.z")])
}

/// Lo que se compara de un emisor: lo de las bocanadas libres (que el original deja como estaba) no cuenta.
fn humo_comparable(h: &Humo) -> (Vec<(usize, Bocanada)>, [i32; 3], i32, i16) {
    (
        h.bocanadas
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, b)| b.viva)
            .collect(),
        h.vel,
        h.quedan,
        h.espera,
    )
}

/// `Smoke_Init` (`Rocket_Create`): `Humo::nuevo` con la velocidad del cohete da la velocidad de salida del nativo
/// (`vel.y` 0x19 más arriba, en 16 bits), las 100 bocanadas por soltar, la espera a 0 y ninguna viva. Los demás
/// argumentos del nativo son los que el port lleva fijos en `Humo::paso` (la prueba de `Smoke_Update` los usa).
#[test]
fn smoke_init() {
    use sim::fijo::{Fx, Vec3Fx};
    let mut vistas = 0;
    for g in grabaciones() {
        for l in llamadas(&g, "Smoke_Init") {
            let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
            // La velocidad del cohete que da esos argumentos (`vel >> 16`).
            let vel = Vec3Fx::new(
                Fx(n("velX") << 16),
                Fx((n("velY") + 0x19) << 16),
                Fx(n("velZ") << 16),
            );
            let h = Humo::nuevo(vel);
            assert_eq!(
                h.vel,
                [n("velX"), n("velY"), n("velZ")],
                "{g} paso {}",
                l.paso
            );
            assert_eq!(h.quedan, n("remaining"), "{g} paso {}", l.paso);
            assert_eq!(h.espera, 0);
            assert!(h.bocanadas.iter().all(|b| !b.viva));
            assert_eq!(h.bocanadas.len(), BOCANADAS);
            // Los fijos del port: 2 (`SMOKE_PER_PUFF`), cada 1 paso, 3 más 3 al azar, dispersión 5, azar de la
            // velocidad (0xC, 0x14, 0xC), rapidez 5 más 0x19, vida 6 más 8, subida −0x2000, freno 0x50000, tope 0x230000.
            let fijos = [
                ("flags", 2),
                ("emitDelay", 1),
                ("emitDelayRand", 0),
                ("burstCount", 3),
                ("burstCountRand", 3),
                ("velRandX", 0xC),
                ("velRandY", 0x14),
                ("velRandZ", 0xC),
                ("spreadX", 5),
                ("spreadY", 5),
                ("spreadZ", 5),
                ("speed", 5 << 16),
                ("speedRand", 0x19 << 16),
                ("life", 6),
                ("lifeRand", 8),
                ("accelX", 0),
                ("accelY", -0x2000),
                ("accelZ", 0),
                ("drag", 0x5_0000),
                ("maxSpeed", 0x23_0000),
                ("puffExtraRand", 0),
            ];
            for (a, v) in fijos {
                assert_eq!(n(a), v, "{g} paso {}: {a}", l.paso);
            }
            vistas += 1;
        }
    }
    eprintln!("smoke_init: {vistas} llamadas");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!(vistas, 2);
    }
}

/// `Smoke_SetPos` y `Smoke_Update` (`Projectile_Update`): con el emisor del nativo antes de `Smoke_Update` (las
/// bocanadas, la velocidad de salida, las que quedan y la espera) y su semilla, `Humo::paso` desde la posición que
/// le ha dado `Smoke_SetPos` en el mismo paso deja las mismas bocanadas vivas (posición, velocidad, vida), las que
/// quedan, la espera, la semilla y lo que devuelve.
#[test]
fn smoke_update() {
    let (mut vistas, mut con_azar) = (0, 0);
    for g in grabaciones() {
        let pos_de: std::collections::HashMap<(u32, String), [i32; 3]> =
            llamadas(&g, "Smoke_SetPos")
                .iter()
                .map(|l| {
                    let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
                    let Some(Valor::Puntero(s)) = l.arg("smoke").map(|a| a.valor.clone()) else {
                        panic!("Smoke_SetPos sin emisor")
                    };
                    ((l.paso, s), [n("posX"), n("posY"), n("posZ")])
                })
                .collect();
        for l in llamadas(&g, "Smoke_Update") {
            let Some(Valor::Puntero(s)) = l.arg("smoke").map(|a| a.valor.clone()) else {
                panic!("Smoke_Update sin emisor")
            };
            let (mut h, pos) = humo_nativo(&l.campos_antes("smoke"));
            // La posición es la que acaba de poner `Smoke_SetPos`.
            assert_eq!(
                Some(&pos),
                pos_de.get(&(l.paso, s)),
                "{g} paso {}: Smoke_SetPos",
                l.paso
            );
            let (s0, s1) = semilla(&l).unwrap_or((0x1234_5678, 0x1234_5678));
            let mut r = sim::rand::Rand::new(s0);
            let p = sim::fijo::Vec3Fx::new(
                sim::fijo::Fx(pos[0]),
                sim::fijo::Fx(pos[1]),
                sim::fijo::Fx(pos[2]),
            );
            let sigue = h.paso(p, &mut r);
            let que = format!("{g} paso {}", l.paso);
            assert_eq!(r.estado(), s1, "{que}: semilla");
            assert_eq!(
                i64::from(sigue),
                l.vuelve.as_ref().and_then(|v| v.numero()).unwrap(),
                "{que}: vuelve"
            );
            let (nat, _) = humo_nativo(&l.campos_despues("smoke"));
            assert_eq!(humo_comparable(&h), humo_comparable(&nat), "{que}");
            if s0 != s1 {
                con_azar += 1;
            }
            vistas += 1;
        }
    }
    eprintln!("smoke_update: {vistas} llamadas, {con_azar} sueltan bocanadas");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!(vistas, 45);
        assert!(con_azar > 10, "{con_azar}");
    }
}

/// `Smoke_SetPos` en `Projectile_Update` (projectile.c:668-672): el emisor va a la posición del cohete antes de que
/// `Obj_Move` lo mueva. Cada cohete de las grabaciones se pone, en un `Mundo` vacío, donde lo tiene el primer
/// `Smoke_SetPos` del nativo, con la velocidad que hay entre los dos primeros (16.16, la del cohete; recto, sin
/// gravedad). Luego el juego lo mueve con `paso_proyectiles`, paso a paso. En cada paso, el emisor y la semilla se
/// ponen como los tiene el nativo antes de su `Smoke_Update`. Tiene que dejar las bocanadas, las que quedan, la espera
/// y la semilla del nativo. Así se ve desde dónde emite el juego en los pasos en que suelta bocanadas.
#[test]
fn smoke_set_pos() {
    use sim::fijo::{Fx, Vec3Fx};
    let esc = sim::Escenario::default();
    let (mut vistas, mut sueltan) = (0, 0);
    for g in grabaciones() {
        let fijar = llamadas(&g, "Smoke_SetPos");
        let actualizar = llamadas(&g, "Smoke_Update");
        let emisor = |l: &Llamada| match l.arg("smoke").map(|a| a.valor.clone()) {
            Some(Valor::Puntero(s)) => s,
            _ => panic!("sin emisor"),
        };
        // Cada cohete: las llamadas seguidas (paso tras paso) al mismo emisor; el siguiente puede reutilizar el sitio.
        let mut cohetes: Vec<Vec<&Llamada>> = Vec::new();
        for l in &fijar {
            match cohetes.last_mut() {
                Some(c)
                    if emisor(c[c.len() - 1]) == emisor(l) && c[c.len() - 1].paso + 1 == l.paso =>
                {
                    c.push(l)
                }
                _ => cohetes.push(vec![l]),
            }
        }
        for pasos in cohetes {
            let e = emisor(pasos[0]);
            if pasos.len() < 2 {
                continue;
            }
            let pos = |l: &Llamada| {
                let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
                Vec3Fx::new(Fx(n("posX")), Fx(n("posY")), Fx(n("posZ")))
            };
            let (p0, p1) = (pos(pasos[0]), pos(pasos[1]));
            let mut m = sim::Mundo::new(0);
            m.proyectiles.push(sim::proyectil::Proyectil {
                clase: sim::proyectil::Clase::Cohete,
                tirador: sim::proyectil::Tirador::Jugador(0),
                arma: 0,
                pos: p0,
                previo: p0,
                vel: Vec3Fx::new(p1.x - p0.x, p1.y - p0.y, p1.z - p0.z),
                vida: u16::MAX,
                dano: 0,
                sin_choque: 0,
                espoleta: 0,
                gravedad: 0,
                rodando: false,
                choco: false,
                humo: None,
                salida: None,
                contado: false,
                rebota: false,
                granada: Default::default(),
                quieto: false,
            });
            for f in &pasos {
                let Some(u) = actualizar
                    .iter()
                    .find(|u| u.paso == f.paso && emisor(u) == e)
                else {
                    break;
                };
                let que = format!("{g} paso {}", f.paso);
                let (h, _) = humo_nativo(&u.campos_antes("smoke"));
                let (s0, s1) = semilla(u).unwrap_or((0x1234_5678, 0x1234_5678));
                m.rand = sim::rand::Rand::new(s0);
                m.proyectiles[0].humo = Some(Box::new(h));
                m.paso_proyectiles(&esc);
                assert_eq!(m.rand.estado(), s1, "{que}: semilla");
                let vuelve = u.vuelve.as_ref().and_then(|v| v.numero()).unwrap();
                assert_eq!(i64::from(!m.proyectiles.is_empty()), vuelve, "{que}: sigue");
                if m.proyectiles.is_empty() {
                    break;
                }
                let (nat, _) = humo_nativo(&u.campos_despues("smoke"));
                let port = m.proyectiles[0].humo.as_deref().unwrap();
                assert_eq!(humo_comparable(port), humo_comparable(&nat), "{que}");
                if s0 != s1 {
                    sueltan += 1;
                }
                vistas += 1;
            }
        }
    }
    eprintln!("smoke_set_pos: {vistas} pasos, {sueltan} sueltan bocanadas");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistas >= 40 && sueltan > 10, "{vistas} {sueltan}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Sparks_Spawn, Sparks_Create y Sparks_Update: las chispas de los impactos (app, `chispas.rs`).

use app::chispas::{
    COLOR_CHISPA, Chispa, ESCALA_CHISPAS, GrupoChispas, avanzar_chispas, crear_chispas,
};

/// Los grupos de chispas del nativo al final de cada paso (`chispas.txt`, de la traza): (paso, objeto) → el grupo, o
/// `None` en el paso en que se borra.
fn chispas_nativas(g: &str) -> std::collections::HashMap<(u32, String), Option<GrupoChispas>> {
    let Ok(t) = std::fs::read_to_string(carpeta(g).unwrap().join("chispas.txt")) else {
        return Default::default();
    };
    t.lines()
        .filter(|l| !l.is_empty())
        .map(|l| {
            let mut partes = l.split(" | ");
            let cab: Vec<&str> = partes.next().unwrap().split_whitespace().collect();
            let clave = (cab[0].parse().unwrap(), cab[1].to_string());
            if cab[2] == "borrado" {
                return (clave, None);
            }
            let chispas = partes
                .map(|c| {
                    let v: Vec<i64> = c.split_whitespace().map(|x| x.parse().unwrap()).collect();
                    let col0 = [v[6], v[7], v[8]].map(|k| k as u8);
                    // Las dos puntas llevan el mismo color (`Sparks_Create`, `Sparks_Update`).
                    assert_eq!(col0, [v[9], v[10], v[11]].map(|k| k as u8), "{g} {l}");
                    Chispa {
                        desde: [v[0], v[1], v[2]].map(|k| k as i32),
                        hasta: [v[3], v[4], v[5]].map(|k| k as i32),
                        color: col0,
                    }
                })
                .collect();
            (
                clave,
                Some(GrupoChispas {
                    chispas,
                    vida: cab[2].parse().unwrap(),
                }),
            )
        })
        .collect()
}

/// `Sparks_Spawn` y `Sparks_Create` (`Projectile_Sparks`): con la posición y la normal de cada impacto del nativo y su
/// semilla, `crear_chispas` (la de `Efectos::paso`) da las 8 chispas que tiene el nativo al final de ese paso (de la
/// traza: base, punta, color y vida) y gasta los mismos números. Luego `avanzar_chispas` (`Sparks_Update`) las lleva
/// paso a paso como el nativo hasta el paso en que se borran (los que borra la vida nueva no cuentan). La escala y el
/// color de `Projectile_Sparks` son los de la llamada del nativo.
#[test]
fn chispas_de_los_impactos() {
    let (mut grupos, mut pasos, mut reiniciados) = (0, 0, 0);
    for g in grabaciones() {
        let nat = chispas_nativas(&g);
        let creadas = llamadas(&g, "Sparks_Create");
        let lanzadas = llamadas(&g, "Sparks_Spawn");
        assert_eq!(creadas.len(), lanzadas.len(), "{g}");
        // Los `Sparks_Update` de cada paso, por objeto: un grupo que desaparece sin el suyo lo ha borrado otro (la
        // vida nueva, `InitNewLife`, borra todos los objetos; en el port, `Efectos::reiniciar`).
        let actualizados: std::collections::HashSet<(u32, String)> = llamadas(&g, "Sparks_Update")
            .iter()
            .filter_map(|u| match u.arg("obj").map(|a| a.valor.clone()) {
                Some(Valor::Puntero(o)) => Some((
                    u.paso,
                    o.trim_start_matches("obj[")
                        .trim_end_matches(']')
                        .to_string(),
                )),
                _ => None,
            })
            .collect();
        for (l, c) in lanzadas.iter().zip(&creadas) {
            let que = format!("{g} paso {}", l.paso);
            assert_eq!(l.paso, c.paso, "{que}");
            assert_eq!(
                l.arg("scale").unwrap().valor.numero(),
                Some(i64::from(ESCALA_CHISPAS)),
                "{que}"
            );
            assert_eq!(l.bytes["color1"][..3], COLOR_CHISPA, "{que}: color");
            let b = &l.bytes["pos"];
            let pos: [i32; 3] = std::array::from_fn(|k| {
                i32::from_le_bytes([b[4 * k], b[4 * k + 1], b[4 * k + 2], b[4 * k + 3]])
            });
            let normal = s16s::<3>(&l.bytes["normal"]).map(|k| k as i16);
            let (s0, s1) = semilla(c).expect("Sparks_Create sin rand");
            let mut r = sim::rand::Rand::new(s0);
            let mut port = vec![crear_chispas(pos, normal, &mut r)];
            assert_eq!(r.estado(), s1, "{que}: semilla");
            let Some(Valor::Puntero(h)) = l.vuelve.clone() else {
                panic!("{que}: sin objeto")
            };
            let h = h
                .trim_start_matches("obj[")
                .trim_end_matches(']')
                .to_string();
            let mut p = l.paso;
            loop {
                let Some(n) = nat.get(&(p, h.clone())) else {
                    panic!("{que}: el grupo {h} no está en la traza en el paso {p}")
                };
                match n {
                    Some(n) => assert_eq!(port.first(), Some(n), "{que}: grupo {h}, paso {p}"),
                    None if !actualizados.contains(&(p, h.clone())) => {
                        reiniciados += 1;
                        break;
                    }
                    None => {
                        assert!(
                            port.is_empty(),
                            "{que}: el nativo borra el grupo {h} en el paso {p}"
                        );
                        break;
                    }
                }
                p += 1;
                pasos += 1;
                avanzar_chispas(&mut port);
            }
            grupos += 1;
        }
    }
    eprintln!(
        "chispas_de_los_impactos: {grupos} grupos, {pasos} pasos, {reiniciados} borrados por la vida nueva"
    );
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(grupos > 700, "{grupos}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// ScreenFade_Create y ScreenFade_Update: los fundidos de pantalla (app, `fundido.rs`; sim, `jugador.rs`).

/// Un fundido del nativo, de la traza (`fundidos.txt`): los pasos en que está al final del paso, con si se dibuja y
/// el rojo de su primitiva, y el paso en que se borra.
struct FundidoNativo {
    pasos: Vec<(u32, bool, u8)>,
    borrado: Option<u32>,
}

fn fundidos_nativos(g: &str) -> Vec<(String, FundidoNativo)> {
    let Ok(t) = std::fs::read_to_string(carpeta(g).unwrap().join("fundidos.txt")) else {
        return Vec::new();
    };
    let mut v: Vec<(String, FundidoNativo)> = Vec::new();
    for l in t.lines().filter(|l| !l.is_empty()) {
        let c: Vec<&str> = l.split_whitespace().collect();
        let paso: u32 = c[0].parse().unwrap();
        // El último fundido con ese objeto que sigue vivo (los sitios se reutilizan).
        let i = match v
            .iter()
            .rposition(|(h, f)| h == c[1] && f.borrado.is_none())
        {
            Some(i) => i,
            None => {
                v.push((
                    c[1].to_string(),
                    FundidoNativo {
                        pasos: Vec::new(),
                        borrado: None,
                    },
                ));
                v.len() - 1
            }
        };
        if c[2] == "borrado" {
            v[i].1.borrado = Some(paso);
        } else {
            v[i].1
                .pasos
                .push((paso, c[2] == "1", c[3].parse().unwrap()));
        }
    }
    v
}

/// `ScreenFade_Create` y `ScreenFade_Update`: los fundidos de las grabaciones, de la traza del nativo (al final de cada
/// paso: si sigue, si se dibuja y el color de su primitiva, que en LEVEL no cambia hasta el último paso).
/// - El de `InitNewLife` (`FADE_ON, 0, 0xF, 0`, de 0xFF a 0), al empezar y tras cada vida: `FundidoVida` (el de la app)
///   se ve con 0xFF mientras el nativo lo dibuja con 0xFF y se borra en el mismo paso, el 16 tras crearlo. Se crea en
///   la carga (paso 0) o en el paso en que se borra el de la muerte (`LVL_RESPAWN`).
/// - El de la muerte con cámara (`Player_UpdateDead`: `FADE_ON, 0x32, 0xF, 0`, de 0 a 0xFF): `Jugador::fundido`, que
///   el juego crea y avanza con `avanzar_fundido_muerte`, se crea en el paso en que el nativo crea el fundido; en cada
///   paso `color_fundido_muerte` da lo que dibuja el nativo (nada durante la espera, luego 0) y el contador llega a
///   `fin_fundido_muerte` en el paso en que el nativo lo borra.
/// - Con dos jugadores, ninguno: el `InitNewLife` de LEVEL2P no lo crea (no hay `ScreenFade_Create` en la grabación),
///   y `FundidoVida::al_empezar` tampoco.
#[test]
fn fundidos_de_pantalla() {
    use sim::jugador::{avanzar_fundido_muerte, color_fundido_muerte, fin_fundido_muerte};
    let (mut vida, mut muerte, mut pasos, mut dos) = (0, 0, 0, 0);
    for g in grabaciones() {
        // Con dos jugadores (LEVEL2P) el nativo no crea ningún fundido: `ScreenFade_Find` no encuentra ninguno en
        // toda la grabación.
        if g.contains("level2p") {
            assert!(fundidos_nativos(&g).is_empty(), "{g}");
            assert!(
                !app::fundido::FundidoVida::al_empezar(2).vivo(),
                "{g}: el port empieza con el fundido"
            );
            dos += 1;
            continue;
        }
        let mut borrado_muerte: Option<u32> = None;
        for (h, f) in fundidos_nativos(&g) {
            let que = format!("{g}: fundido {h}");
            let &(a, dibuja, r0) = f.pasos.first().unwrap();
            let Some(d) = f.borrado else {
                // Sigue al acabar la grabación.
                continue;
            };
            match (dibuja, r0) {
                (true, 0xFF) => {
                    let (c, mut port) = if a <= 1 {
                        (0, app::fundido::FundidoVida::al_empezar(1))
                    } else {
                        let c = borrado_muerte
                            .take()
                            .expect("una vida nueva sin el fundido de la muerte");
                        (c, app::fundido::FundidoVida::nuevo())
                    };
                    let mut vistos = f.pasos.iter().peekable();
                    for s in c + 1..=d {
                        port.paso();
                        if s == d {
                            assert_eq!(port.color(), None, "{que}: se borra en el paso {d}");
                        } else if let Some(&&(p, dib, r)) = vistos.peek().filter(|x| x.0 == s) {
                            assert_eq!(port.color(), dib.then_some(r), "{que}, paso {p}");
                            vistos.next();
                            pasos += 1;
                        } else {
                            assert!(port.vivo(), "{que}, paso {s}");
                        }
                    }
                    vida += 1;
                }
                (false, 0) => {
                    // El contador del juego: se crea en el paso en que el nativo crea el fundido y desde ahí avanza
                    // como en `Player_UpdateDead`.
                    let mut fundido = avanzar_fundido_muerte(0, true);
                    let mut vistos = f.pasos.iter().peekable();
                    for s in a..d {
                        if let Some(&&(_, dib, r)) = vistos.peek().filter(|x| x.0 == s) {
                            assert_eq!(
                                color_fundido_muerte(true, fundido),
                                dib.then_some(r),
                                "{que}, paso {s} (fundido {fundido})"
                            );
                            vistos.next();
                            pasos += 1;
                        }
                        assert!(
                            fundido < fin_fundido_muerte(true),
                            "{que}: el port lo borra antes del paso {s}"
                        );
                        fundido = avanzar_fundido_muerte(fundido, true);
                    }
                    assert_eq!(
                        fundido,
                        fin_fundido_muerte(true),
                        "{que}: se borra en el paso {d}"
                    );
                    assert_eq!(color_fundido_muerte(true, fundido), None, "{que}, paso {d}");
                    borrado_muerte = Some(d);
                    muerte += 1;
                }
                x => panic!("{que}: un fundido que no se esperaba: {x:?}"),
            }
        }
    }
    eprintln!(
        "fundidos_de_pantalla: {vida} de InitNewLife, {muerte} de la muerte, {pasos} pasos; {dos} grabaciones LEVEL2P sin fundidos"
    );
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(
            vida >= 30 && muerte >= 9 && dos >= 2,
            "{vida} {muerte} {dos}"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------
// Burst_Spawn y Burst_Create: las estelas de la explosión (app, `estallidos.rs`).

/// Los `n` `s16` de los bytes volcados de un puntero.
fn s16s<const N: usize>(b: &[u8]) -> [i32; N] {
    std::array::from_fn(|k| i32::from(i16::from_le_bytes([b[2 * k], b[2 * k + 1]])))
}

/// `Burst_Spawn` (`Explosion_Update`): con la normal y la escala del nativo, `direccion_rafaga` da la dirección que
/// el nativo pasa a su `Burst_Create` (en el mismo paso, en el mismo orden), con la posición y los colores (gris 0x40
/// en la base y 0x20 en la punta), 5 por tanda, 3 pasos de vida y grosor `>> 2`.
#[test]
fn burst_spawn() {
    let mut vistas = 0;
    for g in grabaciones() {
        let creadas = llamadas(&g, "Burst_Create");
        let lanzadas = llamadas(&g, "Burst_Spawn");
        assert_eq!(creadas.len(), lanzadas.len(), "{g}");
        for (l, c) in lanzadas.iter().zip(&creadas) {
            assert_eq!(l.paso, c.paso, "{g}");
            let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
            let nc = |a: &str| c.arg(a).unwrap().valor.numero().unwrap() as i32;
            let normal = s16s::<3>(&l.bytes["normal"]);
            let dir = s16s::<3>(&c.bytes["dir"]);
            let que = format!("{g} paso {}", l.paso);
            assert_eq!(
                app::estallidos::direccion_rafaga(normal, n("scale")),
                dir,
                "{que}: normal {normal:?}"
            );
            let pos: [i32; 3] = std::array::from_fn(|k| {
                i32::from_le_bytes(l.bytes["pos"][4 * k..4 * k + 4].try_into().unwrap())
            });
            assert_eq!(pos, [nc("x"), nc("y"), nc("z")], "{que}: posición");
            let col = |b: &[u8]| [b[0], b[1], b[2]].map(i32::from);
            assert_eq!(col(&l.bytes["color1"]), [0x40; 3], "{que}");
            assert_eq!(col(&l.bytes["color2"]), [0x20; 3], "{que}");
            assert_eq!((n("count"), n("life"), n("widthShift")), (5, 3, 2), "{que}");
            vistas += 1;
        }
    }
    eprintln!("burst_spawn: {vistas} llamadas");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!(vistas, 14);
    }
}

/// `Burst_Create`: con la posición, la dirección y la semilla del nativo, `Estallidos::estelas_rafaga` (la de
/// `crear_rafaga`) da las diez estelas del nativo (tanda, `from` y `to` de cada `Spark`) y su semilla.
#[test]
fn burst_create() {
    let (mut vistas, mut palabras) = (0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "Burst_Create") {
            let n = |a: &str| l.arg(a).unwrap().valor.numero().unwrap() as i32;
            let que = format!("{g} paso {}", l.paso);
            let dir = s16s::<3>(&l.bytes["dir"]);
            let (s0, s1) = semilla(&l).expect("Burst_Create sin rand");
            let mut e = Estallidos::new();
            e.sembrar(s0);
            let estelas = e.estelas_rafaga([n("x"), n("y"), n("z")], dir, n("n") as usize);
            assert_eq!(e.semilla(), s1, "{que}: semilla");
            assert_eq!(estelas.len(), 2 * n("n") as usize);
            let Some(Valor::Puntero(ctl)) = l.antes.get("vuelve.ctl") else {
                panic!("{que}: sin bloque")
            };
            let base = ram(ctl).unwrap() + 0x30;
            let memoria: std::collections::HashMap<u32, u32> = l
                .mem
                .iter()
                .filter(|m| m.nombre.starts_with("ram:"))
                .filter_map(|m| Some((ram(&m.nombre)?, palabra(&m.despues))))
                .collect();
            for (i, (tanda, desde, hasta)) in estelas.iter().enumerate() {
                let b = base + 0x24 * i as u32;
                let esperadas = [
                    (*tanda + 1) as i32,
                    desde[0],
                    desde[1],
                    desde[2],
                    hasta[0],
                    hasta[1],
                    hasta[2],
                ];
                for (k, v) in esperadas.into_iter().enumerate() {
                    if let Some(&x) = memoria.get(&(b + 4 * k as u32)) {
                        assert_eq!(v, x as i32, "{que}: estela {i}, palabra {k}");
                        palabras += 1;
                    }
                }
            }
            vistas += 1;
        }
    }
    eprintln!("burst_create: {vistas} llamadas, {palabras} palabras");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert_eq!(vistas, 14);
        assert!(palabras > 14 * 40, "{palabras}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Sound_ToListener y Sound_CalcVolume (app, `sonido.rs`).

/// El oyente de una llamada a `Sound_ToListener`: la matriz de la vista de la cámara (`obj.ctl.xform.m`), la
/// posición de la voz (`vec`, 16 bits) y los pies del blanco de la cámara si es el jugador 0 (`g_pPlayerObj`) o, sin
/// blanco, los de la cámara; `None` con otro blanco (la cámara del jugador 2, LEVEL2P).
type Oyente = (sim::gte::Matriz, [i32; 3], [i32; 3]);

fn oyente_nativo(l: &Llamada) -> Option<Oyente> {
    let c = l.campos_antes("obj");
    let n = |k: &str| c.get(k).unwrap_or_else(|e| panic!("{k}: {e}")) as i32;
    let m =
        std::array::from_fn(|i| std::array::from_fn(|j| n(&format!("ctl.xform.m.m[{i}][{j}]"))));
    let pos = s16s::<3>(&l.bytes["vec"]);
    let blanco = n("ctl.hTarget");
    let jugador = l.campos_antes("g_pPlayerObj");
    let pies = if blanco == 0 {
        ["pos.x", "pos.y", "pos.z"].map(|k| n(k) >> 16)
    } else if i64::from(blanco) == jugador.get("handle").ok()? {
        ["pos.x", "pos.y", "pos.z"].map(|k| (jugador.get(k).unwrap() as i32) >> 16)
    } else {
        return None;
    };
    Some((m, pos, pies))
}

/// `Sound_ToListener`: con la matriz de la vista del nativo, la posición de la voz y los pies del blanco de la cámara,
/// `al_oyente` (la de `volumen_3d`) da la posición en los ejes de la vista del nativo (`vec2`).
#[test]
fn sound_to_listener() {
    let (mut vistas, mut otro_blanco) = (0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "Sound_ToListener") {
            let Some((m, pos, pies)) = oyente_nativo(&l) else {
                otro_blanco += 1;
                continue;
            };
            // Los bytes de después solo salen si cambian.
            let nat = s16s::<3>(l.bytes_despues.get("vec2").unwrap_or(&l.bytes["vec2"]));
            assert_eq!(
                app::al_oyente(&m, pos, pies),
                nat,
                "{g} paso {}: {m:?} {pos:?} {pies:?}",
                l.paso
            );
            vistas += 1;
        }
    }
    eprintln!("sound_to_listener: {vistas} llamadas, {otro_blanco} de la cámara del jugador 2");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistas > 1000, "{vistas}");
    }
}

/// El volumen de cada voz al final de cada paso (`voces.txt`, de la traza del nativo): (paso, voz) → volumen.
fn volumenes(g: &str) -> std::collections::BTreeMap<(usize, u32), i32> {
    let Ok(t) = std::fs::read_to_string(carpeta(g).unwrap().join("voces.txt")) else {
        return Default::default();
    };
    t.lines()
        .filter_map(|l| {
            let v: Vec<i64> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
            (v.len() == 3).then(|| ((v[1] as usize, v[0] as u32), v[2] as i32))
        })
        .collect()
}

/// `Sound_CalcVolume` (desde `Sound_Update`): con el oyente de su `Sound_ToListener` (la llamada del mismo
/// número en el mismo paso), la curva de la voz y su volumen (el de la traza, si no cambia en ese paso),
/// `volumen_voz(al_oyente(…))` (la de `volumen_3d`, antes del recorte a 0x3FFF) da los volúmenes izquierdo y derecho
/// del nativo; en LEVEL2P, `volumen_voz_dos` con los dos oyentes.
#[test]
fn sound_calc_volume() {
    let (mut vistas, mut de_dos, mut sin_volumen, mut sin_oyente) = (0, 0, 0, 0);
    for g in grabaciones() {
        let dos = g.contains("level2p");
        let calc = llamadas(&g, "Sound_CalcVolume");
        let oye = llamadas(&g, "Sound_ToListener");
        if calc.is_empty() {
            continue;
        }
        let vol = volumenes(&g);
        let vol_en = |voz: usize, paso: u32| {
            vol.range((voz, 0)..=(voz, paso))
                .next_back()
                .map(|(_, &v)| v)
        };
        // Las de `Sound_ToListener` por paso y voz (`&g_Voices[idx].x`: 0x8009115C, o 0x8008D440 en LEVEL2P, +
        // 0x34 · idx + 0x2C); los vectores guardan las llamadas distintas, así que solo casan las que están una vez.
        let mut por_voz: std::collections::HashMap<(u32, u32), Vec<&Llamada>> = Default::default();
        for o in &oye {
            if let Some(Valor::Puntero(p)) = o.arg("vec").map(|a| a.valor.clone())
                && let Some(a) = ram(&p)
            {
                por_voz.entry((o.paso, a)).or_default().push(o);
            }
        }
        for c in &calc {
            if c.desde.as_deref() != Some("Sound_Update") {
                continue;
            }
            let n = |a: &str| c.arg(a).unwrap().valor.numero().unwrap() as i32;
            let voz = n("idx") as usize;
            let (Some(a), Some(b)) = (vol_en(voz, c.paso.saturating_sub(1)), vol_en(voz, c.paso))
            else {
                sin_volumen += 1;
                continue;
            };
            if a != b {
                sin_volumen += 1;
                continue;
            }
            let voces = if dos { 0x8008_D440 } else { 0x8009_115C };
            let dir = voces + 0x34 * voz as u32 + 0x2C;
            let oyen = por_voz.get(&(c.paso, dir)).map_or(&[][..], Vec::as_slice);
            let [l, r] = match oyen {
                [o] if !dos => {
                    let (m, pos, pies) = oyente_nativo(o).expect("un jugador");
                    app::volumen_voz(app::al_oyente(&m, pos, pies), n("range") as u8, a)
                }
                // LEVEL2P llama dos veces: con la cámara del jugador 1 y con la del 2, cuyo blanco no es
                // `g_pPlayerObj` (la posición en sus ejes, la del nativo).
                [p, q] if dos => {
                    let (o1, o2) = match (oyente_nativo(p), oyente_nativo(q)) {
                        (Some(o), None) => (o, q),
                        (None, Some(o)) => (o, p),
                        _ => {
                            sin_oyente += 1;
                            continue;
                        }
                    };
                    let v2 = s16s::<3>(o2.bytes_despues.get("vec2").unwrap_or(&o2.bytes["vec2"]));
                    let v1 = app::al_oyente(&o1.0, o1.1, o1.2);
                    de_dos += 1;
                    app::volumen_voz_dos(
                        [v1, v2],
                        n("range") as u8,
                        a,
                        &app::OpcionesSonido::default(),
                    )
                }
                _ => {
                    sin_oyente += 1;
                    continue;
                }
            };
            let nat = |k: &str| {
                let b = c.bytes_despues.get(k).unwrap_or(&c.bytes[k]);
                i32::from(i16::from_le_bytes([b[0], b[1]]))
            };
            assert_eq!(
                [l, r],
                [nat("outL"), nat("outR")],
                "{g} paso {}: voz {voz}, volumen {a:#X}",
                c.paso
            );
            vistas += 1;
        }
    }
    eprintln!(
        "sound_calc_volume: {vistas} llamadas ({de_dos} con dos jugadores), {sin_volumen} con el volumen de la voz cambiando, {sin_oyente} sin su Sound_ToListener"
    );
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistas > 500, "{vistas}");
        assert!(de_dos > 0, "sin ninguna con dos jugadores");
    }
}

/// `Debris_Update`: los restos se borran en el paso en que empiezan con sus dos grupos acabados (`Obj_Delete`). Con la
/// semilla, la clase y la posición de cada `Debris_Create` del nativo (un jugador), `Estallidos::paso` los quita en el
/// paso de la última `Debris_Update` de su objeto.
#[test]
fn debris_se_borran() {
    use sim::fijo::{Fx, Vec3Fx};
    let mut vistos = 0;
    for g in grabaciones() {
        if g.contains("level2p") {
            continue;
        }
        let (_, objetos, _, _, _) = restos_creados(&g);
        let mut ultima: std::collections::HashMap<String, u32> = Default::default();
        for l in llamadas(&g, "Debris_Update") {
            if let Some(Valor::Puntero(o)) = l.arg("obj").map(|a| a.valor.clone()) {
                ultima.insert(o, l.paso);
            }
        }
        // La última llamada de la grabación puede no ser la que lo borra.
        let fin = ultima.values().copied().max().unwrap_or(0);
        for (paso, obj, semilla, clase, pos) in objetos {
            let Some(&u) = ultima.get(&obj) else { continue };
            if u + 2 > fin {
                continue;
            }
            let mut e = Estallidos::new();
            e.sembrar(semilla);
            let p = Vec3Fx::new(Fx(pos[0]), Fx(pos[1]), Fx(pos[2]));
            e.paso(&[], &[(p, clase)], false);
            let mut q = paso;
            while !e.restos().is_empty() {
                e.paso(&[], &[], false);
                q += 1;
                assert!(q < paso + 200, "{g} paso {paso}: no se acaban");
            }
            assert_eq!(q, u, "{g} paso {paso}: restos {obj}");
            vistos += 1;
        }
    }
    eprintln!("debris_se_borran: {vistos} restos");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistos > 100, "{vistos}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// DelayedSound_Create y DelayedSound_Update: los casquillos (sim, `sonido.rs`).

/// Un escenario en que todas las muestras del banco 0 suenan (para que `sonar` las pida).
fn escenario_con_sonidos() -> sim::Escenario {
    sim::Escenario {
        duraciones: vec![vec![1000; 64]],
        ..Default::default()
    }
}

/// `DelayedSound_Create`: con la semilla del nativo, `casquillo` espera los pasos de `ctl.delay` y deja la semilla
/// igual; sin crear (vuelve 0, ya hay 5), con 5 casquillos no se añade ni gasta números.
#[test]
fn delayed_sound_create() {
    use sim::fijo::{Fx, Vec3Fx};
    let (mut vistas, mut llenas) = (0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "DelayedSound_Create") {
            let c = l.campos_antes("vec");
            let p = ["x", "y", "z"].map(|k| Fx(c.get(k).unwrap() as i32));
            let pos = Vec3Fx::new(p[0], p[1], p[2]);
            let tono = l.arg("pitch").unwrap().valor.numero().unwrap() as i32;
            let Some(Valor::Puntero(o)) = l.vuelve.clone() else {
                // Sin crear: no toca la semilla.
                assert!(semilla(&l).is_none(), "{g} paso {}", l.paso);
                let mut m = sim::Mundo::new(1);
                m.casquillos = vec![(9, pos, tono); 5];
                m.casquillo(pos, tono);
                assert_eq!((m.casquillos.len(), m.rand.estado()), (5, 1));
                llenas += 1;
                continue;
            };
            let (s0, s1) = semilla(&l).expect("semilla");
            let espera = mem(&l, &format!("{o}.ctl.delay"))
                .map(|m| palabra(&m.despues))
                .expect("ctl.delay");
            let mut m = sim::Mundo::new(s0);
            m.casquillo(pos, tono);
            assert_eq!(
                m.casquillos,
                vec![(espera as u8, pos, tono)],
                "{g} paso {}",
                l.paso
            );
            assert_eq!(m.rand.estado(), s1);
            vistas += 1;
        }
    }
    eprintln!("delayed_sound_create: {vistas} llamadas, {llenas} con 5");
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistas > 100, "{vistas}");
    }
}

/// `DelayedSound_Update`: cada paso descuenta uno; al llegar a 0, con la semilla del nativo, `paso_sonidos` lo quita y
/// pide el sonido del `Sound_Play` que hace el nativo (muestra, volumen, tono y su variación) y deja la semilla igual.
/// El tono que se le da es el que le dio al objeto su `DelayedSound_Create` en el nativo.
#[test]
fn delayed_sound_update() {
    use sim::fijo::{Fx, Vec3Fx};
    let esc = escenario_con_sonidos();
    let (mut cuentan, mut suenan, mut sin_tono) = (0, 0, 0);
    for g in grabaciones() {
        let suena = llamadas(&g, "Sound_Play");
        if suena.is_empty() {
            continue;
        }
        let creados: Vec<(u32, Valor, i32)> = llamadas(&g, "DelayedSound_Create")
            .iter()
            .filter_map(|c| {
                let t = c.arg("pitch")?.valor.numero()? as i32;
                Some((c.paso, c.vuelve.clone()?, t))
            })
            .collect();
        for l in llamadas(&g, "DelayedSound_Update") {
            let Some(Valor::Puntero(o)) = l.arg("obj").map(|a| a.valor.clone()) else {
                continue;
            };
            let c = l.campos_antes("obj");
            // La espera, del cambio de `ctl.delay` (no todas las grabaciones llevan el `ctl`); el tono, del `ctl` o, al
            // sonar, del `Sound_Play`.
            // Al sonar se borra el objeto y su `ctl.delay` no sale con su nombre: es la llamada con su `Sound_Play`.
            let sp = suena.iter().find(|s| {
                s.paso == l.paso
                    && s.desde.as_deref() == Some("DelayedSound_Update")
                    && s.arg("src").map(|a| &a.valor) == Some(&Valor::Puntero(o.clone()))
            });
            let espera = match (mem(&l, &format!("{o}.ctl.delay")), sp) {
                (Some(d), None) => palabra(&d.antes) as u8,
                (None, Some(_)) => 1,
                (d, s) => panic!(
                    "{g} paso {}: {:?} {}",
                    l.paso,
                    d.map(|d| &d.antes),
                    s.is_some()
                ),
            };
            let tono = c.get("ctl.pitch").map_or(0x1_4000, |t| t as i32);
            let p = ["pos.x", "pos.y", "pos.z"].map(|k| Fx(c.get(k).unwrap() as i32));
            let pos = Vec3Fx::new(p[0], p[1], p[2]);
            let s0 = semilla(&l).map_or(7, |s| s.0);
            let mut m = sim::Mundo::new(s0);
            m.casquillos = vec![(espera, pos, tono)];
            m.paso_sonidos(&esc);
            if espera > 1 {
                assert_eq!(
                    m.casquillos,
                    vec![(espera - 1, pos, tono)],
                    "{g} paso {}",
                    l.paso
                );
                assert!(m.sonidos.is_empty() && semilla(&l).is_none());
                cuentan += 1;
                continue;
            }
            assert!(m.casquillos.is_empty(), "{g} paso {}", l.paso);
            let sp = sp.unwrap();
            let n = |a: &str| sp.arg(a).unwrap().valor.numero().unwrap() as i32;
            // El tono del casquillo, el que le dio el `DelayedSound_Create` del nativo que creó ese objeto (no el del
            // `Sound_Play`, que es lo que se compara).
            let Some(&(_, _, tono)) = creados
                .iter()
                .rev()
                .find(|(p, v, _)| *p <= l.paso && *v == Valor::Puntero(o.clone()))
            else {
                sin_tono += 1;
                continue;
            };
            let mut m = sim::Mundo::new(s0);
            m.casquillos = vec![(1, pos, tono)];
            m.paso_sonidos(&esc);
            let [s] = m.sonidos.as_slice() else {
                panic!("{g} paso {}: {:?}", l.paso, m.sonidos)
            };
            assert_eq!(
                (
                    i32::from(s.banco),
                    i32::from(s.muestra),
                    s.volumen,
                    s.tono,
                    s.tono_azar
                ),
                (n("bank"), n("snd"), n("vol"), n("pitch"), n("pitchRand")),
                "{g} paso {}",
                l.paso
            );
            assert_eq!(
                s.pos,
                ["pos.x", "pos.y", "pos.z"].map(|k| (c.get(k).unwrap() as i32) >> 16)
            );
            // Lo que gasta `Sound_Play` (el tono al azar) lo comprueba el comparador P; aquí, el número del casquillo.
            let sp_s = semilla(sp).map(|s| s.0);
            if let Some(antes_de_sonar) = sp_s {
                assert_eq!(m.rand.estado(), antes_de_sonar, "{g} paso {}", l.paso);
            }
            suenan += 1;
        }
    }
    eprintln!(
        "delayed_sound_update: {cuentan} descuentan, {suenan} suenan, {sin_tono} sin su DelayedSound_Create"
    );
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(suenan > 100, "{suenan}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// HitIndicator_Show: la flecha del indicador de golpes (sim, `proyectil.rs`).

/// La guiñada de la vista del jugador 0 (`ctl->yaw`) al final de cada paso en que cambia (`yaw.txt`, de la traza).
fn guinadas(g: &str) -> std::collections::BTreeMap<u32, i32> {
    let Ok(t) = std::fs::read_to_string(carpeta(g).unwrap().join("yaw.txt")) else {
        return Default::default();
    };
    t.lines()
        .filter_map(|l| {
            let (p, y) = l.split_once(' ')?;
            Some((p.parse().ok()?, y.parse::<i64>().ok()? as i32))
        })
        .collect()
}

/// `HitIndicator_Show`: con los ángulos del jugador (`rot.x`, `ctl->yaw` de la traza si no cambia en ese paso y `rot.z`)
/// y las posiciones del causante del nativo, `flecha_golpe` enciende la flecha que enciende el nativo (`g_HitBlink*` a
/// 40). Si ya estaba a 40 no sale en la memoria: no se compara.
#[test]
fn hit_indicator_show() {
    use sim::fijo::{Fx, Vec3Fx};
    let (mut vistas, mut ya_encendidas, mut yaw_cambia) = (0, 0, 0);
    for g in grabaciones() {
        for l in llamadas(&g, "HitIndicator_Show") {
            let o = l.campos_antes("obj");
            let c = l.campos_antes("other");
            if g.contains("level2p") {
                continue;
            }
            let y = guinadas(&g);
            if y.contains_key(&l.paso) {
                yaw_cambia += 1;
                continue;
            }
            let Some((_, &yaw)) = y.range(..l.paso).next_back() else {
                continue;
            };
            let mut rot = ["rot.x", "rot.y", "rot.z"].map(|k| (o.get(k).unwrap() as i32) >> 16);
            rot[1] = yaw >> 16;
            let v = |p: &str| {
                let a = ["x", "y", "z"].map(|k| Fx(c.get(&format!("{p}.{k}")).unwrap() as i32));
                Vec3Fx::new(a[0], a[1], a[2])
            };
            let port = sim::proyectil::flecha_golpe(rot, v("prevPos"), v("pos"));
            let nombres = [
                "g.g_HitBlinkFront",
                "g.g_HitBlinkBack",
                "g.g_HitBlinkLeft",
                "g.g_HitBlinkRight",
            ];
            let nat: Vec<usize> = (0..4).filter(|&k| mem(&l, nombres[k]).is_some()).collect();
            match nat.as_slice() {
                [k] => {
                    assert_eq!(port, Some(*k), "{g} paso {}: {rot:?}", l.paso);
                    vistas += 1;
                }
                [] => ya_encendidas += 1,
                _ => panic!("{g} paso {}: {nat:?}", l.paso),
            }
        }
    }
    eprintln!(
        "hit_indicator_show: {vistas} llamadas, {ya_encendidas} con la flecha ya encendida o ninguna, {yaw_cambia} con la guiñada cambiando"
    );
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistas > 200, "{vistas}");
    }
}

// ---------------------------------------------------------------------------------------------------------
// Text_AddFading, Text_RemoveById y Text_Update: el aviso de lo cogido (sim, `jugador.rs` y `recogible.rs`).

/// Los textos en pantalla al final de cada paso en que cambian (`textos.txt`, de la traza): paso → (id, c).
fn textos(g: &str) -> std::collections::BTreeMap<u32, Vec<(i32, i32)>> {
    let Ok(t) = std::fs::read_to_string(carpeta(g).unwrap().join("textos.txt")) else {
        return Default::default();
    };
    t.lines()
        .filter_map(|l| {
            let mut c = l.split_whitespace();
            let p = c.next()?.parse().ok()?;
            let v = c
                .map(|x| {
                    let (a, b) = x.split_once(':').unwrap();
                    (a.parse().unwrap(), b.parse().unwrap())
                })
                .collect();
            Some((p, v))
        })
        .collect()
}

/// El aviso de lo cogido (`Pickup_OnTouch`: `Text_RemoveById(2)` y `Text_AddFading(…, 40, 2, …)`, que `Text_Update`
/// descuenta y quita): con el aviso que pone `coger` en el paso de cada `Text_AddFading` del nativo (un jugador), el port lo
/// deja de ver (`descontar_avisos`, al empezar el paso del jugador, antes de coger) el paso en que el nativo ya no
/// tiene el texto 2; si coge otra cosa mientras, el aviso empieza de nuevo y queda uno solo.
#[test]
fn aviso_de_lo_cogido() {
    use sim::entidad::Handle;
    let (mut vistos, mut solapados) = (0, 0);
    for g in grabaciones() {
        if g.contains("level2p") {
            continue;
        }
        let t = textos(&g);
        let mut pasos: Vec<u32> = llamadas(&g, "Text_AddFading")
            .iter()
            .filter(|l| l.arg("tag").unwrap().valor.numero() == Some(2))
            .map(|l| l.paso)
            .collect();
        pasos.dedup();
        let fin = t.keys().copied().max().unwrap_or(0);
        for (k, &p) in pasos.iter().enumerate() {
            // Paso a paso, el número de textos 2 del nativo (el estado del último paso que cambió).
            let n_en = |q: u32| {
                t.range(..=q)
                    .next_back()
                    .map_or(0, |(_, v)| v.iter().filter(|e| e.0 == 2).count())
            };
            let siguiente = pasos.get(k + 1).copied().unwrap_or(u32::MAX);
            let mut j = sim::jugador::Jugador::new(
                Handle {
                    indice: 0,
                    generacion: 0,
                },
                Default::default(),
            );
            // Coge salud (`coger`, la de `Mundo::paso`): pone el aviso como `Text_AddFading`.
            j.vida = 1;
            assert!(sim::recogible::coger(
                &mut j,
                &Default::default(),
                0,
                sim::recogible::Efecto::Salud(1),
                0
            ));
            let mut q = p;
            loop {
                assert!(n_en(q) <= 1, "{g} paso {q}: más de un aviso");
                if q >= siguiente {
                    solapados += 1;
                    break;
                }
                assert_eq!(
                    j.aviso.is_some(),
                    n_en(q) == 1,
                    "{g}: cogido en el paso {p}, paso {q}"
                );
                if j.aviso.is_none() {
                    vistos += 1;
                    break;
                }
                q += 1;
                if q > fin {
                    break;
                }
                j.descontar_avisos();
            }
        }
    }
    eprintln!(
        "aviso_de_lo_cogido: {vistos} avisos hasta que se quitan, {solapados} tapados por otro"
    );
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistos >= 10, "{vistos}");
    }
}

/// `Text_Update` con los textos de los guiones (`ShowScriptText`: 100 pasos): el port, corriendo la grabación
/// nivel_3_2 (la única en que un guion muestra textos), lleva en cada paso los textos con los pasos que les quedan del
/// nativo (los 255 con duración de `g_Texts`). Lee el nivel con el lector del disco del port (los textos y guiones no
/// cambian lo que se compara: cuándo aparecen y cuánto duran).
#[test]
fn text_update_textos_de_guion() {
    let Some(disco) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let Some(c) = carpeta("nivel_3_2") else {
        return;
    };
    if !c.join("textos.txt").exists() {
        return;
    }
    let t = textos("nivel_3_2");
    let mut disco = disc::open_path(std::path::Path::new(&disco)).unwrap();
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../grabaciones/oraculo/nivel_3_2.opgrab");
    let g = sim::Grabacion::from_bytes(&std::fs::read(raiz).unwrap()).unwrap();
    let nivel = game::nivel::cargar(&mut disco, &g.arranque.nivel).unwrap();
    let esc = game::escenario::escenario(&nivel);
    let mut m = game::partida::crear(&nivel, &g.arranque);
    // La traza llega hasta el último paso del nativo; los textos, hasta su último cambio.
    let fin = 1799;
    let (mut pasos, mut con_texto) = (0, 0);
    for (k, cmd) in g.comandos.iter().enumerate() {
        let p = k as u32 + 1;
        if p > fin {
            break;
        }
        m.paso(&esc, cmd);
        let mut nat: Vec<i32> = t
            .range(..=p)
            .next_back()
            .map(|(_, v)| {
                v.iter()
                    .filter(|e| e.0 == 255 && e.1 > 0)
                    .map(|e| e.1)
                    .collect()
            })
            .unwrap_or_default();
        let mut port: Vec<i32> = m
            .guiones
            .textos
            .iter()
            .map(|x| i32::from(x.pasos))
            .collect();
        nat.sort_unstable();
        port.sort_unstable();
        assert_eq!(port, nat, "nivel_3_2 paso {p}");
        pasos += 1;
        con_texto += usize::from(!nat.is_empty());
    }
    eprintln!("text_update_textos_de_guion: {pasos} pasos, {con_texto} con textos de guion");
    assert!(con_texto >= 100, "{con_texto}");
}

/// `Camera_BuildMatrix` (la matriz de la vista que usa `Sound_ToListener`): la cámara que monta el juego desde el ojo,
/// la mirada y el punto de al lado del nativo (`app::camara_de_puntos`, la de la cámara de la muerte) da a
/// `matriz_oyente` (la de `volumen_3d`) las filas del nativo con la misma dirección (a menos de una centésima) y el
/// mismo largo (a menos del 1 %): la mirada al doble de 4.12, y la derecha y abajo encogidas como en el original, que
/// no las normaliza (`OuterProduct12` de la mirada y el punto lateral, camera.c:725-726), con abajo a 5/8 de la
/// derecha. Desde T8; antes no se comparaba el largo de la derecha y de abajo. En primera persona el port monta la
/// cámara de otra forma (`camara`, con la guiñada y el cabeceo del jugador): su matriz la compara
/// `t8_m07::camara_de_la_muerte` solo en la cámara de la muerte, y aquí se ve que en primera persona el nativo la da
/// con los ejes unitarios (la derecha a menos del 1 %).
#[test]
fn matriz_de_la_vista() {
    use render::glam::Vec3;
    let mut vistas = std::collections::HashSet::new();
    let (mut peor_dir, mut peor_largo, mut menor) = (0f32, 0f32, f32::MAX);
    for g in grabaciones() {
        for l in llamadas(&g, "Sound_ToListener") {
            let c = l.campos_antes("obj");
            let m: sim::gte::Matriz = std::array::from_fn(|i| {
                std::array::from_fn(|j| c.get(&format!("ctl.xform.m.m[{i}][{j}]")).unwrap() as i32)
            });
            // Antes de la primera `Camera_BuildMatrix` del nivel, la matriz es 0.
            if m == [[0; 3]; 3] || !vistas.insert(m) {
                continue;
            }
            let v3 = |k: &str| -> [i32; 3] {
                std::array::from_fn(|i| c.get(&format!("ctl.xform.{k}[{i}]")).unwrap() as i32)
            };
            let lado: [i32; 3] =
                ["x", "y", "z"].map(|k| (c.get(&format!("ctl.side.{k}")).unwrap() >> 16) as i32);
            let cam = app::camara_de_puntos(v3("eye"), v3("look"), lado, render::TAN_HALF_FOV_Y);
            let p = app::matriz_oyente(&cam);
            let fila = |m: &sim::gte::Matriz, k: usize| {
                Vec3::new(m[k][0] as f32, m[k][1] as f32, m[k][2] as f32)
            };
            for k in 0..3 {
                let d = (fila(&p, k).normalize() - fila(&m, k).normalize())
                    .abs()
                    .max_element();
                let largo = (fila(&p, k).length() / fila(&m, k).length() - 1.0).abs();
                assert!(
                    d < 0.01 && largo < 0.01,
                    "{g} paso {}: fila {k}: port {p:?}, nativo {m:?}",
                    l.paso
                );
                peor_dir = peor_dir.max(d);
                peor_largo = peor_largo.max(largo);
            }
            menor = menor.min(fila(&m, 0).length() / 8192.0);
        }
    }
    eprintln!(
        "matriz_de_la_vista: {} matrices distintas; dirección a {peor_dir:.4}, largo a {:.2} %; la derecha del nativo encoge hasta {:.0} %",
        vistas.len(),
        peor_largo * 100.0,
        menor * 100.0
    );
    if std::env::var_os("ORACULO_VECTORES").is_some() {
        assert!(vistas.len() > 1000, "{}", vistas.len());
    }
}
