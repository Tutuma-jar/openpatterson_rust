//! Los modelos 3D y los actores animados de la shell (`src/shell/model.c`, `actor_track.c` y `view.c`, y las partes de
//! `menu.c` que los cargan y dibujan, del decomp): el empleado y el oficial de las dos variantes del título.
//!
//! Se hace como el original, con las cuentas del GTE en enteros: la pose de la clave en curso se interpola en 16.16 y
//! se pasa al modelo (`Model_ApplyPose`), su matriz se monta con la de la vista (`Pose_SetMatrix`) y su luz con la
//! pose (`Pose_SetLight`), y cada cara se proyecta (`RTPT`), se descarta si está lejos, de espaldas o fuera de la
//! pantalla, se ilumina por vértice (`NCCT`) y va a la tabla de ordenación por su z media (`AVSZ3`). Sale una lista de
//! triángulos ya en coordenadas de pantalla, que se pintan con las imágenes en el orden de la tabla.
//!
//! Lo que ningún dato del disco usa no está (informe F8): de los siete tipos de malla de `Model_Load`, solo GT3 (los
//! cuatro actores de `mtitle1` y `mtitle2` llevan `flags` 3), así que tampoco el mapa de entorno
//! (`Model_InitEnvMap`, `Model_UpdateEnvMap`); la mezcla de luces (`Model_StepLightBlend` sale siempre con -8: nadie
//! escribe `lightBlend.steps`, model.c:526); los `MenuModel` (los dos registros de modelo del disco se llaman
//! `NULL` y `MenuModel_Load` no crea nada, menu.c:826), y las cajas y contadores de depuración de `Model_Draw`.

use std::sync::Arc;

use assets::gfx;
use assets::sst;
use sim::gte::{Matriz, aplicar_lv, mul_matrix2, rot_xyz};

use super::dibujo::{Lista, Triangulo};

/// El centro de la pantalla de la shell (`g_Gfx.centerX`, `centerY`): con `Gfx_SetMode(2, …)` (shell_main.c:163)
/// `(x + xEnd) >> 1` y `(y + yEnd) >> 1` de 0..511 y 0..239 (gfx.c:103-104).
pub const CENTRO: [i32; 2] = [255, 119];
/// La distancia de proyección (`SetGeomScreen(d)`, gfx.c:123): `(f32) 512 · 1.7320508f · 0.5f`, truncada.
pub const DISTANCIA: i64 = 443;
/// La corrección de aspecto del modo 2 (gfx.c:75-77; la aplica `Pose_SetMatrix`, view.c:67-73): la fila Y de la
/// vista por 5/8.
const ASPECTO: (i32, i32) = (5, 8);
/// `InitGeom` (SLUS 0x8001BAA0): `ZSF3` 0x155 (la z media de AVSZ3 es la cuarta parte de la suma de las tres),
/// `DQA` 0xEF9E y `DQB` 0x1400000.
const ZSF3: i64 = 0x155;
const DQA: i64 = -0x1062;
const DQB: i64 = 0x140_0000;
/// `MODEL_CULLED` (model.c:738): la cara está demasiado lejos (`otz >= 0x4E1`); también el límite de las esquinas de
/// la caja (model.c:757).
const LEJOS: i64 = 0x4E1;
/// Lo que se suma a la z media para la entrada de la tabla (`MODEL_LINK(prim, 0x100)`, model.c:752).
const OT_MODELO: i32 = 0x100;
/// Los bits de `FLAG` que encienden su bit 31 (el error que mira `flg < 0`).
const BANDERAS_ERROR: u32 = 0x7F87_E000;

/// `MODEL_TYPE`, `MODEL_GT3` y `MODEL_SEMITRANS` (shell.h:132-140).
pub const TIPO: i32 = 0x3F;
pub const GT3: i32 = 3;
pub const SEMITRANSPARENTE: i32 = 0x40;

/// La vista de los modelos (`g_ViewState`, `View_Set`): su posición y su giro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vista {
    pub pos: [i32; 3],
    pub rot: [i16; 3],
}

/// La posición de la vista del título (`k_TitleEnter_ViewPos`, SHELL.BIN 0x8003A7A0, un `VECTOR`), que
/// `TitleMenu_OnEnter` pasa a `View_Set` con giro cero (title_menu.c:133-135).
pub const VISTA_TITULO: u32 = 0x8003_A7A0;

/// Lee [`VISTA_TITULO`] de los bytes de `SHELL.BIN` (un overlay que se carga tal cual en 0x80039D90).
pub fn vista_del_titulo(exe: &[u8]) -> Result<[i32; 3], String> {
    let ov = assets::exe::Overlay::parse(exe).map_err(|e| format!("SHELL.BIN: {e}"))?;
    let o = ov
        .image()
        .offset(VISTA_TITULO)
        .filter(|o| o + 12 <= exe.len())
        .ok_or("SHELL.BIN: no llega a k_TitleEnter_ViewPos")?;
    let w = |k: usize| i32::from_le_bytes(exe[o + 4 * k..o + 4 * k + 4].try_into().unwrap());
    Ok([w(0), w(1), w(2)])
}

// --- El GTE ---------------------------------------------------------------------------------------------------------

/// Lo que la shell carga en el GTE para dibujar un modelo: la matriz de giro y la traslación (`Pose_SetMatrix`), las
/// matrices de luz y de color y el color de fondo (`Pose_SetLight`) y el centro de proyección (`SetGeomOffset`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gte {
    rt: Matriz,
    tr: [i32; 3],
    llm: Matriz,
    lcm: Matriz,
    bk: [i32; 3],
    /// En píxeles (`OFX`/`OFY` son 16.16).
    of: [i32; 2],
}

impl Default for Gte {
    /// Tras `Gfx_SetMode` (gfx.c:125-127): `InitGeom` y `SetGeomOffset(w >> 1, h >> 1)`.
    fn default() -> Self {
        Self {
            rt: [[0; 3]; 3],
            tr: [0; 3],
            llm: [[0; 3]; 3],
            lcm: [[0; 3]; 3],
            bk: [0; 3],
            of: [256, 120],
        }
    }
}

/// La tabla de la división UNR del GTE (psx-spx).
fn unr(i: i64) -> i64 {
    ((0x40000 / (i + 0x100) + 1) / 2 - 0x101).max(0)
}

/// `H / SZ3` en 16.16 como la hace el GTE (con desbordamiento, bit 17, si `H >= 2 · SZ3`).
fn division(h: i64, sz: i64, flag: &mut u32) -> i64 {
    if h < sz * 2 {
        let z = (sz as u16).leading_zeros();
        let n = h << z;
        let d = sz << z;
        let u = unr((d - 0x7FC0) >> 7) + 0x101;
        let d = (0x200_0080 - d * u) >> 8;
        let d = (0x80 + d * u) >> 8;
        ((n * d + 0x8000) >> 16).min(0x1FFFF)
    } else {
        *flag |= 1 << 17;
        0x1FFFF
    }
}

/// El desbordamiento de 44 bits de MAC1–3 (bits 30–28 y 27–25) y el valor con el signo de 44 bits.
fn chk(flag: &mut u32, i: usize, v: i64) -> i64 {
    if v > 0x7FF_FFFF_FFFF {
        *flag |= 1 << (31 - i);
    } else if v < -0x800_0000_0000 {
        *flag |= 1 << (28 - i);
    }
    (v << 20) >> 20
}

/// El desbordamiento de MAC0 (bits 16 y 15).
fn mac0(flag: &mut u32, v: i64) -> i64 {
    if v > 0x7FFF_FFFF {
        *flag |= 1 << 16;
    } else if v < -0x8000_0000 {
        *flag |= 1 << 15;
    }
    v
}

/// IR1–3 saturados (bits 24–22): de -0x8000, o de 0 con `lm`, a 0x7FFF.
fn lim_ir(flag: &mut u32, i: usize, v: i64, lm: bool) -> i64 {
    let min = if lm { 0 } else { -0x8000 };
    if v < min || v > 0x7FFF {
        *flag |= 1 << (25 - i);
    }
    v.clamp(min, 0x7FFF)
}

/// `MAC = (T << 12) + M · V`, desplazado 12 (`sf = 1`) y leído como 32 bits.
fn mat_vec(flag: &mut u32, m: &Matriz, v: [i64; 3], t: [i32; 3]) -> [i64; 3] {
    std::array::from_fn(|i| {
        let mut acc = chk(flag, i + 1, i64::from(t[i]) << 12);
        for (k, &x) in v.iter().enumerate() {
            acc = chk(flag, i + 1, acc + i64::from(m[i][k] as i16) * x);
        }
        i64::from((acc >> 12) as i32)
    })
}

/// Un vértice proyectado: su punto de pantalla, su z y el cociente de la división.
struct Proyectado {
    sxy: [i16; 2],
    sz: i64,
    q: i64,
}

impl Gte {
    /// `SetGeomOffset(x, y)`.
    pub fn centro(&mut self, x: i32, y: i32) {
        self.of = [x, y];
    }

    /// Un paso de `RTPS`/`RTPT` (`sf = 1`, `lm = 0`) sobre `v`, con sus banderas en `flag`.
    fn rtp(&self, v: [i16; 3], flag: &mut u32) -> Proyectado {
        let v = v.map(i64::from);
        let mut mac = [0i64; 3];
        let mut mac3 = 0;
        for (i, m) in mac.iter_mut().enumerate() {
            let mut acc = chk(flag, i + 1, i64::from(self.tr[i]) << 12);
            for (k, &x) in v.iter().enumerate() {
                acc = chk(flag, i + 1, acc + i64::from(self.rt[i][k] as i16) * x);
            }
            *m = i64::from((acc >> 12) as i32);
            if i == 2 {
                mac3 = acc;
            }
        }
        let ir1 = lim_ir(flag, 1, mac[0], false);
        let ir2 = lim_ir(flag, 2, mac[1], false);
        // IR3: la bandera sale de MAC3 SAR 12.
        if !(-0x8000..=0x7FFF).contains(&(mac3 >> 12)) {
            *flag |= 1 << 22;
        }
        let z = mac3 >> 12;
        if !(0..=0xFFFF).contains(&z) {
            *flag |= 1 << 18;
        }
        let sz = z.clamp(0, 0xFFFF);
        let q = division(DISTANCIA, sz, flag);
        let sx = mac0(flag, q * ir1 + (i64::from(self.of[0]) << 16)) >> 16;
        let sy = mac0(flag, q * ir2 + (i64::from(self.of[1]) << 16)) >> 16;
        let mut lim = |s: i64, bit: u32| {
            if !(-0x400..=0x3FF).contains(&s) {
                *flag |= 1 << bit;
            }
            s.clamp(-0x400, 0x3FF) as i16
        };
        let sxy = [lim(sx, 14), lim(sy, 13)];
        Proyectado { sxy, sz, q }
    }

    /// El final de `RTPS`/`RTPT`: `IR0 = (q · DQA + DQB) >> 12` (solo sus banderas cuentan aquí) y el bit 31 de
    /// `FLAG`.
    fn acabar(flag: &mut u32, q: i64) -> u32 {
        mac0(flag, q * DQA + DQB);
        if *flag & BANDERAS_ERROR != 0 {
            *flag |= 0x8000_0000;
        }
        *flag
    }

    /// `RotTransPers` (SLUS 0x8001E61C): `RTPS`, el punto de pantalla, `FLAG` y `SZ3 >> 2`.
    fn rot_trans_pers(&self, v: [i16; 3]) -> ([i16; 2], u32, i64) {
        let mut flag = 0;
        let p = self.rtp(v, &mut flag);
        let flag = Self::acabar(&mut flag, p.q);
        (p.sxy, flag, p.sz >> 2)
    }

    /// `RTPT` de una cara, `NCLIP` (`opz`) y `AVSZ3` (`otz`), como `MODEL_RTPT` (model.c:726-735).
    fn rtpt(&self, v: [[i16; 3]; 3]) -> ([[i16; 2]; 3], u32, i32, i64) {
        let mut flag = 0;
        let p = v.map(|v| self.rtp(v, &mut flag));
        let flag = Self::acabar(&mut flag, p[2].q);
        let [a, b, c] = [0, 1, 2].map(|k| p[k].sxy.map(i64::from));
        let opz =
            (a[0] * b[1] + b[0] * c[1] + c[0] * a[1] - a[0] * c[1] - b[0] * a[1] - c[0] * b[1])
                as i32;
        let otz = ((ZSF3 * (p[0].sz + p[1].sz + p[2].sz)) >> 12).clamp(0, 0xFFFF);
        (p.map(|p| p.sxy), flag, opz, otz)
    }

    /// `NCCT` (`sf = 1`, `lm = 1`): el color de tres vértices de normales `n` con el color `rgb` del modelo.
    fn ncct(&self, n: [[i16; 3]; 3], rgb: [u8; 3]) -> [[u8; 3]; 3] {
        let mut flag = 0;
        n.map(|n| {
            let ir = mat_vec(&mut flag, &self.llm, n.map(i64::from), [0; 3]);
            let ir: [i64; 3] = std::array::from_fn(|i| lim_ir(&mut flag, i + 1, ir[i], true));
            let ir = mat_vec(&mut flag, &self.lcm, ir, self.bk);
            let ir: [i64; 3] = std::array::from_fn(|i| lim_ir(&mut flag, i + 1, ir[i], true));
            std::array::from_fn(|i| {
                let m = chk(&mut flag, i + 1, (i64::from(rgb[i]) * ir[i]) << 4);
                let m = i64::from((m >> 12) as i32);
                (m >> 4).clamp(0, 0xFF) as u8
            })
        })
    }
}

/// `ScaleMatrix` (SLUS 0x800165D8): cada columna `j` por `v[j]`, `>> 12` y en 16 bits.
fn escalar(m: &Matriz, v: [i32; 3]) -> Matriz {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| ((m[i][j] as i16 as i32).wrapping_mul(v[j]) >> 12) as i16 as i32)
    })
}

// --- El modelo ------------------------------------------------------------------------------------------------------

/// Lo que se aplica a un modelo al dibujarlo (`ModelXform`, shell.h:1081).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pose {
    pub pos: [i32; 3],
    pub rot: [i16; 3],
    /// Se aplica `escala` (`scaled`).
    pub escalada: bool,
    pub escala: [i32; 3],
    /// Una fila por luz, su dirección cambiada de signo (`light`).
    pub luz: Matriz,
    /// Una columna por luz, con las filas R, G y B (`color`).
    pub color: Matriz,
    /// El color de fondo de la luz (`back`).
    pub fondo: [u8; 3],
}

impl Pose {
    /// `Pose_SetLight` (view.c:34-43): la luz girada con el modelo (`MulMatrix0(light, RotMatrix(rot))`), el color y
    /// el fondo (`SetBackColor`, SLUS 0x80020A58, los pasa con 4 bits más).
    pub fn poner_luz(&self, g: &mut Gte) {
        let r = rot_xyz(self.rot.map(i32::from));
        g.llm = mul_matrix2(&self.luz, &r);
        g.lcm = self.color;
        g.bk = self.fondo.map(|c| i32::from(c) << 4);
    }

    /// `Pose_SetMatrix` (view.c:46-85): el giro (y la escala) del modelo por el de la vista, con la fila Y de la vista
    /// corregida de aspecto, y la traslación de la cámara más la del modelo, en ejes de la vista.
    pub fn poner_matriz(&self, vista: &Vista, g: &mut Gte) {
        let mut m = rot_xyz(self.rot.map(i32::from));
        if self.escalada {
            m = escalar(&m, self.escala);
        }
        let mut v = rot_xyz(vista.rot.map(i32::from));
        for x in &mut v[1] {
            *x = (*x * ASPECTO.0 / ASPECTO.1) as i16 as i32;
        }
        let a = aplicar_lv(&v, vista.pos.map(i32::wrapping_neg));
        let b = aplicar_lv(&v, self.pos);
        g.tr = std::array::from_fn(|k| a[k].wrapping_add(b[k]));
        g.rt = mul_matrix2(&v, &m);
    }
}

/// Un modelo de menú (`Model`, `Model_Load` model.c:29-424): la malla del `.gfx`, su tipo, su color, su pose y su
/// animación en curso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modelo {
    malla: Arc<gfx::Model>,
    /// `flags & MODEL_TYPE`.
    pub tipo: i32,
    /// `MODEL_SEMITRANS`: las primitivas, semitransparentes.
    pub semi: bool,
    /// `col`: el color con que se iluminan los vértices.
    pub color: [u8; 3],
    pub pose: Pose,
    /// La animación en curso y su fotograma (`curAnim`, `curAnim->curFrame`).
    pub anim: usize,
    pub fotograma: usize,
    tick: i32,
    tick_max: i32,
    tick_inicio: i32,
    tick_paso: i32,
    /// La animación acaba de dar la vuelta (`looped`).
    pub vuelta: bool,
    /// Las ocho esquinas de la caja de la primera animación.
    caja: [[i16; 3]; 8],
    /// Lo que se resta a la z media en la tabla (`otBias`).
    pub ot_bias: i32,
    /// Dibuja `mezclados` en vez del fotograma (`blendOn`, `blendVerts`).
    pub mezcla: bool,
    pub mezclados: Vec<[i16; 3]>,
    /// El fotograma del último dibujo (`drawnVerts`; sin dibujar, los vértices de reposo del archivo).
    dibujados: Option<(usize, usize)>,
}

fn v3(v: &gfx::SVector) -> [i16; 3] {
    [v.x, v.y, v.z]
}

impl Modelo {
    /// `Model_Create(hdr, 0, flags, NULL, otBias)` (model.c:22): sin pose ni color, la luz blanca de frente, gris
    /// 0x80 y el primer fotograma de la primera animación. `None` sin ningún fotograma (el original lee el primero
    /// sin mirar).
    pub fn crear(malla: Arc<gfx::Model>, flags: i32, ot_bias: i32) -> Option<Self> {
        let primeros = &malla.anims.first()?.frames;
        let mut mn = v3(primeros.first()?.first()?);
        let mut mx = mn;
        // La caja de todos los fotogramas de la primera animación (model.c:290-334).
        for f in primeros {
            for v in f {
                let v = v3(v);
                for k in 0..3 {
                    mn[k] = mn[k].min(v[k]);
                    mx[k] = mx[k].max(v[k]);
                }
            }
        }
        let caja = [
            mn,
            [mx[0], mn[1], mn[2]],
            [mx[0], mn[1], mx[2]],
            [mn[0], mn[1], mx[2]],
            [mn[0], mx[1], mn[2]],
            [mx[0], mx[1], mn[2]],
            mx,
            [mn[0], mx[1], mx[2]],
        ];
        // Sin pose, una luz blanca de frente (model.c:72-84).
        let mut luz = [[0; 3]; 3];
        luz[0][2] = -0x1000;
        let mut color = [[0; 3]; 3];
        for f in &mut color {
            f[0] = 0x1000;
        }
        Some(Self {
            malla,
            tipo: flags & TIPO,
            semi: flags & SEMITRANSPARENTE != 0,
            color: [0x80; 3],
            pose: Pose {
                luz,
                color,
                fondo: [0x80; 3],
                ..Default::default()
            },
            anim: 0,
            fotograma: 0,
            // model.c:335-338.
            tick: 0,
            tick_max: 1,
            tick_inicio: 0,
            tick_paso: 2,
            vuelta: false,
            caja,
            ot_bias,
            mezcla: false,
            mezclados: Vec::new(),
            dibujados: None,
        })
    }

    /// El número de vértices (`trackVertCount`).
    pub fn vertices(&self) -> usize {
        self.malla.verts.len()
    }

    /// La animación `n` desde su primer fotograma (el `SetAnim` de actor_track.c:93-114 y menu.c:1299-1311); con una
    /// que no hay, nada. Un `n` negativo da la primera.
    pub fn poner_anim(&mut self, n: i32) {
        if self.malla.anims.len() as i32 - 1 < n {
            return;
        }
        self.anim = n.max(0) as usize;
        self.vuelta = false;
        self.tick = self.tick_inicio;
        self.fotograma = 0;
    }

    /// Los vértices del último dibujo (`drawnVerts`).
    fn dibujados(&self) -> Vec<[i16; 3]> {
        match self.dibujados {
            Some((a, f)) => self.malla.anims[a].frames[f].iter().map(v3).collect(),
            None => self.malla.verts.iter().map(v3).collect(),
        }
    }

    /// Los del primer fotograma de la animación `n` (`FindAnim(model, n)->firstFrame->verts`).
    fn primer_fotograma(&self, n: i32) -> Option<Vec<[i16; 3]>> {
        let a = self.malla.anims.get(usize::try_from(n).ok()?)?;
        Some(a.frames.first()?.iter().map(v3).collect())
    }

    /// Prepara el GTE para dibujar el modelo como `ActorTrack_Step`, `Menu_DrawActors` y `MenuModel_Draw`: la luz si
    /// su tipo la usa (G3, GT3 y GT4) y la matriz.
    pub fn preparar(&self, vista: &Vista, g: &mut Gte) {
        if matches!(self.tipo, 1 | 3 | 4) {
            self.pose.poner_luz(g);
        }
        self.pose.poner_matriz(vista, g);
    }

    /// `Model_Draw` (model.c:767-1126) de un GT3: si alguna esquina de su caja cae en pantalla, cada cara de cara a la
    /// vista y en pantalla va a la tabla con sus colores, y el reloj pasa al fotograma siguiente. Devuelve 1 si la caja
    /// queda fuera (y entonces no avanza), 0 si no.
    pub fn dibujar(&mut self, g: &Gte, lista: &mut Lista) -> i32 {
        // Las cuatro pruebas de la caja (model.c:755-762, 790-802): arriba, derecha, abajo e izquierda; en cada una,
        // alguna esquina delante y cerca con el valor >= 0.
        let esquinas = self.caja.map(|c| g.rot_trans_pers(c));
        let pruebas: [fn([i16; 2]) -> i32; 4] = [
            |s| i32::from(s[1]),
            |s| 0x1FF - i32::from(s[0]),
            |s| 0xEF - i32::from(s[1]),
            |s| i32::from(s[0]),
        ];
        for p in pruebas {
            let alguna = esquinas
                .iter()
                .any(|&(s, flag, z)| (z as u32) < LEJOS as u32 && (flag as i32) >= 0 && p(s) >= 0);
            if !alguna {
                return 1;
            }
        }
        // `Model_StepLightBlend`: sin `lightBlend.steps`, -8 (model.c:538).
        if self.tipo == GT3 {
            self.dibujar_gt3(g, lista);
        }
        // Sin mezcla, el reloj y el fotograma siguiente; al acabar, el primero y `looped` (model.c:1113-1124).
        if !self.mezcla {
            self.tick += self.tick_paso;
            self.vuelta = false;
            if self.tick > self.tick_max {
                self.tick = self.tick_inicio;
                self.fotograma += 1;
                if self.fotograma >= self.malla.anims[self.anim].frames.len() {
                    self.fotograma = 0;
                    self.vuelta = true;
                }
            }
        }
        0
    }

    /// El bloque de `MODEL_GT3` (model.c:999-1047).
    fn dibujar_gt3(&mut self, g: &Gte, lista: &mut Lista) {
        self.dibujados = Some((self.anim, self.fotograma));
        let malla = Arc::clone(&self.malla);
        let fotograma = &malla.anims[self.anim].frames[self.fotograma];
        let vert = |i: u16| -> [i16; 3] {
            if self.mezcla {
                self.mezclados
                    .get(usize::from(i))
                    .copied()
                    .unwrap_or_default()
            } else {
                v3(&fotograma[usize::from(i)])
            }
        };
        for cara in &malla.faces {
            let v = cara.verts.map(vert);
            let (xy, flag, opz, otz) = g.rtpt(v);
            if otz >= LEJOS || (flag as i32) < 0 || opz <= 0 {
                continue;
            }
            // `MODEL_IF_ON_SCREEN` (model.c:745-749): fuera si los tres quedan por un mismo lado de 512 × 240.
            let ys = xy.map(|p| i32::from(p[1]));
            let xs = xy.map(|p| i32::from(p[0]));
            if ys.iter().all(|&y| y < 0)
                || ys.iter().all(|&y| y - 0xEF > 0)
                || xs.iter().all(|&x| x < 0)
                || xs.iter().all(|&x| x - 0x1FF > 0)
            {
                continue;
            }
            let n = cara.normals.map(|i| v3(&malla.normals[usize::from(i)]));
            let colores = g.ncct(n, self.color);
            lista.triangulo(
                Triangulo {
                    xy,
                    uv: cara.uv,
                    colores,
                    tpage: cara.tpage,
                    clut: cara.clut,
                    semi: self.semi,
                },
                otz as i32 - self.ot_bias + OT_MODELO,
            );
        }
    }
}

// --- Las pistas de los actores --------------------------------------------------------------------------------------

/// Una pose en 16.16 tal como se interpola (`PoseFx`, shell.h:332): sus 16 vectores (los dos juegos de luz, con su
/// fondo, sus tres direcciones y sus tres colores; la posición y el giro), el centro de pantalla y la escala.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PoseFx {
    pub v: [[i32; 3]; 16],
    pub pantalla: [i32; 2],
    pub escala: i32,
}

/// Dónde está cada cosa en [`PoseFx::v`].
const LUZ: [usize; 2] = [0, 7];
const POS: usize = 14;
const ROT: usize = 15;

impl PoseFx {
    /// Desde el registro del guion (el `memcpy` de `Menu_Parse`, menu.c:494-495).
    pub fn de(p: &sst::Pose) -> Self {
        let t = |v: &sst::Vector| [v[0], v[1], v[2]];
        let mut v = [[0; 3]; 16];
        for (j, l) in p.light.iter().enumerate() {
            let b = LUZ[j];
            v[b] = t(&l.back);
            for k in 0..3 {
                v[b + 1 + k] = t(&l.dir[k]);
                v[b + 4 + k] = t(&l.color[k]);
            }
        }
        v[POS] = t(&p.pos);
        v[ROT] = t(&p.rot);
        Self {
            v,
            pantalla: [p.screen_x, p.screen_y],
            escala: p.scale,
        }
    }
}

/// `Vec3_StepDelta` (actor_track.c:176-189): `(b − a) / pasos` en `f32` y truncado; sin pasos, 0.
fn paso_vec(a: i32, b: i32, pasos: i32) -> i32 {
    if pasos <= 0 {
        return 0;
    }
    ((b as f32 - a as f32) / pasos as f32) as i32
}

/// `Int_StepDelta` (actor_track.c:192-198): la resta en 32 bits y luego la división en `f32`.
fn paso_int(a: i32, b: i32, pasos: i32) -> i32 {
    if pasos <= 0 {
        return 0;
    }
    (b.wrapping_sub(a) as f32 / pasos as f32) as i32
}

/// Una clave de la pista (`ActorKey`, shell.h:341).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clave {
    /// La pose de la clave y la que se aplica ahora (`key`, `cur`).
    pub clave: PoseFx,
    pub actual: PoseFx,
    /// Lo que cambia `actual` en cada paso hasta la clave siguiente (`step`).
    paso: PoseFx,
    /// El sonido al llegar (`sfxId`, `sfxArg`): sin `onSound` no suena.
    pub sonido: i32,
    pub sonido_arg: i32,
    /// El paso en curso y los pasos hasta la siguiente (`stepNo`, `steps`).
    pub n: i32,
    pub pasos: i32,
    pub anim: i32,
    /// Mezcla los vértices hacia el primer fotograma de la siguiente (`blend == 1`).
    pub mezcla: bool,
    /// `stepShift`: nadie lo escribe (shell.h:355).
    desplazamiento: u32,
}

/// La pista de un actor (`ActorTrack`, shell.h:358).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pista {
    pub claves: Vec<Clave>,
    /// La clave en curso (`cur`).
    pub actual: usize,
    /// Toma el segundo juego de luz de las poses (`altLight`).
    pub luz_alterna: bool,
    /// `ActorTrack_Prepare` ya calculó los pasos (`ready`).
    pub lista: bool,
    /// La pantalla puso la función de sonido (`onSound`, `Menu_SetSoundFn`, inlines.h:202-209): el título, con
    /// `Screen_PlaySfx` (title_menu.c:69).
    pub con_sonido: bool,
    /// El sonido que `ActorTrack_Step` pidió en el último paso (`cb(sfxId, sfxArg)`, actor_track.c:275-280), que la
    /// shell toca; `Screen_PlaySfx` no usa `sfxArg`.
    pub sonar: Option<i32>,
    faltan_buferes: bool,
    /// Los vértices mezclados (`vertBuf`), los de ahora en 16.16 (`vertCur`) y su paso (`vertDelta`).
    mezclados: Vec<[i16; 3]>,
    actuales: Vec<[i32; 3]>,
    pasos: Vec<[i32; 3]>,
}

impl Pista {
    /// `ActorTrack_AddKey` (actor_track.c:38-76) con lo que copia `Menu_Parse` del registro (menu.c:490-499): la
    /// mezcla se queda en 0 o 1, y con 1 la pista necesita sus búferes de vértices.
    pub fn anadir(&mut self, k: &sst::Key) {
        let mezcla = k.blend.clamp(0, 1) == 1;
        if mezcla {
            self.faltan_buferes = true;
        }
        let p = PoseFx::de(&k.pose);
        self.claves.push(Clave {
            clave: p,
            actual: p,
            paso: PoseFx::default(),
            sonido: k.sfx_id,
            sonido_arg: k.sfx_arg,
            n: 0,
            pasos: k.steps,
            anim: k.anim,
            mezcla,
            desplazamiento: 0,
        });
    }

    /// `ActorTrack_Prepare` (actor_track.c:119-172): el paso por fotograma de cada clave hacia la siguiente (la
    /// última, hacia la primera) y la animación de la clave en curso. -5 sin modelo, -6 con menos de dos claves.
    pub fn preparar(&mut self, modelo: Option<&mut Modelo>) -> i32 {
        let Some(m) = modelo else {
            return -5;
        };
        if self.claves.len() < 2 {
            return -6;
        }
        if self.faltan_buferes {
            // `malloc` sin borrar: aquí, a cero (solo se leen tras escribirlos, salvo si la primera clave mezcla).
            let n = m.vertices();
            self.mezclados = vec![[0; 3]; n];
            self.actuales = vec![[0; 3]; n];
            self.pasos = vec![[0; 3]; n];
            self.faltan_buferes = false;
        }
        let n = self.claves.len();
        for i in 0..n {
            let b = self.claves[(i + 1) % n].clave;
            let p = &mut self.claves[i];
            for k in 0..16 {
                for c in 0..3 {
                    p.paso.v[k][c] = paso_vec(p.clave.v[k][c], b.v[k][c], p.pasos);
                }
            }
            for c in 0..2 {
                p.paso.pantalla[c] = paso_int(p.clave.pantalla[c], b.pantalla[c], p.pasos);
            }
            p.paso.escala = paso_int(p.clave.escala, b.escala, p.pasos);
        }
        self.lista = true;
        m.poner_anim(self.claves[self.actual].anim);
        0
    }

    /// Pasa a la clave siguiente, en bucle, con su animación y, si mezcla, el paso de los vértices de ahora a los del
    /// primer fotograma de la que sigue (lo común de `ActorTrack_Step` y `ActorTrack_NextKey`).
    fn a_la_siguiente(&mut self, m: &mut Modelo) {
        let n = self.claves.len();
        let c = &mut self.claves[self.actual];
        c.n = 0;
        c.actual = c.clave;
        self.actual = (self.actual + 1) % n;
        m.poner_anim(self.claves[self.actual].anim);
        if self.claves[self.actual].mezcla {
            let sig = self.claves[(self.actual + 1) % n].anim;
            let sh = self.claves[self.actual].desplazamiento;
            let src = m.dibujados();
            // `FindAnim` sin esa animación da NULL y el original lee de él.
            let Some(dst) = m.primer_fotograma(sig) else {
                return;
            };
            // `VertsDelta` (actor_track.c:213-222) y la copia de los de ahora.
            for (i, (s, d)) in src.iter().zip(&dst).enumerate().take(self.actuales.len()) {
                let cur = s.map(|x| i32::from(x) << 16);
                let v = d.map(|x| i32::from(x) << 16);
                self.actuales[i] = cur;
                self.pasos[i] = std::array::from_fn(|k| v[k].wrapping_sub(cur[k]) >> sh);
                self.mezclados[i] = *s;
            }
        }
    }

    /// `Model_ApplyPose` (actor_track.c:388-441): la parte entera de la pose al modelo (posición, giro, escala, y la
    /// luz del primer juego o, con `luz_alterna`, del segundo) y su centro de pantalla al GTE.
    fn aplicar(&self, m: &mut Modelo, g: &mut Gte) {
        let p = &self.claves[self.actual].actual;
        let e = |x: i32| x >> 16;
        m.pose.pos = p.v[POS].map(e);
        m.pose.rot = p.v[ROT].map(|x| e(x) as i16);
        g.centro(e(p.pantalla[0]), e(p.pantalla[1]));
        m.pose.escalada = true;
        m.pose.escala = [e(p.escala); 3];
        let b = LUZ[usize::from(self.luz_alterna)];
        m.pose.fondo = p.v[b].map(|x| e(x) as u8);
        for i in 0..3 {
            m.pose.luz[i] = p.v[b + 1 + i].map(|x| (e(x) as i16).wrapping_neg() as i32);
            for f in 0..3 {
                m.pose.color[f][i] = e(p.v[b + 4 + i][f]) as i16 as i32;
            }
        }
    }

    /// `ActorTrack_Step` (actor_track.c:233-342): aplica la pose de ahora, avanza un paso (al agotar la clave, a la
    /// siguiente) y dibuja el modelo. -2/-5 sin modelo, -7 sin preparar.
    pub fn paso(
        &mut self,
        m: Option<&mut Modelo>,
        vista: &Vista,
        g: &mut Gte,
        lista: &mut Lista,
    ) -> i32 {
        let Some(m) = m else {
            return -5;
        };
        if !self.lista {
            return -7;
        }
        let (escalada, escala) = (m.pose.escalada, m.pose.escala);
        self.aplicar(m, g);
        let c = &mut self.claves[self.actual];
        c.n += 1;
        if c.n > c.pasos {
            self.a_la_siguiente(m);
            // Con la función de sonido, el de la clave a la que se llega si lo tiene (`sfxId > 0`).
            let s = self.claves[self.actual].sonido;
            if self.con_sonido && s > 0 {
                self.sonar = Some(s);
            }
        } else {
            let paso = c.paso;
            for k in 0..16 {
                for j in 0..3 {
                    c.actual.v[k][j] = c.actual.v[k][j].wrapping_add(paso.v[k][j]);
                }
            }
            for j in 0..2 {
                c.actual.pantalla[j] = c.actual.pantalla[j].wrapping_add(paso.pantalla[j]);
            }
            c.actual.escala = c.actual.escala.wrapping_add(paso.escala);
            if c.mezcla {
                for i in 0..self.actuales.len() {
                    for k in 0..3 {
                        self.actuales[i][k] = self.actuales[i][k].wrapping_add(self.pasos[i][k]);
                    }
                    self.mezclados[i] = self.actuales[i].map(|x| (x >> 16) as i16);
                }
            }
        }
        // El dibujo con la pose nueva (y los vértices mezclados si toca).
        m.mezcla = self.claves[self.actual].mezcla;
        if m.mezcla {
            m.mezclados.clone_from(&self.mezclados);
        }
        m.preparar(vista, g);
        m.dibujar(g, lista);
        g.centro(CENTRO[0], CENTRO[1]);
        m.pose.escalada = escalada;
        m.pose.escala = escala;
        0
    }

    /// `ActorTrack_NextKey` (actor_track.c:345-384): a la clave siguiente sin interpolar (el título, al salir).
    pub fn siguiente(&mut self, m: Option<&mut Modelo>) -> i32 {
        let Some(m) = m else {
            return -5;
        };
        if !self.lista {
            return -7;
        }
        self.a_la_siguiente(m);
        0
    }
}

/// Un actor de una pantalla (`MenuActor`): lo que dice su registro, su pista, la malla de su `.gfx` (que se busca
/// una vez, al montar las pantallas) y, cargados al entrar en la pantalla, su modelo y su copia de sombra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub datos: sst::Actor,
    pub pista: Pista,
    pub malla: Option<Arc<gfx::Model>>,
    pub modelo: Option<Modelo>,
    pub sombra: Option<Modelo>,
    /// `hidden`: nadie lo pone.
    pub oculto: bool,
}

impl Actor {
    /// `REC_ACTOR` de `Menu_Parse` (menu.c:461-482) con su pista vacía.
    pub fn de(datos: &sst::Actor) -> Self {
        Self {
            datos: datos.clone(),
            pista: Pista::default(),
            malla: None,
            modelo: None,
            sombra: None,
            oculto: false,
        }
    }
}

/// Un `.rsc` ya leído: sus bytes y su índice.
pub type Recurso<'a> = Option<(&'a [u8], &'a assets::rsc::Rsc)>;

/// Lo que `Menu_LoadActors` (menu.c:888-982) busca en los `.rsc`: las texturas y la malla de cada actor, del `.rsc`
/// de la pantalla o, con `altRsc`, del segundo (`GLOBAL2.RSC`; con uno solo, sirve para los dos). Devuelve las TIM
/// que sube a la VRAM, en orden (`TexList_Load` sube todas las de cada textura). Como en el original, el primer
/// recurso que no está corta la carga con -7 (los actores que siguen se quedan sin malla) y sin ningún `.rsc` sale
/// con -2.
pub fn buscar_actores(
    actores: &mut [Actor],
    propio: Recurso,
    segundo: Recurso,
) -> Result<Vec<assets::tim::Tim>, (i32, Vec<assets::tim::Tim>)> {
    let mut tims = Vec::new();
    if actores.is_empty() {
        return Ok(tims);
    }
    let (Some(a), Some(b)) = (propio.or(segundo), segundo.or(propio)) else {
        return Err((-2, tims));
    };
    let vacio = |n: &str| n.eq_ignore_ascii_case("NULL");
    for actor in actores {
        let d = &actor.datos;
        let (datos, rsc) = if d.alt_rsc != 0 { b } else { a };
        let buscar = |n: &str| rsc.find(n).map(|e| e.bytes(datos));
        for n in [&d.tex_name, &d.tex2_name] {
            if vacio(n) {
                continue;
            }
            match buscar(n).and_then(|t| assets::tim::parse_list(t).ok()) {
                Some((l, _)) if !l.is_empty() => tims.extend(l),
                _ => return Err((-7, tims)),
            }
        }
        if !vacio(&d.name) {
            let malla = buscar(&d.name).and_then(|g| gfx::Model::parse(g).ok());
            // `Model_Create` lee el primer fotograma de la primera animación sin mirar.
            match malla {
                Some(m)
                    if m.anims
                        .first()
                        .is_some_and(|a| a.frames.first().is_some_and(|f| !f.is_empty())) =>
                {
                    actor.malla = Some(Arc::new(m));
                }
                _ => return Err((-7, tims)),
            }
        }
    }
    Ok(tims)
}

/// Lo que `Menu_LoadActors` hace con las mallas al entrar en la pantalla: el modelo de cada actor
/// (`Model_Create(t, 0, flags, NULL, 0)` y su `otBias`), su copia de sombra (con `MODEL_SEMITRANS`, `scaled` y
/// `shadowScale`) y su pista preparada (`ActorTrack_Prepare`), que sigue donde se quedó la última visita
/// (`Menu_UnloadActors` libera los modelos y las texturas, no la pista).
pub fn cargar_actores(actores: &mut [Actor]) {
    for actor in actores {
        let d = &actor.datos;
        actor.modelo = None;
        actor.sombra = None;
        if let Some(malla) = &actor.malla {
            let mut m = Modelo::crear(Arc::clone(malla), d.flags, 0);
            if let Some(m) = &mut m {
                m.ot_bias = d.ot_bias;
            }
            if d.has_shadow != 0 {
                actor.sombra =
                    Modelo::crear(Arc::clone(malla), d.flags | SEMITRANSPARENTE, 0).map(|mut s| {
                        s.pose.escala = [d.shadow_scale[0], d.shadow_scale[1], d.shadow_scale[2]];
                        s.pose.escalada = true;
                        s.ot_bias = d.ot_bias;
                        s
                    });
            }
            actor.modelo = m;
        }
        actor.pista.preparar(actor.modelo.as_mut());
    }
}

/// `Menu_UnloadActors` (menu.c:986-1040): sin modelos ni sombras; la pista se queda.
pub fn descargar_actores(actores: &mut [Actor]) {
    for actor in actores {
        actor.modelo = None;
        actor.sombra = None;
    }
}

/// `Menu_DrawActors` (menu.c:1267-1333): avanza la pista de cada actor visible (que dibuja su modelo) y dibuja su copia
/// de sombra con la misma pose y su propia escala.
pub fn dibujar_actores(actores: &mut [Actor], vista: &Vista, lista: &mut Lista) {
    let mut g = Gte::default();
    g.centro(CENTRO[0], CENTRO[1]);
    for actor in actores {
        if actor.oculto {
            continue;
        }
        actor
            .pista
            .paso(actor.modelo.as_mut(), vista, &mut g, lista);
        let (Some(m), Some(s)) = (&actor.modelo, &mut actor.sombra) else {
            continue;
        };
        if actor.datos.has_shadow == 0 {
            continue;
        }
        s.pose = m.pose;
        s.pose.escalada = true;
        let e = actor.datos.shadow_scale;
        s.pose.escala = [e[0], e[1], e[2]];
        s.mezcla = m.mezcla;
        s.mezclados.clone_from(&m.mezclados);
        let c = &actor.pista.claves[actor.pista.actual];
        if c.n == 0 {
            s.poner_anim(c.anim);
        }
        g.centro(c.actual.pantalla[0] >> 16, c.actual.pantalla[1] >> 16);
        s.preparar(vista, &mut g);
        s.dibujar(&g, lista);
        g.centro(CENTRO[0], CENTRO[1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ActorTrack_Step` al cambiar de clave: con la función de sonido, el de la clave a la que llega si es positivo
    /// (actor_track.c:275-280); sin ella, ninguno; `ActorTrack_NextKey` no suena.
    #[test]
    fn sonido_al_cambiar_de_clave() {
        for con in [false, true] {
            let mut p = Pista::default();
            for (pasos, sfx) in [(1, 0), (0, 7), (0, -1)] {
                p.anadir(&sst::Key {
                    sfx_id: sfx,
                    ..clave(pasos, 0, 0, 0)
                });
            }
            p.con_sonido = con;
            let mut m = Modelo::crear(malla(), GT3, 0).unwrap();
            assert_eq!(p.preparar(Some(&mut m)), 0);
            let (v, mut g, mut l) = (Vista::default(), Gte::default(), Lista::default());
            let mut oidos = Vec::new();
            for _ in 0..4 {
                p.paso(Some(&mut m), &v, &mut g, &mut l);
                oidos.push(p.sonar.take());
            }
            // La clave 0 (1 paso) se deja en el segundo dibujo; la 1 (0 pasos) suena al llegar y se deja en el
            // tercero; la 2 (`sfxId` -1) no suena.
            let esperado = if con { Some(7) } else { None };
            assert_eq!(oidos, [None, esperado, None, None], "con_sonido {con}");
            p.siguiente(Some(&mut m));
            assert_eq!(p.sonar, None);
        }
    }

    /// La división del GTE: con `H` 443 y z grandes, `H · 0x10000 / SZ` redondeado; con `H >= 2 · SZ`, desbordamiento.
    #[test]
    fn division_unr() {
        let mut f = 0;
        for sz in [300, 1000, 1234, 0xFFFF] {
            let q = division(DISTANCIA, sz, &mut f);
            let exacto = (DISTANCIA << 16) as f64 / sz as f64;
            assert!((q as f64 - exacto).abs() <= 1.0, "{sz}: {q} {exacto}");
        }
        assert_eq!(f, 0);
        assert_eq!(division(DISTANCIA, 200, &mut f), 0x1FFFF);
        assert_eq!(f, 1 << 17);
    }

    /// `Vec3_StepDelta` y `Int_StepDelta` en `f32`: la resta se redondea a 24 bits de mantisa antes de dividir.
    #[test]
    fn pasos_en_f32() {
        assert_eq!(paso_vec(0, 333_447_168, 19), (333_447_168f32 / 19.0) as i32);
        assert_eq!(paso_vec(0, 333_447_169, 1), 333_447_168);
        assert_eq!(paso_vec(5, 1, 0), 0);
        assert_eq!(paso_vec(10, -10, 3), -6);
        assert_eq!(paso_int(i32::MAX, i32::MIN, 1), 1);
        assert_eq!(paso_int(0, 7 << 16, 2), 0x38000);
    }

    /// `ScaleMatrix` escala las columnas.
    #[test]
    fn escala_por_columnas() {
        let m = [[0x1000, 0x800, 0], [0, 0x1000, -0x1000], [1, 2, 3]];
        let e = escalar(&m, [0x2000, 0x1000, 0x800]);
        assert_eq!(e, [[0x2000, 0x800, 0], [0, 0x1000, -0x800], [2, 2, 1]]);
    }

    /// `Pose_SetMatrix` con la vista del título (0, 0, −1000) y el modelo sin giro en el origen: la fila Y por 5/8 y
    /// la traslación de la cámara.
    #[test]
    fn matriz_de_la_vista() {
        let mut g = Gte::default();
        let vista = Vista {
            pos: [0, 0, -1000],
            rot: [0; 3],
        };
        Pose::default().poner_matriz(&vista, &mut g);
        assert_eq!(g.rt, [[0x1000, 0, 0], [0, 0xA00, 0], [0, 0, 0x1000]]);
        assert_eq!(g.tr, [0, 0, 1000]);
        // Un punto en el origen cae en el centro y a 1000 de z (otz 250).
        g.centro(255, 119);
        let (s, flag, z) = g.rot_trans_pers([0, 0, 0]);
        assert_eq!((s, flag, z), ([255, 119], 0, 250));
        // A x = 100, `443 · 100 / 1000` píxeles a la derecha; y a y = 100, por 5/8.
        let (s, _, _) = g.rot_trans_pers([100, 100, 0]);
        assert_eq!(s, [255 + 44, 119 + 27]);
    }

    /// `NCCT` con una luz de frente blanca, fondo 0x40 (`SetBackColor` con 4 bits más) y el gris 0x80 del modelo: de
    /// frente, el máximo (0x80 · (1 + 0x40/0x100… ) saturado), de lado, solo el fondo.
    #[test]
    fn luz_por_vertice() {
        let mut g = Gte::default();
        let mut luz = [[0; 3]; 3];
        luz[0][2] = -0x1000;
        let mut color = [[0; 3]; 3];
        for f in &mut color {
            f[0] = 0x1000;
        }
        let p = Pose {
            luz,
            color,
            fondo: [0x40; 3],
            ..Default::default()
        };
        p.poner_luz(&mut g);
        assert_eq!(g.bk, [0x400; 3]);
        let c = g.ncct([[0, 0, -0x1000], [0x1000, 0, 0], [0, 0, 0x1000]], [0x80; 3]);
        // De frente: IR = 0x1000 + 0x40 · 16 = 0x1400; 0x80 · 0x1400 >> 12 = 0xA0.
        assert_eq!(c[0], [0xA0; 3]);
        // De lado y de espaldas: solo el fondo, 0x80 · 0x400 >> 12 = 0x20.
        assert_eq!(c[1], [0x20; 3]);
        assert_eq!(c[2], [0x20; 3]);
    }

    fn malla() -> Arc<gfx::Model> {
        let sv = |x, y, z| gfx::SVector { x, y, z, pad: 0 };
        let frames = |d: i16| vec![sv(-100 + d, 0, 0), sv(0, -100, 0), sv(100, 0, 0)];
        Arc::new(gfx::Model {
            unknown_c: 0,
            verts: frames(0),
            normals: vec![sv(0, 0, -0x1000)],
            faces: vec![gfx::Face {
                unknown: 0x13,
                verts: [0, 1, 2],
                normals: [0, 0, 0],
                uv: [[0, 0], [8, 0], [0, 8]],
                colors: [[0; 4]; 3],
                tpage: 9,
                clut: 0x67,
            }],
            anims: vec![
                gfx::Anim {
                    frames: vec![frames(0), frames(10), frames(20)],
                },
                gfx::Anim {
                    frames: vec![frames(50)],
                },
            ],
        })
    }

    fn clave(pasos: i32, anim: i32, x: i32, mezcla: i32) -> sst::Key {
        let l = sst::PoseLight {
            back: [0x80 << 16; 4],
            dir: [[0, 0, 0x1000 << 16, 0], [0; 4], [0; 4]],
            color: [
                [0x1000 << 16, 0x1000 << 16, 0x1000 << 16, 0],
                [0; 4],
                [0; 4],
            ],
        };
        sst::Key {
            steps: pasos,
            anim,
            blend: mezcla,
            pose: sst::Pose {
                light: [l, l],
                pos: [x << 16, 0, 0, 0],
                rot: [0; 4],
                screen_x: 255 << 16,
                screen_y: 119 << 16,
                scale: 0x1000 << 16,
            },
            sfx_id: -1,
            sfx_arg: 0,
        }
    }

    /// La pista: los pasos de `ActorTrack_Prepare`, la pose que se aplica antes de avanzar, el cambio de clave al pasar
    /// de `steps` (con su animación) y el bucle.
    #[test]
    fn pista_de_dos_claves() {
        let mut m = Modelo::crear(malla(), GT3, 0).unwrap();
        let mut p = Pista::default();
        p.anadir(&clave(2, 0, 0, 0));
        assert_eq!(p.preparar(Some(&mut m)), -6);
        p.anadir(&clave(1, 1, 30, 0));
        assert_eq!(p.preparar(None), -5);
        assert_eq!(p.preparar(Some(&mut m)), 0);
        assert_eq!(p.claves[0].paso.v[POS][0], (30 << 16) / 2);
        assert_eq!(p.claves[1].paso.v[POS][0], -(30 << 16));
        let vista = Vista {
            pos: [0, 0, -1000],
            rot: [0; 3],
        };
        let mut g = Gte::default();
        let mut xs = Vec::new();
        for _ in 0..6 {
            let mut l = Lista::default();
            assert_eq!(p.paso(Some(&mut m), &vista, &mut g, &mut l), 0);
            xs.push((m.pose.pos[0], p.actual, m.anim, l.dibujos.len()));
        }
        // La clave 0 (2 pasos) se aplica en 0, 15 y 30; la 1 (1 paso), en 30 y 0.
        assert_eq!(
            xs,
            [
                (0, 0, 0, 1),
                (15, 0, 0, 1),
                (30, 1, 1, 1),
                (30, 1, 1, 1),
                (0, 0, 0, 1),
                (0, 0, 0, 1),
            ]
        );
        // `scaled` y `scale` vuelven a los del modelo tras dibujar.
        assert!(!m.pose.escalada);
        // `ActorTrack_NextKey`.
        assert_eq!(p.siguiente(Some(&mut m)), 0);
        assert_eq!((p.actual, m.anim, p.claves[0].n), (1, 1, 0));
    }

    /// El reloj de `Model_Draw`: un fotograma por dibujo, y al acabar la animación, el primero con `looped`.
    #[test]
    fn un_fotograma_por_dibujo() {
        let mut m = Modelo::crear(malla(), GT3, 0).unwrap();
        let mut g = Gte::default();
        let vista = Vista {
            pos: [0, 0, -1000],
            rot: [0; 3],
        };
        m.preparar(&vista, &mut g);
        let mut f = Vec::new();
        for _ in 0..4 {
            let mut l = Lista::default();
            assert_eq!(m.dibujar(&g, &mut l), 0);
            f.push((m.fotograma, m.vuelta));
        }
        assert_eq!(f, [(1, false), (2, false), (0, true), (1, false)]);
        // Con la caja fuera de la pantalla, ni se dibuja ni avanza.
        m.pose.pos = [10000, 0, 0];
        m.preparar(&vista, &mut g);
        let mut l = Lista::default();
        assert_eq!(m.dibujar(&g, &mut l), 1);
        assert_eq!((m.fotograma, l.dibujos.len()), (1, 0));
    }

    /// La cara de espaldas no se dibuja (`opz <= 0`); de cara, con el color de `NCCT` y la entrada `otz + 0x100`.
    #[test]
    fn caras_de_espaldas_y_tabla() {
        let mut m = Modelo::crear(malla(), GT3, 0).unwrap();
        let mut g = Gte::default();
        let vista = Vista {
            pos: [0, 0, -1000],
            rot: [0; 3],
        };
        m.preparar(&vista, &mut g);
        let mut l = Lista::default();
        m.dibujar(&g, &mut l);
        assert_eq!(l.dibujos.len(), 1);
        // De espaldas: girado media vuelta en y.
        m.pose.rot = [0, 0x800, 0];
        m.preparar(&vista, &mut g);
        let mut l = Lista::default();
        m.dibujar(&g, &mut l);
        assert!(l.dibujos.is_empty());
    }

    /// La mezcla de vértices: al entrar en una clave que mezcla, los de ahora van hacia el primer fotograma de la
    /// animación de la siguiente en `steps` pasos, y el modelo dibuja los mezclados sin avanzar su reloj.
    #[test]
    fn mezcla_de_vertices() {
        let mut m = Modelo::crear(malla(), GT3, 0).unwrap();
        let mut p = Pista::default();
        p.anadir(&clave(0, 0, 0, 0));
        p.anadir(&clave(2, 0, 0, 1));
        p.anadir(&clave(0, 1, 0, 0));
        assert_eq!(p.preparar(Some(&mut m)), 0);
        let vista = Vista {
            pos: [0, 0, -1000],
            rot: [0; 3],
        };
        let mut g = Gte::default();
        let mut l = Lista::default();
        // Paso 1: clave 0 agotada (0 pasos) → clave 1, que mezcla desde los vértices dibujados (aún los de reposo).
        p.paso(Some(&mut m), &vista, &mut g, &mut l);
        assert_eq!(p.actual, 1);
        assert!(m.mezcla);
        assert_eq!(m.mezclados[0], [-100, 0, 0]);
        // El primer fotograma de la animación 1 tiene x −50: (−50 + 100) en 16.16, sin dividir (`stepShift` 0).
        assert_eq!(p.pasos[0][0], 50 << 16);
        p.paso(Some(&mut m), &vista, &mut g, &mut l);
        assert_eq!(m.mezclados[0], [-50, 0, 0]);
        assert_eq!(m.fotograma, 0);
    }
}
