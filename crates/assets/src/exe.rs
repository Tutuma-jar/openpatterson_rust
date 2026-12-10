//! Ejecutables y overlays: `SLUS_009.74`, `SHELL.BIN`, `LEVEL.BIN` y `LEVEL2P.BIN`.
//!
//! El SLUS es un PS-X EXE corriente: cabecera de 0x800 bytes con la firma `PS-X EXE`, el punto de
//! entrada (`pc0`), `gp`, dónde se carga el texto (`t_addr`, `t_size`), los segmentos de datos y
//! `.bss`, la pila y el texto de la región desde +0x4C; el texto empieza en +0x800.
//!
//! Los overlays no tienen cabecera ni reubicaciones: `main` los copia tal cual en [`OVERLAY_BASE`]
//! (`g_OverlayArea`) y salta a la entrada fija que dice `g_Overlays` 0x800385A8. Su primera palabra
//! es `g_OverlayId`: 5 en LEVEL, 6 en LEVEL2P y 7 en SHELL (decomp: `LoadOverlayFile` 0x80037318 y
//! `main`, `src/main/main_text2.c`; `docs/motor/arranque.md`, «Datos del disco»;
//! `docs/motor/memoria.md`; las entradas `shell_entry`, `level_entry` y `level2p_entry`).
//!
//! Las tablas del código se leerán en fases futuras por su dirección de RAM: [`Image::offset`]
//! la traduce a un desplazamiento dentro de la imagen.

use crate::Error;
use crate::reader::{Reader, cstr};

/// Firma de un PS-X EXE.
pub const PSX_MAGIC: &[u8; 8] = b"PS-X EXE";
/// Tamaño de la cabecera de un PS-X EXE: el texto empieza aquí.
pub const PSX_HEADER: usize = 0x800;
/// Dirección donde se cargan los overlays (`g_OverlayArea`).
pub const OVERLAY_BASE: u32 = 0x8003_9D90;
/// Los 2 MiB de RAM.
const RAM_SIZE: u64 = 0x20_0000;

/// Una imagen cargada en RAM: bytes y la dirección del primero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Image<'a> {
    pub base: u32,
    pub bytes: &'a [u8],
}

impl<'a> Image<'a> {
    /// Desplazamiento en [`Image::bytes`] de una dirección de RAM, si cae dentro. Acepta las tres
    /// vistas de la RAM (KUSEG 0x0…, KSEG0 0x8… y KSEG1 0xA…).
    pub fn offset(&self, addr: u32) -> Option<usize> {
        let off = phys(addr).checked_sub(phys(self.base))? as usize;
        (off < self.bytes.len()).then_some(off)
    }

    /// Un lector situado en una dirección de RAM.
    pub fn reader_at(&self, addr: u32) -> Result<Reader<'a>, Error> {
        let off = self
            .offset(addr)
            .ok_or_else(|| Error::bad(0, format!("0x{addr:08X} fuera de la imagen")))?;
        Ok(Reader::at(self.bytes, off))
    }

    /// La palabra en una dirección de RAM.
    pub fn u32_at(&self, addr: u32) -> Result<u32, Error> {
        self.reader_at(addr)?.u32()
    }
}

/// Dirección física (sin el segmento).
fn phys(addr: u32) -> u32 {
    addr & 0x1FFF_FFFF
}

/// Un PS-X EXE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PsxExe {
    /// Punto de entrada.
    pub pc0: u32,
    pub gp0: u32,
    /// Dónde se carga el texto.
    pub t_addr: u32,
    pub d_addr: u32,
    pub d_size: u32,
    /// `.bss` que limpia el cargador.
    pub b_addr: u32,
    pub b_size: u32,
    /// Pila inicial.
    pub s_addr: u32,
    pub s_size: u32,
    /// Texto de la región (+0x4C), por ejemplo «Sony Computer Entertainment Inc. for North America area».
    pub region: String,
    /// El texto: `t_size` bytes desde +0x800.
    pub text: Vec<u8>,
}

impl PsxExe {
    pub fn parse(data: &[u8]) -> Result<PsxExe, Error> {
        let r = Reader::new(data);
        if r.bytes_at(0, 8)? != PSX_MAGIC {
            return Err(Error::bad(0, "no empieza por 'PS-X EXE'"));
        }
        let w = |at| r.u32_at(at);
        let t_addr = w(0x18)?;
        let t_size = w(0x1C)? as usize;
        let text = r.bytes_at(PSX_HEADER, t_size)?.to_vec();
        if u64::from(phys(t_addr)) + t_size as u64 > RAM_SIZE {
            return Err(Error::bad(
                0x18,
                format!("texto en 0x{t_addr:08X}+0x{t_size:X} fuera de la RAM"),
            ));
        }
        Ok(PsxExe {
            pc0: w(0x10)?,
            gp0: w(0x14)?,
            t_addr,
            d_addr: w(0x20)?,
            d_size: w(0x24)?,
            b_addr: w(0x28)?,
            b_size: w(0x2C)?,
            s_addr: w(0x30)?,
            s_size: w(0x34)?,
            region: cstr(r.bytes_at(0x4C, PSX_HEADER - 0x4C)?),
            text,
        })
    }

    /// El texto en su dirección de carga.
    pub fn image(&self) -> Image<'_> {
        Image {
            base: self.t_addr,
            bytes: &self.text,
        }
    }
}

/// Qué overlay es, por `g_OverlayId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKind {
    /// `LEVEL.BIN` (5).
    Level,
    /// `LEVEL2P.BIN` (6).
    Level2p,
    /// `SHELL.BIN` (7).
    Shell,
}

impl OverlayKind {
    /// Entrada a la que salta `main` (`level_entry`, `level2p_entry`, `shell_entry`).
    pub fn entry(self) -> u32 {
        match self {
            OverlayKind::Level => 0x8006_4374,
            OverlayKind::Level2p => 0x8005_F280,
            OverlayKind::Shell => 0x8005_FC28,
        }
    }
}

/// Un overlay: los bytes tal cual se copian en [`OVERLAY_BASE`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlay {
    /// La primera palabra (`g_OverlayId`).
    pub id: u32,
    pub data: Vec<u8>,
}

impl Overlay {
    pub fn parse(data: &[u8]) -> Result<Overlay, Error> {
        let id = Reader::new(data).u32_at(0)?;
        if u64::from(phys(OVERLAY_BASE)) + data.len() as u64 > RAM_SIZE {
            return Err(Error::bad(
                0,
                format!("0x{:X} bytes no caben en la RAM", data.len()),
            ));
        }
        Ok(Overlay {
            id,
            data: data.to_vec(),
        })
    }

    /// El overlay conocido con este `id`, si lo es.
    pub fn kind(&self) -> Option<OverlayKind> {
        match self.id {
            5 => Some(OverlayKind::Level),
            6 => Some(OverlayKind::Level2p),
            7 => Some(OverlayKind::Shell),
            _ => None,
        }
    }

    /// Los bytes en su dirección de carga.
    pub fn image(&self) -> Image<'_> {
        Image {
            base: OVERLAY_BASE,
            bytes: &self.data,
        }
    }
}

/// Un archivo ejecutable del disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exe {
    Psx(PsxExe),
    Overlay(Overlay),
}

impl Exe {
    /// Un PS-X EXE si lleva la firma; si no, un overlay.
    pub fn parse(data: &[u8]) -> Result<Exe, Error> {
        if data.starts_with(PSX_MAGIC) {
            PsxExe::parse(data).map(Exe::Psx)
        } else {
            Overlay::parse(data).map(Exe::Overlay)
        }
    }

    /// Los bytes en su dirección de carga.
    pub fn image(&self) -> Image<'_> {
        match self {
            Exe::Psx(e) => e.image(),
            Exe::Overlay(o) => o.image(),
        }
    }

    /// Dirección a la que se salta para empezar (la del overlay, si es uno conocido).
    pub fn entry(&self) -> Option<u32> {
        match self {
            Exe::Psx(e) => Some(e.pc0),
            Exe::Overlay(o) => o.kind().map(OverlayKind::entry),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe() -> Vec<u8> {
        let mut d = vec![0u8; PSX_HEADER + 0x10];
        d[..8].copy_from_slice(PSX_MAGIC);
        let mut w = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        w(0x10, 0x8001_0008);
        w(0x18, 0x8001_0000);
        w(0x1C, 0x10);
        w(0x30, 0x801F_FFF0);
        w(PSX_HEADER + 8, 0xDEAD_BEEF);
        d[0x4C..0x4F].copy_from_slice(b"USA");
        d
    }

    #[test]
    fn psx_exe() {
        let Exe::Psx(e) = Exe::parse(&exe()).unwrap() else {
            panic!("no es PS-X EXE")
        };
        assert_eq!(
            (e.pc0, e.s_addr, e.region.as_str()),
            (0x8001_0008, 0x801F_FFF0, "USA")
        );
        assert_eq!(e.text.len(), 0x10);
        let img = e.image();
        assert_eq!(img.offset(0x8001_0008), Some(8));
        assert_eq!(img.offset(0xA001_0008), Some(8));
        assert_eq!(img.offset(0x0001_0008), Some(8));
        assert_eq!(img.offset(0x8001_0010), None);
        assert_eq!(img.offset(0x8000_FFFC), None);
        assert_eq!(img.u32_at(0x8001_0008).unwrap(), 0xDEAD_BEEF);
        assert!(img.u32_at(0x8001_000E).is_err());
    }

    #[test]
    fn overlay() {
        let mut d = vec![0u8; 0x20];
        d[0] = 7;
        d[0x10..0x14].copy_from_slice(&0x1234u32.to_le_bytes());
        let ex = Exe::parse(&d).unwrap();
        assert_eq!(ex.entry(), Some(0x8005_FC28));
        let Exe::Overlay(o) = &ex else { panic!() };
        assert_eq!((o.id, o.kind()), (7, Some(OverlayKind::Shell)));
        assert_eq!(o.image().u32_at(OVERLAY_BASE + 0x10).unwrap(), 0x1234);
        assert_eq!(o.image().offset(OVERLAY_BASE + 0x20), None);
    }

    #[test]
    fn datos_cortados() {
        let d = exe();
        assert!(Exe::parse(&d[..d.len() - 1]).is_err());
        assert!(Exe::parse(&d[..0x20]).is_err());
        assert!(Exe::parse(&[7, 0, 0]).is_err());
        assert!(Overlay::parse(&vec![0; 0x20_0000]).is_err());
    }
}
