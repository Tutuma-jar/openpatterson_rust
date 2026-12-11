//! Formatos de datos de Medal of Honor.
//!
//! Cada módulo lee un formato del disco a estructuras propias: los desplazamientos del archivo se
//! convierten en índices y vectores, en vez de reubicarse en memoria como hacía el original. Los
//! parsers no entran en pánico con datos corruptos: devuelven [`Error`].
//!
//! Las referencias al decomp (`level.h:línea`, funciones y direcciones) indican de dónde sale cada
//! campo; en `docs/formatos.md` está el resumen.

pub mod adpcm;
pub mod armas;
pub mod bsd;
pub mod dos_jugadores;
pub mod exe;
pub mod gfx;
pub mod movie;
pub mod reader;
pub mod rsc;
pub mod sst;
pub mod taf;
pub mod tim;
pub mod tsp;
pub mod vab;
pub mod vb;

use std::fmt;

/// Error de lectura de un formato.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Se pidieron `need` bytes en `offset` y el búfer tiene `len`.
    Eof {
        offset: usize,
        need: usize,
        len: usize,
    },
    /// Dato no válido en `offset`.
    Bad { offset: usize, what: String },
}

impl Error {
    pub fn bad(offset: usize, what: impl Into<String>) -> Self {
        Error::Bad {
            offset,
            what: what.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Eof { offset, need, len } => write!(
                f,
                "fin de datos: {need} bytes en 0x{offset:X} (tamaño 0x{len:X})"
            ),
            Error::Bad { offset, what } => write!(f, "dato no válido en 0x{offset:X}: {what}"),
        }
    }
}

impl std::error::Error for Error {}

/// Formatos que se reconocen por la extensión del archivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Format {
    /// Imagen TIM del SDK.
    Tim,
    /// Archivo de recursos de los menús.
    Rsc,
    /// Texturas y bancos de sonido de un nivel.
    Taf,
    /// Banco de sonido VAB.
    Vab,
    /// Música de un nivel (ADPCM sin cabecera).
    Vb,
    /// Compartimento de geometría.
    Tsp,
    /// Escena de un nivel.
    Bsd,
    /// Guion de un menú.
    Sst,
    /// Modelo de un menú.
    Gfx,
    /// Vídeo.
    Str,
    /// Ejecutable o overlay.
    Exe,
    /// Cualquier otro.
    Other,
}

impl Format {
    /// Formato por la extensión de una ruta del disco (sin distinguir mayúsculas).
    pub fn from_path(path: &str) -> Format {
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        match ext.to_ascii_uppercase().as_str() {
            "TIM" => Format::Tim,
            "RSC" => Format::Rsc,
            "TAF" => Format::Taf,
            "VAB" | "VH" => Format::Vab,
            "VB" => Format::Vb,
            "TSP" => Format::Tsp,
            "BSD" => Format::Bsd,
            "SST" => Format::Sst,
            "GFX" => Format::Gfx,
            "STR" => Format::Str,
            "BIN" | "EXE" => Format::Exe,
            _ if name.to_ascii_uppercase().starts_with("SLUS_") => Format::Exe,
            _ => Format::Other,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::Tim => "TIM",
            Format::Rsc => "RSC",
            Format::Taf => "TAF",
            Format::Vab => "VAB",
            Format::Vb => "VB",
            Format::Tsp => "TSP",
            Format::Bsd => "BSD",
            Format::Sst => "SST",
            Format::Gfx => "GFX",
            Format::Str => "STR",
            Format::Exe => "EXE",
            Format::Other => "otro",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formato_por_extension() {
        assert_eq!(Format::from_path("DATA\\MSN1\\LVL1\\1_1.BSD"), Format::Bsd);
        assert_eq!(Format::from_path("global\\sound\\Shell.VAB"), Format::Vab);
        assert_eq!(Format::from_path("SLUS_009.74"), Format::Exe);
        assert_eq!(Format::from_path("global2\\model\\clerkb.gfx"), Format::Gfx);
        assert_eq!(Format::from_path("SYSTEM.CNF"), Format::Other);
        assert_eq!(Format::from_path("SIN_EXTENSION"), Format::Other);
    }
}
