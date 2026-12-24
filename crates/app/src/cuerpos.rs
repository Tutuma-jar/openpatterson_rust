//! Los cuerpos de los demás jugadores. En un mapa de partida, los de LEVEL2P: el modelo de cada uno con
//! la animación que toca según lo que hace (`PlayerBody_Update`, level2p/player.c:700), el tronco
//! girado con la mirada (`Player_PoseBody`) y su arma en la mano (`g_BodyWeapons`). La simulación no los
//! lleva (salvo el del muerto, `sim::partida::Cuerpo`): salen de cómo cambia cada jugador de un paso a
//! otro. En los demás niveles, que no traen esos modelos, el del primer enemigo en su primera pose.
//!
//! El propio no se dibuja en su vista: la cámara va en su ojo.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use assets::bsd::pose::slerp;
use assets::bsd::{Bsd, ClassExt, ObjDef};
use assets::dos_jugadores::{BodyAnim2p, Tables2p};
use game::Nivel;
use game::escenario::MODELOS_CUERPO;
use render::glam::{Mat4, Vec3};
use render::{Draw, Gpu, MeshId};
use sim::Mundo;
use sim::anim::Pose;
use sim::armas::tipo;
use sim::escenario::Escenario;
use sim::fijo::Angulo;
use sim::partida::{AnimCuerpo, cuerpo_bit};
use sim::trig::{rcos, rsin};

use crate::personajes::{Posado, Postura, malla, postura};

/// Las animaciones del cuerpo vivo (`BANIM_*`, level.h:2249-2279).
mod banim {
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
}

/// Más que esto en un paso (2 unidades, 16.16) es andar.
const ANDA: i32 = 0x2_0000;
/// Más que esto en un paso (16.16) es girar.
const GIRA: i32 = 0x1_0000;
/// La animación que hace de tabla de cabeceos del tronco y la de lanzar de los brazos
/// (`Player_PoseBody`: `poseAnims[24]`, `RenderObj_UnpackPose(mdl, 0x17, armFrame)`).
const ANIM_CABECEO: usize = 24;
const ANIM_LANZAR: usize = 0x17;
/// Las articulaciones del tronco (se mezclan con la del cabeceo) y las de los brazos.
const TRONCO: std::ops::Range<usize> = 9..14;
const BRAZOS: std::ops::Range<usize> = 14..22;
/// `armFrameGoal` cargando y lanzando, el fotograma al que salta un lanzamiento corto y la carga desde
/// la que es largo (`Player_Control`, player.c:1177; `Player_ThrowGrenade`, player.c:2255-2273).
const BRAZO_CARGA: usize = 0x18;
const BRAZO_CORTO: usize = 0x1E;
const BRAZO_LANZA: usize = 0x30;
const CARGA_LARGA: u8 = 0xC;

/// Lo que mira `PlayerBody_Update` de un jugador vivo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Gesto {
    escalera: bool,
    en_suelo: bool,
    /// `wasOnGround`: en el paso anterior.
    estaba_en_suelo: bool,
    /// La velocidad vertical (+ abajo).
    vel_y: i32,
    /// `PL_HURT` o `PL_HURT_HARD`.
    herido: bool,
    /// `PL_HOLSTERING`: empieza a guardar el arma.
    enfunda: bool,
    agachado: bool,
    /// Lo que se ha movido en el paso en sus ejes (`PlayerBody_LocalMotion`), 16.16: de lado, vertical
    /// (+ abajo) y adelante.
    mov: [i32; 3],
    /// El giro extra del paso (`spin.y`).
    giro: i32,
}

/// La de andar (las cuatro seguidas desde `base`: adelante, atrás, izquierda y derecha) en la dirección
/// que más se mueve; `None` si no anda.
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

/// La animación de un cuerpo herido (`PlayerBody_PickHurtAnim`, player.c:413).
fn herido(g: &Gesto) -> u8 {
    let quieto = if g.agachado {
        banim::HERIDO_AGACHADO
    } else {
        banim::HERIDO
    };
    andar(g.mov, quieto + 1).unwrap_or(quieto)
}

/// La animación del cuerpo vivo según lo que hace (`PlayerBody_Update`, player.c:709-789), sin las
/// burlas, que el port no tiene.
fn elegir(g: &Gesto) -> u8 {
    if g.escalera {
        return if g.mov[1] > 0 {
            banim::ESCALERA_BAJA
        } else {
            banim::ESCALERA_SUBE
        };
    }
    if !g.en_suelo {
        return if g.estaba_en_suelo && g.vel_y < 0 {
            banim::SALTA
        } else {
            banim::CAE
        };
    }
    if !g.estaba_en_suelo {
        return banim::ATERRIZA;
    }
    if g.herido {
        return herido(g);
    }
    let k = if g.enfunda {
        banim::ENFUNDA
    } else if let Some(k) = andar(g.mov, banim::ANDA) {
        k
    } else if g.giro > GIRA {
        banim::GIRO_POS
    } else if g.giro < -GIRA {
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

/// `PlayerBody_AnimSpeed` (player.c:351): los fotogramas por paso (16.16) de la animación `d` con lo que
/// se mueve el cuerpo. `factores` son los de lado, de avance y de giro (`bodySpeedFactors[1]`, `[3]` y
/// `[8]`; `[4]`, `[6]` y `[11]` son sus opuestos y los demás, 0).
fn rapidez(d: &BodyAnim2p, g: &Gesto, factores: [i32; 3]) -> i32 {
    if d.fixed_speed >= 0 {
        return d.fixed_speed;
    }
    let v = match d.speed_kind {
        1 => g.mov[0],
        2 => g.mov[1],
        3 => g.mov[2],
        5 => g.giro,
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
    let r = (v.wrapping_mul(f) >> 18).wrapping_mul(d.speed_scale) >> 10;
    if r < 0 { 0x1_0000 } else { r.max(0x4000) }
}

/// El fotograma de la animación 24 para el cabeceo `cabeceo` (`rot.x`, 16.16), de los `n` que tiene
/// (`Player_PoseBody`, player.c:3325-3333).
fn cuadro_cabeceo(cabeceo: i32, n: i32) -> i32 {
    ((n.wrapping_mul(cabeceo.wrapping_add(0x200_0000) >> 8) >> 18) + 1)
        .min(n - 1)
        .max(0)
}

/// La animación en curso del cuerpo (`PlayerCtl.bodyAnim`, `bodyFrame`, `bodyAnimSpeed`,
/// `bodyLastFrame`, `bodyAnimFlags`; `RenderObj.blend`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Animacion {
    anim: u8,
    cuadro: i32,
    visto: i32,
    rapidez: i32,
    ultimo: i32,
    banderas: u32,
    mezcla: i8,
    mezclas: u8,
}

impl Animacion {
    /// Un cuerpo recién creado: quieto, en el primer fotograma.
    fn nueva(anims: &[AnimCuerpo]) -> Self {
        let a = anims.first();
        Self {
            ultimo: a.map_or(0, |a| a.ultimo),
            banderas: a.map_or(0, |a| a.banderas),
            ..Self::default()
        }
    }

    /// Empieza a mezclar desde la pose que se ve.
    fn mezclar(&mut self) {
        self.mezcla = 4;
        self.mezclas = self.mezclas.wrapping_add(1);
    }

    /// Un paso del cuerpo vivo (`PlayerBody_Update`, `PlayerBody_SetAnim` y `PlayerBody_Advance`).
    fn paso(&mut self, g: &Gesto, factores: [i32; 3], defs: &[BodyAnim2p], anims: &[AnimCuerpo]) {
        let antes = self.anim;
        let bloqueada = self.banderas & cuerpo_bit::BLOQUEADA != 0;
        let cambiable = !bloqueada || self.banderas & cuerpo_bit::SIN_REINICIO != 0;
        if !bloqueada {
            self.anim = elegir(g);
        } else if cambiable {
            self.anim = herido(g);
        }
        let k = usize::from(self.anim);
        let (Some(d), Some(a)) = (defs.get(k), anims.get(k)) else {
            self.anim = antes;
            return;
        };
        let nueva = self.anim != antes;
        if nueva {
            self.banderas = d.flags;
            self.rapidez = rapidez(d, g, factores);
        } else if cambiable {
            self.rapidez = if self.banderas & cuerpo_bit::ACABADA != 0 {
                0
            } else {
                rapidez(d, g, factores)
            };
        }
        self.cuadro = self.cuadro.wrapping_add(self.rapidez);
        let f = i32::from((self.cuadro >> 16) as i16);
        if nueva {
            if self.banderas & cuerpo_bit::SIN_REINICIO == 0 {
                self.cuadro = 0;
                self.visto = 0;
            }
            self.ultimo = a.ultimo;
            self.mezclar();
        } else if f < self.ultimo {
            if self.visto < f {
                self.visto = f;
                self.mezcla = (self.mezcla - 1).max(0);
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
                self.visto = (self.cuadro >> 16).min(self.ultimo);
            }
        }
        // Sin reiniciar, el fotograma de la anterior puede no estar en la nueva.
        self.visto = self.visto.clamp(0, self.ultimo.max(0));
    }

    /// Un paso del cuerpo muerto, que lleva la simulación.
    fn muerto(&mut self, c: &sim::partida::Cuerpo) {
        if self.anim != c.anim {
            self.anim = c.anim;
            self.mezclar();
        } else if self.visto < c.visto {
            self.mezcla = (self.mezcla - 1).max(0);
        }
        self.visto = c.visto;
    }

    /// La pose que se pide (`RenderObj.sel[0]`).
    fn pose(&self, anims: &[AnimCuerpo]) -> Pose {
        Pose {
            anim: anims.get(usize::from(self.anim)).map_or(0, |a| a.pose) as i16,
            fotograma: self.visto as i16,
            mezcla: self.mezcla,
            fotograma_mezcla: 3,
            mezclas: self.mezclas,
        }
    }
}

/// Los brazos que lanzan una granada: el fotograma y al que va (`armFrame`, `armFrameGoal`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Brazo {
    cuadro: usize,
    meta: usize,
}

impl Brazo {
    /// Un paso con la carga del lanzamiento, y si se mantiene el botón y si está lanzando, en el paso
    /// anterior y en este.
    fn paso(&mut self, carga: u8, [mantenia, mantiene]: [bool; 2], [lanzaba, lanza]: [bool; 2]) {
        if lanza && !lanzaba {
            self.cuadro = if carga < CARGA_LARGA {
                BRAZO_CORTO
            } else {
                self.meta
            };
            self.meta = BRAZO_LANZA;
        } else if mantiene && !mantenia && !lanza {
            *self = Self {
                cuadro: 0,
                meta: BRAZO_CARGA,
            };
        }
        if self.cuadro < self.meta {
            self.cuadro += 2;
        }
    }
}

/// Dónde está un jugador: sus pies y su guiñada en radianes.
type Sitio = (Vec3, f32);

/// Lo de un paso con lo que se compara el siguiente.
#[derive(Clone, Copy)]
struct Previo {
    /// La posición en 16.16.
    pos: [i32; 3],
    vida: i32,
    en_suelo: bool,
    /// Guardando el arma.
    enfunda: bool,
    arma: Option<u8>,
    /// Con una granada: si mantenía el botón y si estaba lanzando.
    mantiene: bool,
    lanza: bool,
}

/// El cuerpo de un jugador.
#[derive(Default)]
struct Cuerpo {
    mesh: Option<MeshId>,
    antes: Option<Sitio>,
    ahora: Option<Sitio>,
    muerto: bool,
    /// Ha aparecido en otro sitio desde el último [`Cuerpos::sync`].
    aparece: bool,
    animacion: Animacion,
    posado: Posado,
    brazo: Brazo,
    /// El arma que lleva en la mano: su malla, la articulación y el punto.
    arma: Option<(MeshId, i32, [i16; 3])>,
    previo: Option<Previo>,
}

impl Cuerpo {
    /// Dónde está tras un paso el jugador `j`, en `pos`. Al volver a la vida, reiniciar o transportarse aparece en otro
    /// sitio: no hay camino que dibujar.
    fn situar(&mut self, j: &sim::jugador::Jugador, pos: sim::fijo::Vec3Fx, partida: bool) {
        let muerto = j.muerte > 0;
        let aparece = std::mem::take(&mut self.aparece) || (self.muerto && !muerto);
        self.muerto = muerto;
        let sitio = match self.ahora {
            Some(a) if muerto && !partida => a,
            _ => (Vec3::from(pos.to_f32()), Angulo(j.giro.rot[1]).radianes()),
        };
        self.antes = self.ahora.filter(|_| !aparece).or(Some(sitio));
        self.ahora = Some(sitio);
    }

    /// La pose del paso, la de la animación en curso con lo que le hace la mirada `cabeceo` (y, con una
    /// granada, el brazo). El muerto, con su animación tal cual (`PL_DEAD_BODY`).
    fn posar(
        &mut self,
        bsd: &Bsd,
        def: &ObjDef,
        anims: &[AnimCuerpo],
        cabeceo: i32,
        granada: bool,
    ) {
        let pose = self.animacion.pose(anims);
        let brazo = granada.then_some(self.brazo.cuadro);
        let muerto = self.muerto;
        self.posado.paso_con(bsd, def, &pose, (0, 0x80), |q| {
            if !muerto {
                posar_tronco(bsd, def, q, cabeceo, brazo);
            }
        });
    }
}

/// Los cuerpos de todos los jugadores, por jugador.
#[derive(Default)]
pub struct Cuerpos {
    /// Los modelos de la partida ([`MODELOS_CUERPO`]: el jugador par y el impar); vacío, el del enemigo.
    modelos: Vec<u32>,
    /// La malla del enemigo, en los niveles que no son de partida.
    enemigo: Option<MeshId>,
    escala: Vec3,
    cuerpos: Vec<Cuerpo>,
    /// Las mallas de las armas de la mano, por modelo (`None`, sin malla).
    armas: HashMap<u32, Option<MeshId>>,
}

fn escala(def: &ObjDef) -> Vec3 {
    Vec3::from(def.scale.map(|v| v as f32 / 65536.0))
}

impl Cuerpos {
    /// Los modelos de los cuerpos del nivel: los de la partida o, si no los trae, el del primer enemigo
    /// con esqueleto que se pueda dibujar.
    pub fn new(gpu: &mut Gpu, nivel: &Nivel) -> Self {
        let bsd = &nivel.bsd;
        let se_ve = |m: u32| {
            bsd.obj_def(m)
                .is_some_and(|def| malla(bsd, def, 0, 0).is_some())
        };
        if nivel.partida && MODELOS_CUERPO.iter().all(|&m| se_ve(m)) {
            return Self {
                modelos: MODELOS_CUERPO.to_vec(),
                escala: bsd.obj_def(MODELOS_CUERPO[0]).map_or(Vec3::ONE, escala),
                ..Default::default()
            };
        }
        let enemigos = bsd.entities.iter().flat_map(|e| &e.list).filter_map(|e| {
            match &e.def.script.as_ref()?.class {
                ClassExt::Enemy { obj_defs, .. } => bsd.obj_def(*obj_defs.first()?),
                _ => None,
            }
        });
        for def in enemigos.filter(|d| game::nivel::tiene_esqueleto(d)) {
            if let Some(data) = malla(bsd, def, 0, 0) {
                log::info!("cuerpo de los jugadores: modelo {:08X}", def.id);
                return Self {
                    enemigo: Some(gpu.create_mesh(&data)),
                    escala: escala(def),
                    ..Default::default()
                };
            }
        }
        log::warn!("el nivel no tiene un modelo para los demás jugadores");
        Self::default()
    }

    /// Los jugadores que aparecen en otro sitio en este paso del mundo; de un [`Self::sync`] a otro puede haber
    /// varios (en red).
    pub fn aparecen(&mut self, mundo: &Mundo) {
        for (j, c) in mundo.jugadores.iter().zip(&mut self.cuerpos) {
            c.aparece |= j.aparece;
        }
    }

    /// Lo que ha hecho cada jugador en este paso de lógica. Fuera de los mapas de partida, un muerto se
    /// queda donde cayó: su entidad sigue a su cámara de la muerte, que no se ve.
    pub fn sync(
        &mut self,
        gpu: &mut Gpu,
        bsd: &Bsd,
        tablas: &Tables2p,
        esc: &Escenario,
        mundo: &Mundo,
    ) {
        let partida = !self.modelos.is_empty();
        self.cuerpos
            .resize_with(mundo.jugadores.len(), Cuerpo::default);
        for (k, (j, c)) in mundo.jugadores.iter().zip(&mut self.cuerpos).enumerate() {
            let Some(e) = mundo.entidades.get(j.entidad) else {
                c.ahora = None;
                continue;
            };
            let vuelve = c.muerto && j.muerte == 0;
            c.situar(j, e.pos, partida);
            if !partida {
                continue;
            }
            let anims = &esc.partida.cuerpos[k % 2];
            let ahora = Previo {
                pos: [e.pos.x.0, e.pos.y.0, e.pos.z.0],
                vida: j.vida,
                en_suelo: j.en_suelo,
                enfunda: j.armas.cambiando,
                arma: j.armas.arma(&esc.armas).map(|d| d.tipo),
                mantiene: j.armas.mantenido,
                lanza: j.armas.lanzamiento > 0,
            };
            if vuelve || c.previo.is_none() {
                c.animacion = Animacion::nueva(anims);
                c.posado = Posado::default();
                c.brazo = Brazo::default();
            }
            let p = c.previo.filter(|_| !vuelve).unwrap_or(ahora);
            c.previo = Some(ahora);
            if let Some(m) = &j.partida.cuerpo {
                c.animacion.muerto(m);
            } else {
                let gesto = Gesto {
                    escalera: j.en_escalera,
                    en_suelo: j.en_suelo,
                    estaba_en_suelo: p.en_suelo,
                    vel_y: j.vel.y.0,
                    herido: j.vida < p.vida,
                    enfunda: ahora.enfunda && !p.enfunda,
                    agachado: j.agachado,
                    mov: en_sus_ejes(ahora.pos, p.pos, j.giro.unidades()[1]),
                    giro: j.giro.spin[1],
                };
                // `Player_SetStanding` y `Player_SetCrouching`: con los máximos de los ejes de lado (1),
                // de andar (0) y de guiñada (2).
                let factores =
                    [1, 0, 2].map(|k: usize| 0x1000_0000 / j.ejes[k].max.saturating_add(1).max(1));
                c.animacion
                    .paso(&gesto, factores, &tablas.body_anims, anims);
            }
            if ahora.arma != p.arma {
                c.brazo = Brazo::default();
            }
            let granada = matches!(ahora.arma, Some(tipo::GRANADA | tipo::GRANADA_ALEMANA));
            if granada {
                c.brazo.paso(
                    j.armas.carga,
                    [p.mantiene, ahora.mantiene],
                    [p.lanza, ahora.lanza],
                );
            }
            let Some(def) = bsd.obj_def(self.modelos[k % 2]) else {
                continue;
            };
            c.posar(bsd, def, anims, j.giro.rot[0], granada);
            c.arma = ahora
                .arma
                .and_then(|t| tablas.body_weapons.get(usize::from(t)))
                .and_then(|w| {
                    let mesh = *self.armas.entry(w.model).or_insert_with(|| {
                        let data = render::escena::objdef_mesh(bsd.obj_def(w.model)?)?;
                        Some(gpu.create_mesh(&data))
                    });
                    Some((mesh?, w.joint, w.offset))
                });
        }
    }

    /// Antes de dibujar: la malla de cada uno a `alpha` del paso anterior al actual.
    pub fn posar(&mut self, gpu: &mut Gpu, bsd: &Bsd, alpha: f32) {
        if self.modelos.is_empty() {
            return;
        }
        for (k, c) in self.cuerpos.iter_mut().enumerate() {
            let Some(data) = bsd
                .obj_def(self.modelos[k % 2])
                .and_then(|def| c.posado.posar(bsd, def, alpha))
            else {
                continue;
            };
            match c.mesh {
                Some(m) => gpu.update_mesh(m, &data),
                None => c.mesh = Some(gpu.create_mesh(&data)),
            }
        }
    }

    pub fn meshes(&self) -> impl Iterator<Item = MeshId> + '_ {
        self.enemigo
            .into_iter()
            .chain(self.cuerpos.iter().filter_map(|c| c.mesh))
            .chain(self.armas.values().flatten().copied())
    }

    /// Los cuerpos que ve el jugador `yo`, todos menos el suyo, con su arma, a `alpha` del paso anterior
    /// al actual.
    pub fn draws(&self, yo: usize, alpha: f32) -> impl Iterator<Item = Draw> + '_ {
        self.cuerpos
            .iter()
            .enumerate()
            .filter(move |&(k, _)| k != yo)
            .flat_map(move |(_, c)| self.dibujos(c, alpha))
            .flatten()
    }

    fn dibujos(&self, c: &Cuerpo, alpha: f32) -> [Option<Draw>; 2] {
        let (Some((pb, gb)), Some((pa, ga))) = (c.ahora, c.antes) else {
            return [None; 2];
        };
        // La guiñada por el camino corto.
        let d = (gb - ga + PI).rem_euclid(TAU) - PI;
        // El del enemigo, muerto, tumbado de espaldas sobre los pies.
        let tumbado = if c.muerto && self.enemigo.is_some() {
            Mat4::from_rotation_x(FRAC_PI_2)
        } else {
            Mat4::IDENTITY
        };
        let model = Mat4::from_translation(pa.lerp(pb, alpha))
            * Mat4::from_rotation_y(ga + d * alpha)
            * tumbado
            * Mat4::from_scale(self.escala);
        let cuerpo = c.mesh.or(self.enemigo).map(|mesh| Draw { mesh, model });
        let arma = c.arma.and_then(|(mesh, junta, v)| {
            let model = model * c.posado.en_junta(junta, v)?;
            Some(Draw { mesh, model })
        });
        [cuerpo, arma]
    }
}

/// `PlayerBody_LocalMotion` (player.c:325): lo que se ha movido de `antes` a `ahora` (16.16) en los ejes
/// del que mira hacia `guinada`: de lado y adelante en unidades enteras, y la vertical tal cual.
fn en_sus_ejes(ahora: [i32; 3], antes: [i32; 3], guinada: i32) -> [i32; 3] {
    let d: [i32; 3] = std::array::from_fn(|k| ahora[k].wrapping_sub(antes[k]));
    let (x, z) = (d[0] >> 16, d[2] >> 16);
    // `RotMatrixY(−guiñada)`.
    let (s, c) = (rsin(-guinada), rcos(-guinada));
    [
        ((c * x + s * z) >> 12) << 16,
        d[1],
        ((-s * x + c * z) >> 12) << 16,
    ]
}

/// `Player_PoseBody` (player.c:3310-3351): las piernas se quedan con la pose de lo que hace (0 a 8); el
/// tronco (9 a 13), a un cuarto del camino hacia el fotograma de la mirada; y los brazos y las manos (14 a
/// 21), los de ese fotograma o, con una granada (`brazo`, el fotograma de lanzar), los de la animación de
/// lanzar.
fn posar_tronco(bsd: &Bsd, def: &ObjDef, q: &mut Postura, cabeceo: i32, brazo: Option<usize>) {
    let n = def
        .anim
        .as_ref()
        .and_then(|a| a.get(ANIM_CABECEO).copied().flatten())
        .and_then(|i| bsd.anims.get(i))
        .map_or(0, |a| i32::from(a.num_frames));
    let k = cuadro_cabeceo(cabeceo, n) as usize;
    let mirada = postura(bsd, def, ANIM_CABECEO, k);
    if let Some(m) = &mirada {
        for j in TRONCO {
            if let (Some(a), Some(&b)) = (q.q.get_mut(j), m.q.get(j)) {
                *a = slerp(*a, b, 1);
            }
        }
    }
    let lanza = brazo.and_then(|f| postura(bsd, def, ANIM_LANZAR, f));
    if let Some(p) = lanza.or(mirada) {
        for j in BRAZOS {
            if let (Some(a), Some(&b)) = (q.q.get_mut(j), p.q.get(j)) {
                *a = b;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El cuerpo de un jugador que se transporta o reinicia aparece en el sitio nuevo; el que anda va de un paso a otro.
    #[test]
    fn el_cuerpo_aparece_sin_camino() {
        use crate::personajes::saltos;
        for salto in saltos::SALTOS {
            let (esc, mut m) = saltos::mundo();
            let mut cs = Cuerpos::default();
            cs.cuerpos.push(Cuerpo::default());
            let situar = |cs: &mut Cuerpos, m: &Mundo| {
                cs.aparecen(m);
                let pos = m.entidad_jugador(0).unwrap().pos;
                cs.cuerpos[0].situar(&m.jugadores[0], pos, true);
            };
            situar(&mut cs, &m);
            let n = saltos::dar(salto, &esc, &mut m, |m| situar(&mut cs, m));
            assert!(n > 0, "{salto:?}");
            assert!(cs.cuerpos[0].antes == cs.cuerpos[0].ahora, "{salto:?}");
            let antes = cs.cuerpos[0].ahora;
            saltos::andar(&esc, &mut m);
            situar(&mut cs, &m);
            let c = &cs.cuerpos[0];
            assert!(c.antes == antes && c.ahora != antes, "{salto:?}");
        }
    }

    const U: i32 = 0x1_0000;

    fn quieto() -> Gesto {
        Gesto {
            en_suelo: true,
            estaba_en_suelo: true,
            ..Gesto::default()
        }
    }

    /// Las ramas de `PlayerBody_Update` con los números de `BANIM_*` (level.h:2249-2279).
    #[test]
    fn la_animacion_segun_lo_que_hace() {
        let g = quieto();
        let mov = |x, z| Gesto {
            mov: [x * U, 0, z * U],
            ..g
        };
        let mal = |g| Gesto { herido: true, ..g };
        let casos = [
            (g, 0x0, 0x9),
            // Dos por paso aún es quieto.
            (mov(2, -2), 0x0, 0x9),
            (mov(0, 10), 0x2, 0xA),
            (mov(3, -10), 0x3, 0xB),
            (mov(-10, 3), 0x4, 0xC),
            (mov(10, 3), 0x5, 0xD),
            // Con los dos iguales gana el lado.
            (mov(10, 10), 0x5, 0xD),
            (Gesto { giro: -2 * U, ..g }, 0x6, 0xE),
            (Gesto { giro: 2 * U, ..g }, 0x7, 0xF),
            (Gesto { enfunda: true, ..g }, 0x8, 0x10),
            (mal(g), 0x16, 0x1B),
            (mal(mov(0, 9)), 0x17, 0x1C),
            (mal(mov(0, -9)), 0x18, 0x1D),
            (mal(mov(-9, 0)), 0x19, 0x1E),
            (mal(mov(9, 0)), 0x1A, 0x1F),
        ];
        for (g, de_pie, agachado) in casos {
            assert_eq!(elegir(&g), de_pie, "{g:?}");
            let g = Gesto {
                agachado: true,
                ..g
            };
            assert_eq!(elegir(&g), agachado, "{g:?}");
        }
        let salta = Gesto {
            en_suelo: false,
            vel_y: -U,
            ..g
        };
        assert_eq!(elegir(&salta), 0x11);
        let cae = Gesto {
            estaba_en_suelo: false,
            ..salta
        };
        assert_eq!(elegir(&cae), 0x12);
        let aterriza = Gesto {
            estaba_en_suelo: false,
            ..g
        };
        assert_eq!(elegir(&aterriza), 0x13);
        for (y, k) in [(-U, 0x14), (0, 0x14), (U, 0x15)] {
            let g = Gesto {
                escalera: true,
                mov: [0, y, 0],
                ..g
            };
            assert_eq!(elegir(&g), k);
        }
    }

    /// `PlayerBody_AnimSpeed`: lo que se mueve por el factor y la escala; nunca menos de 1/4, y 1 si sale
    /// negativa.
    #[test]
    fn la_velocidad_de_la_animacion() {
        let d = BodyAnim2p {
            speed_kind: 3,
            factor: 3,
            speed_scale: 0x400,
            fixed_speed: -1,
            ..BodyAnim2p::default()
        };
        // 0x10 por paso con un máximo de 0x100000: 0x100000 · 0xFF >> 18 = 0x3FC.
        let g = Gesto {
            mov: [0, 0, 0x10 * U],
            ..quieto()
        };
        let f = 0x1000_0000 / (0x10_0000 + 1);
        assert_eq!(f, 0xFF);
        assert_eq!(rapidez(&d, &g, [0, f, 0]), 0x4000);
        let rapida = BodyAnim2p {
            speed_scale: 0x4_0000,
            ..d
        };
        assert_eq!(rapidez(&rapida, &g, [0, f, 0]), 0x3FC * 0x100);
        let atras = BodyAnim2p {
            factor: 6,
            ..rapida
        };
        assert_eq!(rapidez(&atras, &g, [0, f, 0]), U);
        assert_eq!(rapidez(&d, &quieto(), [0, f, 0]), 0);
        let fija = BodyAnim2p {
            fixed_speed: 0x8000,
            ..d
        };
        assert_eq!(rapidez(&fija, &quieto(), [0; 3]), 0x8000);
    }

    /// `k = (n * ((rot.x + 0x2000000) >> 8)) >> 18`, más uno, entre 0 y n − 1.
    #[test]
    fn la_mirada_elige_el_fotograma_del_tronco() {
        for (cabeceo, k) in [(-0x280_0000, 0), (-0x200_0000, 1), (0, 5), (0x200_0000, 8)] {
            assert_eq!(cuadro_cabeceo(cabeceo, 9), k, "{cabeceo:#X}");
        }
        assert_eq!(cuadro_cabeceo(0, 0), 0);
    }

    #[test]
    fn el_paso_se_mide_en_sus_ejes() {
        let a = [100 * U, 0, 100 * U];
        // Mirando a +X (un cuarto de vuelta), moverse a +X es andar adelante.
        assert_eq!(
            en_sus_ejes([110 * U, 3 * U, 100 * U], a, 1024),
            [0, 3 * U, 10 * U]
        );
        assert_eq!(en_sus_ejes([110 * U, 0, 100 * U], a, 0), [10 * U, 0, 0]);
    }

    /// Una animación que se queda en el último fotograma lo hace, y otra vuelve con lo que sobra
    /// (`bodyFrame -= sel->frame << 16`).
    #[test]
    fn la_animacion_acaba_o_vuelve() {
        let defs = [BodyAnim2p {
            fixed_speed: 0x1_8000,
            ..BodyAnim2p::default()
        }];
        let corre = |banderas| {
            let anims = [AnimCuerpo {
                ultimo: 3,
                banderas,
                ..AnimCuerpo::default()
            }];
            let mut a = Animacion::nueva(&anims);
            [0; 5].map(|_| {
                a.paso(&quieto(), [0; 3], &defs, &anims);
                a.visto
            })
        };
        assert_eq!(corre(cuerpo_bit::QUEDA), [1, 3, 3, 3, 3]);
        assert_eq!(corre(0), [1, 2, 1, 2, 1]);
    }

    /// Las tres zonas del cuerpo como en `Player_PoseBody` (player.c:3310-3351), con los dos modelos del
    /// disco: 0 a 8, las de lo que hace; 9 a 13, `Pose_Blend` a un cuarto hacia la animación 24; 14 a 21,
    /// las de la 24 o, con una granada, las de la 0x17. El muerto, tal cual.
    #[test]
    fn el_cuerpo_sigue_la_mirada() {
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let nivel = game::nivel::cargar(&mut disc, "12_1").expect("cargar el nivel");
        let esc = game::escenario::escenario(&nivel);
        let bsd = &nivel.bsd;
        for (k, m) in MODELOS_CUERPO.into_iter().enumerate() {
            let def = bsd.obj_def(m).expect("modelo del cuerpo");
            let anims = &esc.partida.cuerpos[k];
            let de = |anim: usize, f: usize| postura(bsd, def, anim, f).expect("pose").q;
            // La 24 tiene 21 fotogramas: (21 · ((rot.x + 0x2000000) >> 8)) >> 18, más uno.
            for (cabeceo, f) in [(-0x200_0000, 1), (0, 11), (0x200_0000, 20)] {
                for anim in [banim::QUIETO, banim::ANDA, banim::AGACHADO] {
                    for (granada, muerto) in [(false, false), (true, false), (false, true)] {
                        let mut c = Cuerpo {
                            muerto,
                            animacion: Animacion {
                                anim,
                                ..Animacion::default()
                            },
                            brazo: Brazo {
                                cuadro: 0x1E,
                                meta: 0x30,
                            },
                            ..Cuerpo::default()
                        };
                        c.posar(bsd, def, anims, cabeceo, granada);
                        let q = &c.posado.pose_del_paso().expect("pose").q;
                        let base = de(usize::from(anims[usize::from(anim)].pose), 0);
                        assert_eq!((q.len(), base.len()), (22, 22));
                        if muerto {
                            assert_eq!(*q, base);
                            continue;
                        }
                        let mirada = de(24, f);
                        let brazos = if granada {
                            de(0x17, 0x1E)
                        } else {
                            mirada.clone()
                        };
                        let caso = format!("cuerpo {k}, {cabeceo:#X}, {anim:#X}, {granada}");
                        assert_eq!(q[..9], base[..9], "{caso}");
                        for j in 9..14 {
                            assert_eq!(q[j], slerp(base[j], mirada[j], 1), "{caso}: {j}");
                        }
                        assert_ne!(q[9..14], base[9..14], "{caso}");
                        assert_eq!(q[14..], brazos[14..], "{caso}");
                        assert_ne!(brazos[14..], base[14..], "{caso}");
                    }
                }
            }
        }
    }

    #[test]
    fn el_brazo_carga_y_lanza() {
        let mut b = Brazo::default();
        b.paso(0, [false, true], [false; 2]);
        assert_eq!((b.cuadro, b.meta), (2, 0x18));
        for _ in 0..20 {
            b.paso(5, [true, true], [false; 2]);
        }
        assert_eq!((b.cuadro, b.meta), (0x18, 0x18));
        // Corto: salta a 0x1E; largo: sigue desde donde iba.
        let mut corto = b;
        corto.paso(0xB, [true, false], [false, true]);
        assert_eq!((corto.cuadro, corto.meta), (0x20, 0x30));
        b.paso(0xC, [true, false], [false, true]);
        assert_eq!((b.cuadro, b.meta), (0x1A, 0x30));
    }
}
