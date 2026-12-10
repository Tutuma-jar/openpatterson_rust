//! La línea de órdenes de `extract` (solo escritorio).

use crate::{convertir, salida};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use assets::Format;
use serde_json::json;

const USO: &str = "uso:
  extract list   <imagen.cue|bin|iso>
  extract export <imagen.cue|bin|iso> <salida> [--filtro texto] [--sin-video] [--sin-crudos]";

pub fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("list") if args.len() == 2 => listar(Path::new(&args[1])),
        Some("export") if args.len() >= 3 => exportar(&args[1..]),
        _ => {
            eprintln!("{USO}");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn listar(imagen: &Path) -> Result<bool, String> {
    let disc = disc::open_path(imagen).map_err(|e| e.to_string())?;
    let files = disc.files();
    let mut total = 0u64;
    for (ruta, e) in &files {
        println!(
            "{:>8} {:>10} {:<5} {ruta}",
            e.lba,
            e.size,
            Format::from_path(ruta).name()
        );
        total += e.size as u64;
    }
    println!("{} archivos, {total} bytes", files.len());
    Ok(true)
}

/// Recuento de un formato para el informe.
#[derive(Default)]
struct Cuenta {
    archivos: usize,
    bytes: u64,
    salidas: usize,
    fallos: usize,
}

fn exportar(args: &[String]) -> Result<bool, String> {
    let imagen = PathBuf::from(&args[0]);
    let base = PathBuf::from(&args[1]);
    let mut filtro: Option<String> = None;
    let mut opts = convertir::Opciones::default();
    let mut crudos = true;
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--filtro" => filtro = it.next().map(|s| s.to_ascii_uppercase()),
            "--sin-video" => opts.sin_video = true,
            "--sin-crudos" => crudos = false,
            otro => return Err(format!("opción desconocida: {otro}\n{USO}")),
        }
    }

    let inicio = Instant::now();
    let mut disc = disc::open_path(&imagen).map_err(|e| e.to_string())?;
    let mut cuentas: BTreeMap<Format, Cuenta> = BTreeMap::new();
    let mut fallos: Vec<(String, String)> = Vec::new();

    for (ruta, entrada) in disc.files() {
        if let Some(f) = &filtro {
            if !ruta.to_ascii_uppercase().contains(f.as_str()) {
                continue;
            }
        }
        let formato = Format::from_path(&ruta);
        let cuenta = cuentas.entry(formato).or_default();
        cuenta.archivos += 1;
        cuenta.bytes += entrada.size as u64;
        eprintln!("{ruta}");

        let r = (|| -> salida::Res<usize> {
            let dir = convertir::ruta_local(&base.join("convertido"), &ruta);
            let crudo = convertir::ruta_local(&base.join("disco"), &ruta);
            let mut n = 0;
            if formato == Format::Str {
                // Los vídeos llevan audio XA en sectores Form 2: se leen en bruto. La copia guarda
                // 2336 bytes por sector (subcabecera y datos), como las herramientas habituales.
                let raw = disc.read_file_raw(&entrada).map_err(|e| e.to_string())?;
                if crudos {
                    let xa: Vec<u8> = raw
                        .chunks_exact(disc::RAW)
                        .flat_map(|s| &s[16..])
                        .copied()
                        .collect();
                    salida::bytes(&crudo, &xa)?;
                    n += 1;
                }
                n += convertir::convertir_str(&raw, &dir, &opts)?;
                return Ok(n);
            }
            let data = disc.read_entry(&entrada).map_err(|e| e.to_string())?;
            if crudos {
                salida::bytes(&crudo, &data)?;
                n += 1;
            }
            n += convertir::convertir(&ruta, &data, &dir, &opts)?;
            Ok(n)
        })();
        match r {
            Ok(n) => cuenta.salidas += n,
            Err(e) => {
                cuenta.fallos += 1;
                fallos.push((ruta, e));
            }
        }
    }

    informe(
        &base,
        &imagen,
        &cuentas,
        &fallos,
        inicio.elapsed().as_secs_f64(),
    )?;
    Ok(fallos.is_empty())
}

fn informe(
    base: &Path,
    imagen: &Path,
    cuentas: &BTreeMap<Format, Cuenta>,
    fallos: &[(String, String)],
    segundos: f64,
) -> Result<(), String> {
    let mut txt = format!("Imagen: {}\n\n", imagen.display());
    txt.push_str("formato  archivos        bytes  salidas  fallos\n");
    let mut por_formato = Vec::new();
    for (f, c) in cuentas {
        txt.push_str(&format!(
            "{:<7} {:>9} {:>12} {:>8} {:>7}\n",
            f.name(),
            c.archivos,
            c.bytes,
            c.salidas,
            c.fallos
        ));
        por_formato.push(json!({
            "formato": f.name(),
            "archivos": c.archivos,
            "bytes": c.bytes,
            "salidas": c.salidas,
            "fallos": c.fallos,
        }));
    }
    txt.push_str(&format!("\n{} fallos en {segundos:.1} s\n", fallos.len()));
    for (ruta, e) in fallos {
        txt.push_str(&format!("  {ruta}: {e}\n"));
    }
    salida::texto(&base.join("informe.txt"), &txt)?;
    salida::json(
        &base.join("informe.json"),
        &json!({
            "imagen": imagen.display().to_string(),
            "segundos": segundos,
            "formatos": por_formato,
            "fallos": fallos.iter().map(|(r, e)| json!({"ruta": r, "error": e})).collect::<Vec<_>>(),
        }),
    )?;
    print!("{txt}");
    Ok(())
}
