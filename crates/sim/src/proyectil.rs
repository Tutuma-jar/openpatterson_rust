//! Proyectiles, explosiones y daño (`projectile.c`, `explosion.c`, `obj_collide.c`: Obj_DefaultOnDamage,
//! Obj_Hurt; `enemy.c`: Enemy_OnDamage; `player.c`: Player_OnDamage; `hit_indicator.c`).
//!
//! Lo que sale del arma ([`Disparo`]) se convierte aquí en proyectiles reales que avanzan cada paso y
//! chocan por su recorrido con el escenario y con las piezas de golpe de los blancos (enemigos y otros
//! jugadores). Las granadas y los cohetes estallan; la explosión hace daño a lo que toca mientras le
//! queda fuego.

use serde::{Deserialize, Serialize};

use crate::armas::{Disparo, tipo};
use crate::camara::Vista;
use crate::entidad::Handle;
use crate::escenario::Escenario;
use crate::fijo::{Angulo, Fx, Vec3Fx};
use crate::gte::{girar, punto, rot_yxz};
use crate::jugador::{Jugador, bajo_mira, modo};
use crate::mundo::Mundo;
use crate::rayo::{self, PIEZA_APAGADA, Pieza};
use crate::trig::{isqrt, ratan2, rcos, rsin};

/// Clases de pieza de golpe (`PART_*`).
pub mod parte {
    pub const NORMAL: i32 = 1;
    pub const TRES_CUARTOS: i32 = 2;
    pub const MITAD: i32 = 3;
    pub const CUARTO: i32 = 4;
    pub const GOLPEA: i32 = 5;
    /// Golpeaba y ya no (`PART_SPENT`, `Obj_DisarmParts`).
    pub const GASTADA: i32 = 8;
    pub const DOBLE: i32 = 10;
    pub const CUADRUPLE: i32 = 11;
    pub const FATAL: i32 = 12;
}

/// Vida de las balas y los perdigones, en pasos (`Bullet_Create`, `Pellet_Create`). Pública para las pruebas
/// del oráculo.
pub const VIDA_BALA: u16 = 15;
/// El modelo del cohete (`Rocket_Create`), cuya escala lleva el retroceso de `WEAPON_PULL_BACK`
/// ([`crate::armas::DefArma::escala_disparo`]).
pub const MODELO_COHETE: u32 = 0x9EED_43D5;
/// Vida del cohete y de la granada. Públicas para las pruebas del oráculo.
pub const VIDA_COHETE: u16 = 30;
pub const VIDA_GRANADA: u16 = 150;
/// Espoleta de la granada del jugador (`Player_ThrowGrenade`: 0x5A).
const ESPOLETA: u16 = 0x5A;
/// Gravedad propia de la granada por paso (`Grenade_Create`) y la que le queda tras rebotar
/// (`Projectile_OnCollide`).
const GRAVEDAD_GRANADA: i32 = 0x3_0000;
const GRAVEDAD_REBOTE: i32 = 0xA_0000;
/// La gravedad de `Obj_Move` para lo que no está en el suelo, y su tope.
const GRAVEDAD_OBJETO: i32 = 0x2_0000;
const CAIDA_MAX: i32 = 0x4B_0000;
/// Lo menos que rueda la granada al empezar a rodar (`Projectile_OnCollide`).
const RODAR_MIN: i32 = 0x1E_0000;
/// Daño del perdigón, del cohete y de la granada que da de lleno. Públicas para las pruebas del oráculo.
pub const DANO_PERDIGON: i32 = 0x2_0000;
pub const DANO_COHETE: i32 = 0x1E_0000;
pub const DANO_GRANADA: i32 = 0xA_0000;
/// En la partida a dos (LEVEL2P) la granada que da de lleno quita 0x4000 (`Grenade_Create`,
/// projectile.c:1167) y el cohete 0x40000 (`Rocket_Create`, projectile.c:1259). Públicas para las
/// pruebas del oráculo.
pub const DANO_GRANADA_2P: i32 = 0x4000;
pub const DANO_COHETE_2P: i32 = 0x4_0000;
/// El Garand de la partida quita 0x28000 (`Player_Fire` de LEVEL2P, player.c:2457), no el daño de su
/// arma (en LEVEL es el mismo, player.c:1713, y el del disco). Pública para las pruebas del oráculo.
pub const DANO_GARAND: i32 = 0x2_8000;
/// La explosión: daño por paso de su pieza (`Explosion_Create(…, 0x40000, 5)`), multiplicador del radio y
/// dispersión de cada caso (espoleta, choque con el escenario, choque con un objeto).
const DANO_EXPLOSION: i32 = 0x4_0000;
/// En la partida a dos la pieza de la explosión quita 100 al nacer (`Explosion_Create`,
/// explosion.c:491), baja 0x109555 en cada actualización hasta 0x8000 (`Explosion_Update`,
/// explosion.c:256) y dura hasta que se apaga el fuego (explosion.c:269): crecen 3
/// actualizaciones, se mantienen 5 y se apagan en 22 (con el brillo bajando 3 por actualización; 16
/// si todas bajan 4, que se sortea con el azar de las imágenes, aquí aparte), y en la siguiente se le
/// quita la pieza: daña en el paso en que nace y en sus 30 primeras actualizaciones.
const DANO_EXPLOSION_2P: i32 = 0x64_0000;
const BAJA_EXPLOSION_2P: i32 = 0x10_9555;
const DANO_MIN_EXPLOSION_2P: i32 = 0x8000;
/// Lo acumulado (`hurtAccum`) por encima de lo cual el golpe es fuerte (`PL_HURT_HARD`).
pub(crate) const HERIDA_FUERTE: i32 = 0x5_FFFF;
const FUEGO_2P: u8 = 3 + 5 + 22 + 1;
const RADIO_EXPLOSION: i32 = 5;
const DISPERSION_ESPOLETA: i32 = 0x55;
const DISPERSION_ESCENARIO: i32 = 0x82;
const DISPERSION_OBJETO: i32 = 0x4B;
/// El radio de la pieza de daño de la granada (`PART_HIT5`, en su modelo).
const RADIO_PIEZA_GRANADA: i32 = 50;
/// El radio de la esfera de límites de la granada, con centro en su posición (`Grenade_Create`,
/// projectile.c:1211; `boundLocal` a 0 de `Obj_Create`, objects.c:720-722).
const RADIO_LIMITES_GRANADA: i32 = 0x4C;
/// Actualizaciones de la explosión (`Explosion_Update`) que tarda en quedarse sin pieza de daño: sus
/// imágenes de fuego salen todas a la vez con brillo 0x50000 y crecen 0x140000 por actualización hasta
/// 0x400000 (3 actualizaciones), se mantienen 5 (`holdTime`) y empiezan a apagarse; ya sin ninguna viva,
/// la siguiente actualización le quita la pieza (`numParts = 0`). La primera actualización es la del
/// paso siguiente al de crearla: hace daño en ese paso y en las 8 actualizaciones siguientes, 9 pasos.
const FUEGO: u8 = ((0x40_0000 - 0x5_0000 + 0x14_0000 - 1) / 0x14_0000 + 5 + 1) as u8;
/// Pasos que se ve.
const DURACION_EXPLOSION: u8 = 90;
/// A menos de esto (en planta) de una explosión con fuego, el jugador recibe 1000 de daño
/// (`Player_OnDamage`).
const CERCA_EXPLOSION: i32 = 300;
const DANO_CERCA: i32 = 0x3E8_0000;
/// Empujón al jugador al recibir daño: 8 pasos (`Player_OnDamage`).
pub const PASOS_EMPUJE: u8 = 8;
/// Temblor de la cámara al recibir daño (`Camera_Shake(…, 0x14, 0xA)`).
pub const SACUDIDA: (i16, u8) = (0x14, 0xA);
/// Pasos que se enciende una flecha del indicador de golpes (`HitIndicator_Show`).
pub const PASOS_FLECHA: u8 = 40;
/// Marcas de impacto como mucho (`g_Decals`), y a qué distancia de la anterior no se pone otra.
pub const MARCAS: usize = 100;
const CERCA_MARCA: i32 = 16;

/// `HitIndicator_Show`: la flecha del indicador de golpes (0 delante, 1 detrás, 2 izquierda, 3 derecha) que enciende
/// un golpe del que venía de `pos` desde `previo` a quien mira con los ángulos `rot` (enteros): su movimiento al revés
/// en enteros y 16 bits (`SVECTOR`), girado al revés que la vista (`RotMatrixYXZ` de los ángulos cambiados de signo) y
/// leído de los MAC (`stlvnl`); manda el eje mayor. Ninguna si el eje mayor es 0. La resta va en 16.16 y luego pasa a
/// enteros, `(prevPos − pos) >> 16` (hit_indicator.c:242-244).
pub fn flecha_golpe(rot: [i32; 3], previo: Vec3Fx, pos: Vec3Fx) -> Option<usize> {
    let m = rot_yxz(rot.map(|a| i32::from(a.wrapping_neg() as i16)));
    let (p, q) = ([previo.x, previo.y, previo.z], [pos.x, pos.y, pos.z]);
    let d = girar(
        &m,
        std::array::from_fn(|k| (p[k].0.wrapping_sub(q[k].0) >> 16) as i16),
    );
    let (x, z) = (d[0], d[2]);
    if z.abs() < x.abs() {
        Some(if x < 0 { 2 } else { 3 })
    } else if z < 0 {
        Some(1)
    } else if z > 0 {
        Some(0)
    } else {
        None
    }
}

/// El [`Proyectil::arma`] de las balas de la ametralladora fija que lleva un jugador: no son de
/// ninguna de sus armas (`TYPE_ENEMY_BULLET` con `OBJ_PLAYER_SHOT`).
pub const ARMA_FIJA: u8 = 0xFF;

/// Qué es un proyectil.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Clase {
    Bala,
    Perdigon,
    Cohete,
    Granada,
}

/// Quién disparó un proyectil (`ProjectileCtl.hShooter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tirador {
    /// Un jugador: nunca le hace daño (sus explosiones, sí).
    Jugador(u8),
    /// Un soldado: sus balas no dan a los personajes (`collideMask` sin `OBJ_ENEMY`); su cohete, a
    /// todos salvo a él.
    Enemigo(Handle),
}

/// Un proyectil (`Obj` con `ProjectileCtl`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Proyectil {
    pub clase: Clase,
    pub tirador: Tirador,
    /// El arma ([`tipo`]).
    pub arma: u8,
    pub pos: Vec3Fx,
    /// Donde estaba al empezar el paso (`prevPos`): el trazador va de aquí a `pos`.
    pub previo: Vec3Fx,
    /// Su giro (`Obj.rot`: cabeceo, guiñada y alabeo, 16.16 de 4096 por vuelta) y su rapidez hacia delante
    /// (`Obj.speed`, 16.16): con ellos avanza (`Obj_Move`).
    #[serde(default)]
    pub rot: [i32; 3],
    #[serde(default)]
    pub rapidez: i32,
    /// El eje de avance de su matriz (la tercera columna de `Obj.m`, 4.12, sin la escala del modelo): la que hizo
    /// `Obj_UpdateMatrix` al crearlo o al final del paso anterior.
    #[serde(default)]
    pub eje: [i32; 3],
    /// Lo que avanza por paso en el mundo, 16.16 en dieciseisavos (`Obj_Move`): el de las balas y los cohetes no cambia;
    /// el de la granada es el del último paso.
    pub vel: Vec3Fx,
    /// Pasos que le quedan (`life`).
    pub vida: u16,
    /// Daño, 16.16.
    pub dano: i32,
    /// Pasos sin chocar con el escenario mientras va del ojo a la mira (`noCollide`).
    pub sin_choque: u16,
    /// Pasos hasta estallar (granada; 0, sin espoleta).
    pub espoleta: u16,
    /// Lo que gana `vel.y` por paso (`accelY`, granada).
    pub gravedad: i32,
    /// Rueda por el suelo (`PROJ_ROLLING`).
    pub rodando: bool,
    /// Chocó en el paso anterior (`PROJ_HIT_NOW`): en este no gana su `gravedad`.
    pub choco: bool,
    /// La estela de humo del cohete (`PROJ_SMOKE`); se crea en su primer paso.
    #[serde(default)]
    pub humo: Option<Box<Humo>>,
    /// La bala del soldado retrasada hacia él (`PROJ_FROM_START`): de dónde salió (`startPos`), para que
    /// su trazadora salga de ahí tras su primer paso; y si ya lo ha dado.
    #[serde(default)]
    pub salida: Option<(Vec3Fx, bool)>,
    /// Ya ha contado un acierto del jugador (`OBJ2_HIT_COUNTED`): cuenta uno por proyectil.
    #[serde(default)]
    pub contado: bool,
    /// Rebota en el escenario sin perder velocidad (`PROJ_FUSE | PROJ_RICOCHETS | PROJ_KEEPS_SPEED`):
    /// las balas, los perdigones y el cohete del jugador con el potenciador de rebote (LEVEL2P) o con el
    /// truco de rebote (LEVEL).
    #[serde(default)]
    pub rebota: bool,
    /// Lo que solo tiene la granada.
    #[serde(default)]
    pub granada: EstadoGranada,
    /// Nace en este paso cuando `Obj_UpdateAll` ya ha pasado del final de la lista: no se mueve hasta
    /// el siguiente (ver [`Mundo::disparos`]).
    #[serde(default)]
    pub quieto: bool,
}

/// Lo de una granada que ven y tocan los soldados (`TYPE_GRENADE` en la lista de objetos).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EstadoGranada {
    /// Su entidad: la que encuentran los programas de los personajes (`Obj_FindNearestOfType` con
    /// `TYPE_GRENADE`) y a la que mandan sus peticiones (la orden 63).
    pub entidad: Option<Handle>,
    /// Ya avisó a los personajes de cerca, o ya no avisa (sin `PROJ_ALERTS`).
    pub avisada: bool,
    /// Sus piezas están apagadas (`PART_OFF`): ya no estalla al tocar a nadie, solo por la espoleta.
    pub apagada: bool,
    /// Sin su gravedad propia (sin `PROJ_ACCEL_Y`).
    pub sin_gravedad: bool,
    /// Su velocidad vertical (`Obj.vel.y`, 16.16).
    #[serde(default)]
    pub vel_y: i32,
    /// Está en el suelo (`Obj.onGround`), y su altura (`Obj.floorY`, 16.16).
    #[serde(default)]
    pub en_suelo: bool,
    #[serde(default)]
    pub suelo_y: i32,
    /// Ya no bota (sin `OBJ_BOUNCES`): desde que rueda.
    #[serde(default)]
    pub sin_botar: bool,
    /// Ya no rebota (sin `PROJ_BOUNCES` ni `PROJ_RICOCHETS`): desde que la cogen hasta que la sueltan.
    #[serde(default)]
    pub sin_rebote: bool,
    /// La rapidez al acabar `Projectile_Update` (`prevSpeed`).
    #[serde(default)]
    pub rapidez_previa: i32,
    /// Donde acabó su último `Obj_Move` (`Obj.safePos`).
    #[serde(default)]
    pub segura: Vec3Fx,
    /// La normal de su último choque (`Obj.hitNormal`, 1.15).
    #[serde(default)]
    pub normal: [i16; 3],
    /// Va encima de una caja (`RIDE_ON`): `Obj_Move` no le busca el suelo.
    #[serde(default)]
    pub sobre: bool,
    /// Su último `Obj_Move` dio en una pared, que le deja `vel.z` a 0.
    #[serde(default)]
    pub contra_pared: bool,
    /// El centro de su esfera de límites y de su pieza (`bound`, `parts[0].pos`). En LEVEL, el de cada paso, y a 0 hasta
    /// el primero (`Projectile_Create` no lo pone); en LEVEL2P se arrastra como el de los jugadores.
    #[serde(default)]
    pub limites: crate::objetos::Limites,
    /// Las peticiones de los personajes de este paso (`Obj.request`, `REQ_GRENADE_*`).
    pub peticion: u32,
    /// El personaje que la tiene en la mano (`hAttach`, articulación 0x11).
    pub pegada: Option<Handle>,
    /// El giro con que se dibuja (`ProjectileCtl.spin`, 16.16 de 4096 por vuelta, en el orden YXZ de
    /// `Matrix_FromPosRotScale`), aparte del rumbo con que se mueve.
    #[serde(default)]
    pub giro: [i32; 3],
    /// Lo que gana `giro` por paso (`spinVel`).
    #[serde(default)]
    pub giro_vel: [i32; 3],
}

impl EstadoGranada {
    /// El giro al azar de `Grenade_Create` (y de la que se despide, `REQ_GRENADE_TOSS`): un giro en x
    /// de 0 a 4095 y luego [`Self::sortear_giro_vel`].
    pub(crate) fn sortear_giro(&mut self, rand: &mut crate::rand::Rand) {
        self.giro = [rand.hasta(4096) << 16, 0, 0];
        self.sortear_giro_vel(rand);
    }

    /// `spinVel` al azar: de 200 a 849 por paso en x y de 10 a 39 en y.
    pub(crate) fn sortear_giro_vel(&mut self, rand: &mut crate::rand::Rand) {
        let x = (rand.hasta(650) + 200) << 16;
        let y = (rand.hasta(30) + 10) << 16;
        self.giro_vel = [x, y, 0];
    }

    /// Parada al rodar (`Projectile_Update`): deja de girar, con x a 0 y tumbada.
    fn parar_giro(&mut self) {
        self.giro_vel = [0; 3];
        self.giro[0] = 0;
        self.giro[2] = GIRO_TUMBADA;
    }
}

/// `spin.z` de la granada que rueda (`Projectile_Update`).
const GIRO_TUMBADA: i32 = 0x0400_0000;

impl Proyectil {
    /// Un proyectil recién creado (`Projectile_Create`) en `pos`, con el giro `rot` (en unidades: cabeceo, guiñada y
    /// alabeo), la rapidez `rapidez` (en unidades), el daño y la vida.
    #[allow(clippy::too_many_arguments)]
    pub fn nuevo(
        clase: Clase,
        tirador: Tirador,
        arma: u8,
        pos: Vec3Fx,
        rot: [i32; 3],
        rapidez: i32,
        dano: i32,
        vida: u16,
    ) -> Self {
        let mut p = Self {
            clase,
            tirador,
            arma,
            pos,
            previo: pos,
            rot: [0; 3],
            rapidez: 0,
            eje: [0; 3],
            vel: Vec3Fx::CERO,
            vida,
            dano,
            sin_choque: 0,
            espoleta: 0,
            gravedad: 0,
            rodando: false,
            choco: false,
            humo: None,
            salida: None,
            contado: false,
            rebota: false,
            granada: EstadoGranada::default(),
            quieto: false,
        };
        p.dirigir(rot.map(|r| r << 16), rapidez << 16);
        p
    }

    /// Le pone el giro `rot` y la rapidez `rapidez` (16.16), con su matriz y lo que avanza por paso.
    pub fn dirigir(&mut self, rot: [i32; 3], rapidez: i32) {
        self.rot = rot;
        self.rapidez = rapidez;
        self.eje = direccion(rot[1] >> 16, rot[0] >> 16);
        self.vel = avance(rot, 0, rapidez);
    }

    /// `Grenade_Create` sobre el proyectil que acaba de crear `Projectile_Create`: la rapidez se reparte con el cabeceo
    /// en una vertical y otra hacia delante, y se queda sin cabeceo (su matriz aún lo tiene).
    pub fn hacer_granada(&mut self, rand: &mut crate::rand::Rand) {
        let (vy, h) = crate::gte::lanzamiento(self.rot[0] >> 16, self.rapidez >> 16);
        self.rot = [0, self.rot[1], 0];
        self.rapidez = h << 16;
        self.espoleta = ESPOLETA;
        self.gravedad = GRAVEDAD_GRANADA;
        self.poner_vel_y(vy << 16);
        self.granada.sortear_giro(rand);
    }

    /// `Obj_Move` de la granada (objects.c:1486-1800, con `OBJ2_TRACE_WALLS`): avanza, un rayo desde donde estaba la para
    /// en el escenario y el suelo la recoge. `empujon`, lo que la lleva el potenciador ([`Mundo::empujon`]). Devuelve con
    /// qué choca ([`choque`](crate::objetos::choque)).
    fn mover_con_rayo(&mut self, esc: &Escenario, empujon: Vec3Fx) -> u8 {
        use crate::objetos::choque::PARED;
        let g = &mut self.granada;
        let vieja = self.pos;
        self.previo = vieja;
        let estaba = g.en_suelo;
        if !g.en_suelo {
            g.vel_y = g.vel_y.wrapping_add(GRAVEDAD_OBJETO).min(CAIDA_MAX);
        }
        self.vel = avance(self.rot, g.vel_y, self.rapidez);
        self.pos += self.vel + empujon;
        let mvy = self.vel.y.0 >> 16;
        let mut ret = 0;
        let pared = rayo::mundo(esc, vieja, self.pos);
        g.contra_pared = pared.is_some();
        if let Some(c) = &pared {
            let n = c.normal.map(i32::from);
            if n[1] > 0x800 && mvy < 0 && g.vel_y > 0 {
                g.vel_y = 0;
                self.pos.y = g.segura.y;
            }
            ret |= PARED;
            g.normal = c.normal;
            if g.sin_botar {
                self.pos = Vec3Fx::de_unidades(c.punto);
            } else {
                // Un paso atrás en planta y dos unidades hacia fuera; la altura, la que llevaba.
                let fuera = |n: i32| ((n << 5) + 0x8000) & !0xFFFF;
                self.pos.x = Fx(vieja.x.0.wrapping_add(fuera(n[0])));
                self.pos.z = Fx(vieja.z.0.wrapping_add(fuera(n[2])));
            }
        }
        if !std::mem::take(&mut g.sobre) {
            ret |= self.al_suelo(esc, estaba, pared.is_some(), mvy);
        }
        self.granada.segura = self.pos;
        ret
    }

    /// La parte del suelo de `Obj_Move` (objects.c:1711-1793): `estaba`, si empezó el paso en él; `pared`, si ha dado en
    /// el escenario, y `mvy`, lo que ha bajado en unidades.
    fn al_suelo(&mut self, esc: &Escenario, estaba: bool, pared: bool, mvy: i32) -> u8 {
        use crate::objetos::choque::{PARED, SUELO};
        let g = &mut self.granada;
        let Some(s) = crate::suelo::suelo(esc, self.pos) else {
            // Sin suelo, la de un soldado vuelve atrás (hereda su `OBJ_ACTOR`, projectile.c:982) y la del jugador sigue.
            if matches!(self.tirador, Tirador::Jugador(_)) {
                return 0;
            }
            self.pos = g.segura;
            if !estaba {
                self.pos.y = Fx(g.suelo_y);
            }
            g.en_suelo = true;
            return PARED;
        };
        let d = (self.pos.y.0 >> 16) - s.altura;
        let h = s.altura << 16;
        g.suelo_y = h;
        if g.en_suelo {
            if d >= -0x20 {
                self.pos.y = Fx(h);
            } else {
                g.en_suelo = false;
            }
            return 0;
        }
        if d < 0 && -d > mvy.min(0x30) + 0x10 {
            return 0;
        }
        self.pos.y = Fx(h);
        if !g.sin_botar && mvy.abs() >= 8 {
            if !pared {
                g.normal = s.normal;
            }
            g.vel_y = -g.vel_y.abs();
        } else {
            g.vel_y = 0;
            g.en_suelo = true;
        }
        SUELO
    }

    /// Cambia la velocidad vertical de la granada (`Obj.vel.y`).
    fn poner_vel_y(&mut self, vel_y: i32) {
        self.granada.vel_y = vel_y;
        self.vel = avance(self.rot, vel_y, self.rapidez);
    }
}

/// Lo que mueve `Obj_Move` en un paso (objects.c:1604-1637) con el giro `rot`, la velocidad vertical `vel_y` y la de
/// avance `rapidez` (16.16): en dieciseisavos de unidad de 16 bits, girado con la GTE (`rtv0`) y vuelto a 16.16.
fn avance(rot: [i32; 3], vel_y: i32, rapidez: i32) -> Vec3Fx {
    let m = rot_yxz(rot.map(|r| r >> 16));
    let v = girar(&m, [0, (vel_y >> 12) as i16, (rapidez >> 12) as i16]);
    Vec3Fx::new(Fx(v[0] << 12), Fx(v[1] << 12), Fx(v[2] << 12))
}

/// El rumbo tras rebotar en un plano de normal `n` (1.15) lo que va por el eje `eje` de su matriz (`Projectile_OnCollide`
/// con `PROJ_RICOCHETS`, projectile.c:248-254): el eje en planta más lo que lo refleja, y sus ángulos
/// (`Vec_DirToAngles`: el cabeceo sale siempre 0). Devuelve la guiñada, 16.16.
pub fn rumbo_reflejado(eje: [i32; 3], n: [i16; 3]) -> i32 {
    let sa = [eje[0] as i16, 0, eje[2] as i16];
    let r = rayo::escala(-(punto(n.map(i32::from), sa) >> 17), n);
    let x = sa[0].wrapping_add(r[0]);
    let z = sa[2].wrapping_add(r[2]);
    ratan2(i32::from(x), i32::from(z)) << 16
}

/// Peticiones de los personajes a una granada (`REQ_GRENADE_*`).
pub mod peticion_granada {
    /// La despide sin cogerla.
    pub const DESPEDIR: u32 = 0x1;
    /// Se la pega a la mano.
    pub const COGER: u32 = 0x2;
    /// La devuelve.
    pub const TIRAR: u32 = 0x4;
    /// La suelta.
    pub const SOLTAR: u32 = 0x8;
}

/// Una bocanada de humo (`SmokePuff`): dónde está, su velocidad (16.16) y los pasos que le quedan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Bocanada {
    pub pos: Vec3Fx,
    pub vel: [i32; 3],
    pub vida: i16,
    pub viva: bool,
}

/// Cuántas bocanadas tiene un emisor de humo.
pub const BOCANADAS: usize = 20;

/// La estela del cohete (el `SmokeEmitter` de `Rocket_Create`, con `Smoke_Update`): cada dos pasos,
/// de 3 a 5 bocanadas desde donde está el cohete, hasta 100. Suben frenando en planta y duran de 6 a
/// 13 pasos. Gasta el azar del juego, así que va en la simulación; cuando se le acaban las bocanadas,
/// el cohete se borra.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Humo {
    /// La velocidad de salida (la del cohete al crearlo, un poco hacia arriba), en unidades.
    pub vel: [i32; 3],
    /// Las bocanadas que le quedan por soltar (`remaining`).
    pub quedan: i32,
    /// Pasos que faltan para la tanda siguiente (`emitTimer`).
    pub espera: i16,
    pub bocanadas: [Bocanada; BOCANADAS],
}

/// Los parámetros de un emisor de humo que no cambian (`Smoke_Init`): los de la estela del cohete
/// ([`HUMO_COHETE`]) y los de las fuentes de humo de los guiones ([`HUMO_FUENTE`]). Todos sueltan una
/// bocanada menos por bocanada (`SMOKE_PER_PUFF`), sin aceleración en planta ni freno a lo largo de la
/// velocidad (sin `SMOKE_ACCEL` ni `SMOKE_DRAG`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefHumo {
    /// La dispersión va centrada en el emisor (`SMOKE_CENTERED`).
    pub centrada: bool,
    /// Pasos entre tandas (`emitDelay`, sin parte al azar).
    pub espera: i16,
    /// Bocanadas por tanda: base y parte al azar (`burstCount`, `burstCountRand`).
    pub tanda: (i32, i32),
    /// Lo que se añade al azar a la velocidad de salida en cada eje (`velRand`).
    pub vel_azar: [i32; 3],
    /// La dispersión del punto de salida en cada eje (`spread`).
    pub dispersion: [i32; 3],
    /// Rapidez: base y parte al azar, en unidades (`speed >> 16`, `speedRand >> 16`).
    pub rapidez: (i32, i32),
    /// Vida en pasos: base y parte al azar (`life`, `lifeRand`).
    pub vida: (i32, i32),
    /// La subida (`accelY`), el freno en planta (`drag`) y el tope de la vertical (`maxSpeed`), 16.16.
    pub subida: i32,
    pub freno: i32,
    pub tope: i32,
}

/// `Smoke_Init(…, 2, 100, 1, 0, 3, 3, vel, 0xC, 0x14, 0xC, 5, 5, 5, 5, 0x19, 6, 8, 0, −0x2000, 0,
/// 0x50000, 0x230000, …)` de `Rocket_Create`.
pub const HUMO_COHETE: DefHumo = DefHumo {
    centrada: false,
    espera: 1,
    tanda: (3, 3),
    vel_azar: [0xC, 0x14, 0xC],
    dispersion: [5, 5, 5],
    rapidez: (5, 0x19),
    vida: (6, 8),
    subida: -0x2000,
    freno: 0x5_0000,
    tope: 0x23_0000,
};

/// `Smoke_Init(smoke, 0x42, 0x7FFF, 0, 0, 1, 0, −0x32, −0x64, −0x32, 0x64, 0x14, 0x64, 0xF, 0, 0xF, 0,
/// 0x70000, 0x14, 0, 0, −0x800, 0, 0x18000, 0xF0000, …)` de `SmokeObj_Create(0xF, …)` (debris.c:522-523,
/// con la dispersión de `SmokeSource_Create`, :538): una bocanada por paso, centrada en ±7 en planta, que
/// sube despacio y dura 20 pasos.
pub const HUMO_FUENTE: DefHumo = DefHumo {
    centrada: true,
    espera: 0,
    tanda: (1, 0),
    vel_azar: [0x64, 0x14, 0x64],
    dispersion: [0xF, 0, 0xF],
    rapidez: (0, 7),
    vida: (0x14, 0),
    subida: -0x800,
    freno: 0x1_8000,
    tope: 0xF_0000,
};

/// La velocidad de salida de las bocanadas de una fuente de humo (`vel` de su `Smoke_Init`).
const VEL_FUENTE: [i32; 3] = [-0x32, -0x64, -0x32];

/// `RAND(n)`: solo gasta un número si `n` no es 0.
fn azar(rand: &mut crate::rand::Rand, n: i32) -> i32 {
    if n != 0 { rand.hasta(n) } else { 0 }
}

impl Humo {
    /// La estela del cohete ([`HUMO_COHETE`]): sale con la velocidad del cohete, un poco hacia arriba,
    /// y suelta 100 bocanadas.
    pub fn nuevo(vel: Vec3Fx) -> Self {
        let u = |c: Fx| i32::from((c.0 >> 16) as i16);
        Self {
            vel: [
                u(vel.x),
                i32::from(((vel.y.0 >> 16) - 0x19) as i16),
                u(vel.z),
            ],
            quedan: 100,
            espera: 0,
            bocanadas: [Bocanada::default(); BOCANADAS],
        }
    }

    /// La de una fuente de humo ([`HUMO_FUENTE`]), con 0x7FFF bocanadas, que `SmokeSource_Update` repone
    /// en cada paso.
    pub fn fuente() -> Self {
        Self {
            vel: VEL_FUENTE,
            quedan: 0x7FFF,
            espera: 0,
            bocanadas: [Bocanada::default(); BOCANADAS],
        }
    }

    /// [`Self::paso_con`] de la estela del cohete.
    pub fn paso(&mut self, pos: Vec3Fx, rand: &mut crate::rand::Rand) -> bool {
        self.paso_con(&HUMO_COHETE, pos, rand)
    }

    /// `Smoke_SetPos` y `Smoke_Update` (particles.c:323-571) con los parámetros `d`: mueve las
    /// bocanadas y suelta las nuevas desde `pos`. Devuelve si queda alguna o le quedan por soltar.
    pub fn paso_con(&mut self, d: &DefHumo, pos: Vec3Fx, rand: &mut crate::rand::Rand) -> bool {
        let mut sigue = false;
        for b in &mut self.bocanadas {
            if !b.viva {
                continue;
            }
            sigue = true;
            if b.vida <= 0 {
                b.viva = false;
                continue;
            }
            if b.vida < 0x7D00 {
                b.vida -= 1;
            }
            b.pos += Vec3Fx::new(Fx(b.vel[0]), Fx(b.vel[1]), Fx(b.vel[2]));
            if b.vel[1].wrapping_abs() < d.tope || (b.vel[1] ^ d.subida) < 0 {
                b.vel[1] = b.vel[1].wrapping_add(d.subida);
            }
            for k in [0, 2] {
                let v = &mut b.vel[k];
                *v = if v.wrapping_abs() > d.freno {
                    if *v > 0 { *v - d.freno } else { *v + d.freno }
                } else {
                    0
                };
            }
        }
        if self.quedan <= 0 {
            return sigue;
        }
        if self.espera != 0 {
            self.espera -= 1;
            return true;
        }
        let cuantas = d.tanda.0 + azar(rand, d.tanda.1);
        let mut desde = 0;
        for _ in 0..cuantas {
            let Some(k) = (desde..BOCANADAS).find(|&k| !self.bocanadas[k].viva) else {
                break;
            };
            desde = k + 1;
            // Sin centrar, de 0 a la dispersión; centrada, de −dispersión/2 en adelante.
            let base = |c: Fx, n: i32, rand: &mut crate::rand::Rand| {
                let medio = if d.centrada { n >> 1 } else { 0 };
                Fx(((c.0 >> 16) - medio + azar(rand, n)) << 16)
            };
            let x = base(pos.x, d.dispersion[0], rand);
            let y = base(pos.y, d.dispersion[1], rand);
            let z = base(pos.z, d.dispersion[2], rand);
            let v = [
                self.vel[0] + azar(rand, d.vel_azar[0]),
                self.vel[1] + azar(rand, d.vel_azar[1]),
                self.vel[2] + azar(rand, d.vel_azar[2]),
            ];
            // `VectorNormalS`: la de la tabla de `1/√` de libgte (4095 en un eje), no la división exacta.
            let n = crate::trig::vector_normal(v).0;
            let rapidez = ((d.rapidez.0 + azar(rand, d.rapidez.1)) << 16) >> 12;
            let vida = d.vida.0 + azar(rand, d.vida.1);
            self.bocanadas[k] = Bocanada {
                pos: Vec3Fx::new(x, y, z),
                vel: n.map(|c| c * rapidez),
                vida: vida as i16,
                viva: true,
            };
            self.quedan -= 1;
            self.espera = d.espera;
        }
        true
    }
}

/// Una fuente de humo de los guiones (`SmokeSource_Create`, el efecto 2 de `SpawnEffect`): quieta donde
/// se crea, suelta humo mientras dura el nivel.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FuenteHumo {
    pub pos: Vec3Fx,
    pub humo: Humo,
    /// El paso en que se creó: en ese no se actualiza (entra delante en la lista de objetos,
    /// `ObjList_InsertAfterCamera`).
    pub nacio: u32,
}

impl FuenteHumo {
    /// `SmokeSource_Update`: le repone las bocanadas (`remaining = 0x7FFF`) y `SmokeObj_Update`.
    pub fn paso(&mut self, rand: &mut crate::rand::Rand) {
        self.humo.quedan = 0x7FFF;
        self.humo.paso_con(&HUMO_FUENTE, self.pos, rand);
    }
}

/// Una explosión: su pieza de daño mientras le queda fuego.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Explosion {
    pub pos: Vec3Fx,
    /// Radio de su esfera de límites (`boundRadius = spread · 5`, explosion.c:481), con el que toca
    /// la caja de los objetos (`Prop_OnTouch`), y de lo que se ve (`spread`).
    pub radio: i32,
    pub dispersion: i32,
    /// Radio de su pieza de daño (`parts->radius = spread · radiusMul`, explosion.c:495), con el que
    /// toca las piezas de los blancos y de las granadas: `radiusMul` es 5 en los proyectiles y 7, 3
    /// o 5 en los efectos de los guiones (event.c:124, :157, :166).
    pub radio_pieza: i32,
    /// Alcanza a los jugadores (`OBJ_PLAYER` en `collideMask`, explosion.c:377): todas salvo la
    /// grande de los guiones (efecto 4, event.c:159).
    pub a_jugadores: bool,
    /// Daño por paso a lo que toca, 16.16.
    pub dano: i32,
    /// Actualizaciones que le quedan con su pieza de daño: hace daño mientras no es 0.
    pub fuego: u8,
    /// Actualizaciones hechas (`Explosion_Update`): la primera, en el paso siguiente al que nace.
    pub edad: u8,
    /// El paso en que nació ([`Mundo::paso`]): en ese no se actualiza.
    #[serde(default)]
    pub nacio: u32,
    /// El arma del proyectil que estalló, si era del jugador (`shotWeapon`), y si ya ha contado un
    /// acierto (`OBJ2_HIT_COUNTED`, que hereda de él).
    #[serde(default)]
    pub arma: Option<u8>,
    #[serde(default)]
    pub contado: bool,
    /// El jugador que la causó (`OBJ2_PLAYER1`/`2`, que hereda del proyectil): las bajas que hace
    /// son suyas.
    #[serde(default)]
    pub autor: Option<u8>,
}

impl Explosion {
    /// Le queda su pieza de daño (`numParts` 1): toca y daña lo que alcanza.
    pub fn con_pieza(&self) -> bool {
        self.fuego > 0
    }
}

/// Una explosión que empieza en este paso (`Explosion_Create`), para dibujarla: dónde, su dispersión
/// (que da sus imágenes) y la normal de su choque (`hitNormal`), que orienta sus estelas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Estallido {
    pub pos: Vec3Fx,
    pub dispersion: i32,
    pub normal: [i32; 3],
}

/// `inl_SetHitNormal`: la normal de 0x28 de largo hacia el ángulo `ang` (de 4096 por vuelta).
pub fn normal_hacia(ang: i32) -> [i32; 3] {
    let x = (((crate::trig::rsin(ang) << 16) / 4096) * 0x28) >> 16;
    let z = (((crate::trig::rcos(ang) << 16) / 4096) * 0x28) >> 16;
    [x, 0, z]
}

/// Los restos de un impacto o de una explosión (`Debris_Create`), que solo se ven: los de una explosión
/// (grises, a la escala que se da en 16.16), las esquirlas de un impacto en el escenario (con humo) y
/// los trozos del efecto 3 de los guiones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Restos {
    Explosion { escala: i32 },
    Esquirlas,
    Trozos,
}

/// Una marca de impacto en el escenario (`Decal`): punto y normal (1.15) del triángulo, y sus cuatro
/// esquinas (`Decal_SetQuad`): un cuadrado de 10 a 16 de lado en el plano del triángulo, corrido para
/// que quepa en él. Las esquinas van (−, −), (+, −), (−, +) y (+, +).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Marca {
    pub punto: [i16; 3],
    pub normal: [i16; 3],
    pub esquinas: [[i16; 3]; 4],
}

/// `Decal_FitOn*`: corre el centro `p` de una marca de medio lado `medio` para que no se salga de la
/// caja del triángulo `v` en el plano de los ejes `a` (el «x») y `b` (el «y»); si no cabe, la apoya en
/// el borde menor.
pub fn encajar(medio: i32, p: &mut [i32; 3], v: &[[i16; 3]; 3], a: usize, b: usize) {
    let lim = |k: usize| {
        let c = v.map(|q| i32::from(q[k]));
        (
            c.iter().copied().min().unwrap_or(0),
            c.iter().copied().max().unwrap_or(0),
        )
    };
    let ((x0, x1), (y0, y1)) = (lim(a), lim(b));
    let (mut hx, mut hy) = (medio, medio);
    let (abajo, derecha, izquierda, arriba) = (p[b] + hy, p[a] + hx, p[a] - hx, p[b] - hy);
    let (dx, dy) = ((x1 - x0).abs(), (y1 - y0).abs());
    if dx < hx * 2 {
        hx = dx >> 1;
    }
    if dy < hy * 2 {
        hy = dy >> 1;
    }
    if hy < hx {
        hx = hy;
    } else {
        hy = hx;
    }
    if y1 < abajo {
        if arriba < y0 {
            p[b] = y0 + hy;
        } else {
            p[b] -= abajo - y1;
        }
    } else if arriba < y0 {
        p[b] -= arriba - y0;
    }
    if x1 < derecha {
        if izquierda < x0 {
            p[a] = x0 + hx;
        } else {
            p[a] -= derecha - x1;
        }
    } else if izquierda < x0 {
        p[a] -= izquierda - x0;
    }
    for c in p.iter_mut() {
        *c = i32::from(*c as i16);
    }
}

/// `Decal_SetQuad` con el medio lado `h` (de 5 a 8, al azar: `inl_Rand(4) + 5`): encajada en el
/// triángulo según el eje mayor de la normal, y el cuadrado girado para que su normal sea la del
/// impacto (`RotMatrixYXZ` con el rumbo y el cabeceo de la normal) en el punto encajado. Devuelve
/// también el punto encajado (los `FitOn` lo mueven en su sitio). `gte_stsv` satura las esquinas a 16
/// bits.
pub fn esquinas_marca(
    punto: [i16; 3],
    n: [i16; 3],
    v: &[[i16; 3]; 3],
    h: i32,
) -> ([[i16; 3]; 4], [i16; 3]) {
    let [ax, ay, az] = n.map(|c| i32::from(c).abs());
    let mut p = punto.map(i32::from);
    if ax.max(az) < ay {
        encajar(h, &mut p, v, 0, 2);
    } else if az < ax {
        encajar(h, &mut p, v, 2, 1);
    } else {
        encajar(h, &mut p, v, 0, 1);
    }
    let [nx, ny, nz] = n.map(i32::from);
    let ry = ratan2(nx, nz) + 0x800;
    let plano = crate::trig::raiz0((nx * nx).wrapping_add(nz * nz));
    let rx = ratan2(ny, plano) + 0x1000;
    let m = rot_yxz([rx, ry, 0]);
    let h = h as i16;
    let esquinas = [[-h, -h, 0], [h, -h, 0], [-h, h, 0], [h, h, 0]].map(|c| {
        let g = girar(&m, c);
        std::array::from_fn(|k| (g[k] + p[k]).clamp(-0x8000, 0x7FFF) as i16)
    });
    (esquinas, p.map(|c| c as i16))
}

/// Las marcas de impacto, en anillo: la 101 pisa la más vieja (`Decal_Add`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Marcas {
    pub lista: Vec<Marca>,
    /// La próxima que se pisa cuando ya hay [`MARCAS`].
    pub siguiente: u8,
    pub ultima: Option<[i16; 3]>,
}

impl Marcas {
    /// Pone una marca en `punto` (`Decal_Add`) y devuelve el punto encajado en el triángulo, si la ha
    /// puesto: allí quedan la bala y sus esquirlas, y se compara la siguiente.
    pub fn poner(
        &mut self,
        punto: [i16; 3],
        normal: [i16; 3],
        tri: &[[i16; 3]; 3],
        rand: &mut crate::rand::Rand,
    ) -> Option<[i16; 3]> {
        if let Some(u) = self.ultima {
            let d: [i32; 3] = std::array::from_fn(|k| i32::from(punto[k]) - i32::from(u[k]));
            if d.iter().all(|c| c.abs() < CERCA_MARCA) {
                return None;
            }
        }
        if normal == [0; 3] {
            return None;
        }
        let (esquinas, punto) = esquinas_marca(punto, normal, tri, rand.hasta(4) + 5);
        self.ultima = Some(punto);
        let m = Marca {
            punto,
            normal,
            esquinas,
        };
        if self.lista.len() < MARCAS {
            self.lista.push(m);
        } else {
            self.lista[usize::from(self.siguiente)] = m;
            self.siguiente = ((usize::from(self.siguiente) + 1) % MARCAS) as u8;
        }
        Some(punto)
    }
}

/// El daño que `Player_OnDamage` hace al jugador en `pos` (antes de los potenciadores del que lo causa,
/// [`dano_con_potenciadores`]) con el daño `dano` del golpe, la clase `clase` de la pieza golpeada, el tipo
/// `tipo` del causante y, si es una explosión, su centro y si tiene fuego: a menos de 300 de una explosión
/// con fuego, 1000; en la partida a dos (`partida`, player.c:2073-2083), el daño de la explosión se
/// divide por 2 cada 128 de distancia en planta (`damage >> (Obj_DistXZ >> 7)`, con el desplazamiento
/// del R3000, que solo mira los 5 bits bajos). Con el potenciador de Aquiles (LEVEL2P; `aquiles`, las
/// zonas de la pieza golpeada), 1, salvo en las piezas del talón (zona 0x200) con lo que no es una
/// explosión: el doble, sin la escala de la pieza. Pública para las pruebas del oráculo.
pub fn dano_a_jugador(
    dano: i32,
    clase: i32,
    tipo: i32,
    explosion: Option<(Vec3Fx, bool)>,
    pos: Vec3Fx,
    aquiles: Option<i32>,
    partida: bool,
) -> i32 {
    let mut dano = dano;
    if let Some((centro, vivo)) = explosion {
        if partida {
            let d = crate::jugador::distancia_xz(pos, centro) >> 7;
            dano >>= (d & 31) as u32;
        } else if vivo && distancia_a_explosion(pos, centro) < CERCA_EXPLOSION {
            dano = DANO_CERCA;
        }
    }
    match aquiles {
        Some(zonas) if dano != 0 => {
            if zonas & 0x200 != 0 && tipo != crate::enemigo::tipo::EXPLOSION {
                dano.wrapping_mul(2)
            } else {
                1
            }
        }
        _ => escalar(dano, clase),
    }
}

/// `Obj_Hurt` de LEVEL2P: el daño `dano` con los potenciadores de daño (`POWER_DAMAGE_UP`,
/// `POWER_DAMAGE_DOWN`) de lo de la partida `p` del jugador que lo causa. Pública para las pruebas del
/// oráculo.
pub fn dano_con_potenciadores(p: &crate::partida::DelJugador, dano: i32) -> i32 {
    use crate::partida::Poder;
    let mut d = dano;
    if p.tiene(Poder::MasDano) {
        d = d.wrapping_shl(u32::from(p.mas_dano));
    }
    if p.tiene(Poder::MenosDano) {
        d >>= u32::from(p.menos_dano).min(31);
    }
    d
}

/// El daño según la clase de la pieza golpeada (`inl_ScaleDamage`).
pub fn escalar(dano: i32, clase: i32) -> i32 {
    match clase {
        parte::DOBLE => dano.wrapping_mul(2),
        parte::CUADRUPLE => dano.wrapping_mul(4),
        parte::FATAL => i32::MAX,
        parte::TRES_CUARTOS => (dano >> 1) + (dano >> 2),
        parte::MITAD => dano >> 1,
        parte::CUARTO => dano >> 2,
        _ => dano,
    }
}

/// Dirección (4.12) de una guiñada y un cabeceo (+ arriba) en 4096 por vuelta: la `z` de la matriz
/// del objeto.
pub fn direccion(guinada: i32, cabeceo: i32) -> [i32; 3] {
    let c = rcos(cabeceo);
    [
        (rsin(guinada) * c) >> 12,
        -rsin(cabeceo),
        (rcos(guinada) * c) >> 12,
    ]
}

pub fn unidades(p: Vec3Fx) -> [i32; 3] {
    [p.x.0 >> 16, p.y.0 >> 16, p.z.0 >> 16]
}

fn mas(p: Vec3Fx, d: [i32; 3]) -> Vec3Fx {
    Vec3Fx::new(
        Fx(p.x.0.wrapping_add(d[0])),
        Fx(p.y.0.wrapping_add(d[1])),
        Fx(p.z.0.wrapping_add(d[2])),
    )
}

/// Una granada de soldado (`Grenade_Create`): sale de `pos` con `rapidez` en planta hacia `guinada` y
/// `vel_y` (16.16) en vertical.
pub(crate) fn granada(
    tirador: Tirador,
    pos: Vec3Fx,
    guinada: i32,
    rapidez: i32,
    vel_y: i32,
    rand: &mut crate::rand::Rand,
) -> Proyectil {
    let rot = [0, guinada, 0];
    let arma = tipo::GRANADA_ALEMANA;
    let (clase, dano) = (Clase::Granada, DANO_GRANADA);
    let mut p = Proyectil::nuevo(clase, tirador, arma, pos, rot, rapidez, dano, VIDA_GRANADA);
    p.hacer_granada(rand);
    p.poner_vel_y(vel_y);
    p
}

/// Lo que avanza por paso (16.16) lo que va en la dirección `d` (4.12) a `rapidez` unidades, en dieciseisavos como en
/// `Obj_Move` ([`avance`]). Pública para las pruebas del oráculo.
pub fn velocidad(d: [i32; 3], rapidez: i32) -> Vec3Fx {
    let v = d.map(|c| ((i64::from(c) * i64::from(rapidez << 4)) >> 12 << 12) as i32);
    Vec3Fx::new(Fx(v[0]), Fx(v[1]), Fx(v[2]))
}

/// El punto lejano de la recta del ojo por la mira (`Player_UpdateAim`, player.c:2013-2050): la mira en la pantalla
/// (`cruz`), a la profundidad del zum, pasada al mundo con la vista `v` invertida (las líneas, a 64/25) y de ahí, al
/// doble o a la mitad de lo que dista del ojo según quede lejos o no. `centro_y` es la línea del centro con el
/// retroceso. Pública para las pruebas del oráculo.
pub fn punto_lejano(v: &Vista, ojo: Vec3Fx, cruz: [i32; 2], centro_y: i32, zoom: i32) -> Vec3Fx {
    let mut inv = crate::gte::traspuesta(&v.m);
    for f in &mut inv {
        f[1] = i32::from(((f[1] << 6) / 25) as i16);
    }
    let p = [(cruz[0] - 0x100) << 6, (cruz[1] - centro_y) << 6, zoom << 6];
    let p: [i64; 3] = std::array::from_fn(|k| i64::from((p[k].wrapping_sub(v.t[k]) >> 2) as i16));
    let lejos: [i32; 3] = std::array::from_fn(|f| {
        ((0..3).map(|k| i64::from(inv[f][k]) * p[k]).sum::<i64>() >> 12) as i32
    });
    let lejano = lejos.iter().any(|c| c.abs() > 0x4000);
    let en = |o: Fx, c: i32| {
        Fx(o.0.wrapping_add(if lejano {
            ((c >> 2) << 16).wrapping_sub(o.0 >> 2) << 1
        } else {
            (c << 16).wrapping_sub(o.0) >> 1
        }))
    };
    Vec3Fx::new(
        en(ojo.x, lejos[0]),
        en(ojo.y, lejos[1]),
        en(ojo.z, lejos[2]),
    )
}

/// La guiñada y el cabeceo (en unidades) de la recta del ojo por la mira en los modos que no llaman a
/// `Player_UpdateAim` y con la mira telescópica: la mira
/// en (`crossX`, `crossY`) de la pantalla, a la profundidad del zum, con el centro bajado por el retroceso
/// (recoil >> 16 líneas), desde el eje de la cámara ([`cabeceo_camara`]). La vista invertida tiene la fila de
/// arriba a 5/8 de las otras (`Camera_BuildMatrix`) y la columna a 64/25: las líneas van a 8/5 del zum. Cada
/// eje por su lado: una aproximación de la vista invertida del original.
pub(crate) fn angulos_mira(j: &Jugador, e: &crate::entidad::Entidad) -> (i32, i32) {
    let zoom = j.armas.zoom.max(1);
    // El centro de la pantalla: la línea 0x78, o la 0x3C en la pantalla de la partida a dos.
    let alto = ((j.armas.retroceso >> 16) + 0x78 - j.subida_mira() - j.cruz[1]) * 8 / 5;
    (
        e.rot[1].unidades() + ratan2(j.cruz[0] - 0x100, zoom),
        cabeceo_camara(j.cabeceo) + ratan2(alto, zoom),
    )
}

/// El cabeceo del eje de la cámara del jugador con su cabeceo `cabeceo`: mira a `lookGoal`, 200 por delante
/// (`lookOff.z`) y a la altura `−(200 · rsin / rcos) + lookHeight` (`Player_AimCamera`), con `lookHeight` 2 por
/// debajo del ojo (−238 y −240: `Camera_Init`, y `Player_Update` los mueve juntos). Sin el suavizado con que
/// `lookOff` va a `lookGoal` (`Camera_Update`).
fn cabeceo_camara(cabeceo: Angulo) -> i32 {
    ratan2(-altura_mira_camara(cabeceo), 200)
}

/// La altura del punto al que mira la cámara sobre el ojo con el cabeceo `cabeceo` (`Player_AimCamera`:
/// `−(d · rsin / rcos) + lookHeight` con `d` 200 y `lookHeight` 2 por debajo del ojo), en unidades. Pública
/// para las pruebas del oráculo.
pub fn altura_mira_camara(cabeceo: Angulo) -> i32 {
    let a = cabeceo.unidades();
    -(200 * rsin(a)) / rcos(a) + 2
}

/// La vista de un jugador al empezar el paso, lo que ve la cámara, y el giro que tenía su cuerpo
/// ([`Mundo::apuntar_jugadores`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct VistaJugador {
    pub pos: Vec3Fx,
    pub guinada: Angulo,
    pub cabeceo: Angulo,
    /// La altura del ojo, con el temblor.
    pub ojo: i32,
    /// El zum, que `Player_Update` mueve después de apuntar (player.c:760).
    pub zoom: i32,
    pub giro: crate::giro::Giro,
}

impl VistaJugador {
    pub fn new(j: &Jugador, e: &crate::entidad::Entidad) -> Self {
        Self {
            pos: e.pos,
            guinada: e.rot[1],
            cabeceo: j.cabeceo,
            ojo: j.ojo + i32::from(j.temblor),
            zoom: j.armas.zoom,
            giro: j.giro,
        }
    }

    /// La matriz de la vista en primera persona (`Camera_UpdateLookAt`, `Camera_Follow` y `Camera_BuildMatrix`): la
    /// mirada, 200 por delante y a la altura que da el cabeceo, y el punto de al lado, a 200, a la del ojo.
    pub fn camara(&self) -> Vista {
        let m = rot_yxz([0, self.guinada.unidades(), 0]);
        let ojo = unidades(mas(self.pos, [0, self.ojo << 16, 0]));
        let en = |v: [i16; 3], alto: i32| {
            let r = girar(&m, v);
            [ojo[0] + r[0], ojo[1] + alto, ojo[2] + r[2]]
        };
        crate::camara::matriz_vista(
            ojo,
            en([0, 0, 200], altura_mira_camara(self.cabeceo)),
            en([200, 0, 0], 0),
        )
    }
}

/// La pose con que está el arma del jugador en los puntos de `RenderObj_JointToWorld`: la última que se dibujó o, si
/// aún no se ha dibujado, la de ahora.
fn pose_dibujada(j: &Jugador) -> (i16, i16) {
    let p = &j.armas.anim.pose;
    if j.giro.pose.0 < 0 {
        (p.anim, p.fotograma)
    } else {
        j.giro.pose
    }
}

/// `Obj_JointPos` del jugador con el punto de su arma en la pose `pose` (`puntos`: por animación y fotograma, en el
/// espacio del modelo): en el mundo con la matriz de su cuerpo (`m` y `pos`) y a la altura del ojo.
fn punto_arma(
    puntos: &[Vec<[i16; 3]>],
    pose: (i16, i16),
    m: &crate::gte::Matriz,
    pos: Vec3Fx,
    ojo: i32,
) -> Option<[i32; 3]> {
    let f = puntos.get(usize::try_from(pose.0).ok()?)?;
    let g = girar(m, f.get(usize::try_from(pose.1).ok()?).copied()?);
    let u = unidades(pos);
    Some([u[0] + g[0], u[1] + g[1] + ojo, u[2] + g[2]].map(|c| i32::from(c as i16)))
}

/// Lo que el punto lejano de la mira se aparta del ojo en un eje (16.16), con `c` el de la dirección (4.12)
/// (`Player_UpdateAim`): la mira a la profundidad `zoom · 64` de la vista, pasada al mundo con la vista
/// invertida (sus filas van al doble: `Camera_BuildMatrix`) y a la cuarta parte, es el ojo más `zoom · 32`
/// por la dirección (`far`), y el punto lejano es el de en medio (`aim`): `zoom · 16`. En 32 bits, como el
/// original.
fn lejos_mira(c: i32, zoom: i32) -> i32 {
    ((i64::from(c) * i64::from(zoom) * 16) << 4) as i32
}

/// `inl_DistVec`: el eje mayor más un cuarto de los otros dos.
/// Si el disparo del jugador en el modo de control `modo` va hacia la mira (`alt` de `Player_Fire`:
/// los modos de mira libre 0, 1, 7 y 8) y no por el eje del arma. Pública para las pruebas del oráculo.
pub fn a_la_mira(modo: u8) -> bool {
    matches!(
        modo,
        modo::APUNTAR_TIRO | modo::APUNTAR_AUTOMATICA | modo::TIRO | modo::AUTOMATICA
    )
}

/// El retroceso de `WEAPON_PULL_BACK` (`Projectile_Create`): el proyectil en `pos` vuelve tres cuartos
/// de lo que dista en planta del `cuerpo` del que dispara ([`distancia_aprox`]) por la columna de su
/// eje en su matriz (`eje`, [`direccion`] de su giro), que lleva la escala de su modelo (`escala`,
/// 16.16: `Obj_UpdateMatrix` la aplica con `ScaleMatrix`; la del cohete es 1,8). Pública para las
/// pruebas del oráculo.
pub fn retrasar(pos: Vec3Fx, eje: [i32; 3], escala: i32, cuerpo: Vec3Fx) -> Vec3Fx {
    let (a, b) = (unidades(pos), unidades(cuerpo));
    let mut dist = distancia_aprox([a[0] - b[0], 0, a[2] - b[2]]);
    dist -= dist >> 2;
    let n = escalado(eje, escala);
    mas(pos, n.map(|c| ((-c * dist) >> 12) << 16))
}

/// Una columna de la matriz de un objeto con la escala (16.16) de su modelo (`Obj_UpdateMatrix`: `scale >> 4` y
/// `ScaleMatrix`, objects.c:270-271).
fn escalado(eje: [i32; 3], escala: i32) -> [i32; 3] {
    eje.map(|c| (c * (escala >> 4)) >> 12)
}

pub fn distancia_aprox(v: [i32; 3]) -> i32 {
    let mut a = v.map(i32::wrapping_abs);
    a.sort_unstable();
    a[2] + ((a[0] + a[1]) >> 2)
}

/// Un objeto que la mira del jugador ve (`Player_UpdateAim`): el centro y el radio de su esfera de
/// límites (`bound`, `boundRadius`), su posición (`pos`, 16.16), su caja si es un objeto del escenario
/// (`OBJ_PROP` con planos) y si marca la mira cuando es el más cercano: los soldados y los perros
/// (`OBJ_ENEMY | OBJ_DOG`) en LEVEL y el otro jugador (`OBJ_PLAYER`) en LEVEL2P.
#[derive(Debug, Clone)]
pub struct Candidato<'a> {
    pub centro: [i16; 3],
    pub radio: i32,
    pub pos: Vec3Fx,
    pub caja: Option<std::borrow::Cow<'a, crate::objetos::Caja>>,
    pub marca: bool,
}

/// La esfera de límites de un jugador al empezar el paso, para la mira de los demás
/// ([`Mundo::esferas_jugadores`]): el centro y el radio (`bound`, `boundRadius`) y la posición.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EsferaJugador {
    pub centro: [i16; 3],
    pub radio: i32,
    pub pos: Vec3Fx,
}

/// Si la mira ve los objetos del escenario de tipo `tipo`: los que no llevan `OBJ2_NO_AIM`, que son
/// `TYPE_PROP` (0x1770, prop.c:197-199), `TYPE_SOLID_PROP` (0x1776, prop.c:577-579), `TYPE_BOX` y
/// `TYPE_BOX2` (0x1777 y 0x177A, `BoxProp_Create`, prop.c:681-692). Lo llevan, entre otros, el V2
/// (0x1774, v2.c:570), los rompibles (0x1778, prop.c:189), las cajas fantasma (0x1779, prop.c:685) y
/// las ametralladoras fijas (prop.c:450).
pub fn se_apunta(tipo: i32) -> bool {
    matches!(tipo, 0x1770 | 0x1776 | 0x1777 | 0x177A)
}

/// El bucle de los objetos de `Player_UpdateAim` (player.c:2066-2125) con el ojo `ojo` (16.16) y el
/// blanco `blanco` del escenario (`tgt`, en unidades), recorriendo los candidatos `cands` en su orden:
///
/// - `d = tgt − (eye >> 16)` en 32 bits; su largo `dlen` es `inl_DistVec(d)` y la dirección, `d` en
///   16 bits hecho unitario (`VectorNormalSS`);
/// - un candidato cuenta si su esfera corta la recta (`Obj_TraceSphere`, también detrás del ojo) y, con
///   caja, si el tramo de `eye >> 16` a `tgt` corta sus planos (`Obj_TraceLine`);
/// - su distancia es `inl_DistVec((eye − pos) >> 16)`; el más cercano por debajo de `dlen` gana, y si
///   marca la mira ([`Candidato::marca`]) y gana a 0x4B0 o más, pone [`bajo_mira::ENEMIGO`] (a 0xABE o
///   más, también [`bajo_mira::LEJOS`]);
/// - si alguno gana, el blanco pasa a `ojo + d2 · best / (inl_DistVec(d2) + 1)` con `d2 = tgt − ojo` en
///   32 bits, y queda en 16 bits (`tgt` es un `SVECTOR`).
///
/// Devuelve el blanco y las marcas.
pub fn mira_cerca(ojo: Vec3Fx, blanco: [i32; 3], cands: &[Candidato<'_>]) -> ([i32; 3], u8) {
    let o = unidades(ojo);
    let d: [i32; 3] = std::array::from_fn(|k| blanco[k].wrapping_sub(o[k]));
    let largo = distancia_aprox(d);
    let dir = crate::trig::vector_normal(d.map(|c| c as i16 as i32))
        .0
        .map(|c| c as i16);
    let desde = o.map(|c| c as i16);
    let hasta = blanco.map(|c| c as i16);
    let (mut mejor, mut marca) = (largo, 0);
    for c in cands {
        if rayo::esfera(ojo, c.centro, c.radio, dir).is_none() {
            continue;
        }
        if let Some(caja) = &c.caja
            && caja.segmento(desde, hasta).is_none()
        {
            continue;
        }
        let e = [
            ojo.x.0.wrapping_sub(c.pos.x.0) >> 16,
            ojo.y.0.wrapping_sub(c.pos.y.0) >> 16,
            ojo.z.0.wrapping_sub(c.pos.z.0) >> 16,
        ];
        let dist = distancia_aprox(e);
        if dist < mejor {
            mejor = dist;
            if dist >= crate::jugador::CERCA_MIRA && c.marca {
                marca |= bajo_mira::ENEMIGO;
                if dist >= crate::jugador::LEJOS_MIRA {
                    marca |= bajo_mira::LEJOS;
                }
            }
        }
    }
    if mejor == largo {
        return (blanco, marca);
    }
    let t = largo.wrapping_add(1);
    let cerca =
        std::array::from_fn(|k| o[k].wrapping_add(d[k].wrapping_mul(mejor) / t) as i16 as i32);
    (cerca, marca)
}

fn largo(v: [i32; 3]) -> i32 {
    isqrt(
        v.iter()
            .map(|&c| (i64::from(c) * i64::from(c)) as u64)
            .sum(),
    ) as i32
}

/// Un vector en unidades hecho unitario en 4.12 (0 si es nulo). Pública para las pruebas del oráculo.
pub fn unitario(v: [i32; 3]) -> [i16; 3] {
    let l = largo(v);
    if l == 0 {
        return [0; 3];
    }
    v.map(|c| ((i64::from(c) << 12) / i64::from(l)) as i16)
}

/// La guiñada y el cabeceo (en unidades) de `desde` hacia `hasta` (`Vec_AnglesTo`).
pub fn angulos_hacia(desde: Vec3Fx, hasta: Vec3Fx) -> (i32, i32) {
    let d = |a: Fx, b: Fx| b.0.wrapping_sub(a.0) >> 16;
    crate::arma_fija::angulos(
        [0; 3],
        [
            d(desde.x, hasta.x),
            d(desde.y, hasta.y),
            d(desde.z, hasta.z),
        ],
    )
}

/// `Obj_DistXZ(self, src)` del jugador en `pos` a la explosión en `centro` (`Player_OnDamage`): con las
/// diferencias en 16.16, como la de los enemigos ([`crate::enemigo::distancia_xz`]).
pub fn distancia_a_explosion(pos: Vec3Fx, centro: Vec3Fx) -> i32 {
    crate::enemigo::distancia_xz(pos, centro)
}

/// Distancia en planta aproximada (`Obj_DistXZ`): |dx| + |dz| − mín/2.
pub fn distancia_xz(a: [i32; 3], b: [i32; 3]) -> i32 {
    let d = |k: usize| b[k].wrapping_sub(a[k]).wrapping_abs();
    let (dx, dz) = (d(0), d(2));
    dx.wrapping_add(dz).wrapping_sub(dx.min(dz) >> 1)
}

/// El modelo de la caja de los recogibles (decomp: MODEL_AMMO_BOX), que suena al recibir un tiro.
const MODELO_CAJA_MUNICION: u32 = 0x6996_0D1C;

/// A quién se le puede dar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quien {
    Jugador(usize),
    Enemigo(Handle),
    /// El cuerpo de un jugador muerto de LEVEL2P: para las balas y los cohetes, que se borran o estallan en él
    /// (`Projectile_OnDamage`), y no recibe daño (`Player_StartDeath` le quita el `onDamage`, level2p/player.c:285).
    Muerto(usize),
}

/// Un blanco con sus piezas ya en el mundo.
#[derive(Debug, Clone)]
pub struct Objetivo {
    pub quien: Quien,
    pub piezas: Vec<Pieza>,
    pub radios: Vec<i32>,
    /// Las del cuerpo visible de un jugador de LEVEL2P (`body.def->parts`), en las que dan las balas y los
    /// cohetes (`Obj_RayParts`, obj_collide.c:826-835); los golpes de otra pieza (los culatazos, las granadas y las
    /// explosiones) dan en las del arma. `None`, las balas dan también en `piezas`.
    pub cuerpo: Option<Vec<Pieza>>,
    /// Su esfera de límites (`bound`, `boundRadius`), que tiene que tocar la de una explosión antes
    /// que sus piezas (`Obj_BoundsTouch`, objects.c:1142); `None` en los blancos, que no la miran.
    pub limites: Option<([i16; 3], i32)>,
}

impl Objetivo {
    /// Las piezas en las que da un proyectil de la clase `clase`: las balas y los cohetes van por la recta de
    /// `Obj_RayParts`; la granada toca con la suya las del arma.
    pub fn piezas_para(&self, clase: Clase) -> &[Pieza] {
        match &self.cuerpo {
            Some(c) if clase != Clase::Granada => c,
            _ => &self.piezas,
        }
    }
}

/// Un golpe a un blanco: qué pieza y con qué.
#[derive(Debug, Clone, Copy)]
struct Golpe {
    pieza: usize,
    /// `PART_*` de la pieza golpeada.
    clase: i32,
    dano: i32,
    /// El tipo del causante (`Obj.type`): el que el soldado guarda en `VAR_HURT_BY`.
    tipo: i32,
    /// La pieza que golpea es la de una explosión: su posición y si le queda fuego.
    explosion: Option<(Vec3Fx, bool)>,
    /// El movimiento del causante en este paso (`prevPos`, `pos`) y su dirección (4.12), para el empujón
    /// y el indicador de golpes.
    previo: Vec3Fx,
    pos: Vec3Fx,
    dir: [i32; 3],
    /// De dónde viene el golpe para saber si da por delante o por detrás (`Obj_FacesAlong`): un
    /// disparo, de donde estaba el proyectil (`prevPos`); una pieza, de su centro. Y el centro de la
    /// pieza golpeada.
    origen: [i32; 3],
    centro: [i32; 3],
    /// Golpea una pieza que golpea (`IS_HIT_PART`: la de una explosión o una granada), no un disparo:
    /// da por arriba o por abajo según la altura del causante (`pos`) y no hace nada a una pieza
    /// gastada (`Obj_DefaultOnDamage`).
    con_pieza: bool,
    /// El arma del jugador que disparó el proyectil (`shotWeapon`), para las estadísticas, y si ya
    /// contó un acierto (`OBJ2_HIT_COUNTED`).
    arma: Option<u8>,
    contado: bool,
    /// Es un proyectil de un soldado o un perro (hereda `OBJ_ACTOR`): a otro soldado solo le quita
    /// salud, sin tiro en la cabeza ni casco (`Enemy_OnDamage`).
    de_actor: bool,
    /// Es una bala o un perdigón, que suenan a carne al dar en un soldado (`Projectile_OnTouch`); lo que
    /// estalla, no.
    carne: bool,
    /// Es la pieza de cuerpo a cuerpo de un soldado: al jugador le suena el culatazo en vez del golpe.
    culatazo: bool,
    /// Es una pieza del jugador (el culatazo), no un proyectil: no cuenta como acierto.
    cuerpo: bool,
    /// Da en una pieza del cuerpo visible (`part < 0`: un proyectil; `Obj_DefaultOnDamage`, obj_collide.c:647-654) y no
    /// en una del arma.
    en_cuerpo: bool,
    /// El jugador que lo causa, él o lo que disparó (`OBJ2_PLAYER1`/`2`): las bajas y los
    /// potenciadores de daño son suyos.
    autor: Option<u8>,
}

/// Las piezas del cuerpo visible del jugador `i` en el mundo: con la matriz del cuerpo de este paso (`bodyMtx`) y las
/// articulaciones del último dibujo.
fn piezas_del_cuerpo(esc: &Escenario, i: usize, j: &crate::Jugador) -> Option<Vec<Pieza>> {
    let v = j.partida.visible.as_ref()?;
    let modelo = &esc.partida.modelos[i % 2];
    let centros = v.centros(modelo, j.giro.rot[1] >> 16);
    let pieza = |(p, c): (&crate::cuerpo::ParteCuerpo, Option<[i32; 3]>)| Pieza {
        pos: c.unwrap_or_default(),
        radio_sq: p.radio * p.radio,
        clase: c.map_or(PIEZA_APAGADA, |_| p.clase),
    };
    Some(modelo.partes.iter().zip(centros).map(pieza).collect())
}

impl Mundo {
    /// Los cuerpos de los jugadores muertos de LEVEL2P, que siguen parando las balas: `Player_StartDeath` apaga las
    /// piezas de `obj->parts` (level2p/player.c:307) y no las de `body.def->parts`, que son las que mira `Obj_RayParts`.
    fn cuerpos_muertos(&self, esc: &Escenario) -> Vec<Objetivo> {
        let muertos = self.jugadores.iter().enumerate();
        muertos
            .filter(|(_, j)| j.muerte > 0 && !j.vuelo)
            .filter_map(|(i, j)| {
                let e = self.entidades.get(j.entidad)?;
                Some(Objetivo {
                    quien: Quien::Muerto(i),
                    piezas: Vec::new(),
                    radios: Vec::new(),
                    cuerpo: Some(piezas_del_cuerpo(esc, i, j)?),
                    limites: Some((crate::objetos::limites(j, e), j.armas.radio_limites)),
                })
            })
            .collect()
    }

    /// Los blancos con sus piezas en el mundo: los jugadores vivos (salvo en vuelo) con las del arma
    /// que llevan y los enemigos vivos con las de su fotograma.
    pub fn objetivos(&self, esc: &Escenario) -> Vec<Objetivo> {
        let mut out = Vec::new();
        for (i, j) in self.jugadores.iter().enumerate() {
            if j.vuelo || j.muerte > 0 {
                continue;
            }
            let (Some(e), Some(d)) = (self.entidades.get(j.entidad), j.armas.arma(&esc.armas))
            else {
                continue;
            };
            // `Obj_CalcHitPoints` con la matriz del jugador (`Obj_UpdateMatrix`: el giro de su
            // cuerpo): las piezas a la altura del ojo y las colgadas del arma, con su última pose
            // dibujada (en LEVEL, la de ahora) y también a la altura del ojo.
            let m = j.giro.matriz();
            let pose = if esc.partida.activa {
                pose_dibujada(j)
            } else {
                (j.armas.anim.pose.anim, j.armas.anim.pose.fotograma)
            };
            let centros = usize::try_from(pose.0)
                .ok()
                .and_then(|a| d.centros.get(a))
                .and_then(|f| f.get(usize::try_from(pose.1).ok()?));
            let pos = unidades(e.pos);
            let mut piezas = Vec::new();
            let mut radios = Vec::new();
            for (k, p) in d.partes.iter().enumerate() {
                let ojo = |v: [i16; 3]| [v[0], v[1].wrapping_add(j.ojo as i16), v[2]];
                let local = match p.junta {
                    0xFFFE => Some(ojo(p.offset)),
                    0xFFFF => Some(p.offset),
                    _ => centros.and_then(|c| c.get(k)).map(|&c| ojo(c)),
                };
                let viva = j.armas.piezas.get(k).copied().unwrap_or_default();
                let (c, clase) = match local {
                    Some(l) => (girar(&m, l), viva.clase),
                    None => ([0; 3], PIEZA_APAGADA),
                };
                piezas.push(Pieza {
                    pos: std::array::from_fn(|k| pos[k] + c[k]),
                    radio_sq: viva.radio * viva.radio,
                    clase,
                });
                radios.push(viva.radio);
            }
            out.push(Objetivo {
                quien: Quien::Jugador(i),
                piezas,
                radios,
                cuerpo: piezas_del_cuerpo(esc, i, j),
                limites: Some((crate::objetos::limites(j, e), j.armas.radio_limites)),
            });
        }
        for en in &self.enemigos {
            if en.muerto() {
                continue;
            }
            let (Some(g), Some(e)) = (esc.golpe(en.modelo), self.entidades.get(en.entidad)) else {
                continue;
            };
            let pose = en.anim.pose;
            let Some(centros) = usize::try_from(pose.anim)
                .ok()
                .and_then(|a| g.centros.get(a))
                .and_then(|f| f.get(usize::try_from(pose.fotograma).ok()?))
            else {
                continue;
            };
            let m = rot_yxz(e.rot.map(|r| r.unidades()));
            let pos = unidades(e.pos);
            let mut piezas = Vec::new();
            let mut radios = Vec::new();
            for (k, &c) in centros.iter().enumerate() {
                let [clase, radio, _] =
                    en.c.piezas.get(k).copied().unwrap_or([PIEZA_APAGADA, 0, 0]);
                let w = girar(&m, c);
                piezas.push(Pieza {
                    pos: std::array::from_fn(|k| pos[k] + w[k]),
                    radio_sq: radio * radio,
                    clase,
                });
                radios.push(radio);
            }
            out.push(Objetivo {
                quien: Quien::Enemigo(en.entidad),
                piezas,
                radios,
                cuerpo: None,
                limites: Some((en.centro(), en.c.radio_limites)),
            });
        }
        for (h, e) in self.entidades.iter() {
            let Some(b) = e.blanco else {
                continue;
            };
            if b.muerto {
                continue;
            }
            let (Some(g), Some(a)) = (e.modelo.and_then(|id| esc.golpe(id)), &e.anim) else {
                continue;
            };
            let Some(centros) = g
                .centros
                .get(usize::from(a.numero()))
                .and_then(|f| f.get(usize::from(a.fotograma)))
            else {
                continue;
            };
            let m = rot_yxz(e.rot.map(|r| r.unidades()));
            let pos = unidades(e.pos);
            let piezas = g
                .partes
                .iter()
                .zip(centros)
                .map(|(p, &c)| {
                    let w = girar(&m, c);
                    Pieza {
                        pos: std::array::from_fn(|k| pos[k] + w[k]),
                        radio_sq: p.radio * p.radio,
                        clase: p.clase,
                    }
                })
                .collect();
            out.push(Objetivo {
                quien: Quien::Enemigo(h),
                piezas,
                radios: g.partes.iter().map(|p| p.radio).collect(),
                cuerpo: None,
                limites: None,
            });
        }
        out
    }

    /// `Player_UpdateAim` de cada jugador y el giro de su cuerpo en `Obj_Move`. En los modos de control que miran (tiro
    /// a tiro y automática, apuntando o no):
    ///
    /// - con la mira telescópica, el cuerpo no gira;
    /// - con una animación del arma que suelta la mira (`PL_ANIM_NO_AIM`), sigue a la vista y no se mira nada;
    /// - si no, el blanco es lo primero que corta la recta del ojo por la mira ([`Mundo::mira_objetos`]), el arma gira
    ///   hacia él ([`Giro::mirar`](crate::giro::Giro::mirar)) y el soldado o perro vivo que lo acerca, a 0x4B0 o más,
    ///   frena el giro de la vista, y a 0xABE o más, lo frena más.
    ///
    /// En los demás, el cuerpo copia la vista.
    ///
    /// La recta sale de la vista de la cámara (`cam->ctl->xform`, `player.c:2013-2038`), que la cámara monta
    /// (`Camera_UpdateView`) al pasar por ella, la primera de la lista de objetos: es la vista y el ojo del
    /// jugador al empezar el paso (`vistas`), no los de después de girar. También el arma está donde quedó: con la
    /// matriz del paso anterior y la última pose dibujada. La mira (`crossX/Y`) y la altura del ojo a la que
    /// va el arma sí son las de este paso. Sin vista (muerto, subido a la ametralladora fija), no se mira.
    pub(crate) fn apuntar_jugadores(
        &mut self,
        esc: &Escenario,
        antes: &[Option<EsferaJugador>],
        vistas: &[Option<VistaJugador>],
    ) {
        for i in 0..self.jugadores.len() {
            let j = &mut self.jugadores[i];
            let Some(e) = self.entidades.get(j.entidad) else {
                continue;
            };
            // `Obj_UpdateMatrix`, tras moverse el jugador y antes de los choques.
            j.giro.pos = e.pos;
            let Some(v) = vistas.get(i).copied().flatten() else {
                continue;
            };
            if j.muerte > 0 || j.vuelo {
                continue;
            }
            let vista = [j.cabeceo.0, e.rot[1].0];
            if !crate::jugador::gira_con_la_mira(j.modo_previo) {
                self.jugadores[i].giro.seguir(vista);
                continue;
            }
            let hacia = crate::giro::hacia(j.modo_previo, vista, j.desvio);
            if v.zoom > crate::armas::ZOOM_NORMAL && !j.armas.zoom_suave {
                self.jugadores[i].giro.spin = [0; 2];
            } else if j.sin_mira {
                self.jugadores[i].giro.sin_mira(hacia);
            } else {
                self.apuntar_hacia(esc, i, &v, hacia, antes);
            }
            self.jugadores[i].giro.mover();
        }
    }

    /// La parte de `Player_UpdateAim` que mira, del jugador `i` con la vista `v` al empezar el paso.
    fn apuntar_hacia(
        &mut self,
        esc: &Escenario,
        i: usize,
        v: &VistaJugador,
        hacia: [i32; 2],
        antes: &[Option<EsferaJugador>],
    ) {
        let j = &self.jugadores[i];
        let ojo = mas(v.pos, [0, v.ojo << 16, 0]);
        let vista = v.camara();
        let centro_y = 0x78 - j.subida_mira();
        let retroceso = j.armas.retroceso >> 16;
        let lejos = punto_lejano(&vista, ojo, j.cruz, centro_y + retroceso, v.zoom);
        // En tres tramos, hasta un octavo, la mitad y el final (player.c:2052-2063).
        let hasta = |k: u32| {
            let en = |o: Fx, l: Fx| Fx(o.0.wrapping_add(l.0.wrapping_sub(o.0) >> k));
            Vec3Fx::new(en(ojo.x, lejos.x), en(ojo.y, lejos.y), en(ojo.z, lejos.z))
        };
        let (medio1, medio2) = (hasta(3), hasta(1));
        let blanco = rayo::mundo(esc, ojo, medio1)
            .or_else(|| rayo::mundo(esc, medio1, medio2))
            .or_else(|| rayo::mundo(esc, medio2, lejos))
            .map_or(unidades(lejos).map(|c| i32::from(c as i16)), |c| {
                c.punto.map(i32::from)
            });
        let (blanco, marca) = self.mira_objetos(esc, i, ojo, blanco, antes);
        // `Weapon_GetBarrelPoints`.
        let def = j.armas.arma(&esc.armas);
        let m = v.giro.matriz();
        let punto = |t: &[Vec<[i16; 3]>]| punto_arma(t, pose_dibujada(j), &m, v.giro.pos, j.ojo);
        let arma = def.and_then(|a| Some((punto(&a.cola)?, punto(&a.boca)?)));
        let mira = arma.map(|(cola, boca)| crate::giro::Mira {
            ojo,
            vista: &vista,
            proyeccion: crate::giro::proyeccion(v.zoom, j.mira_2p),
            centro_y,
            cruz: j.cruz,
            blanco,
            cola,
            boca,
            zoom_suave: j.armas.zoom_suave,
        });
        let j = &mut self.jugadores[i];
        j.sobre_enemigo = marca;
        match mira {
            Some(m) => {
                j.giro.mirar(&m, hacia);
            }
            // Sin los puntos del arma no hay eje que girar: el cuerpo sigue a la vista.
            None => {
                j.giro.blanco = Vec3Fx::de_unidades(blanco.map(|c| c as i16));
                j.giro.desde = ojo;
                j.giro.sin_mira(hacia);
            }
        }
    }

    /// Lo que la mira del jugador `yo` encuentra entre el ojo y el punto `blanco` del escenario
    /// (`Player_UpdateAim`, player.c:2074-2125): los candidatos de [`mira_cerca`], que son los objetos
    /// que la mira ve. Van en este orden: los soldados y los perros vivos, los objetos del escenario
    /// que no llevan `OBJ2_NO_AIM` (solo `TYPE_PROP`, `TYPE_SOLID_PROP` y `TYPE_BOX`, con su caja) y
    /// los otros jugadores vivos, que solo hay en dos jugadores (LEVEL2P, donde el otro jugador marca la
    /// mira: level2p/player.c, `Player_UpdateAim`). El original los recorre en el orden de `g_pObjectList` (divergencia
    /// «La mira y el orden de los objetos»). `antes` son las esferas de los jugadores al empezar el paso
    /// ([`Mundo::candidatos_mira`]).
    pub(crate) fn mira_objetos(
        &self,
        esc: &Escenario,
        yo: usize,
        ojo: Vec3Fx,
        blanco: [i32; 3],
        antes: &[Option<EsferaJugador>],
    ) -> ([i32; 3], u8) {
        mira_cerca(ojo, blanco, &self.candidatos_mira(esc, yo, antes))
    }

    /// La esfera de límites de cada jugador ahora (`None` si no tiene entidad), para dársela a
    /// [`Mundo::candidatos_mira`] como la de antes de su paso.
    pub fn esferas_jugadores(&self) -> Vec<Option<EsferaJugador>> {
        self.jugadores
            .iter()
            .map(|j| {
                self.entidades.get(j.entidad).map(|e| EsferaJugador {
                    centro: crate::objetos::limites(j, e),
                    radio: j.armas.radio_limites,
                    pos: e.pos,
                })
            })
            .collect()
    }

    /// Los objetos que mira la mira del jugador `yo` ([`Mundo::mira_objetos`]), en su orden, cada uno con
    /// la esfera que le da el original (`bound`, `boundRadius`).
    pub fn candidatos_mira<'a>(
        &self,
        esc: &'a Escenario,
        yo: usize,
        antes: &[Option<EsferaJugador>],
    ) -> Vec<Candidato<'a>> {
        let mut cands: Vec<Candidato<'a>> = Vec::new();
        for en in &self.enemigos {
            if en.muerto() {
                continue;
            }
            cands.push(Candidato {
                centro: en.centro(),
                radio: en.c.radio_limites,
                pos: en.c.pos,
                caja: None,
                marca: true,
            });
        }
        for ob in &self.objetos {
            let Some(def) = esc.objetos.get(usize::from(ob.def)) else {
                continue;
            };
            if ob.muerto || def.arma_fija.is_some() || !se_apunta(def.tipo) {
                continue;
            }
            let (Some(c), Some(e)) = (
                def.caja.and_then(|c| esc.cajas.get(usize::from(c))),
                self.entidades.get(ob.entidad),
            ) else {
                continue;
            };
            let caja = self.caja_de(esc, c, ob.entidad);
            cands.push(Candidato {
                centro: caja.centro,
                radio: caja.radio,
                pos: e.pos,
                caja: Some(caja),
                marca: false,
            });
        }
        for (k, j) in self.jugadores.iter().enumerate() {
            if k == yo || j.muerte > 0 {
                continue;
            }
            let Some(e) = self.entidades.get(j.entidad) else {
                continue;
            };
            // `boundRadius` del jugador: 200 al crearlo, y lo cambia su programa del arma
            // (`QRY_BOUND_RADIUS`, anim_cmd.c:699-700). `Obj_UpdateAll` actualiza los objetos en el
            // orden de `g_pObjectList`, donde cada jugador entra delante de los anteriores (el 1
            // delante del 0 en LEVEL2P), y `Player_UpdateAim` corre en `Player_Control`, antes de
            // moverse y de `Obj_UpdateAnim` (level2p/player.c:3085-3291 y 1332). Así que el jugador
            // `yo` ve a los de número menor como al empezar el paso, y a los de número mayor, ya
            // movidos y con el programa de su arma corrido.
            let ahora = EsferaJugador {
                centro: crate::objetos::limites(j, e),
                radio: j.armas.radio_limites,
                pos: e.pos,
            };
            let s = if k < yo {
                antes.get(k).copied().flatten().unwrap_or(ahora)
            } else {
                ahora
            };
            cands.push(Candidato {
                centro: s.centro,
                radio: s.radio,
                pos: s.pos,
                caja: None,
                marca: true,
            });
        }
        cands
    }

    /// Los disparos de los jugadores del paso. `Obj_UpdateAll` lee el siguiente de la lista antes de
    /// actualizar cada objeto, y `Projectile_Create` añade el proyectil al final (`ObjList_Append`;
    /// todo lo demás entra tras la cámara). El jugador 0 es el último de los que no son proyectiles
    /// (`CreateCameraAndPlayer`; en LEVEL2P el segundo entra delante de él), así que lo que dispara no se
    /// mueve en ese paso si no hay ningún proyectil en la lista: ni de antes, ni de los soldados de este
    /// paso, ni del otro jugador.
    pub(crate) fn disparos(
        &mut self,
        esc: &Escenario,
        disparos: Vec<(usize, Disparo)>,
        antes: &[Option<EsferaJugador>],
    ) {
        let ultimo = self.proyectiles.is_empty() && disparos.iter().all(|&(i, _)| i == 0);
        for (i, d) in disparos {
            let n = self.proyectiles.len();
            self.disparar_con(esc, i, d, antes);
            if ultimo && i == 0 {
                for p in &mut self.proyectiles[n..] {
                    p.quieto = true;
                }
            }
        }
    }

    /// Crea los proyectiles de lo que sale del arma del jugador `i` (`Player_Fire`,
    /// `Player_ThrowGrenade`, las creadoras de `projectile.c`). En los modos de mira libre las balas van
    /// hacia la mira (`Projectile_AimFromCamera`) desde `aimFrom` (`Player_UpdateAim`): la boca del arma
    /// si la mira queda a 80 o más en planta más allá de ella, y si no (o con el zum suave), el ojo. Con
    /// la mira telescópica salen del ojo hacia la mira; el cohete y la granada, de la boca (la mano)
    /// con el giro del jugador, y lo demás, de la boca por el eje del arma (`Projectile_Aim`). Las armas
    /// con `WEAPON_PULL_BACK` los retroceden tres cuartos de lo que la boca dista del cuerpo.
    #[cfg(test)]
    pub(crate) fn disparar(&mut self, esc: &Escenario, i: usize, d: Disparo) {
        // Con la mira ya puesta donde mira ahora, sin girar.
        let j = &self.jugadores[i];
        let e = self.entidades.get(j.entidad).unwrap();
        let hacia = [j.cabeceo.0, e.rot[1].0];
        let pos = e.pos;
        self.jugadores[i].giro.seguir(hacia);
        self.jugadores[i].giro.pos = pos;
        let j = &self.jugadores[i];
        let v = VistaJugador::new(j, self.entidades.get(j.entidad).unwrap());
        self.apuntar_hacia(esc, i, &v, hacia, &[]);
        self.disparar_con(esc, i, d, &[]);
    }

    /// [`Mundo::disparar`] con las esferas de los jugadores al empezar el paso, para la mira.
    pub(crate) fn disparar_con(
        &mut self,
        esc: &Escenario,
        i: usize,
        d: Disparo,
        antes: &[Option<EsferaJugador>],
    ) {
        let Some(j) = self.jugadores.get(i) else {
            return;
        };
        let Some(e) = self.entidades.get(j.entidad) else {
            return;
        };
        self.estadisticas.disparos += 1;
        let ojo = mas(e.pos, [0, j.ojo << 16, 0]);
        // El giro del cuerpo, el de la granada y el cohete.
        let [cabeceo, guinada] = j.giro.unidades();
        let libre = a_la_mira(j.modo_previo);
        // La recta del ojo por la mira y lo que hay en ella (el escenario, a `zoom · 16`).
        let (guinada_mira, cabeceo_mira) = angulos_mira(j, e);
        let lejos = mas(
            ojo,
            direccion(guinada_mira, cabeceo_mira).map(|c| lejos_mira(c, j.armas.zoom)),
        );
        let mira = rayo::mundo(esc, ojo, lejos).map_or(unidades(lejos), |c| c.punto.map(i32::from));
        // Y el objeto que la mira encuentra antes, que la acerca (`ctl->aim`).
        let (mira, _) = self.mira_objetos(esc, i, ojo, mira, antes);
        // En los modos de mira libre, lo que dejó `Player_UpdateAim`.
        let mira = if libre { unidades(j.giro.blanco) } else { mira };
        // La boca (la mano en las granadas) y la trasera del arma con la última pose dibujada
        // (`Weapon_GetBarrelPoints`: `RenderObj_JointToWorld` con la matriz del cuerpo, ya girado y de antes de los
        // choques, y a la altura del ojo).
        let def = j.armas.arma(&esc.armas);
        let m = j.giro.matriz();
        let al_mundo = |puntos: &[Vec<[i16; 3]>]| {
            punto_arma(puntos, pose_dibujada(j), &m, j.giro.pos, j.ojo)
                .map(|p| Vec3Fx::de_unidades(p.map(|c| c as i16)))
        };
        let boca = def.and_then(|a| al_mundo(&a.boca));
        let trasera = def.and_then(|a| al_mundo(&a.cola));
        let retraso = def
            .filter(|a| a.banderas & crate::armas::banderas::RETRASAR != 0)
            .map(|a| a.escala_disparo);
        let visor = j.armas.zoom > crate::armas::ZOOM_NORMAL && !j.armas.zoom_suave;
        // De dónde sale y hacia dónde va lo que no es granada ni cohete, antes de la dispersión.
        let (desde, guinada_bala, cabeceo_bala) = if libre {
            // `Projectile_AimFromCamera`.
            let (g, c) = angulos_hacia(j.giro.desde, j.giro.blanco);
            (j.giro.desde, g, c)
        } else if visor || boca.is_none() {
            (ojo, guinada_mira, cabeceo_mira)
        } else {
            let (b, t) = (boca.unwrap_or(ojo), trasera.unwrap_or(ojo));
            let (g, c) = angulos_hacia(t, b);
            (b, g, c)
        };
        let lanzado = boca.unwrap_or(ojo);
        let (pos_jugador, suelo) = (j.giro.pos, j.suelo_y);
        let truco_dano = j.truco_dano;
        // Rebotan con el potenciador de rebote (LEVEL2P) o con `CHEAT_RICOCHET` (LEVEL: projectile.c:1230,
        // 1280 y 1318; en la partida los trucos del jugador no lo llevan).
        let rebote = j.partida.tiene(crate::partida::Poder::Rebote)
            || j.truco(crate::grabacion::truco::REBOTE);
        let tirador = Tirador::Jugador(i as u8);
        // `Player_UseWeapon`: la vibración de cada arma; las granadas no vibran.
        let vibracion = match d.tipo {
            tipo::GRANADA | tipo::GRANADA_ALEMANA => None,
            tipo::BAZOOKA | tipo::ESCOPETA => Some(7),
            _ => Some(3),
        };
        let r = &mut self.rand;
        let mut nuevos = Vec::new();
        let bala = |clase, rapidez: i32, dano, pos: Vec3Fx, g: i32, c: i32| {
            let rot = [c, g, 0];
            let mut p =
                Proyectil::nuevo(clase, tirador, d.tipo, pos, rot, rapidez, dano, VIDA_BALA);
            p.rebota = rebote && clase != Clase::Granada;
            p
        };
        // La dirección de cada uno sin la dispersión, para el retroceso de `WEAPON_PULL_BACK`.
        let mut ejes = Vec::new();
        match d.tipo {
            tipo::GRANADA | tipo::GRANADA_ALEMANA => {
                let rapidez = i32::from(d.carga) * 2 + 0x37;
                let dano = if esc.partida.activa {
                    DANO_GRANADA_2P
                } else {
                    DANO_GRANADA
                };
                let mut p = bala(Clase::Granada, rapidez, dano, lanzado, guinada, cabeceo);
                p.vida = VIDA_GRANADA;
                p.hacer_granada(r);
                nuevos.push(p);
                ejes.push(direccion(guinada, cabeceo));
            }
            tipo::ESCOPETA => {
                for _ in 0..6 {
                    let rapidez = r.hasta(400) + 350;
                    let dc = ((r.rand() & 0x3FFF) as i32 - 0x2000) >> 7;
                    let dg = ((r.rand() & 0x3FFF) as i32 - 0x2000) >> 7;
                    let _giro = r.rand();
                    nuevos.push(bala(
                        Clase::Perdigon,
                        rapidez,
                        DANO_PERDIGON,
                        desde,
                        guinada_bala + dg,
                        cabeceo_bala + dc,
                    ));
                    ejes.push(direccion(guinada_bala, cabeceo_bala));
                }
            }
            tipo::BAZOOKA => {
                let pos = if visor { ojo } else { lanzado };
                let (g, c) = if visor {
                    (guinada_mira, cabeceo_mira)
                } else {
                    (guinada, cabeceo)
                };
                let dano = if esc.partida.activa {
                    DANO_COHETE_2P
                } else {
                    DANO_COHETE
                };
                let mut p = bala(Clase::Cohete, 200, dano, pos, g, c);
                p.vida = VIDA_COHETE;
                nuevos.push(p);
                ejes.push(direccion(g, c));
            }
            _ => {
                let rapidez = (r.rand() % 70) as i32 + 0x258;
                let (mut g, mut c) = (guinada_bala, cabeceo_bala);
                let (clase, bits) = match d.tipo {
                    tipo::SUBFUSIL | tipo::THOMPSON | tipo::BAR => (Clase::Perdigon, 11),
                    _ => (Clase::Bala, 0),
                };
                if bits != 0 {
                    let mut off = || ((r.rand() & ((2 << bits) - 1)) as i32 - (1 << bits)) >> 7;
                    c += off();
                    g += off();
                    let _giro = off();
                }
                // En la partida el Garand lleva 0x28000 (player.c:2457); en LEVEL es el daño de su
                // arma, que en el disco ya es ese.
                let dano = if esc.partida.activa && d.tipo == tipo::GARAND {
                    DANO_GARAND
                } else {
                    d.dano
                };
                nuevos.push(bala(clase, rapidez, dano, desde, g, c));
                ejes.push(direccion(guinada_bala, cabeceo_bala));
            }
        }
        // Hasta la mira no choca con el escenario (`noCollide`, desde donde sale).
        let raiz = |p: Vec3Fx| [p.x.0, p.y.0, p.z.0];
        let hasta = distancia_xz(raiz(desde), mira.map(|c| c << 16));
        if let (Some(n), Some(j)) = (vibracion, self.jugadores.get_mut(i)) {
            j.vibrar(false, 0x64, n, 0);
        }
        let esferas = nuevos.iter().any(|p| p.clase == Clase::Granada).then(|| {
            let otros = self.objetivos(esc);
            let otros = otros.iter().filter(|o| o.quien != Quien::Jugador(i));
            let cajas = self.cajas_vivas(esc);
            let cajas = cajas.iter().filter(|c| c.objeto.is_some());
            let mut v: Vec<_> = otros.filter_map(|o| o.limites).collect();
            v.extend(cajas.map(|c| (c.centro, c.radio)));
            v
        });
        for (mut p, eje) in nuevos.into_iter().zip(ejes) {
            // `Projectile_Create`: con el truco del daño, el del proyectil por cuatro, y con
            // `WEAPON_PULL_BACK`, hacia atrás por su eje ([`retrasar`]).
            if truco_dano {
                p.dano = p.dano.wrapping_mul(4);
            }
            if let Some(escala) = retraso {
                p.pos = retrasar(p.pos, eje, escala, pos_jugador);
                p.previo = p.pos;
            }
            if libre && p.clase != Clase::Granada && p.clase != Clase::Cohete {
                // `Projectile_AimFromCamera` (projectile.c:870).
                p.sin_choque = (hasta / p.rapidez.max(1) + 1) as u16;
            }
            if p.clase == Clase::Granada
                && boca.is_some()
                && let Some(e) = &esferas
            {
                colocar_granada(esc, e, &mut p, pos_jugador, suelo);
            }
            self.proyectiles.push(p);
        }
        self.sonido_disparo(esc, i, d.tipo);
    }

    /// El sonido del arma al disparar (`Player_Fire`; el de lanzar la granada, `Player_ThrowGrenade`),
    /// más fuerte con el francotirador, el BAR y la escopeta, y la mitad de las veces el de los casquillos.
    fn sonido_disparo(&mut self, esc: &Escenario, i: usize, tipo: u8) {
        let Some(j) = self.jugadores.get(i) else {
            return;
        };
        let Some(e) = self.entidades.get(j.entidad) else {
            return;
        };
        let (h, pos) = (j.entidad, e.pos);
        let Some(d) = j.armas.arma(&esc.armas) else {
            return;
        };
        let s = sonido_de_disparo(d, tipo, h, pos);
        self.sonar(esc, s);
        if casquillo_al_disparar(d, tipo) && self.rand.hasta(100) > 0x32 {
            self.casquillo(pos, 0x1_4000);
        }
    }
}

/// Si el disparo del arma `d` (de tipo `tipo`) puede soltar el ruido de los casquillos (`DelayedSound_Create`,
/// la mitad de las veces): ni la granada, ni el saludo, ni las armas silenciosas. Pública para las pruebas del
/// oráculo.
pub fn casquillo_al_disparar(d: &crate::armas::DefArma, tipo: u8) -> bool {
    let callada = d.banderas & crate::armas::banderas::SILENCIOSA != 0;
    !d.es_granada() && tipo != tipo::SALUDO && !callada
}

/// El sonido del arma `d` (de tipo `tipo`) al disparar desde el objeto `h` en `pos` (lo que hace
/// `Mundo::sonido_disparo`): de su banco o del de su modelo, más fuerte con el francotirador, el BAR, la
/// escopeta y la granada, y callado con las armas silenciosas. Pública para las pruebas del oráculo.
pub fn sonido_de_disparo(
    d: &crate::armas::DefArma,
    tipo: u8,
    h: Handle,
    pos: Vec3Fx,
) -> crate::sonido::Sonido {
    let [muestra, banco] = d.sonido_disparo;
    let granada = d.es_granada();
    let callada = d.banderas & crate::armas::banderas::SILENCIOSA != 0;
    let banco = crate::sonido::banco(i32::from(banco), d.banco);
    let volumen = match tipo {
        _ if granada => 0x2_0000,
        tipo::FRANCOTIRADOR | tipo::BAR | tipo::ESCOPETA => 0x2_0000,
        _ => 0x1_7FFF,
    };
    let banderas = if callada && !granada {
        crate::sonido::voz::CALLADO
    } else {
        0
    };
    crate::sonido::Sonido::new(banco, muestra, Some(h), pos, volumen)
        .tono(0x1_0000, 0x1800)
        .banderas(banderas)
}

impl Mundo {
    /// Un paso de los proyectiles y las explosiones, sin los demás choques: [`Mundo::mover_proyectiles`] y sus toques de
    /// `Obj_CollideAll`.
    pub fn paso_proyectiles(&mut self, esc: &Escenario) {
        self.mover_proyectiles(esc);
        let objetivos = self.objetivos(esc);
        self.tocar_explosiones(esc, &objetivos);
        if esc.partida.activa {
            self.chocar_proyectiles(esc, objetivos);
        } else {
            self.chocar_proyectiles_nivel(esc, objetivos);
        }
    }

    /// La parte de `Obj_UpdateAll` de las explosiones y las granadas: estas avanzan, rebotan y estallan por su espoleta
    /// antes de la pasada de choques. Las balas y los cohetes avanzan al chocar, que hasta entonces nadie los mira:
    /// también su choque con el escenario espera a esa pasada (`OBJ2_HIT_PENDING`, projectile.c:113-121).
    pub(crate) fn mover_proyectiles(&mut self, esc: &Escenario) {
        self.actualizar_explosiones(esc);
        self.entidades_granadas();
        let mut i = 0;
        while i < self.proyectiles.len() {
            // Sin blancos: los toca después.
            if self.proyectiles[i].clase != Clase::Granada || self.paso_proyectil(esc, i, &[]) {
                i += 1;
            } else {
                self.quitar_proyectil(i);
            }
        }
    }

    /// Lo que el potenciador del empujón de su jugador lleva al proyectil `p` en este paso (`Obj_Move` de LEVEL2P,
    /// objects.c:1552-1580: `OBJ2_PLAYER1`/`2`).
    fn empujon(&self, p: &Proyectil) -> Vec3Fx {
        let Tirador::Jugador(k) = p.tirador else {
            return Vec3Fx::default();
        };
        let dir = self
            .jugadores
            .get(usize::from(k))
            .map_or(0, |j| j.partida.empuje);
        crate::partida::empujon(dir)
    }

    /// Las explosiones en `Obj_CollideAll`: la última creada va la primera (`ObjList_InsertAfterCamera`). Las que nacen
    /// aquí entran tras la cámara, ya pasada: tocan desde el paso siguiente.
    pub(crate) fn tocar_explosiones(&mut self, esc: &Escenario, objetivos: &[Objetivo]) {
        for x in (0..self.explosiones.len()).rev() {
            self.paso_explosion(esc, x, objetivos);
        }
    }

    /// Las granadas y después las balas y los cohetes en `Obj_CollideAll` de LEVEL (objects.c:1097-1330), con los
    /// `objetivos` como estaban al empezar la pasada: `Obj_UpdateAll` deja puestas las esferas y las piezas, y los choques
    /// no las mueven. Los que ya no viven no cuentan, y las piezas gastadas quedan gastadas.
    pub(crate) fn chocar_proyectiles_nivel(
        &mut self,
        esc: &Escenario,
        mut objetivos: Vec<Objetivo>,
    ) {
        let quedan = |m: &Self, objetivos: &mut Vec<Objetivo>| {
            let ahora = m.objetivos(esc);
            objetivos.retain_mut(|o| {
                let Some(n) = ahora.iter().find(|n| n.quien == o.quien) else {
                    return false;
                };
                for (a, b) in o.piezas.iter_mut().zip(&n.piezas) {
                    a.clase = b.clase;
                }
                true
            });
        };
        quedan(self, &mut objetivos);
        self.chocar_granadas_nivel(esc, &objetivos);
        quedan(self, &mut objetivos);
        let mut i = 0;
        while i < self.proyectiles.len() {
            if self.proyectiles[i].clase == Clase::Granada
                || self.paso_proyectil(esc, i, &objetivos)
            {
                i += 1;
            } else {
                self.quitar_proyectil(i);
            }
        }
    }

    /// `Obj_CollideAll` de LEVEL2P (level/objects.c:1315-1432) en los mapas de partida, donde solo hay jugadores,
    /// recogibles, explosiones, granadas y balas (sin objetos con caja, soldados ni perros). Va por la lista de
    /// objetos, y cada pareja que toca pone en su sitio las esferas de límites de los dos (`Obj_UpdateBounds`,
    /// :1361-1362), también la de un muerto, a quien `Player_StartDeath` no pone `OBJ2_NO_TOUCH`; las parejas
    /// siguientes ya las ven así. El orden:
    ///
    /// 1. las explosiones y los recogibles, el último creado primero (`ObjList_InsertAfterCamera`), cada uno con el
    ///    segundo jugador y luego con el primero;
    /// 2. los dos jugadores entre sí;
    /// 3. las granadas (`ObjList_Append`) con el segundo jugador y luego con el primero;
    /// 4. las balas, los perdigones y los cohetes, en su orden, con el segundo y luego con el primero.
    ///
    /// Las explosiones que nacen aquí entran tras la cámara, ya pasada: tocan desde el paso siguiente.
    pub(crate) fn choques_partida(&mut self, esc: &Escenario, antes: &[Vec3Fx]) {
        let objetivos = self.objetivos(esc);
        let mut k = self.recogibles.len();
        for x in (0..self.explosiones.len()).rev() {
            while k > 0 && self.recogibles[k - 1].mas_nuevo_que(&self.explosiones[x]) {
                k -= 1;
                self.tocar_recogible(esc, k);
            }
            self.paso_explosion(esc, x, &objetivos);
        }
        for k in (0..k).rev() {
            self.tocar_recogible(esc, k);
        }
        for k in (0..self.jugadores.len()).rev() {
            for i in (0..k).rev() {
                self.tocarse(esc, k, i, &objetivos, antes);
            }
        }
        self.choques(esc, antes);
        self.culatazo_a_objetos(esc, &objetivos);
        self.chocar_proyectiles(esc, objetivos);
    }

    /// La pareja de los jugadores `k` e `i` en `Obj_CollideAll` de LEVEL2P: el de número mayor va antes en la lista
    /// (`CreateCamerasAndPlayers`, level/load_scene.c:450-461). Si se tocan sus esferas, `Player_OnTouch` los separa si
    /// los dos viven, las esferas van a su sitio y, si se tocan sus piezas, cada uno recibe la del otro.
    fn tocarse(
        &mut self,
        esc: &Escenario,
        k: usize,
        i: usize,
        objetivos: &[Objetivo],
        antes: &[Vec3Fx],
    ) {
        let limites = |m: &Self, j: usize| {
            let j = m.jugadores.get(j).filter(|j| !j.vuelo)?;
            let e = m.entidades.get(j.entidad)?;
            Some((crate::objetos::limites(j, e), j.armas.radio_limites))
        };
        let (Some((ck, rk)), Some((ci, ri))) = (limites(self, k), limites(self, i)) else {
            return;
        };
        if !crate::objetos::se_tocan(ck, rk, ci, ri) {
            return;
        }
        if self.jugadores[i].muerte == 0 && self.jugadores[k].muerte == 0 {
            let (pi, pk) = (self.pos_jugador(i), self.pos_jugador(k));
            let (a, b) = self.jugadores.split_at_mut(k);
            crate::objetos::separar(&mut a[i], &mut b[0], pi, pk);
        }
        self.poner_limites(k);
        self.poner_limites(i);
        let de = |q: usize| objetivos.iter().find(|o| o.quien == Quien::Jugador(q));
        if let (Some(ok), Some(oi)) = (de(k), de(i))
            && let Some((pk, pi)) = primera_pareja(ok, oi)
        {
            self.golpe_entre_jugadores(esc, k, pk, i, pi, antes);
            self.golpe_entre_jugadores(esc, i, pi, k, pk, antes);
        }
    }

    /// Las granadas y después las balas y los cohetes en [`Mundo::choques_partida`], con los vivos `objetivos` y los
    /// cuerpos de los muertos.
    fn chocar_proyectiles(&mut self, esc: &Escenario, mut objetivos: Vec<Objetivo>) {
        objetivos.extend(self.cuerpos_muertos(esc));
        for q in (0..self.jugadores.len()).rev() {
            let mut i = 0;
            while i < self.proyectiles.len() {
                if self.proyectiles[i].clase == Clase::Granada
                    && self.tocar_granada(esc, i, q, &objetivos)
                {
                    self.quitar_proyectil(i);
                } else {
                    i += 1;
                }
            }
        }
        let mut i = 0;
        while i < self.proyectiles.len() {
            if self.proyectiles[i].clase == Clase::Granada
                || self.paso_proyectil(esc, i, &objetivos)
            {
                i += 1;
            } else {
                self.quitar_proyectil(i);
            }
        }
    }

    /// La granada `i` con el jugador `q` en LEVEL2P: si se tocan sus esferas de límites (`Obj_BoundsTouch`), las dos van
    /// a su sitio, y si además se tocan sus piezas (`Obj_PartsTouch`), estalla. Devuelve si ha estallado.
    fn tocar_granada(
        &mut self,
        esc: &Escenario,
        i: usize,
        q: usize,
        objetivos: &[Objetivo],
    ) -> bool {
        let p = &self.proyectiles[i];
        if !self.tocar_limites(q, p.granada.limites.centro, RADIO_LIMITES_GRANADA) {
            return false;
        }
        self.limites_granada(i);
        let blanco = objetivos.iter().find(|o| o.quien == Quien::Jugador(q));
        blanco.is_some_and(|o| self.estallar_granada(esc, i, o))
    }

    /// `Obj_UpdateBounds` de la granada `i` al tocarla algo en LEVEL2P: una vez por paso.
    fn limites_granada(&mut self, i: usize) {
        let paso = self.paso;
        let p = &mut self.proyectiles[i];
        if p.granada.limites.paso != paso {
            let centro = crate::objetos::unidades(p.pos);
            p.granada.limites = crate::objetos::Limites { centro, paso };
        }
    }

    /// La granada `i` contra las piezas del blanco `o`, cuya esfera ya toca (`Obj_PartsTouch`, con la suya de radio
    /// [`RADIO_PIEZA_GRANADA`]): le hace su daño y luego estalla (el `onDamage` del blanco y `Grenade_OnDamage`), salvo
    /// con quien la lanzó o con la pieza apagada. Devuelve si ha estallado.
    fn estallar_granada(&mut self, esc: &Escenario, i: usize, o: &Objetivo) -> bool {
        let p = self.proyectiles[i].clone();
        if p.granada.apagada || salta(o.quien, p.tirador, 0, Clase::Granada) {
            return false;
        }
        let c = p.granada.limites.centro.map(i32::from);
        let Some(pieza) = pieza_que_toca(o, c, RADIO_PIEZA_GRANADA) else {
            return false;
        };
        let contado = self.danar(esc, o.quien, golpe(&p, o, pieza));
        self.estallar(esc, p.pos, DISPERSION_OBJETO, false);
        self.heredar(&p);
        if contado && let Some(ex) = self.explosiones.last_mut() {
            ex.contado = true;
        }
        true
    }

    /// Las granadas de los jugadores en `Obj_CollideAll` de LEVEL (objects.c:1097-1160): cada objeto, soldado, perro y
    /// jugador, que van antes en la lista, con ellas en su orden. Las de los soldados no tocan a nadie: no llevan
    /// `OBJ_GRENADE` (solo se lo pone `Player_ThrowGrenade`, player.c:1570), que es lo que buscan las máscaras de los demás.
    fn chocar_granadas_nivel(&mut self, esc: &Escenario, objetivos: &[Objetivo]) {
        let lanzada =
            |p: &Proyectil| p.clase == Clase::Granada && matches!(p.tirador, Tirador::Jugador(_));
        let mut i = 0;
        while i < self.proyectiles.len() {
            if lanzada(&self.proyectiles[i]) && !self.granada_contra_objetos(esc, i) {
                self.quitar_proyectil(i);
            } else {
                i += 1;
            }
        }
        let personas = |o: &&Objetivo| matches!(o.quien, Quien::Enemigo(_));
        let jugadores = |o: &&Objetivo| !matches!(o.quien, Quien::Enemigo(_));
        let orden = objetivos.iter().filter(personas).rev();
        for o in orden.chain(objetivos.iter().filter(jugadores)) {
            let mut i = 0;
            while i < self.proyectiles.len() {
                let p = &self.proyectiles[i];
                let toca = lanzada(p)
                    && o.limites.is_none_or(|(c, r)| {
                        let g = p.granada.limites.centro;
                        crate::objetos::se_tocan(c, r, g, RADIO_LIMITES_GRANADA)
                    });
                if toca && self.estallar_granada(esc, i, o) {
                    self.quitar_proyectil(i);
                } else {
                    i += 1;
                }
            }
        }
    }

    /// Las granadas nuevas tienen su entidad.
    fn entidades_granadas(&mut self) {
        // Cada granada nueva, un objeto que ven los personajes.
        for k in 0..self.proyectiles.len() {
            let p = &self.proyectiles[k];
            if p.clase == Clase::Granada && p.granada.entidad.is_none() {
                let h = self.entidades.crear(crate::entidad::Entidad {
                    pos: p.pos,
                    rot: [Angulo(0); 3],
                    modelo: None,
                    anim: None,
                    blanco: None,
                });
                self.proyectiles[k].granada.entidad = Some(h);
            }
        }
    }

    /// El blanco y la pieza en que da en LEVEL2P la bala `i`, que va de `previo` a `hasta` (`Obj_CollideAll`, objects.c:1374-
    /// 1430): prueba los jugadores desde el último y a cada uno cuya esfera de límites cruza su recta
    /// (`Obj_TraceFromPrev`; si no se ha movido, la de su eje) se la pone en su sitio, también a un muerto y
    /// a quien la dispara, y mira sus piezas. En la primera que da se borra y no sigue: a los demás ya no los toca.
    fn trazar_partida(
        &mut self,
        objetivos: &[Objetivo],
        i: usize,
        hasta: Vec3Fx,
    ) -> Option<(usize, usize)> {
        let p = &self.proyectiles[i];
        let (desde, tirador, arma, clase) = (p.previo, p.tirador, p.arma, p.clase);
        let (dir, max) = recta(desde, hasta, p.eje);
        for q in (0..self.jugadores.len()).rev() {
            let j = &self.jugadores[q];
            if j.partida
                .limites
                .is_none_or(|l| rayo::esfera(desde, l.centro, j.armas.radio_limites, dir).is_none())
            {
                continue;
            }
            self.poner_limites(q);
            let blanco = objetivos.iter().enumerate().find(|(_, o)| {
                matches!(o.quien, Quien::Jugador(i) | Quien::Muerto(i) if i == q)
                    && !salta(o.quien, tirador, arma, clase)
            });
            if let Some((k, o)) = blanco
                && let Some(p) = rayo::piezas(desde, dir, max, o.piezas_para(clase))
            {
                return Some((k, p));
            }
        }
        None
    }

    /// Borra el proyectil `i` y, si es una granada, su entidad.
    fn quitar_proyectil(&mut self, i: usize) -> Proyectil {
        let p = self.proyectiles.remove(i);
        if let Some(h) = p.granada.entidad {
            self.entidades.borrar(h);
        }
        p
    }

    /// El soldado o perro vivo más cercano a `pos` (`Obj_FindNearest` con `OBJ_ENEMY | OBJ_DOG`), sin
    /// los que están a 1000 o más en altura.
    fn personaje_cercano(&self, pos: Vec3Fx) -> Option<usize> {
        let vivos = self
            .enemigos
            .iter()
            .enumerate()
            .filter(|(_, en)| !en.muerto());
        crate::enemigo::el_mas_cercano(pos, vivos.map(|(k, en)| (k, en.c.pos)))
    }

    /// `Grenade_HandleRequests`: lo que le piden a la granada `i` los personajes en este paso, que se
    /// borra después (`Obj_UpdateAll`). Despedirla, soltarla, cogerla o devolverla, siempre del
    /// soldado o perro más cercano; sin ninguno, solo cae.
    fn peticiones_granada(&mut self, esc: &Escenario, i: usize) {
        use peticion_granada as pg;
        let pide = std::mem::take(&mut self.proyectiles[i].granada.peticion);
        if pide == 0 {
            return;
        }
        let pos = self.proyectiles[i].pos;
        let otro = self.personaje_cercano(pos);
        // `PROJ_FUSE | PROJ_EXPLODES | PROJ_RICOCHETS | PROJ_BOUNCES`, y `OBJ_BOUNCES`. Si está en el suelo, sigue en él.
        let suelta = |p: &mut Proyectil| {
            p.rodando = false;
            p.choco = false;
            p.granada.avisada = true;
            p.granada.sin_gravedad = true;
            p.granada.sin_botar = false;
            p.granada.sin_rebote = false;
        };
        // Sale en el aire con el giro del personaje (`obj->rot = other->rot`), su rapidez y su `vel.y`. Su matriz, la de
        // `Projectile_OnCollide`, no cambia hasta el final del paso.
        let lanzar = |p: &mut Proyectil, rot: [i32; 3], rapidez: i32, vel_y: i32| {
            p.rot = rot;
            p.rapidez = rapidez << 16;
            p.poner_vel_y(vel_y);
            p.granada.en_suelo = false;
        };
        if pide & pg::DESPEDIR != 0 {
            let Some(k) = otro else {
                suelta(&mut self.proyectiles[i]);
                return;
            };
            let rot = self.enemigos[k].c.rot;
            // El giro de la granada en el aire: `spin.x`, `spinVel.x` y `spinVel.y`.
            let p = &mut self.proyectiles[i];
            p.granada.sortear_giro(&mut self.rand);
            suelta(p);
            lanzar(p, rot, 0x19, -0x21_0000);
            p.vida = p.vida.wrapping_add(8);
            p.espoleta = p.espoleta.wrapping_add(8);
            return;
        }
        if pide & pg::SOLTAR != 0 {
            let p = &mut self.proyectiles[i];
            p.granada.pegada = None;
            p.granada.en_suelo = false;
            suelta(p);
            return;
        }
        if pide & pg::COGER != 0 {
            let p = &mut self.proyectiles[i];
            let Some(k) = otro else {
                suelta(p);
                return;
            };
            p.granada.pegada = Some(self.enemigos[k].entidad);
            p.granada.giro = [0; 3];
            p.granada.giro_vel = [0; 3];
            p.vida = 0x78;
            p.espoleta = 0x5A;
            p.granada.sin_gravedad = true;
            p.granada.sin_rebote = true;
            return;
        }
        if pide & pg::TIRAR == 0 {
            return;
        }
        let Some(k) = otro else {
            let p = &mut self.proyectiles[i];
            suelta(p);
            p.granada.pegada = None;
            return;
        };
        // Más fuerte cuanto más lejos está el jugador que atiende (`g_pPlayerObj`).
        let en = &self.enemigos[k];
        let rot = en.c.rot;
        let vista = self.vista(esc);
        let jugador = crate::enemigo::blanco(&vista, en.c.pos).map(|b| vista.otros[b].pos);
        let dist = jugador.map_or(0, |j| crate::enemigo::distancia_xz(pos, j));
        let dist = (dist - 0x2BC).max(0);
        let rapidez = dist >> 6;
        let (quiere, vel_y) = if dist > 2000 {
            (rapidez + 0x23, -0x1E_0000)
        } else if dist > 1300 {
            (rapidez + 0x23, -0x19_0000)
        } else {
            (rapidez + 0x1E, -0x19_0000)
        };
        // El giro en el aire: `spinVel.x` y `spinVel.y`.
        let p = &mut self.proyectiles[i];
        p.granada.sortear_giro_vel(&mut self.rand);
        p.granada.pegada = None;
        suelta(p);
        lanzar(p, rot, quiere.min(0x41), vel_y);
        p.vida = 0x78;
        p.espoleta = 0x5A;
    }

    /// El aviso de la granada `i` que rueda (`Projectile_OnCollide` con `PROJ_ALERTS`, una sola vez):
    /// los soldados y perros vivos a menos de 1200 lo notan (`REQ_GRENADE_NEAR`) y al más cercano se
    /// le pide cogerla si es un perro; si es un soldado, tirarse al suelo con tres o más cerca y, si
    /// no, cogerla a menos de 1000. Con una de esas, sus piezas se apagan.
    fn avisar_granada(&mut self, i: usize) {
        use crate::enemigo::req;
        let g = &mut self.proyectiles[i];
        if g.granada.avisada {
            return;
        }
        g.granada.avisada = true;
        let pos = g.pos;
        let mut mejor: Option<(usize, i32)> = None;
        let mut cuenta = 0u8;
        for (k, en) in self.enemigos.iter_mut().enumerate() {
            if en.muerto() {
                continue;
            }
            let d = crate::enemigo::distancia_xz(pos, en.c.pos);
            if d < 1200 {
                cuenta = cuenta.wrapping_add(1);
                en.anim.peticion |= req::GRANADA_CERCA;
                if mejor.is_none_or(|(_, bd)| d < bd) {
                    mejor = Some((k, d));
                }
            }
        }
        let Some((k, d)) = mejor else {
            return;
        };
        let en = &mut self.enemigos[k];
        let pide = if en.tipo() == crate::enemigo::tipo::PERRO {
            req::GRANADA_COGER
        } else if cuenta >= 3 {
            req::GRANADA_TIRARSE
        } else if d < 1000 {
            req::GRANADA_COGER
        } else {
            return;
        };
        en.anim.peticion |= pide;
        self.proyectiles[i].granada.apagada = true;
    }

    /// Un paso del proyectil `i` (`Projectile_Update`, `Obj_Move` y su parte de `Obj_CollideAll`).
    /// Devuelve si sigue.
    fn paso_proyectil(&mut self, esc: &Escenario, i: usize, objetivos: &[Objetivo]) -> bool {
        let p = &mut self.proyectiles[i];
        if std::mem::take(&mut p.quieto) {
            // Aún no se ha movido, pero `Obj_CollideAll` ya lo pasa, con el eje de su matriz y sin largo.
            if p.clase != Clase::Granada {
                let pos = p.pos;
                p.previo = pos;
                let da = if esc.partida.activa {
                    self.trazar_partida(objetivos, i, pos)
                } else {
                    trazar(objetivos, &self.proyectiles[i], pos)
                };
                if let Some((k, pieza)) = da {
                    self.dar(esc, i, &objetivos[k], pieza, pos);
                    return false;
                }
            }
            return true;
        }
        p.salida = match p.salida {
            Some((s, false)) => Some((s, true)),
            _ => None,
        };
        p.vida = p.vida.saturating_sub(1);
        if p.vida == 0 {
            return false;
        }
        p.sin_choque = p.sin_choque.saturating_sub(1);
        if p.clase == Clase::Granada {
            self.peticiones_granada(esc, i);
        }
        let p = &mut self.proyectiles[i];
        if p.espoleta > 0 {
            p.espoleta -= 1;
            if p.espoleta == 0 {
                let p = p.clone();
                self.estallar(esc, p.pos, DISPERSION_ESPOLETA, false);
                self.heredar(&p);
                return false;
            }
        }
        if p.clase == Clase::Granada {
            // En la mano de un personaje, quieta en su articulación 0x11 (`Obj_UpdateAll`); si ya no
            // está, se suelta.
            if let Some(h) = p.granada.pegada {
                match self.enemigos.iter().find(|e| e.entidad == h) {
                    Some(en) => {
                        let q = en.punto_junta(esc, crate::enemigo::MANO_GRANADA);
                        let p = &mut self.proyectiles[i];
                        p.previo = q;
                        p.pos = q;
                        p.rapidez = 0;
                        p.poner_vel_y(0);
                        p.eje = direccion(p.rot[1] >> 16, p.rot[0] >> 16);
                        p.granada.sin_gravedad = true;
                        p.granada.sin_rebote = true;
                        return true;
                    }
                    None => self.proyectiles[i].granada.pegada = None,
                }
            }
            self.mover_granada(esc, i);
            return true;
        }
        // La estela del cohete, al final de `Projectile_Update`: lo borra cuando se acaba.
        if p.clase == Clase::Cohete {
            let vel = p.vel;
            let humo = p.humo.get_or_insert_with(|| Box::new(Humo::nuevo(vel)));
            if !humo.paso(p.pos, &mut self.rand) {
                return false;
            }
        }
        let empujon = self.empujon(&self.proyectiles[i]);
        let p = &mut self.proyectiles[i];
        p.previo = p.pos;
        p.pos += p.vel + empujon;
        let (previo, mut hasta) = (p.previo, p.pos);
        let clase = p.clase;
        // El escenario recorta el tramo; luego, el blanco más cercano en él.
        let pared = if p.sin_choque == 0 {
            rayo::mundo(esc, previo, hasta)
        } else {
            None
        };
        if let Some(c) = pared {
            hasta = Vec3Fx::de_unidades(c.punto);
        }
        // Los objetos del escenario también lo paran (`Obj_CollideAll` con su caja), también mientras
        // va hacia la mira: `noCollide` solo le quita los recogibles y la escena
        // (`Projectile_AimFromCamera`).
        let objeto = self.objeto_en(esc, previo, hasta);
        if let Some((_, punto, _)) = objeto {
            hasta = punto;
        }
        let blanco = if esc.partida.activa {
            self.trazar_partida(objetivos, i, hasta)
        } else {
            trazar(objetivos, &self.proyectiles[i], hasta)
        };
        let p = &self.proyectiles[i];
        // Las `TYPE_BOX` que cruza antes de pararse las toca (`Prop_OnTouch` las daña) y sigue.
        let parada = match blanco {
            Some((k, pieza)) => {
                mas_cercano(previo, hasta, objetivos[k].piezas_para(clase)[pieza].pos)
            }
            None => hasta,
        };
        let del_jugador = matches!(p.tirador, Tirador::Jugador(_));
        let (dano, arma) = (p.dano, arma_de(p));
        for k in self.cajas_cruzadas(esc, previo, parada) {
            let contado = self.proyectiles[i].contado;
            if self.tocar_objeto(esc, k, dano, del_jugador, false, arma, contado) {
                self.proyectiles[i].contado = true;
            }
        }
        if let Some((k, pieza)) = blanco {
            self.dar(esc, i, &objetivos[k], pieza, hasta);
            return false;
        }
        if let Some((o, punto, normal)) = objeto {
            if clase == Clase::Cohete {
                let p = self.proyectiles[i].clone();
                self.estallar(esc, punto, DISPERSION_OBJETO, true);
                self.heredar(&p);
                return false;
            }
            // Todos los objetos con caja que paran una bala tapan la vista (`OBJ2_BLOCKS_SIGHT`):
            // chispazo, un rebote al azar (`Projectile_Sparks`) y esquirlas.
            self.chispazo(esc, punto, normal);
            self.restos.push((punto, Restos::Esquirlas));
            // Los disparos de los enemigos no les hacen daño (`Prop_OnTouch`), pero sí suenan.
            let contado = self.proyectiles[i].contado;
            self.tocar_objeto(esc, o, dano, del_jugador, false, arma, contado);
            return false;
        }
        if let Some(c) = pared {
            if self.proyectiles[i].rebota {
                self.rebotar(esc, i, &c);
                return true;
            }
            if clase == Clase::Cohete {
                let p = self.proyectiles[i].clone();
                self.estallar(
                    esc,
                    Vec3Fx::de_unidades(c.punto),
                    DISPERSION_ESCENARIO,
                    true,
                );
                self.heredar(&p);
                // Contra el escenario, la normal del choque (`Obj_Move`).
                if let Some(e) = self.estallidos.last_mut() {
                    e.normal = c.normal.map(i32::from);
                }
            } else {
                // Dejan marca las balas del jugador y los perdigones (`OBJ2_LEAVES_DECAL`); las de los
                // soldados, no. Si la pone, la bala queda en el punto encajado en el triángulo
                // (`Decal_Add` lo mueve en su sitio), y allí salen las esquirlas y el chispazo.
                let p = &self.proyectiles[i];
                let mut punto = c.punto;
                if matches!(p.tirador, Tirador::Jugador(_)) || clase == Clase::Perdigon {
                    let tri =
                        esc.zonas.get(c.zona).and_then(|z| {
                            let t = z.tris.get(usize::from(c.tri))?;
                            Some(t.v.map(|k| {
                                z.vertices.get(usize::from(k)).copied().unwrap_or_default()
                            }))
                        });
                    let tri = tri.unwrap_or([c.punto; 3]);
                    if let Some(q) = self.marcas.poner(c.punto, c.normal, &tri, &mut self.rand) {
                        punto = q;
                    }
                    self.restos
                        .push((Vec3Fx::de_unidades(punto), Restos::Esquirlas));
                }
                // `Projectile_Sparks`, tras la marca: un rebote al azar y el chispazo.
                let n = crate::sonido::snd0::REBOTE + self.rand.hasta(7) as i16;
                let pos = Vec3Fx::de_unidades(punto);
                self.sonar(
                    esc,
                    crate::sonido::Sonido::new(0, n, None, pos, 0x3_0000)
                        .tono(0x1_0000, 0x7FFF)
                        .alcance(3),
                );
                self.impactos.push((punto, c.normal));
            }
            return false;
        }
        true
    }

    /// El proyectil `i`, que ha avanzado hasta `hasta`, da en la pieza `pieza` del blanco `o`.
    fn dar(&mut self, esc: &Escenario, i: usize, o: &Objetivo, pieza: usize, hasta: Vec3Fx) {
        let p = self.proyectiles[i].clone();
        if p.clase != Clase::Cohete {
            self.danar(esc, o.quien, golpe(&p, o, pieza));
            return;
        }
        // El eje de su matriz, que es el empujón (`Player_OnDamage`), lleva la escala de su modelo.
        let mut g = golpe(&p, o, pieza);
        let bazuca = esc.armas.iter().find(|a| a.tipo == tipo::BAZOOKA);
        g.dir = escalado(g.dir, bazuca.map_or(0x1_0000, |a| a.escala_disparo));
        // Los jugadores, los soldados y los perros no tienen planos: `Obj_TraceMove` da 0 (obj_collide.c:404-408) y
        // `Projectile_OnTouch` no hace nada. Estalla en `Projectile_OnDamage` (projectile.c:383-389), donde acaba su
        // tramo, y además le da con su propio daño (`Obj_CollideAll`).
        self.estallar(esc, hasta, DISPERSION_OBJETO, true);
        self.heredar(&p);
        if self.danar(esc, o.quien, g)
            && let Some(ex) = self.explosiones.last_mut()
        {
            ex.contado = true;
        }
    }

    /// `Projectile_OnCollide` con el potenciador de rebote (`PROJ_FUSE | PROJ_RICOCHETS |
    /// PROJ_KEEPS_SPEED`): la bala o el perdigón deja su marca (sin esquirlas ni chispazo), suena un
    /// rebote y el proyectil sigue desde el choque en horizontal, con su rumbo en planta reflejado en
    /// la normal y la misma rapidez (`Vec_DirToAngles` de la dirección en planta deja el cabeceo a 0).
    fn rebotar(&mut self, esc: &Escenario, i: usize, c: &rayo::ChoqueMundo) {
        let mut punto = c.punto;
        if self.proyectiles[i].clase != Clase::Cohete {
            let tri = esc.zonas.get(c.zona).and_then(|z| {
                let t = z.tris.get(usize::from(c.tri))?;
                Some(t.v.map(|k| z.vertices.get(usize::from(k)).copied().unwrap_or_default()))
            });
            let tri = tri.unwrap_or([c.punto; 3]);
            if let Some(q) = self.marcas.poner(c.punto, c.normal, &tri, &mut self.rand) {
                punto = q;
            }
        }
        let n = crate::sonido::snd0::REBOTE + self.rand.hasta(7) as i16;
        let pos = Vec3Fx::de_unidades(punto);
        self.sonar(
            esc,
            crate::sonido::Sonido::new(0, n, None, pos, 0x3_0000)
                .tono(0x1_0000, 0x7FFF)
                .alcance(3),
        );
        let p = &mut self.proyectiles[i];
        p.pos = pos;
        p.dirigir([0, rumbo_reflejado(p.eje, c.normal), 0], p.rapidez);
    }

    /// `Projectile_Sparks` en `pos`: una muestra de rebote al azar y las chispas hacia `normal`.
    fn chispazo(&mut self, esc: &Escenario, pos: Vec3Fx, normal: [i16; 3]) {
        let n = crate::sonido::snd0::REBOTE + self.rand.hasta(7) as i16;
        self.sonar(
            esc,
            crate::sonido::Sonido::new(0, n, None, pos, 0x3_0000)
                .tono(0x1_0000, 0x7FFF)
                .alcance(3),
        );
        let u = unidades(pos).map(|c| c as i16);
        self.impactos.push((u, normal));
    }

    /// Un paso de la granada `i`, sin tocar a nadie: el resto de `Projectile_Update` tras la espoleta (projectile.c:
    /// 611-677), su `Obj_Move`, su `Projectile_OnCollide` y su matriz.
    fn mover_granada(&mut self, esc: &Escenario, i: usize) {
        let p = &mut self.proyectiles[i];
        let g = &mut p.granada;
        for k in 0..3 {
            g.giro[k] = g.giro[k].wrapping_add(g.giro_vel[k]);
        }
        let suena = p.rodando && g.en_suelo && p.choco;
        if p.rodando && g.en_suelo {
            // Se endereza y frena, 3 por paso deprisa y 1 despacio, hasta pararse.
            p.rot[0] >>= 1;
            g.giro_vel[1] >>= 1;
            g.giro[2] = GIRO_TUMBADA;
            p.rapidez -= if p.rapidez > 0x18_FFFF {
                3 << 16
            } else {
                1 << 16
            };
            if p.rapidez < 0 {
                p.rapidez = 0;
                g.parar_giro();
                p.rodando = false;
            }
        }
        // Su gravedad propia, no en el paso que sigue al choque.
        if !g.sin_gravedad && !p.choco {
            g.vel_y = g.vel_y.wrapping_add(p.gravedad);
        }
        p.choco = false;
        g.rapidez_previa = p.rapidez;
        if suena {
            self.sonar_golpe_granada(esc, i);
        }
        let empujon = self.empujon(&self.proyectiles[i]);
        let choque = self.proyectiles[i].mover_con_rayo(esc, empujon);
        if choque != 0 {
            self.chocar_granada(esc, i, choque);
        }
        // `Obj_UpdateMatrix`, y el centro de sus límites y de su pieza (`Obj_UpdateBounds`; en LEVEL2P, `Obj_TrackBounds`).
        let paso = self.paso;
        let p = &mut self.proyectiles[i];
        p.eje = direccion(p.rot[1] >> 16, p.rot[0] >> 16);
        let (pos, previo) = (p.pos, p.previo);
        let l = &mut p.granada.limites;
        // La recién creada tiene el sello a 0: se pone en su sitio.
        let sellada = l.paso != 0 && paso.wrapping_sub(l.paso) < crate::objetos::PASOS_LIMITES;
        if esc.partida.activa && sellada {
            let d = [
                pos.x.0.wrapping_sub(previo.x.0),
                pos.y.0.wrapping_sub(previo.y.0),
                pos.z.0.wrapping_sub(previo.z.0),
            ];
            for (c, d) in l.centro.iter_mut().zip(d) {
                *c = c.wrapping_add((d >> 16) as i16);
            }
        } else {
            *l = crate::objetos::Limites {
                centro: crate::objetos::unidades(pos),
                paso,
            };
        }
    }

    /// El golpe de la granada `i` contra el escenario o al rodar: la muestra 7 u 8 del banco 1.
    fn sonar_golpe_granada(&mut self, esc: &Escenario, i: usize) {
        let pos = self.proyectiles[i].pos;
        let m = 7 + self.rand.hasta(2) as i16;
        let s = crate::sonido::Sonido::new(1, m, None, pos, 0x4_0000);
        self.sonar(esc, s.tono(0x1_0000, 0x40AC));
    }

    /// `Projectile_OnCollide` de la granada `i` (projectile.c:143-279), que ha chocado con `choque` ([`choque`](
    /// crate::objetos::choque)): pierde un tercio de la rapidez y, si toca el suelo bajando poco, empieza a rodar; y sale
    /// con el rumbo de su eje en planta reflejado en la normal.
    fn chocar_granada(&mut self, esc: &Escenario, i: usize, choque: u8) {
        use crate::objetos::choque::{PARED, SUELO};
        let p = &mut self.proyectiles[i];
        p.choco = true;
        if p.granada.sin_rebote {
            return;
        }
        if !p.rodando {
            p.rapidez = (p.rapidez - p.rapidez / 3).max(0);
            let baja = p
                .pos
                .y
                .0
                .wrapping_add(p.granada.vel_y)
                .wrapping_add(p.gravedad);
            if choque & SUELO != 0 && p.granada.suelo_y < baja {
                p.rodando = true;
                p.rot[0] = 0;
                let g = &mut p.granada;
                g.sin_gravedad = true;
                g.en_suelo = true;
                g.vel_y = 0;
                g.sin_botar = true;
                g.giro_vel[0] = 0;
                if p.rapidez < RODAR_MIN {
                    p.rapidez = RODAR_MIN;
                    g.rapidez_previa = RODAR_MIN;
                }
            }
            self.sonar_golpe_granada(esc, i);
            let p = &mut self.proyectiles[i];
            p.gravedad = GRAVEDAD_REBOTE;
            p.granada.vel_y >>= 2;
        }
        let p = &mut self.proyectiles[i];
        if p.granada.sin_botar {
            p.rapidez = p.granada.rapidez_previa;
        }
        if p.rodando {
            p.rapidez = (p.rapidez - (p.rapidez >> 1)).max(0);
            self.avisar_granada(i);
        } else if choque & PARED != 0 {
            p.rapidez = (p.rapidez - p.rapidez / 3).max(0);
        }
        let p = &mut self.proyectiles[i];
        p.rot = [0, rumbo_reflejado(p.eje, p.granada.normal), 0];
        let g = &mut p.granada;
        g.giro_vel[0] >>= 1;
        g.giro_vel[1] >>= 1;
        for k in 0..2 {
            if p.rot[k] ^ g.giro[k] >= 0 {
                g.giro_vel[k] = g.giro_vel[k].wrapping_neg();
            }
        }
        if g.giro_vel[0] == 0 && g.giro_vel[1] == 0 {
            g.giro = p.rot;
        }
    }

    /// `Obj_CollideAll` de la granada `i` con las cajas de los objetos (su máscara lleva `OBJ_PROP`):
    /// el objeto la nota (`Prop_OnTouch`: la de un jugador lo daña) en cuanto se tocan sus esferas, y
    /// si además le da (`Obj_Collide` en `Projectile_OnTouch`) estalla ahí, salvo en una `TYPE_BOX`.
    /// Devuelve si sigue.
    fn granada_contra_objetos(&mut self, esc: &Escenario, i: usize) -> bool {
        use crate::objetos::{Movil, chocar_movil, se_tocan};
        /// El radio con el que choca de la granada (`wallRadius` de `Obj_InitDefaults`) y su altura (`Grenade_Create`).
        const RADIO_LIMITES: i32 = RADIO_LIMITES_GRANADA;
        const RADIO_PARED: i32 = 0x64;
        const ALTO: i32 = 0x28;
        let cajas = self.cajas_vivas(esc);
        for caja in &cajas {
            let p = &self.proyectiles[i];
            let centro = p.granada.limites.centro;
            if !se_tocan(centro, RADIO_LIMITES, caja.centro, caja.radio) {
                continue;
            }
            let k = caja
                .objeto
                .and_then(|d| self.objetos.iter().position(|o| o.def == d));
            let atraviesa = k.is_some_and(|k| {
                esc.objetos
                    .get(usize::from(self.objetos[k].def))
                    .is_some_and(|d| d.atraviesa())
            });
            // Su velocidad con la matriz (el avance cuenta dos veces: `speed + vel.z`, que `Obj_Move` deja a 0 al chocar).
            let doble = if p.granada.contra_pared { 1 } else { 2 };
            let local = [0, p.granada.vel_y >> 16, (p.rapidez * doble) >> 16];
            let vel: [i16; 3] = if local == [0; 3] {
                let (a, b) = (unidades(p.pos), unidades(p.previo));
                std::array::from_fn(|k| (a[k] - b[k]) as i16)
            } else {
                let m = rot_yxz(p.rot.map(|r| r >> 16));
                girar(&m, local.map(|c| c as i16)).map(|c| c as i16)
            };
            let mut m = Movil {
                pos: p.pos,
                centro,
                radio_limites: RADIO_LIMITES,
                radio_pared: RADIO_PARED,
                altura: ALTO,
                vel,
                vel_y: p.granada.vel_y,
                en_suelo: p.granada.en_suelo,
                sobre: p.granada.sobre,
            };
            let (dano, del_jugador) = (p.dano, matches!(p.tirador, Tirador::Jugador(_)));
            let (arma, contado) = (arma_de(p), p.contado);
            // El objeto va antes en la lista: primero su `onTouch` (`Prop_OnTouch`) y luego el de la granada.
            if let Some(k) = k
                && self.tocar_objeto(esc, k, dano, del_jugador, false, arma, contado)
            {
                self.proyectiles[i].contado = true;
            }
            let t = chocar_movil(caja, &mut m);
            let p = &mut self.proyectiles[i];
            p.pos = m.pos;
            p.granada.en_suelo = m.en_suelo;
            p.granada.sobre = m.sobre;
            if t.bits & crate::objetos::choque::PARED != 0 {
                p.rapidez = 0;
            }
            p.poner_vel_y(m.vel_y);
            if t.bits != 0 && !atraviesa {
                let p = p.clone();
                self.estallar(esc, p.pos, DISPERSION_OBJETO, false);
                self.heredar(&p);
                return false;
            }
        }
        true
    }

    /// `Explosion_PlaySound`: una de las dos muestras de explosión al azar; la granada y el cohete
    /// (`proyectil`, con `true` el cohete) suenan una más antes, y la última se repite (la segunda del
    /// cohete, más grave). Sin objeto (`plano`), suena sin posición.
    pub(crate) fn sonar_explosion(
        &mut self,
        esc: &Escenario,
        pos: Vec3Fx,
        proyectil: Option<bool>,
        plano: bool,
    ) {
        use crate::sonido::{Sonido, snd0, voz};
        let banderas = if plano { voz::PLANO } else { 0 };
        let sonar = |m: &mut Self, n: i16, tono: i32| {
            let s = Sonido::new(0, n, None, pos, 0x4_0000)
                .tono(tono, 0x40AC)
                .alcance(3)
                .banderas(banderas);
            m.sonar(esc, s);
        };
        if proyectil.is_some() {
            let n = snd0::EXPLOSION_A + self.rand.hasta(2) as i16;
            sonar(self, n, 0x1_0000);
        }
        let n = snd0::EXPLOSION_A + self.rand.hasta(2) as i16;
        let tono = if proyectil == Some(true) {
            0x7FFF
        } else {
            0x1_0000
        };
        sonar(self, n, tono);
        sonar(self, n, 0x1_0000);
    }

    /// Una explosión en `pos` con la dispersión `dispersion` (`Explosion_Create`), de un cohete o de
    /// una granada, y su sonido (`Explosion_PlaySound`: una de las dos muestras tres veces; la segunda
    /// del cohete, más grave).
    pub fn estallar(&mut self, esc: &Escenario, pos: Vec3Fx, dispersion: i32, cohete: bool) {
        self.sonar_explosion(esc, pos, Some(cohete), false);
        match dispersion {
            DISPERSION_ESCENARIO => self
                .restos
                .push((pos, Restos::Explosion { escala: 0x1_7FFF })),
            DISPERSION_ESPOLETA => self
                .restos
                .push((pos, Restos::Explosion { escala: 0x1_0000 })),
            _ => {}
        }
        // Sin proyectil, la normal de un objeto sin giro (`inl_SetHitNormal(0x800)`); el que estalla
        // la cambia por la suya en [`Mundo::heredar`].
        self.estallidos.push(Estallido {
            pos,
            dispersion,
            normal: normal_hacia(0x800),
        });
        self.crear_explosion(esc, pos, dispersion, RADIO_EXPLOSION, DANO_EXPLOSION, true);
    }

    /// La pieza de daño de `Explosion_Create(…, spread, …, damage, radiusMul, …)` en `pos`: radio de
    /// límites `spread · 5` y de pieza `spread · radiusMul`, con el daño `dano` (16.16); en dos
    /// jugadores (LEVEL2P) el daño es siempre 100 y baja en cada actualización (explosion.c:486-492).
    pub(crate) fn crear_explosion(
        &mut self,
        esc: &Escenario,
        pos: Vec3Fx,
        dispersion: i32,
        multiplicador: i32,
        dano: i32,
        a_jugadores: bool,
    ) {
        let (dano, fuego) = if esc.partida.activa {
            (DANO_EXPLOSION_2P, FUEGO_2P)
        } else {
            (dano, FUEGO)
        };
        self.explosiones.push(Explosion {
            pos,
            radio: dispersion * RADIO_EXPLOSION,
            dispersion,
            radio_pieza: dispersion * multiplicador,
            a_jugadores,
            dano,
            fuego,
            edad: 0,
            nacio: self.paso,
            arma: None,
            contado: false,
            autor: None,
        });
    }

    /// La explosión que acaba de crear `p` hereda su arma y si ya contó un acierto
    /// (`Explosion_Create`: `shotWeapon` y `OBJ2_HIT_COUNTED`), y su normal: la de un proyectil que
    /// no la trae, hacia atrás de su rumbo (`inl_SetHitNormal(rot.y + 0x800)`).
    fn heredar(&mut self, p: &Proyectil) {
        if let Some(ex) = self.explosiones.last_mut() {
            ex.arma = arma_de(p);
            ex.contado = p.contado;
            ex.autor = autor_de(p);
        }
        if let Some(e) = self.estallidos.last_mut() {
            e.normal = normal_hacia((p.rot[1] >> 16) + 0x800);
        }
    }

    /// El temblor de una explosión en `pos` a los jugadores a menos de 3000 en planta
    /// (`Explosion_Update`: `Camera_Shake((3000 − d) >> 4, 10)`), con la distancia aproximada
    /// (`inl_DistAbs`: el eje mayor más un cuarto del otro) de las diferencias en 16 bits.
    pub(crate) fn sacudir_cerca(&mut self, pos: Vec3Fx) {
        for j in &mut self.jugadores {
            let Some(e) = self.entidades.get(j.entidad) else {
                continue;
            };
            let d = |a: Fx, b: Fx| i32::from((a.0.wrapping_sub(b.0) >> 16) as i16);
            let d = distancia_aprox([d(e.pos.x, pos.x), 0, d(e.pos.z, pos.z)]);
            if d < 3000 {
                let k = (3000 - d) >> 4;
                j.sacudir(k as i16, 10);
                j.vibrar(false, k as u8, 10, 1);
            }
        }
    }

    /// `Explosion_Update` de cada explosión nacida antes de este paso: en la primera, el temblor de los
    /// jugadores cercanos; pierde una actualización de fuego; y la que lleva [`DURACION_EXPLOSION`] se
    /// borra.
    fn actualizar_explosiones(&mut self, esc: &Escenario) {
        for x in 0..self.explosiones.len() {
            let ex = &mut self.explosiones[x];
            if ex.nacio == self.paso {
                continue;
            }
            ex.edad = ex.edad.saturating_add(1);
            ex.fuego = ex.fuego.saturating_sub(1);
            if esc.partida.activa && ex.dano > 0 {
                ex.dano = (ex.dano - BAJA_EXPLOSION_2P).max(DANO_MIN_EXPLOSION_2P);
            }
            if ex.edad == 1 {
                let pos = ex.pos;
                self.sacudir_cerca(pos);
            }
        }
        self.explosiones.retain(|e| e.edad < DURACION_EXPLOSION);
    }

    /// La pieza de daño de la explosión `x`, si le queda fuego, contra las de los blancos (`Obj_PartsTouch`): un
    /// golpe por blanco y paso, con la primera pieza que toca. En los mapas de partida, los jugadores que toca ponen su
    /// esfera de límites en su sitio, también los muertos.
    fn paso_explosion(&mut self, esc: &Escenario, x: usize, objetivos: &[Objetivo]) {
        {
            let ex = self.explosiones[x];
            // En LEVEL, `Explosion_Create` no pone la esfera de límites (LEVEL2P sí, explosion.c:526-527) y al nacer entra
            // en la lista delante de lo que queda por actualizar: hasta el paso siguiente sigue en el origen, donde la
            // deja `Obj_Create` (objects.c:723-725).
            if !esc.partida.activa && ex.nacio == self.paso {
                return;
            }
            if ex.con_pieza() {
                let c = unidades(ex.pos);
                let mut tocados = vec![false; self.jugadores.len()];
                if ex.a_jugadores {
                    for (q, t) in tocados.iter_mut().enumerate() {
                        *t = self.tocar_limites(q, c.map(|k| k as i16), ex.radio);
                    }
                }
                for o in objetivos {
                    if !ex.a_jugadores && matches!(o.quien, Quien::Jugador(_)) {
                        continue;
                    }
                    if let Quien::Jugador(q) = o.quien
                        && self.jugadores[q].partida.limites.is_some()
                        && !tocados[q]
                    {
                        continue;
                    }
                    // Las esferas de límites primero: la de la explosión es de `spread · 5`, menor que su
                    // pieza en los efectos 0 y 5 de los guiones (`radiusMul` 7).
                    else if let Some((centro, r)) = o.limites
                        && !crate::objetos::se_tocan(c.map(|k| k as i16), ex.radio, centro, r)
                    {
                        continue;
                    }
                    if let Some(pieza) = pieza_que_toca(o, c, ex.radio_pieza) {
                        // La pieza 0 del jugador cuenta como la 1 (`Player_OnDamage`).
                        let k = match o.quien {
                            Quien::Jugador(_) if pieza == 0 => 1.min(o.piezas.len() - 1),
                            _ => pieza,
                        };
                        let ahora = self.explosiones[x];
                        let g = golpe_de_explosion(&ahora, k, o.piezas[k].clase, o.piezas[k].pos);
                        if self.danar(esc, o.quien, g) {
                            self.explosiones[x].contado = true;
                        }
                    }
                }
            }
            if ex.con_pieza() {
                // Las granadas del jugador (`OBJ_GRENADE`) que toca su pieza (radio 50) estallan
                // (`Grenade_OnDamage`). Antes, las esferas de límites (`Obj_BoundsTouch`,
                // objects.c:1142): solo limitan con los efectos 0 y 5 de los guiones (376 frente a 470).
                let c = unidades(ex.pos);
                let mut k = 0;
                while k < self.proyectiles.len() {
                    let p = &self.proyectiles[k];
                    let toca = p.clase == Clase::Granada
                        && matches!(p.tirador, Tirador::Jugador(_))
                        && crate::objetos::se_tocan(
                            c.map(|q| q as i16),
                            ex.radio,
                            p.granada.limites.centro,
                            RADIO_LIMITES_GRANADA,
                        );
                    if toca && esc.partida.activa {
                        self.limites_granada(k);
                    }
                    let g = &self.proyectiles[k].granada;
                    let s = ex.radio_pieza + RADIO_PIEZA_GRANADA;
                    let d: i64 = (0..3)
                        .map(|q| i64::from(i32::from(g.limites.centro[q]) - c[q]).pow(2))
                        .sum();
                    if toca && !g.apagada && d < i64::from(s).pow(2) {
                        let p = self.quitar_proyectil(k);
                        self.estallar(esc, p.pos, DISPERSION_OBJETO, false);
                        self.heredar(&p);
                    } else {
                        k += 1;
                    }
                }
            }
            if ex.con_pieza() && ex.dano > 0 {
                // Los objetos del escenario cuya esfera de límites toca la suya (`Obj_BoundsTouch`,
                // objects.c:1142): con su caja, una puerta o una tabla fina se alcanzaría mucho menos.
                let c = unidades(ex.pos);
                let tocados: Vec<Handle> = self
                    .objetos
                    .iter()
                    .filter(|o| {
                        esc.objetos
                            .get(usize::from(o.def))
                            .and_then(|d| esc.cajas.get(usize::from(d.caja?)))
                            .is_some_and(|b| {
                                let b = self.caja_de(esc, b, o.entidad);
                                crate::objetos::se_tocan(
                                    c.map(|k| k as i16),
                                    ex.radio,
                                    b.centro,
                                    b.radio,
                                )
                            })
                    })
                    .map(|o| o.entidad)
                    .collect();
                for h in tocados {
                    if let Some(k) = self.objetos.iter().position(|o| o.entidad == h) {
                        let (arma, contado) =
                            (self.explosiones[x].arma, self.explosiones[x].contado);
                        if self.tocar_objeto(esc, k, ex.dano, false, true, arma, contado) {
                            self.explosiones[x].contado = true;
                        }
                    }
                }
            }
        }
    }

    /// El objeto de [`Mundo::objetos`] cuya caja corta antes el tramo de `desde` a `hasta`, dónde y
    /// con qué normal (4.12, hacia fuera): el que para un proyectil. Las `TYPE_BOX` no lo paran
    /// (`Projectile_OnTouch`): van en [`Mundo::cajas_cruzadas`].
    fn objeto_en(
        &self,
        esc: &Escenario,
        desde: Vec3Fx,
        hasta: Vec3Fx,
    ) -> Option<(usize, Vec3Fx, [i16; 3])> {
        let (k, t, n) = self
            .cortes(esc, desde, hasta)
            .filter(|&(_, _, _, atraviesa)| !atraviesa)
            .map(|(k, t, n, _)| (k, t, n))
            .min_by_key(|&(k, t, _)| (t, k))?;
        let en = |x: Fx, y: Fx| Fx(x.0 + ((i64::from(y.0 - x.0) * t) >> 16) as i32);
        Some((
            k,
            Vec3Fx::new(
                en(desde.x, hasta.x),
                en(desde.y, hasta.y),
                en(desde.z, hasta.z),
            ),
            n,
        ))
    }

    /// Las `TYPE_BOX` cuya caja corta el tramo de `desde` a `hasta`, de la más cercana a la más lejana:
    /// el proyectil las toca (las daña) y sigue.
    fn cajas_cruzadas(&self, esc: &Escenario, desde: Vec3Fx, hasta: Vec3Fx) -> Vec<usize> {
        let mut v: Vec<(i64, usize)> = self
            .cortes(esc, desde, hasta)
            .filter(|&(_, _, _, atraviesa)| atraviesa)
            .map(|(k, t, _, _)| (t, k))
            .collect();
        v.sort_unstable();
        v.into_iter().map(|(_, k)| k).collect()
    }

    /// Los objetos con caja que corta el tramo: índice, fracción del recorrido (1/65536), normal de la
    /// cara y si es una `TYPE_BOX`.
    fn cortes<'a>(
        &'a self,
        esc: &'a Escenario,
        desde: Vec3Fx,
        hasta: Vec3Fx,
    ) -> impl Iterator<Item = (usize, i64, [i16; 3], bool)> + 'a {
        let a = [desde.x.0 >> 16, desde.y.0 >> 16, desde.z.0 >> 16];
        let b = [hasta.x.0 >> 16, hasta.y.0 >> 16, hasta.z.0 >> 16];
        self.objetos.iter().enumerate().filter_map(move |(k, o)| {
            let d = esc.objetos.get(usize::from(o.def))?;
            let c = d.caja?;
            let (t, n) = self
                .caja_de(esc, esc.cajas.get(usize::from(c))?, o.entidad)
                .corte_cara(a, b)?;
            Some((k, t, n, d.atraviesa()))
        })
    }

    /// `Prop_OnTouch`: un proyectil (`explosion` falso) o una explosión toca el objeto `k` de
    /// [`Mundo::objetos`]. Solo los `TYPE_PROP` y las cajas reciben daño, y de los proyectiles solo el
    /// de los del jugador (`del_jugador`): `Obj_Hurt`, `MSG_HURT` a su guion y, al romperse, lo que
    /// suelta. El golpe de un proyectil suena según el modelo.
    #[allow(clippy::too_many_arguments)]
    pub fn tocar_objeto(
        &mut self,
        esc: &Escenario,
        k: usize,
        dano: i32,
        del_jugador: bool,
        explosion: bool,
        arma: Option<u8>,
        contado: bool,
    ) -> bool {
        let Some((entidad, def)) = self.objetos.get(k).map(|o| (o.entidad, o.def)) else {
            return false;
        };
        let Some(d) = esc.objetos.get(usize::from(def)) else {
            return false;
        };
        if !d.danable {
            return false;
        }
        let mut cuenta = false;
        if explosion || del_jugador {
            cuenta = self.contar_acierto(arma, contado);
            let x = &mut self.objetos[k];
            x.vida -= dano;
            if x.vida <= 0 {
                x.muerto = true;
                x.vida = 0;
            }
            let por_romper = x.muerto && !x.roto;
            self.mensaje_directo(esc, Some(entidad), None, crate::guion::msg::HURT);
            // Si su guion lo ha borrado en el `MSG_HURT`, sigue contando: en el original `Obj_Delete`
            // solo lo marca y `Prop_OnTouch` lo ve muerto en su sitio (prop.c:87-98).
            let borrado = self
                .borrados
                .iter()
                .find(|b| b.0 == entidad && por_romper)
                .map(|b| b.1);
            let roto = match self.objetos.iter_mut().find(|x| x.entidad == entidad) {
                Some(x) if x.muerto && !x.roto => {
                    x.roto = true;
                    self.entidades.get(entidad).map(|e| e.pos)
                }
                Some(_) => None,
                None => borrado,
            };
            if let Some(pos) = roto {
                self.estadisticas.rotos += 1;
                if d.suelta != 0
                    && let Some(c) = esc.clase_recogible(d.suelta)
                {
                    self.poner_recogible(esc, c, pos, [Angulo(0); 3], d.cantidad);
                }
            }
            if explosion {
                return cuenta;
            }
        }
        // Cajas de munición y otros dos, 0x23; cinco más, 0x25; uno, 0x27.
        let m = match d.modelo {
            MODELO_CAJA_MUNICION | 0x4D68_2091 | 0x5C8D_7E20 => 0x23,
            0x4A4B_9B8A | 0xD2E7_F597 | 0xA1EB_F698 | 0xE68B_C914 | 0xEBF2_A379 => 0x25,
            0x5151_A6DA => 0x27,
            _ => return cuenta,
        };
        if let Some(e) = self.entidades.get(entidad) {
            let s = crate::sonido::Sonido::new(0, m, Some(entidad), e.pos, 0x2_0000)
                .tono(0x1_0000, 0x4000)
                .alcance(1);
            self.sonar(esc, s);
        }
        cuenta
    }

    /// El proyectil `p` da al jugador `i` en su pieza `pieza`, como cuando choca con él en
    /// [`Mundo::paso_proyectiles`]: el golpe del proyectil en la pieza de su objetivo y
    /// [`Mundo::danar`], que lo lleva a `danar_jugador` (`Player_OnDamage`). Sin objetivo o sin esa
    /// pieza no hace nada. Pública para las pruebas del oráculo.
    pub fn proyectil_da_al_jugador(
        &mut self,
        esc: &Escenario,
        i: usize,
        p: &Proyectil,
        pieza: usize,
    ) {
        let Some(o) = self
            .objetivos(esc)
            .into_iter()
            .find(|o| o.quien == Quien::Jugador(i) && pieza < o.piezas_para(p.clase).len())
        else {
            return;
        };
        self.danar(esc, o.quien, golpe(p, &o, pieza));
    }

    /// La pieza de daño de la explosión `ex` toca la pieza `pieza` del jugador `i`, como en el paso de
    /// las explosiones: el golpe de la explosión en esa pieza y [`Mundo::danar`], que lo lleva a
    /// `danar_jugador` (`Player_OnDamage`). Sin objetivo o sin esa pieza no hace nada. Pública para
    /// las pruebas del oráculo.
    pub fn explosion_da_al_jugador(
        &mut self,
        esc: &Escenario,
        i: usize,
        ex: &Explosion,
        pieza: usize,
    ) {
        let Some(o) = self
            .objetivos(esc)
            .into_iter()
            .find(|o| o.quien == Quien::Jugador(i) && pieza < o.piezas.len())
        else {
            return;
        };
        let g = golpe_de_explosion(ex, pieza, o.piezas[pieza].clase, o.piezas[pieza].pos);
        self.danar(esc, o.quien, g);
    }

    /// El daño de un golpe (`Obj_DefaultOnDamage`, `Obj_Hurt` y el `onDamage` de cada uno).
    /// Devuelve si ha contado un acierto del jugador.
    fn danar(&mut self, esc: &Escenario, quien: Quien, mut g: Golpe) -> bool {
        match quien {
            Quien::Enemigo(h) => {
                g.dano = self.dano_del_autor(g.autor, g.dano);
                self.danar_enemigo(esc, h, g)
            }
            Quien::Jugador(i) => {
                self.danar_jugador(esc, i, g);
                false
            }
            Quien::Muerto(_) => false,
        }
    }

    /// `Obj_Hurt` de LEVEL2P: el daño sube o baja con los potenciadores de daño del jugador que lo
    /// causa.
    fn dano_del_autor(&self, autor: Option<u8>, dano: i32) -> i32 {
        match autor
            .and_then(|a| self.jugadores.get(usize::from(a)))
            .map(|j| &j.partida)
        {
            Some(p) => dano_con_potenciadores(p, dano),
            None => dano,
        }
    }

    /// `Obj_Hurt` con un perro, un objeto o un blanco: lo que dispara el jugador (no él mismo, con su
    /// culatazo) cuenta un acierto, una vez por proyectil (`OBJ2_HIT_COUNTED`).
    fn contar_acierto(&mut self, arma: Option<u8>, contado: bool) -> bool {
        if arma.is_none() || contado {
            return false;
        }
        self.estadisticas.aciertos += 1;
        true
    }

    /// `Enemy_OnDamage`: un tiro en la cabeza (pieza 0) que quite salud mata, salvo que la mitad de las
    /// veces salte el casco. Devuelve si ha contado un acierto.
    fn danar_enemigo(&mut self, esc: &Escenario, h: Handle, g: Golpe) -> bool {
        if let Some(k) = self.enemigos.iter().position(|e| e.entidad == h) {
            // La carne, solo en los soldados y con balas y perdigones, antes de su `onDamage`: la de
            // `Projectile_OnTouch` y otra igual de `Projectile_OnDamage`, que `Obj_CollideAll` llama
            // detrás (`rand() >> 15` siempre es 0: la primera muestra; dos voces, sin unir).
            if g.carne && self.enemigos[k].clase == crate::escenario::ClaseActor::Soldado {
                for _ in 0..2 {
                    let _ = self.rand.rand();
                    let s = crate::sonido::Sonido::new(
                        0,
                        crate::sonido::snd0::CARNE_A,
                        None,
                        g.pos,
                        0x2_0000,
                    );
                    self.sonar(esc, s.tono(0x1_0000, 0x4CCD));
                }
            }
            let vista = self.vista(esc);
            let blanco = crate::enemigo::blanco(&vista, self.enemigos[k].c.pos);
            let frente = crate::enemigo::frente(&vista, blanco);
            let en = &mut self.enemigos[k];
            let herida = herida_de(&g, frente);
            let mut sonidos = Vec::new();
            let antes = en.c.vida;
            let murio = en.danar(&herida, esc, &mut self.rand, &mut sonidos);
            // Las estadísticas (`Enemy_OnDamage`, `Obj_Hurt`).
            let explosion = g.tipo == crate::enemigo::tipo::EXPLOSION;
            let clase = en.clase;
            let perro = clase == crate::escenario::ClaseActor::Perro;
            let herido = en.anim.invulnerable <= 0 && (!g.con_pieza || g.dano != 0);
            let cambio = en.c.vida != antes;
            // Un golpe del jugador no es un acierto (`!(other->flags & OBJ_PLAYER)`). Al soldado le
            // cuenta `Enemy_OnDamage` si le quita salud; al perro, `Obj_Hurt` si le hiere.
            let arma = g.arma.filter(|_| !g.cuerpo);
            let contado =
                if perro { herido } else { cambio } && self.contar_acierto(arma, g.contado);
            let st = &mut self.estadisticas;
            // Las zonas, solo en los soldados y no con un proyectil de otro soldado, con el que
            // `Enemy_OnDamage` vuelve antes; `Dog_OnDamage` no las cuenta.
            if cambio && !perro && !g.de_actor {
                st.zona(g.pieza, explosion);
            }
            if murio {
                st.baja(g.arma);
            }
            for s in sonidos {
                self.sonar(esc, s);
            }
            // `Msg_SendMessageDirectly(obj, 0, MSG_HURT)`: al soldado (`Dog_OnDamage` no lo manda) le
            // ha dado un proyectil (`IS_PROJECTILE`, los tipos 0x13F0 a 0x13F9) que no es de un soldado
            // o un perro (`OBJ_ACTOR`), no una explosión.
            if !perro && !g.de_actor && (0x13F0..0x13FA).contains(&g.tipo) {
                self.mensaje_directo(esc, Some(h), None, crate::guion::msg::HURT);
            }
            return contado;
        }
        if self.entidades.get(h).is_none_or(|e| e.blanco.is_none()) {
            return false;
        }
        let contado = self.contar_acierto(g.arma.filter(|_| !g.cuerpo), g.contado);
        let Some(b) = self.entidades.get_mut(h).and_then(|e| e.blanco.as_mut()) else {
            return contado;
        };
        let antes = b.vida;
        b.vida = b.vida.saturating_sub(escalar(g.dano, g.clase));
        if b.vida != antes && g.pieza == 0 {
            if b.casco && self.rand.hasta(100) < 50 {
                b.casco = false;
            } else {
                b.vida = 0;
            }
        }
        if b.vida <= 0 {
            b.vida = 0;
            b.muerto = true;
        }
        contado
    }

    /// `Player_OnDamage`: daño (a menos de 300 de una explosión con fuego, 1000), empujón, temblor y la
    /// flecha del lado del golpe.
    fn danar_jugador(&mut self, esc: &Escenario, i: usize, g: Golpe) {
        // `CHEAT_INVINCIBLE` (LEVEL, player.c:1343-1347): sin `Obj_DefaultOnDamage` no pierde salud, y sin
        // perderla no hay nada más (ni la cuenta ni la flecha de `Obj_Hurt`, ni empujón, ni sonido).
        if self
            .jugadores
            .get(i)
            .is_some_and(|j| j.truco(crate::grabacion::truco::INVENCIBLE))
        {
            return;
        }
        let Some(e) = self
            .jugadores
            .get(i)
            .and_then(|j| self.entidades.get(j.entidad))
        else {
            return;
        };
        let pos = e.pos;
        let rot = e.rot.map(|a| a.unidades());
        let j = &mut self.jugadores[i];
        let antes = j.vida;
        // Con el potenciador de Aquiles (LEVEL2P), las zonas de la pieza golpeada.
        let en_cuerpo = g.en_cuerpo && j.partida.visible.is_some();
        let aquiles = j.partida.tiene(crate::partida::Poder::Aquiles).then(|| {
            if en_cuerpo {
                let partes = &esc.partida.modelos[i % 2].partes;
                return partes.get(g.pieza).map_or(0, |p| p.zonas);
            }
            j.armas
                .arma(&esc.armas)
                .and_then(|d| d.partes.get(g.pieza))
                .map_or(0, |p| p.zonas)
        });
        let dano = dano_a_jugador(
            g.dano,
            g.clase,
            g.tipo,
            g.explosion,
            pos,
            aquiles,
            esc.partida.activa,
        );
        let dano = self.dano_del_autor(g.autor, dano);
        // `Obj_Hurt` cuenta el golpe (`Player_CountHitTaken`) hasta que `Player_Die` le quita el
        // `onDamage` (el paso siguiente al de morir); los de una pieza (la explosión), solo si hacen
        // daño, y los de un proyectil, siempre.
        // Con pasos de invulnerabilidad `Obj_Hurt` no hace nada: ni daño, ni cuenta, ni flecha.
        let invulnerable = self.jugadores[i].armas.anim.invulnerable > 0;
        if !invulnerable && self.jugadores[i].muerte <= 1 && (g.explosion.is_none() || dano != 0) {
            self.estadisticas.recibidos += 1;
        }
        let j = &mut self.jugadores[i];
        let vivo = j.muerte == 0;
        if !j.herir(dano) {
            return;
        }
        // `Obj_Hurt` de LEVEL2P: con varios jugadores, una baja al que mata a otro y una menos al
        // que se mata.
        if vivo && j.muerte > 0 && self.jugadores.len() > 1 {
            match g.autor.map(usize::from) {
                Some(a) if a == i => self.sumar_bajas(i, -1),
                Some(a) => self.sumar_bajas(a, 1),
                None => {}
            }
        }
        let j = &mut self.jugadores[i];
        // `HitIndicator_Show` (`Obj_Hurt`): de dónde venía el causante, en el espacio de la vista;
        // también sin perder salud.
        // Con el cabeceo del cuerpo (`rot.x`) y la guiñada de la vista (`ctl->yaw`; hit_indicator.c:239).
        if let Some(k) = flecha_golpe([j.giro.unidades()[0], rot[1], rot[2]], g.previo, g.pos) {
            j.golpes[k] = PASOS_FLECHA;
        }
        if !j.perdio_vida(antes, g.tipo) {
            return;
        }
        // LEVEL2P: la salud perdida se acumula (`hurtAccum`) y decide si el golpe es fuerte.
        if esc.partida.activa {
            j.partida.sumar_herida(antes.wrapping_sub(j.vida), g.previo);
        }
        j.empuje = Vec3Fx::new(Fx(g.dir[0] * 96), Fx(g.dir[1] * 96), Fx(g.dir[2] * 96));
        j.empuje_pasos = PASOS_EMPUJE;
        j.sacudir(SACUDIDA.0, SACUDIDA.1);
        j.vibrar(true, 0xFF, 2, 0);
        // Un quejido el 30 % de las veces y el golpe. En LEVEL2P, una de las tres primeras muestras del banco del
        // jugador (`pad + 4`, player.c:2103).
        let h = j.entidad;
        use crate::sonido::{Sonido, snd0};
        if self.rand.hasta(100) < 30 {
            let s = if esc.partida.activa {
                let n = self.rand.hasta(3) as i16;
                Sonido::new(4 + i as i16, n, Some(h), pos, 0x1_0000).tono(0x8000, 0x1999)
            } else {
                let n = snd0::DOLOR_A + i16::from(self.rand.hasta(100) < 51);
                Sonido::new(0, n, Some(h), pos, 0x2_0000).tono(0x8000, 0x1000)
            };
            self.sonar(esc, s);
        }
        if g.culatazo {
            self.sonar(
                esc,
                Sonido::new(0, snd0::CULATAZO, Some(h), pos, 0x2_0000).tono(0x1_0000, 0x3333),
            );
        } else {
            let n = snd0::CARNE_A + i16::from(self.rand.hasta(100) >= 50);
            self.sonar(
                esc,
                Sonido::new(0, n, Some(h), pos, 0x2_0000).tono(0x1_0000, 0x7FFF),
            );
        }
    }
}

impl Mundo {
    /// La pasada pieza contra pieza de `Obj_CollideAll` entre los jugadores y los soldados y perros
    /// cuyas esferas de límites se tocan (`Obj_PartsTouch`). El soldado o el perro va antes en la
    /// lista de objetos (se crea después que el jugador, y `ObjList_InsertAfterCamera` lo pone
    /// delante): la primera pareja de piezas que se tocan sale por las suyas, y primero recibe él la
    /// pieza del jugador (su `onDamage`) y luego el jugador la suya (`Player_OnDamage`). Después, los
    /// jugadores entre sí ([`Mundo::golpe_entre_jugadores`]); `antes` es dónde estaba cada jugador
    /// al empezar el paso (`prevPos`).
    pub(crate) fn cuerpo_a_cuerpo(&mut self, esc: &Escenario, antes: &[Vec3Fx]) {
        use crate::objetos;
        let objetivos = self.objetivos(esc);
        for oa in &objetivos {
            let Quien::Jugador(i) = oa.quien else {
                continue;
            };
            let Some(centro) = self
                .jugadores
                .get(i)
                .and_then(|j| Some(objetos::limites(j, self.entidades.get(j.entidad)?)))
            else {
                continue;
            };
            for ob in &objetivos {
                let Quien::Enemigo(h) = ob.quien else {
                    continue;
                };
                let Some(k) = self.enemigos.iter().position(|x| x.entidad == h) else {
                    continue;
                };
                let en = &self.enemigos[k];
                let c = en.centro();
                let ri = self.jugadores[i].armas.radio_limites;
                if !objetos::se_tocan(centro, ri, c, en.c.radio_limites) {
                    continue;
                }
                // Las piezas suyas que se tocan y la primera pareja (la suya y la del jugador).
                let mut tocada = vec![false; ob.piezas.len()];
                let mut primera = None;
                for (ib, pb) in ob.piezas.iter().enumerate() {
                    if pb.clase == PIEZA_APAGADA {
                        continue;
                    }
                    for (ia, pa) in oa.piezas.iter().enumerate() {
                        if pa.clase == PIEZA_APAGADA {
                            continue;
                        }
                        let d: i64 = (0..3)
                            .map(|n| i64::from(pb.pos[n] - pa.pos[n]).pow(2))
                            .sum();
                        let r = i64::from(oa.radios[ia] + ob.radios[ib]);
                        if r * r - d > 0 {
                            tocada[ib] = true;
                            primera.get_or_insert((ia, ib));
                        }
                    }
                }
                let Some((ia, ib)) = primera else {
                    continue;
                };
                self.tocado_por_jugador(esc, i, k, ia, ib, oa.piezas[ia].pos, ob.piezas[ib].pos);
                self.golpe_al_jugador(esc, i, k, ia, ib, &tocada);
            }
        }
        // Los jugadores entre sí (LEVEL2P): el primero de la pareja va antes en la lista, así que
        // primero recibe él la pieza del otro y luego el otro la suya.
        for (n, oa) in objetivos.iter().enumerate() {
            let Quien::Jugador(i) = oa.quien else {
                continue;
            };
            for ob in &objetivos[n + 1..] {
                let Quien::Jugador(k) = ob.quien else {
                    continue;
                };
                let limites = |j: usize| {
                    let j = self.jugadores.get(j)?;
                    let e = self.entidades.get(j.entidad)?;
                    Some((objetos::limites(j, e), j.armas.radio_limites))
                };
                let (Some((ci, ri)), Some((ck, rk))) = (limites(i), limites(k)) else {
                    continue;
                };
                if !objetos::se_tocan(ci, ri, ck, rk) {
                    continue;
                }
                let Some((ia, ib)) = primera_pareja(oa, ob) else {
                    continue;
                };
                self.golpe_entre_jugadores(esc, i, ia, k, ib, antes);
                self.golpe_entre_jugadores(esc, k, ib, i, ia, antes);
            }
        }
        self.culatazo_a_objetos(esc, &objetivos);
    }

    /// `Player_OnDamage` de LEVEL2P del jugador `v` (su pieza `hv`) con la pieza `ha` del jugador `a`
    /// (`Obj_DefaultOnDamage`): nada si alguna está gastada; si la de `a` golpea, `a` da el golpe y
    /// sus piezas que golpean se gastan, y `v` recibe su daño escalado por su pieza. Si pierde salud,
    /// la pieza de `a` vuelve a ser normal (un golpe por movimiento) y suena el golpe (`SND0_MELEE`).
    /// `antes` es dónde estaba cada jugador al empezar el paso: el de `a` es de dónde viene el golpe
    /// (`prevPos`, que `v` guarda en `hitFrom`). Pública para las pruebas del oráculo.
    pub fn golpe_entre_jugadores(
        &mut self,
        esc: &Escenario,
        v: usize,
        hv: usize,
        a: usize,
        ha: usize,
        antes: &[Vec3Fx],
    ) {
        let s = self.jugadores[a]
            .armas
            .piezas
            .get(ha)
            .copied()
            .unwrap_or_default();
        let h_clase = self.jugadores[v]
            .armas
            .piezas
            .get(hv)
            .map_or(parte::NORMAL, |p| p.clase);
        if s.clase == parte::GASTADA || h_clase == parte::GASTADA || !es_golpe(s.clase) {
            return;
        }
        let atacante = &mut self.jugadores[a];
        atacante.armas.anim.estado |= crate::anim::st::GOLPE_DADO;
        for p in &mut atacante.armas.piezas {
            if es_golpe(p.clase) {
                p.clase = parte::GASTADA;
            }
        }
        let mut dano = escalar(s.dano, h_clase);
        if dano == 0 {
            return;
        }
        // `Obj_Hurt`: el golpe de un jugador con el truco del daño, por cuatro.
        if atacante.truco_dano {
            dano = dano.wrapping_mul(4);
        }
        let Some(e) = self.entidades.get(atacante.entidad) else {
            return;
        };
        let m = atacante.giro.matriz();
        let frente = [m[0][2], m[1][2], m[2][2]].map(i32::from);
        let pos_a = e.pos;
        let pos_v = self.pos_jugador(v);
        let vida = self.jugadores[v].vida;
        self.danar_jugador(
            esc,
            v,
            Golpe {
                pieza: hv,
                clase: parte::NORMAL,
                dano,
                tipo: crate::enemigo::tipo::JUGADOR,
                explosion: None,
                previo: antes.get(a).copied().unwrap_or(pos_a),
                pos: pos_a,
                dir: frente,
                origen: unidades(pos_a),
                centro: unidades(pos_v),
                con_pieza: false,
                arma: None,
                contado: false,
                de_actor: false,
                carne: false,
                culatazo: true,
                cuerpo: true,
                autor: Some(a as u8),
                en_cuerpo: false,
            },
        );
        if self.jugadores[v].vida != vida
            && let Some(p) = self.jugadores[a].armas.piezas.get_mut(ha)
        {
            p.clase = parte::NORMAL;
        }
    }

    /// `Prop_OnTouch` de los objetos que se dañan con un jugador cuya esfera de límites toca la suya:
    /// si la primera pieza del jugador golpea (`PART_HIT5`, el culatazo), mira hacia el objeto y esa
    /// pieza toca la esfera del objeto, le hace su daño (`Obj_Hurt`, sin acierto: lo causa el
    /// jugador, no un proyectil suyo) con el aviso a su guion y el sonido del golpe. La pieza no se
    /// gasta: mientras siga tocándolo, le da en cada paso.
    fn culatazo_a_objetos(&mut self, esc: &Escenario, objetivos: &[Objetivo]) {
        use crate::objetos;
        for oa in objetivos {
            let Quien::Jugador(i) = oa.quien else {
                continue;
            };
            let (Some(p), Some(&radio)) = (oa.piezas.first(), oa.radios.first()) else {
                continue;
            };
            if p.clase != parte::GOLPEA {
                continue;
            }
            let Some(j) = self.jugadores.get(i) else {
                continue;
            };
            let Some(e) = self.entidades.get(j.entidad) else {
                continue;
            };
            let (limites, radio_limites) = (objetos::limites(j, e), j.armas.radio_limites);
            let m = j.giro.matriz();
            let dir = [m[0][2], m[2][2]];
            let pj = unidades(e.pos);
            let dano = j.armas.piezas.first().map_or(0, |s| {
                if j.truco_dano {
                    s.dano.wrapping_mul(4)
                } else {
                    s.dano
                }
            });
            let hs: Vec<Handle> = self.objetos.iter().map(|o| o.entidad).collect();
            for h in hs {
                let Some(k) = self.objetos.iter().position(|o| o.entidad == h) else {
                    continue;
                };
                let Some(d) = esc.objetos.get(usize::from(self.objetos[k].def)) else {
                    continue;
                };
                let (true, Some(c)) = (d.danable, d.caja) else {
                    continue;
                };
                let (Some(caja), Some(g)) = (esc.cajas.get(usize::from(c)), self.entidades.get(h))
                else {
                    continue;
                };
                let caja = self.caja_de(esc, caja, h);
                if !objetos::se_tocan(limites, radio_limites, caja.centro, caja.radio) {
                    continue;
                }
                // Mira hacia el objeto: del objeto al jugador en planta (16 bits) contra su eje z.
                let po = unidades(g.pos);
                let dx = i32::from((pj[0] - po[0]) as i16);
                let dz = i32::from((pj[2] - po[2]) as i16);
                if dx * dir[0] + dz * dir[1] >= 0 {
                    continue;
                }
                let d2: i32 = (0..3)
                    .map(|n| {
                        let x = i32::from(caja.centro[n]) - p.pos[n];
                        x.wrapping_mul(x)
                    })
                    .fold(0, i32::wrapping_add);
                let r = radio + caja.radio;
                if r.wrapping_mul(r).wrapping_sub(d2) <= 0 {
                    continue;
                }
                self.tocar_objeto(esc, k, dano, true, false, None, false);
            }
        }
    }

    /// El `onDamage` del soldado o el perro `k` con la pieza `ia` del jugador `i` en su pieza `ib`
    /// (`Enemy_OnDamage` o `Dog_OnDamage` con `Obj_DefaultOnDamage`): si la del jugador golpea (el
    /// culatazo), le da por delante o por detrás, por arriba o por abajo, le hace su daño (`Obj_Hurt`)
    /// y las piezas que golpean del jugador quedan gastadas (`Obj_DisarmParts`, `OBJ2_DISARMS`); si no
    /// golpea ninguna de las dos, solo queda tocado. Un culatazo que le quita salud (al perro, todos)
    /// deja la pieza normal y suena.
    #[allow(clippy::too_many_arguments)]
    fn tocado_por_jugador(
        &mut self,
        esc: &Escenario,
        i: usize,
        k: usize,
        ia: usize,
        ib: usize,
        pa: [i32; 3],
        pb: [i32; 3],
    ) {
        let s = self.jugadores[i]
            .armas
            .piezas
            .get(ia)
            .copied()
            .unwrap_or_default();
        let pos_jugador = self.pos_jugador(i);
        let arma = self.jugadores[i].armas.arma(&esc.armas).map(|d| d.tipo);
        let truco = self.jugadores[i].truco_dano;
        let en = &mut self.enemigos[k];
        let antes = en.c.vida;
        let h_clase = en.c.piezas.get(ib).map_or(0, |p| p[0]);
        let a = &mut self.jugadores[i].armas;
        if let Some(dano) = pieza_del_jugador_golpea(en, &mut a.piezas, s, truco, ib, pa, pb) {
            a.anim.estado |= crate::anim::st::GOLPE_DADO;
            if dano != 0 {
                self.danar_enemigo(
                    esc,
                    self.enemigos[k].entidad,
                    golpe_con_pieza(ib, h_clase, dano, pos_jugador, pa, pb, arma, i),
                );
            }
        }
        let a = &mut self.jugadores[i].armas;
        if let Some(s) =
            tras_pieza_del_jugador(&mut self.enemigos[k], &mut a.piezas, s, ia, ib, antes)
        {
            self.sonar(esc, s);
        }
    }

    /// `Player_OnDamage` con la pieza del soldado o el perro `k`: golpea su primera pieza de cuerpo a
    /// cuerpo que toca (`PART_HIT5`, el culatazo o el mordisco), o si no la `ib`, contra la pieza `ia`
    /// del jugador `i`.
    fn golpe_al_jugador(
        &mut self,
        esc: &Escenario,
        i: usize,
        k: usize,
        ia: usize,
        ib: usize,
        tocada: &[bool],
    ) {
        use crate::enemigo::{obj2, tipo as obj_tipo};
        use crate::escenario::ClaseActor;
        // `CHEAT_INVINCIBLE`: sin `Obj_DefaultOnDamage` la pieza del soldado tampoco da el golpe ni se gasta
        // (player.c:1347).
        if self.jugadores[i].truco(crate::grabacion::truco::INVENCIBLE) {
            return;
        }
        let en = &self.enemigos[k];
        let parte_en = (0..tocada.len())
            .find(|&n| tocada[n] && en.c.piezas.get(n).is_some_and(|p| p[0] == parte::GOLPEA))
            .unwrap_or(ib);
        let [s_clase, _, s_dano] = en.c.piezas.get(parte_en).copied().unwrap_or([0; 3]);
        let h_clase = self.jugadores[i]
            .armas
            .piezas
            .get(ia)
            .map_or(parte::NORMAL, |p| p.clase);
        if s_clase == parte::GASTADA || h_clase == parte::GASTADA {
            return;
        }
        let golpea = es_golpe(s_clase);
        let dano = escalar(
            crate::enemigo::dano_del_causante(0, Some((s_clase, s_dano))),
            h_clase,
        );
        let soldado = en.clase == ClaseActor::Soldado;
        let m = rot_yxz(en.c.rot.map(|r| r >> 16));
        let frente = [m[0][2], m[1][2], m[2][2]].map(i32::from);
        let (previa_en, pos_en) = (en.c.previa, en.c.pos);
        if golpea {
            let en = &mut self.enemigos[k];
            en.anim.estado |= crate::anim::st::GOLPE_DADO;
            if en.anim.flags2 & obj2::DESARMA != 0 {
                for p in &mut en.c.piezas {
                    if es_golpe(p[0]) {
                        p[0] = parte::GASTADA;
                    }
                }
            }
        }
        if dano == 0 {
            return;
        }
        let antes = self.jugadores[i].vida;
        let pos = self.pos_jugador(i);
        self.danar_jugador(
            esc,
            i,
            Golpe {
                pieza: ia,
                clase: parte::NORMAL,
                dano,
                tipo: if soldado {
                    obj_tipo::SOLDADO
                } else {
                    obj_tipo::PERRO
                },
                explosion: None,
                previo: previa_en,
                pos: pos_en,
                dir: frente,
                origen: unidades(pos_en),
                centro: unidades(pos),
                arma: None,
                de_actor: true,
                carne: false,
                culatazo: soldado,
                cuerpo: false,
                contado: false,
                con_pieza: false,
                autor: None,
                en_cuerpo: false,
            },
        );
        // El soldado deja de golpear con esa pieza.
        if soldado
            && self.jugadores[i].vida != antes
            && let Some(p) = self.enemigos[k].c.piezas.get_mut(parte_en)
        {
            p[0] = parte::NORMAL;
        }
    }
}

/// La parte del soldado o el perro `en` de `Obj_DefaultOnDamage` con la pieza de clase `clase` de un jugador en `pa`
/// contra su pieza `ib` en `pb`: si la del jugador golpea, le da por delante o por
/// detrás (`Obj_FacesAlong`, con su matriz) y con la marca de su clase; si no golpea ninguna
/// de las dos, solo queda tocado. Devuelve si la del jugador golpea (ninguna de las dos gastada).
pub fn tocado_con_pieza(
    en: &mut crate::enemigo::Enemigo,
    clase: i32,
    ib: usize,
    pa: [i32; 3],
    pb: [i32; 3],
) -> bool {
    use crate::anim::st;
    let h_clase = en.c.piezas.get(ib).map_or(0, |p| p[0]);
    if clase == parte::GASTADA || h_clase == parte::GASTADA {
        return false;
    }
    let m = rot_yxz(en.c.rot_matriz.map(|r| r >> 16));
    let z = [m[0][2], m[1][2], m[2][2]].map(i64::from);
    // `Obj_FacesAlong` (obj_collide.c:594-596): el eje z de su matriz (`obj->m`) por el vector entre las piezas, MAC1
    // sin desplazar, con la resta en 16 bits.
    let v: [i64; 3] = std::array::from_fn(|n| i64::from((pa[n] - pb[n]) as i16));
    let delante = (z[0] * v[0] + z[1] * v[1] + z[2] * v[2]) as i32 > 0;
    if es_golpe(clase) {
        en.anim.estado |= if delante {
            st::GOLPE_DELANTE
        } else {
            st::GOLPE_DETRAS
        };
        en.anim.estado |= match clase {
            9 => st::GOLPE_PIEZA9,
            6 => st::GOLPE_PIEZA6,
            _ => 0,
        };
        // Por arriba o por abajo (`ST_HIT_ABOVE`, `ST_HIT_BELOW`, obj_collide.c:761-766) solo si la pieza del
        // jugador aún golpea, y `Obj_DisarmParts` ya la ha gastado: el jugador lleva siempre `OBJ2_DISARMS`
        // (player.c:1112-1114). Su golpe nunca los marca.
        return true;
    }
    if !es_golpe(h_clase) {
        en.anim.estado |= if delante {
            st::TOCADO_DELANTE
        } else {
            st::TOCADO_DETRAS
        };
    }
    false
}

/// `Obj_DefaultOnDamage` con la pieza de un jugador (de clase `clase` y daño `dano`, en `pa`) contra la pieza `ib` del
/// soldado o el perro `en` (en `pb`), como en `Mundo::tocado_por_jugador`: el lado del golpe ([`tocado_con_pieza`]) y,
/// si la del jugador golpea, el daño que le hará `Obj_Hurt` (el de la pieza, por cuatro con el truco del daño; 0, nada).
/// `None` si no golpea.
pub fn golpe_de_pieza(
    en: &mut crate::enemigo::Enemigo,
    clase: i32,
    dano: i32,
    truco: bool,
    ib: usize,
    pa: [i32; 3],
    pb: [i32; 3],
) -> Option<i32> {
    if !tocado_con_pieza(en, clase, ib, pa, pb) {
        return None;
    }
    let dano = crate::enemigo::dano_del_causante(0, Some((clase, dano)));
    // `Obj_Hurt`: el golpe de un jugador con el truco del daño, por cuatro.
    Some(if truco { dano.wrapping_mul(4) } else { dano })
}

/// El golpe de la pieza `s` del arma de un jugador (de sus `piezas`) a la pieza `ib` del soldado o el perro `en`, con
/// [`golpe_de_pieza`]: si toca, las piezas que golpean del arma quedan gastadas (`PART_SPENT`, `Player_OnDamage`) y
/// devuelve el daño que hace, que [`Mundo::danar_enemigo`] aplica si no es 0.
pub fn pieza_del_jugador_golpea(
    en: &mut crate::enemigo::Enemigo,
    piezas: &mut [crate::armas::PiezaArma],
    s: crate::armas::PiezaArma,
    truco: bool,
    ib: usize,
    pa: [i32; 3],
    pb: [i32; 3],
) -> Option<i32> {
    let dano = golpe_de_pieza(en, s.clase, s.dano, truco, ib, pa, pb)?;
    for p in piezas.iter_mut() {
        if es_golpe(p.clase) {
            p.clase = parte::GASTADA;
        }
    }
    Some(dano)
}

/// Lo de [`tras_golpe_de_pieza`] tras el golpe de la pieza `s` (la `ia` de las `piezas` del arma de un jugador): con el
/// sonido del culatazo, esa pieza vuelve a normal (`PART_NORMAL`).
pub fn tras_pieza_del_jugador(
    en: &mut crate::enemigo::Enemigo,
    piezas: &mut [crate::armas::PiezaArma],
    s: crate::armas::PiezaArma,
    ia: usize,
    ib: usize,
    antes: i32,
) -> Option<crate::sonido::Sonido> {
    let sonido = tras_golpe_de_pieza(en, s.clase, ib, antes)?;
    if let Some(p) = piezas.get_mut(ia) {
        p.clase = parte::NORMAL;
    }
    Some(sonido)
}

/// Lo que `Enemy_OnDamage` y `Dog_OnDamage` hacen tras el golpe de la pieza de clase `clase` de un jugador a la pieza
/// `ib` del soldado o el perro `en`, que tenía `antes` de salud: quién y dónde le dieron (las variables del programa)
/// y, si es un culatazo que le quita salud (al perro, todos), su sonido; con él, la pieza del jugador vuelve a normal.
pub fn tras_golpe_de_pieza(
    en: &mut crate::enemigo::Enemigo,
    clase: i32,
    ib: usize,
    antes: i32,
) -> Option<crate::sonido::Sonido> {
    use crate::enemigo::{evar, tipo as obj_tipo};
    use crate::sonido::{Sonido, snd0};
    en.anim.poner_var(evar::HERIDO_POR, obj_tipo::JUGADOR);
    en.anim.poner_var(evar::PIEZA, ib as i32);
    let perro = en.clase == crate::escenario::ClaseActor::Perro;
    (clase == parte::GOLPEA && (perro || en.c.vida != antes)).then(|| {
        Sonido::new(0, snd0::CULATAZO, Some(en.entidad), en.c.pos, 0x2_0000).tono(0x1_0000, 0x3333)
    })
}

/// El golpe que [`Mundo::danar_enemigo`] recibe de la pieza de un jugador (`i`, con el arma `arma`) en `pa` que golpea
/// la pieza `ib` (de clase `clase`) en `pb` con `dano`.
#[allow(clippy::too_many_arguments)]
fn golpe_con_pieza(
    ib: usize,
    clase: i32,
    dano: i32,
    pos_jugador: Vec3Fx,
    pa: [i32; 3],
    pb: [i32; 3],
    arma: Option<u8>,
    i: usize,
) -> Golpe {
    Golpe {
        pieza: ib,
        clase,
        dano,
        tipo: crate::enemigo::tipo::JUGADOR,
        explosion: None,
        previo: pos_jugador,
        pos: pos_jugador,
        dir: [0; 3],
        origen: pa,
        centro: pb,
        con_pieza: false,
        arma,
        de_actor: false,
        carne: false,
        culatazo: false,
        cuerpo: true,
        contado: false,
        autor: Some(i as u8),
        en_cuerpo: false,
    }
}

/// La herida de [`Mundo::danar_enemigo`] por el golpe de la pieza de un jugador en `pa` a la pieza `ib` en `pb`, con
/// `frente` (hacia dónde sale el casco): para las pruebas frente al nativo.
pub fn herida_con_pieza(
    ib: usize,
    dano: i32,
    pa: [i32; 3],
    pb: [i32; 3],
    frente: [i32; 2],
) -> crate::enemigo::Herida {
    let g = golpe_con_pieza(ib, 0, dano, Vec3Fx::default(), pa, pb, None, 0);
    herida_de(&g, frente)
}

/// La herida que [`Mundo::danar_enemigo`] hace al soldado o al perro con el golpe `g`.
fn herida_de(g: &Golpe, frente: [i32; 2]) -> crate::enemigo::Herida {
    crate::enemigo::Herida {
        pieza: g.pieza,
        dano: g.dano,
        tipo: g.tipo,
        desde: Vec3Fx::de_unidades(g.origen.map(|c| c as i16)),
        centro: g.centro,
        frente,
        de_actor: g.de_actor,
        con_pieza: g.con_pieza.then_some(g.pos.y.0),
    }
}

/// `IS_HIT_PART`: la pieza golpea (`PART_HIT5`, `PART_HIT6`, `PART_HIT9`).
pub(crate) fn es_golpe(clase: i32) -> bool {
    matches!(clase, 5 | 6 | 9)
}

/// La velocidad `v` (16.16) en unidades. Pública para las pruebas del oráculo.
pub fn unidades_vel(v: Vec3Fx) -> [i32; 3] {
    [v.x.0 >> 16, v.y.0 >> 16, v.z.0 >> 16]
}

/// El golpe del proyectil `p` en la pieza `pieza` de `o`, con el daño del proyectil.
fn golpe(p: &Proyectil, o: &Objetivo, pieza: usize) -> Golpe {
    let q = o.piezas_para(p.clase)[pieza];
    golpe_en(p, pieza, q.clase, q.pos)
}

/// La herida que [`Mundo::danar_enemigo`] hace con el proyectil `p` a la pieza `pieza` (de clase `clase`, en
/// `centro`), con `frente`: para las pruebas frente al nativo.
pub fn herida_de_proyectil(
    p: &Proyectil,
    pieza: usize,
    clase: i32,
    centro: [i32; 3],
    frente: [i32; 2],
) -> crate::enemigo::Herida {
    herida_de(&golpe_en(p, pieza, clase, centro), frente)
}

/// La herida que [`Mundo::danar_enemigo`] hace con la pieza de daño de la explosión `ex` a la pieza `pieza` (de clase
/// `clase`, en `centro`), con `frente`: para las pruebas frente al nativo.
pub fn herida_de_explosion(
    ex: &Explosion,
    pieza: usize,
    clase: i32,
    centro: [i32; 3],
    frente: [i32; 2],
) -> crate::enemigo::Herida {
    herida_de(&golpe_de_explosion(ex, pieza, clase, centro), frente)
}

/// El golpe de la pieza de daño de la explosión `ex` a la pieza `pieza` (de clase `clase`, en `centro`).
fn golpe_de_explosion(ex: &Explosion, pieza: usize, clase: i32, centro: [i32; 3]) -> Golpe {
    Golpe {
        pieza,
        clase,
        dano: ex.dano,
        tipo: crate::enemigo::tipo::EXPLOSION,
        explosion: Some((ex.pos, true)),
        previo: ex.pos,
        pos: ex.pos,
        dir: [0, 0, 0x1000],
        origen: unidades(ex.pos),
        centro,
        con_pieza: true,
        arma: ex.arma,
        de_actor: false,
        carne: false,
        culatazo: false,
        cuerpo: false,
        contado: ex.contado,
        autor: ex.autor,
        en_cuerpo: false,
    }
}

/// El golpe del proyectil `p` a la pieza `pieza`, de clase `clase`, en `centro`.
fn golpe_en(p: &Proyectil, pieza: usize, clase: i32, centro: [i32; 3]) -> Golpe {
    // La granada toca con su pieza (`PART_HIT5`, con su mismo daño en los modelos del disco); lo demás
    // es un disparo.
    let granada = p.clase == Clase::Granada;
    Golpe {
        pieza,
        clase,
        dano: p.dano,
        tipo: tipo_de(p),
        explosion: None,
        previo: p.previo,
        pos: p.pos,
        // La tercera columna de su matriz (`Player_OnDamage`).
        dir: p.eje,
        origen: unidades(if granada { p.pos } else { p.previo }),
        centro,
        con_pieza: granada,
        arma: arma_de(p),
        contado: p.contado,
        de_actor: matches!(p.tirador, Tirador::Enemigo(_)),
        carne: matches!(p.clase, Clase::Bala | Clase::Perdigon),
        culatazo: false,
        cuerpo: false,
        autor: autor_de(p),
        en_cuerpo: !granada,
    }
}

/// La guiñada (16.16) del rumbo en planta de la velocidad `v` (`Vec_DirToAngles`); 0 si no se mueve
/// en planta.
pub fn rumbo_de(v: Vec3Fx) -> i32 {
    ratan2(v.x.0, v.z.0) << 16
}

/// El jugador que disparó el proyectil `p`.
fn autor_de(p: &Proyectil) -> Option<u8> {
    match p.tirador {
        Tirador::Jugador(i) => Some(i),
        Tirador::Enemigo(_) => None,
    }
}

/// El arma de un proyectil del jugador (`shotWeapon`; −1, ninguna): las de la ametralladora fija no
/// cuentan como aciertos ni dan arma a la baja.
fn arma_de(p: &Proyectil) -> Option<u8> {
    match p.tirador {
        Tirador::Jugador(_) if p.arma != ARMA_FIJA => Some(p.arma),
        _ => None,
    }
}

/// El tipo del objeto del proyectil (`Obj.type`), que el soldado guarda en `VAR_HURT_BY`: toda granada
/// es `TYPE_GRENADE` (`Grenade_Create`) y todo cohete `TYPE_ROCKET`; las balas de los soldados,
/// `TYPE_ENEMY_BULLET`; las del jugador, `TYPE_PELLET` con los subfusiles, el BAR y la escopeta y
/// `TYPE_BULLET` con las demás (`Player_Fire`).
fn tipo_de(p: &Proyectil) -> i32 {
    use crate::armas::tipo as arma;
    use crate::enemigo::tipo;
    match (p.clase, p.tirador) {
        (Clase::Granada, _) => tipo::GRANADA,
        (Clase::Cohete, _) => tipo::COHETE,
        (_, Tirador::Enemigo(_)) => tipo::BALA_ENEMIGA,
        _ if p.arma == ARMA_FIJA => tipo::BALA_ENEMIGA,
        (Clase::Perdigon, _) => tipo::PERDIGON,
        _ if matches!(p.arma, arma::SUBFUSIL | arma::THOMPSON | arma::BAR) => tipo::PERDIGON,
        _ => tipo::BALA,
    }
}

/// Lo que hace `Player_ThrowGrenade` tras crear la granada en la mano: que no nazca bajo el suelo (a 0x20 sobre
/// él, con la subida limitada a 0x37), ni detrás de una pared (se traza hacia la mano desde un punto
/// tan atrás como la mano dista del cuerpo y, si choca, se pone 5/1024 del eje más atrás del choque) ni al otro
/// lado de alguien: si la recta de ese tramo cruza una de las `esferas` de límites de los demás (las de los vivos y las
/// de los objetos), por lejos que esté, empieza en el punto de atrás. Pública para las pruebas del oráculo.
pub fn colocar_granada(
    esc: &Escenario,
    esferas: &[([i16; 3], i32)],
    p: &mut Proyectil,
    cuerpo: Vec3Fx,
    suelo: Fx,
) {
    let bajo_suelo = |p: &mut Proyectil| {
        if suelo.0 < p.pos.y.0 {
            p.pos.y = Fx(suelo.0 - 0x20_0000);
            true
        } else {
            false
        }
    };
    if bajo_suelo(p) && p.granada.vel_y > 0x37_0000 {
        p.poner_vel_y(0x37_0000);
    }
    let dir = p.eje;
    let (a, b) = (unidades(p.pos), unidades(cuerpo));
    let (dx, dz) = ((a[0] - b[0]).abs(), (a[2] - b[2]).abs());
    let dist = dx.max(dz) + (dx.min(dz) >> 2);
    let atras = mas(p.pos, dir.map(|c| ((-c * dist) >> 12) << 16));
    // `World_TraceLine(&grenade->pos, &pos, …)`: desde el punto de atrás hacia la mano.
    if let Some(c) = rayo::mundo(esc, atras, p.pos) {
        let q: [i32; 3] = std::array::from_fn(|k| i32::from(c.punto[k]) + ((-dir[k] * 5) >> 10));
        p.pos = Vec3Fx::de_unidades(q.map(|c| c as i16));
        bajo_suelo(p);
    }
    p.previo = atras;
    let v = [
        p.pos.x.0.wrapping_sub(atras.x.0),
        p.pos.y.0.wrapping_sub(atras.y.0),
        p.pos.z.0.wrapping_sub(atras.z.0),
    ];
    let v = libgte::vector_normal(v.map(|c| c >> 16))
        .0
        .map(|c| c as i16);
    if esferas
        .iter()
        .any(|&(c, r)| rayo::esfera(atras, c, r, v).is_some())
    {
        p.pos = atras;
        p.eje = direccion(p.rot[1] >> 16, p.rot[0] >> 16);
        p.granada.limites.centro = crate::objetos::unidades(atras);
    }
}

/// El punto del tramo de `desde` a `hasta` más cercano a `c` (unidades): donde el proyectil toca la
/// pieza.
fn mas_cercano(desde: Vec3Fx, hasta: Vec3Fx, c: [i32; 3]) -> Vec3Fx {
    let a = unidades(desde).map(i64::from);
    let b = unidades(hasta).map(i64::from);
    let v: [i64; 3] = std::array::from_fn(|k| b[k] - a[k]);
    let largo: i64 = v.iter().map(|x| x * x).sum();
    if largo == 0 {
        return desde;
    }
    let t: i64 = (0..3).map(|k| (i64::from(c[k]) - a[k]) * v[k]).sum();
    let t = t.clamp(0, largo);
    let p: [i16; 3] = std::array::from_fn(|k| (a[k] + v[k] * t / largo) as i16);
    Vec3Fx::de_unidades(p)
}

/// La recta con la que `Obj_CollideAll` traza una bala de `desde` (`prevPos`) a `hasta` (objects.c:1384-1398): lo
/// que se ha movido, restado en 16.16 y luego sin decimales, hecho unitario con `VectorNormalSS` (aproximado), y el
/// cuadrado de su largo. Si no se ha movido, el `eje` de su matriz.
fn recta(desde: Vec3Fx, hasta: Vec3Fx, eje: [i32; 3]) -> ([i16; 3], i32) {
    let v = [
        hasta.x.0.wrapping_sub(desde.x.0),
        hasta.y.0.wrapping_sub(desde.y.0),
        hasta.z.0.wrapping_sub(desde.z.0),
    ]
    .map(|c| c >> 16);
    let (dir, largo_sq) = libgte::vector_normal(v);
    if dir == [0; 3] {
        return (eje.map(|c| c as i16), largo_sq);
    }
    (dir.map(|c| c as i16), largo_sq)
}

/// `Obj_PartsTouch`: la primera pareja de piezas de dos jugadores que se tocan, por las del primero.
fn primera_pareja(oa: &Objetivo, ob: &Objetivo) -> Option<(usize, usize)> {
    oa.piezas.iter().enumerate().find_map(|(ia, pa)| {
        if pa.clase == PIEZA_APAGADA {
            return None;
        }
        ob.piezas.iter().enumerate().find_map(|(ib, pb)| {
            let d: i64 = (0..3)
                .map(|n| i64::from(pb.pos[n] - pa.pos[n]).pow(2))
                .sum();
            let r = i64::from(oa.radios[ia] + ob.radios[ib]);
            (pb.clase != PIEZA_APAGADA && r * r - d > 0).then_some((ia, ib))
        })
    })
}

/// `Obj_PartsTouch` con una sola pieza de radio `radio` en `c`: la primera pieza del blanco `o` que toca.
fn pieza_que_toca(o: &Objetivo, c: [i32; 3], radio: i32) -> Option<usize> {
    o.piezas.iter().zip(&o.radios).position(|(p, &r)| {
        let d: i64 = (0..3).map(|k| i64::from(p.pos[k] - c[k]).pow(2)).sum();
        p.clase != PIEZA_APAGADA && d < i64::from(r + radio).pow(2)
    })
}

/// Si un proyectil de `tirador` no da a `quien`.
fn salta(quien: Quien, tirador: Tirador, arma: u8, clase: Clase) -> bool {
    match (tirador, quien) {
        // Las de la ametralladora fija no dan a ningún jugador (su `collideMask`).
        (Tirador::Jugador(i), Quien::Jugador(j) | Quien::Muerto(j)) => {
            usize::from(i) == j || arma == ARMA_FIJA
        }
        (Tirador::Enemigo(h), Quien::Enemigo(k)) => clase != Clase::Cohete || h == k,
        _ => false,
    }
}

/// El blanco y la pieza en que da la bala o el cohete `p`, que va de `previo` a `hasta`: el de la pieza más cercana a
/// `previo` entre los que cruza.
fn trazar(objetivos: &[Objetivo], p: &Proyectil, hasta: Vec3Fx) -> Option<(usize, usize)> {
    let (desde, clase) = (p.previo, p.clase);
    let a = unidades(desde);
    let (dir, max) = recta(desde, hasta, p.eje);
    let mut mejor: Option<(usize, usize, i64)> = None;
    for (k, o) in objetivos.iter().enumerate() {
        if salta(o.quien, p.tirador, p.arma, clase) {
            continue;
        }
        // La recta tiene que cruzar antes su esfera de límites (`Obj_TraceFromPrev`, objects.c:1204 y 1412): las
        // piezas que asoman de ella no reciben.
        if let Some((centro, radio)) = o.limites
            && rayo::esfera(desde, centro, radio, dir).is_none()
        {
            continue;
        }
        let Some(p) = rayo::piezas(desde, dir, max, o.piezas_para(clase)) else {
            continue;
        };
        let c = o.piezas_para(clase)[p].pos;
        let d: i64 = (0..3).map(|q| i64::from(c[q] - a[q]).pow(2)).sum();
        if mejor.is_none_or(|m| d < m.2) {
            mejor = Some((k, p, d));
        }
    }
    mejor.map(|(k, p, _)| (k, p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comando::{Comando, accion};
    use crate::entidad::{Anim, Animacion, Blanco, Entidad};
    use crate::escenario::{ModeloGolpe, Parte};
    use crate::fijo::Angulo;
    use crate::jugador::Inicio;
    use crate::suelo::pruebas::{suelo_plano, zona};

    /// La fuente de humo (`SmokeObj_Create`, `SmokeSource_Update`, `Smoke_Update`): una bocanada por
    /// paso, con x y z de `pos − 7 + RAND(15)` y la y de `pos` (centrada, sin dispersión en y), velocidad
    /// `(−0x32 + RAND(0x64), −0x64 + RAND(0x14), −0x32 + RAND(0x64))` normalizada por `RAND(7)` y vida
    /// 0x14, en ese orden de números; sube 0x800 por paso y frena 0x18000 en planta. Con las 20
    /// ocupadas no suelta más, y nunca se acaba.
    #[test]
    fn la_fuente_de_humo_suelta_una_bocanada_por_paso() {
        let pos = Vec3Fx::de_unidades([100, -50, 300]);
        let mut f = FuenteHumo {
            pos,
            humo: Humo::fuente(),
            nacio: 0,
        };
        let mut r = crate::rand::Rand::new(7);
        let mut esperado = r.clone();
        f.paso(&mut r);
        let vivas = |f: &FuenteHumo| f.humo.bocanadas.iter().filter(|b| b.viva).count();
        assert_eq!(vivas(&f), 1);
        let x = 100 - 7 + esperado.hasta(15);
        let z = 300 - 7 + esperado.hasta(15);
        let v = [
            -0x32 + esperado.hasta(0x64),
            -0x64 + esperado.hasta(0x14),
            -0x32 + esperado.hasta(0x64),
        ];
        let rapidez = (esperado.hasta(7) << 16) >> 12;
        let n = crate::trig::vector_normal(v).0;
        let b = f.humo.bocanadas[0];
        assert_eq!(b.pos, Vec3Fx::de_unidades([x as i16, -50, z as i16]));
        assert_eq!(b.vel, n.map(|c| c * rapidez));
        assert_eq!(b.vida, 0x14);
        assert_eq!(r, esperado);
        // Al paso siguiente avanza, sube y frena.
        f.paso(&mut r);
        let b1 = f.humo.bocanadas[0];
        assert_eq!(b1.vida, 0x13);
        let frena = |v: i32| {
            if v.abs() > 0x1_8000 {
                v - v.signum() * 0x1_8000
            } else {
                0
            }
        };
        let sube = if b.vel[1].abs() < 0xF_0000 || (b.vel[1] ^ -0x800) < 0 {
            b.vel[1] - 0x800
        } else {
            b.vel[1]
        };
        assert_eq!(b1.vel, [frena(b.vel[0]), sube, frena(b.vel[2])]);
        assert_eq!(vivas(&f), 2);
        for _ in 0..100 {
            f.paso(&mut r);
        }
        assert_eq!(vivas(&f), BOCANADAS);
        assert_eq!(f.humo.quedan, 0x7FFF - 1);
    }

    /// El efecto 2 de los guiones crea una fuente de humo quieta en la entidad (`SpawnEffect`,
    /// event.c:147-151), sin explosión ni sonido, que empieza a echar humo en el paso siguiente.
    #[test]
    fn el_efecto_2_crea_una_fuente_de_humo() {
        let mut esc = escenario();
        esc.guion.entidades = vec![crate::guion::DefEntidad {
            clase: 1,
            pos: [10, -20, 30],
            ..Default::default()
        }];
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.efecto(&esc, None, Some(0), 2);
        assert!(m.explosiones.is_empty());
        assert_eq!(m.fuentes_humo.len(), 1);
        assert_eq!(m.fuentes_humo[0].pos, Vec3Fx::de_unidades([10, -20, 30]));
        m.paso(&esc, &[Comando::default()]);
        m.paso(&esc, &[Comando::default()]);
        assert!(m.fuentes_humo[0].humo.bocanadas.iter().any(|b| b.viva));
    }

    #[test]
    fn el_humo_del_cohete_se_acaba() {
        let mut r = crate::rand::Rand::new(1);
        let mut h = Humo::nuevo(Vec3Fx::new(Fx(0), Fx(0), Fx(200 << 16)));
        let pos = Vec3Fx::new(Fx(0), Fx(-500 << 16), Fx(0));
        assert!(h.paso(pos, &mut r));
        let vivas = h.bocanadas.iter().filter(|b| b.viva).count();
        assert!((3..=5).contains(&vivas), "{vivas}");
        // Salen junto al cohete, hacia delante y hacia arriba.
        for b in h.bocanadas.iter().filter(|b| b.viva) {
            assert!(
                (0..5).contains(&(b.pos.x.0 >> 16)) && (-500..-495).contains(&(b.pos.y.0 >> 16))
            );
            assert!(b.vel[2] > 0 && b.vel[1] < 0 && (6..14).contains(&b.vida));
        }
        // El paso siguiente no suelta.
        assert!(h.paso(pos, &mut r));
        assert_eq!(h.bocanadas.iter().filter(|b| b.viva).count(), vivas);
        // Con 100 bocanadas de 3 a 5 cada dos pasos y vidas de hasta 13, se acaba antes de 100 pasos.
        let n = (0..200).take_while(|_| h.paso(pos, &mut r)).count();
        assert!((30..100).contains(&n), "{n}");
    }

    /// Un suelo plano grande con las armas de 1_1 y un modelo de blanco (id 7) con cabeza a la altura
    /// del ojo y cuerpo debajo.
    fn escenario() -> Escenario {
        Escenario {
            zonas: vec![zona(
                [-5000, -5000, 5000, 5000],
                &suelo_plano(-5000, -5000, 5000, 5000, 0),
            )],
            armas: crate::armas::pruebas::ranuras(),
            golpes: vec![ModeloGolpe {
                id: 7,
                partes: vec![
                    Parte {
                        clase: parte::NORMAL,
                        radio: 20,
                        zonas: 1,
                        dano: 0,
                        dano_base: 0,
                    },
                    Parte {
                        clase: parte::NORMAL,
                        radio: 50,
                        zonas: 2,
                        dano: 0,
                        dano_base: 0,
                    },
                ],
                centros: vec![vec![vec![[0, -240, 0], [0, -120, 0]]]],
            }],
            ..Default::default()
        }
    }

    fn inicio(z: i16, guinada: i32) -> Inicio {
        Inicio {
            pos: Vec3Fx::de_unidades([0, 0, z]),
            guinada: Angulo::de_unidades(guinada),
            cabeceo: Angulo(0),
        }
    }

    /// El jugador 0 con munición dispara manteniendo el botón `pasos` pasos.
    fn disparar(m: &mut Mundo, esc: &Escenario, pasos: usize) {
        let n = m.jugadores.len();
        m.paso(esc, &vec![Comando::default(); n]);
        m.jugadores[0].armas.municion[0] = 30;
        for _ in 0..pasos {
            let mut c = vec![Comando::default(); n];
            c[0].acciones = accion::DISPARAR;
            m.paso(esc, &c);
        }
    }

    #[test]
    fn la_marca_queda_en_el_plano_y_dentro_del_triangulo() {
        let mut rand = crate::rand::Rand::new(1);
        // Una pared que mira a −z, de x −100 a 100 e y −200 a 0.
        let tri = [[-100, 0, 50], [100, 0, 50], [-100, -200, 50]];
        let (e, _) = esquinas_marca([0, -100, 50], [0, 0, -0x8000], &tri, rand.hasta(4) + 5);
        assert!(e.iter().all(|c| c[2] == 50), "{e:?}");
        let lado = e[1][0] - e[0][0];
        assert!(
            (10..=16).contains(&lado) && e[2][1] - e[0][1] == lado,
            "{e:?}"
        );
        // Junto al borde de la derecha, se corre hacia dentro.
        let (e, encajado) =
            esquinas_marca([98, -100, 50], [0, 0, -0x8000], &tri, rand.hasta(4) + 5);
        assert!(e.iter().all(|c| c[0] <= 100), "{e:?}");
        // El punto también queda encajado (`Decal_FitOn*` lo mueven en su sitio).
        assert!(encajado[0] < 98 && encajado[0] + 5 <= 100, "{encajado:?}");
        // En el suelo, el cuadrado queda tumbado.
        let suelo = [[-100, 0, -100], [100, 0, -100], [-100, 0, 100]];
        let (e, _) = esquinas_marca([0, 0, 0], [0, -0x8000, 0], &suelo, rand.hasta(4) + 5);
        assert!(e.iter().all(|c| c[1] == 0), "{e:?}");
    }

    #[test]
    fn un_jugador_hiere_a_otro() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(1500, 2048));
        disparar(&mut m, &esc, 30);
        let herido = &m.jugadores[1];
        // Cada bala quita el daño del arma (0x20000) en una pieza normal.
        let perdida = crate::armas::VIDA_MAX - herido.vida;
        assert!(perdida > 0 && perdida % 0x2_0000 == 0, "{perdida:#x}");
        assert!(
            herido.golpes[0] > 0,
            "la flecha de delante: {:?}",
            herido.golpes
        );
        assert!(herido.sacudida_pasos > 0 || herido.temblor != 0);
        // A sí mismo no se da.
        assert_eq!(m.jugadores[0].vida, crate::armas::VIDA_MAX);
    }

    #[test]
    fn el_jugador_invulnerable_no_pierde_salud() {
        // Con pasos de invulnerabilidad (`invulnFrames`, que pone el programa del arma) `Obj_Hurt` no
        // hace nada: ni daño, ni la flecha del golpe, ni lo cuenta (obj_collide.c, `Obj_Hurt`).
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(1500, 2048));
        m.paso(&esc, &[Comando::default(), Comando::default()]);
        m.jugadores[0].armas.municion[0] = 30;
        for _ in 0..30 {
            m.jugadores[1].armas.anim.invulnerable = 100;
            let mut c = vec![Comando::default(); 2];
            c[0].acciones = accion::DISPARAR;
            m.paso(&esc, &c);
        }
        let herido = &m.jugadores[1];
        assert_eq!(herido.vida, crate::armas::VIDA_MAX);
        assert_eq!(herido.golpes, [0; 4]);
        assert_eq!(m.estadisticas.recibidos, 0);
    }

    #[test]
    fn un_jugador_golpea_a_otro_cuerpo_a_cuerpo() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(1500, 2048));
        m.paso(&esc, &[Comando::default(); 2]);
        // `Player_OnDamage` de LEVEL2P con la pieza que golpea del otro jugador.
        let dano = 0x5_0000;
        for p in &mut m.jugadores[0].armas.piezas {
            p.clase = parte::GOLPEA;
            p.dano = dano;
        }
        let clase = m.jugadores[1].armas.piezas[0].clase;
        m.golpe_entre_jugadores(&esc, 1, 0, 0, 0, &[]);
        assert_eq!(
            crate::armas::VIDA_MAX - m.jugadores[1].vida,
            escalar(dano, clase)
        );
        assert!(m.jugadores[1].sacudida_pasos > 0);
        // Un golpe por movimiento: la pieza que dio vuelve a ser normal y las demás se gastan.
        let piezas: Vec<_> = m.jugadores[0]
            .armas
            .piezas
            .iter()
            .map(|p| p.clase)
            .collect();
        assert_eq!(piezas[0], parte::NORMAL);
        assert!(
            piezas[1..].iter().all(|&c| c == parte::GASTADA),
            "{piezas:?}"
        );
        // Con la pieza gastada ya no hace nada.
        let vida = m.jugadores[1].vida;
        m.golpe_entre_jugadores(&esc, 1, 0, 0, 1, &[]);
        assert_eq!(m.jugadores[1].vida, vida);
    }

    #[test]
    fn disparar_y_recibir_vibran() {
        use crate::jugador::Vibracion;
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(1500, 2048));
        m.paso(&esc, &[Comando::default(); 2]);
        m.jugadores[0].armas.municion[0] = 30;
        let (mut tiro, mut golpe) = (None, None);
        for _ in 0..30 {
            let mut c = [Comando::default(); 2];
            c[0].acciones = accion::DISPARAR;
            m.paso(&esc, &c);
            tiro = tiro.or(m.jugadores[0].vibracion);
            golpe = golpe.or(m.jugadores[1].vibracion);
        }
        let v = |pequeno, grande, pasos, bits| {
            Some(Vibracion {
                pequeno,
                grande,
                pasos,
                bits,
            })
        };
        assert_eq!(tiro, v(false, 0x64, 3, 0));
        assert_eq!(golpe, v(true, 0xFF, 2, 0));
    }

    #[test]
    fn matar_a_otro_jugador_suma_una_baja() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(1500, 2048));
        m.paso(&esc, &[Comando::default(); 2]);
        m.jugadores[1].vida = 0x1_0000;
        disparar(&mut m, &esc, 30);
        assert!(m.jugadores[1].muerte > 0);
        assert_eq!(m.jugadores[0].partida.bajas, 1);
        assert!(m.jugadores[0].partida.burla);
        assert_eq!(m.jugadores[1].partida.bajas, 0);
    }

    #[test]
    fn los_potenciadores_de_dano_y_aquiles() {
        use crate::partida::Poder;
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(1500, 2048));
        m.paso(&esc, &[Comando::default(); 2]);
        // Más daño con 1: el doble de los 0x20000 de cada bala.
        m.conceder(0, Poder::MasDano, 1);
        disparar(&mut m, &esc, 30);
        let perdida = crate::armas::VIDA_MAX - m.jugadores[1].vida;
        assert!(perdida > 0 && perdida % 0x4_0000 == 0, "{perdida:#x}");
        // Con el talón de Aquiles (sin piezas del talón), cada golpe quita 1.
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(1500, 2048));
        m.paso(&esc, &[Comando::default(); 2]);
        m.jugadores[1]
            .partida
            .potenciadores
            .push(crate::partida::Potenciador {
                poder: Poder::Aquiles,
                tiempo: 1000,
            });
        disparar(&mut m, &esc, 30);
        let perdida = crate::armas::VIDA_MAX - m.jugadores[1].vida;
        assert!((1..=30).contains(&perdida), "{perdida:#x}");
    }

    /// La partida con un cuerpo de una sola pieza, de la zona `zonas`, que cuelga de la raíz en `offset`.
    fn con_cuerpos(zonas: i32, offset: [i16; 3]) -> Escenario {
        use crate::cuerpo::{ModeloCuerpo, ParteCuerpo, Postura};
        let mut esc = escenario();
        let modelo = ModeloCuerpo {
            poses: vec![vec![Postura::default()]],
            huesos: Vec::new(),
            partes: vec![ParteCuerpo {
                clase: parte::NORMAL,
                radio: 60,
                zonas,
                juntas: [0xFFFF; 2],
                offset,
            }],
        };
        esc.partida.modelos = [modelo.clone(), modelo];
        esc
    }

    /// `Obj_RayParts` y `Obj_DefaultOnDamage` de LEVEL2P (obj_collide.c:826-835, 647-654): las balas dan en las piezas
    /// del cuerpo visible, y no en las del arma, y con su zona hace Aquiles el doble del daño o 1 (:673-685); un
    /// culatazo y una explosión, en las del arma, que no tienen esa zona.
    #[test]
    fn las_balas_dan_en_el_cuerpo() {
        use crate::partida::{Poder, Potenciador};
        let mundo = |esc: &Escenario, aquiles| {
            let mut m = Mundo::new(1);
            m.add_jugador(inicio(0, 0));
            m.add_jugador(inicio(1500, 2048));
            m.paso(esc, &[Comando::default(); 2]);
            if aquiles {
                m.jugadores[1].partida.potenciadores.push(Potenciador {
                    poder: Poder::Aquiles,
                    tiempo: 1000,
                });
            }
            m
        };
        let perdida = |esc: &Escenario, aquiles| {
            let mut m = mundo(esc, aquiles);
            disparar(&mut m, esc, 30);
            crate::armas::VIDA_MAX - m.jugadores[1].vida
        };
        // Por donde van las balas de este mundo, o a un lado (y las piezas del arma, donde estaban).
        let (en_medio, al_lado) = ([0, -40, 0], [400, -40, 0]);
        let normal = perdida(&con_cuerpos(1, en_medio), false);
        assert!(normal > 0 && normal % 0x2_0000 == 0, "{normal:#x}");
        assert_eq!(perdida(&con_cuerpos(1, al_lado), false), 0);
        // El talón es de cada pieza.
        let tiros = normal / 0x2_0000;
        assert_eq!(perdida(&con_cuerpos(1, en_medio), true), tiros);
        assert_eq!(
            perdida(&con_cuerpos(0x200, en_medio), true),
            tiros * 0x4_0000
        );
        // Los demás golpes, con el cuerpo a un lado, dan igual y sin talón.
        let esc = con_cuerpos(0x200, al_lado);
        for aquiles in [false, true] {
            let mut m = mundo(&esc, aquiles);
            for p in &mut m.jugadores[0].armas.piezas {
                p.clase = parte::GOLPEA;
                p.dano = 0x5_0000;
            }
            m.golpe_entre_jugadores(&esc, 1, 0, 0, 0, &[]);
            let d = crate::armas::VIDA_MAX - m.jugadores[1].vida;
            assert_eq!(d == 1, aquiles, "{d:#x}");
        }
        let o = &mundo(&esc, false).objetivos(&esc)[1];
        assert_eq!(o.piezas_para(Clase::Granada).len(), o.piezas.len());
        assert_eq!(o.piezas_para(Clase::Cohete).len(), 1);
    }

    /// En la partida, las piezas del arma van con la última pose dibujada (`Obj_CalcHitPoints` con las articulaciones
    /// del dibujo del paso anterior); en los niveles, con la de ahora.
    #[test]
    fn las_piezas_del_arma_van_con_la_pose_dibujada() {
        let mut esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.paso(&esc, &[Comando::default()]);
        let j = &mut m.jugadores[0];
        let k = {
            let a = j.armas.arma(&esc.armas).unwrap();
            let n = a.partes.len();
            let id = a.tipo;
            let a = esc.armas.iter_mut().find(|a| a.tipo == id);
            let a = a.unwrap();
            a.centros = vec![vec![vec![[0, 0, 100]; n], vec![[0, 0, 300]; n]]];
            a.partes.iter().position(|p| p.junta < 0xFFFE).unwrap()
        };
        j.giro.pose = (0, 0);
        (j.armas.anim.pose.anim, j.armas.anim.pose.fotograma) = (0, 1);
        let z = m.entidad_jugador(0).unwrap().pos.z.0 >> 16;
        for (activa, lejos) in [(true, 100), (false, 300)] {
            esc.partida.activa = activa;
            assert_eq!(m.objetivos(&esc)[0].piezas[k].pos[2] - z, lejos);
        }
    }

    /// `Projectile_OnCollide` con `PROJ_RICOCHETS`: contra una pared que mira a −z, lo que sube hacia +z sale hacia −z,
    /// plano, con la misma rapidez y desde el punto del choque.
    #[test]
    fn el_rebote_refleja_el_rumbo_en_planta() {
        assert_eq!(
            rumbo_reflejado(direccion(0x155, 0x100), [0, 0, -0x8000]) >> 16,
            0x801 - 0x155
        );
        // En una cuesta de 45°, la altura del eje no cuenta: pierde lo que iba hacia ella y sigue de lado (con la altura
        // rebotaría hacia atrás, a 0x600).
        let cuesta = [0, -0x5A82, -0x5A82];
        let rumbo = rumbo_reflejado([2000, 2000, 2000], cuesta) >> 16;
        assert!((rumbo - 0x400).abs() <= 2, "{rumbo:#x}");
        let esc = escenario();
        let mut m = Mundo::new(1);
        let (yo, en) = (Tirador::Jugador(0), Vec3Fx::de_unidades([0, -300, 0]));
        let mut p = Proyectil::nuevo(Clase::Bala, yo, 0, en, [-0x400, 0, 0], 600, 0, 15);
        p.rebota = true;
        m.proyectiles.push(p);
        m.paso_proyectiles(&esc);
        let p = &m.proyectiles[0];
        assert_eq!((p.pos.y, p.rot[0], p.rapidez), (Fx(0), 0, 600 << 16));
        assert_eq!(p.vel.y, Fx(0));
    }

    #[test]
    fn el_truco_del_dano_cuadruplica_las_balas() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(1500, 2048));
        let mut c = vec![Comando::default(); 2];
        c[0].acciones = accion::TRUCO_DANO;
        m.paso(&esc, &c);
        assert!(m.jugadores[0].truco_dano);
        disparar(&mut m, &esc, 30);
        let perdida = crate::armas::VIDA_MAX - m.jugadores[1].vida;
        assert!(perdida > 0 && perdida % 0x8_0000 == 0, "{perdida:#x}");
    }

    /// `CHEAT_INVINCIBLE` (player.c:1343-1347): las balas no le quitan salud ni encienden la flecha del golpe.
    #[test]
    fn con_el_truco_de_invencible_las_balas_no_quitan_salud() {
        let esc = escenario();
        for invencible in [false, true] {
            let mut m = Mundo::new(1);
            m.add_jugador(inicio(0, 0));
            m.add_jugador(inicio(1500, 2048));
            if invencible {
                m.jugadores[1].trucos = crate::grabacion::truco::INVENCIBLE;
            }
            disparar(&mut m, &esc, 30);
            let perdida = crate::armas::VIDA_MAX - m.jugadores[1].vida;
            assert_eq!(perdida == 0, invencible, "{perdida:#x}");
            assert_eq!(m.jugadores[1].golpes == [0; 4], invencible);
        }
    }

    /// `CHEAT_RICOCHET` (`Bullet_Create`, projectile.c:1230): las balas del jugador rebotan.
    #[test]
    fn con_el_truco_de_rebote_las_balas_rebotan() {
        let esc = escenario();
        for rebote in [false, true] {
            let mut m = Mundo::new(1);
            m.add_jugador(inicio(0, 0));
            if rebote {
                m.jugadores[0].trucos = crate::grabacion::truco::REBOTE;
            }
            disparar(&mut m, &esc, 6);
            assert!(!m.proyectiles.is_empty());
            assert!(m.proyectiles.iter().all(|p| p.rebota == rebote));
        }
    }

    #[test]
    fn un_tiro_en_la_cabeza_mata() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        let h = m.entidades.crear(Entidad {
            // La mira va 11 líneas por debajo del centro (8/5 más en el mundo: la fila de arriba de la vista en
            // `Player_UpdateAim`) a la profundidad del zum por 16: a 1200, la cabeza de un blanco con los pies
            // unas 55 unidades más abajo (le da entre 40 y 70).
            pos: Vec3Fx::de_unidades([0, 55, 1200]),
            rot: [Angulo(0); 3],
            modelo: Some(7),
            anim: Some(Anim {
                animaciones: vec![Animacion {
                    numero: 0,
                    fotogramas: 1,
                }],
                actual: 0,
                fotograma: 0,
            }),
            blanco: Some(Blanco {
                vida: 0x64_0000,
                casco: false,
                muerto: false,
                suelta: 0,
                cantidad: 0,
            }),
        });
        disparar(&mut m, &esc, 30);
        let b = m.entidades.get(h).unwrap().blanco.unwrap();
        assert!(b.muerto);
        assert_eq!(b.vida, 0);
        // Las balas que dan en el blanco no dejan marca; las de después, que bajan hacia la mira, dan en
        // el suelo más allá.
        assert!(m.marcas.lista.iter().all(|x| x.punto[2] > 1200));
    }

    #[test]
    fn la_bala_deja_marca_en_el_suelo() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(Inicio {
            cabeceo: Angulo::de_unidades(-300),
            ..inicio(0, 0)
        });
        disparar(&mut m, &esc, 30);
        assert_eq!(m.marcas.lista.len(), 1);
        assert!(m.marcas.lista[0].punto[1].abs() <= 1);
        assert!(m.proyectiles.is_empty());
    }

    /// Una caja de 100 × 400 × 100 en z = 300 entre el jugador y donde su bala da en el suelo, de un
    /// objeto del tipo `tipo` con 100 de vida.
    fn con_caja(tipo: i32) -> Escenario {
        let mut esc = escenario();
        let mut c = crate::objetos::Caja::new([0, 0, 300], [0; 3], [-50, -400, -50], [50, 0, 50]);
        c.objeto = Some(0);
        esc.cajas = vec![c];
        esc.objetos = vec![crate::escenario::DefObjeto {
            tipo,
            pos: [0, 0, 300],
            caja: Some(0),
            vida: 100,
            danable: true,
            ..Default::default()
        }];
        esc
    }

    #[test]
    fn la_bala_atraviesa_la_caja_invisible() {
        // Contra una `TYPE_BOX` la bala la daña y sigue hasta el suelo (`Projectile_OnTouch`).
        let esc = con_caja(crate::escenario::TIPO_CAJA);
        let mut m = Mundo::new(1);
        m.add_jugador(Inicio {
            cabeceo: Angulo::de_unidades(-300),
            ..inicio(0, 0)
        });
        m.add_objeto(&esc, 0);
        disparar(&mut m, &esc, 30);
        assert_eq!(m.marcas.lista.len(), 1);
        assert!(m.marcas.lista[0].punto[2] > 350, "{:?}", m.marcas.lista);
        assert!(m.objetos[0].vida < 100 << 16);
    }

    #[test]
    fn la_bala_se_para_en_un_objeto_con_chispas() {
        // Contra un `TYPE_PROP` se para en su caja, con chispazo, y lo daña.
        let esc = con_caja(0x1770);
        let mut m = Mundo::new(1);
        m.add_jugador(Inicio {
            cabeceo: Angulo::de_unidades(-300),
            ..inicio(0, 0)
        });
        m.add_objeto(&esc, 0);
        m.paso(&esc, &[Comando::default()]);
        m.jugadores[0].armas.municion[0] = 30;
        let mut chispas = 0;
        for _ in 0..30 {
            let c = Comando {
                acciones: accion::DISPARAR,
                ..Comando::default()
            };
            m.paso(&esc, &[c]);
            chispas += m.impactos.len();
            for &(p, n) in &m.impactos {
                assert!((240..=260).contains(&p[2]), "{p:?}");
                assert!(n[2] < 0, "{n:?}");
            }
        }
        assert!(chispas > 0);
        assert!(m.marcas.lista.is_empty());
        assert!(m.objetos[0].vida < 100 << 16);
        // Cada bala que lo hiere cuenta un acierto (`Obj_Hurt` con `OBJ_PROP`).
        assert_eq!(m.estadisticas.aciertos as usize, chispas);
    }

    /// Dispara con el arma 0 (la boca 60 a la derecha del ojo) con un objeto del tipo `tipo` en z = 1500
    /// tapando la recta de la mira (o, sin tipo, con otro jugador allí), y devuelve por qué x cruza la
    /// bala z = 1500.
    fn cruce_de_la_bala(tipo: Option<i32>) -> i64 {
        cruce_con(tipo, 0, None)
    }

    /// [`cruce_de_la_bala`]; sin objeto, con el otro jugador desplazado `x` a un lado y, si se da, con
    /// ese `boundRadius` (`armas.radio_limites`).
    fn cruce_con(tipo: Option<i32>, x: i32, radio: Option<i32>) -> i64 {
        let mut esc = escenario();
        let mut c = crate::objetos::Caja::new([0, 0, 1500], [0; 3], [-50, -2000, -50], [50, 0, 50]);
        c.objeto = Some(0);
        esc.cajas = vec![c];
        esc.objetos = vec![crate::escenario::DefObjeto {
            tipo: tipo.unwrap_or(0x1770),
            pos: [0, 0, 1500],
            caja: Some(0),
            vida: 100,
            danable: true,
            ..Default::default()
        }];
        esc.armas[0].boca = vec![vec![[60, 0, 100]; 64]; 16];
        esc.armas[0].cola = vec![vec![[60, 0, 0]; 64]; 16];
        let n = if tipo.is_some() { 1 } else { 2 };
        let mut m = Mundo::new(n);
        m.add_jugador(inicio(0, 0));
        if tipo.is_some() {
            m.add_objeto(&esc, 0);
        } else {
            m.add_jugador(inicio(1500, 0));
        }
        let quietos = vec![Comando::default(); n as usize];
        m.paso(&esc, &quietos);
        if tipo.is_none() {
            let e = m.jugadores[1].entidad;
            m.entidades.get_mut(e).unwrap().pos.x = Fx(x << 16);
            if let Some(r) = radio {
                m.jugadores[1].armas.radio_limites = r;
            }
        }
        m.jugadores[0].armas.municion[0] = 30;
        let mut bala = None;
        for _ in 0..30 {
            // Una animación que no suelta la mira (la de sacar el arma, 2, sí).
            m.jugadores[0].armas.poner_anim(&esc.armas, 1, true);
            let mut c = quietos.clone();
            c[0].acciones = accion::DISPARAR;
            m.paso(&esc, &c);
            if let Some(p) = m.proyectiles.first() {
                bala = Some(p.clone());
                break;
            }
        }
        let p = bala.expect("no ha salido la bala");
        // El cuerpo se vuelve unos grados para que el arma mire al blanco, y la boca con él.
        assert!((45..=60).contains(&(p.pos.x.0 >> 16)), "no sale de la boca");
        let (x0, z0) = (i64::from(p.pos.x.0), i64::from(p.pos.z.0));
        let (vx, vz) = (i64::from(p.vel.x.0), i64::from(p.vel.z.0));
        (x0 + vx * ((1500 << 16) - z0) / vz) >> 16
    }

    #[test]
    fn la_mira_se_acerca_al_objeto_que_tapa_el_blanco() {
        // Un `TYPE_PROP` alto en z = 1500 tapa la recta del ojo por la mira. `Player_UpdateAim` acerca el
        // blanco (`ctl->aim`) a lo que dista el ojo de la posición del objeto por la misma recta, y la
        // bala, que sale de la boca (a 60 a la derecha), va hacia ese punto y no hacia el de detrás.
        let x = cruce_de_la_bala(Some(0x1770));
        assert!(x.abs() < 10, "en z = 1500 la bala va por x = {x}");
    }

    #[test]
    fn la_mira_no_ve_el_v2() {
        // El V2 lleva `OBJ2_NO_AIM` (`V2_Create`, v2.c:570): la mira no se acerca a él y la bala va hacia
        // el blanco de detrás, así que en z = 1500 todavía va lejos de la recta de la mira.
        let x = cruce_de_la_bala(Some(0x1774));
        assert!(
            x.abs() >= 30,
            "la mira se ha acercado al V2: en z = 1500 la bala va por x = {x}"
        );
    }

    #[test]
    fn la_mira_ve_al_otro_jugador() {
        // En dos jugadores la mira ve al otro (`target != obj`, sin `OBJ2_NO_AIM`): con él en z = 1500,
        // la bala va hacia él.
        let x = cruce_de_la_bala(None);
        assert!(x.abs() < 10, "en z = 1500 la bala va por x = {x}");
    }

    #[test]
    fn la_mira_ve_la_caja2() {
        // `TYPE_BOX2` sale de `BoxProp_Create` como `TYPE_BOX`, con planos y sin `OBJ2_NO_AIM`
        // (prop.c:681-692): la mira la ve.
        let x = cruce_de_la_bala(Some(0x177A));
        assert!(x.abs() < 10, "en z = 1500 la bala va por x = {x}");
    }

    #[test]
    fn la_mira_usa_el_radio_del_otro_jugador() {
        // El otro jugador a 300 de la recta de la mira: con su `boundRadius` de 200 la esfera no la corta y
        // la bala sigue recta; con 400 (`QRY_BOUND_RADIUS` de su arma) sí, y la mira se le acerca.
        let x = cruce_con(None, 300, None);
        assert!(
            x.abs() >= 30,
            "con radio 200 en z = 1500 la bala va por x = {x}"
        );
        let x = cruce_con(None, 300, Some(400));
        assert!(
            x.abs() < 10,
            "con radio 400 en z = 1500 la bala va por x = {x}"
        );
    }

    #[test]
    fn la_bala_retrasada_nace_con_el_previo_en_su_sitio() {
        // Con `WEAPON_PULL_BACK` la bala retrocede desde la boca, y `Projectile_SetTracer`
        // (`Bullet_Create`, tras `Projectile_Create`) deja `prevPos = pos` ya retrocedida: su primer
        // tramo de choque empieza donde nace, no en la boca.
        let mut esc = escenario();
        esc.armas[0].banderas |= crate::armas::banderas::RETRASAR;
        esc.armas[0].boca = vec![vec![[0, 0, 100]; 64]; 16];
        esc.armas[0].cola = vec![vec![[0, 0, 0]; 64]; 16];
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.paso(&esc, &[Comando::default()]);
        m.jugadores[0].armas.municion[0] = 30;
        let mut bala = None;
        for _ in 0..30 {
            let c = Comando {
                acciones: accion::DISPARAR,
                ..Comando::default()
            };
            m.paso(&esc, &[c]);
            if let Some(p) = m.proyectiles.first() {
                bala = Some(p.clone());
                break;
            }
        }
        let p = bala.expect("no ha salido la bala");
        assert!(p.pos.z.0 >> 16 < 100, "no ha retrocedido: {:?}", p.pos);
        assert_eq!(p.previo, p.pos);
    }

    /// La granada y el cohete salen de la mano y de la boca con la matriz del cuerpo (`Obj.m`,
    /// `Weapon_GetBarrelPoints`) y con su giro, y no con los de la vista: aquí el cuerpo mira 90° a la derecha de la
    /// vista y su matriz quedó 500 más allá.
    #[test]
    fn la_granada_y_el_cohete_salen_con_la_matriz_del_cuerpo() {
        let mut esc = escenario();
        esc.armas[0].boca = vec![vec![[0, 0, 100]; 64]; 16];
        esc.armas[0].cola = vec![vec![[0, 0, 0]; 64]; 16];
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.paso(&esc, &[Comando::default()]);
        let j = &mut m.jugadores[0];
        j.giro.poner([0, 1024 << 16]);
        j.giro.pos = Vec3Fx::de_unidades([500, 0, 0]);
        let ojo = j.ojo;
        for tipo in [tipo::GRANADA, tipo::BAZOOKA] {
            m.proyectiles.clear();
            let d = Disparo {
                tipo,
                dano: 0,
                carga: 0,
            };
            m.disparar_con(&esc, 0, d, &[]);
            let p = &m.proyectiles[0];
            assert_eq!(unidades(p.pos), [600, ojo, 0], "{tipo}");
            assert!(p.vel.x.0 > 0 && p.vel.z.0 == 0, "{tipo}: {:?}", p.vel);
        }
    }

    #[test]
    fn la_granada_estalla_contra_un_objeto() {
        // Lanzada hacia la caja de un `TYPE_PROP`, estalla al darle (`Projectile_OnTouch`), antes de
        // la espoleta; contra una `TYPE_BOX`, no.
        for (tipo, estalla) in [(0x1770, true), (crate::escenario::TIPO_CAJA, false)] {
            let esc = con_caja(tipo);
            let mut m = Mundo::new(1);
            m.add_objeto(&esc, 0);
            m.proyectiles.push(granada(
                Tirador::Jugador(0),
                Vec3Fx::de_unidades([0, -100, 100]),
                0,
                40,
                0,
                &mut crate::rand::Rand::new(1),
            ));
            for _ in 0..20 {
                m.paso(&esc, &[]);
            }
            assert_eq!(m.explosiones.is_empty(), !estalla, "{tipo:#x}");
        }
    }

    #[test]
    fn una_explosion_hace_estallar_las_granadas_del_jugador() {
        // Dos granadas quietas en el suelo a 300 de una explosión: la del jugador estalla, la del
        // soldado no.
        let esc = escenario();
        let mut m = Mundo::new(1);
        for (x, t) in [
            (300, Tirador::Jugador(0)),
            (
                -300,
                Tirador::Enemigo(Handle {
                    indice: 9,
                    generacion: 0,
                }),
            ),
        ] {
            let mut g = granada(
                t,
                Vec3Fx::de_unidades([x, -20, 0]),
                0,
                0,
                0,
                &mut crate::rand::Rand::new(1),
            );
            g.gravedad = 0;
            m.proyectiles.push(g);
        }
        m.estallar(
            &esc,
            Vec3Fx::de_unidades([0, -20, 0]),
            DISPERSION_ESPOLETA,
            false,
        );
        m.paso(&esc, &[]);
        assert_eq!(m.proyectiles.len(), 1);
        assert_eq!(
            m.proyectiles[0].tirador,
            Tirador::Enemigo(Handle {
                indice: 9,
                generacion: 0
            })
        );
        assert_eq!(m.explosiones.len(), 2);
        assert_eq!(m.explosiones[1].dispersion, DISPERSION_OBJETO);
    }

    #[test]
    fn la_explosion_cercana_mata() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(2000, 0));
        m.paso(&esc, &[Comando::default(); 2]);
        m.estallar(
            &Escenario::default(),
            Vec3Fx::de_unidades([0, -20, 100]),
            DISPERSION_ESPOLETA,
            false,
        );
        m.paso(&esc, &[Comando::default(); 2]);
        assert!(m.jugadores[0].muerte > 0);
        assert_eq!(m.jugadores[1].vida, crate::armas::VIDA_MAX);
        for _ in 0..DURACION_EXPLOSION {
            m.paso(&esc, &[Comando::default(); 2]);
        }
        assert!(m.explosiones.is_empty());
    }

    /// Las explosiones de los efectos de los guiones (`SpawnEffect`, event.c:122-172) llevan el daño, el
    /// radio de pieza (`spread · radiusMul`) y la máscara de cada clase: la 0 y la 5, 0x40000 en
    /// 0x3C · 7; la 4, 0x140000 en 0x320 · 3 y sin `OBJ_PLAYER` (event.c:159); la 7 y la 8, 0x20000
    /// en 0xF · 5. La 0 mata al jugador que está encima (`Player_OnDamage`); la 4, no lo toca.
    #[test]
    fn las_explosiones_de_guion_danan_salvo_la_grande_al_jugador() {
        let mut esc = escenario();
        esc.guion.entidades = vec![crate::guion::DefEntidad {
            clase: 1,
            pos: [0, -20, 100],
            ..Default::default()
        }];
        for (clase, pieza, dano, a_jugadores) in [
            (0, 0x3C * 7, 0x4_0000, true),
            (5, 0x3C * 7, 0x4_0000, true),
            (4, 0x320 * 3, 0x14_0000, false),
            (7, 0xF * 5, 0x2_0000, true),
            (8, 0xF * 5, 0x2_0000, true),
        ] {
            let mut m = Mundo::new(1);
            m.efecto(&esc, None, Some(0), clase);
            let ex = m.explosiones.last().copied().expect("explosión");
            assert_eq!(
                (ex.radio, ex.radio_pieza, ex.dano, ex.a_jugadores, ex.fuego),
                (ex.dispersion * 5, pieza, dano, a_jugadores, FUEGO),
                "{clase}"
            );
        }
        for (clase, muere) in [(0, true), (4, false)] {
            let mut m = Mundo::new(1);
            m.add_jugador(inicio(0, 0));
            m.paso(&esc, &[Comando::default()]);
            m.efecto(&esc, None, Some(0), clase);
            m.paso(&esc, &[Comando::default()]);
            assert_eq!(m.jugadores[0].muerte > 0, muere, "{clase}");
            assert_eq!(
                m.jugadores[0].vida == crate::armas::VIDA_MAX,
                !muere,
                "{clase}"
            );
        }
    }

    /// La granada del jugador lleva una esfera de límites de 0x4C con centro en su posición
    /// (`Grenade_Create`, projectile.c:1211; `boundLocal` a 0, objects.c:720-722), y la explosión, que va
    /// antes en la lista, la mira antes que las piezas (`Obj_BoundsTouch`, objects.c:1142): con la clase 0
    /// de los guiones, 0x3C · 5 + 0x4C = 376 limita frente a 0x3C · 7 + 50 = 470 de las piezas. A 420 no
    /// estalla; a 370, sí. Con la explosión de la granada (`radiusMul` 5) los límites nunca limitan.
    #[test]
    fn la_explosion_de_guion_mira_los_limites_de_la_granada() {
        let mut esc = escenario();
        esc.guion.entidades = vec![crate::guion::DefEntidad {
            clase: 1,
            pos: [0, -20, 100],
            ..Default::default()
        }];
        for (dist, estalla) in [(420, false), (370, true)] {
            let mut m = Mundo::new(1);
            m.add_jugador(inicio(-2000, 0));
            m.paso(&esc, &[Comando::default()]);
            m.disparar(
                &esc,
                0,
                Disparo {
                    tipo: tipo::GRANADA,
                    dano: DANO_GRANADA,
                    carga: 10,
                },
            );
            assert_eq!(m.proyectiles.len(), 1);
            m.proyectiles[0].granada.limites.centro = [0, -20, 100 + dist];
            m.efecto(&esc, None, Some(0), 0);
            let o = m.objetivos(&esc);
            // En el paso en que nace no toca nada.
            m.paso_explosion(&esc, 0, &o);
            assert_eq!(m.proyectiles.len(), 1);
            m.paso += 1;
            m.paso_explosion(&esc, 0, &o);
            assert_eq!(m.proyectiles.is_empty(), estalla, "a {dist}");
        }
    }

    /// El jugador también mira su esfera de límites antes que sus piezas (`Obj_BoundsTouch`,
    /// objects.c:1142): la suya, de 200 a 100 sobre los pies, y la de la clase 0, de 0x3C · 5 = 300. Con
    /// la explosión en (0, 200, 410) sus piezas la tocarían (la de los pies, a 455 de 0x3C · 7 + 50 =
    /// 470), pero los límites están a 508 de 500: no le hace nada. En (0, 200, 380), a 484, sí.
    #[test]
    fn la_explosion_de_guion_mira_los_limites_del_jugador() {
        for (z, dana) in [(410, false), (380, true)] {
            let mut esc = escenario();
            esc.guion.entidades = vec![crate::guion::DefEntidad {
                clase: 1,
                pos: [0, 200, z],
                ..Default::default()
            }];
            let mut m = Mundo::new(1);
            m.add_jugador(inicio(0, 0));
            m.paso(&esc, &[Comando::default()]);
            let o = m.objetivos(&esc).into_iter().next().expect("el jugador");
            assert_eq!(o.limites, Some(([0, -100, 0], 200)));
            m.efecto(&esc, None, Some(0), 0);
            let o = m.objetivos(&esc);
            m.paso += 1;
            m.paso_explosion(&esc, 0, &o);
            assert_eq!(
                m.jugadores[0].vida < crate::armas::VIDA_MAX,
                dana,
                "en z {z}"
            );
        }
    }

    #[test]
    fn la_granada_cae_rueda_y_estalla() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.paso(&esc, &[Comando::default()]);
        m.disparar(
            &esc,
            0,
            Disparo {
                tipo: tipo::GRANADA,
                dano: DANO_GRANADA,
                carga: 10,
            },
        );
        let mut rodo = false;
        for _ in 0..ESPOLETA - 1 {
            m.paso_proyectiles(&esc);
            let p = &m.proyectiles[0];
            assert!(p.pos.y.0 <= 0x2_0000, "{:?}", p.pos);
            rodo |= p.rodando;
        }
        assert!(rodo);
        let z = m.proyectiles[0].pos.z.0 >> 16;
        assert!((300..3000).contains(&z), "{z}");
        m.paso_proyectiles(&esc);
        assert!(m.proyectiles.is_empty());
        assert_eq!(m.explosiones.len(), 1);
    }

    /// El giro con que se dibuja la granada (`spin`): sale al azar de la partida al lanzarla
    /// (`Grenade_Create`), suma `spinVel` cada paso en el aire, deja de girar en x al empezar a rodar,
    /// rueda tumbada y, parada, se queda quieta con x a 0.
    #[test]
    fn la_granada_gira_en_el_aire_y_se_tumba_al_rodar() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.paso(&esc, &[Comando::default()]);
        let mut r = m.rand.clone();
        m.disparar(
            &esc,
            0,
            Disparo {
                tipo: tipo::GRANADA,
                dano: DANO_GRANADA,
                carga: 10,
            },
        );
        let g = &m.proyectiles[0].granada;
        assert_eq!(g.giro, [r.hasta(4096) << 16, 0, 0]);
        let vel = [(r.hasta(650) + 200) << 16, (r.hasta(30) + 10) << 16, 0];
        assert_eq!(g.giro_vel, vel);
        let antes = g.giro;
        m.paso_proyectiles(&esc);
        let p = &m.proyectiles[0];
        assert!(!p.choco);
        assert_eq!(p.granada.giro[0], antes[0].wrapping_add(vel[0]));
        let mut rodo = false;
        for _ in 1..ESPOLETA - 1 {
            m.paso_proyectiles(&esc);
            let p = &m.proyectiles[0];
            if p.rodando {
                // Se tumba en el paso que sigue al choque con el que empieza a rodar.
                if rodo {
                    assert_eq!(p.granada.giro[2], 0x0400_0000);
                } else {
                    assert_eq!(p.granada.giro_vel[0], 0);
                }
                rodo = true;
            }
        }
        assert!(rodo);
        let p = &m.proyectiles[0];
        assert_eq!((p.vel.x, p.vel.z), (Fx::CERO, Fx::CERO));
        assert_eq!(p.granada.giro_vel, [0; 3]);
        assert_eq!((p.granada.giro[0], p.granada.giro[2]), (0, 0x0400_0000));
    }

    /// Una granada lanzada a −30 por paso cae con 5 por paso² (`accelY` 3 y la gravedad de `Obj_Move` 2): de 100 por
    /// encima del suelo, toca a los 13 pasos (35 por debajo, que lo que baja en el paso más 16 alcanza; con 3, a los 21).
    #[test]
    fn la_granada_cae_con_la_gravedad_del_original() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        let pos = Vec3Fx::new(Fx::CERO, Fx::ent(-100), Fx::CERO);
        m.proyectiles.push(granada(
            Tirador::Jugador(0),
            pos,
            0,
            0,
            -30 << 16,
            &mut crate::rand::Rand::new(1),
        ));
        let mut pasos = 0;
        while !m.proyectiles[0].choco {
            m.paso_proyectiles(&esc);
            pasos += 1;
            assert!(pasos < 40);
        }
        assert_eq!(pasos, 13);
    }

    #[test]
    fn escala_por_pieza() {
        assert_eq!(escalar(0x1_0000, parte::DOBLE), 0x2_0000);
        assert_eq!(escalar(0x1_0000, parte::TRES_CUARTOS), 0xC000);
        assert_eq!(escalar(0x1_0000, parte::FATAL), i32::MAX);
        assert_eq!(escalar(0x1_0000, parte::NORMAL), 0x1_0000);
    }

    #[test]
    fn direccion_de_los_angulos() {
        assert_eq!(direccion(0, 0), [0, 0, 4096]);
        assert_eq!(direccion(1024, 0), [4096, 0, 0]);
        assert_eq!(direccion(0, 1024), [0, -4096, 0]);
    }

    /// La recta de una bala: los valores del nativo en los pasos 342 y 343 de `mata2_12_3` (T9), en los que da en la
    /// pared, y el eje de su matriz si no se ha movido.
    #[test]
    fn la_recta_de_la_bala() {
        let p = |x: f64, y: f64, z: f64| {
            Vec3Fx::new(
                Fx((x * 65536.0) as i32),
                Fx((y * 65536.0) as i32),
                Fx((z * 65536.0) as i32),
            )
        };
        let (a, b) = (p(-2456.1875, 717.125, 2588.6875), p(-2386.0, 709.0, 2100.0));
        // Lo andado es (70, -9, -489): con las posiciones ya sin decimales saldría (71, -8, -488).
        assert_eq!(recta(a, b, [0; 3]), ([580, -75, -4058], 244_102));
        let (dir, _) = recta(p(-2549.0, 727.0, 3221.0), a, [0; 3]);
        assert_eq!(dir, [591, -65, -4072]);
        let d = direccion(748, -35);
        let eje = d.map(|c| c as i16);
        assert_eq!(recta(a, a, d), (eje, 0));
    }

    /// `Obj_CollideAll` (level/objects.c:1204, level2p/objects.c:1412): las piezas solo se miran si la recta cruza la
    /// esfera de límites; las que asoman de ella no reciben.
    #[test]
    fn la_bala_cruza_antes_la_esfera_de_limites() {
        let q = Pieza {
            pos: [0, 0, 500],
            radio_sq: 50 * 50,
            clase: 1,
        };
        for cuerpo in [None, Some(vec![q])] {
            let da = |radio, clase| {
                let o = Objetivo {
                    quien: Quien::Jugador(1),
                    piezas: vec![q],
                    radios: vec![50],
                    cuerpo: cuerpo.clone(),
                    limites: Some(([201, 0, 500], radio)),
                };
                let hasta = Vec3Fx::de_unidades([0, 0, 640]);
                let yo = Tirador::Jugador(0);
                let p = Proyectil::nuevo(clase, yo, 0, Vec3Fx::CERO, [0; 3], 640, 0, 15);
                trazar(&[o], &p, hasta)
            };
            for clase in [Clase::Bala, Clase::Perdigon, Clase::Cohete] {
                assert_eq!(da(200, clase), None, "{clase:?}");
                assert_eq!(da(202, clase), Some((0, 0)), "{clase:?}");
            }
        }
    }

    /// `Obj_UpdateBounds` tras `Obj_TraceFromPrev` (level/objects.c:1418): la bala que cruza una esfera arrastrada la
    /// pone en su sitio, también la de quien dispara; la que no, la deja.
    #[test]
    fn la_bala_pone_en_su_sitio_las_esferas_que_cruza() {
        let mut esc = escenario();
        esc.partida.activa = true;
        let mut m = Mundo::new(1);
        for z in [0, 1000] {
            m.add_jugador(inicio(z, 0));
        }
        m.paso(&esc, &[Comando::default(); 2]);
        m.paso += 1;
        let sitio: Vec<_> = (0..2)
            .map(|i| m.jugadores[i].partida.limites.unwrap().centro)
            .collect();
        for j in &mut m.jugadores {
            j.partida.limites.as_mut().unwrap().centro[0] += 7;
        }
        let centros = |m: &Mundo| -> Vec<_> {
            m.jugadores
                .iter()
                .map(|j| j.partida.limites.unwrap().centro)
                .collect()
        };
        let desviados = centros(&m);
        let y = sitio[0][1];
        let p = |x, z| Vec3Fx::de_unidades([x, y, z]);
        // Sin blancos en los que dar.
        let cruza = |m: &mut Mundo, a, b| {
            let yo = Tirador::Jugador(0);
            let p = Proyectil::nuevo(Clase::Bala, yo, 0, a, [0; 3], 640, 0, 15);
            m.proyectiles = vec![p];
            m.trazar_partida(&[], 0, b);
        };
        // Por fuera de las dos.
        cruza(&mut m, p(900, 0), p(900, 640));
        assert_eq!(centros(&m), desviados);
        // Cruza la del primero (el que dispara) y no la del segundo.
        let mut n = m.clone();
        cruza(&mut n, p(-900, 0), p(900, 0));
        assert_eq!(centros(&n), [sitio[0], desviados[1]]);
        // Las dos.
        cruza(&mut m, p(0, 0), p(0, 640));
        assert_eq!(centros(&m), sitio);
    }

    /// Lo que toca la esfera de límites en un paso la pone en su sitio con el sello de ese paso (`Obj_UpdateBounds`,
    /// level2p/objects.c:1361 y 1418): una bala en el paso en que nace y al volar, una granada, una explosión y el otro
    /// jugador.
    #[test]
    fn lo_que_toca_la_esfera_la_pone_en_su_sitio() {
        let mut esc = escenario();
        esc.partida.activa = true;
        esc.guion.entidades = vec![crate::guion::DefEntidad {
            clase: 1,
            pos: [0, -20, 100],
            ..Default::default()
        }];
        let mundo = |x| {
            let mut m = Mundo::new(1);
            m.add_jugador(inicio(0, 0));
            m.add_jugador(Inicio {
                pos: Vec3Fx::de_unidades([x, 0, 0]),
                ..inicio(0, 0)
            });
            for _ in 0..2 {
                m.paso(&esc, &[Comando::default(); 2]);
            }
            m
        };
        let tocado = |m: &mut Mundo| {
            m.paso(&esc, &[Comando::default(); 2]);
            [0, 1].map(|i| m.jugadores[i].partida.limites.unwrap().paso == m.paso)
        };
        assert_eq!(tocado(&mut mundo(3000)), [false; 2]);
        // El otro jugador.
        assert_eq!(tocado(&mut mundo(100)), [true; 2]);
        // Una granada parada en el aire a su lado, de cualquiera.
        let r = &mut crate::rand::Rand::new(1);
        let de = Tirador::Jugador(0);
        let en = Vec3Fx::de_unidades([2850, -100, 0]);
        let mut m = mundo(3000);
        m.proyectiles.push(granada(de, en, 0, 0, 0, r));
        assert_eq!(tocado(&mut m), [false, true]);
        // Una explosión.
        let mut m = mundo(3000);
        m.efecto(&esc, None, Some(0), 0);
        assert_eq!(tocado(&mut m), [true, false]);
        // Una bala que nace a su lado hacia él, y luego en vuelo hasta que lo pasa.
        let mut m = mundo(3000);
        let en = Vec3Fx::de_unidades([2000, -120, 150]);
        let mut p = Proyectil::nuevo(Clase::Bala, de, 0, en, [0, 1024, 0], 600, 0, 15);
        p.quieto = true;
        m.proyectiles.push(p);
        assert_eq!(tocado(&mut m), [true, true]);
        assert_eq!(tocado(&mut m), [true, true]);
        let mut m = mundo(3000);
        let en = Vec3Fx::de_unidades([2000, -120, 900]);
        let p = Proyectil::nuevo(Clase::Bala, de, 0, en, [0, 1024, 0], 600, 0, 15);
        m.proyectiles.push(p);
        assert_eq!(tocado(&mut m), [false; 2]);
    }

    /// Dos jugadores de partida a `x` uno de otro, con un paso dado y las esferas de límites desviadas 7.
    fn en_partida(esc: &Escenario, x: i16) -> Mundo {
        let mut m = Mundo::new(1);
        for x in [0, x] {
            m.add_jugador(Inicio {
                pos: Vec3Fx::de_unidades([x, 0, 0]),
                ..inicio(0, 0)
            });
        }
        m.paso(esc, &[Comando::default(); 2]);
        m.paso += 1;
        for l in m
            .jugadores
            .iter_mut()
            .filter_map(|j| j.partida.limites.as_mut())
        {
            l.centro[0] += 7;
        }
        m
    }

    fn sellos(m: &Mundo) -> [bool; 2] {
        [0, 1].map(|i| m.jugadores[i].partida.limites.unwrap().paso == m.paso)
    }

    /// `Obj_CollideAll` de LEVEL2P no se salta a un muerto (level/objects.c:1323-1375; `Player_StartDeath` no pone
    /// `OBJ2_NO_TOUCH`): tocarlo pone en su sitio las dos esferas de límites, muera quien muera, pero no empuja a nadie.
    #[test]
    fn tocar_a_un_muerto_pone_las_dos_esferas_y_no_empuja() {
        let mut esc = escenario();
        esc.partida.activa = true;
        for muertos in [[false; 2], [true, false], [false, true], [true; 2]] {
            let mut m = en_partida(&esc, 100);
            for (j, muerto) in m.jugadores.iter_mut().zip(muertos) {
                j.muerte = u16::from(muerto) * 5;
            }
            let sitio = [0, 1].map(|i| {
                let j = &m.jugadores[i];
                crate::objetos::limites_en_su_sitio(j, m.entidad_jugador(i).unwrap())
            });
            let mov = [0, 1].map(|i| m.jugadores[i].mov);
            let antes = [0, 1].map(|i| m.pos_jugador(i));
            m.choques_partida(&esc, &antes);
            assert_eq!(sellos(&m), [true; 2], "{muertos:?}");
            let centros = [0, 1].map(|i| m.jugadores[i].partida.limites.unwrap().centro);
            assert_eq!(centros, sitio, "{muertos:?}");
            let empuja = [0, 1].map(|i| m.jugadores[i].mov != mov[i]);
            assert_eq!(empuja, [muertos == [false; 2]; 2], "{muertos:?}");
        }
        // Lejos, nada.
        let mut m = en_partida(&esc, 3000);
        m.jugadores[1].muerte = 5;
        m.choques_partida(&esc, &[Vec3Fx::CERO; 2]);
        assert_eq!(sellos(&m), [false; 2]);
    }

    /// Lo demás que toca a un muerto también le pone la esfera en su sitio, sin hacerle nada: una explosión y una
    /// granada, que no le encuentran piezas (`PART_OFF`, level2p/player.c:307).
    #[test]
    fn la_explosion_y_la_granada_ponen_la_esfera_del_muerto() {
        let mut esc = escenario();
        esc.partida.activa = true;
        esc.guion.entidades = vec![crate::guion::DefEntidad {
            clase: 1,
            pos: [3000, -20, 100],
            ..Default::default()
        }];
        let mut m = en_partida(&esc, 3000);
        m.jugadores[1].muerte = 5;
        let vida = m.jugadores[1].vida;
        let mut n = m.clone();
        m.efecto(&esc, None, Some(0), 0);
        m.choques_partida(&esc, &[Vec3Fx::CERO; 2]);
        assert_eq!(sellos(&m), [false, true]);
        let r = &mut crate::rand::Rand::new(1);
        let en = Vec3Fx::de_unidades([3000, -100, 0]);
        let mut p = granada(Tirador::Jugador(0), en, 0, 0, 0, r);
        p.granada.limites.centro = [3000, -100, 0];
        n.proyectiles.push(p);
        n.choques_partida(&esc, &[Vec3Fx::CERO; 2]);
        assert_eq!(sellos(&n), [false, true]);
        assert_eq!((n.proyectiles.len(), n.explosiones.len()), (1, 0));
        assert_eq!([&m, &n].map(|m| m.jugadores[1].vida), [vida; 2]);
    }

    /// La bala mira a los jugadores desde el segundo (level/objects.c:1374-1430) y se borra en el primero que le da,
    /// aunque el otro esté más cerca, también en el cuerpo de un muerto: a los siguientes ya no les toca la esfera. Las
    /// piezas de quien la dispara no la paran.
    #[test]
    fn la_bala_para_en_el_primero_de_la_lista() {
        let mut esc = escenario();
        esc.partida.activa = true;
        let m = en_partida(&esc, 300);
        let blanco = |quien, x| {
            let q = Pieza {
                pos: [x, -120, 0],
                radio_sq: 50 * 50,
                clase: 1,
            };
            Objetivo {
                quien,
                piezas: Vec::new(),
                radios: Vec::new(),
                cuerpo: Some(vec![q]),
                limites: None,
            }
        };
        let traza = |blancos: &[Objetivo], tirador| {
            let mut m = m.clone();
            let p = |x| Vec3Fx::de_unidades([x, -120, 0]);
            let rot = [0, 0x400, 0];
            let bala = Proyectil::nuevo(Clase::Bala, tirador, 0, p(-200), rot, 640, 0, 15);
            m.proyectiles.push(bala);
            let da = m.trazar_partida(blancos, 0, p(440));
            (da, sellos(&m))
        };
        let nadie = Tirador::Jugador(9);
        let vivos = [blanco(Quien::Jugador(0), 0), blanco(Quien::Jugador(1), 300)];
        assert_eq!(traza(&vivos, nadie), (Some((1, 0)), [false, true]));
        let muerto = [blanco(Quien::Jugador(0), 0), blanco(Quien::Muerto(1), 300)];
        assert_eq!(traza(&muerto, nadie), (Some((1, 0)), [false, true]));
        assert_eq!(traza(&muerto[..1], nadie), (Some((0, 0)), [true; 2]));
        let suya = Tirador::Jugador(1);
        assert_eq!(traza(&vivos, suya), (Some((0, 0)), [true; 2]));
    }

    /// El cohete que da de lleno en un jugador, vivo o muerto, estalla donde acaba su tramo, no junto a la pieza: el
    /// jugador no tiene planos y `Obj_TraceMove` da 0 (obj_collide.c:404-408), así que estalla en `Projectile_OnDamage`
    /// (level/projectile.c:383-389). El empujón es el eje de su matriz, con la escala 1,8 de su modelo.
    #[test]
    fn el_cohete_estalla_al_final_de_su_tramo() {
        let mut esc = escenario();
        let bazuca = esc.armas.iter().position(|a| a.tipo == tipo::BAZOOKA);
        let bazuca = bazuca.unwrap_or(0);
        esc.armas[bazuca].tipo = tipo::BAZOOKA;
        esc.armas[bazuca].escala_disparo = 0x1_CCCC;
        // En los niveles, igual.
        for (activa, quien) in [
            (true, Quien::Jugador(1)),
            (true, Quien::Muerto(1)),
            (false, Quien::Jugador(1)),
        ] {
            esc.partida.activa = activa;
            let m = en_partida(&esc, 300);
            let q = Pieza {
                pos: [300, -120, 0],
                radio_sq: 50 * 50,
                clase: 1,
            };
            let o = Objetivo {
                quien,
                piezas: vec![q],
                radios: vec![50],
                cuerpo: Some(vec![q]),
                limites: None,
            };
            let en = Vec3Fx::de_unidades([200, -120, 0]);
            let (yo, rot) = (Tirador::Jugador(0), [0, 0x400, 0]);
            let mut p = Proyectil::nuevo(Clase::Cohete, yo, 0, en, rot, 200, 0x1_0000, 30);
            p.pos = en + p.vel;
            let hasta = p.pos;
            let mut m = m.clone();
            m.proyectiles.push(p);
            m.dar(&esc, 0, &o, 0, hasta);
            assert_eq!(m.explosiones.len(), 1, "{quien:?} {activa}");
            assert_eq!(unidades(m.explosiones[0].pos), [400, -120, 0]);
            // 0x1000 · 0x1CCC >> 12, por 96. Al muerto no le empuja.
            let empuje = if quien == Quien::Jugador(1) {
                0x1CCC * 96
            } else {
                0
            };
            assert_eq!(m.jugadores[1].empuje, Vec3Fx::new(Fx(empuje), Fx(0), Fx(0)));
        }
    }

    /// En la lista de LEVEL2P lo último creado va delante (`ObjList_InsertAfterCamera`): lo que se soltó después de
    /// nacer una explosión toca antes que ella, y lo que ya estaba, después. A quien ella mata, lo segundo ya no se le da
    /// (`Powerup_CanTake`).
    #[test]
    fn la_explosion_y_los_recogibles_van_por_edad() {
        use crate::partida::{Poder, VIDA_RECOGIBLE};
        let mut esc = escenario();
        esc.partida.activa = true;
        esc.recogibles = vec![crate::recogible::ClaseRecogible {
            tipo: 0x10,
            modelo: None,
            efecto: crate::recogible::Efecto::Potenciador(Poder::MasDano, 1),
            centro: [0, -20, 0],
            radio: 30,
            cantidad: 0,
            anuncio: -1,
        }];
        let coge = |edad_recogible: u16| {
            let mut m = en_partida(&esc, 3000);
            m.jugadores[1].vida = 1;
            let en = Vec3Fx::de_unidades([3000, -120, 0]);
            m.estallar(&esc, en, DISPERSION_OBJETO, true);
            m.explosiones[0].edad = 3;
            let k = m
                .poner_recogible_partida(&esc, 0, [3000, 0, 0], [Angulo(0); 3], None)
                .unwrap();
            m.recogibles[k].dueno = Some(1);
            m.recogibles[k].cuenta = Some(VIDA_RECOGIBLE - edad_recogible);
            m.choques_partida(&esc, &[Vec3Fx::CERO; 2]);
            assert!(m.jugadores[1].muerte > 0);
            m.recogibles.is_empty()
        };
        assert_eq!([2, 5].map(coge), [true, false]);
    }

    /// La explosión que nace en la pasada (un choque) entra tras la cámara (`ObjList_InsertAfterCamera`), ya pasada: no
    /// toca a nadie hasta el paso siguiente. La de la espoleta, que nace antes (`Obj_UpdateAll`), sí.
    #[test]
    fn la_explosion_de_un_choque_toca_desde_el_paso_siguiente() {
        let mut esc = escenario();
        esc.partida.activa = true;
        let r = &mut crate::rand::Rand::new(1);
        // Un cohete que da en el suelo al lado del segundo.
        let mut m = en_partida(&esc, 3000);
        let mut p = granada(
            Tirador::Jugador(0),
            Vec3Fx::de_unidades([3000, -60, 350]),
            0,
            0,
            0,
            r,
        );
        p.clase = Clase::Cohete;
        p.vel = Vec3Fx::de_unidades([0, 200, 0]);
        m.proyectiles.push(p);
        m.paso(&esc, &[Comando::default(); 2]);
        assert_eq!((m.proyectiles.len(), m.explosiones.len()), (0, 1));
        assert!(!sellos(&m)[1]);
        m.paso(&esc, &[Comando::default(); 2]);
        assert_eq!(sellos(&m), [false, true]);
        // La espoleta de una granada.
        let mut m = en_partida(&esc, 3000);
        let mut p = granada(
            Tirador::Jugador(0),
            Vec3Fx::de_unidades([3000, -20, 250]),
            0,
            0,
            0,
            r,
        );
        p.espoleta = 1;
        m.proyectiles.push(p);
        m.paso(&esc, &[Comando::default(); 2]);
        assert_eq!((m.proyectiles.len(), m.explosiones.len()), (0, 1));
        assert_eq!(sellos(&m), [false, true]);
    }

    /// El potenciador del empujón arrastra también lo que ha disparado o lanzado su jugador (`Obj_Move` de LEVEL2P,
    /// objects.c:1552-1580): 0xA0000 por paso en su dirección. Lo del otro sigue como iba.
    #[test]
    fn el_empujon_arrastra_los_proyectiles_de_su_jugador() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.add_jugador(inicio(0, 0));
        m.jugadores[0].partida.empuje = 2;
        let empuje = crate::partida::empujon(2);
        assert_eq!(empuje.x.0.abs() + empuje.z.0.abs(), 0xA0000);
        for clase in [Clase::Bala, Clase::Cohete, Clase::Granada] {
            let avance = |k: u8| {
                let mut m = m.clone();
                let en = Vec3Fx::de_unidades([0, -900, 0]);
                m.proyectiles.push(Proyectil::nuevo(
                    clase,
                    Tirador::Jugador(k),
                    0,
                    en,
                    [0; 3],
                    100,
                    0,
                    30,
                ));
                assert!(m.paso_proyectil(&esc, 0, &[]));
                m.proyectiles[0].pos
            };
            assert_eq!(avance(0), avance(1) + empuje, "{clase:?}");
        }
    }

    /// El empujón lleva la tercera columna de la matriz del proyectil (`Player_OnDamage`, player.c:2096-2099), también
    /// en los niveles: en el nativo, con estos giros, (3728, 220, 1680).
    #[test]
    fn el_empujon_lleva_el_eje_del_proyectil() {
        let (yo, rot) = (Tirador::Jugador(0), [-35, 748, 0]);
        let p = Proyectil::nuevo(Clase::Bala, yo, 0, Vec3Fx::CERO, rot, 626, 0, 15);
        let q = Pieza {
            pos: [0; 3],
            radio_sq: 0,
            clase: 0,
        };
        for cuerpo in [None, Some(vec![q])] {
            let o = Objetivo {
                quien: Quien::Jugador(0),
                piezas: vec![q],
                radios: vec![0],
                cuerpo,
                limites: None,
            };
            assert_eq!(golpe(&p, &o, 0).dir, [3728, 220, 1680]);
        }
    }

    /// `Obj_Move` (objects.c:1604-1637) avanza en dieciseisavos de unidad: el resto de la GTE se pierde en cada paso.
    #[test]
    fn la_bala_avanza_en_dieciseisavos() {
        let d = direccion(748, -35);
        let p = avance([-35 << 16, 748 << 16, 0], 0, 626 << 16);
        let k = |c: i32| ((c * 626 * 16) >> 12) << 12;
        assert_eq!([p.x.0, p.y.0, p.z.0], d.map(k));
        assert_eq!(velocidad(d, 626), p);
        assert_eq!((p.x.0 | p.y.0 | p.z.0) & 0xFFF, 0);
    }

    /// Hasta la mira la bala no choca con el escenario durante `distancia / rapidez + 1` pasos, con la rapidez entera con
    /// que sale (`Projectile_AimFromCamera`, projectile.c:870). El largo de su velocidad sin decimales da a veces una
    /// unidad menos, y con ella un paso de más en el que atravesaba la pared.
    #[test]
    fn la_bala_no_choca_hasta_la_mira_con_su_rapidez_entera() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.paso(&esc, &[Comando::default()]);
        let j = &mut m.jugadores[0];
        assert!(a_la_mira(j.modo_previo));
        j.giro.desde = Vec3Fx::de_unidades([0, -400, 0]);
        let mut cortas = 0;
        for x in 0..1000 {
            m.jugadores[0].giro.blanco = Vec3Fx::de_unidades([x, -350, 1100]);
            let d = Disparo {
                tipo: tipo::PISTOLA,
                dano: 0,
                carga: 0,
            };
            m.disparar_con(&esc, 0, d, &[]);
            let p = m.proyectiles.pop().unwrap();
            let v = |p: Vec3Fx| [p.x.0, p.y.0, p.z.0];
            let hasta = distancia_xz(v(p.pos), v(m.jugadores[0].giro.blanco));
            assert_eq!(i32::from(p.sin_choque), hasta / p.rapidez + 1);
            let truncada = largo(unidades_vel(p.vel)) << 16;
            cortas += u32::from(hasta / truncada != hasta / p.rapidez);
        }
        assert!(cortas > 0);
    }

    /// La granada contra una pared (`Obj_Move` con `OBJ_BOUNCES`, objects.c:1662-1700, y `Projectile_OnCollide`): vuelve
    /// a donde empezó el paso, dos unidades hacia fuera, con la altura que llevaba; pierde un tercio dos veces y sale con
    /// el rumbo reflejado.
    #[test]
    fn la_granada_rebota_en_una_pared() {
        let mut p = granada(
            Tirador::Jugador(0),
            Vec3Fx::de_unidades([0, -500, 0]),
            0x155,
            45,
            0,
            &mut crate::rand::Rand::new(1),
        );
        p.granada.normal = [0, 0, -0x8000];
        let mut m = Mundo::new(1);
        m.proyectiles.push(p);
        let esc = escenario();
        m.chocar_granada(&esc, 0, crate::objetos::choque::PARED);
        let p = &m.proyectiles[0];
        assert!(p.choco && !p.rodando);
        assert_eq!(p.rapidez, 20 << 16);
        assert_eq!(p.rot, [0, (0x801 - 0x155) << 16, 0]);
        assert_eq!(p.gravedad, GRAVEDAD_REBOTE);
    }

    /// La explosión de un cohete que choca en la pasada de choques toca desde el paso siguiente, también en los niveles:
    /// entra tras la cámara, ya pasada (`ObjList_InsertAfterCamera`).
    #[test]
    fn en_los_niveles_la_explosion_de_un_choque_toca_desde_el_paso_siguiente() {
        let esc = escenario();
        let mut m = Mundo::new(1);
        m.add_jugador(inicio(0, 0));
        m.paso(&esc, &[Comando::default()]);
        let vida = m.jugadores[0].vida;
        let (en, rot) = (Vec3Fx::de_unidades([0, -100, 350]), [-0x400, 0, 0]);
        let yo = Tirador::Jugador(0);
        m.proyectiles
            .push(Proyectil::nuevo(Clase::Cohete, yo, 0, en, rot, 200, 0, 30));
        m.paso(&esc, &[Comando::default()]);
        assert_eq!((m.proyectiles.len(), m.explosiones.len()), (0, 1));
        assert_eq!(m.jugadores[0].vida, vida);
        m.paso(&esc, &[Comando::default()]);
        assert!(m.jugadores[0].vida < vida);
    }

    /// `Player_ThrowGrenade` (player.c:1622-1638) mira las esferas que cruza la recta de la mano, por lejos que estén:
    /// con una, la granada empieza en el punto de atrás.
    #[test]
    fn la_granada_empieza_atras_si_su_recta_cruza_a_alguien() {
        let esc = Escenario::default();
        let en = |x| {
            let r = &mut crate::rand::Rand::new(1);
            let (mano, yo) = (Vec3Fx::de_unidades([0, -200, 300]), Tirador::Jugador(0));
            let mut p = Proyectil::nuevo(Clase::Granada, yo, 0, mano, [0; 3], 55, 0, 150);
            p.hacer_granada(r);
            let suelo = Fx(1000 << 16);
            colocar_granada(&esc, &[([x, -200, 3000], 100)], &mut p, Vec3Fx::CERO, suelo);
            unidades(p.pos)
        };
        assert_eq!(en(90), [0, -200, 0]);
        assert_eq!(en(110), [0, -200, 300]);
    }

    #[test]
    fn marcas_en_anillo() {
        let mut m = Marcas::default();
        let mut rand = crate::rand::Rand::new(1);
        let tri = [[-100, 0, -100], [4000, 0, -100], [-100, 0, 4000]];
        for i in 0..150 {
            m.poner([i * 20, 0, 0], [0, -0x7FFF, 0], &tri, &mut rand);
        }
        assert_eq!(m.lista.len(), MARCAS);
        assert_eq!(m.lista[0].punto, [100 * 20, 0, 0]);
        // Cerca de la anterior no se pone.
        let n = m.siguiente;
        m.poner([149 * 20 + 3, 0, 0], [0, -0x7FFF, 0], &tri, &mut rand);
        assert_eq!(m.siguiente, n);
    }
}
