//! `oraculo`: el port frente al nativo del decomp.
//!
//! ```text
//! oraculo entrada <grabación.opgrab> <salida.txt> [--jugador 0]
//! oraculo nativo <imagen> <grabación.opgrab> <carpeta> [--vectores LISTA] [--vectores-max N] [--vectores-repetidas 1] [--vectores-ctl 1] [--vectores-jugador 1] [--vectores-pasos A-B] [--vectores-mem N] [--presentacion 1] [--registro 1]
//! oraculo comparar <imagen> <grabación.opgrab> <traza del nativo> [--llamadas registro]
//! oraculo filtrar <traza del nativo> <salida>
//! oraculo cobertura <lista de funciones> <cobertura.txt>...
//! oraculo shell <imagen> <volcado de nativo_shell> [vuelta]
//! oraculo presentacion <imagen> <grabación.opgrab> <presentación del nativo>
//! oraculo filtrar-presentacion <presentación del nativo> <salida>
//! oraculo filtrar-shell <volcado de nativo_shell> <salida>
//! oraculo modelos <imagen> <volcado de nativo_shell> <presentación de nativo_shell o .gt3> [vuelta]
//! oraculo filtrar-modelos <presentación de nativo_shell> <salida>
//! oraculo mando <grabación.opgrab> <salida.opgrab> [--jugador 0] [--esquema N] [--invertir 0|1] [--ayuda 0|1] [--rapida 0|1] [--zoom 0|1] [--pasos N]
//! ```
//!
//! - `entrada` pasa una grabación al archivo de entrada del nativo (el mando por paso).
//! - `nativo` la corre en el nativo (`ORACULO_NATIVO`, o el de `ORACULO_TARGET`) y deja en la carpeta
//!   la entrada, la traza, el registro de llamadas y la cobertura; con `--vectores`, también los
//!   vectores de las funciones de la lista (en `<carpeta>/vectores`, hasta `--vectores-max` llamadas
//!   distintas por función, 20 si no se da; con `--vectores-repetidas 1`, las primeras aunque se
//!   repitan; con `--vectores-ctl 1`, también el `ctl` de cada `Obj`; con `--vectores-jugador 1`, el `Obj` del
//!   jugador en cada llamada; con `--vectores-pasos A-B`, solo las llamadas de esos pasos; con `--vectores-mem N`, hasta N líneas `mem` por
//!   llamada); con `--registro 1`, el registro del
//!   nativo (`printf` del juego y lo que apunta el arnés).
//! - `comparar` reproduce la grabación en el port y la compara paso a paso con la traza del nativo:
//!   primera diferencia, primera de cada campo, objetos sin pareja y, con `--llamadas`, qué corrió en
//!   el nativo en el paso de la primera diferencia.
//! - `filtrar` deja de una traza del nativo solo los números de los campos que vuelca el port (lo que
//!   se guarda en `grabaciones/oraculo`).
//! - `cobertura` dice qué funciones de la lista no corrieron en ninguna de las coberturas.
//! - `shell` repite en la shell del port los botones del volcado de `nativo_shell` y compara el estado
//!   de los menús fotograma a fotograma (`oraculo::shell`); con `vuelta` (el archivo de `--vuelta` del
//!   nativo), desde la vuelta de un nivel.
//! - `presentacion` es el comparador P: los sonidos que pide el port en cada paso frente a los `Sound_Play` de
//!   la presentación del nativo (`--presentacion`), y el resumen de su tabla de ordenación y de la SPU.
//! - `filtrar-shell` deja el volcado de `nativo_shell` sin los nombres del disco (lo que se guarda en
//!   `grabaciones/oraculo` como `shell_*.nativo`).
//! - `modelos` repite el volcado en la shell del port como `shell` y compara paso a paso los triángulos de los
//!   actores con los de la presentación de `nativo_shell` (`oraculo::modelos`); `filtrar-modelos` deja de ella
//!   solo cuántos hay en cada paso y su huella (lo que se guarda como `shell_*.gt3`).
//!
//! Código de salida: 0 si va bien (en `comparar`, si es igual), 1 si `comparar` da diferencias y 2 si
//! hay un error.

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match cli::main() {
        Ok(true) => std::process::ExitCode::SUCCESS,
        Ok(false) => std::process::ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::ExitCode::from(2)
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
mod cli {
    use std::collections::BTreeMap;
    use std::path::Path;

    use oraculo::{comparar, correr, entrada, llamadas, traza, volcado};
    use sim::Grabacion;

    const USO: &str = "uso:
  oraculo entrada <grabación.opgrab> <salida.txt> [--jugador 0]
  oraculo nativo <imagen> <grabación.opgrab> <carpeta> [--vectores LISTA] [--vectores-max N] [--vectores-repetidas 1] [--vectores-ctl 1] [--vectores-jugador 1] [--vectores-pasos A-B] [--vectores-mem N] [--presentacion 1] [--registro 1]
  oraculo comparar <imagen> <grabación.opgrab> <traza del nativo> [--llamadas registro]
  oraculo filtrar <traza del nativo> <salida>
  oraculo port <imagen> <grabación.opgrab> <salida>
  oraculo cobertura <lista de funciones> <cobertura.txt>...
  oraculo shell <imagen> <volcado de nativo_shell> [vuelta]
  oraculo presentacion <imagen> <grabación.opgrab> <presentación del nativo>
  oraculo filtrar-presentacion <presentación del nativo> <salida>
  oraculo filtrar-shell <volcado de nativo_shell> <salida>
  oraculo modelos <imagen> <volcado de nativo_shell> <presentación de nativo_shell o .gt3> [vuelta]
  oraculo filtrar-modelos <presentación de nativo_shell> <salida>
  oraculo mando <grabación.opgrab> <salida.opgrab> [--jugador 0] [--esquema N] [--invertir 0|1] [--ayuda 0|1] [--rapida 0|1] [--zoom 0|1] [--pasos N]";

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

    fn leer(path: &str) -> Result<String, String> {
        std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
    }

    fn grabacion(path: &str) -> Result<Grabacion, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        Grabacion::from_bytes(&bytes).map_err(|e| format!("{path}: {e}"))
    }

    pub fn main() -> Result<bool, String> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let Some(orden) = args.first() else {
            return Err(USO.into());
        };
        let (sueltos, opciones) = partir(&args[1..])?;
        match (orden.as_str(), sueltos.as_slice()) {
            ("entrada", [g, salida]) => {
                let jugador = opcion(&opciones, "jugador")
                    .map_or(Ok(0), |v| v.parse().map_err(|_| format!("--jugador: {v}")))?;
                let gr = grabacion(g)?;
                let e = entrada::Entrada::de_grabacion(&gr, jugador)?;
                let cabecera = format!(
                    "{g} (jugador {jugador}): nivel {}, semilla {}, {} pasos; {} con mando aproximado\n\
                     nativo {}",
                    gr.arranque.nivel,
                    gr.arranque.semilla,
                    e.pasos.len(),
                    e.aproximados.len(),
                    entrada::opciones_nativo(&gr)
                        .map(|o| o.join(" "))
                        .unwrap_or_else(|x| x)
                );
                std::fs::write(salida, e.texto(&cabecera)).map_err(|x| format!("{salida}: {x}"))?;
                println!(
                    "{salida}: {} pasos, {} aproximados",
                    e.pasos.len(),
                    e.aproximados.len()
                );
                for (i, no) in e.aproximados.iter().take(10) {
                    println!("  paso {i}: {no}");
                }
                Ok(true)
            }
            ("nativo", [imagen, g, dir]) => {
                let exe = oraculo::nativo_exe()
                    .ok_or("falta ORACULO_NATIVO (o ORACULO_TARGET) con el nativo")?;
                let gr = grabacion(g)?;
                let nombre = Path::new(g)
                    .file_stem()
                    .map_or("grabacion".into(), |s| s.to_string_lossy().into_owned());
                let mut extra = Vec::new();
                if opcion(&opciones, "presentacion").is_some_and(|v| v != "0") {
                    extra.push("--presentacion".into());
                    extra.push(
                        Path::new(dir)
                            .join(format!("{nombre}.presentacion.txt"))
                            .display()
                            .to_string(),
                    );
                }
                if opcion(&opciones, "registro").is_some_and(|v| v != "0") {
                    extra.push("--registro".into());
                    extra.push(
                        Path::new(dir)
                            .join(format!("{nombre}.registro.txt"))
                            .display()
                            .to_string(),
                    );
                }
                if let Some(lista) = opcion(&opciones, "vectores") {
                    extra.extend([
                        "--vectores".into(),
                        lista.into(),
                        "--vectores-dir".into(),
                        Path::new(dir).join("vectores").display().to_string(),
                    ]);
                    if let Some(n) = opcion(&opciones, "vectores-max") {
                        extra.extend(["--vectores-max".into(), n.into()]);
                    }
                    if opcion(&opciones, "vectores-repetidas").is_some_and(|v| v != "0") {
                        extra.push("--vectores-repetidas".into());
                    }
                    if opcion(&opciones, "vectores-ctl").is_some_and(|v| v != "0") {
                        extra.push("--vectores-ctl".into());
                    }
                    if opcion(&opciones, "vectores-jugador").is_some_and(|v| v != "0") {
                        extra.push("--vectores-jugador".into());
                    }
                    if let Some(p) = opcion(&opciones, "vectores-pasos") {
                        extra.extend(["--vectores-pasos".into(), p.into()]);
                    }
                    if let Some(n) = opcion(&opciones, "vectores-mem") {
                        extra.extend(["--vectores-mem".into(), n.into()]);
                    }
                }
                let s = correr::nativo(
                    &exe,
                    Path::new(imagen),
                    &gr,
                    Path::new(dir),
                    &nombre,
                    &extra,
                )?;
                println!("{}", s.resumen);
                println!(
                    "{}: {} pasos con mando aproximado",
                    s.traza.display(),
                    s.aproximados
                );
                Ok(true)
            }
            ("shell", [imagen, v, resto @ ..]) if resto.len() <= 1 => {
                let mut disco =
                    disc::open_path(Path::new(imagen)).map_err(|e| format!("{imagen}: {e}"))?;
                let nativo = oraculo::shell::leer_nativo(&leer(v)?)?;
                let vuelta = resto.first().map(|r| leer(r)).transpose()?;
                let port = oraculo::shell::port(&mut disco, &nativo, vuelta.as_deref())?;
                let inf = oraculo::shell::comparar(&nativo, &port);
                print!("{}", inf.texto());
                for d in &inf.diferencias {
                    println!("  {d}");
                }
                Ok(inf.primera.is_none())
            }
            ("presentacion", [imagen, g, p]) => {
                let gr = grabacion(g)?;
                let mut disco =
                    disc::open_path(Path::new(imagen)).map_err(|e| format!("{imagen}: {e}"))?;
                let nativo = oraculo::presentacion::leer(&leer(p)?)?;
                let port = oraculo::presentacion::port(&mut disco, &gr)?;
                let inf = oraculo::presentacion::comparar(&nativo, &port);
                print!("{}", inf.texto());
                Ok(inf.primera.is_none())
            }
            ("filtrar-presentacion", [p, salida]) => {
                let t = oraculo::presentacion::filtrar(&leer(p)?);
                std::fs::write(salida, t).map_err(|e| format!("{salida}: {e}"))?;
                Ok(true)
            }
            ("mando", [g, salida]) => {
                // La grabación con otras opciones del mando: los comandos no cambian (el oráculo los pasa a botones
                // con el esquema de la grabación).
                let mut gr = grabacion(g)?;
                let j: usize = opcion(&opciones, "jugador")
                    .map_or(Ok(0), |v| v.parse().map_err(|e| format!("--jugador: {e}")))?;
                let m = &mut gr.arranque.partida.mandos;
                if m.len() <= j {
                    m.resize(j + 1, sim::OpcionesMando::default());
                }
                let m = &mut m[j];
                let bit = |k: &str| -> Result<Option<bool>, String> {
                    opcion(&opciones, k)
                        .map(|v| match v {
                            "0" => Ok(false),
                            "1" => Ok(true),
                            _ => Err(format!("--{k}: 0 o 1")),
                        })
                        .transpose()
                };
                if let Some(e) = opcion(&opciones, "esquema") {
                    m.esquema = e
                        .parse::<u8>()
                        .ok()
                        .filter(|e| *e <= 5)
                        .ok_or("--esquema: de 0 a 5")?;
                }
                for (k, x) in [
                    ("invertir", &mut m.invertir),
                    ("ayuda", &mut m.ayuda),
                    ("rapida", &mut m.rapida),
                    ("zoom", &mut m.zoom),
                ] {
                    if let Some(b) = bit(k)? {
                        *x = b;
                    }
                }
                // Con `--pasos`, solo los primeros.
                if let Some(n) = opcion(&opciones, "pasos") {
                    let n: usize = n.parse().map_err(|e| format!("--pasos: {e}"))?;
                    gr.comandos.truncate(n);
                }
                // Lo que no cabe en los botones del esquema nuevo, como lo dan los botones más parecidos: así el
                // port juega lo mismo que el nativo.
                let cfg = gr.arranque.partida.mando(j).config();
                let mut cambiados = 0;
                for paso in &mut gr.comandos {
                    if let Some(c) = paso.get_mut(j)
                        && sim::mando::pad(&cfg, c).is_err()
                    {
                        *c = sim::mando::comando(&cfg, &sim::mando::pad_aproximado(&cfg, c));
                        cambiados += 1;
                    }
                }
                println!(
                    "{salida}: {} pasos, {cambiados} cambiados al esquema",
                    gr.comandos.len()
                );
                std::fs::write(salida, gr.to_bytes()).map_err(|e| format!("{salida}: {e}"))?;
                Ok(true)
            }
            ("modelos", [imagen, v, p, resto @ ..]) if resto.len() <= 1 => {
                let mut disco =
                    disc::open_path(Path::new(imagen)).map_err(|e| format!("{imagen}: {e}"))?;
                let nativo = oraculo::shell::leer_nativo(&leer(v)?)?;
                let vuelta = resto.first().map(|r| leer(r)).transpose()?;
                let pres = leer(p)?;
                let resumen = oraculo::modelos::resumen(&pres)?;
                let detalle = oraculo::modelos::leer_nativo(&pres)?;
                let mut port = BTreeMap::new();
                oraculo::shell::port_con(&mut disco, &nativo, vuelta.as_deref(), |s, paso| {
                    // El paso `n` del port dibuja lo que el nativo pinta en su paso `n + 1`.
                    port.insert(paso + 1, oraculo::modelos::del_port(s));
                })?;
                let inf = oraculo::modelos::comparar(&resumen, &port, Some(&detalle));
                print!("{}", inf.texto());
                Ok(inf.primera.is_none())
            }
            ("filtrar-modelos", [p, salida]) => {
                let t = oraculo::modelos::filtrar(&leer(p)?)?;
                std::fs::write(salida, t).map_err(|e| format!("{salida}: {e}"))?;
                Ok(true)
            }
            ("filtrar-shell", [v, salida]) => {
                let t = oraculo::shell::filtrar(&leer(v)?)?;
                std::fs::write(salida, t).map_err(|e| format!("{salida}: {e}"))?;
                Ok(true)
            }
            ("comparar", [imagen, g, t]) => {
                let gr = grabacion(g)?;
                let mut disco =
                    disc::open_path(Path::new(imagen)).map_err(|e| format!("{imagen}: {e}"))?;
                let port = correr::port(&mut disco, &gr)?;
                let inf = comparar::comparar(&leer(t)?, &port)?;
                print!("{}", inf.texto());
                if let (Some(d), Some(r)) = (&inf.primera, opcion(&opciones, "llamadas")) {
                    match llamadas::del_paso(&leer(r)?, d.paso) {
                        Some((n, fs)) => {
                            println!("en el nativo, hasta el paso {n}:");
                            for (f, k) in fs {
                                println!("  {f} ×{k}");
                            }
                        }
                        None => println!("el registro de llamadas no llega al paso {}", d.paso),
                    }
                }
                Ok(inf.primera.is_none())
            }
            ("port", [imagen, g, salida]) => {
                let gr = grabacion(g)?;
                let mut disco =
                    disc::open_path(Path::new(imagen)).map_err(|e| format!("{imagen}: {e}"))?;
                let port = correr::port(&mut disco, &gr)?;
                let mut w = traza::Escritor::new(&format!("traza del port de {g}"));
                for e in &port {
                    let paso = e
                        .globales
                        .get("g.g_TickCount")
                        .and_then(|p| p.parse().ok())
                        .unwrap_or(0);
                    w.bloque(paso, &e.a_estado());
                }
                std::fs::write(salida, w.texto()).map_err(|e| format!("{salida}: {e}"))?;
                println!("{salida}: {} pasos", port.len());
                Ok(true)
            }
            ("filtrar", [t, salida]) => {
                let f = traza::filtrar(&leer(t)?, volcado::comparable, &volcado::TIPOS);
                std::fs::write(salida, &f).map_err(|e| format!("{salida}: {e}"))?;
                println!("{salida}: {} bytes", f.len());
                Ok(true)
            }
            ("cobertura", [lista, coberturas @ ..]) if !coberturas.is_empty() => {
                let mut total = BTreeMap::new();
                for c in coberturas {
                    llamadas::juntar(&mut total, &llamadas::cobertura(&leer(c)?));
                }
                let funciones: Vec<String> = leer(lista)?
                    .lines()
                    .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                let mut nunca = 0;
                for f in &funciones {
                    match total.get(f) {
                        Some(c) if c.veces > 0 => {}
                        Some(c) => {
                            nunca += 1;
                            println!("no corre: {f}\t{}", c.donde);
                        }
                        None => {
                            nunca += 1;
                            println!("no está en el nativo: {f}");
                        }
                    }
                }
                println!(
                    "{} funciones, {} corren, {nunca} no",
                    funciones.len(),
                    funciones.len() - nunca
                );
                Ok(true)
            }
            _ => Err(USO.into()),
        }
    }
}
