//! Texturas y bancos de sonido de un nivel (`.TAF`).
//!
//! Una serie de TIM seguidos (cada uno empieza por la palabra 0x10) y, detrás, la tabla de bancos: el
//! número de bancos y, por banco, su desplazamiento desde el principio de la tabla. Cada banco es un VAB
//! entero (decomp: `LoadScene` 0x80087308, `Tim_UploadList` 0x800869E0 y `SceneDef_LoadSoundBanks`
//! 0x80086A94, `src/level/load_scene.c`).

use crate::Error;
use crate::reader::Reader;
use crate::tim::{self, Tim, shift};
use crate::vab::Vab;

/// Un archivo de texturas y sonido de nivel.
#[derive(Debug, Clone)]
pub struct Taf {
    pub tims: Vec<Tim>,
    /// Los bancos, en el orden en que se cargan (0, 1…).
    pub banks: Vec<Vab>,
}

impl Taf {
    pub fn parse(data: &[u8]) -> Result<Taf, Error> {
        let (tims, table) = tim::parse_list(data)?;
        let r = Reader::new(data);
        let count = r.u32_at(table)? as usize;
        if count > 16 {
            return Err(Error::bad(table, format!("{count} bancos")));
        }
        let mut banks = Vec::with_capacity(count);
        for i in 0..count {
            let off = table + r.u32_at(table + 4 + i * 4)? as usize;
            let bytes = data
                .get(off..)
                .ok_or(Error::bad(off, "banco fuera del archivo"))?;
            banks.push(Vab::parse(bytes).map_err(|e| shift(e, off))?);
        }
        Ok(Taf { tims, banks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tims_y_un_banco() {
        let mut data = tim::tests::tim4();
        data.extend(tim::tests::tim4());
        data.extend(1u32.to_le_bytes());
        data.extend(8u32.to_le_bytes());
        data.extend(crate::vab::tests::vab());
        let taf = Taf::parse(&data).unwrap();
        assert_eq!(taf.tims.len(), 2);
        assert_eq!(taf.banks.len(), 1);
        assert_eq!(taf.banks[0].vags.len(), 1);
    }

    #[test]
    fn banco_fuera() {
        let mut data = tim::tests::tim4();
        data.extend(1u32.to_le_bytes());
        data.extend(0x1000u32.to_le_bytes());
        assert!(Taf::parse(&data).is_err());
    }
}
