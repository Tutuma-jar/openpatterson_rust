//! Lector propio de la imagen del disco: cue/bin de una pista MODE2/2352 e ISO 9660 (directorios y archivos).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Disco {
    bin: Mutex<File>,
}

impl Disco {
    /// Abre un `.cue` (su `FILE`) o directamente el `.bin`.
    pub fn abrir(ruta: &Path) -> Result<Disco, String> {
        let bin: PathBuf = if ruta
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cue"))
        {
            let cue =
                std::fs::read_to_string(ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
            let linea = cue
                .lines()
                .find(|l| l.trim_start().starts_with("FILE"))
                .ok_or("cue sin FILE")?;
            let a = linea.find('"').ok_or("FILE sin comillas")?;
            let b = linea[a + 1..].find('"').ok_or("FILE sin comillas")?;
            ruta.parent()
                .unwrap_or(Path::new("."))
                .join(&linea[a + 1..a + 1 + b])
        } else {
            ruta.to_path_buf()
        };
        let f = File::open(&bin).map_err(|e| format!("{}: {e}", bin.display()))?;
        Ok(Disco { bin: Mutex::new(f) })
    }

    /// Los 2048 bytes de datos del sector `lba` (modo 2, forma 1: tras 12 de sincronía, 4 de cabecera y 8 de
    /// subcabecera).
    pub fn sector(&self, lba: u32, buf: &mut [u8]) {
        let mut f = self.bin.lock().unwrap();
        let r = f
            .seek(SeekFrom::Start(lba as u64 * 2352 + 24))
            .and_then(|_| f.read_exact(&mut buf[..2048]));
        if r.is_err() {
            buf[..2048].fill(0);
        }
    }

    /// Busca un archivo por su ruta (`\DIR\ARCHIVO.EXT;1`, sin distinguir mayúsculas): (sector, tamaño).
    pub fn buscar(&self, ruta: &str) -> Option<(u32, u32)> {
        let mut pvd = [0u8; 2048];
        self.sector(16, &mut pvd);
        if &pvd[1..6] != b"CD001" {
            return None;
        }
        let raiz = &pvd[156..190];
        let (mut lba, mut tam) = (u32_le(&raiz[2..]), u32_le(&raiz[10..]));
        let partes: Vec<&str> = ruta.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
        for (n, parte) in partes.iter().enumerate() {
            let quiere = parte.split(';').next().unwrap().to_ascii_uppercase();
            let mut hallado = None;
            let mut s = [0u8; 2048];
            for k in 0..tam.div_ceil(2048) {
                self.sector(lba + k, &mut s);
                let mut o = 0usize;
                while o < 2048 && s[o] != 0 {
                    let len = s[o] as usize;
                    let nl = s[o + 32] as usize;
                    let nombre = String::from_utf8_lossy(&s[o + 33..o + 33 + nl]).to_string();
                    let nombre = nombre.split(';').next().unwrap().to_ascii_uppercase();
                    if nombre == quiere {
                        hallado = Some((u32_le(&s[o + 2..]), u32_le(&s[o + 10..])));
                        break;
                    }
                    o += len;
                }
                if hallado.is_some() {
                    break;
                }
            }
            let (l, t) = hallado?;
            if n + 1 == partes.len() {
                return Some((l, t));
            }
            lba = l;
            tam = t;
        }
        None
    }

    /// Lee un archivo entero.
    pub fn leer(&self, ruta: &str) -> Option<Vec<u8>> {
        let (lba, tam) = self.buscar(ruta)?;
        let mut v = vec![0u8; (tam as usize).div_ceil(2048) * 2048];
        for (k, trozo) in v.chunks_mut(2048).enumerate() {
            self.sector(lba + k as u32, trozo);
        }
        v.truncate(tam as usize);
        Some(v)
    }
}

fn bcd(v: u32) -> u8 {
    (((v / 10) << 4) | (v % 10)) as u8
}

fn de_bcd(v: u8) -> u32 {
    (v >> 4) as u32 * 10 + (v & 15) as u32
}

/// Sector lógico a posición del CD (minuto, segundo, sector en BCD), con los 150 sectores de la pausa inicial.
pub fn a_msf(lba: u32) -> [u8; 3] {
    let n = lba + 150;
    [bcd(n / (75 * 60)), bcd((n / 75) % 60), bcd(n % 75)]
}

/// Posición del CD a sector lógico.
pub fn de_msf(p: [u8; 3]) -> u32 {
    (de_bcd(p[0]) * 60 + de_bcd(p[1])) * 75 + de_bcd(p[2]) - 150
}

fn u32_le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn posiciones() {
        assert_eq!(super::a_msf(16), [0x00, 0x02, 0x16]);
        assert_eq!(super::de_msf(super::a_msf(16)), 16);
        assert_eq!(super::de_msf(super::a_msf(123_456)), 123_456);
    }
}
