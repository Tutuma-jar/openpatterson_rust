//! GTE (coprocesador 2) escrito desde la especificación (psx-spx, «Geometry Transformation Engine»).
//!
//! Registros de datos y de control, sus lecturas y escrituras (`mfc2`/`mtc2`/`cfc2`/`ctc2`, con las extensiones de
//! signo y los registros especiales: SXYP, IRGB/ORGB, LZCS/LZCR, FLAG) y las 22 órdenes, con las banderas de
//! desbordamiento de 44 bits de MAC1-3, de 32 de MAC0 y las saturaciones, y la división UNR de RTPS/RTPT.

use std::cell::RefCell;

/// Estado del GTE.
#[derive(Clone)]
pub struct Gte {
    d: [u32; 32],
    c: [u32; 32],
    flag: u32,
}

thread_local! {
    static GTE: RefCell<Gte> = RefCell::new(Gte::new());
}

/// Ejecuta `f` sobre el GTE del hilo.
pub fn con<R>(f: impl FnOnce(&mut Gte) -> R) -> R {
    GTE.with(|g| f(&mut g.borrow_mut()))
}

fn sx16(v: u32) -> i32 {
    v as u16 as i16 as i32
}

fn sext44(v: i64) -> i64 {
    (v << 20) >> 20
}

/// Tabla de la división UNR (psx-spx).
fn unr(i: usize) -> u32 {
    let v = (0x40000 / (i as i64 + 0x100) + 1) / 2 - 0x101;
    v.max(0) as u32
}

impl Default for Gte {
    fn default() -> Self {
        Self::new()
    }
}

impl Gte {
    pub fn new() -> Gte {
        Gte {
            d: [0; 32],
            c: [0; 32],
            flag: 0,
        }
    }

    // --- Acceso desde la CPU ---------------------------------------------------------------------------------------

    pub fn mfc2(&self, r: u32) -> u32 {
        let r = (r & 31) as usize;
        match r {
            1 | 3 | 5 | 8 | 9 | 10 | 11 => sx16(self.d[r]) as u32,
            7 | 16 | 17 | 18 | 19 => self.d[r] & 0xFFFF,
            15 => self.d[14],
            28 | 29 => {
                let s = |v: u32| -> u32 { ((sx16(v) >> 7).clamp(0, 0x1F)) as u32 };
                s(self.d[9]) | (s(self.d[10]) << 5) | (s(self.d[11]) << 10)
            }
            _ => self.d[r],
        }
    }

    pub fn mtc2(&mut self, r: u32, v: u32) {
        let r = (r & 31) as usize;
        match r {
            15 => {
                self.d[12] = self.d[13];
                self.d[13] = self.d[14];
                self.d[14] = v;
                self.d[15] = v;
            }
            28 => {
                self.d[28] = v & 0x7FFF;
                self.d[9] = (v & 0x1F) * 0x80;
                self.d[10] = ((v >> 5) & 0x1F) * 0x80;
                self.d[11] = ((v >> 10) & 0x1F) * 0x80;
            }
            29 | 31 => {}
            30 => {
                self.d[30] = v;
                let n = if (v as i32) < 0 {
                    (!v).leading_zeros()
                } else {
                    v.leading_zeros()
                };
                self.d[31] = n;
            }
            _ => self.d[r] = v,
        }
    }

    pub fn cfc2(&self, r: u32) -> u32 {
        let r = (r & 31) as usize;
        match r {
            4 | 12 | 20 | 26 | 27 | 29 | 30 => sx16(self.c[r]) as u32,
            31 => self.flag_leido(),
            _ => self.c[r],
        }
    }

    pub fn ctc2(&mut self, r: u32, v: u32) {
        let r = (r & 31) as usize;
        if r == 31 {
            self.flag = v & 0x7FFF_F000;
        } else {
            self.c[r] = v;
        }
    }

    fn flag_leido(&self) -> u32 {
        let f = self.flag & 0x7FFF_F000;
        if f & 0x7F87_E000 != 0 {
            f | 0x8000_0000
        } else {
            f
        }
    }

    // --- Registros con nombre -------------------------------------------------------------------------------------

    fn v(&self, n: usize) -> [i64; 3] {
        if n == 3 {
            return [self.ir(1), self.ir(2), self.ir(3)];
        }
        let xy = self.d[n * 2];
        let z = self.d[n * 2 + 1];
        [sx16(xy) as i64, sx16(xy >> 16) as i64, sx16(z) as i64]
    }

    fn ir(&self, i: usize) -> i64 {
        sx16(self.d[8 + i]) as i64
    }

    fn set_ir(&mut self, i: usize, v: i32) {
        self.d[8 + i] = v as u32;
    }

    fn mac(&self, i: usize) -> i64 {
        self.d[24 + i] as i32 as i64
    }

    /// Matriz `n` (0 rotación, 1 luz, 2 color de la luz, 3 la «basura» de MVMVA).
    fn matriz(&self, n: usize) -> [[i64; 3]; 3] {
        if n == 3 {
            let r = (self.d[6] & 0xFF) as i64;
            let rt13 = sx16(self.c[1]) as i64;
            let rt22 = sx16(self.c[2]) as i64;
            return [
                [-(r << 4), r << 4, self.ir(0)],
                [rt13, rt13, rt13],
                [rt22, rt22, rt22],
            ];
        }
        let b = n * 8;
        let e = |k: usize| -> i64 {
            let w = self.c[b + k / 2];
            if k.is_multiple_of(2) {
                sx16(w) as i64
            } else {
                sx16(w >> 16) as i64
            }
        };
        [[e(0), e(1), e(2)], [e(3), e(4), e(5)], [e(6), e(7), e(8)]]
    }

    /// Vector de traslación `n` (0 TR, 1 BK, 2 FC, 3 nada).
    fn traslacion(&self, n: usize) -> [i64; 3] {
        match n {
            0 => [
                self.c[5] as i32 as i64,
                self.c[6] as i32 as i64,
                self.c[7] as i32 as i64,
            ],
            1 => [
                self.c[13] as i32 as i64,
                self.c[14] as i32 as i64,
                self.c[15] as i32 as i64,
            ],
            2 => self.fc(),
            _ => [0; 3],
        }
    }

    fn fc(&self) -> [i64; 3] {
        [
            self.c[21] as i32 as i64,
            self.c[22] as i32 as i64,
            self.c[23] as i32 as i64,
        ]
    }

    fn rgbc(&self) -> [i64; 3] {
        let v = self.d[6];
        [
            (v & 0xFF) as i64,
            ((v >> 8) & 0xFF) as i64,
            ((v >> 16) & 0xFF) as i64,
        ]
    }

    // --- Banderas y saturaciones ----------------------------------------------------------------------------------

    /// Comprueba el desbordamiento de 44 bits de MAC1-3 (`i` 1..3) y devuelve el valor con el signo de 44 bits.
    fn chk(&mut self, i: usize, v: i64) -> i64 {
        if v > 0x7FF_FFFF_FFFF {
            self.flag |= 1 << (31 - i);
        } else if v < -0x800_0000_0000 {
            self.flag |= 1 << (28 - i);
        }
        sext44(v)
    }

    fn set_mac(&mut self, i: usize, v: i64, shift: u32) {
        let v = self.chk(i, v);
        self.d[24 + i] = (v >> shift) as i32 as u32;
    }

    fn mac0(&mut self, v: i64) -> i64 {
        if v > 0x7FFF_FFFF {
            self.flag |= 1 << 16;
        } else if v < -0x8000_0000 {
            self.flag |= 1 << 15;
        }
        self.d[24] = v as i32 as u32;
        v
    }

    fn lim_ir(&mut self, i: usize, v: i64, lm: bool) -> i32 {
        let min = if lm { 0 } else { -0x8000 };
        if v < min {
            self.flag |= 1 << (25 - i);
            min as i32
        } else if v > 0x7FFF {
            self.flag |= 1 << (25 - i);
            0x7FFF
        } else {
            v as i32
        }
    }

    fn ir_desde_mac(&mut self, lm: bool) {
        for i in 1..=3 {
            let m = self.mac(i);
            let v = self.lim_ir(i, m, lm);
            self.set_ir(i, v);
        }
    }

    fn lim_color(&mut self, i: usize, v: i64) -> u32 {
        if v < 0 {
            self.flag |= 1 << (22 - i);
            0
        } else if v > 0xFF {
            self.flag |= 1 << (22 - i);
            0xFF
        } else {
            v as u32
        }
    }

    fn empuja_color(&mut self) {
        let r = self.lim_color(1, self.mac(1) >> 4);
        let g = self.lim_color(2, self.mac(2) >> 4);
        let b = self.lim_color(3, self.mac(3) >> 4);
        let code = self.d[6] & 0xFF00_0000;
        self.d[20] = self.d[21];
        self.d[21] = self.d[22];
        self.d[22] = r | (g << 8) | (b << 16) | code;
    }

    fn empuja_sz(&mut self, v: i64) {
        let z = if v < 0 {
            self.flag |= 1 << 18;
            0
        } else if v > 0xFFFF {
            self.flag |= 1 << 18;
            0xFFFF
        } else {
            v as u32
        };
        self.d[16] = self.d[17];
        self.d[17] = self.d[18];
        self.d[18] = self.d[19];
        self.d[19] = z;
    }

    fn lim_sxy(&mut self, v: i64, bit: u32) -> i32 {
        if v < -0x400 {
            self.flag |= 1 << bit;
            -0x400
        } else if v > 0x3FF {
            self.flag |= 1 << bit;
            0x3FF
        } else {
            v as i32
        }
    }

    // --- Órdenes --------------------------------------------------------------------------------------------------

    /// Ejecuta la orden `cmd` (los 25 bits bajos de `cop2`).
    pub fn cop2(&mut self, cmd: u32) {
        self.flag = 0;
        let sf = if cmd & (1 << 19) != 0 { 12 } else { 0 };
        let lm = cmd & (1 << 10) != 0;
        match cmd & 0x3F {
            0x01 => self.rtp(0, sf, lm, true),
            0x30 => {
                self.rtp(0, sf, lm, false);
                self.rtp(1, sf, lm, false);
                self.rtp(2, sf, lm, true);
            }
            0x06 => self.nclip(),
            0x0C => self.op(sf, lm),
            0x10 => self.dpcs(sf, lm, false),
            0x2A => {
                for _ in 0..3 {
                    self.dpcs(sf, lm, true);
                }
            }
            0x11 => self.intpl(sf, lm),
            0x12 => self.mvmva(cmd, sf, lm),
            0x13 => self.nc(0, sf, lm, Modo::Profundidad),
            0x16 => {
                for n in 0..3 {
                    self.nc(n, sf, lm, Modo::Profundidad);
                }
            }
            0x1B => self.nc(0, sf, lm, Modo::Color),
            0x3F => {
                for n in 0..3 {
                    self.nc(n, sf, lm, Modo::Color);
                }
            }
            0x1E => self.nc(0, sf, lm, Modo::Normal),
            0x20 => {
                for n in 0..3 {
                    self.nc(n, sf, lm, Modo::Normal);
                }
            }
            0x1C => self.cc(sf, lm, false),
            0x14 => self.cc(sf, lm, true),
            0x28 => self.sqr(sf, lm),
            0x29 => self.dcpl(sf, lm),
            0x2D => {
                let s = self.d[17] as i64 + self.d[18] as i64 + self.d[19] as i64;
                let m = self.mac0(sx16(self.c[29]) as i64 * s);
                self.otz(m);
            }
            0x2E => {
                let s =
                    self.d[16] as i64 + self.d[17] as i64 + self.d[18] as i64 + self.d[19] as i64;
                let m = self.mac0(sx16(self.c[30]) as i64 * s);
                self.otz(m);
            }
            0x3D => self.gp(sf, lm, false),
            0x3E => self.gp(sf, lm, true),
            _ => {}
        }
    }

    fn otz(&mut self, m: i64) {
        let v = m >> 12;
        self.d[7] = if v < 0 {
            self.flag |= 1 << 18;
            0
        } else if v > 0xFFFF {
            self.flag |= 1 << 18;
            0xFFFF
        } else {
            v as u32
        };
    }

    /// Producto matriz-vector más traslación (`T*1000h + M*V`), dejado en MAC1-3 con el desplazamiento `sf`.
    fn mat_vec(&mut self, m: &[[i64; 3]; 3], v: &[i64; 3], t: &[i64; 3], sf: u32) {
        for i in 0..3 {
            let mut acc = self.chk(i + 1, t[i] << 12);
            for k in 0..3 {
                acc = self.chk(i + 1, acc + m[i][k] * v[k]);
            }
            self.d[25 + i] = (acc >> sf) as i32 as u32;
        }
    }

    fn rtp(&mut self, n: usize, sf: u32, lm: bool, ultimo: bool) {
        let v = self.v(n);
        let rt = self.matriz(0);
        let tr = self.traslacion(0);
        let mut mac3_sin = 0i64;
        for i in 0..3 {
            let mut acc = self.chk(i + 1, tr[i] << 12);
            for k in 0..3 {
                acc = self.chk(i + 1, acc + rt[i][k] * v[k]);
            }
            self.d[25 + i] = (acc >> sf) as i32 as u32;
            if i == 2 {
                mac3_sin = acc;
            }
        }
        let ir1 = self.lim_ir(1, self.mac(1), lm);
        let ir2 = self.lim_ir(2, self.mac(2), lm);
        self.set_ir(1, ir1);
        self.set_ir(2, ir2);
        // IR3: el valor se satura con MAC3; la bandera, con MAC3 SAR 12 (sea cual sea sf).
        let m3 = self.mac(3);
        let min = if lm { 0 } else { -0x8000 };
        let ir3 = m3.clamp(min, 0x7FFF) as i32;
        let f = mac3_sin >> 12;
        if !(-0x8000..=0x7FFF).contains(&f) {
            self.flag |= 1 << 22;
        }
        self.set_ir(3, ir3);
        self.empuja_sz(mac3_sin >> 12);
        // División UNR.
        let h = self.c[26] & 0xFFFF;
        let sz3 = self.d[19];
        let q: i64 = if h < sz3 * 2 {
            let z = (sz3 as u16).leading_zeros();
            let nn = (h as i64) << z;
            let d = (sz3 as i64) << z;
            let u = unr(((d - 0x7FC0) >> 7) as usize) as i64 + 0x101;
            let d = (0x200_0080 - d * u) >> 8;
            let d = (0x80 + d * u) >> 8;
            ((nn * d + 0x8000) >> 16).min(0x1FFFF)
        } else {
            self.flag |= 1 << 17;
            0x1FFFF
        };
        let ofx = self.c[24] as i32 as i64;
        let ofy = self.c[25] as i32 as i64;
        let sx = self.mac0(q * ir1 as i64 + ofx) >> 16;
        let sy = self.mac0(q * ir2 as i64 + ofy) >> 16;
        let sx = self.lim_sxy(sx, 14);
        let sy = self.lim_sxy(sy, 13);
        self.d[12] = self.d[13];
        self.d[13] = self.d[14];
        self.d[14] = (sx as u32 & 0xFFFF) | ((sy as u32) << 16);
        self.d[15] = self.d[14];
        if ultimo {
            let dqa = sx16(self.c[27]) as i64;
            let dqb = self.c[28] as i32 as i64;
            let m = self.mac0(q * dqa + dqb);
            let ir0 = m >> 12;
            let ir0 = if ir0 < 0 {
                self.flag |= 1 << 12;
                0
            } else if ir0 > 0x1000 {
                self.flag |= 1 << 12;
                0x1000
            } else {
                ir0
            };
            self.d[8] = ir0 as u32;
        }
    }

    fn nclip(&mut self) {
        let p = |w: u32| -> (i64, i64) { (sx16(w) as i64, sx16(w >> 16) as i64) };
        let (x0, y0) = p(self.d[12]);
        let (x1, y1) = p(self.d[13]);
        let (x2, y2) = p(self.d[14]);
        self.mac0(x0 * y1 + x1 * y2 + x2 * y0 - x0 * y2 - x1 * y0 - x2 * y1);
    }

    fn op(&mut self, sf: u32, lm: bool) {
        let rt = self.matriz(0);
        let (d1, d2, d3) = (rt[0][0], rt[1][1], rt[2][2]);
        let (i1, i2, i3) = (self.ir(1), self.ir(2), self.ir(3));
        let r = [i3 * d2 - i2 * d3, i1 * d3 - i3 * d1, i2 * d1 - i1 * d2];
        for (i, v) in r.iter().enumerate() {
            self.set_mac(i + 1, *v, sf);
        }
        self.ir_desde_mac(lm);
    }

    fn sqr(&mut self, sf: u32, lm: bool) {
        for i in 1..=3 {
            let v = self.ir(i);
            self.set_mac(i, v * v, sf);
        }
        self.ir_desde_mac(lm);
    }

    fn mvmva(&mut self, cmd: u32, sf: u32, lm: bool) {
        let mx = ((cmd >> 17) & 3) as usize;
        let vn = ((cmd >> 15) & 3) as usize;
        let cv = ((cmd >> 13) & 3) as usize;
        let m = self.matriz(mx);
        let v = self.v(vn);
        if cv == 2 {
            // Fallo del hardware con FC: la primera columna solo cuenta para las banderas.
            let t = self.fc();
            for i in 0..3 {
                let a = self.chk(i + 1, t[i] << 12);
                let a = self.chk(i + 1, a + m[i][0] * v[0]);
                self.lim_ir(i + 1, a >> sf, false);
                let mut acc = self.chk(i + 1, m[i][1] * v[1]);
                acc = self.chk(i + 1, acc + m[i][2] * v[2]);
                self.d[25 + i] = (acc >> sf) as i32 as u32;
            }
        } else {
            let t = self.traslacion(cv);
            self.mat_vec(&m, &v, &t, sf);
        }
        self.ir_desde_mac(lm);
    }

    /// Interpolación hacia el color lejano (FC) con IR0, partiendo de MAC1-3 sin desplazar (`m`).
    fn interpola(&mut self, m: [i64; 3], sf: u32, lm: bool) {
        let fc = self.fc();
        let ir0 = self.ir(0);
        let mut ir = [0i64; 3];
        for i in 0..3 {
            let a = self.chk(i + 1, (fc[i] << 12) - m[i]);
            ir[i] = self.lim_ir(i + 1, a >> sf, false) as i64;
        }
        for i in 0..3 {
            let a = self.chk(i + 1, ir[i] * ir0 + m[i]);
            self.d[25 + i] = (a >> sf) as i32 as u32;
        }
        self.ir_desde_mac(lm);
        self.empuja_color();
    }

    fn dpcs(&mut self, sf: u32, lm: bool, de_fifo: bool) {
        let c = if de_fifo {
            let v = self.d[20];
            [
                (v & 0xFF) as i64,
                ((v >> 8) & 0xFF) as i64,
                ((v >> 16) & 0xFF) as i64,
            ]
        } else {
            self.rgbc()
        };
        let m = [c[0] << 16, c[1] << 16, c[2] << 16];
        let m = [self.chk(1, m[0]), self.chk(2, m[1]), self.chk(3, m[2])];
        self.interpola(m, sf, lm);
    }

    fn intpl(&mut self, sf: u32, lm: bool) {
        let m = [self.ir(1) << 12, self.ir(2) << 12, self.ir(3) << 12];
        let m = [self.chk(1, m[0]), self.chk(2, m[1]), self.chk(3, m[2])];
        self.interpola(m, sf, lm);
    }

    fn dcpl(&mut self, sf: u32, lm: bool) {
        let c = self.rgbc();
        let m = [
            (c[0] * self.ir(1)) << 4,
            (c[1] * self.ir(2)) << 4,
            (c[2] * self.ir(3)) << 4,
        ];
        let m = [self.chk(1, m[0]), self.chk(2, m[1]), self.chk(3, m[2])];
        self.interpola(m, sf, lm);
    }

    /// Luz de fondo más color de la luz por IR: `IR = lim((BK*1000h + LCM*IR) SAR sf)`.
    fn luz_color(&mut self, sf: u32, lm: bool) {
        let lcm = self.matriz(2);
        let bk = self.traslacion(1);
        let v = [self.ir(1), self.ir(2), self.ir(3)];
        self.mat_vec(&lcm, &v, &bk, sf);
        self.ir_desde_mac(lm);
    }

    fn nc(&mut self, n: usize, sf: u32, lm: bool, modo: Modo) {
        let llm = self.matriz(1);
        let v = self.v(n);
        self.mat_vec(&llm, &v, &[0; 3], sf);
        self.ir_desde_mac(lm);
        self.luz_color(sf, lm);
        self.acaba_color(sf, lm, modo);
    }

    fn cc(&mut self, sf: u32, lm: bool, profundidad: bool) {
        self.luz_color(sf, lm);
        self.acaba_color(
            sf,
            lm,
            if profundidad {
                Modo::Profundidad
            } else {
                Modo::Color
            },
        );
    }

    fn acaba_color(&mut self, sf: u32, lm: bool, modo: Modo) {
        match modo {
            Modo::Normal => {
                for i in 1..=3 {
                    let v = self.ir(i);
                    self.d[24 + i] = v as i32 as u32;
                }
                self.empuja_color();
            }
            Modo::Color => {
                let c = self.rgbc();
                for i in 1..=3 {
                    let v = (c[i - 1] * self.ir(i)) << 4;
                    self.set_mac(i, v, sf);
                }
                self.ir_desde_mac(lm);
                self.empuja_color();
            }
            Modo::Profundidad => {
                let c = self.rgbc();
                let mut m = [0i64; 3];
                for i in 1..=3 {
                    m[i - 1] = self.chk(i, (c[i - 1] * self.ir(i)) << 4);
                }
                self.interpola(m, sf, lm);
            }
        }
    }

    fn gp(&mut self, sf: u32, lm: bool, suma: bool) {
        let ir0 = self.ir(0);
        for i in 1..=3 {
            let base = if suma { self.mac(i) << sf } else { 0 };
            let v = base + ir0 * self.ir(i);
            self.set_mac(i, v, sf);
        }
        self.ir_desde_mac(lm);
        self.empuja_color();
    }
}

#[derive(Clone, Copy)]
enum Modo {
    Normal,
    Color,
    Profundidad,
}

// --- Puente con el C (gte_nativo.h) -------------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn nat_gte_mtc2(r: u32, v: u32) {
    con(|g| g.mtc2(r, v));
}

#[unsafe(no_mangle)]
pub extern "C" fn nat_gte_mfc2(r: u32) -> u32 {
    con(|g| g.mfc2(r))
}

#[unsafe(no_mangle)]
pub extern "C" fn nat_gte_ctc2(r: u32, v: u32) {
    con(|g| g.ctc2(r, v));
}

#[unsafe(no_mangle)]
pub extern "C" fn nat_gte_cfc2(r: u32) -> u32 {
    con(|g| g.cfc2(r))
}

#[unsafe(no_mangle)]
pub extern "C" fn nat_gte_cop2(cmd: u32) {
    con(|g| g.cop2(cmd));
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lzcr_cuenta_ceros_y_unos() {
        let mut g = Gte::new();
        g.mtc2(30, 0x0000_FFFF);
        assert_eq!(g.mfc2(31), 16);
        g.mtc2(30, 0xFFF0_0000);
        assert_eq!(g.mfc2(31), 12);
        g.mtc2(30, 0);
        assert_eq!(g.mfc2(31), 32);
    }

    #[test]
    fn sqr_y_banderas() {
        let mut g = Gte::new();
        g.mtc2(9, 0x100);
        g.mtc2(10, 0xFFFF_FF00);
        g.mtc2(11, 0x7FFF);
        g.cop2(0x0A8_0428); // SQR sf=1 (gte_sqr12)
        assert_eq!(g.mfc2(25), 0x10);
        assert_eq!(g.mfc2(26), 0x10);
        assert_eq!(g.mfc2(27), (0x7FFF * 0x7FFF) >> 12);
    }

    #[test]
    fn rtps_identidad() {
        let mut g = Gte::new();
        // Rotación identidad (1.0 = 0x1000), traslación (0,0,1000), H=256, OFX=OFY=0.
        g.ctc2(0, 0x1000);
        g.ctc2(2, 0x1000);
        g.ctc2(4, 0x1000);
        g.ctc2(7, 1000);
        g.ctc2(26, 256);
        g.mtc2(0, (100u32 & 0xFFFF) | (50 << 16));
        g.mtc2(1, 0);
        g.cop2(0x018_0001);
        assert_eq!(g.mfc2(19), 1000);
        // 100 * 256 / 1000 = 25.6 -> 25; 50 -> 12.8 -> 12.
        let sxy = g.mfc2(14);
        assert_eq!(sxy as i16, 25);
        assert_eq!((sxy >> 16) as i16, 12);
        assert_eq!(g.cfc2(31) & 0x7FFF_F000, 0);
    }

    #[test]
    fn irgb_orgb() {
        let mut g = Gte::new();
        g.mtc2(28, 0x7FFF);
        assert_eq!(g.mfc2(9), 0xF80);
        assert_eq!(g.mfc2(29), 0x7FFF);
    }
}
