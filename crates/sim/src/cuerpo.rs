//! El cuerpo visible de cada jugador de la partida (LEVEL2P), el que ven los demás y en el que dan las balas: su
//! animación según lo que hace (`PlayerBody_Update`, level2p/player.c:700), la pose con la mezcla al cambiar de una a
//! otra (`Obj_PoseSkeleton`, level/pose.c:389), el tronco y los brazos girados con la mirada (`Player_PoseBody`,
//! player.c:3310) y dónde quedan sus articulaciones (`Skin_TransformBones`, SLUS) y sus piezas de golpe
//! (`Obj_CalcHitPoints`, level/obj_collide.c:1143).
//!
//! En cada paso el original anima el cuerpo en `Player_Update`, antes de mover al jugador (`Obj_Move`); le pone la
//! matriz (`Player_UpdateBodyMatrix`) después de moverlo; calcula sus piezas en los choques, con las articulaciones que
//! dejó el dibujo del paso anterior; y al dibujar calcula la pose y las articulaciones nuevas. Aquí igual:
//! [`crate::Jugador::paso`] apunta el gesto, [`Mundo::animar_cuerpos`] anima el cuerpo cuando ya se sabe lo que gira en
//! el paso, y [`Mundo::posar_cuerpos`] lo posa al final. El original solo calcula las articulaciones si el cuerpo entra
//! en la vista del rival; aquí, siempre.

pub use libgte::cuaternion;
use libgte::cuaternion::Cuaternion;
use serde::{Deserialize, Serialize};

use crate::armas::tipo;
use crate::fijo::Vec3Fx;
use crate::gte::{girar, rot_yxz};
use crate::mundo::Mundo;
use crate::partida::{AnimCuerpo, cuerpo_bit};
use crate::trig::{rcos, rsin};

/// Las animaciones del cuerpo vivo (`BANIM_*`, level.h:2249-2279).
pub mod banim {
    pub const QUIETO: u8 = 0x0;
    /// La primera de las cuatro de andar: adelante, atrás, izquierda y derecha.
    pub const ANDA: u8 = 0x2;
    pub const GIRO_NEG: u8 = 0x6;
    pub const GIRO_POS: u8 = 0x7;
    pub const ENFUNDA: u8 = 0x8;
    pub const AGACHADO: u8 = 0x9;
    /// Lo que se suma a las de andar, girar y enfundar cuando va agachado (`BANIM_CROUCH_FWD`, 0xA, a
    /// `BANIM_CROUCH_HOLSTER`, 0x10).
    pub const AGACHADO_MAS: u8 = 0x8;
    pub const SALTA: u8 = 0x11;
    pub const CAE: u8 = 0x12;
    pub const ATERRIZA: u8 = 0x13;
    pub const ESCALERA_SUBE: u8 = 0x14;
    pub const ESCALERA_BAJA: u8 = 0x15;
    /// Las de herido: quieto y, detrás, las cuatro de andar.
    pub const HERIDO: u8 = 0x16;
    pub const HERIDO_AGACHADO: u8 = 0x1B;
    /// Las burlas, detrás de esta (`BANIM_TAUNT_BASE`): 1 a 3.
    pub const BURLA: u8 = 0x2A;
}

/// Más que esto en un paso (2 unidades, 16.16) es andar (player.c:416 y 742).
const ANDA: i32 = 0x2_0000;
/// Más que esto en un paso (16.16) es girar (player.c:771-784).
const GIRA: i32 = 0x1_0000;
/// La animación que hace de tabla de cabeceos del tronco y la de lanzar de los brazos
/// (`Player_PoseBody`: `poseAnims[24]`, `RenderObj_UnpackPose(mdl, 0x17, armFrame)`; player.c:3325-3343).
const ANIM_CABECEO: usize = 24;
const ANIM_LANZAR: usize = 0x17;
/// Las articulaciones del tronco (se mezclan con la del cabeceo) y las de los brazos (player.c:3336-3347).
const TRONCO: std::ops::Range<usize> = 9..14;
const BRAZOS: std::ops::Range<usize> = 14..22;
/// `armFrameGoal` cargando y lanzando, el fotograma al que salta un lanzamiento corto y la carga desde
/// la que es largo (`Player_Update`, player.c:1177; `Player_ThrowGrenade`, player.c:2255-2273).
const BRAZO_CARGA: i16 = 0x18;
const BRAZO_CORTO: i16 = 0x1E;
const BRAZO_LANZA: i16 = 0x30;
const CARGA_LARGA: u8 = 0xC;
/// Los pasos de mezcla al cambiar de animación (`RenderObj.blend`) y el fotograma de la nueva hacia el que mezcla
/// (`blendFrame`; `PlayerBody_Advance`, player.c:483-494).
const MEZCLA: u8 = 4;
const FOTOGRAMA_MEZCLA: usize = 3;
/// La cámara de la muerte (`PlayerBody_InitCam`, player.c:1785-1797): la articulación de la cabeza y, en sus ejes, el
/// punto que mira y el de al lado.
const JUNTA_CAMARA: usize = 0xD;
const CAMARA_MIRA: [i16; 3] = [-0xC8, 0, 0x37];
const CAMARA_LADO: [i16; 3] = [0x1E, 0xC8, 0x19];

/// Una pose del esqueleto: un cuaternión por articulación y la raíz (`RenderObj.pose`, `rootPos`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Postura {
    pub q: Vec<Cuaternion>,
    pub raiz: [i16; 3],
}

impl Postura {
    /// `4 − blend` cuartos del camino de `self` a `t` (`Obj_PoseSkeleton`): 0, esta; 1, 2 y 3, ¼, ½ y ¾ con
    /// `inl_SlerpQuarter`, `inl_SlerpHalf` e `inl_Slerp3Quarters`, y la raíz igual en enteros.
    pub fn hacia(&self, t: &Self, cuartos: u8) -> Self {
        if cuartos == 0 {
            return self.clone();
        }
        let q =
            t.q.iter()
                .enumerate()
                .map(|(i, &b)| {
                    self.q
                        .get(i)
                        .map_or(b, |&a| cuaternion::mezclar(a, b, cuartos))
                })
                .collect();
        let raiz = std::array::from_fn(|i| {
            let (p, t) = (i32::from(self.raiz[i]), i32::from(t.raiz[i]));
            (match cuartos {
                1 => p + ((t - p) >> 2),
                2 => p + ((t - p) >> 1),
                _ => t - ((t - p) >> 2),
            }) as i16
        });
        Self { q, raiz }
    }
}

/// Un hueso del modelo del cuerpo, en el orden en que los recorre `Skin_TransformBones`: su articulación, su padre
/// (su sitio en la lista, delante de él; `None`, la raíz) y su posición en los ejes del padre.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hueso {
    pub junta: u8,
    pub padre: Option<u8>,
    pub pos: [i16; 3],
}

/// Una pieza de golpe del cuerpo (`ObjPart` de `body.def`): su clase (`PART_*`), su radio, las zonas del cuerpo que
/// cubre (`zoneMask`) y dónde está: entre dos articulaciones y con un desplazamiento en los ejes de la primera.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ParteCuerpo {
    pub clase: i32,
    pub radio: i32,
    pub zonas: i32,
    pub juntas: [u16; 2],
    pub offset: [i16; 3],
}

/// El modelo del cuerpo de un jugador, lo que hace falta para posarlo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModeloCuerpo {
    /// Los fotogramas de cada animación de pose, ya desempaquetados (`RenderObj_UnpackPose`).
    pub poses: Vec<Vec<Postura>>,
    pub huesos: Vec<Hueso>,
    pub partes: Vec<ParteCuerpo>,
}

impl ModeloCuerpo {
    /// El fotograma `f` de la animación `anim` o, si no llega, el último.
    fn postura(&self, anim: usize, f: usize) -> Option<&Postura> {
        let p = self.poses.get(anim)?;
        p.get(f).or(p.last())
    }

    /// Dónde quedan las articulaciones con la pose `p` (`RenderObj.jointPos`, de `Skin_TransformBones`): cada hueso
    /// cuelga del suyo con la matriz de su cuaternión, sin componer con las de más arriba.
    pub fn articulaciones(&self, p: &Postura) -> Vec<[i16; 3]> {
        let mut out = vec![[0; 3]; p.q.len()];
        let raiz = (cuaternion::IDENTIDAD, cuaternion::raiz_fraccion(p.raiz));
        let mut hechos = Vec::with_capacity(self.huesos.len());
        for h in &self.huesos {
            let (m, t) = h
                .padre
                .and_then(|k| hechos.get(usize::from(k)).copied())
                .unwrap_or(raiz);
            let (t, pos) = cuaternion::hijo(&m, t, h.pos);
            let j = usize::from(h.junta);
            let propia =
                p.q.get(j)
                    .map_or(cuaternion::IDENTIDAD, |&q| cuaternion::matriz(q));
            hechos.push((propia, t));
            if let Some(o) = out.get_mut(j) {
                *o = pos.map(|c| c as i16);
            }
        }
        out
    }
}

/// Lo que mira `PlayerBody_Update` de un jugador vivo, tal como está antes de moverse en el paso.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Gesto {
    /// Dónde está (`Obj.pos`) y dónde estaba antes de su último movimiento (`Obj.prevPos`).
    pub pos: Vec3Fx,
    pub previa: Vec3Fx,
    /// Está en una escalera (`ladderTop`).
    pub escalera: bool,
    pub en_suelo: bool,
    /// La velocidad vertical (+ abajo).
    pub vel_y: i32,
    /// `PL_HURT` o `PL_HURT_HARD`.
    pub herido: bool,
    /// `PL_HOLSTERING`: empieza a guardar el arma.
    pub enfunda: bool,
    pub agachado: bool,
    /// Los factores de lado, de avance y de giro (`bodySpeedFactors[1]`, `[3]` y `[8]`; `[4]`, `[6]` y `[11]` son
    /// sus opuestos y los demás, 0).
    pub factores: [i32; 3],
}

/// Lo que se ha movido un cuerpo, para elegir su animación y su velocidad.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Movido {
    /// En sus ejes (`PlayerBody_LocalMotion`), 16.16: de lado, vertical (+ abajo) y adelante.
    pub mov: [i32; 3],
    /// Lo que gira en el paso (`Obj.spin`): cabeceo y guiñada.
    pub giro: [i32; 2],
}

/// `PlayerBody_LocalMotion` (player.c:325): lo que se ha movido de `antes` a `ahora` (16.16) en los ejes
/// del que mira hacia `guinada` (`rot.y`, 16.16): de lado y adelante en unidades enteras, y la vertical tal cual.
/// Pública para las pruebas del oráculo.
pub fn en_sus_ejes(ahora: Vec3Fx, antes: Vec3Fx, guinada: i32) -> [i32; 3] {
    let x = i32::from((ahora.x.0.wrapping_sub(antes.x.0) >> 16) as i16);
    let z = i32::from((ahora.z.0.wrapping_sub(antes.z.0) >> 16) as i16);
    // `RotMatrixY(−rot.y >> 16)`.
    let a = guinada.wrapping_neg() >> 16;
    let (s, c) = (rsin(a), rcos(a));
    [
        ((c * x + s * z) >> 12) << 16,
        ahora.y.0.wrapping_sub(antes.y.0),
        ((-s * x + c * z) >> 12) << 16,
    ]
}

/// La de andar (las cuatro seguidas desde `base`: adelante, atrás, izquierda y derecha) en la dirección
/// que más se mueve; `None` si no anda. Con lo mismo de lado que adelante, de lado (player.c:421 y 747).
fn andar(mov: [i32; 3], base: u8) -> Option<u8> {
    let [x, _, z] = mov;
    if z.abs() <= ANDA && x.abs() <= ANDA {
        return None;
    }
    let k = if x.abs() < z.abs() {
        u8::from(z <= ANDA)
    } else {
        2 + u8::from(x > ANDA)
    };
    Some(base + k)
}

/// La animación de un cuerpo herido (`PlayerBody_PickHurtAnim`, player.c:413). Pública para las pruebas del oráculo.
pub fn herido(agachado: bool, mov: [i32; 3]) -> u8 {
    let quieto = if agachado {
        banim::HERIDO_AGACHADO
    } else {
        banim::HERIDO
    };
    andar(mov, quieto + 1).unwrap_or(quieto)
}

/// `PlayerBody_AnimSpeed` (player.c:351): los fotogramas por paso (16.16) de la animación `a`. Pública para las
/// pruebas del oráculo.
pub fn rapidez(a: &AnimCuerpo, m: &Movido, factores: [i32; 3]) -> i32 {
    let Some(d) = a.mueve else {
        return a.rapidez;
    };
    // El giro de lado (`spin.z`, 6) no lo mueve nadie.
    let v = match d.clase {
        1 => m.mov[0],
        2 => m.mov[1],
        3 => m.mov[2],
        4 => m.giro[0],
        5 => m.giro[1],
        _ => 0,
    };
    if v == 0 {
        return 0;
    }
    let f = match d.factor {
        1 => factores[0],
        4 => -factores[0],
        3 => factores[1],
        6 => -factores[1],
        8 => factores[2],
        11 => -factores[2],
        _ => 0,
    };
    let r = (v.wrapping_mul(f) >> 18).wrapping_mul(d.escala) >> 10;
    if r < 0 { 0x1_0000 } else { r.max(0x4000) }
}

/// El fotograma de la animación 24 para el cabeceo `cabeceo` (`rot.x`, 16.16), de los `n` que tiene
/// (`Player_PoseBody`, player.c:3325-3333).
fn cuadro_cabeceo(cabeceo: i32, n: i32) -> i32 {
    ((n.wrapping_mul(cabeceo.wrapping_add(0x200_0000) >> 8) >> 18) + 1)
        .max(0)
        .min(n - 1)
}

/// Lo de la granada de un jugador que mueve los brazos de su cuerpo: el arma que lleva, su carga, si mantiene el
/// botón (`fireHeld`) y si la está lanzando (`throwTimer`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Lanzamiento {
    pub arma: Option<u8>,
    pub mantiene: bool,
    pub lanza: bool,
}

/// El cuerpo visible de un jugador (`PlayerCtl.body*`, `PlayerCtl.pose`, `RenderObj` de LEVEL2P).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CuerpoVisible {
    /// La animación (`bodyAnim`, `BANIM_*`), su fotograma en 16.16 (`bodyFrame`), el que se pide (`sel->frame`), los
    /// que avanza por paso (`bodyAnimSpeed`), el último (`bodyLastFrame`) y sus banderas (`bodyAnimFlags`).
    pub anim: u8,
    pub cuadro: i32,
    pub visto: i32,
    pub rapidez: i32,
    pub ultimo: i32,
    pub banderas: u32,
    /// Los pasos de mezcla que quedan (`RenderObj.blend`).
    pub mezcla: u8,
    /// La animación de pose y el fotograma de la última pose calculada (`shownAnim`, `shownFrame`).
    pub mostrado: Option<(u16, i32)>,
    /// La pose desde la que se mezcla (`prevPose`, `prevRootPos`), la de la animación (`basePose`) y la que se ve,
    /// con el tronco y los brazos (`pose`, `rootPos`).
    pub previa: Postura,
    pub base: Postura,
    pub pose: Postura,
    /// Dónde están las articulaciones de la pose que se ve (`jointPos`), en los ejes del cuerpo.
    pub juntas: Vec<[i16; 3]>,
    /// Dónde se dibuja el cuerpo (`bodyMarkPos`): donde estaba el jugador al cambiar de fotograma, y cuál era
    /// (`bodyMarkFrame`).
    pub marca: Vec3Fx,
    pub cuadro_marca: i32,
    /// Dónde estaba el jugador antes de su último movimiento (`Obj.prevPos`).
    pub pos_previa: Vec3Fx,
    /// Estaba en el suelo en el paso anterior (`wasOnGround`).
    pub estaba_en_suelo: bool,
    /// La burla pedida, de 1 a 3 (`PL_TAUNT_MASK`); 0, ninguna.
    pub burla: u8,
    /// El fotograma de los brazos que lanzan una granada y al que van (`armFrame`, `armFrameGoal`).
    pub brazo: [i16; 2],
    /// El ojo, el punto que mira y el de al lado de su cámara de la muerte (`CAM_BODY`), en el mundo y en unidades;
    /// `None`, en primera persona.
    pub vista: Option<[[i32; 3]; 3]>,
    /// Lo que hace en este paso, entre [`crate::Jugador::paso`] y [`Mundo::animar_cuerpos`].
    #[serde(skip)]
    pub gesto: Option<Gesto>,
}

impl CuerpoVisible {
    /// `Player_InitBody` (player.c:1799) y `Player_Init` (:1903): quieto, en el primer fotograma y sin pose aún.
    pub fn new(pos: Vec3Fx, anims: &[AnimCuerpo]) -> Self {
        Self {
            ultimo: anims.first().map_or(0, |a| a.ultimo),
            mezcla: MEZCLA,
            marca: pos,
            cuadro_marca: -1,
            pos_previa: pos,
            estaba_en_suelo: true,
            ..Self::default()
        }
    }

    /// `Player_Reset` (player.c:1691-1697), en cada vida nueva: el cuerpo sigue con la animación que tenía, sin la
    /// burla y como si viniera del suelo.
    pub fn reiniciar(&mut self) {
        self.burla = 0;
        self.estaba_en_suelo = true;
        self.vista = None;
        self.gesto = None;
    }

    /// La animación del cuerpo vivo según lo que hace (`PlayerBody_Update`, player.c:711-789).
    fn elegir(&mut self, g: &Gesto, m: &Movido) -> u8 {
        if self.burla != 0 {
            return banim::BURLA + std::mem::take(&mut self.burla);
        }
        if g.escalera {
            return if m.mov[1] > 0 {
                banim::ESCALERA_BAJA
            } else {
                banim::ESCALERA_SUBE
            };
        }
        if !g.en_suelo {
            return if self.estaba_en_suelo && g.vel_y < 0 {
                banim::SALTA
            } else {
                banim::CAE
            };
        }
        if !self.estaba_en_suelo {
            return banim::ATERRIZA;
        }
        if g.herido {
            return herido(g.agachado, m.mov);
        }
        let k = if g.enfunda {
            banim::ENFUNDA
        } else if let Some(k) = andar(m.mov, banim::ANDA) {
            k
        } else if m.giro[1] > GIRA {
            banim::GIRO_POS
        } else if m.giro[1] < -GIRA {
            banim::GIRO_NEG
        } else if g.agachado {
            return banim::AGACHADO;
        } else {
            return banim::QUIETO;
        };
        if g.agachado {
            k + banim::AGACHADO_MAS
        } else {
            k
        }
    }

    /// `PlayerBody_Update` (player.c:700): elige la animación, si la que tiene se puede cambiar, y la avanza; al
    /// cambiar de fotograma apunta dónde está. Pública para las pruebas del oráculo.
    pub fn animar(&mut self, g: &Gesto, m: &Movido, anims: &[AnimCuerpo]) {
        let antes = self.anim;
        let libre = self.banderas & cuerpo_bit::BLOQUEADA == 0;
        let cambiable = libre || self.banderas & cuerpo_bit::SIN_REINICIO != 0;
        if libre {
            self.anim = self.elegir(g, m);
        } else if cambiable {
            self.anim = herido(g.agachado, m.mov);
        }
        let Some(a) = anims.get(usize::from(self.anim)) else {
            self.anim = antes;
            return;
        };
        // `PlayerBody_SetAnim`.
        let nueva = self.anim != antes;
        if nueva {
            self.banderas = a.banderas;
        }
        if cambiable {
            self.rapidez = if self.banderas & cuerpo_bit::ACABADA != 0 && !nueva {
                0
            } else {
                rapidez(a, m, g.factores)
            };
        }
        self.avanzar(nueva, a.ultimo);
        if nueva || self.cuadro_marca != self.visto {
            self.cuadro_marca = self.visto;
            self.marca = g.pos;
        }
        self.estaba_en_suelo = g.en_suelo;
    }

    /// `PlayerBody_Advance` (player.c:465): avanza el fotograma. Con otra animación (`nueva`, de último fotograma
    /// `ultimo`), desde el primero y mezclando desde la pose que se ve.
    fn avanzar(&mut self, nueva: bool, ultimo: i32) {
        self.cuadro = self.cuadro.wrapping_add(self.rapidez);
        let f = i32::from((self.cuadro >> 16) as i16);
        if nueva {
            if self.banderas & cuerpo_bit::SIN_REINICIO == 0 {
                self.cuadro = 0;
                self.visto = 0;
            }
            self.ultimo = ultimo;
            self.mezclar();
        } else if f < self.ultimo {
            if self.visto < f {
                self.visto = f;
                self.mezcla = self.mezcla.saturating_sub(1);
            }
        } else {
            self.banderas &= !cuerpo_bit::BLOQUEADA;
            if self.banderas & cuerpo_bit::QUEDA != 0 {
                self.cuadro = self.ultimo << 16;
                self.visto = self.ultimo;
                self.rapidez = 0;
                self.banderas |= cuerpo_bit::ACABADA;
            } else {
                self.cuadro = self.cuadro.wrapping_sub(self.visto << 16);
                self.visto = i32::from((self.cuadro >> 16) as i16).min(self.ultimo);
            }
        }
    }

    /// Empieza a mezclar desde la pose que se ve.
    fn mezclar(&mut self) {
        self.previa = self.pose.clone();
        self.mezcla = MEZCLA;
    }

    /// El cuerpo del muerto hace lo que dice `c` (`PlayerBody_StartDeath` y `PlayerBody_UpdateDead`, que lleva
    /// [`crate::partida::Cuerpo`]): con otra animación, mezcla desde la pose que se ve.
    pub(crate) fn seguir(&mut self, c: &crate::partida::Cuerpo) {
        if self.anim != c.anim {
            self.mezclar();
        } else if self.visto < c.visto && c.banderas & cuerpo_bit::ACABADA == 0 {
            self.mezcla = self.mezcla.saturating_sub(1);
        }
        self.anim = c.anim;
        self.cuadro = c.cuadro;
        self.visto = c.visto;
        self.rapidez = c.rapidez;
        self.ultimo = c.ultimo;
        self.banderas = c.banderas;
    }

    /// El brazo de la granada en este paso (`Player_Update`, player.c:1174-1179; `Player_ThrowGrenade`,
    /// :2255-2273; `Player_SelectWeapon`, :2610-2613), con lo que hacía `antes` y hace `ahora` y la carga del
    /// lanzamiento.
    pub(crate) fn lanzar(&mut self, antes: Lanzamiento, ahora: Lanzamiento, carga: u8) {
        if ahora.arma != antes.arma {
            self.brazo = [0; 2];
        }
        if !es_granada(ahora.arma) {
            return;
        }
        if ahora.lanza && !antes.lanza {
            let desde = if carga < CARGA_LARGA {
                BRAZO_CORTO
            } else {
                self.brazo[1]
            };
            self.brazo = [desde, BRAZO_LANZA];
        } else if ahora.mantiene && !antes.mantiene {
            self.brazo = [0, BRAZO_CARGA];
        }
    }

    /// La pose de la animación (`Obj_PoseSkeleton`, pose.c:389): la del fotograma o, mientras dura la mezcla, el
    /// camino desde la que se veía. Con el mismo fotograma y sin mezcla se queda la que tenía.
    fn posar_animacion(&mut self, modelo: &ModeloCuerpo, anims: &[AnimCuerpo]) {
        let Some(a) = anims.get(usize::from(self.anim)) else {
            return;
        };
        let k = usize::from(a.pose);
        let f = usize::try_from(self.visto).unwrap_or(0);
        let Some(p) = modelo.postura(k, f) else {
            return;
        };
        if self.mezcla == 0 && self.mostrado == Some((a.pose, self.visto)) {
            // `PlayerBody_Advance` pone la raíz del fotograma en cada paso.
            self.base.raiz = p.raiz;
            return;
        }
        let entrada = modelo.postura(k, FOTOGRAMA_MEZCLA);
        if let (true, Some(_), Some(t)) = (self.mezcla > 0, self.mostrado, entrada) {
            self.base = self.previa.hacia(t, MEZCLA - self.mezcla.min(MEZCLA));
            self.mostrado = Some((a.pose, FOTOGRAMA_MEZCLA as i32));
        } else {
            self.mezcla = 0;
            self.base = p.clone();
            self.mostrado = Some((a.pose, self.visto));
        }
    }

    /// `Player_PoseBody` (player.c:3310-3351): las piernas se quedan con la pose de lo que hace (0 a 8); el
    /// tronco (9 a 13), a un cuarto del camino desde el fotograma de la mirada `cabeceo` (`rot.x`) hacia ella
    /// (`Pose_Blend` empieza en su segundo argumento, pose.c:514); y los brazos y las manos (14 a 21), los de ese
    /// fotograma o, con una granada (`brazo`, el fotograma de lanzar), los de la animación de lanzar. Pública para las
    /// pruebas del oráculo.
    pub fn posar_tronco(
        base: &Postura,
        modelo: &ModeloCuerpo,
        cabeceo: i32,
        brazo: Option<i16>,
    ) -> Postura {
        let mut p = base.clone();
        let n = modelo.poses.get(ANIM_CABECEO).map_or(0, Vec::len) as i32;
        let k = usize::try_from(cuadro_cabeceo(cabeceo, n)).unwrap_or(0);
        let Some(mirada) = modelo.postura(ANIM_CABECEO, k) else {
            return p;
        };
        for j in TRONCO {
            if let (Some(a), Some(&b)) = (p.q.get_mut(j), mirada.q.get(j)) {
                *a = cuaternion::mezclar_cuarto(b, *a);
            }
        }
        let brazos = brazo
            .and_then(|f| modelo.postura(ANIM_LANZAR, usize::try_from(f).unwrap_or(0)))
            .unwrap_or(mirada);
        for j in BRAZOS {
            if let (Some(a), Some(&b)) = (p.q.get_mut(j), brazos.q.get(j)) {
                *a = b;
            }
        }
        p
    }

    /// El dibujo del cuerpo: su pose y dónde quedan las articulaciones. El del muerto, con su animación tal cual
    /// (`PL_DEAD_BODY`). Pública para las pruebas del oráculo.
    pub fn posar(
        &mut self,
        modelo: &ModeloCuerpo,
        anims: &[AnimCuerpo],
        cabeceo: i32,
        granada: bool,
        muerto: bool,
    ) {
        self.posar_animacion(modelo, anims);
        self.pose = if muerto {
            self.base.clone()
        } else {
            let brazo = granada.then(|| {
                if self.brazo[0] < self.brazo[1] {
                    self.brazo[0] += 2;
                }
                self.brazo[0]
            });
            Self::posar_tronco(&self.base, modelo, cabeceo, brazo)
        };
        self.juntas = modelo.articulaciones(&self.pose);
    }

    /// La cámara de la muerte en los ejes del cuerpo (`Camera_FromTargetAnim`, level/camera.c:83): el ojo en la
    /// articulación de la cabeza, y lo que mira y el punto de al lado, girados con ella. Pública para las pruebas del
    /// oráculo.
    pub fn metas_camara(&self) -> Option<[[i16; 3]; 3]> {
        let (&p, &q) = (
            self.juntas.get(JUNTA_CAMARA)?,
            self.pose.q.get(JUNTA_CAMARA)?,
        );
        // `inl_QuatToMatrix` guarda la matriz en 16 bits.
        let m = cuaternion::matriz(q).map(|f| f.map(|c| i32::from(c as i16)));
        let en = |v| {
            let w = girar(&m, v);
            std::array::from_fn(|k| (i32::from(p[k]) + w[k]) as i16)
        };
        Some([p, en(CAMARA_MIRA), en(CAMARA_LADO)])
    }

    /// La cámara de la muerte en este paso (`Camera_Update` en `CAM_BODY`, sin suavizar: `offShift` es 0), que va antes
    /// que el jugador: con el cuerpo tal como se dibujó en el anterior y su matriz (`Camera_UpdateLookAt`,
    /// camera.c:395-411; `Camera_Follow`, :526-540). El temblor (`amplitud`) mueve lo que mira y el punto de al lado, no
    /// el ojo (:195-203). Pública para las pruebas del oráculo.
    pub fn mirar_muerto(&mut self, guinada: i32, amplitud: i16) {
        let Some(metas) = self.metas_camara() else {
            return;
        };
        let m = rot_yxz([0, guinada, 0]);
        let t = [self.marca.x.0, self.marca.y.0, self.marca.z.0].map(|c| c >> 16);
        let mut v = metas.map(|p| {
            let w = girar(&m, p);
            // `gte_stsv_mac`: en 16 bits.
            std::array::from_fn(|k| i32::from((t[k] + w[k]) as i16))
        });
        v[1][1] += i32::from(amplitud);
        v[2][1] += i32::from(amplitud);
        self.vista = Some(v);
    }

    /// Dónde están las piezas de golpe del cuerpo que mira hacia `guinada` (`rot.y >> 16`), en el mundo
    /// (`Obj_CalcHitPoints` con `bodyMtx`, obj_collide.c:1306-1315), en el orden de [`ModeloCuerpo::partes`].
    pub fn centros(&self, modelo: &ModeloCuerpo, guinada: i32) -> Vec<Option<[i32; 3]>> {
        // `Player_UpdateBodyMatrix` (objects.c:276): sin cabeceo y en la marca.
        let m = rot_yxz([0, guinada, 0]);
        let t = [self.marca.x.0, self.marca.y.0, self.marca.z.0].map(|c| c >> 16);
        modelo
            .partes
            .iter()
            .map(|p| {
                let local = match p.juntas {
                    [0xFFFE | 0xFFFF, _] => p.offset,
                    [a, b] => {
                        let a = usize::from(a);
                        let (pa, pb) = (self.juntas.get(a)?, self.juntas.get(usize::from(b))?);
                        let w = if p.offset == [0; 3] {
                            [0; 3]
                        } else {
                            girar(&cuaternion::matriz(*self.pose.q.get(a)?), p.offset)
                        };
                        std::array::from_fn(|k| {
                            (w[k] + ((i32::from(pa[k]) + i32::from(pb[k])) >> 1)) as i16
                        })
                    }
                };
                let w = girar(&m, local);
                Some(std::array::from_fn(|k| t[k].wrapping_add(w[k])))
            })
            .collect()
    }
}

/// Si el arma `t` es una granada, que se lleva con los brazos de lanzar.
fn es_granada(t: Option<u8>) -> bool {
    matches!(t, Some(tipo::GRANADA | tipo::GRANADA_ALEMANA))
}

impl Mundo {
    /// Los cuerpos de los jugadores que no lo tienen aún (`Player_Create`), en los mapas de partida que traen su modelo.
    pub(crate) fn crear_cuerpos(&mut self, esc: &crate::Escenario) {
        for (i, j) in self.jugadores.iter_mut().enumerate() {
            let k = i % 2;
            if j.partida.visible.is_none()
                && !esc.partida.modelos[k].poses.is_empty()
                && let Some(e) = self.entidades.get(j.entidad)
            {
                j.partida.visible =
                    Some(Box::new(CuerpoVisible::new(e.pos, &esc.partida.cuerpos[k])));
            }
        }
    }

    /// La animación del cuerpo de cada jugador vivo (`PlayerBody_Update`), con lo que apuntó [`crate::Jugador::paso`]
    /// y lo que gira en este paso. La guiñada de sus ejes es la de antes de girar.
    pub(crate) fn animar_cuerpos(&mut self, esc: &crate::Escenario) {
        for (i, j) in self.jugadores.iter_mut().enumerate() {
            let Some(v) = &mut j.partida.visible else {
                continue;
            };
            let Some(g) = v.gesto.take() else {
                continue;
            };
            let guinada = j.giro.rot[1].wrapping_sub(j.giro.spin[1]);
            let m = Movido {
                mov: en_sus_ejes(g.pos, g.previa, guinada),
                giro: j.giro.spin,
            };
            v.animar(&g, &m, &esc.partida.cuerpos[i % 2]);
        }
    }

    /// El dibujo de los cuerpos al final del paso: la pose de cada uno, con la que darán los golpes del siguiente.
    pub(crate) fn posar_cuerpos(&mut self, esc: &crate::Escenario) {
        for (i, j) in self.jugadores.iter_mut().enumerate() {
            let k = i % 2;
            let granada = es_granada(j.armas.arma(&esc.armas).map(|d| d.tipo));
            let muerto = j.partida.cuerpo.is_some();
            let cabeceo = j.giro.rot[0];
            if let Some(v) = &mut j.partida.visible {
                v.posar(
                    &esc.partida.modelos[k],
                    &esc.partida.cuerpos[k],
                    cabeceo,
                    granada,
                    muerto,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::partida::Mueve;

    const U: i32 = 0x1_0000;

    fn quieto() -> Gesto {
        Gesto {
            en_suelo: true,
            ..Gesto::default()
        }
    }

    fn cuerpo() -> CuerpoVisible {
        CuerpoVisible {
            estaba_en_suelo: true,
            ..CuerpoVisible::default()
        }
    }

    fn mueve(x: i32, z: i32) -> Movido {
        Movido {
            mov: [x * U, 0, z * U],
            ..Movido::default()
        }
    }

    fn gira(y: i32) -> Movido {
        Movido {
            giro: [0, y * U],
            ..Movido::default()
        }
    }

    /// Las ramas de `PlayerBody_Update` con los números de `BANIM_*` (level.h:2249-2279).
    #[test]
    fn la_animacion_segun_lo_que_hace() {
        let g = quieto();
        let mal = Gesto { herido: true, ..g };
        let guarda = Gesto { enfunda: true, ..g };
        let casos = [
            (g, mueve(0, 0), 0x0, 0x9),
            // Dos por paso aún es quieto.
            (g, mueve(2, -2), 0x0, 0x9),
            (g, mueve(0, 10), 0x2, 0xA),
            (g, mueve(3, -10), 0x3, 0xB),
            (g, mueve(-10, 3), 0x4, 0xC),
            (g, mueve(10, 3), 0x5, 0xD),
            // Con los dos iguales gana el lado.
            (g, mueve(10, 10), 0x5, 0xD),
            (g, gira(-2), 0x6, 0xE),
            (g, gira(2), 0x7, 0xF),
            // Uno por paso no es girar.
            (g, gira(1), 0x0, 0x9),
            (guarda, mueve(0, 10), 0x8, 0x10),
            (mal, mueve(0, 0), 0x16, 0x1B),
            (mal, mueve(0, 9), 0x17, 0x1C),
            (mal, mueve(0, -9), 0x18, 0x1D),
            (mal, mueve(-9, 0), 0x19, 0x1E),
            (mal, mueve(9, 0), 0x1A, 0x1F),
        ];
        for (g, m, de_pie, agachado) in casos {
            assert_eq!(cuerpo().elegir(&g, &m), de_pie, "{g:?} {m:?}");
            let g = Gesto {
                agachado: true,
                ..g
            };
            assert_eq!(cuerpo().elegir(&g, &m), agachado, "{g:?} {m:?}");
        }
        let en_aire = || CuerpoVisible {
            estaba_en_suelo: false,
            ..cuerpo()
        };
        let salta = Gesto {
            en_suelo: false,
            vel_y: -U,
            ..g
        };
        let m = mueve(0, 0);
        assert_eq!(cuerpo().elegir(&salta, &m), 0x11);
        assert_eq!(en_aire().elegir(&salta, &m), 0x12);
        assert_eq!(en_aire().elegir(&g, &m), 0x13);
        let escalera = Gesto {
            escalera: true,
            ..g
        };
        for (y, k) in [(-U, 0x14), (0, 0x14), (U, 0x15)] {
            let m = Movido {
                mov: [0, y, 0],
                ..m
            };
            assert_eq!(cuerpo().elegir(&escalera, &m), k);
        }
        // La burla, antes que nada, y una sola vez.
        for b in 1..=3 {
            let mut c = CuerpoVisible {
                burla: b,
                ..cuerpo()
            };
            assert_eq!(c.elegir(&escalera, &m), 0x2A + b);
            assert_eq!(c.elegir(&escalera, &m), 0x14);
        }
    }

    /// `Player_Reset`: en la vida nueva no queda burla pedida ni cámara de la muerte, y sale como si viniera del suelo.
    #[test]
    fn la_vida_nueva_no_se_burla() {
        let mut c = CuerpoVisible {
            burla: 2,
            vista: Some([[1; 3]; 3]),
            ..CuerpoVisible::default()
        };
        c.reiniciar();
        assert_eq!((c.burla, c.estaba_en_suelo, c.vista), (0, true, None));
        assert_eq!(c.elegir(&quieto(), &mueve(0, 0)), 0);
    }

    /// `Camera_FromTargetAnim` y `Camera_Follow` con los números de `PlayerBody_InitCam`: el ojo en la articulación
    /// 0xD y lo que mira y el punto de al lado con su giro; con el cuerpo girado un cuarto de vuelta, +Z va a +X y +X a
    /// −Z. El temblor no mueve el ojo.
    #[test]
    fn la_camara_del_muerto_sale_de_su_cabeza() {
        let mut v = CuerpoVisible {
            juntas: vec![[0; 3]; 22],
            pose: Postura {
                q: vec![[0, 0, 0, 0x1000]; 22],
                raiz: [0; 3],
            },
            marca: Vec3Fx::de_unidades([1000, 50, 2000]),
            ..CuerpoVisible::default()
        };
        v.juntas[0xD] = [10, -200, 30];
        assert_eq!(
            v.metas_camara(),
            Some([[10, -200, 30], [-190, -200, 85], [40, 0, 55]])
        );
        v.mirar_muerto(1024, 0);
        assert_eq!(
            v.vista,
            Some([[1030, -150, 1990], [1085, -150, 2190], [1055, 50, 1960]])
        );
        v.mirar_muerto(1024, 5);
        assert_eq!(v.vista.unwrap().map(|p| p[1]), [-150, -145, 55]);
        // Media vuelta de la cabeza sobre X.
        v.pose.q[0xD] = [0x1000, 0, 0, 0];
        assert_eq!(
            v.metas_camara(),
            Some([[10, -200, 30], [-190, -200, -25], [40, -400, 5]])
        );
    }

    /// Lo que cae depende de si venía del suelo (`wasOnGround`): sale saltando, cae y, al tocar, aterriza.
    #[test]
    fn salta_cae_y_aterriza() {
        let anims = vec![AnimCuerpo::default(); 0x2E];
        let mut c = cuerpo();
        let mut paso = |en_suelo, vel_y| {
            let g = Gesto {
                en_suelo,
                vel_y,
                ..quieto()
            };
            c.animar(&g, &mueve(0, 0), &anims);
            c.anim
        };
        let vistas = [
            paso(false, -U),
            paso(false, -U),
            paso(false, U),
            paso(true, 0),
            paso(true, 0),
        ];
        assert_eq!(vistas, [0x11, 0x12, 0x12, 0x13, 0]);
    }

    /// Una animación que se queda en su último fotograma (`PlayerBody_Advance`): acabada (`BODY_ENDED`) y parada.
    #[test]
    fn la_que_se_queda_acaba() {
        let anims = [AnimCuerpo {
            ultimo: 2,
            rapidez: U,
            banderas: cuerpo_bit::QUEDA,
            ..AnimCuerpo::default()
        }];
        let mut c = CuerpoVisible::new(Vec3Fx::default(), &anims);
        c.banderas = cuerpo_bit::QUEDA;
        for _ in 0..6 {
            c.animar(&quieto(), &mueve(0, 0), &anims);
        }
        assert_eq!((c.visto, c.rapidez), (2, 0));
        assert_eq!(c.banderas, cuerpo_bit::QUEDA | cuerpo_bit::ACABADA);
    }

    /// Una animación que no se puede cortar (`BODY_LOCKED`) sigue hasta acabar; la que además no vuelve a empezar
    /// (`BODY_NO_RESTART`), solo cambia a las de herido.
    #[test]
    fn la_bloqueada_no_se_corta() {
        let mut anims = vec![
            AnimCuerpo {
                ultimo: 3,
                rapidez: U,
                ..AnimCuerpo::default()
            };
            0x2E
        ];
        anims[0x2B].banderas = cuerpo_bit::BLOQUEADA;
        let mut c = CuerpoVisible::new(Vec3Fx::default(), &anims);
        c.burla = 1;
        let corre = |c: &mut CuerpoVisible| {
            c.animar(&quieto(), &mueve(0, 10), &anims);
            c.anim
        };
        let vistas: Vec<u8> = (0..6).map(|_| corre(&mut c)).collect();
        assert_eq!(vistas, [0x2B, 0x2B, 0x2B, 0x2B, 0x2, 0x2]);
        c.anim = 0x2B;
        c.banderas = cuerpo_bit::BLOQUEADA | cuerpo_bit::SIN_REINICIO;
        assert_eq!(corre(&mut c), 0x17);
    }

    /// La caída del muerto (`PlayerBody_StartDeath`) empieza mezclando desde lo que se veía, y la mezcla baja con cada
    /// fotograma.
    #[test]
    fn la_caida_sigue_desde_lo_que_hacia() {
        let mut v = CuerpoVisible {
            pose: Postura {
                q: vec![[1, 2, 3, 4]],
                raiz: [5, 6, 7],
            },
            ..cuerpo()
        };
        let mut c = crate::partida::Cuerpo {
            anim: 0x23,
            ..Default::default()
        };
        v.seguir(&c);
        assert_eq!((v.anim, v.mezcla), (0x23, MEZCLA));
        assert_eq!(v.previa, v.pose);
        c.visto = 1;
        v.seguir(&c);
        v.seguir(&c);
        assert_eq!((v.visto, v.mezcla), (1, MEZCLA - 1));
    }

    /// La marca (`bodyMarkPos`) se queda donde estaba hasta que cambia el fotograma.
    #[test]
    fn la_marca_espera_al_fotograma() {
        let anims = [AnimCuerpo {
            ultimo: 9,
            rapidez: 0x8000,
            ..AnimCuerpo::default()
        }];
        let mut c = CuerpoVisible::new(Vec3Fx::default(), &anims);
        let x: Vec<i32> = (1..=5)
            .map(|x| {
                let g = Gesto {
                    pos: Vec3Fx::de_unidades([x, 0, 0]),
                    ..quieto()
                };
                c.animar(&g, &mueve(0, 0), &anims);
                c.marca.x.0 >> 16
            })
            .collect();
        assert_eq!(x, [1, 2, 2, 4, 4]);
    }

    /// `PlayerBody_AnimSpeed`: lo que se mueve por el factor y la escala; nunca menos de 1/4, y 1 si sale
    /// negativa.
    #[test]
    fn la_velocidad_de_la_animacion() {
        let con = |factor, escala| AnimCuerpo {
            mueve: Some(Mueve {
                clase: 3,
                factor,
                escala,
            }),
            ..AnimCuerpo::default()
        };
        // 0x10 por paso con un máximo de 0x100000: 0x100000 · 0xFF >> 18 = 0x3FC.
        let m = mueve(0, 0x10);
        let f = 0x1000_0000 / (0x10_0000 + 1);
        assert_eq!(f, 0xFF);
        assert_eq!(rapidez(&con(3, 0x400), &m, [0, f, 0]), 0x4000);
        assert_eq!(rapidez(&con(3, 0x4_0000), &m, [0, f, 0]), 0x3FC * 0x100);
        assert_eq!(rapidez(&con(6, 0x4_0000), &m, [0, f, 0]), U);
        assert_eq!(rapidez(&con(3, 0x400), &mueve(0, 0), [0, f, 0]), 0);
        let fija = AnimCuerpo {
            rapidez: 0x8000,
            ..AnimCuerpo::default()
        };
        assert_eq!(rapidez(&fija, &mueve(0, 0), [0; 3]), 0x8000);
    }

    /// `k = (n * ((rot.x + 0x2000000) >> 8)) >> 18`, más uno, entre 0 y n − 1.
    #[test]
    fn la_mirada_elige_el_fotograma_del_tronco() {
        for (cabeceo, k) in [(-0x280_0000, 0), (-0x200_0000, 1), (0, 5), (0x200_0000, 8)] {
            assert_eq!(cuadro_cabeceo(cabeceo, 9), k, "{cabeceo:#X}");
        }
        assert_eq!(cuadro_cabeceo(0, 0).max(0), 0);
    }

    #[test]
    fn el_paso_se_mide_en_sus_ejes() {
        let v = |x, y, z| Vec3Fx::de_unidades([x, y, z]);
        let a = v(100, 0, 100);
        // Mirando a +X (un cuarto de vuelta), moverse a +X es andar adelante.
        assert_eq!(en_sus_ejes(v(110, 3, 100), a, 1024 * U), [0, 3 * U, 10 * U]);
        assert_eq!(en_sus_ejes(v(110, 0, 100), a, 0), [10 * U, 0, 0]);
    }

    /// Una animación que se queda en el último fotograma lo hace, y otra vuelve con lo que sobra
    /// (`bodyFrame -= sel->frame << 16`).
    #[test]
    fn la_animacion_acaba_o_vuelve() {
        let corre = |banderas| {
            let anims = [AnimCuerpo {
                ultimo: 3,
                banderas,
                rapidez: 0x1_8000,
                ..AnimCuerpo::default()
            }];
            let mut c = CuerpoVisible::new(Vec3Fx::default(), &anims);
            c.banderas = banderas;
            [0; 5].map(|_| {
                c.animar(&quieto(), &mueve(0, 0), &anims);
                c.visto
            })
        };
        assert_eq!(corre(cuerpo_bit::QUEDA), [1, 3, 3, 3, 3]);
        assert_eq!(corre(0), [1, 2, 1, 2, 1]);
    }

    /// Al cambiar de animación se mezcla en cuatro fotogramas desde la pose que se veía hacia el 3 de la nueva; al
    /// acabar la mezcla justo en ese fotograma se queda la última pose mezclada (`shownFrame`).
    #[test]
    fn la_mezcla_va_al_fotograma_tres() {
        let anims: Vec<AnimCuerpo> = (0..2)
            .map(|pose| AnimCuerpo {
                pose,
                ultimo: 9,
                rapidez: U,
                ..AnimCuerpo::default()
            })
            .collect();
        let en = |x| Postura {
            q: vec![[0, 0, 0, 0x1000]; 22],
            raiz: [x, 0, 0],
        };
        let modelo = ModeloCuerpo {
            poses: vec![vec![en(0); 10], (0..10).map(|f| en(100 * f)).collect()],
            ..ModeloCuerpo::default()
        };
        let mut c = CuerpoVisible::new(Vec3Fx::default(), &anims);
        c.posar(&modelo, &anims, 0, false, false);
        assert_eq!((c.mezcla, c.pose.raiz[0]), (0, 0));
        c.anim = 1;
        c.avanzar(true, 9);
        c.rapidez = U;
        let mut raices = Vec::new();
        for _ in 0..6 {
            c.posar(&modelo, &anims, 0, false, false);
            raices.push(c.pose.raiz[0]);
            c.avanzar(false, 9);
        }
        assert_eq!(raices, [0, 75, 150, 225, 400, 500]);
    }

    /// Un hueso cuelga del suyo con el giro de la articulación del padre; el hermano, del mismo padre.
    #[test]
    fn las_articulaciones_cuelgan_de_su_padre() {
        let h = |junta, padre, pos| Hueso { junta, padre, pos };
        let modelo = ModeloCuerpo {
            huesos: vec![
                h(0, None, [0, 10, 0]),
                h(2, Some(0), [100, 0, 0]),
                h(1, Some(0), [0, 5, 0]),
            ],
            ..ModeloCuerpo::default()
        };
        let p = Postura {
            // 90° alrededor de Y, y las otras dos rectas.
            q: vec![[0, 2896, 0, 2896], [0, 0, 0, 0x1000], [0, 0, 0, 0x1000]],
            raiz: [1, 2, 3],
        };
        let j = modelo.articulaciones(&p);
        assert_eq!((j[0], j[1]), ([1, 12, 3], [1, 17, 3]));
        assert!((j[2][0] - 1).abs() <= 1 && j[2][1] == 12 && (j[2][2] - 103).abs() <= 1);
    }

    /// Las piezas: el punto medio de sus dos articulaciones, con el desplazamiento en los ejes de la primera, girado y
    /// llevado a la marca.
    #[test]
    fn las_piezas_siguen_a_las_articulaciones() {
        let p = |juntas, offset| ParteCuerpo {
            juntas,
            offset,
            ..ParteCuerpo::default()
        };
        let modelo = ModeloCuerpo {
            partes: vec![
                p([0, 1], [0; 3]),
                p([0, 1], [0, 7, 0]),
                p([0xFFFF, 0], [1, 2, 3]),
                p([0, 9], [0; 3]),
            ],
            ..ModeloCuerpo::default()
        };
        let c = CuerpoVisible {
            juntas: vec![[0, -20, 0], [10, -41, 100]],
            pose: Postura {
                q: vec![[0, 0, 0, 0x1000]; 2],
                raiz: [0; 3],
            },
            marca: Vec3Fx::de_unidades([1000, 50, 0]),
            ..cuerpo()
        };
        // Los pares se parten a la baja (`>> 1`).
        assert_eq!(
            c.centros(&modelo, 0),
            [
                Some([1005, 19, 50]),
                Some([1005, 26, 50]),
                Some([1001, 52, 3]),
                None
            ]
        );
        // Mirando a +X, lo de delante queda en +X.
        assert_eq!(c.centros(&modelo, 1024)[0], Some([1050, 19, -5]));
    }

    #[test]
    fn el_brazo_carga_y_lanza() {
        let l = |mantiene, lanza| Lanzamiento {
            arma: Some(tipo::GRANADA),
            mantiene,
            lanza,
        };
        let (suelta, carga, lanza) = (l(false, false), l(true, false), l(false, true));
        let mut b = CuerpoVisible::default();
        b.lanzar(suelta, carga, 0);
        assert_eq!(b.brazo, [0, 0x18]);
        b.lanzar(carga, carga, 5);
        b.brazo[0] = 0x18;
        // Corto: salta a 0x1E; largo: sigue desde donde iba.
        let mut corto = b.clone();
        corto.lanzar(carga, lanza, 0xB);
        assert_eq!(corto.brazo, [0x1E, 0x30]);
        b.lanzar(carga, lanza, 0xC);
        assert_eq!(b.brazo, [0x18, 0x30]);
        // Avanza de dos en dos al posarlo con la granada en la mano, y solo así.
        let (modelo, anims) = (ModeloCuerpo::default(), []);
        b.posar(&modelo, &anims, 0, false, false);
        b.posar(&modelo, &anims, 0, true, false);
        assert_eq!(b.brazo, [0x1A, 0x30]);
        b.lanzar(
            lanza,
            Lanzamiento {
                arma: None,
                ..suelta
            },
            0,
        );
        assert_eq!(b.brazo, [0, 0]);
    }
}
