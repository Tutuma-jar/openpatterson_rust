//! Bancos de sonido VAB (libsnd).
//!
//! La cabecera VH tiene 0x20 bytes (`VabHdr`), le siguen 128 programas de 0x10, 0x200 bytes de tonos por
//! programa (16 tonos de 0x20) y una tabla de 256 `u16` con el tamaño de cada onda en unidades de 8
//! bytes (la primera a 0): 0xA20 + 0x200 · `ps` bytes. Detrás van las ondas ADPCM, una tras otra, hasta
//! `fsize` (decomp: `VabHdr` `level.h:1115`, `VabTone` `level.h:1129`, `docs/motor/sonido.md`;
//! `Sound_LoadBank` 0x800418E4; en la SHELL `Vab_Load` 0x800638D4).

use crate::reader::Reader;
use crate::{Error, adpcm};

/// `'pBAV'` en little-endian.
pub const MAGIC: u32 = 0x5641_4270;
const PROGRAMS: usize = 128;
const TONES_PER_PROGRAM: usize = 16;

/// Un tono: qué onda suena para un rango de notas de un programa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tone {
    pub priority: u8,
    pub mode: u8,
    pub volume: u8,
    pub pan: u8,
    /// Nota a la que la onda suena a su frecuencia original.
    pub center: u8,
    /// Afinación fina de `center`, en 1/128 de semitono.
    pub shift: u8,
    pub min_note: u8,
    pub max_note: u8,
    pub adsr1: u16,
    pub adsr2: u16,
    /// Programa al que pertenece.
    pub program: i16,
    /// Onda (1..=número de ondas).
    pub vag: i16,
}

/// Un programa (instrumento).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub volume: u8,
    pub priority: u8,
    pub mode: u8,
    pub pan: u8,
    pub attr: i16,
    pub tones: Vec<Tone>,
}

/// Un banco VAB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vab {
    pub version: i32,
    pub id: i32,
    /// Tamaño total según la cabecera.
    pub file_size: u32,
    pub volume: u8,
    pub pan: u8,
    pub programs: Vec<Program>,
    /// Las ondas en ADPCM, la 1 en el índice 0.
    pub vags: Vec<Vec<u8>>,
    /// Bytes que ocupa el banco (cabecera más ondas).
    pub size: usize,
}

impl Vab {
    /// Un banco sin programas ni ondas: el hueco de un número de banco que no se carga.
    pub fn vacio() -> Vab {
        Vab {
            version: 0,
            id: 0,
            file_size: 0,
            volume: 0,
            pan: 0,
            programs: Vec::new(),
            vags: Vec::new(),
            size: 0,
        }
    }

    pub fn parse(data: &[u8]) -> Result<Vab, Error> {
        let mut r = Reader::new(data);
        if r.u32()? != MAGIC {
            return Err(Error::bad(0, "no empieza por 'pBAV'"));
        }
        let version = r.i32()?;
        let id = r.i32()?;
        let file_size = r.u32()?;
        r.skip(2)?;
        let ps = r.u16()? as usize;
        let _ts = r.u16()?;
        let vs = r.u16()? as usize;
        let volume = r.u8()?;
        let pan = r.u8()?;
        r.skip(6)?;
        if ps > PROGRAMS || vs > 255 {
            return Err(Error::bad(0x12, format!("{ps} programas, {vs} ondas")));
        }

        // Programas (128 de 0x10; solo valen los `ps` primeros con tonos).
        let mut programs = Vec::with_capacity(ps);
        let mut prog_tones = Vec::with_capacity(ps);
        for _ in 0..PROGRAMS {
            let b = r.bytes(0x10)?;
            if programs.len() < ps {
                prog_tones.push(b[0] as usize);
                programs.push(Program {
                    volume: b[1],
                    priority: b[2],
                    mode: b[3],
                    pan: b[4],
                    attr: i16::from_le_bytes([b[6], b[7]]),
                    tones: Vec::new(),
                });
            }
        }

        for (p, prog) in programs.iter_mut().enumerate() {
            for t in 0..TONES_PER_PROGRAM {
                let b = r.bytes(0x20)?;
                if t >= prog_tones[p] {
                    continue;
                }
                let w = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
                prog.tones.push(Tone {
                    priority: b[0],
                    mode: b[1],
                    volume: b[2],
                    pan: b[3],
                    center: b[4],
                    shift: b[5],
                    min_note: b[6],
                    max_note: b[7],
                    adsr1: w(16),
                    adsr2: w(18),
                    program: w(20) as i16,
                    vag: w(22) as i16,
                });
            }
        }

        let sizes = r.u16s(256)?;
        let mut vags = Vec::with_capacity(vs);
        for &units in &sizes[1..=vs] {
            vags.push(r.bytes(units as usize * 8)?.to_vec());
        }
        Ok(Vab {
            version,
            id,
            file_size,
            volume,
            pan,
            programs,
            vags,
            size: r.pos(),
        })
    }

    /// Decodifica la onda `index` (desde 0) a PCM de 16 bits.
    pub fn decode(&self, index: usize) -> Vec<i16> {
        adpcm::decode(&self.vags[index], true)
    }

    /// El tono de la SPU de la onda `index` (`SoundBank_TonePitch`): el de la nota central + 4 del
    /// primer tono que la usa en `notas` (`k_VabPitch`), como mucho 0x1000; si ninguno la usa, 0x800.
    pub fn tone_pitch(&self, index: usize, notas: &[u16]) -> u16 {
        let vag = index as i16 + 1;
        self.programs
            .iter()
            .flat_map(|p| &p.tones)
            .find(|t| t.vag == vag)
            .map_or(0x800, |t| {
                notas
                    .get(usize::from(t.center) + 4)
                    .copied()
                    .unwrap_or(0x1000)
                    .min(0x1000)
            })
    }

    /// Frecuencia de muestreo aproximada de una onda: la que la hace sonar a su nota central cuando se
    /// toca la nota 60 a 44 100 Hz. Si ningún tono la usa, 22 050 Hz.
    pub fn sample_rate(&self, index: usize) -> u32 {
        let vag = index as i16 + 1;
        self.programs
            .iter()
            .flat_map(|p| &p.tones)
            .find(|t| t.vag == vag)
            .map_or(22050, |t| {
                let semis = 60.0 - (t.center as f64 + t.shift as f64 / 128.0);
                (44100.0 * 2f64.powf(semis / 12.0))
                    .round()
                    .clamp(1000.0, 96000.0) as u32
            })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Un VAB con un programa de un tono que usa la única onda (dos bloques ADPCM).
    pub(crate) fn vab() -> Vec<u8> {
        let mut d = Vec::new();
        d.extend(MAGIC.to_le_bytes());
        d.extend(7i32.to_le_bytes());
        d.extend(0i32.to_le_bytes());
        d.extend(0u32.to_le_bytes()); // fsize, se rellena al final
        d.extend(0u16.to_le_bytes());
        d.extend(1u16.to_le_bytes()); // ps
        d.extend(1u16.to_le_bytes()); // ts
        d.extend(1u16.to_le_bytes()); // vs
        d.extend([127, 64, 0, 0, 0, 0, 0, 0]);
        let mut progs = vec![0u8; PROGRAMS * 0x10];
        progs[0] = 1;
        progs[1] = 100;
        d.extend(progs);
        let mut tones = vec![0u8; TONES_PER_PROGRAM * 0x20];
        tones[4] = 60; // center
        tones[22] = 1; // vag
        d.extend(tones);
        let mut sizes = vec![0u8; 0x200];
        sizes[2] = 4; // 32 bytes
        d.extend(sizes);
        let mut wave = vec![0u8; 32];
        wave[0] = 12;
        wave[2] = 0x01;
        wave[16 + 1] = adpcm::FLAG_END;
        d.extend(wave);
        let len = d.len() as u32;
        d[12..16].copy_from_slice(&len.to_le_bytes());
        d
    }

    #[test]
    fn banco_minimo() {
        let data = vab();
        let vab = Vab::parse(&data).unwrap();
        assert_eq!(vab.size, data.len());
        assert_eq!(vab.size, 0xA20 + 0x200 + 32);
        assert_eq!(vab.programs.len(), 1);
        assert_eq!(vab.programs[0].tones.len(), 1);
        assert_eq!(vab.programs[0].tones[0].vag, 1);
        assert_eq!(vab.vags.len(), 1);
        let pcm = vab.decode(0);
        assert_eq!(pcm.len(), 56);
        assert_eq!(pcm[0], 1);
        assert_eq!(vab.sample_rate(0), 44100);
    }

    #[test]
    fn banco_cortado() {
        let data = vab();
        assert!(Vab::parse(&data[..data.len() - 1]).is_err());
    }
}
