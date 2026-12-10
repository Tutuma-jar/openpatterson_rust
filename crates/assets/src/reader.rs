//! Lectura comprobada de datos binarios little-endian.
//!
//! Todos los formatos son little-endian con punteros de 4 bytes (decomp: `docs/motor/plataforma.md`,
//! «Suposiciones de formato»). Ninguna lectura entra en pánico: fuera de rango devuelve
//! [`Error::Eof`] con el desplazamiento.

use crate::Error;

/// Cursor sobre un búfer de bytes.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

macro_rules! read_le {
    ($name:ident, $at:ident, $t:ty) => {
        #[doc = concat!("Lee un `", stringify!($t), "` y avanza.")]
        pub fn $name(&mut self) -> Result<$t, Error> {
            let v = self.$at(self.pos)?;
            self.pos += size_of::<$t>();
            Ok(v)
        }

        #[doc = concat!("Lee un `", stringify!($t), "` en un desplazamiento sin mover el cursor.")]
        pub fn $at(&self, offset: usize) -> Result<$t, Error> {
            let b = self.bytes_at(offset, size_of::<$t>())?;
            Ok(<$t>::from_le_bytes(
                b.try_into().expect("tamaño comprobado"),
            ))
        }
    };
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    /// Un cursor que empieza en `offset`.
    pub fn at(data: &'a [u8], offset: usize) -> Self {
        Reader { data, pos: offset }
    }

    pub fn data(&self) -> &'a [u8] {
        self.data
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Bytes que quedan desde el cursor.
    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn seek(&mut self, offset: usize) {
        self.pos = offset;
    }

    pub fn skip(&mut self, n: usize) -> Result<(), Error> {
        self.bytes(n).map(|_| ())
    }

    /// `n` bytes desde el cursor, y avanza.
    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let b = self.bytes_at(self.pos, n)?;
        self.pos += n;
        Ok(b)
    }

    /// `n` bytes desde un desplazamiento, sin mover el cursor.
    pub fn bytes_at(&self, offset: usize, n: usize) -> Result<&'a [u8], Error> {
        offset
            .checked_add(n)
            .and_then(|end| self.data.get(offset..end))
            .ok_or(Error::Eof {
                offset,
                need: n,
                len: self.data.len(),
            })
    }

    read_le!(u8, u8_at, u8);
    read_le!(i8, i8_at, i8);
    read_le!(u16, u16_at, u16);
    read_le!(i16, i16_at, i16);
    read_le!(u32, u32_at, u32);
    read_le!(i32, i32_at, i32);

    /// Lee `n` `u16` seguidos.
    pub fn u16s(&mut self, n: usize) -> Result<Vec<u16>, Error> {
        let b = self.bytes(n.checked_mul(2).ok_or(Error::Eof {
            offset: self.pos,
            need: usize::MAX,
            len: self.data.len(),
        })?)?;
        Ok(b.chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect())
    }

    /// Lee una cadena terminada en 0 dentro de un campo de `n` bytes.
    pub fn cstr(&mut self, n: usize) -> Result<String, Error> {
        Ok(cstr(self.bytes(n)?))
    }
}

/// Texto hasta el primer 0 (Latin-1 → UTF-8).
pub fn cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes[..end].iter().map(|&b| b as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecturas_basicas() {
        let data = [
            1, 0, 0xFE, 0xFF, 0x78, 0x56, 0x34, 0x12, b'h', b'i', 0, b'x',
        ];
        let mut r = Reader::new(&data);
        assert_eq!(r.u16().unwrap(), 1);
        assert_eq!(r.i16().unwrap(), -2);
        assert_eq!(r.u32().unwrap(), 0x1234_5678);
        assert_eq!(r.cstr(4).unwrap(), "hi");
        assert_eq!(r.remaining(), 0);
        assert!(matches!(r.u8(), Err(Error::Eof { offset: 12, .. })));
        assert_eq!(r.u32_at(4).unwrap(), 0x1234_5678);
        assert!(r.bytes_at(usize::MAX, 2).is_err());
    }
}
