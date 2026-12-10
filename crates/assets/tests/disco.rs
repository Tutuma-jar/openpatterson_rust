//! Pasa todos los archivos del disco real por sus parsers (README §7.4: cada parser lee el disco completo
//! sin errores). La imagen se indica en `OPENPATTERSON_DISC` (un `.cue`, `.bin` o `.iso`); sin la
//! variable, la prueba se salta: el repositorio no contiene datos del disco.

use assets::{Format, rsc::Rsc, taf::Taf, tim, vab::Vab, vb};

/// Lee un archivo o entrada según su formato. Devuelve el error como texto.
fn parse(path: &str, data: &[u8]) -> Result<(), String> {
    let e = |e: assets::Error| e.to_string();
    match Format::from_path(path) {
        Format::Tim => {
            let (t, _) = tim::Tim::parse(data).map_err(e)?;
            t.to_rgba(0);
        }
        Format::Rsc => {
            let rsc = Rsc::parse(data).map_err(e)?;
            for entry in &rsc.entries {
                parse(&entry.name, entry.bytes(data))
                    .map_err(|err| format!("{}: {err}", entry.name))?;
            }
        }
        Format::Taf => {
            let taf = Taf::parse(data).map_err(e)?;
            if taf.tims.is_empty() || taf.banks.is_empty() {
                return Err("TAF sin imágenes o sin bancos".into());
            }
        }
        Format::Vab => {
            let vab = Vab::parse(data).map_err(e)?;
            for i in 0..vab.vags.len() {
                vab.decode(i);
            }
        }
        Format::Vb => {
            if data.len() % assets::adpcm::BLOCK != 0 {
                return Err("tamaño no múltiplo de 16".into());
            }
            vb::decode(data);
        }
        _ => {}
    }
    Ok(())
}

#[test]
fn disco_completo() {
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let mut fallos = Vec::new();
    for (path, entry) in disc.files() {
        if Format::from_path(&path) == Format::Str {
            continue;
        }
        let data = disc.read_entry(&entry).expect("leer del disco");
        if let Err(err) = parse(&path, &data) {
            fallos.push(format!("{path}: {err}"));
        }
    }
    assert!(
        fallos.is_empty(),
        "{} fallos:\n{}",
        fallos.len(),
        fallos.join("\n")
    );
}
