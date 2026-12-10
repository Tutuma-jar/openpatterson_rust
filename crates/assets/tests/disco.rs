//! Pasa todos los archivos del disco real por sus parsers (README §7.4: cada parser lee el disco completo
//! sin errores). La imagen se indica en `OPENPATTERSON_DISC` (un `.cue`, `.bin` o `.iso`); sin la
//! variable, la prueba se salta: el repositorio no contiene datos del disco.

use assets::tsp::{NodeKind, Tsp};
use assets::{Format, bsd::Bsd, exe::Exe, gfx, movie, rsc::Rsc, sst, taf::Taf, tim, vab::Vab, vb};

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
        Format::Bsd => {
            let bsd = Bsd::parse(data).map_err(e)?;
            check_bsd(&bsd, data.len())?;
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

/// Separa un vídeo de sus sectores en bruto, descomprime todos los fotogramas y decodifica el audio.
/// Devuelve los fotogramas.
fn parse_str(raw: &[u8]) -> Result<usize, String> {
    let e = |e: assets::Error| e.to_string();
    let movie = movie::demux(raw).map_err(e)?;
    if movie.frames.is_empty() || movie.audio.is_empty() {
        return Err("vídeo sin fotogramas o sin audio".into());
    }
    if movie.incomplete != 0 {
        return Err(format!("{} fotogramas incompletos", movie.incomplete));
    }
    for f in &movie.frames {
        if (f.width, f.height) != (320, 240) {
            return Err(format!(
                "fotograma {} de {}×{}",
                f.number, f.width, f.height
            ));
        }
        let rgba = f
            .decode()
            .map_err(|err| format!("fotograma {}: {err}", f.number))?;
        assert_eq!(rgba.len(), 320 * 240 * 4);
    }
    for t in &movie.audio {
        let pcm = t.decode().map_err(e)?;
        if pcm.samples.is_empty() {
            return Err("pista de audio vacía".into());
        }
    }
    Ok(movie.frames.len())
}

/// Coherencia de una escena: los índices caen dentro de sus tablas.
fn check_bsd(b: &Bsd, len: usize) -> Result<(), String> {
    let fail = |what: String| Err(what);
    if b.num_defs as usize != b.obj_defs.len() || b.obj_defs.len() != b.parts.len() + 1 {
        return fail(format!(
            "{} ObjDef con {} partes",
            b.obj_defs.len(),
            b.parts.len()
        ));
    }
    if b.parts.last().is_none_or(|&p| (p as usize) < len - 0x800) {
        return fail("la última parte no cubre el archivo".into());
    }
    for a in &b.anims {
        if a.frames(&b.anim_keys).len() != a.num_frames as usize && a.first_key.is_some() {
            return fail("animación con fotogramas fuera".into());
        }
    }
    for k in &b.anim_keys {
        if k.quats
            .as_ref()
            .is_some_and(|q| q.len() != k.num_joints as usize)
        {
            return fail("cuaterniones de menos".into());
        }
    }
    let nb = b.bones.len();
    if b.bones
        .iter()
        .any(|x| x.child.is_some_and(|c| c >= nb) || x.sibling.is_some_and(|c| c >= nb))
    {
        return fail("hueso fuera".into());
    }
    for (i, d) in b.obj_defs.iter().enumerate() {
        let bad = d.skin_mesh.is_some_and(|k| k >= b.skin_meshes.len())
            || d.skin_verts.is_some_and(|k| k >= b.skin_vert_sets.len())
            || d.bones.is_some_and(|k| k >= nb)
            || d.anim
                .iter()
                .flatten()
                .flatten()
                .any(|&k| k >= b.anims.len());
        if bad {
            return fail(format!("ObjDef {i}: índice de sección fuera"));
        }
        let nv = d.verts.len();
        let tris = d
            .tris
            .iter()
            .chain(d.tris_first.iter())
            .flatten()
            .map(|t| t.verts);
        let colored = d.tris_colored.iter().flatten().copied();
        if nv > 0
            && tris
                .chain(colored)
                .any(|t| t.iter().any(|&v| v as usize >= nv))
        {
            return fail(format!("ObjDef {i}: vértice fuera"));
        }
        if let Some(m) = d.mesh() {
            if m.faces
                .iter()
                .any(|f| f.verts.iter().any(|&v| v as usize >= m.positions.len()))
            {
                return fail(format!("ObjDef {i}: malla con vértice fuera"));
            }
        }
        if let Some(p) = d.parent_id {
            if b.obj_def(p).is_none() && !b.scene.name.is_empty() {
                return fail(format!("ObjDef {i}: padre {p:X} que no está"));
            }
        }
    }
    if let Some(mt) = &b.msg_table {
        for s in mt.scripts.iter().flatten() {
            if s.handlers
                .iter()
                .any(|&(_, pos)| pos as usize >= s.bytes.len())
            {
                return fail(format!("guion 0x{:X}: manejador fuera", s.offset));
            }
        }
    }
    if let Some(ps) = &b.property_sets {
        let n = b.entities.as_ref().map_or(0, |e| e.list.len());
        if ps
            .iter()
            .flat_map(|p| &p.ents)
            .any(|&e| e < 0 || e as usize >= n)
        {
            return fail("conjunto de propiedades con una entidad fuera".into());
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
    let (mut videos, mut fotogramas) = (0, 0);
    for (path, entry) in disc.files() {
        if Format::from_path(&path) == Format::Str {
            let raw = disc.read_file_raw(&entry).expect("leer del disco");
            match parse_str(&raw) {
                Ok(n) => {
                    videos += 1;
                    fotogramas += n;
                }
                Err(err) => fallos.push(format!("{path}: {err}")),
            }
            continue;
        }
        let data = disc.read_entry(&entry).expect("leer del disco");
        if let Err(err) = parse(&path, &data) {
            fallos.push(format!("{path}: {err}"));
        }
    }
    eprintln!("{videos} vídeos, {fotogramas} fotogramas");
    assert!(
        fallos.is_empty(),
        "{} fallos:\n{}",
        fallos.len(),
        fallos.join("\n")
    );
}

/// La tabla de armas de LEVEL.BIN, con los valores de `g_Weapons` que da el decomp (research Z11,
/// AQ3: cadencia, cargador, reserva, daño en 16.16 y banderas de cada arma).
#[test]
fn tabla_de_armas() {
    use assets::armas::{PickupEffect, Tables, wpn};
    let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
        eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
        return;
    };
    let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
    let data = disc.read_file("LEVEL.BIN").expect("leer LEVEL.BIN");
    let ov = assets::exe::Overlay::parse(&data).expect("overlay");
    let t = Tables::read(&ov.image()).expect("tablas");
    let esperado: [(i16, i16, i16, i32, u16); 13] = [
        (12, 8, 999, 0x18000, 0xC),
        (4, 32, 999, 0x13333, 0x8),
        (-15, 1, 99, 0x1E0000, 0xA),
        (-60, 1, 99, 0xA0000, 0),
        (25, 8, 99, 0x20000, 0x8),
        (50, 5, 999, 0x50000, 0x8),
        (2, 20, 999, 0x13333, 0x8),
        (-45, 0, 0, 0, 0x1),
        (12, 7, 999, 0x18000, 0xC),
        (12, 7, 999, 0x18000, 0x1C),
        (-60, 1, 99, 0xA0000, 0),
        (3, 20, 999, 0x38000, 0x8),
        (20, 8, 999, 0x28000, 0x8),
    ];
    for (i, (w, e)) in t.weapons.iter().zip(esperado).enumerate() {
        assert_eq!(
            (w.fire_delay, w.clip_size, w.ammo_max, w.damage, w.flags),
            e,
            "arma {i}"
        );
    }
    assert_eq!(t.weapons[wpn::SMG].ammo_text, "SMG ROUNDS");
    assert_eq!(t.health_texts[1], "FIRST AID KIT");
    assert_eq!(t.pickups[0].effect, PickupEffect::Health(0));
    assert_eq!(t.pickups[14].effect, PickupEffect::Ammo(wpn::GARAND as u8));
    assert_eq!(t.pickups[15].effect, PickupEffect::Message);
}
