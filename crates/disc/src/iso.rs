//! Sistema de archivos ISO9660.
//!
//! El juego no usa una tabla propia ni posiciones fijas: busca cada archivo por su ruta recorriendo los
//! directorios ISO9660 (decomp: `CdGetRootDir` 0x8003740C, `CdFindInDir` 0x80037A0C y `CdSearchFile`
//! 0x800374EC, `src/main/main_text2.c`). Aquí se lee el árbol completo una vez al abrir el disco.

use std::io::{Read, Seek};

use crate::Error;
use crate::image::{DATA, Image};

/// Profundidad máxima de directorios que se recorre (el original admite 8).
const MAX_DEPTH: usize = 16;

/// Un archivo o directorio del disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Nombre sin la versión `;1`, tal como está en el disco (mayúsculas).
    pub name: String,
    /// Primer sector.
    pub lba: u32,
    /// Tamaño en bytes según el directorio.
    pub size: u32,
    /// Hijos, si es un directorio.
    pub children: Option<Vec<Entry>>,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.children.is_some()
    }

    /// Número de sectores que ocupa.
    pub fn sectors(&self) -> u32 {
        self.size.div_ceil(DATA as u32)
    }
}

/// Lee el árbol de directorios a partir del descriptor primario (sector 16).
pub(crate) fn read_tree<R: Read + Seek>(image: &mut Image<R>) -> Result<Entry, Error> {
    let mut pvd = [0u8; DATA];
    image.read_data(16, &mut pvd)?;
    if pvd[0] != 1 || &pvd[1..6] != b"CD001" {
        return Err(Error::NotAnImage);
    }
    // El registro del directorio raíz está en 156 (0x9C) del descriptor; su LBA en +2 y su tamaño en +10
    // (decomp: `CdGetRootDir` lee 0x9E y 0xA6).
    let (lba, size) = record_extent(&pvd[156..]);
    let mut root = Entry {
        name: String::new(),
        lba,
        size,
        children: None,
    };
    root.children = Some(read_dir(image, lba, size, 0)?);
    Ok(root)
}

fn record_extent(rec: &[u8]) -> (u32, u32) {
    let lba = u32::from_le_bytes([rec[2], rec[3], rec[4], rec[5]]);
    let size = u32::from_le_bytes([rec[10], rec[11], rec[12], rec[13]]);
    (lba, size)
}

fn read_dir<R: Read + Seek>(
    image: &mut Image<R>,
    lba: u32,
    size: u32,
    depth: usize,
) -> Result<Vec<Entry>, Error> {
    if depth > MAX_DEPTH {
        return Err(Error::BadDirectory(lba));
    }
    let mut entries = Vec::new();
    let mut sector = [0u8; DATA];
    for s in 0..size.div_ceil(DATA as u32) {
        image.read_data(lba + s, &mut sector)?;
        let mut pos = 0;
        // Los registros no cruzan sectores: un byte de longitud 0 marca el final del sector.
        while pos < DATA && sector[pos] != 0 {
            let len = sector[pos] as usize;
            if len < 34 || pos + len > DATA {
                return Err(Error::BadDirectory(lba + s));
            }
            let rec = &sector[pos..pos + len];
            let name_len = rec[32] as usize;
            if 33 + name_len > len {
                return Err(Error::BadDirectory(lba + s));
            }
            let raw_name = &rec[33..33 + name_len];
            pos += len;
            // `.` y `..` se guardan como un byte 0 y un byte 1.
            if raw_name == [0] || raw_name == [1] {
                continue;
            }
            let (ext_lba, ext_size) = record_extent(rec);
            let is_dir = rec[25] & 0x02 != 0;
            let mut name = String::from_utf8_lossy(raw_name).into_owned();
            if let Some(i) = name.find(';') {
                name.truncate(i);
            }
            if name.ends_with('.') {
                name.pop();
            }
            let children = if is_dir {
                Some(read_dir(image, ext_lba, ext_size, depth + 1)?)
            } else {
                None
            };
            entries.push(Entry {
                name,
                lba: ext_lba,
                size: ext_size,
                children,
            });
        }
    }
    Ok(entries)
}

/// Busca una ruta en el árbol sin distinguir mayúsculas. Admite `\` y `/` como separadores, una barra
/// inicial y la versión `;1` al final.
pub(crate) fn find<'a>(root: &'a Entry, path: &str) -> Option<&'a Entry> {
    let path = path.split(';').next().unwrap_or(path);
    let mut cur = root;
    for part in path.split(['\\', '/']).filter(|p| !p.is_empty()) {
        cur = cur
            .children
            .as_ref()?
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(part))?;
    }
    Some(cur)
}
