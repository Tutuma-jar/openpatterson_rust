//! La línea de órdenes de `replay`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sim::rand::Rand;
use sim::{Arranque, Comando, Grabacion, Traza};

type Disco = disc::Disc<std::io::BufReader<std::fs::File>>;

/// Lo que sale de comparar una traza.
enum Resultado {
    Igual,
    Distinta,
}

pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("todas") => todas(&args[1..]),
        Some("oraculo") => oraculo(&args[1..]),
        Some("generar") => generar(&args[1..]).map(|()| Resultado::Igual),
        Some(_) => una(&args),
        None => Err(USO.into()),
    };
    match r {
        Ok(Resultado::Igual) => ExitCode::SUCCESS,
        Ok(Resultado::Distinta) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

const USO: &str = "uso:
  replay <imagen> <grabación.opgrab> [--traza salida.txt] [--comparar esperada.txt]
  replay todas <imagen> <carpeta>
  replay oraculo <imagen> [carpeta] [--actualizar 1]
  replay generar <salida.opgrab> [--nivel 1_1] [--pasos 900] [--semilla 1] [--jugadores 1] [--municion 1] [--trucos 0x40]
                 [--limite 0-7] [--armas 0-4] [--soltar 1] [--piloto <imagen>] [--mando 1]";

/// Las opciones de la partida entre jugadores: `--limite` (la opción de límites de la shell),
/// `--armas` (el juego de armas) y `--soltar` (el truco de los potenciadores que suelta un jugador).
fn opciones_partida(opciones: &[(&str, &str)]) -> Result<sim::OpcionesPartida, String> {
    let mut o = sim::OpcionesPartida::default();
    let numero = |nombre: &str| -> Result<Option<u8>, String> {
        opcion(opciones, nombre)
            .map(|v| {
                v.parse()
                    .map_err(|_| format!("--{nombre}: {v} no es un número"))
            })
            .transpose()
    };
    o.limite = numero("limite")?;
    if let Some(a) = numero("armas")? {
        o.armas = a;
    }
    if opcion(opciones, "soltar").is_some_and(|v| v != "0") {
        o.trucos |= sim::grabacion::truco::SOLTAR;
    }
    if opcion(opciones, "municion").is_some_and(|v| v != "0") {
        o.trucos |= sim::grabacion::truco::MUNICION;
    }
    if let Some(v) = opcion(opciones, "trucos") {
        let n = match v.strip_prefix("0x") {
            Some(h) => u32::from_str_radix(h, 16),
            None => v.parse(),
        };
        o.trucos |= n.map_err(|_| format!("--trucos: {v} no es un número"))?;
    }
    Ok(o)
}

/// Los argumentos sueltos y el valor de cada `--opción`.
type Partidos<'a> = (Vec<&'a str>, Vec<(&'a str, &'a str)>);

fn partir(args: &[String]) -> Result<Partidos<'_>, String> {
    let (mut sueltos, mut opciones) = (Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.strip_prefix("--") {
            Some(o) => {
                let v = it
                    .next()
                    .ok_or_else(|| format!("falta el valor de --{o}"))?;
                opciones.push((o, v.as_str()));
            }
            None => sueltos.push(a.as_str()),
        }
    }
    Ok((sueltos, opciones))
}

fn opcion<'a>(opciones: &[(&str, &'a str)], nombre: &str) -> Option<&'a str> {
    opciones.iter().find(|(o, _)| *o == nombre).map(|(_, v)| *v)
}

fn abrir(imagen: &str) -> Result<Disco, String> {
    disc::open_path(Path::new(imagen)).map_err(|e| format!("{imagen}: {e}"))
}

fn leer(path: &Path) -> Result<Grabacion, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Grabacion::from_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Reproduce `g` desde su arranque en el nivel del disco; al ganar un nivel, sigue en el siguiente.
fn reproducir(disco: &mut Disco, g: &Grabacion) -> Result<Traza, String> {
    game::partida::reproducir(disco, g)
}

/// Compara `traza` con `esperada` y lo cuenta.
fn comparar(nombre: &str, traza: &Traza, esperada: &Traza) -> Resultado {
    match traza.primera_diferencia(esperada) {
        None => {
            println!("{nombre}: igual ({} pasos)", traza.lineas.len() - 1);
            Resultado::Igual
        }
        Some(i) => {
            println!("{nombre}: distinta desde el paso {i}");
            println!("  esperada: {}", esperada.lineas.get(i).map_or("-", |s| s));
            println!("  obtenida: {}", traza.lineas.get(i).map_or("-", |s| s));
            Resultado::Distinta
        }
    }
}

fn una(args: &[String]) -> Result<Resultado, String> {
    let (sueltos, opciones) = partir(args)?;
    let [imagen, grabacion] = sueltos.as_slice() else {
        return Err(USO.into());
    };
    let g = leer(Path::new(grabacion))?;
    let traza = reproducir(&mut abrir(imagen)?, &g)?;
    println!(
        "{grabacion}: nivel {}, {} pasos; último: {}",
        g.arranque.nivel,
        g.comandos.len(),
        traza.ultima().unwrap_or("-")
    );
    if let Some(path) = opcion(&opciones, "traza") {
        std::fs::write(path, traza.texto()).map_err(|e| format!("{path}: {e}"))?;
    }
    match opcion(&opciones, "comparar") {
        Some(path) => {
            let texto = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            Ok(comparar(grabacion, &traza, &Traza::from_texto(&texto)))
        }
        None => Ok(Resultado::Igual),
    }
}

fn todas(args: &[String]) -> Result<Resultado, String> {
    let [imagen, carpeta] = args else {
        return Err(USO.into());
    };
    let mut disco = abrir(imagen)?;
    let mut grabaciones: Vec<PathBuf> = std::fs::read_dir(carpeta)
        .map_err(|e| format!("{carpeta}: {e}"))?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "opgrab"))
        .collect();
    grabaciones.sort();
    if grabaciones.is_empty() {
        return Err(format!("{carpeta}: no hay grabaciones .opgrab"));
    }
    let mut distintas = 0;
    for path in &grabaciones {
        let nombre = path.display().to_string();
        let traza = reproducir(&mut disco, &leer(path)?)?;
        let esperada = path.with_extension("traza");
        match std::fs::read_to_string(&esperada) {
            Ok(texto) => {
                if let Resultado::Distinta = comparar(&nombre, &traza, &Traza::from_texto(&texto)) {
                    distintas += 1;
                }
            }
            Err(_) => {
                std::fs::write(&esperada, traza.texto())
                    .map_err(|e| format!("{}: {e}", esperada.display()))?;
                println!("{nombre}: sin traza; escrita {}", esperada.display());
            }
        }
    }
    println!("{} grabaciones, {distintas} distintas", grabaciones.len());
    Ok(if distintas == 0 {
        Resultado::Igual
    } else {
        Resultado::Distinta
    })
}

/// `replay oraculo`: cada `X.opgrab` de la carpeta (`grabaciones/oraculo`) con su traza del nativo
/// `X.nativo` se reproduce en el port y se compara con ella paso a paso (`oraculo::comparar`). El
/// resultado (la primera diferencia de cada campo) se compara con el guardado en `X.estado`: si
/// cambia, la grabación cuenta como distinta, para que se vea tanto lo que se arregla como lo que se
/// estropea. Sin `X.estado`, o con `--actualizar 1`, lo escribe.
fn oraculo(args: &[String]) -> Result<Resultado, String> {
    let (sueltos, opciones) = partir(args)?;
    let (imagen, carpeta) = match sueltos.as_slice() {
        [i] => (*i, "grabaciones/oraculo"),
        [i, c] => (*i, *c),
        _ => return Err(USO.into()),
    };
    let actualizar = opcion(&opciones, "actualizar").is_some_and(|v| v != "0");
    let mut disco = abrir(imagen)?;
    // Las grabaciones de nivel (`X.opgrab` con su `X.nativo`) y las de la shell (`shell_X.nativo`, el volcado
    // filtrado de `nativo_shell`, sin `.opgrab`: la entrada es la del propio volcado; con `shell_X.vuelta`, el
    // archivo de `--vuelta` con que arrancó).
    let mut grabaciones: Vec<PathBuf> = std::fs::read_dir(carpeta)
        .map_err(|e| format!("{carpeta}: {e}"))?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            (p.extension().is_some_and(|x| x == "opgrab") && p.with_extension("nativo").exists())
                || es_shell(p)
        })
        .collect();
    grabaciones.sort();
    if grabaciones.is_empty() {
        return Err(format!(
            "{carpeta}: no hay grabaciones .opgrab con su .nativo"
        ));
    }
    let (mut distintas, mut iguales_al_nativo) = (0, 0);
    for path in &grabaciones {
        let nombre = path.display().to_string();
        let nativo = path.with_extension("nativo");
        let texto =
            std::fs::read_to_string(&nativo).map_err(|e| format!("{}: {e}", nativo.display()))?;
        let (obtenido, primera) = if es_shell(path) {
            let n = oraculo::shell::leer_nativo(&texto)?;
            // `shell_X.vuelta`: el nativo arrancó como al volver de un nivel (`--vuelta`).
            let v = path.with_extension("vuelta");
            let vuelta = if v.exists() {
                Some(std::fs::read_to_string(&v).map_err(|e| format!("{}: {e}", v.display()))?)
            } else {
                None
            };
            // `shell_X.gt3`: los triángulos de los actores del nativo (F8), que se comparan con los del port.
            let mut triangulos = std::collections::BTreeMap::new();
            let port = oraculo::shell::port_con(&mut disco, &n, vuelta.as_deref(), |s, paso| {
                triangulos.insert(paso + 1, oraculo::modelos::del_port(s));
            })?;
            let inf = oraculo::shell::comparar(&n, &port);
            let mut t = inf.texto();
            let mut primera = inf.primera;
            let g = path.with_extension("gt3");
            if g.exists() {
                let r = std::fs::read_to_string(&g).map_err(|e| format!("{}: {e}", g.display()))?;
                let m =
                    oraculo::modelos::comparar(&oraculo::modelos::resumen(&r)?, &triangulos, None);
                t.push_str("actores\n");
                t.push_str(&m.texto());
                primera = primera.or(m.primera);
            }
            (t, primera)
        } else {
            let g = leer(path)?;
            let port = oraculo::correr::port(&mut disco, &g)?;
            let inf = oraculo::comparar::comparar(&texto, &port)?;
            let mut t = inf.texto();
            // El comparador P, si hay presentación del nativo (`X.presentacion`): los sonidos pedidos.
            let pres = path.with_extension("presentacion");
            if pres.exists() {
                let n = std::fs::read_to_string(&pres)
                    .map_err(|e| format!("{}: {e}", pres.display()))?;
                let n = oraculo::presentacion::leer(&n)?;
                let p = oraculo::presentacion::port(&mut disco, &g)?;
                t.push_str(
                    "comparador P
",
                );
                t.push_str(&oraculo::presentacion::comparar(&n, &p).texto());
            }
            (t, inf.primera.map(|d| d.to_string()))
        };
        if primera.is_none() {
            iguales_al_nativo += 1;
        }
        let resumen = primera
            .as_ref()
            .map_or("igual que el nativo".to_string(), |d| {
                format!("primera diferencia: {d}")
            });
        let estado = path.with_extension("estado");
        match std::fs::read_to_string(&estado) {
            Ok(esperado) if !actualizar => {
                if esperado.replace('\r', "") == obtenido {
                    println!("{nombre}: como estaba; {resumen}");
                } else {
                    distintas += 1;
                    println!("{nombre}: CAMBIA frente al nativo; {resumen}");
                    let (a, b): (Vec<&str>, Vec<&str>) =
                        (esperado.lines().collect(), obtenido.lines().collect());
                    for l in a.iter().filter(|l| !b.contains(l)) {
                        println!("  antes: {l}");
                    }
                    for l in b.iter().filter(|l| !a.contains(l)) {
                        println!("  ahora: {l}");
                    }
                }
            }
            _ => {
                std::fs::write(&estado, &obtenido)
                    .map_err(|e| format!("{}: {e}", estado.display()))?;
                println!("{nombre}: escrito {}; {resumen}", estado.display());
            }
        }
    }
    println!(
        "{} grabaciones frente al nativo: {iguales_al_nativo} iguales, {distintas} cambian respecto a su .estado",
        grabaciones.len()
    );
    Ok(if distintas == 0 {
        Resultado::Igual
    } else {
        Resultado::Distinta
    })
}

/// Una grabación de la shell en `grabaciones/oraculo`: `shell_X.nativo` sin `.opgrab`.
fn es_shell(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|x| x == "nativo")
        && p.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("shell_"))
        && !p.with_extension("opgrab").exists()
}

fn generar(args: &[String]) -> Result<(), String> {
    let (sueltos, opciones) = partir(args)?;
    let [salida] = sueltos.as_slice() else {
        return Err(USO.into());
    };
    let numero = |nombre: &str, defecto: u32| -> Result<u32, String> {
        opcion(&opciones, nombre).map_or(Ok(defecto), |v| {
            v.parse()
                .map_err(|_| format!("--{nombre}: {v} no es un número"))
        })
    };
    let semilla = numero("semilla", 1)?;
    let jugadores = numero("jugadores", 1)?.clamp(1, 8) as u8;
    let pasos = numero("pasos", 900)? as usize;
    let mut g = Grabacion::new(Arranque {
        nivel: opcion(&opciones, "nivel").unwrap_or("1_1").into(),
        semilla,
        jugadores,
        animacion: None,
        vista: None,
        partida: opciones_partida(&opciones)?,
    });
    // Con `--mando 1`, solo lo que da el mando de la consola (`a_mando`): la grabación pasa exacta al
    // nativo del decomp (`tools/oraculo`).
    let mando = opcion(&opciones, "mando").is_some_and(|v| v != "0");
    let mut r = Rand::new(semilla);
    let mut actual = vec![(Comando::default(), 0u32); usize::from(jugadores)];
    // Con piloto, la partida en marcha para decidir el comando del jugador 0.
    let mut partida = match opcion(&opciones, "piloto") {
        Some(imagen) => {
            let mut disco = abrir(imagen)?;
            let o = &g.arranque.partida;
            let nivel = game::nivel::cargar_con(&mut disco, &g.arranque.nivel, o)?;
            let mundo = game::partida::crear(&nivel, &g.arranque);
            let esc = game::escenario::escenario(&nivel);
            let piloto = crate::piloto::Piloto::new(&esc);
            Some((disco, nivel, mundo, esc, piloto))
        }
        None => None,
    };
    // Los soldados que se han visto morir (sus cuerpos se borran luego).
    let mut muertos = std::collections::HashSet::new();
    for _ in 0..pasos {
        let mut paso: Vec<Comando> = actual
            .iter_mut()
            .map(|(c, quedan)| {
                if *quedan == 0 {
                    *c = sim::bot::comando_al_azar(&mut r);
                    *quedan = sim::bot::pasos_al_azar(&mut r);
                }
                *quedan -= 1;
                *c
            })
            .collect();
        if let Some((_, _, mundo, esc, piloto)) = &mut partida {
            paso[0] = piloto.comando(mundo, esc);
        }
        if mando {
            for c in &mut paso {
                *c = a_mando(c);
            }
        }
        if let Some((disco, nivel, mundo, esc, piloto)) = &mut partida {
            mundo.paso(esc, &paso);
            for en in mundo.enemigos.iter().filter(|e| e.muerto()) {
                muertos.insert((nivel.id.clone(), en.entidad));
            }
            let antes = nivel.id.clone();
            if let Some(id) = game::partida::seguir(disco, &g.arranque, nivel, esc, mundo)? {
                println!(
                    "paso {}: nivel {antes} ganado, sigue el {id}",
                    g.comandos.len() + 1
                );
                *piloto = crate::piloto::Piloto::new(esc);
            }
        }
        g.comandos.push(paso);
    }
    if let Some((_, nivel, mundo, _, _)) = &partida {
        println!(
            "piloto: acaba en {} con {} soldados en pie, {} muertos por el camino, vida {}",
            nivel.id,
            mundo.enemigos.iter().filter(|e| !e.muerto()).count(),
            muertos.len(),
            mundo.jugadores[0].vida >> 16
        );
    }
    std::fs::write(salida, g.to_bytes()).map_err(|e| format!("{salida}: {e}"))?;
    println!("{salida}: nivel {}, {pasos} pasos", g.arranque.nivel);
    Ok(())
}

/// Lo que da el mando de la consola más cerca de `c`: el giro del ratón pasa a la cruceta (a ±127,
/// con la aceleración del control digital, si gira más de [`GIRO_MANDO`]) y lo que el mando no da
/// (el cabeceo del ratón, las acciones de desarrollo, los ejes en la zona muerta) se pierde
/// (`sim::mando::pad_aproximado`).
fn a_mando(c: &Comando) -> Comando {
    let mut d = *c;
    let g = c.guinada >> 16;
    if d.girar == 0 && g.abs() > GIRO_MANDO {
        d.girar = if g > 0 { 127 } else { -127 };
    }
    let uno = sim::mando::esquema(1, false);
    sim::mando::comando(&uno, &sim::mando::pad_aproximado(&uno, &d))
}

/// El giro (unidades de 4096 por vuelta) que pide el ratón por debajo del cual [`a_mando`] no gira.
const GIRO_MANDO: i32 = 8;
