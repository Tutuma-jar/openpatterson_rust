//! Descompresión de un fotograma de vídeo: el VLC de libpress y lo que hace el MDEC.
//!
//! Formato del hardware y del SDK, no del juego. El juego pasa el fotograma por `DecDCTvlc` (libpress)
//! a códigos de 16 bits y estos al MDEC con `DecDCTin` (decomp: `Movie_DecodeFrame` y `Movie_Play`
//! 0x80056E38), que los cuantiza a la inversa, hace la IDCT y pasa de YCbCr a RGB. Aquí se hacen los
//! tres pasos a la vez.
//!
//! El fotograma empieza por 8 bytes: el número de códigos para el MDEC, la palabra 0x3800, la escala
//! de cuantización y la versión (todos los del disco son de la 2). Sigue el bitstream, leído en
//! palabras de 16 bits little-endian, del bit alto al bajo. Los macrobloques de 16 × 16 van por
//! columnas (de arriba abajo y de izquierda a derecha) y cada uno tiene seis bloques de 8 × 8: Cr, Cb
//! y las cuatro de Y (arriba a la izquierda, arriba a la derecha, abajo a la izquierda, abajo a la
//! derecha). En la versión 2, un bloque es su DC en 10 bits con signo y después los AC con la tabla
//! de MPEG-1 (B.14, «10» es el fin de bloque y «11s» el nivel 1 sin ceros delante), en orden zigzag;
//! el escape `000001` va seguido de 6 bits de ceros delante y 10 de nivel con signo.
//!
//! Cuantización inversa del MDEC: el DC se multiplica por el primer valor de la matriz (2); cada AC,
//! `(nivel · matriz · escala + 4) / 8`, saturado a 11 bits con signo. La matriz es la de intra por
//! defecto de MPEG-1 con 2 en el DC, la que carga `MDEC_reset`. Luego la IDCT de 8 × 8 y el color:
//! `R = Y + 1,402·Cr`, `G = Y − 0,3437·Cb − 0,7143·Cr`, `B = Y + 1,772·Cb`, más 128.

use std::sync::OnceLock;

use crate::Error;

/// Palabra fija en el byte 2 de la cabecera del fotograma.
pub const MAGIC: u16 = 0x3800;

/// Posición natural (fila · 8 + columna) del coeficiente `k` del orden zigzag.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Matriz de cuantización, en orden natural.
const QUANT: [i32; 64] = [
    2, 16, 19, 22, 26, 27, 29, 34, //
    16, 16, 22, 24, 27, 29, 34, 37, //
    19, 22, 26, 27, 29, 34, 34, 38, //
    22, 22, 26, 27, 29, 34, 37, 40, //
    22, 26, 27, 29, 32, 35, 40, 48, //
    26, 27, 29, 32, 35, 40, 48, 58, //
    26, 27, 29, 34, 38, 46, 56, 69, //
    27, 29, 35, 38, 46, 56, 69, 83,
];

/// Códigos AC de la tabla B.14 de MPEG-1 sin el bit de signo: (bits, ceros delante, nivel).
const AC_CODES: &[(&str, u8, u8)] = &[
    ("11", 0, 1),
    ("011", 1, 1),
    ("0100", 0, 2),
    ("0101", 2, 1),
    ("00101", 0, 3),
    ("00111", 3, 1),
    ("00110", 4, 1),
    ("000110", 1, 2),
    ("000111", 5, 1),
    ("000101", 6, 1),
    ("000100", 7, 1),
    ("0000110", 0, 4),
    ("0000100", 2, 2),
    ("0000111", 8, 1),
    ("0000101", 9, 1),
    ("00100110", 0, 5),
    ("00100001", 0, 6),
    ("00100101", 1, 3),
    ("00100100", 3, 2),
    ("00100111", 10, 1),
    ("00100011", 11, 1),
    ("00100010", 12, 1),
    ("00100000", 13, 1),
    ("0000001010", 0, 7),
    ("0000001100", 1, 4),
    ("0000001011", 2, 3),
    ("0000001111", 4, 2),
    ("0000001001", 5, 2),
    ("0000001110", 14, 1),
    ("0000001101", 15, 1),
    ("0000001000", 16, 1),
    ("000000011101", 0, 8),
    ("000000011000", 0, 9),
    ("000000010011", 0, 10),
    ("000000010000", 0, 11),
    ("000000011011", 1, 5),
    ("000000010100", 2, 4),
    ("000000011100", 3, 3),
    ("000000010010", 4, 3),
    ("000000011110", 6, 2),
    ("000000010101", 7, 2),
    ("000000010001", 8, 2),
    ("000000011111", 17, 1),
    ("000000011010", 18, 1),
    ("000000011001", 19, 1),
    ("000000010111", 20, 1),
    ("000000010110", 21, 1),
    ("0000000011010", 0, 12),
    ("0000000011001", 0, 13),
    ("0000000011000", 0, 14),
    ("0000000010111", 0, 15),
    ("0000000010110", 1, 6),
    ("0000000010101", 1, 7),
    ("0000000010100", 2, 5),
    ("0000000010011", 3, 4),
    ("0000000010010", 5, 3),
    ("0000000010001", 9, 2),
    ("0000000010000", 10, 2),
    ("0000000011111", 22, 1),
    ("0000000011110", 23, 1),
    ("0000000011101", 24, 1),
    ("0000000011100", 25, 1),
    ("0000000011011", 26, 1),
    ("00000000011111", 0, 16),
    ("00000000011110", 0, 17),
    ("00000000011101", 0, 18),
    ("00000000011100", 0, 19),
    ("00000000011011", 0, 20),
    ("00000000011010", 0, 21),
    ("00000000011001", 0, 22),
    ("00000000011000", 0, 23),
    ("00000000010111", 0, 24),
    ("00000000010110", 0, 25),
    ("00000000010101", 0, 26),
    ("00000000010100", 0, 27),
    ("00000000010011", 0, 28),
    ("00000000010010", 0, 29),
    ("00000000010001", 0, 30),
    ("00000000010000", 0, 31),
    ("000000000011000", 0, 32),
    ("000000000010111", 0, 33),
    ("000000000010110", 0, 34),
    ("000000000010101", 0, 35),
    ("000000000010100", 0, 36),
    ("000000000010011", 0, 37),
    ("000000000010010", 0, 38),
    ("000000000010001", 0, 39),
    ("000000000010000", 0, 40),
    ("000000000011111", 1, 8),
    ("000000000011110", 1, 9),
    ("000000000011101", 1, 10),
    ("000000000011100", 1, 11),
    ("000000000011011", 1, 12),
    ("000000000011010", 1, 13),
    ("000000000011001", 1, 14),
    ("0000000000010011", 1, 15),
    ("0000000000010010", 1, 16),
    ("0000000000010001", 1, 17),
    ("0000000000010000", 1, 18),
    ("0000000000010100", 6, 3),
    ("0000000000011010", 11, 2),
    ("0000000000011001", 12, 2),
    ("0000000000011000", 13, 2),
    ("0000000000010111", 14, 2),
    ("0000000000010110", 15, 2),
    ("0000000000010101", 16, 2),
    ("0000000000011111", 27, 1),
    ("0000000000011110", 28, 1),
    ("0000000000011101", 29, 1),
    ("0000000000011100", 30, 1),
    ("0000000000011011", 31, 1),
];

/// Bits de prefijo que mira la tabla de búsqueda (el código más largo sin signo).
const PEEK: u32 = 16;

/// Entrada de la tabla de búsqueda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Code {
    Invalid,
    EndOfBlock,
    Escape,
    Ac { len: u8, run: u8, level: u8 },
}

/// Tabla indexada por los 16 bits siguientes del bitstream.
fn table() -> &'static [Code] {
    static TABLE: OnceLock<Vec<Code>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = vec![Code::Invalid; 1 << PEEK];
        let mut put = |bits: &str, code: Code| {
            let len = bits.len() as u32;
            let prefix = u32::from_str_radix(bits, 2).expect("código binario") << (PEEK - len);
            for i in 0..1u32 << (PEEK - len) {
                let slot = &mut t[(prefix | i) as usize];
                debug_assert_eq!(*slot, Code::Invalid, "código repetido: {bits}");
                *slot = code;
            }
        };
        put("10", Code::EndOfBlock);
        put("000001", Code::Escape);
        for &(bits, run, level) in AC_CODES {
            let len = bits.len() as u8;
            put(bits, Code::Ac { len, run, level });
        }
        t
    })
}

/// Lector del bitstream: palabras de 16 bits little-endian, del bit alto al bajo.
struct Bits<'a> {
    data: &'a [u8],
    /// Posición en bits desde el principio de `data`.
    pos: usize,
}

impl Bits<'_> {
    /// Bit `i` del bitstream (0 fuera de los datos).
    fn bit(&self, i: usize) -> u32 {
        let word = i / 16;
        let Some(b) = self.data.get(word * 2..word * 2 + 2) else {
            return 0;
        };
        let w = u16::from_le_bytes([b[0], b[1]]);
        ((w >> (15 - i % 16)) & 1) as u32
    }

    /// Los `n` bits siguientes sin avanzar (con ceros al pasar del final).
    fn peek(&self, n: u32) -> u32 {
        (0..n as usize).fold(0, |acc, k| (acc << 1) | self.bit(self.pos + k))
    }

    /// Lee `n` bits; error si pasa del final.
    fn read(&mut self, n: u32) -> Result<u32, Error> {
        let end = self.pos + n as usize;
        if end > self.data.len() / 2 * 16 {
            return Err(Error::Eof {
                offset: self.pos / 8,
                need: n.div_ceil(8) as usize,
                len: self.data.len(),
            });
        }
        let v = self.peek(n);
        self.pos = end;
        Ok(v)
    }

    fn offset(&self) -> usize {
        self.pos / 8
    }
}

/// Extiende el signo de un valor de `n` bits.
fn signed(v: u32, n: u32) -> i32 {
    ((v << (32 - n)) as i32) >> (32 - n)
}

/// Lee un bloque y lo deja cuantizado a la inversa, en orden natural.
fn read_block(bits: &mut Bits, qscale: i32, out: &mut [i32; 64]) -> Result<(), Error> {
    *out = [0; 64];
    let dc = signed(bits.read(10)?, 10);
    out[0] = (dc * QUANT[0]).clamp(-1024, 1023);
    let table = table();
    let mut k = 0usize;
    loop {
        let at = bits.offset();
        let (run, level) = match table[bits.peek(PEEK) as usize] {
            Code::Invalid => return Err(Error::bad(at, "código VLC no válido")),
            Code::EndOfBlock => {
                bits.read(2)?;
                return Ok(());
            }
            Code::Escape => {
                bits.read(6)?;
                let run = bits.read(6)? as usize;
                let level = signed(bits.read(10)?, 10);
                (run, level)
            }
            Code::Ac { len, run, level } => {
                bits.read(len as u32)?;
                let level = level as i32;
                let level = if bits.read(1)? == 1 { -level } else { level };
                (run as usize, level)
            }
        };
        k += run + 1;
        if k > 63 {
            return Err(Error::bad(at, "coeficiente fuera del bloque"));
        }
        let pos = ZIGZAG[k] as usize;
        out[pos] = ((level * QUANT[pos] * qscale + 4) / 8).clamp(-1024, 1023);
    }
}

/// `COS[x][u] = C(u)/2 · cos((2x + 1)·u·π/16)`, con `C(0) = 1/√2`.
fn cos_table() -> &'static [[f32; 8]; 8] {
    static COS: OnceLock<[[f32; 8]; 8]> = OnceLock::new();
    COS.get_or_init(|| {
        let mut t = [[0f32; 8]; 8];
        for (x, row) in t.iter_mut().enumerate() {
            for (u, c) in row.iter_mut().enumerate() {
                let cu = if u == 0 {
                    std::f64::consts::FRAC_1_SQRT_2
                } else {
                    1.0
                };
                let a = (2 * x + 1) as f64 * u as f64 * std::f64::consts::PI / 16.0;
                *c = (cu / 2.0 * a.cos()) as f32;
            }
        }
        t
    })
}

/// IDCT de 8 × 8: coeficientes en orden natural a muestras con signo (−128 a 127).
fn idct(coef: &[i32; 64], out: &mut [i32; 64]) {
    let c = cos_table();
    // Filas: tmp[v][x] = Σu F[v][u]·COS[x][u].
    let mut tmp = [[0f32; 8]; 8];
    for (v, row) in tmp.iter_mut().enumerate() {
        let f = &coef[v * 8..v * 8 + 8];
        if f.iter().all(|&x| x == 0) {
            continue;
        }
        for (x, t) in row.iter_mut().enumerate() {
            *t = (0..8).map(|u| f[u] as f32 * c[x][u]).sum();
        }
    }
    // Columnas: out[y][x] = Σv tmp[v][x]·COS[y][v].
    for y in 0..8 {
        for x in 0..8 {
            let s: f32 = (0..8).map(|v| tmp[v][x] * c[y][v]).sum();
            out[y * 8 + x] = (s.round() as i32).clamp(-128, 127);
        }
    }
}

/// Descomprime un fotograma de `width` × `height` a RGBA de 8 bits (opaco).
pub fn decode_frame(bitstream: &[u8], width: usize, height: usize) -> Result<Vec<u8>, Error> {
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        return Err(Error::bad(
            0,
            format!("tamaño de fotograma {width}×{height}"),
        ));
    }
    let r = crate::reader::Reader::new(bitstream);
    if r.u16_at(2)? != MAGIC {
        return Err(Error::bad(2, "falta la palabra 0x3800"));
    }
    let qscale = r.u16_at(4)? as i32;
    let version = r.u16_at(6)?;
    if !(1..=2).contains(&version) {
        return Err(Error::bad(6, format!("versión {version} del bitstream")));
    }
    if qscale > 63 {
        return Err(Error::bad(4, format!("escala de cuantización {qscale}")));
    }
    let mut bits = Bits {
        data: &bitstream[8..],
        pos: 0,
    };
    let mut rgba = vec![0u8; width * height * 4];
    let mut coef = [0i32; 64];
    // Cr, Cb, Y0..Y3.
    let mut blocks = [[0i32; 64]; 6];
    for mx in 0..width.div_ceil(16) {
        for my in 0..height.div_ceil(16) {
            for b in blocks.iter_mut() {
                read_block(&mut bits, qscale, &mut coef).map_err(|e| shift(e, 8))?;
                idct(&coef, b);
            }
            put_macroblock(&blocks, &mut rgba, width, height, mx * 16, my * 16);
        }
    }
    Ok(rgba)
}

/// Pasa los desplazamientos de un error del bitstream a los del fotograma.
fn shift(e: Error, by: usize) -> Error {
    match e {
        Error::Eof { offset, need, len } => Error::Eof {
            offset: offset + by,
            need,
            len: len + by,
        },
        Error::Bad { offset, what } => Error::Bad {
            offset: offset + by,
            what,
        },
    }
}

/// Convierte un macrobloque a RGB y lo escribe en su sitio (recortado a la imagen).
fn put_macroblock(
    blocks: &[[i32; 64]; 6],
    rgba: &mut [u8],
    width: usize,
    height: usize,
    x0: usize,
    y0: usize,
) {
    let [cr, cb, y_blocks @ ..] = blocks;
    for py in 0..16 {
        let y = y0 + py;
        if y >= height {
            break;
        }
        for px in 0..16 {
            let x = x0 + px;
            if x >= width {
                break;
            }
            let yb = &y_blocks[(py / 8) * 2 + px / 8];
            let luma = yb[(py % 8) * 8 + px % 8] as f32;
            let c = (py / 2) * 8 + px / 2;
            let (vr, vb) = (cr[c] as f32, cb[c] as f32);
            let to8 = |v: f32| (v.round() as i32 + 128).clamp(0, 255) as u8;
            let o = (y * width + x) * 4;
            rgba[o] = to8(luma + 1.402 * vr);
            rgba[o + 1] = to8(luma - 0.3437 * vb - 0.7143 * vr);
            rgba[o + 2] = to8(luma + 1.772 * vb);
            rgba[o + 3] = 255;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Escribe bits del bit alto al bajo en palabras de 16 bits little-endian.
    #[derive(Default)]
    struct Writer {
        bits: Vec<u8>,
    }

    impl Writer {
        fn put(&mut self, v: u32, n: u32) {
            for k in (0..n).rev() {
                self.bits.push(((v >> k) & 1) as u8);
            }
        }

        fn code(&mut self, s: &str) {
            for ch in s.chars() {
                self.bits.push((ch == '1') as u8);
            }
        }

        fn finish(mut self, qscale: u16) -> Vec<u8> {
            while self.bits.len() % 16 != 0 {
                self.bits.push(0);
            }
            let mut out = vec![0, 0];
            out.extend_from_slice(&MAGIC.to_le_bytes());
            out.extend_from_slice(&qscale.to_le_bytes());
            out.extend_from_slice(&2u16.to_le_bytes());
            for w in self.bits.chunks(16) {
                let v = w.iter().fold(0u16, |a, &b| (a << 1) | b as u16);
                out.extend_from_slice(&v.to_le_bytes());
            }
            out
        }
    }

    /// Un macrobloque solo con DC: Cr, Cb y las cuatro Y.
    fn dc_macroblock(w: &mut Writer, dc: [i32; 6]) {
        for d in dc {
            w.put(d as u32 & 0x3FF, 10);
            w.code("10");
        }
    }

    #[test]
    fn tabla_sin_prefijos_repetidos() {
        // Un código que sea prefijo de otro dejaría huecos o pisaría entradas al construir la tabla.
        let codes: Vec<&str> = AC_CODES
            .iter()
            .map(|c| c.0)
            .chain(["10", "000001"])
            .collect();
        for (i, a) in codes.iter().enumerate() {
            for (j, b) in codes.iter().enumerate() {
                assert!(i == j || !b.starts_with(a), "{a} es prefijo de {b}");
            }
        }
        // Desigualdad de Kraft con el bit de signo de los AC.
        let kraft: f64 = AC_CODES
            .iter()
            .map(|c| 0.5f64.powi(c.0.len() as i32 + 1))
            .sum::<f64>()
            + 0.25
            + 0.5f64.powi(6);
        assert!(kraft <= 1.0);
        assert_eq!(table().len(), 1 << PEEK);
    }

    #[test]
    fn bloque_solo_dc() {
        // DC de Y 100 → coeficiente 200 → muestra 200/8 = 25 → gris 153.
        let mut w = Writer::default();
        dc_macroblock(&mut w, [0, 0, 100, 100, 100, 100]);
        let rgba = decode_frame(&w.finish(1), 16, 16).unwrap();
        assert_eq!(rgba.len(), 16 * 16 * 4);
        assert!(rgba.chunks(4).all(|p| p == [153, 153, 153, 255]));

        // Cr 40 → 10: R = 128 + 14,02, G = 128 − 7,143, B = 128.
        let mut w = Writer::default();
        dc_macroblock(&mut w, [40, 0, 0, 0, 0, 0]);
        let rgba = decode_frame(&w.finish(1), 16, 16).unwrap();
        assert!(rgba.chunks(4).all(|p| p == [142, 121, 128, 255]));
    }

    #[test]
    fn idct_de_un_ac() {
        // Un AC en (0, 1) con nivel 1 y escala 8: 1·16·8/8 = 16 → coseno horizontal.
        let mut w = Writer::default();
        w.put(0, 10); // Cr
        w.code("10");
        w.put(0, 10); // Cb
        w.code("10");
        w.put(0, 10); // Y0 con un AC
        w.code("11");
        w.put(0, 1);
        w.code("10");
        for _ in 0..3 {
            w.put(0, 10);
            w.code("10");
        }
        let rgba = decode_frame(&w.finish(8), 16, 16).unwrap();
        let luma = |x: usize, y: usize| rgba[(y * 16 + x) * 4] as i32 - 128;
        // 16 · (1/2) · (1/√2) · (1/2) · cos(π/16) ≈ 2,77 en la columna 0.
        assert_eq!(luma(0, 0), 3);
        assert_eq!(luma(7, 5), -3);
        assert_eq!(luma(8, 0), 0);
    }

    #[test]
    fn escape_y_tamanos_no_multiplos() {
        // Escape con 62 ceros delante: el último coeficiente.
        let mut w = Writer::default();
        for _ in 0..2 {
            for i in 0..6 {
                w.put(0, 10);
                if i == 2 {
                    w.code("000001");
                    w.put(62, 6);
                    w.put(0x3FF, 10); // -1
                }
                w.code("10");
            }
        }
        let rgba = decode_frame(&w.finish(1), 20, 10).unwrap();
        assert_eq!(rgba.len(), 20 * 10 * 4);
    }

    #[test]
    fn datos_rotos() {
        let mut w = Writer::default();
        dc_macroblock(&mut w, [0; 6]);
        let ok = w.finish(1);
        assert!(decode_frame(&ok, 16, 16).is_ok());
        // Cortado: faltan bloques.
        assert!(decode_frame(&ok[..ok.len() - 2], 16, 16).is_err());
        assert!(decode_frame(&ok[..5], 16, 16).is_err());
        // Pide dos macrobloques y solo hay uno.
        assert!(decode_frame(&ok, 16, 32).is_err());
        // Versión desconocida.
        let mut v3 = ok.clone();
        v3[6] = 3;
        assert!(decode_frame(&v3, 16, 16).is_err());
        // Código no válido: 16 ceros.
        let mut w = Writer::default();
        w.put(0, 10);
        w.put(0, 16);
        assert!(decode_frame(&w.finish(1), 16, 16).is_err());
        // Más de 63 coeficientes.
        let mut w = Writer::default();
        w.put(0, 10);
        for _ in 0..64 {
            w.code("11");
            w.put(0, 1);
        }
        assert!(decode_frame(&w.finish(1), 16, 16).is_err());
    }
}
