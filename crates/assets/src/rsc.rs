//! Archivos de recursos `.RSC` de los menús.
//!
//! Los primeros 0x40 bytes son el nombre del archivo (`global`), que el juego no lee; en +0x40 va el
//! número de entradas y en +0x44 una palabra que se sobrescribe al cargar. El índice empieza en +0x48:
//! entradas de 0x50 bytes con el nombre (0x44 bytes), el tamaño y el desplazamiento desde el principio
//! del archivo (decomp: `Rsc`/`RscEntry`, `shell.h:984-995`; `Rsc_Load` 0x8005F580, `Rsc_Find`
//! 0x8005F614, `src/shell/resource.c`; el juego busca los nombres sin distinguir mayúsculas).

use crate::Error;
use crate::reader::{Reader, cstr};

const INDEX: usize = 0x48;
const ENTRY: usize = 0x50;

/// Una entrada del índice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Ruta dentro del archivo, por ejemplo `global\sound\shell.vab`.
    pub name: String,
    pub offset: usize,
    pub size: usize,
}

/// Un archivo de recursos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rsc {
    /// El nombre de la cabecera.
    pub name: String,
    pub entries: Vec<Entry>,
}

impl Rsc {
    pub fn parse(data: &[u8]) -> Result<Rsc, Error> {
        let r = Reader::new(data);
        let name = cstr(r.bytes_at(0, 0x40)?);
        let count = r.i32_at(0x40)?;
        if !(0..=0x10000).contains(&count) {
            return Err(Error::bad(0x40, format!("{count} entradas")));
        }
        let mut entries = Vec::with_capacity(count as usize);
        for i in 0..count as usize {
            let at = INDEX + i * ENTRY;
            let name = cstr(r.bytes_at(at, 0x44)?);
            let size = r.u32_at(at + 0x44)? as usize;
            let offset = r.u32_at(at + 0x48)? as usize;
            if offset.checked_add(size).is_none_or(|end| end > data.len()) {
                return Err(Error::bad(
                    at,
                    format!("{name}: 0x{offset:X}+0x{size:X} fuera del archivo"),
                ));
            }
            entries.push(Entry { name, offset, size });
        }
        Ok(Rsc { name, entries })
    }

    /// Busca una entrada por nombre, sin distinguir mayúsculas (como `Rsc_Find`).
    pub fn find(&self, name: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
    }
}

impl Entry {
    /// Los bytes de la entrada dentro del archivo (ya comprobados al leer el índice).
    pub fn bytes<'a>(&self, data: &'a [u8]) -> &'a [u8] {
        &data[self.offset..self.offset + self.size]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn rsc(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut d = vec![0u8; INDEX + entries.len() * ENTRY];
        d[..4].copy_from_slice(b"test");
        d[0x40..0x44].copy_from_slice(&(entries.len() as i32).to_le_bytes());
        for (i, (name, bytes)) in entries.iter().enumerate() {
            let at = INDEX + i * ENTRY;
            d[at..at + name.len()].copy_from_slice(name.as_bytes());
            let offset = d.len() as u32;
            d[at + 0x44..at + 0x48].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
            d[at + 0x48..at + 0x4C].copy_from_slice(&offset.to_le_bytes());
            d.extend_from_slice(bytes);
        }
        d
    }

    #[test]
    fn indice_y_busqueda() {
        let data = rsc(&[("a\\uno.tim", b"1234"), ("B\\DOS.SST", b"xy")]);
        let rsc = Rsc::parse(&data).unwrap();
        assert_eq!(rsc.name, "test");
        assert_eq!(rsc.entries.len(), 2);
        let e = rsc.find("b\\dos.sst").unwrap();
        assert_eq!(e.bytes(&data), b"xy");
        assert!(rsc.find("nada").is_none());
    }

    #[test]
    fn entrada_fuera_del_archivo() {
        let mut data = rsc(&[("a", b"1234")]);
        data.truncate(data.len() - 1);
        assert!(Rsc::parse(&data).is_err());
    }
}
