//! Escritura de los formatos estándar de salida: PNG, WAV, OBJ y JSON.

use std::fs;
use std::io::{BufWriter, Write};
use std::path::Path;

/// Resultado de una exportación: el error va como texto para el informe.
pub type Res<T = ()> = Result<T, String>;

fn crear(path: &Path) -> Res<BufWriter<fs::File>> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let f = fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(BufWriter::new(f))
}

/// Escribe bytes tal cual.
pub fn bytes(path: &Path, data: &[u8]) -> Res {
    let mut w = crear(path)?;
    w.write_all(data).map_err(|e| e.to_string())
}

/// Escribe texto.
pub fn texto(path: &Path, s: &str) -> Res {
    bytes(path, s.as_bytes())
}

/// Escribe un JSON con sangría.
pub fn json(path: &Path, v: &serde_json::Value) -> Res {
    let s = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    texto(path, &s)
}

/// Escribe una imagen RGBA de 8 bits a PNG.
pub fn png(path: &Path, width: usize, height: usize, rgba: &[u8]) -> Res {
    if width == 0 || height == 0 {
        return Err("imagen vacía".into());
    }
    let w = crear(path)?;
    let mut enc = png::Encoder::new(w, width as u32, height as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(rgba).map_err(|e| e.to_string())
}

/// Escribe PCM de 16 bits (intercalado si hay varios canales) a WAV.
pub fn wav(path: &Path, rate: u32, channels: u16, pcm: &[i16]) -> Res {
    let mut w = crear(path)?;
    let data_len = (pcm.len() * 2) as u32;
    let block = channels as u32 * 2;
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + data_len).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes());
    h.extend_from_slice(&channels.to_le_bytes());
    h.extend_from_slice(&rate.to_le_bytes());
    h.extend_from_slice(&(rate * block).to_le_bytes());
    h.extend_from_slice(&(block as u16).to_le_bytes());
    h.extend_from_slice(&16u16.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data_len.to_le_bytes());
    w.write_all(&h).map_err(|e| e.to_string())?;
    let body: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
    w.write_all(&body).map_err(|e| e.to_string())
}

/// Una malla de triángulos para OBJ: posiciones con color opcional, coordenadas de textura y caras
/// (índices desde 0 en posiciones y en coordenadas).
#[derive(Default)]
pub struct Obj {
    pub positions: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Por cara: tres índices de posición y, si hay, tres de coordenadas de textura.
    pub faces: Vec<([usize; 3], Option<[usize; 3]>)>,
}

impl Obj {
    pub fn write(&self, path: &Path) -> Res {
        let mut s = String::new();
        use std::fmt::Write as _;
        for (i, p) in self.positions.iter().enumerate() {
            // Ejes del juego: Y hacia abajo. Se invierte para los visores habituales.
            let _ = write!(s, "v {} {} {}", p[0], -p[1], p[2]);
            if let Some(c) = self.colors.get(i) {
                let _ = write!(s, " {:.3} {:.3} {:.3}", c[0], c[1], c[2]);
            }
            s.push('\n');
        }
        for t in &self.uvs {
            let _ = writeln!(s, "vt {} {}", t[0], 1.0 - t[1]);
        }
        for (v, t) in &self.faces {
            // Al invertir Y cambia el sentido de giro: se escribe al revés.
            match t {
                Some(t) => {
                    let _ = writeln!(
                        s,
                        "f {}/{} {}/{} {}/{}",
                        v[2] + 1,
                        t[2] + 1,
                        v[1] + 1,
                        t[1] + 1,
                        v[0] + 1,
                        t[0] + 1
                    );
                }
                None => {
                    let _ = writeln!(s, "f {} {} {}", v[2] + 1, v[1] + 1, v[0] + 1);
                }
            }
        }
        texto(path, &s)
    }
}
