//! Vídeos `.STR`: separación de los sectores de vídeo y de audio.
//!
//! Un `.STR` es una serie de sectores en bruto de 2352 bytes (sincronía, cabecera y subcabecera de
//! Mode 2). Los de vídeo son Form 1: sus 2048 bytes de datos empiezan por una `StHEADER` de 0x20
//! bytes (decomp: `shell.h:808`, la cabecera de libcd que entrega `StGetNext`) y siguen 2016 bytes del
//! fotograma comprimido; un fotograma ocupa `nSectors` sectores seguidos, numerados con `secCount`.
//! Los de audio son Form 2 con el bit de audio del submodo: 2304 bytes de XA ADPCM ([`xa`]) que el
//! CD reproduce por su cuenta mientras el juego lee el vídeo (decomp: `Movie_Play` 0x80056E38,
//! `Movie_StartStream`, `DsRead2` con `CdlModeRT`). El juego descarta un vídeo que no sea de
//! 320 × 240 (`Movie_NextFrame`); el fotograma se descomprime con el MDEC ([`mdec`]).
//!
//! Todos los `.STR` del disco usan la versión 2 del bitstream y un solo canal de audio estéreo de
//! 4 bits a 37 800 Hz; algunos traen sectores de relleno vacíos (submodo 0), que se ignoran.

pub mod mdec;
pub mod xa;

use crate::Error;
use crate::reader::Reader;

/// Bytes de un sector en bruto.
pub const RAW_SECTOR: usize = 2352;
/// Desplazamiento de los datos de usuario en un sector Mode 2 (tras sincronía, cabecera y subcabecera).
pub const DATA_OFFSET: usize = 24;
/// Bytes de la `StHEADER` al principio de cada sector de vídeo.
pub const HEADER_SIZE: usize = 0x20;
/// Bytes del fotograma comprimido en cada sector de vídeo (2048 − 0x20).
pub const VIDEO_PAYLOAD: usize = 2048 - HEADER_SIZE;
/// Primera palabra de la `StHEADER` de un sector de vídeo.
pub const VIDEO_MAGIC: u16 = 0x0160;

/// Bit del submodo: sector Form 2.
const SUBMODE_FORM2: u8 = 0x20;
/// Bit del submodo: audio.
const SUBMODE_AUDIO: u8 = 0x04;

/// La `StHEADER` de un sector de vídeo (decomp: `shell.h:808`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SectorHeader {
    /// Tipo (0x8001 en los vídeos del disco).
    pub kind: u16,
    /// Número de este sector dentro del fotograma.
    pub sector: u16,
    /// Sectores del fotograma.
    pub sectors: u16,
    /// Número del fotograma, desde 1.
    pub frame: u32,
    /// Tamaño del fotograma, tal como lo trae la cabecera (no se usa para recortar los datos).
    pub frame_size: u32,
    pub width: u16,
    pub height: u16,
}

impl SectorHeader {
    /// Lee la cabecera al principio de los datos de un sector; `None` si no es de vídeo.
    pub fn parse(data: &[u8]) -> Result<Option<SectorHeader>, Error> {
        let r = Reader::new(data);
        if r.u16_at(0)? != VIDEO_MAGIC {
            return Ok(None);
        }
        Ok(Some(SectorHeader {
            kind: r.u16_at(2)?,
            sector: r.u16_at(4)?,
            sectors: r.u16_at(6)?,
            frame: r.u32_at(8)?,
            frame_size: r.u32_at(0xC)?,
            width: r.u16_at(0x10)?,
            height: r.u16_at(0x12)?,
        }))
    }
}

/// Un fotograma comprimido, con los datos de todos sus sectores en orden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Número del fotograma, desde 1.
    pub number: u32,
    pub width: u16,
    pub height: u16,
    /// Bitstream del MDEC (puede llevar relleno al final).
    pub data: Vec<u8>,
}

impl Frame {
    /// Descomprime el fotograma a RGBA de 8 bits.
    pub fn decode(&self) -> Result<Vec<u8>, Error> {
        mdec::decode_frame(&self.data, self.width as usize, self.height as usize)
    }
}

/// Una pista de audio XA: los sectores de un mismo archivo y canal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioTrack {
    /// Número de archivo de la subcabecera.
    pub file: u8,
    /// Canal de la subcabecera.
    pub channel: u8,
    pub coding: xa::Coding,
    /// Los grupos de sonido de todos los sectores, seguidos (2304 bytes por sector).
    pub data: Vec<u8>,
}

impl AudioTrack {
    /// Decodifica la pista a PCM.
    pub fn decode(&self) -> Result<xa::Pcm, Error> {
        xa::decode(&self.data, self.coding)
    }
}

/// Un vídeo separado en fotogramas comprimidos y pistas de audio.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Movie {
    /// Fotogramas completos, en el orden del disco.
    pub frames: Vec<Frame>,
    pub audio: Vec<AudioTrack>,
    /// Fotogramas descartados porque les faltaban sectores.
    pub incomplete: usize,
}

/// Fotograma a medio juntar.
struct Pending {
    header: SectorHeader,
    parts: Vec<Option<[u8; VIDEO_PAYLOAD]>>,
}

impl Pending {
    /// El fotograma, o `None` si le faltan sectores.
    fn finish(self) -> Option<Frame> {
        if self.parts.iter().any(Option::is_none) {
            return None;
        }
        let data = self.parts.iter().flatten().flatten().copied().collect();
        Some(Frame {
            number: self.header.frame,
            width: self.header.width,
            height: self.header.height,
            data,
        })
    }
}

/// Lo que sale de un sector al separarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Un fotograma completo (el anterior, al empezar otro, o el último con [`Demux::finish`]).
    Frame(Frame),
    /// Un fotograma al que le faltaban sectores.
    Incomplete,
    /// Los grupos de sonido de un sector de audio.
    Audio {
        file: u8,
        channel: u8,
        coding: xa::Coding,
        groups: Vec<u8>,
    },
}

/// Separación de un `.STR` sector a sector, según se lee (sin tener el archivo entero).
#[derive(Default)]
pub struct Demux {
    pending: Option<Pending>,
    /// Sectores vistos, para la posición de los errores.
    sectors: usize,
}

impl Demux {
    pub fn new() -> Self {
        Self::default()
    }

    /// Un sector en bruto (2352 bytes); lo que completa, si algo.
    pub fn push(&mut self, sector: &[u8]) -> Result<Option<Piece>, Error> {
        let base = self.sectors * RAW_SECTOR;
        self.sectors += 1;
        if sector.len() != RAW_SECTOR {
            return Err(Error::bad(base, "sector en bruto incompleto"));
        }
        // Solo hay subcabecera en Mode 2; lo demás (relleno, Mode 1) se ignora.
        if sector[15] != 2 {
            return Ok(None);
        }
        let (file, channel, submode, coding) = (sector[16], sector[17], sector[18], sector[19]);
        let data = &sector[DATA_OFFSET..];
        if submode & SUBMODE_FORM2 != 0 {
            if submode & SUBMODE_AUDIO == 0 {
                return Ok(None);
            }
            let coding =
                xa::Coding::from_byte(coding).map_err(|what| Error::bad(base + 19, what))?;
            return Ok(Some(Piece::Audio {
                file,
                channel,
                coding,
                groups: data[..xa::SECTOR_GROUPS * xa::GROUP].to_vec(),
            }));
        }
        let Some(header) = SectorHeader::parse(data)? else {
            return Ok(None);
        };
        if header.sectors == 0 || header.sector >= header.sectors {
            return Err(Error::bad(
                base + DATA_OFFSET + 4,
                format!("sector {} de {}", header.sector, header.sectors),
            ));
        }
        let same = self
            .pending
            .as_ref()
            .is_some_and(|p| p.header.frame == header.frame && p.header.sectors == header.sectors);
        let mut out = None;
        if !same {
            if let Some(p) = self.pending.take() {
                out = Some(p.finish().map_or(Piece::Incomplete, Piece::Frame));
            }
            self.pending = Some(Pending {
                header,
                parts: vec![None; header.sectors as usize],
            });
        }
        let p = self.pending.as_mut().expect("fotograma en curso");
        let payload = &data[HEADER_SIZE..HEADER_SIZE + VIDEO_PAYLOAD];
        p.parts[header.sector as usize] = Some(payload.try_into().expect("tamaño fijo"));
        // Con todos sus sectores, el fotograma sale ya.
        if p.parts.iter().all(Option::is_some) && out.is_none() {
            let p = self.pending.take().expect("fotograma en curso");
            out = p.finish().map(Piece::Frame);
        }
        Ok(out)
    }

    /// El fotograma a medio juntar al acabar, si lo hay.
    pub fn finish(&mut self) -> Option<Piece> {
        self.pending
            .take()
            .map(|p| p.finish().map_or(Piece::Incomplete, Piece::Frame))
    }
}

/// Separa los sectores en bruto de un `.STR` (múltiplo de 2352 bytes) en fotogramas y audio.
pub fn demux(raw: &[u8]) -> Result<Movie, Error> {
    if raw.len() % RAW_SECTOR != 0 {
        return Err(Error::bad(
            raw.len() - raw.len() % RAW_SECTOR,
            "sector en bruto incompleto",
        ));
    }
    let mut movie = Movie::default();
    let mut d = Demux::new();
    let put = |movie: &mut Movie, piece: Piece, at: usize| -> Result<(), Error> {
        match piece {
            Piece::Frame(f) => movie.frames.push(f),
            Piece::Incomplete => movie.incomplete += 1,
            Piece::Audio {
                file,
                channel,
                coding,
                groups,
            } => match movie
                .audio
                .iter_mut()
                .find(|t| t.file == file && t.channel == channel)
            {
                Some(t) if t.coding != coding => {
                    return Err(Error::bad(at + 19, "la codificación del canal cambia"));
                }
                Some(t) => t.data.extend_from_slice(&groups),
                None => movie.audio.push(AudioTrack {
                    file,
                    channel,
                    coding,
                    data: groups,
                }),
            },
        }
        Ok(())
    };
    for (i, sector) in raw.chunks_exact(RAW_SECTOR).enumerate() {
        if let Some(p) = d.push(sector)? {
            put(&mut movie, p, i * RAW_SECTOR)?;
        }
    }
    if let Some(p) = d.finish() {
        put(&mut movie, p, raw.len())?;
    }
    Ok(movie)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un sector Mode 2 fabricado con su subcabecera.
    fn sector(submode: u8, coding: u8, data: &[u8]) -> Vec<u8> {
        let mut s = vec![0u8; RAW_SECTOR];
        s[1..11].fill(0xFF);
        s[15] = 2;
        for k in [16, 20] {
            s[k..k + 4].copy_from_slice(&[1, 1, submode, coding]);
        }
        s[DATA_OFFSET..DATA_OFFSET + data.len()].copy_from_slice(data);
        s
    }

    fn video(frame: u32, sec: u16, secs: u16, fill: u8) -> Vec<u8> {
        let mut d = vec![fill; 2048];
        d[..HEADER_SIZE].fill(0);
        d[0..2].copy_from_slice(&VIDEO_MAGIC.to_le_bytes());
        d[2..4].copy_from_slice(&0x8001u16.to_le_bytes());
        d[4..6].copy_from_slice(&sec.to_le_bytes());
        d[6..8].copy_from_slice(&secs.to_le_bytes());
        d[8..12].copy_from_slice(&frame.to_le_bytes());
        d[0x10..0x12].copy_from_slice(&320u16.to_le_bytes());
        d[0x12..0x14].copy_from_slice(&240u16.to_le_bytes());
        sector(0x48, 0, &d)
    }

    #[test]
    fn separa_video_y_audio() {
        let mut raw = video(1, 1, 2, 0xBB);
        raw.extend(sector(0x64, 0x01, &[0x11; 2324]));
        raw.extend(vec![0u8; RAW_SECTOR]); // relleno
        raw.extend(video(1, 0, 2, 0xAA));
        raw.extend(video(2, 0, 2, 0xCC)); // le falta un sector
        let movie = demux(&raw).unwrap();
        assert_eq!(movie.frames.len(), 1);
        assert_eq!(movie.incomplete, 1);
        let f = &movie.frames[0];
        assert_eq!((f.number, f.width, f.height), (1, 320, 240));
        assert_eq!(f.data.len(), 2 * VIDEO_PAYLOAD);
        assert!(f.data[..VIDEO_PAYLOAD].iter().all(|&b| b == 0xAA));
        assert!(f.data[VIDEO_PAYLOAD..].iter().all(|&b| b == 0xBB));
        assert_eq!(movie.audio.len(), 1);
        let a = &movie.audio[0];
        assert!(a.coding.stereo);
        assert_eq!((a.coding.rate, a.coding.bits), (37800, 4));
        assert_eq!(a.data.len(), xa::SECTOR_GROUPS * xa::GROUP);
    }

    #[test]
    fn datos_cortados() {
        let raw = video(1, 0, 1, 0);
        assert!(demux(&raw[..RAW_SECTOR - 1]).is_err());
        // Número de sector fuera del fotograma.
        assert!(demux(&video(1, 3, 2, 0)).is_err());
    }
}
