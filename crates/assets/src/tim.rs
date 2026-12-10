//! Imágenes TIM del SDK de PlayStation y la VRAM donde se colocan.
//!
//! Un TIM empieza por la palabra 0x10 y una palabra de modo (bits 0–1: profundidad; bit 3: trae CLUT).
//! Detrás va el bloque de la CLUT, si la hay, y el de los píxeles; cada bloque empieza por su longitud
//! en bytes (con la cabecera de 12) y su rectángulo en VRAM, en unidades de 16 bits. El juego sube
//! series de TIM seguidos a la VRAM (decomp: `Tim_UploadList` 0x800869E0, `load_scene.c:141`; en la
//! SHELL `TexList_Create` 0x8003D3E8).

use crate::Error;
use crate::reader::Reader;

/// Palabra con la que empieza un TIM.
pub const MAGIC: u32 = 0x10;

/// Profundidad de color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Bpp4,
    Bpp8,
    Bpp16,
    Bpp24,
}

impl Depth {
    /// Píxeles por cada unidad de 16 bits de VRAM (24 bpp: 2 píxeles cada 3 unidades).
    pub fn pixels_per_unit(self) -> f32 {
        match self {
            Depth::Bpp4 => 4.0,
            Depth::Bpp8 => 2.0,
            Depth::Bpp16 => 1.0,
            Depth::Bpp24 => 2.0 / 3.0,
        }
    }
}

/// Un rectángulo de VRAM con sus datos (unidades de 16 bits).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub x: u16,
    pub y: u16,
    /// Ancho en unidades de 16 bits.
    pub w: u16,
    pub h: u16,
    pub data: Vec<u16>,
}

/// Una imagen TIM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tim {
    pub depth: Depth,
    pub clut: Option<Block>,
    pub pixels: Block,
}

fn read_block(r: &mut Reader) -> Result<Block, Error> {
    let start = r.pos();
    let len = r.u32()? as usize;
    let x = r.u16()?;
    let y = r.u16()?;
    let w = r.u16()?;
    let h = r.u16()?;
    let units = w as usize * h as usize;
    let data = r.u16s(units)?;
    // Algunos TIM de los menús (5 en el disco, como `mpostmis\redbox.tim`) declaran una longitud menor
    // que sus píxeles. La SHELL no la usa: `GsGetTimInfo` mide por el rectángulo y el siguiente TIM va
    // justo detrás de los píxeles. Se hace igual cuando la longitud se queda corta.
    r.seek(start + len.max(12 + units * 2));
    Ok(Block { x, y, w, h, data })
}

impl Tim {
    /// Lee un TIM al principio de `data` y devuelve también los bytes que ocupa.
    pub fn parse(data: &[u8]) -> Result<(Tim, usize), Error> {
        let mut r = Reader::new(data);
        if r.u32()? != MAGIC {
            return Err(Error::bad(0, "no empieza por 0x10"));
        }
        let mode = r.u32()?;
        let depth = match mode & 7 {
            0 => Depth::Bpp4,
            1 => Depth::Bpp8,
            2 => Depth::Bpp16,
            3 => Depth::Bpp24,
            m => return Err(Error::bad(4, format!("profundidad TIM {m}"))),
        };
        let clut = if mode & 8 != 0 {
            Some(read_block(&mut r)?)
        } else {
            None
        };
        let pixels = read_block(&mut r)?;
        if r.pos() > data.len() {
            return Err(Error::Eof {
                offset: r.pos(),
                need: 0,
                len: data.len(),
            });
        }
        Ok((
            Tim {
                depth,
                clut,
                pixels,
            },
            r.pos(),
        ))
    }

    /// Ancho en píxeles.
    pub fn width(&self) -> usize {
        (self.pixels.w as f32 * self.depth.pixels_per_unit()) as usize
    }

    pub fn height(&self) -> usize {
        self.pixels.h as usize
    }

    /// Número de paletas de la CLUT (filas de 16 o 256 colores).
    pub fn palettes(&self) -> usize {
        let per = match self.depth {
            Depth::Bpp4 => 16,
            Depth::Bpp8 => 256,
            _ => return 0,
        };
        self.clut
            .as_ref()
            .map_or(0, |c| (c.w as usize * c.h as usize) / per)
    }

    /// Convierte a RGBA de 8 bits con la paleta `palette` (para 4 y 8 bpp).
    pub fn to_rgba(&self, palette: usize) -> Vec<u8> {
        let (w, h) = (self.width(), self.height());
        let mut out = Vec::with_capacity(w * h * 4);
        let px = &self.pixels.data;
        let unit_w = self.pixels.w as usize;
        match self.depth {
            Depth::Bpp4 | Depth::Bpp8 => {
                let (bits, per) = if self.depth == Depth::Bpp4 {
                    (4, 16)
                } else {
                    (8, 256)
                };
                let clut: &[u16] = self.clut.as_ref().map_or(&[], |c| &c.data);
                for y in 0..h {
                    for x in 0..w {
                        let pixels_per_unit = 16 / bits;
                        let unit = px[y * unit_w + x / pixels_per_unit];
                        let idx = (unit >> ((x % pixels_per_unit) * bits)) as usize & (per - 1);
                        let c = clut.get(palette * per + idx).copied().unwrap_or(0);
                        out.extend_from_slice(&rgba5551(c));
                    }
                }
            }
            Depth::Bpp16 => {
                for y in 0..h {
                    for x in 0..w {
                        out.extend_from_slice(&rgba5551(px[y * unit_w + x]));
                    }
                }
            }
            Depth::Bpp24 => {
                let bytes: Vec<u8> = px.iter().flat_map(|u| u.to_le_bytes()).collect();
                for y in 0..h {
                    let row = &bytes[y * unit_w * 2..];
                    for x in 0..w {
                        out.extend_from_slice(&[row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 255]);
                    }
                }
            }
        }
        out
    }
}

/// Lee una serie de TIM seguidos (cada uno empieza por 0x10) y devuelve las imágenes y dónde acaba la
/// serie (decomp: `Tim_UploadList`).
pub fn parse_list(data: &[u8]) -> Result<(Vec<Tim>, usize), Error> {
    let mut out = Vec::new();
    let mut pos = 0;
    let r = Reader::new(data);
    while r.u32_at(pos).ok() == Some(MAGIC) {
        let (tim, len) = Tim::parse(&data[pos..]).map_err(|e| shift(e, pos))?;
        out.push(tim);
        pos += len;
    }
    Ok((out, pos))
}

/// Desplaza la posición de un error a la del archivo completo.
pub(crate) fn shift(e: Error, base: usize) -> Error {
    match e {
        Error::Eof { offset, need, len } => Error::Eof {
            offset: offset + base,
            need,
            len: len + base,
        },
        Error::Bad { offset, what } => Error::Bad {
            offset: offset + base,
            what,
        },
    }
}

/// Color de 15 bits de la PlayStation (bits 0–4 rojo, 5–9 verde, 10–14 azul, 15 semitransparencia) a
/// RGBA. El negro puro (0x0000) es transparente al texturizar; el resto, opaco.
pub fn rgba5551(c: u16) -> [u8; 4] {
    let e = |v: u16| ((v << 3) | (v >> 2)) as u8;
    let r = c & 31;
    let g = (c >> 5) & 31;
    let b = (c >> 10) & 31;
    [e(r), e(g), e(b), if c == 0 { 0 } else { 255 }]
}

/// La VRAM de la PlayStation: 1024×512 unidades de 16 bits.
#[derive(Clone)]
pub struct Vram {
    pub data: Vec<u16>,
}

impl Default for Vram {
    fn default() -> Self {
        Self::new()
    }
}

impl Vram {
    pub const WIDTH: usize = 1024;
    pub const HEIGHT: usize = 512;

    pub fn new() -> Self {
        Vram {
            data: vec![0; Self::WIDTH * Self::HEIGHT],
        }
    }

    /// Copia un rectángulo (como `LoadImage`); lo que se sale de la VRAM se recorta.
    pub fn upload(&mut self, block: &Block) {
        let w = block.w as usize;
        for row in 0..block.h as usize {
            let y = block.y as usize + row;
            if y >= Self::HEIGHT {
                break;
            }
            for col in 0..w {
                let x = block.x as usize + col;
                if x < Self::WIDTH {
                    self.data[y * Self::WIDTH + x] = block.data[row * w + col];
                }
            }
        }
    }

    /// Sube un TIM: píxeles y CLUT.
    pub fn put(&mut self, tim: &Tim) {
        self.upload(&tim.pixels);
        if let Some(c) = &tim.clut {
            self.upload(c);
        }
    }

    pub fn get(&self, x: usize, y: usize) -> u16 {
        self.data[(y % Self::HEIGHT) * Self::WIDTH + (x % Self::WIDTH)]
    }

    /// Un téxel tal como lo lee la GPU: `tpage` en el formato de la orden de dibujo (bits 0–3 X/64,
    /// bit 4 Y/256, bits 7–8 profundidad) y `clut` (bits 0–5 X/16, 6–14 Y).
    pub fn texel(&self, tpage: u16, clut: u16, u: u8, v: u8) -> u16 {
        let px = (tpage as usize & 0xF) * 64;
        let py = ((tpage as usize >> 4) & 1) * 256;
        let cx = (clut as usize & 0x3F) * 16;
        let cy = (clut as usize >> 6) & 0x1FF;
        let (u, v) = (u as usize, py + v as usize);
        match (tpage >> 7) & 3 {
            0 => {
                let unit = self.get(px + u / 4, v);
                let i = (unit >> ((u % 4) * 4)) & 0xF;
                self.get(cx + i as usize, cy)
            }
            1 => {
                let unit = self.get(px + u / 2, v);
                let i = (unit >> ((u % 2) * 8)) & 0xFF;
                self.get(cx + i as usize, cy)
            }
            _ => self.get(px + u, v),
        }
    }

    /// La VRAM como imagen RGBA de 1024×512, leída como color de 16 bits (la vista «en bruto»).
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.data.len() * 4);
        for &c in &self.data {
            let [r, g, b, _] = rgba5551(c);
            out.extend_from_slice(&[r, g, b, 255]);
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Un TIM de 4 bpp, 4×2 píxeles, con una paleta de 16 colores en (0, 480) y la imagen en (64, 0).
    pub(crate) fn tim4() -> Vec<u8> {
        let mut d = Vec::new();
        d.extend(MAGIC.to_le_bytes());
        d.extend(8u32.to_le_bytes());
        // CLUT: 16 colores.
        d.extend((12u32 + 32).to_le_bytes());
        for v in [0u16, 480, 16, 1] {
            d.extend(v.to_le_bytes());
        }
        for i in 0..16u16 {
            d.extend((i * 0x421).to_le_bytes()); // grises
        }
        // Píxeles: 1 unidad de ancho (4 píxeles) × 2 filas.
        d.extend((12u32 + 4).to_le_bytes());
        for v in [64u16, 0, 1, 2] {
            d.extend(v.to_le_bytes());
        }
        d.extend(0x3210u16.to_le_bytes());
        d.extend(0xFEDCu16.to_le_bytes());
        d
    }

    #[test]
    fn tim_de_4_bits() {
        let data = tim4();
        let (tim, len) = Tim::parse(&data).unwrap();
        assert_eq!(len, data.len());
        assert_eq!((tim.width(), tim.height()), (4, 2));
        assert_eq!(tim.palettes(), 1);
        let rgba = tim.to_rgba(0);
        // Índice 0 → negro transparente; índice 1 → gris 0x421 (1,1,1 → 8).
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        assert_eq!(&rgba[4..8], &[8, 8, 8, 255]);
        // Segunda fila, primer píxel: índice 0xC.
        assert_eq!(rgba[16], rgba5551(0xC * 0x421)[0]);

        let mut vram = Vram::new();
        vram.put(&tim);
        // tpage: X 64 (1), 4 bpp; clut: X 0, Y 480.
        assert_eq!(vram.texel(1, 480 << 6, 1, 0), 0x421);
        assert_eq!(vram.texel(1, 480 << 6, 3, 1), 0xF * 0x421);
    }

    #[test]
    fn lista_de_tims() {
        let mut data = tim4();
        data.extend(tim4());
        data.extend(7u32.to_le_bytes());
        let (tims, end) = parse_list(&data).unwrap();
        assert_eq!(tims.len(), 2);
        assert_eq!(end, data.len() - 4);
    }

    #[test]
    fn tim_cortado() {
        let data = tim4();
        assert!(Tim::parse(&data[..data.len() - 1]).is_err());
        assert!(Tim::parse(&[0x11, 0, 0, 0]).is_err());
    }
}
