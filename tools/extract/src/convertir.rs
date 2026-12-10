//! Conversión de cada formato del juego a formatos estándar.
//!
//! Cada función recibe los bytes de un archivo (o de una entrada de un `.RSC`) y la carpeta donde dejar
//! lo convertido, y devuelve cuántos archivos escribió.

use std::path::{Path, PathBuf};

use assets::Format;
use assets::rsc::Rsc;
use assets::taf::Taf;
use assets::tim::{Tim, Vram};
use assets::vab::Vab;
use serde_json::json;

use crate::salida::{self, Res};

/// Opciones de la conversión.
#[derive(Debug, Clone, Default)]
pub struct Opciones {
    /// No decodificar los fotogramas de los vídeos (lo más lento).
    pub sin_video: bool,
}

/// Una ruta del disco o de un `.RSC` (`DATA\MSN1\1_1.BSD`, `global\sound\shell.vab`) como ruta local.
pub fn ruta_local(base: &Path, ruta: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for parte in ruta
        .split(['\\', '/'])
        .filter(|s| !s.is_empty() && *s != "..")
    {
        p.push(parte);
    }
    p
}

/// Convierte un archivo según su formato. `dir` es la carpeta propia del archivo.
pub fn convertir(ruta: &str, data: &[u8], dir: &Path, opts: &Opciones) -> Res<usize> {
    let e = |e: assets::Error| e.to_string();
    match Format::from_path(ruta) {
        Format::Tim => {
            let (tim, _) = Tim::parse(data).map_err(e)?;
            tim_png(&tim, &dir.join("imagen"))
        }
        Format::Rsc => rsc(data, dir, opts),
        Format::Taf => taf(data, dir),
        Format::Vab => {
            let vab = Vab::parse(data).map_err(e)?;
            vab_wav(&vab, dir)
        }
        Format::Vb => {
            let pcm = assets::vb::decode(data);
            salida::wav(&dir.join("musica.wav"), assets::vb::SAMPLE_RATE, 1, &pcm)?;
            Ok(1)
        }
        Format::Tsp => tsp(data, dir),
        Format::Bsd => bsd(data, dir),
        Format::Sst => {
            let recs = assets::sst::parse(data).map_err(e)?;
            salida::texto(
                &dir.join("guion.txt"),
                &format!(
                    "{recs:#?}
"
                ),
            )?;
            Ok(1)
        }
        Format::Gfx => gfx(data, dir),
        Format::Exe => exe(data, dir),
        _ => Ok(0),
    }
}

/// Coordenadas de textura de la PlayStation (0–255 dentro de la página) a OBJ.
fn uv(t: [u8; 2]) -> [f32; 2] {
    [t[0] as f32 / 255.0, t[1] as f32 / 255.0]
}

fn tsp(data: &[u8], dir: &Path) -> Res<usize> {
    use assets::tsp::{NodeKind, Tsp};
    let tsp = Tsp::parse(data).map_err(|e| e.to_string())?;
    let mut obj = salida::Obj::default();
    for (v, c) in tsp
        .vertices
        .iter()
        .zip(tsp.colors.iter().map(Some).chain(std::iter::repeat(None)))
    {
        obj.positions.push([v.x as f32, v.y as f32, v.z as f32]);
        if let Some(c) = c {
            obj.colors
                .push([c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0]);
        }
    }
    if obj.colors.len() != obj.positions.len() {
        obj.colors.clear();
    }
    for f in &tsp.faces {
        let t0 = obj.uvs.len();
        obj.uvs.extend(f.tex.uv.iter().map(|&t| uv(t)));
        obj.faces
            .push((f.verts.map(|i| i as usize), Some([t0, t0 + 1, t0 + 2])));
    }
    obj.write(&dir.join("geometria.obj"))?;
    let mut n = 1;

    if let Some(z) = &tsp.zone {
        let zona = salida::Obj {
            positions: z
                .vertices
                .iter()
                .map(|v| [v.x as f32, v.y as f32, v.z as f32])
                .collect(),
            faces: z
                .tris
                .iter()
                .map(|t| (t.verts.map(|i| i as usize), None))
                .collect(),
            ..Default::default()
        };
        zona.write(&dir.join("colision.obj"))?;
        n += 1;
    }

    let hojas = tsp
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Leaf { .. }))
        .count();
    salida::json(
        &dir.join("resumen.json"),
        &json!({
            "version": tsp.header.version,
            "nodos": tsp.nodes.len(),
            "hojas": hojas,
            "caras": tsp.faces.len(),
            "vertices": tsp.vertices.len(),
            "texturas_animadas": tsp.tex_anims.iter().map(|t| json!({
                "id": t.id,
                "modo": format!("{:?}", t.mode),
                "caras": t.faces.len(),
                "fotogramas": t.frames.len(),
            })).collect::<Vec<_>>(),
            "zona": tsp.zone.as_ref().map(|z| json!({
                "rectangulo": [z.x0, z.z0, z.x1, z.z1],
                "nodos": z.nodes.len(),
                "triangulos": z.tris.len(),
            })),
        }),
    )?;
    Ok(n + 1)
}

/// Los guiones desensamblados (`assets::bsd::guion`).
fn guiones(t: &assets::bsd::MsgTable) -> String {
    let mut s = format!(
        "{} mensajes
",
        t.count
    );
    for (i, g) in t.scripts.iter().enumerate() {
        if let Some(g) = g {
            s += &format!(
                "
guion {i} (0x{:X})
",
                g.offset
            );
            s += &assets::bsd::guion::listado(g);
        }
    }
    s
}

fn bsd(data: &[u8], dir: &Path) -> Res<usize> {
    let bsd = assets::bsd::Bsd::parse(data).map_err(|e| e.to_string())?;
    let mut n = 0;
    // Las secciones legibles, como texto (los campos de cada estructura, con sus nombres).
    let secciones: [(&str, String); 6] = [
        ("escena.txt", format!("{:#?}", bsd.scene)),
        ("entidades.txt", format!("{:#?}", bsd.entities)),
        ("puntos.txt", format!("{:#?}", bsd.points)),
        ("propiedades.txt", format!("{:#?}", bsd.property_sets)),
        (
            "guiones.txt",
            bsd.msg_table.as_ref().map(guiones).unwrap_or_default(),
        ),
        ("caminos.txt", format!("{:#?}", bsd.paths)),
    ];
    for (nombre, texto) in &secciones {
        salida::texto(&dir.join(nombre), texto)?;
        n += 1;
    }
    let mut modelos = Vec::new();
    for (i, def) in bsd.obj_defs.iter().enumerate() {
        let nombre = format!("{i:03}_{:08X}", def.id);
        if let Some(mesh) = def.mesh() {
            if !mesh.faces.is_empty() {
                let mut obj = salida::Obj {
                    positions: mesh
                        .positions
                        .iter()
                        .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
                        .collect(),
                    ..Default::default()
                };
                if mesh.colors.len() == mesh.positions.len() {
                    obj.colors = mesh
                        .colors
                        .iter()
                        .map(|c| {
                            let b = c.to_le_bytes();
                            [
                                b[0] as f32 / 255.0,
                                b[1] as f32 / 255.0,
                                b[2] as f32 / 255.0,
                            ]
                        })
                        .collect();
                }
                for f in &mesh.faces {
                    let t0 = obj.uvs.len();
                    obj.uvs.extend(f.uv.iter().map(|&t| uv(t)));
                    obj.faces
                        .push((f.verts.map(|i| i as usize), Some([t0, t0 + 1, t0 + 2])));
                }
                obj.write(&dir.join("modelos").join(format!("{nombre}.obj")))?;
                n += 1;
            }
        }
        modelos.push(json!({
            "indice": i,
            "id": format!("0x{:08X}", def.id),
            "tipo": def.kind,
            "padre": def.parent_id,
            "animaciones": def.anim.as_ref().map(Vec::len),
        }));
    }
    salida::json(
        &dir.join("resumen.json"),
        &json!({
            "escena": bsd.scene.name,
            "partes": bsd.parts,
            "modelos": modelos,
            "animaciones": bsd.anims.len(),
            "fotogramas": bsd.anim_keys.len(),
            "huesos": bsd.bones.len(),
            "mallas_con_esqueleto": bsd.skin_meshes.len(),
            "entidades": bsd.entities.as_ref().map(|e| e.list.len()),
            "caminos": bsd.paths.len(),
        }),
    )?;
    Ok(n + 1)
}

fn gfx(data: &[u8], dir: &Path) -> Res<usize> {
    let m = assets::gfx::Model::parse(data).map_err(|e| e.to_string())?;
    let mut n = 0;
    // Un OBJ por fotograma de cada animación (la animación es por vértice).
    for (a, anim) in m.anims.iter().enumerate() {
        for (f, frame) in anim.frames.iter().enumerate() {
            let mut obj = salida::Obj {
                positions: frame
                    .iter()
                    .map(|v| [v.x as f32, v.y as f32, v.z as f32])
                    .collect(),
                ..Default::default()
            };
            for face in &m.faces {
                let t0 = obj.uvs.len();
                obj.uvs.extend(face.uv.iter().map(|&t| uv(t)));
                obj.faces
                    .push((face.verts.map(|i| i as usize), Some([t0, t0 + 1, t0 + 2])));
            }
            obj.write(
                &dir.join(format!("anim_{a}").as_str())
                    .join(format!("{f:03}.obj")),
            )?;
            n += 1;
        }
    }
    Ok(n)
}

fn exe(data: &[u8], dir: &Path) -> Res<usize> {
    use assets::exe::Exe;
    let exe = Exe::parse(data).map_err(|e| e.to_string())?;
    let img = exe.image();
    let info = match &exe {
        Exe::Psx(e) => json!({
            "tipo": "PS-X EXE",
            "pc0": format!("0x{:08X}", e.pc0),
            "gp0": format!("0x{:08X}", e.gp0),
            "texto": format!("0x{:08X}", e.t_addr),
            "tamaño_texto": e.text.len(),
            "pila": format!("0x{:08X}", e.s_addr),
            "region": e.region,
        }),
        Exe::Overlay(o) => json!({
            "tipo": "overlay",
            "id": o.id,
            "clase": o.kind().map(|k| format!("{k:?}")),
            "carga": format!("0x{:08X}", img.base),
            "tamaño": o.data.len(),
            "entrada": exe.entry().map(|a| format!("0x{a:08X}")),
        }),
    };
    salida::json(&dir.join("cabecera.json"), &info)?;
    Ok(1)
}

/// Convierte un vídeo a partir de sus sectores en bruto de 2352 bytes.
pub fn convertir_str(raw: &[u8], dir: &Path, opts: &Opciones) -> Res<usize> {
    let e = |e: assets::Error| e.to_string();
    let movie = assets::movie::demux(raw).map_err(e)?;
    let mut n = 0;
    for t in &movie.audio {
        let pcm = t.decode().map_err(e)?;
        salida::wav(
            &dir.join(format!("audio_{}_{}.wav", t.file, t.channel)),
            pcm.rate,
            pcm.channels,
            &pcm.samples,
        )?;
        n += 1;
    }
    if !opts.sin_video {
        for f in &movie.frames {
            let rgba = f
                .decode()
                .map_err(|err| format!("fotograma {}: {err}", f.number))?;
            salida::png(
                &dir.join("fotogramas").join(format!("{:05}.png", f.number)),
                f.width as usize,
                f.height as usize,
                &rgba,
            )?;
            n += 1;
        }
    }
    salida::json(
        &dir.join("video.json"),
        &json!({
            "fotogramas": movie.frames.len(),
            "tamaño": movie.frames.first().map(|f| [f.width, f.height]),
            "incompletos": movie.incomplete,
            "audio": movie.audio.iter().map(|t| json!({
                "archivo": t.file,
                "canal": t.channel,
                "estereo": t.coding.stereo,
                "frecuencia": t.coding.rate,
                "bits": t.coding.bits,
            })).collect::<Vec<_>>(),
        }),
    )?;
    Ok(n + 1)
}

/// Un TIM a PNG: una imagen por paleta (`nombre_p0.png`…) o una sola si no tiene paletas.
fn tim_png(tim: &Tim, base: &Path) -> Res<usize> {
    let (w, h) = (tim.width(), tim.height());
    let paletas = tim.palettes();
    let nombre = base
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("imagen");
    if paletas <= 1 {
        salida::png(
            &base.with_file_name(format!("{nombre}.png")),
            w,
            h,
            &tim.to_rgba(0),
        )?;
        return Ok(1);
    }
    for p in 0..paletas {
        salida::png(
            &base.with_file_name(format!("{nombre}_p{p}.png")),
            w,
            h,
            &tim.to_rgba(p),
        )?;
    }
    Ok(paletas)
}

fn rsc(data: &[u8], dir: &Path, opts: &Opciones) -> Res<usize> {
    let rsc = Rsc::parse(data).map_err(|e| e.to_string())?;
    let mut n = 0;
    let mut indice = Vec::new();
    for entrada in &rsc.entries {
        let bytes = entrada.bytes(data);
        let local = ruta_local(dir, &entrada.name);
        salida::bytes(&local, bytes)?;
        n += 1;
        let sub = local.with_file_name(format!(
            "{}.conv",
            local.file_name().and_then(|f| f.to_str()).unwrap_or("x")
        ));
        n += convertir(&entrada.name, bytes, &sub, opts)
            .map_err(|err| format!("{}: {err}", entrada.name))?;
        indice.push(json!({
            "nombre": entrada.name,
            "desplazamiento": entrada.offset,
            "tamaño": entrada.size,
        }));
    }
    salida::json(
        &dir.join("indice.json"),
        &json!({ "nombre": rsc.name, "entradas": indice }),
    )?;
    Ok(n + 1)
}

fn taf(data: &[u8], dir: &Path) -> Res<usize> {
    let taf = Taf::parse(data).map_err(|e| e.to_string())?;
    let mut n = 0;
    let mut vram = Vram::new();
    for (i, tim) in taf.tims.iter().enumerate() {
        n += tim_png(tim, &dir.join("texturas").join(format!("{i:03}")))?;
        vram.put(tim);
    }
    salida::png(
        &dir.join("vram.png"),
        Vram::WIDTH,
        Vram::HEIGHT,
        &vram.to_rgba(),
    )?;
    n += 1;
    for (b, vab) in taf.banks.iter().enumerate() {
        n += vab_wav(vab, &dir.join(format!("banco_{b}")))?;
    }
    Ok(n)
}

fn vab_wav(vab: &Vab, dir: &Path) -> Res<usize> {
    for i in 0..vab.vags.len() {
        let pcm = vab.decode(i);
        salida::wav(
            &dir.join(format!("onda_{:03}.wav", i + 1)),
            vab.sample_rate(i),
            1,
            &pcm,
        )?;
    }
    let programas: Vec<_> = vab
        .programs
        .iter()
        .map(|p| {
            json!({
                "volumen": p.volume,
                "prioridad": p.priority,
                "modo": p.mode,
                "pan": p.pan,
                "tonos": p.tones.iter().map(|t| json!({
                    "onda": t.vag,
                    "nota_central": t.center,
                    "afinacion": t.shift,
                    "notas": [t.min_note, t.max_note],
                    "volumen": t.volume,
                    "pan": t.pan,
                    "adsr": [t.adsr1, t.adsr2],
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    salida::json(
        &dir.join("banco.json"),
        &json!({
            "version": vab.version,
            "id": vab.id,
            "volumen": vab.volume,
            "pan": vab.pan,
            "ondas": vab.vags.len(),
            "programas": programas,
        }),
    )?;
    Ok(vab.vags.len() + 1)
}
