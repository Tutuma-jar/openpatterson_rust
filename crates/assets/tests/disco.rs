//! Pasa todos los archivos del disco real por sus parsers (README §7.4: cada parser lee el disco completo
//! sin errores). La imagen se indica en `OPENPATTERSON_DISC` (un `.cue`, `.bin` o `.iso`); sin la
//! variable, la prueba se salta: el repositorio no contiene datos del disco.

use assets::tsp::{NodeKind, Tsp};
use assets::{Format, exe::Exe, gfx, rsc::Rsc, sst, taf::Taf, tim, vab::Vab, vb};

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
        Format::Tsp => tsp(&Tsp::parse(data).map_err(e)?)?,
        Format::Sst => {
            let recs = sst::parse(data).map_err(e)?;
            if recs.first().map(sst::Record::kind) != Some(1) {
                return Err("el guion no empieza por una pantalla".into());
            }
        }
        Format::Gfx => {
            let m = gfx::Model::parse(data).map_err(e)?;
            if m.anims.is_empty() || m.faces.is_empty() {
                return Err("modelo sin animaciones o sin caras".into());
            }
        }
        Format::Exe => {
            let exe = Exe::parse(data).map_err(e)?;
            let entry = exe.entry().ok_or("overlay desconocido")?;
            if exe.image().offset(entry).is_none() {
                return Err(format!("entrada 0x{entry:08X} fuera de la imagen"));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Coherencia de un compartimento: índices dentro de sus tablas, un color por vértice y zona presente.
fn tsp(t: &Tsp) -> Result<(), String> {
    let nv = t.vertices.len();
    if t.header.num_nodes as usize != t.nodes.len() {
        return Err(format!("{} nodos de {}", t.nodes.len(), t.header.num_nodes));
    }
    if t.colors.len() != nv {
        return Err(format!("{} colores para {nv} vértices", t.colors.len()));
    }
    if let Some(f) = t
        .faces
        .iter()
        .find(|f| f.verts.iter().any(|&v| v as usize >= nv))
    {
        return Err(format!("cara {:?} con {nv} vértices", f.verts));
    }
    let leaves: usize = t
        .nodes
        .iter()
        .map(|n| match &n.kind {
            NodeKind::Leaf { faces } => faces.len(),
            NodeKind::Internal { .. } => 0,
        })
        .sum();
    if leaves != t.faces.len() || t.header.max_faces < leaves as i32 {
        return Err(format!(
            "{leaves} caras en hojas, {} caras, maxFaces {}",
            t.faces.len(),
            t.header.max_faces
        ));
    }
    for a in &t.tex_anims {
        if a.faces.iter().any(|&f| f as usize >= t.faces.len()) {
            return Err(format!("textura animada {} con caras fuera", a.id));
        }
    }
    let z = t.zone.as_ref().ok_or("sin zona de colisión")?;
    if z.indices.iter().any(|&i| i as usize >= z.tris.len()) {
        return Err("índice de zona fuera de los triángulos".into());
    }
    for tri in &z.tris {
        if tri.verts.iter().any(|&v| v as usize >= z.vertices.len())
            || tri.normal as usize >= z.normals.len()
        {
            return Err(format!("triángulo de zona {tri:?} fuera"));
        }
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
