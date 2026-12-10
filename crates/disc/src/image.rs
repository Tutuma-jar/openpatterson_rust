//! Imagen del disco: acceso por sectores a un `.bin` de 2352 bytes por sector o a un `.iso` de 2048.
//!
//! El disco de Medal of Honor es una sola pista de datos MODE2/2352. Casi todos los sectores son
//! Mode 2 Form 1 (2048 bytes de datos); los de los vídeos `.STR` llevan audio XA en sectores Form 2
//! (2324 bytes). Un `.iso` de 2048 solo guarda los datos Form 1: sirve para todo menos para los vídeos.

use std::io::{Read, Seek, SeekFrom};

use crate::Error;

/// Bytes de un sector en bruto (con sincronía, cabecera y subcabecera).
pub const RAW: usize = 2352;
/// Bytes de datos de un sector Mode 1 o Mode 2 Form 1.
pub const DATA: usize = 2048;
/// Bytes de datos de un sector Mode 2 Form 2.
pub const DATA_FORM2: usize = 2324;

/// Sector del descriptor primario del volumen ISO9660.
const PVD_LBA: u32 = 16;

/// Disposición de los sectores en el archivo de imagen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// 2352 bytes por sector, tal como están en el CD.
    Raw,
    /// 2048 bytes por sector, solo los datos Form 1.
    Cooked,
}

/// Tipo de un sector en bruto, según su cabecera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectorMode {
    Mode1,
    Mode2Form1,
    Mode2Form2,
}

impl SectorMode {
    /// Lee el modo de un sector en bruto: byte 15 de la cabecera y, en Mode 2, el bit 5 del submodo
    /// (byte 18 de la subcabecera).
    pub fn of(raw: &[u8; RAW]) -> Self {
        if raw[15] == 1 {
            SectorMode::Mode1
        } else if raw[18] & 0x20 != 0 {
            SectorMode::Mode2Form2
        } else {
            SectorMode::Mode2Form1
        }
    }

    /// Rango de los datos de usuario dentro del sector en bruto.
    pub fn data_range(self) -> std::ops::Range<usize> {
        match self {
            SectorMode::Mode1 => 16..16 + DATA,
            SectorMode::Mode2Form1 => 24..24 + DATA,
            SectorMode::Mode2Form2 => 24..24 + DATA_FORM2,
        }
    }
}

/// Una imagen de disco sobre cualquier fuente con `Read + Seek` (un archivo en escritorio, un búfer en
/// memoria en el navegador).
pub struct Image<R> {
    inner: R,
    layout: Layout,
    sectors: u32,
}

impl<R: Read + Seek> Image<R> {
    /// Abre la imagen y averigua su disposición buscando la firma `CD001` del descriptor primario.
    pub fn new(mut inner: R) -> Result<Self, Error> {
        let len = inner.seek(SeekFrom::End(0))?;
        for layout in [Layout::Raw, Layout::Cooked] {
            let size = match layout {
                Layout::Raw => RAW,
                Layout::Cooked => DATA,
            } as u64;
            if len % size != 0 || len < (PVD_LBA as u64 + 1) * size {
                continue;
            }
            let mut image = Image {
                inner,
                layout,
                sectors: (len / size) as u32,
            };
            let mut buf = [0u8; DATA];
            if image.read_data(PVD_LBA, &mut buf).is_ok() && &buf[1..6] == b"CD001" {
                return Ok(image);
            }
            inner = image.inner;
        }
        Err(Error::NotAnImage)
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Número de sectores de la imagen.
    pub fn sector_count(&self) -> u32 {
        self.sectors
    }

    /// Lee un sector en bruto. Solo en imágenes [`Layout::Raw`].
    pub fn read_raw(&mut self, lba: u32, buf: &mut [u8; RAW]) -> Result<(), Error> {
        if self.layout != Layout::Raw {
            return Err(Error::NoRawSectors);
        }
        if lba >= self.sectors {
            return Err(Error::OutOfRange(lba));
        }
        self.inner.seek(SeekFrom::Start(lba as u64 * RAW as u64))?;
        self.inner.read_exact(buf)?;
        Ok(())
    }

    /// Lee los 2048 bytes de datos de un sector Mode 1 o Mode 2 Form 1.
    pub fn read_data(&mut self, lba: u32, buf: &mut [u8; DATA]) -> Result<(), Error> {
        if lba >= self.sectors {
            return Err(Error::OutOfRange(lba));
        }
        match self.layout {
            Layout::Cooked => {
                self.inner.seek(SeekFrom::Start(lba as u64 * DATA as u64))?;
                self.inner.read_exact(buf)?;
            }
            Layout::Raw => {
                let mut raw = [0u8; RAW];
                self.read_raw(lba, &mut raw)?;
                let mode = SectorMode::of(&raw);
                if mode == SectorMode::Mode2Form2 {
                    return Err(Error::Form2(lba));
                }
                buf.copy_from_slice(&raw[mode.data_range()]);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modo_del_sector() {
        let mut raw = [0u8; RAW];
        raw[15] = 1;
        assert_eq!(SectorMode::of(&raw), SectorMode::Mode1);
        raw[15] = 2;
        assert_eq!(SectorMode::of(&raw), SectorMode::Mode2Form1);
        raw[18] = 0x20;
        assert_eq!(SectorMode::of(&raw), SectorMode::Mode2Form2);
    }
}
