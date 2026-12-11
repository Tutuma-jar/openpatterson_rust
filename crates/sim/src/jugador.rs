//! El jugador: sus controles, su movimiento y su choque con el escenario, como el original
//! (`Player_Update`, `Player_Control` y `Obj_Move`, `src/level/player.c` y `objects.c`).
//!
//! La velocidad va en el espacio del jugador (x de lado, y vertical, z adelante, como `Obj.vel`); se
//! gira al mundo con su guiñada y se suma a la posición, que luego se saca de las paredes y se pega al
//! suelo. Los ejes digitales aceleran como `CtlDigitalUpdate` con el esquema 1 del mando.

use serde::{Deserialize, Serialize};

use crate::armas::{self, Armas, Disparo, Mandos};
use crate::comando::{Comando, accion};
use crate::entidad::{Entidad, Handle};
use crate::escenario::{Escalera, Escenario};
use crate::fijo::{Angulo, Fx, Vec3Fx};
use crate::paredes::{Choque, deslizar};
use crate::rand::Rand;
use crate::suelo::suelo;
use crate::trig::{isqrt, rcos, rsin};

/// Velocidad de andar y de lado (decomp: g_CtlDefSpeed 0x8009E3A8): 35 unidades por paso.
pub const VELOCIDAD: i32 = 0x23_0000;
/// Aceleración de los ejes de andar y de lado (`CtlLoadScheme`: CtlDigitalSetAccel): 32 el primer paso.
pub const ACEL_ANDAR: i32 = 0x20_0000;
/// Giro máximo por paso de los ejes de guiñada y cabeceo (`CtlLoadScheme`, esquema 1): 60 unidades de
/// ángulo (5,27°).
pub const GIRO: i32 = 0x3C_0000;
/// Su aceleración: llega al máximo en 8 pasos.
pub const ACEL_GIRO: i32 = 0x2_0000;
/// Límite del cabeceo, ±682 unidades de ángulo (59,9°; `PlayerPitch`).
pub const CABECEO_MAX: i32 = 0x02AA_0000;
/// Velocidad vertical del salto (`Player_Update`): −26 por paso; sube 156 en 12 pasos.
pub const SALTO: i32 = -0x1A_0000;
/// Gravedad por paso y velocidad máxima de caída (`Obj_Move`).
pub const GRAVEDAD: i32 = 0x2_0000;
pub const CAIDA_MAX: i32 = 0x4B_0000;
/// Radio del jugador para las paredes (`Player_Reset`).
pub const RADIO: i32 = 100;
/// Altura de colisión de pie y agachado (`Player_Create`, `Player_Crouch`).
pub const ALTURA: i32 = 240;
pub const ALTURA_AGACHADO: i32 = 80;
/// Altura del ojo de pie (`Camera_ResetOffsets`: eyeHeight −0xF0) y agachado (`Player_Update`: −0x50;
/// −0x96 en la misión 5, nivel 4, que da el escenario).
pub const OJO: i32 = -0xF0;
pub const OJO_AGACHADO: i32 = -0x50;
/// Lo que se mueve el ojo por paso al agacharse o levantarse, y a qué distancia llega de golpe.
const PASO_OJO: i32 = 0x14;
const CERCA_OJO: i32 = 0x12;
/// Pasos que un jugador muerto tarda en reaparecer (los de `Player_UpdateDead` en LEVEL2P).
pub const ESPERA_REAPARECER: u16 = 300;
/// Lo que dura como mucho la cámara de la muerte antes del fundido, por si su animación no acabara.
const MUERTE_MAX: u16 = 600;
/// El fundido a negro de la muerte (`ScreenFade_Create(FADE_ON, 0x32, 0xF…)`): espera y pasos, tras
/// los que resta blanco de golpe.
pub const FUNDIDO: u16 = 0x32 + 0xF;
/// Por debajo de y = 5000 el jugador ha caído fuera del mundo (`Player_Update`).
pub const FUERA_DEL_MUNDO: i32 = 0x1388_0000;
/// Lo que el suelo puede quedar por debajo de los pies sin que el jugador salga al aire
/// (`Obj_Move`).
const BAJADA: i32 = 0x20;

/// Velocidad del modo vuelo, en unidades del mundo por paso (×4 con [`accion::RAPIDO`]); la de la
/// cámara libre del visor.
pub const VELOCIDAD_VUELO: Fx = Fx::ent(24);

/// Dónde empieza (y reaparece) un jugador.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Inicio {
    pub pos: Vec3Fx,
    pub guinada: Angulo,
    pub cabeceo: Angulo,
}

/// Un control digital (`Ctl`, `control.c`): mientras se pide un sentido, la velocidad crece hasta el
/// máximo y el valor avanza con ella; al soltar, los dos vuelven a 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EjeDigital {
    pub valor: i32,
    pub velocidad: i32,
    pub max: i32,
}

impl EjeDigital {
    const fn new(max: i32) -> Self {
        Self {
            valor: 0,
            velocidad: 0,
            max,
        }
    }

    /// Un paso con el sentido `dir` (−1, 0 o 1) y la aceleración `acel` (`CtlDigitalUpdate`).
    fn paso(&mut self, dir: i32, acel: i32) -> i32 {
        match dir {
            0 => {
                self.valor = 0;
                self.velocidad = 0;
            }
            _ => {
                self.velocidad = self.max.min(self.velocidad + acel);
                self.valor = if dir > 0 {
                    self.max.min(self.valor + self.velocidad)
                } else {
                    (-self.max).max(self.valor - self.velocidad)
                };
            }
        }
        self.valor
    }

    /// El valor del eje para la entrada `e` de un [`Comando`]: ±127 es un botón (el control digital,
    /// con su aceleración); lo de en medio, un stick (`CtlAxisValue`, que solo se mira con el digital
    /// a 0), proporcional y sin la curva del mando, que es cosa de cada equipo.
    fn leer(&mut self, e: i8, acel: i32) -> i32 {
        let dir = match e {
            127 => 1,
            -128 | -127 => -1,
            _ => 0,
        };
        let v = self.paso(dir, acel);
        if v == 0 && dir == 0 && e != 0 {
            (i64::from(e) * i64::from(self.max) / 127) as i32
        } else {
            v
        }
    }
}

/// Los ejes del jugador: andar, de lado, guiñada y cabeceo.
const ANDAR: usize = 0;
const LATERAL: usize = 1;
const GUINADA: usize = 2;
const CABECEO: usize = 3;
const BASE: [i32; 4] = [VELOCIDAD, VELOCIDAD, GIRO, GIRO];

/// Un jugador: su entidad y lo que es solo suyo.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Jugador {
    pub entidad: Handle,
    /// Hacia arriba (+) o abajo (−), limitado a ±[`CABECEO_MAX`]. La guiñada es la `rot[1]` de la
    /// entidad.
    pub cabeceo: Angulo,
    pub inicio: Inicio,
    /// El comando del paso anterior, para saber qué se ha pulsado en este.
    pub previo: Comando,
    /// Velocidad en el espacio del jugador: x de lado, y vertical (+ abajo), z adelante (`Obj.vel`).
    pub vel: Vec3Fx,
    /// Velocidad adelante (`Obj.speed`; pasa a `vel.z` al moverse).
    pub avance: Fx,
    /// Desplazamiento en el mundo para el próximo paso, que se consume al moverse (`Obj.move`).
    pub mov: Vec3Fx,
    pub en_suelo: bool,
    /// La última posición sin choques (`Obj.safePos`).
    pub pos_segura: Vec3Fx,
    /// La altura del último suelo encontrado (`Obj.floorY`).
    pub suelo_y: Fx,
    /// Si cae (`OBJ_GRAVITY`).
    pub gravedad: bool,
    pub agachado: bool,
    /// Altura de colisión en unidades.
    pub altura: i32,
    /// Altura del ojo sobre los pies (negativa: +Y abajo) y a la que va (`CameraCtl.eyeHeight`,
    /// `PlayerCtl.eyeHeightGoal`).
    pub ojo: i32,
    pub ojo_meta: i32,
    pub ejes: [EjeDigital; 4],
    /// Si giró en el paso anterior (el `spin.y` que mira la altura del ojo).
    pub girando: bool,
    /// La escalera cuyo objeto existe: la última en cuyo cilindro ha entrado (índice en
    /// `Escenario::escaleras`).
    pub escalera: Option<u16>,
    /// La escalera en cuyo cilindro estaba en el paso anterior.
    pub dentro: Option<u16>,
    /// Si estaba en la escalera en el paso anterior (`PlayerCtl.ladderTopPrev`).
    pub en_escalera: bool,
    /// Modo vuelo de desarrollo: sin gravedad ni choques, como la cámara libre del visor.
    pub vuelo: bool,
    /// Apoyado encima de un objeto desde la última pasada de choques (`RIDE_ON` y `hParent`): no
    /// busca el suelo del escenario ni cambia de altura al agacharse.
    pub sobre: bool,
    /// Salud y salud llena, 16.16 (`Obj.health`, `maxHealth`).
    pub vida: i32,
    pub vida_max: i32,
    /// Sus armas; vacías hasta el primer paso, que le da las del escenario.
    pub armas: Armas,
    /// Pasos desde que murió (0, vivo).
    pub muerte: u16,
    /// El tipo de lo que le hizo el último daño (`Obj.type` del causante, como `VAR_HURT_BY`): la
    /// causa de la muerte.
    pub causa: i32,
    /// La cámara de la muerte, mientras está muerto y el nivel la trae.
    pub camara: Option<Box<crate::camara::CamaraMuerte>>,
    /// Pasos desde que empezó el fundido a negro de la muerte (0, todavía no): al acabar la cámara de
    /// la muerte o, sin ella, al morir.
    pub fundido: u16,
    /// Empujón del último golpe, que se suma al movimiento `empuje_pasos` pasos (`PlayerCtl.knock`).
    pub empuje: Vec3Fx,
    pub empuje_pasos: u8,
    /// Temblor de la cámara: amplitud que toca y pasos que quedan (`CameraCtl.shakeAmp`, `shakeFrames`).
    pub sacudida: i16,
    pub sacudida_pasos: u8,
    /// Lo que sube (−) o baja (+) el ojo en este paso por el temblor.
    pub temblor: i16,
    /// Pasos que queda encendida cada flecha del indicador de golpes: delante, detrás, izquierda y
    /// derecha (`g_HitBlink*`).
    pub golpes: [u8; 4],
    /// Lo último que ha cogido, para el aviso del HUD.
    pub aviso: Option<crate::recogible::Aviso>,
    /// Empieza (y reaparece) con todas las armas cargadas al máximo ([`crate::Arranque::municion_llena`]).
    pub municion_llena: bool,
    /// La munición con la que empieza cada arma de `g_Weapons` (vacía: la del escenario), la que
    /// dejó el nivel anterior de la misión ([`crate::armas::Armas::dotacion`]).
    pub dotacion: Vec<i16>,
}

impl Jugador {
    /// Un jugador nuevo de la entidad `entidad`, en `inicio`, de pie y en el suelo.
    pub fn new(entidad: Handle, inicio: Inicio) -> Self {
        Self {
            entidad,
            cabeceo: inicio.cabeceo,
            inicio,
            previo: Comando::default(),
            vel: Vec3Fx::CERO,
            avance: Fx::CERO,
            mov: Vec3Fx::CERO,
            en_suelo: true,
            pos_segura: inicio.pos,
            suelo_y: inicio.pos.y,
            gravedad: true,
            agachado: false,
            altura: ALTURA,
            ojo: OJO,
            ojo_meta: OJO,
            ejes: BASE.map(EjeDigital::new),
            girando: false,
            escalera: None,
            dentro: None,
            en_escalera: false,
            vuelo: false,
            sobre: false,
            vida: armas::VIDA_MAX,
            vida_max: armas::VIDA_MAX,
            armas: Armas::default(),
            muerte: 0,
            causa: 0,
            camara: None,
            fundido: 0,
            empuje: Vec3Fx::CERO,
            empuje_pasos: 0,
            sacudida: 0,
            sacudida_pasos: 0,
            temblor: 0,
            golpes: [0; 4],
            aviso: None,
            municion_llena: false,
            dotacion: Vec::new(),
        }
    }

    /// Resta salud (`Obj_Hurt`); a 0, muere.
    pub fn herir(&mut self, dano: i32) {
        if self.muerte > 0 {
            return;
        }
        self.vida = self.vida.saturating_sub(dano);
        if self.vida <= 0 {
            self.vida = 0;
            self.muerte = 1;
        }
    }

    /// Hace temblar la cámara (`Camera_Shake`): el último temblor sustituye al que hubiera.
    pub fn sacudir(&mut self, amplitud: i16, pasos: u8) {
        self.sacudida = amplitud;
        self.sacudida_pasos = pasos;
    }

    /// El temblor de este paso, al final de él (`Camera_Update`): el ojo se mueve la amplitud, que pasa
    /// a la mitad y de signo contrario.
    pub(crate) fn temblar(&mut self) {
        if self.sacudida_pasos > 0 {
            self.temblor = self.sacudida;
            self.sacudida = -(self.sacudida >> 1);
            self.sacudida_pasos -= 1;
        } else {
            self.temblor = 0;
        }
    }

    /// Vuelve al punto de inicio, de pie y parado.
    pub fn reaparecer(&mut self, e: &mut Entidad) {
        let vuelo = self.vuelo;
        let dotacion = std::mem::take(&mut self.dotacion);
        *self = Self {
            previo: self.previo,
            vuelo,
            municion_llena: self.municion_llena,
            dotacion,
            ..Self::new(self.entidad, self.inicio)
        };
        e.pos = self.inicio.pos;
        e.rot[1] = self.inicio.guinada;
    }

    /// Un paso del jugador con su comando `c` y las acciones `pulsadas` en este paso. Devuelve lo que
    /// sale de su arma.
    pub fn paso(
        &mut self,
        esc: &Escenario,
        e: &mut Entidad,
        c: &Comando,
        pulsadas: u16,
        rand: &mut Rand,
    ) -> Option<Disparo> {
        if pulsadas & accion::REINICIAR != 0 {
            self.reaparecer(e);
            return None;
        }
        for g in &mut self.golpes {
            *g = g.saturating_sub(1);
        }
        if let Some(a) = &mut self.aviso {
            a.pasos += 1;
            if a.pasos >= crate::recogible::PASOS_AVISO {
                self.aviso = None;
            }
        }
        // Muerto: la cámara de la muerte y el fundido; reaparece en su inicio, con la salud y las armas
        // de partida nueva.
        if self.muerte > 0 {
            if self.muerte == 1
                && let Some(m) = &esc.camara
            {
                self.camara = Some(Box::new(crate::camara::CamaraMuerte::new(m, self, e, rand)));
            }
            if let (Some(c), Some(m)) = (&mut self.camara, &esc.camara) {
                c.paso(esc, m, rand);
                // `Player_UpdateDead`: el cuerpo sigue a la cámara.
                e.pos = c.pos;
                e.rot[1] = crate::fijo::Angulo(c.rot[1]);
                if self.fundido == 0 && (c.acabada() || self.muerte >= MUERTE_MAX) {
                    self.fundido = 1;
                }
            } else if self.fundido == 0 {
                self.fundido = 1;
            }
            if self.fundido > 0 {
                self.fundido = self.fundido.saturating_add(1);
            }
            self.muerte = self.muerte.saturating_add(1);
            if self.muerte > ESPERA_REAPARECER {
                self.reaparecer(e);
            }
            return None;
        }
        if !self.armas.armado(&esc.armas) {
            let s = self.armas.sistema(&esc.armas, false, self.agachado);
            self.armas.reiniciar(&esc.armas, &s, rand, &self.dotacion);
            if self.municion_llena {
                self.armas.municion.clone_from(&self.armas.municion_max);
            }
        }
        if pulsadas & accion::VOLAR != 0 {
            self.vuelo = !self.vuelo;
            if !self.vuelo {
                // Al dejar de volar cae desde donde está.
                self.vel = Vec3Fx::CERO;
                self.mov = Vec3Fx::CERO;
                self.en_suelo = false;
                self.pos_segura = e.pos;
            }
        }
        if self.vuelo {
            let g = self.ejes[GUINADA].leer(c.girar, ACEL_GIRO);
            let p = self.ejes[CABECEO].leer(c.mirar, ACEL_GIRO);
            self.girar(e, c, g, p);
            volar(e, self.cabeceo, c);
            self.pos_segura = e.pos;
            return None;
        }
        // Caída fuera del mundo: 10 000 de daño (`Player_Update`).
        if e.pos.y.0 > FUERA_DEL_MUNDO {
            self.herir(0x2710_0000);
            return None;
        }
        let mandos = Mandos {
            disparar: c.tiene(accion::DISPARAR),
            disparar_pulsado: pulsadas & accion::DISPARAR != 0,
            enfundar: pulsadas & accion::ENFUNDAR != 0,
            usar: pulsadas & accion::USAR != 0,
            apuntar: c.tiene(accion::APUNTAR),
        };
        let s = self
            .armas
            .sistema(&esc.armas, mandos.disparar, self.agachado);
        self.armas
            .antes(&esc.armas, &mandos, self.en_suelo, &s, rand);
        // La escalera actualiza antes que el jugador: le deja su tope si está a su alcance.
        let escalera = self
            .escalera
            .and_then(|k| esc.escaleras.get(usize::from(k)))
            .is_some_and(|l| alcanza(l, e.pos));
        self.actualizar(esc, pulsadas);
        if escalera && self.agachado {
            self.levantarse();
        }
        self.controlar(e, c, escalera);
        if !escalera {
            self.gravedad = true;
        }
        let en_marcha = self.avance != Fx::CERO || self.vel.x != Fx::CERO;
        // El empujón del último golpe (agachado, no).
        if self.empuje_pasos > 0 {
            if self.agachado {
                self.empuje_pasos = 0;
            } else {
                self.mov.x = self.mov.x - Fx(self.vel.x.0 >> 2) + self.empuje.x;
                self.mov.y = self.mov.y - Fx(self.vel.y.0 >> 2) + self.empuje.y;
                self.mov.z = self.mov.z - Fx(self.vel.z.0 >> 2) + self.empuje.z;
                self.empuje_pasos -= 1;
            }
        }
        let s = self
            .armas
            .sistema(&esc.armas, mandos.disparar, self.agachado);
        self.armas.despues(&esc.armas, en_marcha, &s, rand);
        if escalera {
            self.en_escalera = true;
        } else if self.en_escalera {
            self.vel.y = Fx::CERO;
            self.en_escalera = false;
        }
        self.mover(esc, e);
        // Los volúmenes: al entrar en el cilindro de una escalera se crea su objeto (y se borra el de
        // la anterior).
        let dentro = esc
            .escaleras
            .iter()
            .position(|l| en_cilindro(l, e.pos))
            .map(|k| k as u16);
        if dentro.is_some() && dentro != self.dentro {
            self.escalera = dentro;
        }
        self.dentro = dentro;
        self.armas.usar(&esc.armas, &s, rand)
    }

    /// Salto, agacharse y la altura del ojo (`Player_Update`, 0x8007A6B0).
    fn actualizar(&mut self, esc: &Escenario, pulsadas: u16) {
        if !self.armas.apuntando
            && self.en_suelo
            && pulsadas & accion::SALTAR != 0
            && !self.agachado
        {
            self.en_suelo = false;
            self.vel.y = Fx(SALTO);
        }
        // CTL_CROUCH alterna: al agacharse solo cambia la meta del ojo; al llegar, Player_Crouch.
        if pulsadas & accion::AGACHARSE != 0 {
            if self.agachado {
                self.levantarse();
            } else {
                self.agachado = true;
                self.ojo_meta = esc.ojo_agachado;
            }
        }
        // El ojo se acerca a su meta de 20 en 20; a 18 o menos llega de golpe, salvo agachado y
        // moviéndose o girando, que se aleja al doble por el mismo lado (un vaivén del original).
        if self.ojo != self.ojo_meta {
            let d = if self.ojo > self.ojo_meta + CERCA_OJO {
                -PASO_OJO
            } else if self.ojo < self.ojo_meta - CERCA_OJO {
                PASO_OJO
            } else if self.agachado
                && (self.avance != Fx::CERO || self.vel.x != Fx::CERO || self.girando)
            {
                self.ojo - self.ojo_meta
            } else {
                self.ojo_meta - self.ojo
            };
            self.ojo += d;
            if self.ojo == self.ojo_meta && self.agachado {
                self.agacharse();
            }
        } else if self.agachado && !self.sobre {
            self.altura = ALTURA_AGACHADO;
        }
    }

    /// `Player_Crouch` (0x800798AC): altura de agachado (si no está encima de un objeto) y ejes de
    /// andar y de lado a la cuarta parte.
    fn agacharse(&mut self) {
        self.agachado = true;
        if !self.sobre {
            self.altura = ALTURA_AGACHADO;
        }
        for k in [ANDAR, LATERAL] {
            self.ejes[k].max = BASE[k] >> 2;
        }
    }

    /// `Player_Stand` (0x80079718): de pie al momento, sin mirar si cabe (como el original).
    fn levantarse(&mut self) {
        self.agachado = false;
        self.altura = ALTURA;
        for k in [ANDAR, LATERAL] {
            self.ejes[k].max = BASE[k];
        }
        self.ojo_meta = OJO;
    }

    /// Guiñada y cabeceo con los ejes (`girar`, `mirar`) más el ratón (`guinada`, `cabeceo`).
    fn girar(&mut self, e: &mut Entidad, c: &Comando, guinada: i32, cabeceo: i32) {
        e.rot[1] = e.rot[1].envuelto(guinada.wrapping_add(c.guinada));
        // `PlayerPitch`: el eje del original es negativo hacia arriba y resta su mitad.
        let mut p = self.cabeceo.0;
        if cabeceo != 0 {
            p = p.saturating_sub(-cabeceo >> 1);
        }
        p = p.saturating_add(c.cabeceo);
        self.cabeceo = Angulo(p.clamp(-CABECEO_MAX, CABECEO_MAX));
        self.girando = guinada != 0 || c.guinada != 0;
    }

    /// Los ejes del mando (`Player_Control`, 0x8007F300, modo CMODE_SINGLE con el cabeceo del modo 1).
    /// En la escalera, andar sube o baja; si no se mueve por ella, se vuelve a leer el eje (y avanza
    /// otra vez su aceleración, como en el original) para andar.
    /// Apuntando, los pies se quedan quietos (el original deja asomarse de lado, que aún no está).
    fn controlar(&mut self, e: &mut Entidad, c: &Comando, escalera: bool) {
        if self.armas.apuntando {
            self.avance = Fx::CERO;
            self.vel.x = Fx::CERO;
        } else {
            if !(escalera && self.trepar(e, c)) {
                self.avance = Fx(self.ejes[ANDAR].leer(c.andar, ACEL_ANDAR));
            }
            self.vel.x = Fx(self.ejes[LATERAL].leer(c.lateral, ACEL_ANDAR));
        }
        let g = self.ejes[GUINADA].leer(c.girar, ACEL_GIRO);
        let p = self.ejes[CABECEO].leer(c.mirar, ACEL_GIRO);
        self.girar(e, c, g, p);
    }

    /// Subir o bajar por la escalera (`Player_ClimbLadder`, 0x8007F1E0): sin gravedad ni avance, adelante
    /// sube a la mitad de la velocidad de andar y atrás baja hasta el suelo. Devuelve si se mueve.
    fn trepar(&mut self, e: &Entidad, c: &Comando) -> bool {
        self.vel.y = Fx::CERO;
        self.avance = Fx::CERO;
        self.gravedad = false;
        // El eje del original es negativo hacia delante.
        let v = -self.ejes[ANDAR].leer(c.andar, ACEL_ANDAR) >> 1;
        if v < 0 {
            self.en_suelo = false;
            self.vel.y = Fx(v);
            true
        } else if v > 0 && e.pos.y < self.suelo_y {
            self.vel.y = Fx(v.min((self.suelo_y - e.pos.y).0));
            true
        } else {
            false
        }
    }

    /// Un paso de movimiento (`Obj_Move`, 0x8006C83C, la parte del jugador): gravedad, velocidad girada
    /// al mundo, paredes y suelo. `Player_OnCollide` para al jugador al aterrizar.
    fn mover(&mut self, esc: &Escenario, e: &mut Entidad) {
        let antes_en_suelo = self.en_suelo;
        self.vel.z = self.avance;
        if !self.en_suelo && self.gravedad {
            self.vel.y = Fx((self.vel.y.0 + GRAVEDAD).min(CAIDA_MAX));
        }
        // La velocidad en 1/16 de unidad, girada con la matriz de la guiñada como `rtv0`.
        let v = [self.vel.x, self.vel.y, self.vel.z].map(|c| i64::from((c.0 >> 12) as i16));
        let a = e.rot[1].unidades();
        let (s, co) = (i64::from(rsin(a)), i64::from(rcos(a)));
        let mv = [
            ((co * v[0] + s * v[2]) >> 12) as i32,
            v[1] as i32,
            ((-s * v[0] + co * v[2]) >> 12) as i32,
        ];
        e.pos.x += Fx(mv[0] << 12) + self.mov.x;
        e.pos.y += Fx(mv[1] << 12) + self.mov.y;
        e.pos.z += Fx(mv[2] << 12) + self.mov.z;
        let mv = mv.map(|m| m >> 4);

        // Paredes, desde la posición segura.
        let dv = [
            (e.pos.x.0 >> 16) - (self.pos_segura.x.0 >> 16),
            (e.pos.y.0 >> 16) - (self.pos_segura.y.0 >> 16),
            (e.pos.z.0 >> 16) - (self.pos_segura.z.0 >> 16),
        ]
        .map(|c| i32::from(c as i16));
        let r = deslizar(esc, &mut e.pos, self.pos_segura, dv, RADIO, self.altura);
        if r.choque == Choque::Dentro {
            e.pos = self.pos_segura;
            self.en_suelo = antes_en_suelo;
        }
        if r.planos > 0 {
            if dv[1] > 0x800 && mv[1] < 0 && self.vel.y.0 > 0 {
                self.vel.y = Fx::CERO;
                e.pos.y = self.pos_segura.y;
            }
            self.vel.x = Fx::CERO;
            self.vel.z = Fx::CERO;
        }

        // Suelo: encima de un objeto no se busca; sin suelo debajo, vuelve atrás (un borde o fuera
        // del mapa).
        if self.sobre {
            self.mov = Vec3Fx::CERO;
            self.pos_segura = e.pos;
            return;
        }
        match suelo(esc, e.pos) {
            None => {
                e.pos = self.pos_segura;
                if !antes_en_suelo {
                    e.pos.y = self.suelo_y;
                }
                self.en_suelo = true;
            }
            Some(s) => {
                let h = s.altura;
                let d = (e.pos.y.0 >> 16) - h;
                self.suelo_y = Fx::ent(h);
                if self.en_suelo {
                    // Lo sigue si queda por encima o hasta 32 por debajo; si no, sale al aire.
                    if d >= -BAJADA {
                        e.pos.y = Fx::ent(h);
                    } else {
                        self.en_suelo = false;
                    }
                } else if self.gravedad
                    && !(d < 0 && d.abs() > mv[1].min(0x30) + 0x10)
                    && mv[1] >= 0
                {
                    // Aterriza (y Player_OnCollide lo para del todo).
                    e.pos.y = Fx::ent(h);
                    self.mov.y = Fx::CERO;
                    self.vel = Vec3Fx::CERO;
                    self.en_suelo = true;
                }
            }
        }
        self.mov = Vec3Fx::CERO;
        self.pos_segura = e.pos;
    }
}

/// Distancia en planta aproximada de `Obj_DistXZ` (0x80050658): |dx| + |dz| − mín/2, en unidades.
fn distancia_xz(a: Vec3Fx, b: Vec3Fx) -> i32 {
    let dx = b.x.0.wrapping_sub(a.x.0).wrapping_abs();
    let dz = b.z.0.wrapping_sub(a.z.0).wrapping_abs();
    (dx >> 16) + (dz >> 16) - (dx.min(dz) >> 17)
}

/// Si el jugador en `pos` está al alcance de la escalera: a menos de su radio en planta y por debajo de
/// su tope (`Ladder_Update`, 0x800611D0).
fn alcanza(l: &Escalera, pos: Vec3Fx) -> bool {
    let centro = Vec3Fx::de_unidades(l.pos);
    let tope = centro.y.0.wrapping_sub(i32::from(l.alto) << 16);
    i32::from(l.radio) >= distancia_xz(centro, pos) && pos.y.0 >= tope
}

/// Si `pos` está dentro del cilindro de la escalera (`Trigger_InCylinder`): entre −`alto` y −`bajo` en
/// altura y a menos de `radio` en planta.
fn en_cilindro(l: &Escalera, pos: Vec3Fx) -> bool {
    let p = [pos.x.0, pos.y.0, pos.z.0].map(|c| i32::from((c >> 16) as i16));
    let c = l.pos.map(i32::from);
    let (a, b) = (-i32::from(l.alto), -i32::from(l.bajo));
    let dy = p[1] - c[1];
    if dy < a.min(b) || a.max(b) < dy {
        return false;
    }
    let (dx, dz) = (p[0] - c[0], p[2] - c[2]);
    let r = i32::from(l.radio);
    if r < dx.abs() || r < dz.abs() {
        return false;
    }
    r * r - (dx * dx + dz * dz) > 0
}

/// El vuelo de la cámara libre del visor, en punto fijo: se desplaza a [`VELOCIDAD_VUELO`] hacia donde
/// manda la suma de adelante (con el cabeceo), lado y vertical.
fn volar(e: &mut Entidad, cabeceo: Angulo, c: &Comando) {
    let (sy, cy) = (rsin(e.rot[1].unidades()), rcos(e.rot[1].unidades()));
    let (sp, cp) = (rsin(cabeceo.unidades()), rcos(cabeceo.unidades()));
    // Adelante, derecha y arriba en 4.12 (+Y abajo).
    let adelante = [(sy * cp) >> 12, -sp, (cy * cp) >> 12];
    let derecha = [cy, 0, -sy];
    let arriba = [0, -4096, 0];
    let vertical = i32::from(c.tiene(accion::SUBIR)) - i32::from(c.tiene(accion::BAJAR));
    let dir: [i64; 3] = std::array::from_fn(|k| {
        i64::from(adelante[k]) * i64::from(c.andar)
            + i64::from(derecha[k]) * i64::from(c.lateral)
            + i64::from(arriba[k]) * i64::from(vertical * 127)
    });
    let largo = isqrt(dir.iter().map(|d| (d * d) as u64).sum()) as i64;
    if largo == 0 {
        return;
    }
    let v = i64::from(VELOCIDAD_VUELO.0) * if c.tiene(accion::RAPIDO) { 4 } else { 1 };
    let d = dir.map(|k| Fx((v * k / largo) as i32));
    e.pos += Vec3Fx::new(d[0], d[1], d[2]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mundo::Mundo;
    use crate::suelo::pruebas::{TriPrueba, suelo_plano, zona};

    fn plano() -> Escenario {
        Escenario {
            zonas: vec![zona(
                [-3000, -3000, 3000, 3000],
                &suelo_plano(-3000, -3000, 3000, 3000, 0),
            )],
            ..Default::default()
        }
    }

    /// Un mundo con un jugador en (x, y, z) mirando a +Z.
    fn mundo(x: i32, y: i32, z: i32) -> Mundo {
        let mut m = Mundo::new(1);
        m.add_jugador(Inicio {
            pos: Vec3Fx::new(Fx::ent(x), Fx::ent(y), Fx::ent(z)),
            ..Default::default()
        });
        m
    }

    fn pos(m: &Mundo) -> [i32; 3] {
        let p = m.entidad_jugador(0).unwrap().pos;
        [p.x.0, p.y.0, p.z.0]
    }

    fn andar(andar: i8, lateral: i8) -> Comando {
        Comando {
            andar,
            lateral,
            ..Default::default()
        }
    }

    fn accion(a: u16) -> Comando {
        Comando {
            acciones: a,
            ..Default::default()
        }
    }

    #[test]
    fn anda_a_32_y_luego_a_35() {
        let esc = plano();
        let mut m = mundo(0, 0, 0);
        let mut z = vec![];
        for _ in 0..4 {
            m.paso(&esc, &[andar(127, 0)]);
            z.push(pos(&m)[2] >> 16);
        }
        assert_eq!(z, [32, 67, 102, 137]);
        // Al soltar, se para en seco; atrás igual.
        m.paso(&esc, &[andar(0, 0)]);
        assert_eq!(pos(&m)[2] >> 16, 137);
        m.paso(&esc, &[andar(-127, 0)]);
        assert_eq!(pos(&m)[2] >> 16, 105);
        // De lado a +X y en diagonal sin normalizar.
        let mut m = mundo(0, 0, 0);
        m.paso(&esc, &[andar(127, 127)]);
        assert_eq!(pos(&m), [32 << 16, 0, 32 << 16]);
        // Un stick a medias: proporcional, sin aceleración.
        let mut m = mundo(0, 0, 0);
        m.paso(&esc, &[andar(64, 0)]);
        assert_eq!(
            pos(&m)[2],
            ((i64::from(VELOCIDAD) * 64 / 127) >> 12 << 12) as i32
        );
    }

    #[test]
    fn el_giro_acelera_en_8_pasos() {
        let esc = plano();
        let mut m = mundo(0, 0, 0);
        let mut previo = 0;
        let mut pasos = vec![];
        for _ in 0..9 {
            m.paso(
                &esc,
                &[Comando {
                    girar: 127,
                    ..Default::default()
                }],
            );
            let g = m.entidad_jugador(0).unwrap().rot[1].0 >> 16;
            pasos.push(g - previo);
            previo = g;
        }
        assert_eq!(pasos, [2, 6, 12, 20, 30, 42, 56, 60, 60]);
        // Mirar arriba: la mitad del eje, hasta el límite.
        let mut m = mundo(0, 0, 0);
        let mirar = Comando {
            mirar: 127,
            ..Default::default()
        };
        m.paso(&esc, &[mirar]);
        assert_eq!(m.jugadores[0].cabeceo, Angulo::de_unidades(1));
        for _ in 0..30 {
            m.paso(&esc, &[mirar]);
        }
        assert_eq!(m.jugadores[0].cabeceo.0, CABECEO_MAX);
    }

    #[test]
    fn el_salto_sube_156_en_12_pasos() {
        let esc = plano();
        let mut m = mundo(0, 0, 0);
        m.paso(&esc, &[accion(accion::SALTAR)]);
        let mut ys = vec![pos(&m)[1] >> 16];
        for _ in 0..30 {
            m.paso(&esc, &[accion(accion::SALTAR)]);
            ys.push(pos(&m)[1] >> 16);
        }
        assert_eq!(ys[11], -156);
        assert_eq!(ys.iter().min(), Some(&-156));
        assert_eq!(ys[24], 0);
        assert!(m.jugadores[0].en_suelo);
        // Mantener el botón no vuelve a saltar.
        assert_eq!(ys[30], 0);
    }

    #[test]
    fn agacharse_tarda_8_pasos() {
        let esc = plano();
        let mut m = mundo(0, 0, 0);
        m.paso(&esc, &[accion(accion::AGACHARSE)]);
        let mut ojos = vec![m.jugadores[0].ojo];
        for _ in 0..8 {
            m.paso(&esc, &[accion(accion::AGACHARSE)]);
            ojos.push(m.jugadores[0].ojo);
        }
        assert_eq!(&ojos[..8], [-220, -200, -180, -160, -140, -120, -100, -80]);
        assert_eq!(m.jugadores[0].altura, ALTURA_AGACHADO);
        // Agachado: a 8,75 por paso y sin saltar.
        let z = pos(&m)[2];
        m.paso(&esc, &[andar(127, 0)]);
        assert_eq!(pos(&m)[2] - z, 0x8_C000);
        m.paso(&esc, &[accion(accion::SALTAR)]);
        assert!(m.jugadores[0].en_suelo);
        // De pie al momento; el ojo vuelve en 8 pasos.
        m.paso(&esc, &[accion(accion::AGACHARSE)]);
        assert!(!m.jugadores[0].agachado);
        assert_eq!(m.jugadores[0].altura, ALTURA);
        for _ in 0..7 {
            m.paso(&esc, &[Comando::default()]);
        }
        assert_eq!(m.jugadores[0].ojo, OJO);
    }

    #[test]
    fn cae_desde_un_borde_y_no_sale_del_mapa() {
        // Una plataforma a −200 hasta z = 500 y el suelo a 0 desde ahí.
        let mut tris: Vec<TriPrueba> = suelo_plano(-1000, -1000, 1000, 500, -200).to_vec();
        tris.extend(suelo_plano(-1000, 500, 1000, 1000, 0));
        let esc = Escenario {
            zonas: vec![zona([-1000, -1000, 1000, 1000], &tris)],
            ..Default::default()
        };
        let mut m = mundo(0, -200, 400);
        let mut en_el_aire = false;
        for _ in 0..30 {
            m.paso(&esc, &[andar(127, 0)]);
            en_el_aire |= !m.jugadores[0].en_suelo;
        }
        assert!(en_el_aire);
        assert!(m.jugadores[0].en_suelo);
        assert_eq!(pos(&m)[1], 0);
        // El borde del mapa: sin suelo, vuelve atrás.
        assert!(pos(&m)[2] >> 16 <= 1000);
        assert!(pos(&m)[2] >> 16 > 1000 - 35);
    }

    #[test]
    fn la_pared_lo_para() {
        let esc = crate::paredes::pruebas::sala();
        let mut m = mundo(300, 0, 300);
        for _ in 0..20 {
            m.paso(&esc, &[andar(127, 0)]);
        }
        assert_eq!(pos(&m), [300 << 16, 0, 396 << 16]);
    }

    /// Suelo a 0 hasta z = 600, una plataforma a −300 desde ahí y una escalera en (0, 0, 520) de radio 100
    /// que sube hasta −300.
    fn con_escalera() -> Escenario {
        let mut tris: Vec<TriPrueba> = suelo_plano(-1000, -1000, 1000, 600, 0).to_vec();
        tris.extend(suelo_plano(-1000, 600, 1000, 1000, -300));
        Escenario {
            zonas: vec![zona([-1000, -1000, 1000, 1000], &tris)],
            escaleras: vec![Escalera {
                pos: [0, 0, 520],
                radio: 100,
                alto: 300,
                bajo: -250,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn sube_por_la_escalera() {
        let esc = con_escalera();
        let mut m = mundo(0, 0, 440);
        // El primer paso anda (aún no hay escalera); desde el segundo sube sin avanzar, a la mitad de
        // la velocidad de andar (el eje ya va a 35).
        m.paso(&esc, &[andar(127, 0)]);
        assert_eq!(pos(&m), [0, 0, 472 << 16]);
        assert_eq!(m.jugadores[0].escalera, Some(0));
        m.paso(&esc, &[andar(127, 0)]);
        assert_eq!(pos(&m), [0, -0x11_8000, 472 << 16]);
        m.paso(&esc, &[andar(127, 0)]);
        assert_eq!(pos(&m)[1], -0x23_0000);
        // Arriba sale de la escalera, avanza y cae en la plataforma.
        for _ in 0..40 {
            m.paso(&esc, &[andar(127, 0)]);
        }
        assert!(m.jugadores[0].en_suelo);
        assert_eq!(pos(&m)[1], -300 << 16);
        assert!(pos(&m)[2] > 600 << 16);
    }

    #[test]
    fn baja_por_la_escalera_hasta_el_suelo() {
        let esc = con_escalera();
        let mut m = mundo(0, 0, 440);
        for _ in 0..6 {
            m.paso(&esc, &[andar(127, 0)]);
        }
        assert!(pos(&m)[1] < -50 << 16);
        let z = pos(&m)[2];
        for _ in 0..12 {
            m.paso(&esc, &[andar(-127, 0)]);
        }
        // Baja sin pasar del suelo y luego anda hacia atrás.
        assert_eq!(pos(&m)[1], 0);
        assert!(pos(&m)[2] < z);
        for _ in 0..10 {
            m.paso(&esc, &[andar(-127, 0)]);
        }
        assert!(m.jugadores[0].en_suelo);
        assert_eq!(pos(&m)[1], 0);
    }

    #[test]
    fn muere_al_caer_del_mundo_y_reaparece() {
        let esc = Escenario::default();
        let mut m = mundo(0, 0, 0);
        m.entidades.get_mut(m.jugadores[0].entidad).unwrap().pos.y = Fx(FUERA_DEL_MUNDO + 1);
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.jugadores[0].vida, 0);
        for _ in 0..ESPERA_REAPARECER {
            assert!(m.jugadores[0].muerte > 0);
            m.paso(&esc, &[Comando::default()]);
        }
        assert_eq!(m.jugadores[0].muerte, 0);
        assert_eq!(m.jugadores[0].vida, crate::armas::VIDA_MAX);
        assert_eq!(pos(&m), [0, 0, 0]);
    }
}
