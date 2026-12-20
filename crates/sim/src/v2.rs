//! El cohete V2 (`TYPE_V2`, `v2.c`): sus dos emisores de imágenes, el humo de la cola y el estallido
//! del despegue, y la luz de la tobera. Corren en la simulación porque gastan el `rand` común, como en
//! el original; la aplicación solo los dibuja.

use serde::{Deserialize, Serialize};

use crate::gte::{girar, rot_yxz};
use crate::rand::Rand;

/// Estados de una imagen (`SPR_*`).
pub const CRECE: u8 = 3;
pub const SE_MANTIENE: u8 = 4;
pub const SE_APAGA: u8 = 5;
pub const ACABADA: u8 = 6;

/// Imágenes de cada emisor.
const IMAGENES: usize = 40;

/// Variables del V2 (`V2VAR_*`).
pub mod var {
    /// En vuelo (`V2_StartDive`).
    pub const VUELA: i32 = 2;
    /// Pone en marcha el humo (1, la nube del encendido; 2, la estela del vuelo).
    pub const HUMO: i32 = 3;
    /// La luz de la tobera (1, corta; 2, larga).
    pub const LUZ: i32 = 4;
    /// El estallido (1 o 2).
    pub const ESTALLIDO: i32 = 5;
    /// La fase del bamboleo y el giro de partida en x y en z.
    pub const BAMBOLEO: i32 = 6;
    pub const GIRO_X: i32 = 7;
    pub const GIRO_Z: i32 = 8;
}

/// La velocidad del V2 en vuelo en sus ejes, 16.16: 300 hacia −y (`vel.y = -0x012C0000`, v2.c:365).
pub const VEL_Y: i32 = -0x012C_0000;
/// Lo que gira su guiñada en cada paso de vuelo, 16.16 (`rot.y += 0xC80000`, v2.c:368).
pub const GIRO_Y: i32 = 0xC8_0000;

/// El V2 en vuelo (`V2_Update`, v2.c:353-370): con la fase del bamboleo `fase` (variable 6), pone en
/// `rot` (16.16) el cabeceo y el alabeo de partida `giro_x`, `giro_z` (variables 7 y 8) más
/// `rcos`/`rsin` de `fase << 8` desplazados 10 (hasta 0x40 unidades) y gira la guiñada [`GIRO_Y`].
/// Devuelve la fase siguiente: a 0 cuando `fase << 8` llega a 0x1000, así que da la vuelta en 16 pasos.
pub fn vuelo(fase: i32, giro_x: i32, giro_z: i32, rot: &mut [i32; 3]) -> i32 {
    let (mut fase, mut ang) = (fase, fase << 8);
    if ang == 0x1000 {
        fase = 0;
        ang = 0;
    }
    rot[0] = giro_x.wrapping_add(crate::trig::rcos(ang) << 10);
    rot[2] = giro_z.wrapping_add(crate::trig::rsin(ang) << 10);
    rot[1] = rot[1].wrapping_add(GIRO_Y);
    fase.wrapping_add(1)
}

/// Una imagen de un emisor (`SprPart`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Imagen {
    /// [`CRECE`], [`SE_MANTIENE`], [`SE_APAGA`] o [`ACABADA`].
    pub estado: u8,
    /// Pasos que le quedan de mantenerse (`holdLeft`).
    pub queda: u8,
    /// Veces que vuelve a empezar al apagarse (0xFF, siempre).
    pub reps: u8,
    /// 1 fuego (se hincha mientras no se apaga y sube al apagarse), 2 humo.
    pub clase: u16,
    /// Pasos antes de aparecer.
    pub espera: i16,
    /// Giro por paso y ángulo en la pantalla, de 4096 por vuelta.
    pub giro: u16,
    pub angulo: i16,
    /// Ancho y alto de la imagen.
    pub ancho: u16,
    pub alto: u16,
    /// Lo que sube el brillo al crecer, aquel al que deja de crecer y lo que baja al apagarse, 16.16.
    pub crece: i32,
    pub maximo: i32,
    pub apaga: i32,
    /// Brillo, 16.16: la parte entera es su gris.
    pub brillo: i32,
    /// Posición y velocidad, 16.16.
    pub pos: [i32; 3],
    pub vel: [i32; 3],
}

/// Un emisor de imágenes del V2 (`SparkEmitter`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Emisor {
    /// 1, le quedan imágenes vivas; 2, ha acabado.
    pub activo: u8,
    /// Imágenes que mueve y dibuja.
    pub cuenta: u8,
    /// Tamaño de las imágenes (`Sprite_Draw`, `>> 4`), 16.16.
    pub escala: i32,
    /// Freno de la velocidad en x y z y lo que se suma a la vertical, por paso.
    pub freno: i32,
    pub gravedad: i32,
    pub imagenes: Vec<Imagen>,
}

impl Emisor {
    /// Un emisor con sus imágenes apagadas.
    fn new(escala: i32, gravedad: i32) -> Self {
        Self {
            activo: 2,
            cuenta: IMAGENES as u8,
            escala,
            freno: 0xF_0000,
            gravedad,
            imagenes: vec![
                Imagen {
                    estado: ACABADA,
                    ..Default::default()
                };
                IMAGENES
            ],
        }
    }
}

/// Lo fijo de un V2: el punto de la tobera en su modelo (el medio de sus vértices 16 y 32) y la escala
/// del modelo (`Obj.scale`, 16.16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefV2 {
    pub boca: [i16; 3],
    pub escala: [i32; 3],
}

/// Lo del V2 (`V2Ctl`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EstadoV2 {
    /// El punto de la tobera en el modelo (el medio de sus vértices 16 y 32) y la escala del modelo.
    pub boca_local: [i16; 3],
    pub escala: [i32; 3],
    /// La tobera en el mundo en este paso (`smokePos`): de ahí sale el humo y ahí va la luz.
    pub boca: [i16; 3],
    /// La tobera al crearlo (`blastPos`): de ahí sale el estallido.
    origen: [i16; 3],
    /// Los emisores han acabado (`smokeDone`, `blastDone`): no se dibujan.
    pub humo_acabado: bool,
    pub estallido_acabado: bool,
    /// Velocidad al azar (± x, de 1 a y hacia abajo, ± z), dispersión en x y z y desplazamiento en y
    /// de cada imagen de humo.
    humo_vel: [i16; 3],
    humo_dispersion: i16,
    humo_y: i16,
    /// Lo mismo del estallido, y sus repeticiones. Con una dispersión de más de 400 (el de la clase 2)
    /// la luz repite la sacudida.
    estallido_vel: [i16; 3],
    estallido_dispersion: u16,
    estallido_y: i16,
    estallido_reps: i16,
    pub humo: Emisor,
    pub estallido: Emisor,
    /// La luz de la tobera: encendida, medio ancho del cuadro y su alto en este paso, su radio y
    /// cuánto varía al azar.
    pub luz: bool,
    pub luz_medio: u16,
    pub luz_actual: u16,
    luz_radio: i16,
    luz_temblor: i16,
    /// La luz de la escena que sigue a la tobera en este paso (`g_DynLight`): color y radio.
    pub luz_escena: Option<([u8; 3], i32)>,
}

/// Lo que el paso del V2 pide al mundo: sacudir la cámara y hacer vibrar el mando (amplitud, pasos y
/// la fuerza de la vibración), siempre o solo si la cámara ya no tiembla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sacudida {
    pub amplitud: i16,
    pub pasos: u8,
    pub vibracion: u8,
    pub si_quieta: bool,
}

impl EstadoV2 {
    /// `V2_Create`: la tobera en el mundo, los dos emisores apagados y la luz apagada.
    pub fn new(boca_local: [i16; 3], escala: [i32; 3], pos: [i32; 3], rot: [i32; 3]) -> Self {
        let boca = boca_en(boca_local, escala, pos, rot);
        Self {
            boca_local,
            escala,
            boca,
            origen: boca,
            humo_acabado: true,
            estallido_acabado: true,
            humo_vel: [0; 3],
            humo_dispersion: 0,
            humo_y: 0,
            estallido_vel: [0; 3],
            estallido_dispersion: 0,
            estallido_y: 0,
            estallido_reps: 5,
            humo: Emisor::new(0x2_7FFF, -0x2000),
            estallido: Emisor::new(0x1_0000, -0x200),
            luz: false,
            luz_medio: 100,
            luz_actual: 400,
            luz_radio: 400,
            luz_temblor: 25,
            luz_escena: None,
        }
    }

    /// El principio de `V2_Update`: la tobera pasa al mundo con la posición y el giro de antes de
    /// moverse.
    pub fn poner_boca(&mut self, pos: [i32; 3], rot: [i32; 3]) {
        self.boca = boca_en(self.boca_local, self.escala, pos, rot);
    }

    /// El resto de `V2_Update`, tras su programa: el humo, el estallido y la luz que piden sus
    /// variables 3, 5 y 4 (que se ponen a 0 al usarlas), y un paso de cada emisor y de la luz.
    /// Devuelve las sacudidas de la cámara que pide.
    pub fn paso(&mut self, vars: &mut [i32], rand: &mut Rand) -> Vec<Sacudida> {
        let mut sacudidas = Vec::new();
        let leer = |vars: &[i32], n: i32| vars.get(n as usize).copied().unwrap_or(0);
        let poner = |vars: &mut [i32], n: i32| {
            if let Some(v) = vars.get_mut(n as usize) {
                *v = 0;
            }
        };
        // El humo: 1, la nube del encendido (las 40 a la vez); 2, la estela del vuelo.
        match leer(vars, var::HUMO) {
            1 => {
                self.humo_acabado = false;
                self.humo_vel = [0x5A, 2, 0x5A];
                self.humo_dispersion = 0xD2;
                self.humo_y = 0x40;
                self.arrancar_humo();
                for k in 0..IMAGENES {
                    let mut p = self.humo.imagenes[k];
                    self.emitir_humo(&mut p, rand);
                    self.humo.imagenes[k] = p;
                }
                poner(vars, var::HUMO);
            }
            2 => {
                self.humo_acabado = false;
                self.humo_vel = [0xA, 0x1E, 0xA];
                self.humo_dispersion = 0;
                self.humo_y = 0x20;
                self.arrancar_humo();
                poner(vars, var::HUMO);
            }
            _ => {}
        }
        if self.humo.activo == 2 {
            self.humo_acabado = true;
        } else {
            self.mover_emisor(false, rand);
        }
        // El estallido: los dos sacuden la cámara y hacen vibrar el mando, el 1 con más fuerza.
        let estallido = match leer(vars, var::ESTALLIDO) {
            1 => Some((0xFA, 0x28, 6, 0x8000, (0x7D, 0x1E, 0xFA))),
            2 => Some((0x1C2, 0x50, 5, 0x1_818E, (8, 0xA, 0xDC))),
            _ => None,
        };
        if let Some((dispersion, y, reps, escala, (amplitud, pasos, vibracion))) = estallido {
            self.estallido_dispersion = dispersion;
            self.estallido_acabado = false;
            self.estallido_vel = [0; 3];
            self.estallido_y = y;
            self.estallido_reps = reps;
            self.estallido.cuenta = 0x28;
            self.estallido.activo = 1;
            self.estallido.escala = escala;
            self.estallido.freno = 0xF_0000;
            self.estallido.gravedad = -0x200;
            let mut espera = 0;
            for k in 0..IMAGENES {
                let mut p = self.estallido.imagenes[k];
                self.emitir_estallido(&mut p, espera, rand);
                self.estallido.imagenes[k] = p;
                espera += rand.hasta(2);
            }
            poner(vars, var::ESTALLIDO);
            sacudidas.push(Sacudida {
                amplitud,
                pasos,
                vibracion,
                si_quieta: false,
            });
        }
        if self.estallido.activo == 2 {
            self.estallido_acabado = true;
        } else {
            self.mover_emisor(true, rand);
        }
        // La luz de la tobera: 1, corta; 2, larga.
        let luz = match leer(vars, var::LUZ) {
            1 => Some((250, 25)),
            2 => Some((750, 50)),
            _ => None,
        };
        if let Some((radio, temblor)) = luz {
            self.luz = true;
            self.luz_medio = 100;
            self.luz_actual = radio as u16;
            self.luz_radio = radio;
            self.luz_temblor = temblor;
            poner(vars, var::LUZ);
        }
        // La luz de la escena sigue a la tobera: mientras dura el estallido, con su radio y, el de la
        // clase 2, repitiendo la sacudida; si no, parpadeando.
        self.luz_escena = None;
        if !self.estallido_acabado {
            let r = rand.hasta(20);
            let radio = i32::from(self.estallido_dispersion) * 4 + (-50 + rand.hasta(100));
            self.luz_escena = Some(([(r + 70) as u8, (r + 30) as u8, r as u8], radio));
            if self.estallido_dispersion as i16 > 400 {
                sacudidas.push(Sacudida {
                    amplitud: 8,
                    pasos: 10,
                    vibracion: 0xDC,
                    si_quieta: true,
                });
            }
        } else if self.luz {
            let r = rand.hasta(20);
            let radio = rand.hasta(50) + 475;
            self.luz_escena = Some(([(r + 70) as u8, (r + 30) as u8, r as u8], radio));
        }
        if self.luz {
            let t = rand.con_signo(i32::from(self.luz_temblor));
            self.luz_actual = (i32::from(self.luz_radio) + t) as u16;
        }
        sacudidas
    }

    /// Lo común de los dos humos.
    fn arrancar_humo(&mut self) {
        self.humo.cuenta = 0x1E;
        self.humo.activo = 1;
        self.humo.freno = 0xF_0000;
        self.humo.escala = 0x2_7FFF;
        self.humo.gravedad = -0x2000;
    }

    /// `V2_EmitSmoke`: una imagen de humo desde la tobera con dispersión y velocidad al azar, de
    /// 120 × 120, que crece hasta un brillo de 20 a 29, se mantiene 45 pasos y se apaga, tras una
    /// espera de 8 a 27.
    fn emitir_humo(&self, p: &mut Imagen, rand: &mut Rand) {
        let b = self.boca.map(i32::from);
        let d = i32::from(self.humo_dispersion);
        let v = self.humo_vel.map(i32::from);
        p.estado = CRECE;
        p.brillo = 0;
        p.pos[0] = (b[0] + rand.con_signo(d)) << 16;
        p.pos[1] = (i32::from(self.humo_y) + b[1]) << 16;
        p.pos[2] = (b[2] + rand.con_signo(d)) << 16;
        p.vel[0] = rand.con_signo(v[0]) << 16;
        p.vel[1] = (if v[1] != 0 { rand.hasta(v[1]) + 1 } else { 1 }) << 16;
        p.vel[2] = rand.con_signo(v[2]) << 16;
        p.giro = ((rand.rand() * 3) >> 13) as u16;
        p.angulo = (rand.rand() >> 3) as i16;
        p.crece = 0x5_0000;
        p.maximo = (rand.hasta(10) + 20) << 16;
        p.queda = 45;
        p.apaga = 0x5_0000;
        p.ancho = 120;
        p.alto = 120;
        p.espera = (rand.hasta(20) + 8) as i16;
        p.reps = 0xFF;
        p.clase = 2;
    }

    /// `V2_EmitBlast`: una imagen de fuego desde donde se creó, tras `espera` pasos.
    fn emitir_estallido(&self, p: &mut Imagen, espera: i32, rand: &mut Rand) {
        let b = self.origen.map(i32::from);
        let d = i32::from(self.estallido_dispersion as i16);
        let v = self.estallido_vel.map(i32::from);
        p.estado = CRECE;
        p.brillo = 0x5_0000;
        p.pos[0] = (b[0] + rand.con_signo(d)) << 16;
        p.pos[1] = (i32::from(self.estallido_y) + b[1]) << 16;
        p.pos[2] = (b[2] + rand.con_signo(d)) << 16;
        p.vel[0] = rand.con_signo(v[0]) << 16;
        p.vel[1] = if v[1] != 0 { rand.hasta(v[1]) << 16 } else { 0 };
        p.vel[2] = rand.con_signo(v[2]) << 16;
        p.giro = (rand.hasta(50) - 25) as u16;
        p.angulo = (rand.rand() >> 3) as i16;
        p.crece = 0x14_0000;
        p.maximo = 0x40_0000;
        p.queda = 5;
        p.apaga = (rand.hasta(2) + 3) << 16;
        p.ancho = ((rand.hasta(100) + 35) * 2) as u16;
        p.alto = ((rand.hasta(100) + 35) * 2) as u16;
        p.espera = espera as i16;
        p.clase = 1;
        p.reps = self.estallido_reps as u8;
    }

    /// `V2_UpdateEmitter` del humo o del estallido: espera, movimiento con freno y brillo que crece,
    /// se mantiene y se apaga; al apagarse, si le quedan repeticiones, vuelve a salir.
    fn mover_emisor(&mut self, estallido: bool, rand: &mut Rand) {
        let e = if estallido {
            &mut self.estallido
        } else {
            &mut self.humo
        };
        e.activo = 2;
        let (cuenta, freno, gravedad) = (usize::from(e.cuenta), e.freno, e.gravedad);
        for k in 0..cuenta.min(IMAGENES) {
            let e = if estallido {
                &mut self.estallido
            } else {
                &mut self.humo
            };
            let mut p = e.imagenes[k];
            if p.espera != 0 {
                p.espera -= 1;
                e.activo = 1;
                e.imagenes[k] = p;
                continue;
            }
            if gravedad != 0 {
                p.vel[1] = p.vel[1].wrapping_add(gravedad);
            }
            for c in 0..3 {
                p.pos[c] = p.pos[c].wrapping_add(p.vel[c]);
            }
            for c in [2, 0] {
                p.vel[c] = if freno < p.vel[c].wrapping_abs() {
                    if p.vel[c] > 0 {
                        p.vel[c] - freno
                    } else {
                        p.vel[c] + freno
                    }
                } else {
                    0
                };
            }
            p.angulo = p.angulo.wrapping_add(p.giro as i16);
            let mut vivo = false;
            match p.estado {
                CRECE => {
                    p.brillo = p.brillo.wrapping_add(p.crece);
                    if p.brillo >= p.maximo {
                        p.estado = SE_MANTIENE;
                        p.brillo = p.maximo;
                    }
                    vivo = true;
                }
                SE_MANTIENE => {
                    p.queda = p.queda.wrapping_sub(1);
                    if p.queda == 0 {
                        p.estado = SE_APAGA;
                        if p.clase & 1 != 0 {
                            p.ancho = p.ancho.wrapping_add((rand.hasta(20) - 10) as u16);
                            p.alto = p.alto.wrapping_add((rand.hasta(20) - 10) as u16);
                        }
                    }
                    vivo = true;
                }
                SE_APAGA => {
                    p.brillo = p.brillo.wrapping_sub(p.apaga);
                    if p.brillo <= 0 {
                        p.estado = ACABADA;
                        p.brillo = 0;
                        if p.reps != 0 {
                            if p.reps != 0xFF {
                                p.reps -= 1;
                            }
                            let reps = p.reps;
                            if p.clase & 1 != 0 {
                                self.emitir_estallido(&mut p, 0, rand);
                            } else {
                                self.emitir_humo(&mut p, rand);
                            }
                            p.reps = reps;
                        }
                    }
                    if p.clase & 1 != 0 {
                        p.vel[1] = p.vel[1].wrapping_sub(0x8000);
                    }
                    vivo = true;
                }
                _ => {}
            }
            if p.clase & 1 != 0 && p.estado != ACABADA && p.estado != SE_APAGA {
                let r = (rand.hasta(4) + 12) as u16;
                if p.ancho < 170 {
                    p.ancho = p.ancho.wrapping_add(r);
                }
                if p.alto < 170 {
                    p.alto = p.alto.wrapping_add(r);
                }
            }
            let e = if estallido {
                &mut self.estallido
            } else {
                &mut self.humo
            };
            if vivo {
                e.activo = 1;
            }
            e.imagenes[k] = p;
        }
    }
}

/// La tobera en el mundo (`gte_rt` con `Obj.m`): el punto del modelo a su escala, girado y en su
/// sitio, en 16 bits.
fn boca_en(local: [i16; 3], escala: [i32; 3], pos: [i32; 3], rot: [i32; 3]) -> [i16; 3] {
    let s: [i16; 3] =
        std::array::from_fn(|k| ((i32::from(local[k]) * (escala[k] >> 4)) >> 12) as i16);
    let w = girar(&rot_yxz(rot.map(|r| r >> 16)), s);
    std::array::from_fn(|k| (pos[k] >> 16).wrapping_add(w[k]) as i16)
}

#[cfg(test)]
mod tests {
    /// `V2_Update` en vuelo (v2.c:357-369): `rot.x = ROT_X + (rcos(ang) << 10)`,
    /// `rot.z = ROT_Z + (rsin(ang) << 10)`, `rot.y += 0xC80000`, con `ang = fase << 8` que vuelve a 0
    /// al llegar a 0x1000.
    #[test]
    fn el_v2_se_bambolea_y_gira_en_vuelo() {
        let (gx, gz, y) = (-0x0700_0000, 0x10_0000, 0x0123_0000);
        for (fase, x, z, siguiente) in [
            (0, gx + 0x40_0000, gz, 1),
            (4, gx, gz + 0x40_0000, 5),
            (8, gx - 0x40_0000, gz, 9),
            (12, gx, gz - 0x40_0000, 13),
            (16, gx + 0x40_0000, gz, 1),
        ] {
            let mut rot = [0, y, 0];
            assert_eq!(super::vuelo(fase, gx, gz, &mut rot), siguiente, "{fase}");
            assert_eq!(rot, [x, y + 0xC8_0000, z], "{fase}");
        }
    }

    /// El picado entero, con `Obj_Move` (objects.c:1595-1622: `vel >> 12` girada con `RotMatrixYXZ`
    /// y vuelta a 16.16 con `<< 12`): como la guiñada gira 0xC8 por paso, la parte en planta de la
    /// velocidad da vueltas y el V2 cae en espiral cerca del punto de partida (al otro lado de la meta),
    /// no en línea recta hacia la meta. Baja 15000 en unos 51 pasos.
    #[test]
    fn el_v2_cae_en_espiral() {
        let (meta, p) = ([0, 0, 0], [3000, -2000, 0]);
        let b = [2 * meta[0] - p[0], meta[1] - 15000, 2 * meta[2] - p[2]];
        let (g, c) = crate::arma_fija::angulos(b, meta);
        let gx = (c << 16).wrapping_add(0xFC00_0000_u32 as i32);
        let mut rot = [gx, g << 16, 0];
        let mut pos = b.map(|c| c << 16);
        let mut fase = 0;
        let mut pasos = 0;
        let mut lejos = 0;
        while pos[1] < 0 {
            fase = super::vuelo(fase, gx, 0, &mut rot);
            let m = crate::gte::rot_yxz(rot.map(|r| r >> 16));
            let w = crate::gte::girar(&m, [0, (super::VEL_Y >> 12) as i16, 0]);
            for k in 0..3 {
                pos[k] += w[k] << 12;
            }
            let d = [(pos[0] >> 16) - b[0], (pos[2] >> 16) - b[2]];
            lejos = lejos.max(crate::trig::isqrt((d[0] * d[0] + d[1] * d[1]) as u64) as i32);
            pasos += 1;
        }
        assert!((50..=53).contains(&pasos), "{pasos}");
        assert!(lejos < 500, "{lejos}");
    }

    use super::*;

    #[test]
    fn el_humo_del_encendido_sale_y_se_apaga() {
        let mut v = EstadoV2::new([0, 0, 0], [0x1_0000; 3], [0; 3], [0; 3]);
        let mut vars = vec![0; 10];
        let mut rand = Rand::new(3);
        vars[var::HUMO as usize] = 1;
        v.paso(&mut vars, &mut rand);
        assert_eq!(vars[var::HUMO as usize], 0);
        assert!(!v.humo_acabado);
        // Las 30 que se mueven vuelven a salir sin fin: el humo nunca acaba.
        for _ in 0..500 {
            v.paso(&mut vars, &mut rand);
        }
        assert!(!v.humo_acabado);
    }

    #[test]
    fn el_estallido_acaba_y_sacude_la_camara() {
        let mut v = EstadoV2::new([0, 0, 0], [0x1_0000; 3], [0; 3], [0; 3]);
        let mut vars = vec![0; 10];
        let mut rand = Rand::new(5);
        vars[var::ESTALLIDO as usize] = 2;
        let s = v.paso(&mut vars, &mut rand);
        assert_eq!(s[0].amplitud, 8);
        // La de la clase 2 repite la sacudida si la cámara está quieta.
        assert!(s.iter().any(|s| s.si_quieta));
        let mut pasos = 0;
        while !v.estallido_acabado {
            v.paso(&mut vars, &mut rand);
            pasos += 1;
            assert!(pasos < 1000);
        }
        assert!(v.paso(&mut vars, &mut rand).is_empty());
    }
}
