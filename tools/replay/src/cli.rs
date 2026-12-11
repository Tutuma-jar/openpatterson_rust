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
  replay generar <salida.opgrab> [--nivel 1_1] [--pasos 900] [--semilla 1] [--jugadores 1] [--municion 1]
                 [--limite 0-7] [--armas 0-4] [--soltar 1] [--piloto <imagen>]";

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
        municion_llena: opcion(&opciones, "municion").is_some_and(|v| v != "0"),
        partida: opciones_partida(&opciones)?,
    });
    let mut r = Rand::new(semilla);
    let mut actual = vec![(Comando::default(), 0u32); usize::from(jugadores)];
    // Con piloto, la partida en marcha para decidir el comando del jugador 0.
    let mut partida = match opcion(&opciones, "piloto") {
        Some(imagen) => {
            let mut disco = abrir(imagen)?;
            let o = &g.arranque.partida;
            let nivel =
                game::nivel::cargar_con(&mut disco, &g.arranque.nivel, o.armas, o.personajes)?;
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
        if let Some((disco, nivel, mundo, esc, piloto)) = &mut partida {
            paso[0] = piloto.comando(mundo, esc);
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
