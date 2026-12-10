//! Lectura del disco de Medal of Honor: la imagen (`.cue`/`.bin` o `.iso`), sus sectores y el sistema de
//! archivos ISO9660.
//!
//! No conoce ningún formato del juego: entrega bytes de archivos ([`Disc::read_file`]) y, para los
//! vídeos, sectores en bruto con su audio XA ([`Disc::read_file_raw`]). Los formatos están en `assets`.

pub mod cue;
mod image;
mod iso;

use std::fmt;
use std::io::{Read, Seek};

pub use image::{DATA, DATA_FORM2, Image, Layout, RAW, SectorMode};
pub use iso::Entry;

/// Errores al leer el disco.
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    /// No se encontró un sistema de archivos ISO9660 en la imagen.
    NotAnImage,
    /// La imagen solo tiene datos Form 1 (`.iso`), no sectores en bruto.
    NoRawSectors,
    /// Sector fuera de la imagen.
    OutOfRange(u32),
    /// Se pidieron datos Form 1 de un sector Form 2.
    Form2(u32),
    /// Registro de directorio no válido en este sector.
    BadDirectory(u32),
    /// La ruta no existe en el disco.
    NotFound(String),
    /// La ruta es un directorio.
    IsDirectory(String),
    /// Hoja `.cue` no válida.
    Cue(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "error de lectura: {e}"),
            Error::NotAnImage => write!(f, "no es una imagen de disco ISO9660"),
            Error::NoRawSectors => write!(
                f,
                "la imagen no tiene sectores en bruto (hace falta un .bin)"
            ),
            Error::OutOfRange(lba) => write!(f, "sector {lba} fuera de la imagen"),
            Error::Form2(lba) => write!(f, "el sector {lba} es Form 2"),
            Error::BadDirectory(lba) => write!(f, "directorio no válido en el sector {lba}"),
            Error::NotFound(p) => write!(f, "no existe en el disco: {p}"),
            Error::IsDirectory(p) => write!(f, "es un directorio: {p}"),
            Error::Cue(e) => write!(f, "hoja .cue no válida: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

/// Un disco abierto: la imagen y su árbol de archivos.
pub struct Disc<R> {
    image: Image<R>,
    root: Entry,
}

impl<R: Read + Seek> Disc<R> {
    /// Abre una imagen (`.bin` de 2352 o `.iso` de 2048) y lee su árbol de directorios.
    pub fn open(source: R) -> Result<Self, Error> {
        let mut image = Image::new(source)?;
        let root = iso::read_tree(&mut image)?;
        Ok(Disc { image, root })
    }

    pub fn image(&mut self) -> &mut Image<R> {
        &mut self.image
    }

    /// El directorio raíz.
    pub fn root(&self) -> &Entry {
        &self.root
    }

    /// Busca una ruta (`DATA\MSN1\LVL1\1_1.BSD`, sin distinguir mayúsculas; admite `/` y `;1`).
    pub fn find(&self, path: &str) -> Option<&Entry> {
        iso::find(&self.root, path)
    }

    /// Todos los archivos (no directorios) con su ruta completa (`DATA\GLOBAL.RSC`), en el orden del disco.
    pub fn files(&self) -> Vec<(String, Entry)> {
        fn walk(dir: &Entry, prefix: &str, out: &mut Vec<(String, Entry)>) {
            for e in dir.children.iter().flatten() {
                let path = if prefix.is_empty() {
                    e.name.clone()
                } else {
                    format!("{prefix}\\{}", e.name)
                };
                if e.is_dir() {
                    walk(e, &path, out);
                } else {
                    out.push((
                        path,
                        Entry {
                            children: None,
                            ..e.clone()
                        },
                    ));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root, "", &mut out);
        out
    }

    /// Lee un archivo completo (datos Form 1), recortado a su tamaño.
    pub fn read_file(&mut self, path: &str) -> Result<Vec<u8>, Error> {
        let entry = self
            .find(path)
            .ok_or_else(|| Error::NotFound(path.to_string()))?
            .clone();
        if entry.is_dir() {
            return Err(Error::IsDirectory(path.to_string()));
        }
        self.read_entry(&entry)
    }

    /// Lee los datos Form 1 de una entrada.
    pub fn read_entry(&mut self, entry: &Entry) -> Result<Vec<u8>, Error> {
        let mut out = Vec::with_capacity(entry.sectors() as usize * DATA);
        let mut buf = [0u8; DATA];
        for s in 0..entry.sectors() {
            self.image.read_data(entry.lba + s, &mut buf)?;
            out.extend_from_slice(&buf);
        }
        out.truncate(entry.size as usize);
        Ok(out)
    }

    /// Lee los sectores en bruto de una entrada (2352 bytes cada uno), para los vídeos con audio XA.
    pub fn read_file_raw(&mut self, entry: &Entry) -> Result<Vec<u8>, Error> {
        let mut out = Vec::with_capacity(entry.sectors() as usize * RAW);
        let mut buf = [0u8; RAW];
        for s in 0..entry.sectors() {
            self.image.read_raw(entry.lba + s, &mut buf)?;
            out.extend_from_slice(&buf);
        }
        Ok(out)
    }
}

/// Abre una imagen desde un archivo de escritorio: una hoja `.cue` (abre su `.bin`), un `.bin` o un `.iso`.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_path(path: &std::path::Path) -> Result<Disc<std::io::BufReader<std::fs::File>>, Error> {
    let is_cue = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cue"));
    let image_path = if is_cue {
        let cue = cue::parse(&std::fs::read_to_string(path)?)?;
        if cue.mode != "MODE2/2352" && cue.mode != "MODE1/2352" && cue.mode != "MODE1/2048" {
            return Err(Error::Cue(format!(
                "modo de pista no admitido: {}",
                cue.mode
            )));
        }
        path.parent()
            .unwrap_or(std::path::Path::new("."))
            .join(cue.file)
    } else {
        path.to_path_buf()
    };
    let file = std::fs::File::open(image_path)?;
    Disc::open(std::io::BufReader::new(file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Registro de directorio ISO9660 mínimo.
    fn record(name: &[u8], lba: u32, size: u32, dir: bool) -> Vec<u8> {
        let mut len = 33 + name.len();
        len += len % 2;
        let mut r = vec![0u8; len];
        r[0] = len as u8;
        r[2..6].copy_from_slice(&lba.to_le_bytes());
        r[6..10].copy_from_slice(&lba.to_be_bytes());
        r[10..14].copy_from_slice(&size.to_le_bytes());
        r[14..18].copy_from_slice(&size.to_be_bytes());
        r[25] = if dir { 2 } else { 0 };
        r[32] = name.len() as u8;
        r[33..33 + name.len()].copy_from_slice(name);
        r
    }

    /// Un ISO de 24 sectores: raíz en 18 con `A.TXT` (sector 20) y `SUB` (sector 19) con `B.BIN`, de dos
    /// sectores (21–22).
    fn iso() -> Vec<u8> {
        let mut img = vec![0u8; 24 * DATA];
        let s = |n: usize| n * DATA;
        img[s(16)] = 1;
        img[s(16) + 1..s(16) + 6].copy_from_slice(b"CD001");
        let root = record(&[0], 18, DATA as u32, true);
        img[s(16) + 156..s(16) + 156 + root.len()].copy_from_slice(&root);
        img[s(17)] = 255;
        img[s(17) + 1..s(17) + 6].copy_from_slice(b"CD001");

        let mut dir = Vec::new();
        dir.extend(record(&[0], 18, DATA as u32, true));
        dir.extend(record(&[1], 18, DATA as u32, true));
        dir.extend(record(b"A.TXT;1", 20, 5, false));
        dir.extend(record(b"SUB", 19, DATA as u32, true));
        img[s(18)..s(18) + dir.len()].copy_from_slice(&dir);

        let mut sub = Vec::new();
        sub.extend(record(&[0], 19, DATA as u32, true));
        sub.extend(record(&[1], 18, DATA as u32, true));
        sub.extend(record(b"B.BIN;1", 21, DATA as u32 + 3, false));
        img[s(19)..s(19) + sub.len()].copy_from_slice(&sub);

        img[s(20)..s(20) + 5].copy_from_slice(b"hola!");
        img[s(21)] = 0xAA;
        img[s(22)..s(22) + 3].copy_from_slice(&[1, 2, 3]);
        img
    }

    /// Convierte una imagen de 2048 en una de 2352 con sectores Mode 2 Form 1.
    fn to_raw(iso: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for chunk in iso.chunks(DATA) {
            let mut raw = [0u8; RAW];
            raw[1..11].fill(0xFF);
            raw[15] = 2;
            raw[24..24 + DATA].copy_from_slice(chunk);
            out.extend_from_slice(&raw);
        }
        out
    }

    fn comprobar<R: Read + Seek>(disc: &mut Disc<R>) {
        let files: Vec<String> = disc.files().into_iter().map(|(p, _)| p).collect();
        assert_eq!(files, ["A.TXT", "SUB\\B.BIN"]);
        assert_eq!(disc.read_file("a.txt").unwrap(), b"hola!");
        let b = disc.read_file("/sub/B.BIN;1").unwrap();
        assert_eq!(b.len(), DATA + 3);
        assert_eq!(b[0], 0xAA);
        assert_eq!(&b[DATA..], [1, 2, 3]);
        assert!(matches!(disc.read_file("NADA"), Err(Error::NotFound(_))));
        assert!(matches!(disc.read_file("SUB"), Err(Error::IsDirectory(_))));
    }

    #[test]
    fn iso_de_2048() {
        let mut disc = Disc::open(Cursor::new(iso())).unwrap();
        assert_eq!(disc.image().layout(), Layout::Cooked);
        comprobar(&mut disc);
        let e = disc.find("A.TXT").unwrap().clone();
        assert!(matches!(disc.read_file_raw(&e), Err(Error::NoRawSectors)));
    }

    #[test]
    fn bin_de_2352() {
        let mut disc = Disc::open(Cursor::new(to_raw(&iso()))).unwrap();
        assert_eq!(disc.image().layout(), Layout::Raw);
        comprobar(&mut disc);
        let e = disc.find("A.TXT").unwrap().clone();
        let raw = disc.read_file_raw(&e).unwrap();
        assert_eq!(raw.len(), RAW);
        assert_eq!(&raw[24..29], b"hola!");
    }

    #[test]
    fn no_es_imagen() {
        assert!(matches!(
            Disc::open(Cursor::new(vec![0u8; 20 * DATA])),
            Err(Error::NotAnImage)
        ));
    }
}
