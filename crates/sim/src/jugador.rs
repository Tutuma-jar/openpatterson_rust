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
use crate::grabacion::truco;
use crate::mando::OpcionesMando;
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
/// La velocidad del salto con el truco (`PL_CHEAT_JUMP`).
pub const SALTO_TRUCO: i32 = -0x6_8000;
/// Gravedad por paso y velocidad máxima de caída (`Obj_Move`).
pub const GRAVEDAD: i32 = 0x2_0000;
pub const CAIDA_MAX: i32 = 0x4B_0000;
/// La gravedad y la caída máxima con el truco del salto (`Obj_Move`: `PL_CHEAT_JUMP`).
const GRAVEDAD_TRUCO: i32 = 0x2000;
const CAIDA_MAX_TRUCO: i32 = 0x4_B000;
/// Radio del jugador para las paredes (`Player_Reset`).
pub const RADIO: i32 = 100;
/// Altura de colisión de pie y agachado (`Player_Create`, `Player_Crouch`; en los mapas de partida,
/// `Player_SetCrouching` de LEVEL2P: 0x960000). La de agachado la da el escenario.
pub const ALTURA: i32 = 240;
pub const ALTURA_AGACHADO: i32 = 80;
pub const ALTURA_AGACHADO_PARTIDA: i32 = 150;
/// Altura del ojo de pie (`Camera_ResetOffsets`: eyeHeight −0xF0) y agachado (`Player_Update`: −0x50;
/// −0x96 en la misión 5, nivel 4, y en LEVEL2P, que da el escenario).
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
/// Lo que vale [`Jugador::fundido`] en el paso en que llega la vida nueva (`LVL_RESPAWN`). El fundido
/// se crea delante del jugador en la lista y empieza a avanzar en el paso siguiente (en el que se crea,
/// `fundido` ya vale 2); en su paso 66 (la espera, los pasos y el último, con `hold` 0) se borra, y
/// en ese mismo paso `Player_UpdateDead` ya no lo encuentra y pide la vida nueva.
pub const PASOS_MUERTE: u16 = FUNDIDO + 3;
/// Lo que se mantiene el negro de la muerte sin cámara animada (`Player_Die`: `ScreenFade_Create(FADE_ON,
/// 0x32, 0xF, 0x78, …)`): con `hold` 0x78 el color sí llega a la pantalla, y el fundido se borra
/// 0x78 pasos más tarde.
pub const NEGRO_SIN_CAMARA: u16 = 0x78;
/// Lo que vale [`Jugador::fundido`] cuando el fundido de la muerte se borra: [`PASOS_MUERTE`] con la
/// cámara de la muerte (`hold` 0) y [`NEGRO_SIN_CAMARA`] más sin ella.
pub const fn fin_fundido_muerte(con_camara: bool) -> u16 {
    if con_camara {
        PASOS_MUERTE
    } else {
        PASOS_MUERTE + NEGRO_SIN_CAMARA
    }
}

/// Un paso de [`Jugador::fundido`] mientras está muerto: con `empieza` (acabada la cámara de la muerte,
/// o sin ella) y aún sin fundido, se crea (`ScreenFade_Create` en `Player_UpdateDead` o `Player_Die`),
/// y desde ahí sube uno por paso, ya en el mismo en que se crea (vale 2).
pub fn avanzar_fundido_muerte(fundido: u16, empieza: bool) -> u16 {
    let f = if fundido == 0 && empieza { 1 } else { fundido };
    if f > 0 { f.saturating_add(1) } else { 0 }
}

/// El color con que se dibuja el fundido de la muerte con [`Jugador::fundido`] en `fundido`, si se
/// dibuja (`ScreenFade_Update`, fade.c:12-52). Se crea sin `onDraw` y empieza a dibujarse al acabar
/// los 0x32 pasos de espera; en LEVEL la primitiva tiene el color inicial (0, que no resta nada) hasta
/// el último paso de color, en el que recibe el final (0xFF): con `hold` 0 (con cámara) se borra en esa
/// misma pasada; sin cámara, con `hold` 0x78, se ve con 0xFF hasta que se borra.
pub fn color_fundido_muerte(con_camara: bool, fundido: u16) -> Option<u8> {
    const DIBUJA: u16 = 2 + 0x32;
    if fundido < DIBUJA || fundido >= fin_fundido_muerte(con_camara) {
        None
    } else if fundido < PASOS_MUERTE {
        Some(0)
    } else {
        Some(0xFF)
    }
}

/// El fundido de la muerte tapa la pantalla de negro: el color final, 0xFF, que solo llega a verse sin
/// la cámara de la muerte ([`color_fundido_muerte`]).
pub fn negro_de_la_muerte(con_camara: bool, fundido: u16) -> bool {
    color_fundido_muerte(con_camara, fundido) == Some(0xFF)
}

/// La animación del arma al morir (`PANIM_DEATH`, `Player_Die`).
const ANIM_MUERTE: i32 = 0xF;
/// La variable del arma cuyo bit 2 marca `ST_BUMPED` al aterrizar o estando en el suelo
/// (`Player_Update`, `Player_OnCollide`).
const VAR_CHOQUE: i32 = 3;
/// Los modos de control (`CMODE_*`, `Player_GetCtlMode`): apuntando o no, según el arma.
pub mod modo {
    /// Apuntando con un arma de tiro a tiro o automática: la mira se mueve por la pantalla.
    pub const APUNTAR_TIRO: u8 = 0;
    pub const APUNTAR_AUTOMATICA: u8 = 1;
    pub const APUNTAR_PRECISION: u8 = 2;
    pub const APUNTAR_COHETE: u8 = 5;
    pub const APUNTAR_LANZAR: u8 = 6;
    pub const TIRO: u8 = 7;
    pub const AUTOMATICA: u8 = 8;
    pub const PESADA: u8 = 9;
}
/// Lo que puede apartarse la mira del centro (`crossRangeX`, `crossRangeY`) con la opción ZOOM AIM
/// (`pNZoomAim`, apagada de serie: `Opts_SetDefaults`, shell_main.c:345) o sin ella, en LEVEL
/// (`PlayerApplyOptions`, player.c:332-340: 0xD0 y 0x56, o 0x40 y 0x1E) o en la partida a dos
/// (`level2p/player.c:847-855`: la mitad de alto, 0x2B o 0xF).
pub const fn rango_mira_con(zoom: bool, dos: bool) -> [i32; 2] {
    match (zoom, dos) {
        (true, false) => [0xD0, 0x56],
        (false, false) => [0x40, 0x1E],
        (true, true) => [0xD0, 0x2B],
        (false, true) => [0x40, 0xF],
    }
}
/// [`rango_mira_con`] sin ZOOM AIM, la de serie: en LEVEL y en la partida a dos.
pub const RANGO_MIRA: [i32; 2] = rango_mira_con(false, false);
pub const RANGO_MIRA_2P: [i32; 2] = rango_mira_con(false, true);
/// Lo que la mira de la partida a dos está más arriba que la de LEVEL: su pantalla es la mitad de alta,
/// con el centro en la línea 0x3C y no en la 0x78, y las constantes verticales de la mira de LEVEL2P son
/// las de LEVEL menos esto (`crossY` 0x47 y no 0x83, la del lanzacohetes 0x37 y no 0x73:
/// `level2p/player.c`, `Player_Init`, `Player_Control`, `Player_CenterCrosshair` y `Player_UpdateAim`).
pub const SUBIDA_MIRA_2P: i32 = 0x3C;
/// Bits de [`Jugador::sobre_enemigo`]: hay un enemigo bajo la mira (`PL_ON_ENEMY`) y está lejos
/// (`PL_ENEMY_FAR`).
pub mod bajo_mira {
    pub const ENEMIGO: u8 = 1;
    pub const LEJOS: u8 = 2;
}
/// Desde qué distancia un enemigo bajo la mira frena el giro, y desde cuál lo frena más
/// (`Player_UpdateAim`).
pub const CERCA_MIRA: i32 = 0x4B0;
pub const LEJOS_MIRA: i32 = 0xABE;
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

fn rango_mira() -> [i32; 2] {
    RANGO_MIRA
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
    /// a 0), con [`EjeDigital::stick`].
    pub(crate) fn leer(&mut self, e: i8, acel: i32) -> i32 {
        self.paso(direccion(e), acel);
        self.lectura(e)
    }

    /// Lo que da el eje con la entrada `e` tras su paso: el valor del control digital o, si es 0 y `e` no es un
    /// botón, el del stick (lo de [`EjeDigital::leer`], sin el paso). Pública para las pruebas del oráculo.
    pub fn lectura(&self, e: i8) -> i32 {
        if self.valor == 0 && direccion(e) == 0 && e != 0 {
            self.stick(e)
        } else {
            self.valor
        }
    }

    /// Lo que da el stick `e` (±[`crate::mando::STICK_MAX`] al tope) con la escala de este eje:
    /// proporcional y sin la curva del mando (`g_CtlStickCurve`), que es cosa de cada equipo, pero con
    /// el tope del original: la curva acaba en 255, así que el stick al tope da 255/256 de la escala
    /// (`CtlAxisRead`: `curva[126] · (scale >> 8)`, con la calibración de serie).
    pub(crate) fn stick(&self, e: i8) -> i32 {
        let tope = i64::from(crate::mando::STICK_MAX) * 256;
        (i64::from(e) * i64::from(self.max) * 255 / tope) as i32
    }
}

/// El botón de una entrada de un [`Comando`]: 1 o −1 con ±127 (−128 cuenta como −127), 0 si es un stick o nada.
fn direccion(e: i8) -> i32 {
    match e {
        127 => 1,
        -128 | -127 => -1,
        _ => 0,
    }
}

/// Si, sin cabeceo, el stick de andar sube y baja la mira o la vista en el modo de control `m`: con la
/// mira móvil siempre (`PlayerAxisWith`) y en los demás modos solo `apuntando` (`PlayerAxisWithFlag`,
/// `PL_AIMING`). Pública para las pruebas del oráculo.
pub fn cabeceo_con_andar(m: u8, apuntando: bool) -> bool {
    m < modo::APUNTAR_PRECISION || apuntando
}

/// La muestra del golpe del cuerpo de la partida contra el suelo o la pared (`PlayerBody_UpdateDead`): una
/// de las dos de la caída al azar (`inl_Rand(2)`). Pública para las pruebas del oráculo.
pub fn muestra_caida(rand: &mut Rand) -> i16 {
    crate::partida::snd0::CAIDA_A + rand.hasta(2) as i16
}

/// Los ejes del jugador: andar, de lado, guiñada y cabeceo.
const ANDAR: usize = 0;
const LATERAL: usize = 1;
pub(crate) const GUINADA: usize = 2;
pub(crate) const CABECEO: usize = 3;
const BASE: [i32; 4] = [VELOCIDAD, VELOCIDAD, GIRO, GIRO];

/// Una vibración del mando (`PadSetVibration`): el motor pequeño encendido o no, la fuerza del
/// grande, los pasos que dura y el patrón con que el grande baja a la mitad (`(1 << bits) − 1`: en
/// los pasos en que la cuenta que queda tiene alguno de esos bits).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Vibracion {
    pub pequeno: bool,
    pub grande: u8,
    pub pasos: u8,
    pub bits: u8,
}

/// Un jugador: su entidad y lo que es solo suyo.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Jugador {
    pub entidad: Handle,
    /// El cabeceo de la vista (`PlayerCtl.pitch`), hacia arriba (+) o abajo (−), limitado a ±[`CABECEO_MAX`]. La
    /// guiñada de la vista (`PlayerCtl.yaw`) es la `rot[1]` de la entidad; el giro del cuerpo es [`Jugador::giro`].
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
    /// Dónde estaba al empezar a moverse en este paso (`Obj.prevPos`): la guarda `Obj_Move` lo primero
    /// (`Obj_SavePrevPos`, level/objects.c:1505), después de su `onUpdate`, así que no cuenta lo que este lo haya
    /// cambiado de sitio (soltar la mira, el transporte, el arma fija). En los pasos sin `Obj_Move`, donde está al
    /// acabar el `onUpdate`. Se pone en cada paso antes de leerla: no se guarda ni cuenta en la huella.
    #[serde(skip)]
    pub pos_previa: Vec3Fx,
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
    /// El giro del cuerpo, que lleva el arma (`Obj.rot`, `Obj.spin`), y a dónde apunta
    /// ([`crate::Mundo::apuntar_jugadores`]).
    pub giro: crate::giro::Giro,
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
    /// El objeto sobre el que se apoyó en la última pasada de choques (`hParent` con `RIDE_ON`): lo
    /// lleva consigo al moverse ([`crate::Mundo`], `Obj_UpdateAll`).
    #[serde(default)]
    pub padre: Option<Handle>,
    /// Salud y salud llena, 16.16 (`Obj.health`, `maxHealth`).
    pub vida: i32,
    pub vida_max: i32,
    /// Sus armas; vacías hasta el primer paso, que le da las del escenario.
    pub armas: Armas,
    /// Pasos desde que murió (0, vivo).
    pub muerte: u16,
    /// El modo de control del paso anterior (`ctlModePrev`).
    pub modo_previo: u8,
    /// Dónde está la mira en la pantalla de 512×240 (`crossX`, `crossY`).
    pub cruz: [i32; 2],
    /// Lo que puede apartarse la mira del centro (`crossRangeX`, `crossRangeY`): [`RANGO_MIRA`], o
    /// [`RANGO_MIRA_2P`] en la partida a dos ([`crate::Mundo::add_jugador`]).
    #[serde(default = "rango_mira")]
    pub rango_mira: [i32; 2],
    /// La mira vertical de LEVEL2P ([`SUBIDA_MIRA_2P`]; la escala, 60 y no 120), en la partida a dos
    /// ([`crate::Mundo::add_jugador`]).
    #[serde(default)]
    pub mira_2p: bool,
    /// Lo que se ha movido la mira con los ejes (`aimYaw`, `aimPitch`; el cabeceo, positivo abajo).
    pub desvio: [i32; 2],
    /// Si hay un enemigo bajo la mira ([`bajo_mira`]), que frena el giro.
    pub sobre_enemigo: u8,
    /// La animación del arma suelta la mira (`PL_ANIM_NO_AIM`): sacar, recargar o guardar el arma,
    /// disparar esperando el siguiente y las 0xD y 0x10. Mientras, no se mira lo que hay bajo ella.
    pub sin_mira: bool,
    /// Dónde se quedan los pies al apuntar (`aimAnchor`), mientras apunta.
    pub ancla: Option<Vec3Fx>,
    /// Lo que se asoma de lado apuntando (`aimStrafe`).
    pub asomo: i32,
    /// El tipo de lo que le hizo el último daño (`lastHitBy`, `Obj.type` del causante, como
    /// `VAR_HURT_BY`): la causa de la muerte. −1 hasta el primero (`Player_Init`, `player.c:1127`); cambia
    /// con un daño que quita salud ([`Jugador::perdio_vida`]) y al tocar una ametralladora fija
    /// ([`Jugador::toca_arma_fija`]).
    pub causa: i32,
    /// La cámara de la muerte, mientras está muerto y el nivel la trae.
    pub camara: Option<Box<crate::camara::CamaraMuerte>>,
    /// El giro (`Obj.rot`, 16.16) con que acabó la última cámara de la muerte: el objeto cámara lo guarda de una vida
    /// a otra.
    #[serde(default)]
    pub rot_camara: [i32; 3],
    /// La última pose que posó la cámara de la muerte ([`crate::camara::CamaraMuerte::posada`]): también la guarda el
    /// objeto cámara de una vida a otra.
    #[serde(default)]
    pub pose_camara: Option<(i16, i16)>,
    /// La animación de la cámara de la muerte creada con el nivel (`Camera_Create`), hasta que muere.
    pub camara_lista: Option<Box<crate::anim::Animador>>,
    /// Pasos desde que empezó el fundido a negro de la muerte (0, todavía no): al acabar la cámara de
    /// la muerte o, sin ella, al morir.
    pub fundido: u16,
    /// La animación de muerte del arma ha acabado (`PL_DEATH_FADE_OUT`): ya no se dibuja.
    pub arma_caida: bool,
    /// La vibración del mando que pidió este paso, si pidió alguna: la última sustituye a las demás.
    /// Es solo salida: no se guarda ni cuenta en la huella.
    #[serde(skip)]
    pub vibracion: Option<Vibracion>,
    /// En este paso ha aparecido en otro sitio (ha entrado en la partida, ha vuelto a la vida, ha reiniciado o se ha transportado): no hay camino
    /// que dibujar desde donde estaba. Es solo salida: no se guarda ni cuenta en la huella.
    #[serde(skip)]
    pub aparece: bool,
    /// El truco del salto (`PL_CHEAT_JUMP`): salta y cae despacio.
    pub truco_salto: bool,
    /// El truco del daño (`PL_CHEAT_DAMAGE`): sus balas y sus golpes quitan cuatro veces más.
    pub truco_dano: bool,
    /// El centro de la esfera de límites sobre los pies (`boundLocal.vy`): −100 de pie, 0 agachado
    /// ([`crate::objetos::limites`]).
    pub centro_limites: i16,
    /// Acaba de reaparecer y aún no ha sacado el arma (`Player_Restart` acaba en `Player_SelectWeapon`, que le
    /// pone la altura del modelo del arma; al empezar el nivel, no).
    pub reaparecido: bool,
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
    /// Los trucos encendidos que valen para él ([`crate::grabacion::truco`]; en la partida, solo
    /// [`truco::DE_PARTIDA`](crate::grabacion::truco::DE_PARTIDA)). Con el de munición empieza (y
    /// reaparece) con todas las armas cargadas al máximo.
    pub trucos: u32,
    /// Sus opciones de control (`PlayerApplyOptions`): el esquema, la vista del revés, ZOOM AIM y FAST
    /// AIM ([`Jugador::aplicar_opciones`]).
    pub mando: OpcionesMando,
    /// El cabeceo fijo del modo de apuntar 2 (`PL_PITCH_LOCK`): apuntar libre (L2 y R2 en el esquema
    /// 5) lo pone y lo quita, y agacharse y levantarse lo quitan (`Player_Crouch`, `Player_Stand`).
    pub cabeceo_fijo: bool,
    /// La munición con la que empieza cada arma de `g_Weapons` (vacía: la del escenario), la que
    /// dejó el nivel anterior de la misión ([`crate::armas::Armas::dotacion`]).
    pub dotacion: Vec<i16>,
    /// Con el código de medalla, la salud con que empieza cada vida ([`crate::OpcionesPartida::salud`],
    /// `Player_NewLife`); sin él, la llena ([`Jugador::vida_max`]).
    pub salud_vida: Option<i32>,
    /// Subido a una ametralladora fija (`PL_MOUNTED`, `hMount`).
    pub montado: Option<crate::arma_fija::Montado>,
    /// Se ha bajado de ella en este paso (`dismountStamp`): no se vuelve a subir hasta el siguiente.
    pub desmontado: bool,
    /// Lo de la partida entre jugadores: bajas, potenciadores, marcador.
    #[serde(default)]
    pub partida: crate::partida::DelJugador,
}

/// `PlayerPitchCenter` (level2p/player.c:3076): un paso del cabeceo `p` hacia el centro, un cuarto si está
/// cerca y un octavo si no. Pública para las pruebas del oráculo.
pub fn cabeceo_al_centro(p: i32) -> i32 {
    if (p >> 2).abs() <= 0x27_FFFF {
        (p * 3 + 1) >> 2
    } else {
        (p * 7 + 1) >> 3
    }
}

/// Si en el modo de control `m` el cuerpo gira hacia la mira: solo lo mueve `Player_UpdateAim`, que corre en
/// los modos de apuntar de tiro a tiro y automática (0 y 1, player.c:2407-2486) y en los de tiro a tiro y
/// automática sin apuntar (7 y 8, :2550-2551); en los demás el cuerpo copia la vista (:2553-2554). Pública para
/// las pruebas del oráculo.
pub fn gira_con_la_mira(m: u8) -> bool {
    matches!(
        m,
        modo::APUNTAR_TIRO | modo::APUNTAR_AUTOMATICA | modo::TIRO | modo::AUTOMATICA
    )
}

impl Jugador {
    /// Lo que vale [`Jugador::fundido`] cuando el fundido de la muerte se borra: [`PASOS_MUERTE`]
    /// con la cámara de la muerte y [`NEGRO_SIN_CAMARA`] más sin ella.
    pub fn fin_fundido(&self) -> u16 {
        fin_fundido_muerte(self.camara.is_some())
    }

    /// El fundido de la muerte tapa la pantalla de negro en este paso ([`negro_de_la_muerte`]).
    pub fn negro_muerte(&self) -> bool {
        negro_de_la_muerte(self.camara.is_some(), self.fundido)
    }

    /// Con varios jugadores, el muerto vuelve antes de [`ESPERA_REAPARECER`] si mantiene uno de los
    /// botones de `g_PadButtons & 0xF0FF` (`Player_UpdateDead` de LEVEL2P, player.c:229-231: todos
    /// menos SELECT, L3, R3 y START) una vez acabada su muerte (`BODY_ENDED`): la cámara de la muerte
    /// o, sin ella, los pasos del fundido. `c` es el comando del mando con el esquema 1
    /// ([`crate::mando::comando`], antes de los mandos cambiados), así que los botones son los de las
    /// acciones de X, triángulo, círculo, cuadrado, L2 y R2 (L3, que vuelve a centrar la mira, no
    /// cuenta). Con otro esquema, los botones de sus acciones ([`crate::mando::botones_de_acciones`]).
    /// Sin cuerpo, la cruceta y los sticks, que aquí son ejes, no cuentan. En la partida, con su
    /// cuerpo: acabada la animación del cuerpo al empezar el paso (`BODY_ENDED`), y también los
    /// botones de los ejes (±127: la cruceta, L1 y R1).
    pub fn reaparece_antes(&self, c: &Comando) -> bool {
        const BOTONES: u16 = 0xF0FF;
        let botones =
            crate::mando::botones_de_acciones(&self.mando.config(), c.acciones) & BOTONES != 0;
        if let Some(k) = &self.partida.cuerpo {
            let cruceta = [c.andar, c.lateral, c.girar, c.mirar]
                .iter()
                .any(|&v| v == 127 || v <= -127);
            return self.muerte > 1 && k.acabada_antes && (botones || cruceta);
        }
        let acabada = match &self.camara {
            Some(c) => c.acabada(),
            None => self.fundido >= PASOS_MUERTE,
        };
        self.muerte > 1 && acabada && botones
    }

    /// Un jugador nuevo de la entidad `entidad`, en `inicio`, de pie. Empieza **en el aire**
    /// (`Player_Restart` deja `onGround = 0`, `main_loop.c:238`) y con `floorY` a 0 (`Obj_InitDefaults` no
    /// lo toca): el primer paso ya le aplica la gravedad y busca el suelo.
    pub fn new(entidad: Handle, inicio: Inicio) -> Self {
        Self {
            entidad,
            cabeceo: inicio.cabeceo,
            inicio,
            previo: Comando::default(),
            vel: Vec3Fx::CERO,
            avance: Fx::CERO,
            mov: Vec3Fx::CERO,
            en_suelo: false,
            pos_segura: inicio.pos,
            pos_previa: inicio.pos,
            suelo_y: Fx::CERO,
            gravedad: true,
            agachado: false,
            altura: ALTURA,
            ojo: OJO,
            ojo_meta: OJO,
            ejes: BASE.map(EjeDigital::new),
            giro: crate::giro::Giro::new(inicio.pos, inicio.cabeceo, inicio.guinada),
            escalera: None,
            dentro: None,
            en_escalera: false,
            vuelo: false,
            sobre: false,
            padre: None,
            vida: armas::VIDA_MAX,
            vida_max: armas::VIDA_MAX,
            armas: Armas::default(),
            muerte: 0,
            modo_previo: modo::TIRO,
            cruz: [i32::from(armas::MIRA.0), i32::from(armas::MIRA.1)],
            rango_mira: RANGO_MIRA,
            mira_2p: false,
            desvio: [0; 2],
            sobre_enemigo: 0,
            sin_mira: false,
            ancla: None,
            asomo: 0,
            causa: -1,
            camara: None,
            rot_camara: [0; 3],
            pose_camara: None,
            camara_lista: None,
            fundido: 0,
            arma_caida: false,
            vibracion: None,
            aparece: false,
            truco_salto: false,
            truco_dano: false,
            centro_limites: crate::objetos::CENTRO_DE_PIE as i16,
            reaparecido: false,
            empuje: Vec3Fx::CERO,
            empuje_pasos: 0,
            sacudida: 0,
            sacudida_pasos: 0,
            temblor: 0,
            golpes: [0; 4],
            aviso: None,
            trucos: 0,
            mando: OpcionesMando::default(),
            cabeceo_fijo: false,
            dotacion: Vec::new(),
            salud_vida: None,
            montado: None,
            desmontado: false,
            partida: Default::default(),
        }
    }

    /// Resta salud (`Obj_Hurt`, [`crate::objetos::herir`]); a 0, muere. Con pasos de invulnerabilidad
    /// (`invulnFrames`, que pone el programa del arma) no hace nada y devuelve falso.
    pub fn herir(&mut self, dano: i32) -> bool {
        match crate::objetos::herir(&mut self.vida, self.armas.anim.invulnerable, dano) {
            None => false,
            Some(muere) => {
                if muere && self.muerte == 0 {
                    self.muerte = 1;
                }
                true
            }
        }
    }

    /// Tras el daño de `Player_OnDamage` (`player.c:1352-1354`): si la salud ya no es `antes`, la esfera de
    /// límites vuelve a su radio de 200 (`boundRadius = 0xC8`, que el programa del arma pudo cambiar) y
    /// `tipo` pasa a ser la causa (`lastHitBy`); sin perder salud, ninguna de las dos cambia. Devuelve si la
    /// perdió.
    pub fn perdio_vida(&mut self, antes: i32, tipo: i32) -> bool {
        if self.vida == antes {
            return false;
        }
        self.armas.radio_limites = crate::objetos::RADIO_LIMITES;
        self.causa = tipo;
        true
    }

    /// `Player_OnDamage` con una ametralladora fija (`TYPE_FIXED_GUN`, `player.c:1293-1310` y `1381-1383`):
    /// cada vez que sus piezas tocan las del arma, se suba a ella o no, el arma pasa a ser la causa
    /// (`lastHitBy`) y su pieza 1 se apaga (`parts[1].kind = PART_OFF`) hasta que el programa del arma
    /// vuelva a poner las suyas.
    pub fn toca_arma_fija(&mut self) {
        self.causa = crate::arma_fija::TIPO;
        if let Some(p) = self.armas.piezas.get_mut(1) {
            p.clase = crate::rayo::PIEZA_APAGADA;
        }
    }

    /// Las flechas del indicador de golpes y el aviso de lo cogido se apagan con el tiempo (se
    /// descuentan al dibujarlos, también subido a la ametralladora fija).
    pub fn descontar_avisos(&mut self) {
        for g in &mut self.golpes {
            *g = g.saturating_sub(1);
        }
        if let Some(a) = &mut self.aviso {
            a.pasos += 1;
            if a.pasos >= crate::recogible::PASOS_AVISO {
                self.aviso = None;
            }
        }
    }

    /// Hace temblar la cámara (`Camera_Shake`): el último temblor sustituye al que hubiera.
    pub fn sacudir(&mut self, amplitud: i16, pasos: u8) {
        self.sacudida = amplitud;
        self.sacudida_pasos = pasos;
    }

    /// El temblor de este paso, al final de él (`Camera_Update`): el ojo se mueve la amplitud, que pasa
    /// a la mitad y de signo contrario.
    pub fn temblar(&mut self) {
        self.temblor = self.amplitud();
        if self.sacudida_pasos > 0 {
            self.sacudida = -(self.sacudida >> 1);
            self.sacudida_pasos -= 1;
        }
    }

    /// La amplitud de la sacudida que se aplica en este paso: la que queda, si quedan pasos.
    pub fn amplitud(&self) -> i16 {
        if self.sacudida_pasos > 0 {
            self.sacudida
        } else {
            0
        }
    }

    /// Con el truco `t` ([`truco`]) encendido.
    pub fn truco(&self, t: u32) -> bool {
        self.trucos & t != 0
    }

    /// Las de un mapa de partida (LEVEL2P): la salud llena es 32 (`Player_Init`) y el culatazo quita 8
    /// (`Player_SelectWeapon`).
    pub fn reglas_partida(&mut self) {
        self.vida = armas::VIDA_PARTIDA;
        self.vida_max = armas::VIDA_PARTIDA;
        self.armas.culatazo = armas::DANO_CULATAZO_PARTIDA;
    }

    /// `PlayerApplyOptions` (player.c:296-380) con las opciones `o`, al empezar (`Player_Init`): el
    /// esquema y la vista del revés (que lleva el comando, [`crate::mando::comando`], y aquí cuentan para
    /// el modo de apuntar, el stick de andar que cabecea y el agacharse del esquema 5), ZOOM AIM (el
    /// margen de la mira, [`rango_mira_con`], y el zum al apuntar), FAST AIM, y sin el cabeceo fijo. La
    /// espera que pone (`optionsWait`) la quita `Player_Init` (player.c:1200), y el port no cambia de mando
    /// a mitad del nivel.
    pub fn aplicar_opciones(&mut self, o: OpcionesMando) {
        self.mando = o;
        self.cabeceo_fijo = false;
        self.rango_mira = rango_mira_con(o.zoom, self.mira_2p);
    }

    /// Pone al jugador en `pos` con la vista en `rot` (cabeceo y guiñada), como `Player_PlaceAtStart` y
    /// `Player_PickSpawnPoint` (level/spawn.c:414-428 y 482-502): no tocan ni su velocidad ni `safePos`.
    pub(crate) fn colocar(&mut self, e: &mut Entidad, pos: Vec3Fx, rot: [Angulo; 2]) {
        e.pos = pos;
        e.rot[1] = rot[1];
        self.cabeceo = rot[0];
        self.giro.colocar(rot.map(|r| r.0));
        self.giro.pos = pos;
        self.aparece = true;
    }

    /// Vuelve al punto de inicio, de pie y parado, con la salud llena.
    pub fn reaparecer(&mut self, e: &mut Entidad) {
        self.nueva_vida();
        self.colocar(
            e,
            self.inicio.pos,
            [self.inicio.cabeceo, self.inicio.guinada],
        );
        self.pos_previa = e.pos;
        // `Player_UpdateDead`: al pedir la reaparición, la vibración se para.
        self.vibrar(false, 0, 0, 0);
    }

    /// El jugador `antes` en su vida nueva de LEVEL (`InitNewLife`, level/main_loop.c:354), que borra los demás objetos
    /// y se queda con el del jugador: aquí `self` es el del mundo nuevo, del que se quedan la entidad y el inicio.
    pub fn heredar(&mut self, antes: &Self) {
        *self = Self {
            entidad: self.entidad,
            inicio: self.inicio,
            // `Player_NewLife` de LEVEL pone a 0 las bajas (main_loop.c:305); lo demás es de la partida.
            partida: std::mem::take(&mut self.partida),
            ..antes.clone()
        };
        self.nueva_vida();
        self.giro
            .colocar([self.inicio.cabeceo.0, self.inicio.guinada.0]);
        self.giro.pos = self.inicio.pos;
        self.cabeceo = self.inicio.cabeceo;
        self.pos_previa = self.inicio.pos;
        // La escalera era otro objeto, y ya no está.
        self.escalera = None;
        self.dentro = None;
        self.vibracion = None;
    }

    /// Lo que la vida nueva cambia del objeto del jugador, que es el mismo de antes: `Player_NewLife`,
    /// `Player_Restart` y `Player_Reset` (level/main_loop.c:229-321, level/player.c:1105-1140; en LEVEL2P,
    /// main_loop.c:282-365 y player.c:1679-1733) y `Camera_Init` (level/camera.c:251). **Lo que no está aquí sigue como
    /// estaba al morir, como en el original**: el empujón (`knock`, `knockFrames`), el giro (`spin`), la velocidad de los
    /// ejes del mando (`g_CtlDigital`), la espera entre disparos (`fireWait`) y lo de la granada, el desplazamiento
    /// pendiente (`move`), `safePos`, `floorY`, el asomo (`aimStrafe`), la mira y las variables del arma.
    fn nueva_vida(&mut self) {
        // `Player_NewLife` (main_loop.c:312-318): con el código de medalla, la salud guardada del nivel.
        self.vida = self.salud_vida.unwrap_or(self.vida_max);
        // `Player_Restart`: en el aire y sin caer (`vel.y`; ni `vel.x`, ni `vel.z`, ni `speed`).
        self.en_suelo = false;
        self.vel.y = Fx::CERO;
        // `Player_Reset`: las banderas, de pie (`Player_Stand`: las escalas de los ejes de andar y de lado, no su
        // velocidad), sin retroceso ni culpable y la vista recta (`inl_ResetPlayer`: `pitch`, `aimPitch`).
        self.gravedad = true;
        self.levantarse();
        self.armas.nueva_vida();
        self.causa = -1;
        self.desvio[1] = 0;
        self.sobre_enemigo = 0;
        self.sin_mira = false;
        self.ancla = None;
        self.montado = None;
        self.desmontado = false;
        self.muerte = 0;
        self.fundido = 0;
        self.arma_caida = false;
        self.reaparecido = true;
        // Lo que lo llevaba (`hParent`) lo vuelve a decir la pasada de choques.
        self.sobre = false;
        self.padre = None;
        // `Camera_Init`: el ojo en su sitio y sin temblor. El objeto cámara es el de antes: su animación sigue donde la
        // dejó la cámara de la muerte, sin volver a crearse (ni gastar el azar de su primer paso), y su giro y su pose
        // son los últimos.
        self.ojo = OJO;
        self.sacudida = 0;
        self.sacudida_pasos = 0;
        self.temblor = 0;
        if let Some(c) = self.camara.take() {
            self.rot_camara = c.rot;
            self.pose_camara = c.posada;
            self.camara_lista = Some(Box::new(c.anim));
        }
        // `Player_NewLife` de LEVEL (`g_HitBlink*`) y el aviso, que era otro objeto.
        self.golpes = [0; 4];
        self.aviso = None;
        // El modelo del arma es nuevo (`RenderObj_InitByType`): sin pose dibujada.
        self.giro.pose = (-1, -1);
        self.partida.cuerpo = None;
        self.partida.limites = None;
        if let Some(v) = &mut self.partida.visible {
            v.reiniciar();
        }
        self.aparece = true;
    }

    /// Las armas de nuevo, sin ninguna en la mano (`Player_Restart`): el arma de la dotación sacada
    /// (`Player_SelectWeapon`, con el culatazo que tenga) y, al reaparecer, la altura de su
    /// modelo; al empezar el nivel se queda la de pie (`Player_Init`). Pública para las pruebas del oráculo.
    pub fn rearmar(&mut self, esc: &Escenario, rand: &mut Rand) {
        let s = self.armas.sistema(&esc.armas, false, self.agachado);
        // `Player_Restart` (main_loop.c:248): con `CHEAT_AMMO`, cada ranura con su máximo.
        self.armas.infinita = self.truco(truco::MUNICION);
        self.armas.reiniciar(&esc.armas, &s, rand, &self.dotacion);
        let alto = self.armas.alto_nuevo.take();
        if std::mem::take(&mut self.reaparecido)
            && let Some(h) = alto
        {
            self.altura = h;
        }
    }

    /// Pide una vibración del mando (`PadSetVibration`).
    pub fn vibrar(&mut self, pequeno: bool, grande: u8, pasos: u8, bits: u8) {
        self.vibracion = Some(Vibracion {
            pequeno,
            grande,
            pasos,
            bits,
        });
    }

    /// Un paso del jugador con su comando `c` y las acciones `pulsadas` en este paso. Devuelve lo que
    /// sale de su arma.
    pub fn paso(
        &mut self,
        esc: &Escenario,
        e: &mut Entidad,
        c: &Comando,
        pulsadas: u16,
        transporte: Option<&[Vec3Fx]>,
        rand: &mut Rand,
    ) -> Option<Disparo> {
        // Los pasos que no llegan a `mover` se quedan con esta.
        self.pos_previa = e.pos;
        // Los trucos de las armas (`CHEAT_AMMO`, `CHEAT_RAPID_FIRE`).
        self.armas.infinita = self.truco(truco::MUNICION);
        self.armas.fuego_rapido = self.truco(truco::FUEGO_RAPIDO);
        if pulsadas & accion::REINICIAR != 0 {
            self.reaparecer(e);
            return None;
        }
        let lanzaba = self.lanzamiento_cuerpo(esc);
        self.descontar_avisos();
        // La cámara se crea con el nivel (`CreateCameraAndPlayer`), antes que el jugador: en su primer
        // paso, y en el primero de cada vida nueva.
        if self.camara.is_none()
            && self.camara_lista.is_none()
            && let Some(m) = &esc.camara
        {
            self.camara_lista = Some(Box::new(crate::camara::CamaraMuerte::preparar(m, rand)));
        }
        // Muerto: la cámara de la muerte y el fundido; reaparece en su inicio, con la salud y las armas
        // de partida nueva.
        if self.muerte > 0 {
            if self.muerte == 1 {
                // `Player_Die`: sale de apuntar y de la mira y, con la cámara de la muerte, el arma
                // hace su animación de muerte.
                self.armas.apuntando = false;
                self.armas.mira = false;
                self.armas.zoom_suave = false;
                // `Player_StartDeath` de LEVEL2P para el giro (level2p/player.c:298).
                if esc.partida.activa {
                    self.giro.spin = [0; 2];
                }
                if let Some(m) = &esc.camara {
                    let anim = match self.camara_lista.take() {
                        Some(a) => *a,
                        None => crate::camara::CamaraMuerte::preparar(m, rand),
                    };
                    self.camara = Some(Box::new(crate::camara::CamaraMuerte::new(
                        anim, self, e, rand,
                    )));
                    self.armas.poner_anim(&esc.armas, ANIM_MUERTE, false);
                }
            } else if self.camara.is_some() && self.armas.anim.canales[0].hasta == -1 {
                // `Player_UpdateDead`: acabada la animación del arma, deja de dibujarse.
                self.arma_caida = true;
            }
            // La cámara de la partida mira desde la cabeza del cuerpo; en el paso de `Player_StartDeath` ya había
            // actualizado, en primera persona.
            if self.muerte > 1 && self.partida.cuerpo.is_some() {
                let (guinada, amplitud) = (self.giro.rot[1] >> 16, self.amplitud());
                if let Some(v) = &mut self.partida.visible {
                    v.mirar_muerto(guinada, amplitud);
                }
            }
            // La partida: el cuerpo se anima (`PlayerBody_UpdateDead`) y se mueve (`Obj_Move`).
            if self.muerte > 1 && self.partida.cuerpo.is_some() {
                self.paso_cuerpo(esc, e, rand);
            }
            let amplitud = self.amplitud();
            let empieza = if let (Some(c), Some(m)) = (&mut self.camara, &esc.camara) {
                // La cámara actualiza antes que el jugador: en el paso de `Player_Die` ya lo había hecho, en
                // primera persona.
                if self.muerte > 1 {
                    c.paso(esc, m, amplitud, rand);
                }
                // `Player_UpdateDead`: el cuerpo sigue a la cámara.
                e.pos = c.pos;
                e.rot[1] = crate::fijo::Angulo(c.rot[1]);
                self.giro.poner([c.rot[0], c.rot[1]]);
                c.acabada() || self.muerte >= MUERTE_MAX
            } else {
                true
            };
            self.fundido = avanzar_fundido_muerte(self.fundido, empieza);
            // La animación del arma sigue (`Player_UpdateDead`).
            let s = self.armas.sistema(&esc.armas, false, self.agachado);
            self.armas.animar(&esc.armas, &s, rand);
            self.muerte = self.muerte.saturating_add(1);
            // Con varios jugadores, cada uno reaparece por su cuenta; nunca antes de acabar el fundido,
            // que con uno solo lleva a la vida nueva. En la partida, a los [`ESPERA_REAPARECER`] pasos
            // del de `Player_StartDeath` (`g_TickCount >= respawnTime`, player.c:230 y 304): el del golpe
            // que lo mata, o el siguiente si el golpe llega tras su `Player_Update`.
            let pasados = match &self.partida.cuerpo {
                Some(c) => self.muerte.saturating_sub(c.inicio),
                None => self.muerte - 1,
            };
            if pasados >= ESPERA_REAPARECER && self.fundido > self.fin_fundido() {
                self.reaparecer(e);
            }
            return None;
        }
        if !self.armas.armado(&esc.armas) {
            self.rearmar(esc, rand);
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
            self.giro.seguir([self.cabeceo.0, e.rot[1].0]);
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
            zoom: self.mando.zoom,
        };
        let s = self
            .armas
            .sistema(&esc.armas, mandos.disparar, self.agachado);
        // `PL_ANIM_NO_AIM`, con la animación del arma y la espera de antes de este paso.
        self.sin_mira = self.armas.anim.programa(0).is_some_and(|n| {
            matches!(n, 0x2 | 0x9 | 0xA | 0xD | 0x10) || (n == 8 && self.armas.espera > 0)
        });
        // En el suelo, `ST_BUMPED` si el arma lo pide en su variable 3.
        if self.en_suelo && self.armas.anim.var(VAR_CHOQUE, &s) & 2 != 0 {
            self.armas.anim.estado |= crate::anim::st::CHOCO;
        }
        // El modo de control se elige antes del cambio de arma (`Player_Update`): con el arma de antes y
        // apuntando o no según este paso; `Player_Control` usa ese (`ctlMode`).
        let modo = self.modo_con(esc, self.en_suelo && mandos.apuntar);
        // La escalera actualiza antes que el jugador: le deja su tope si está a su alcance.
        let escalera = self
            .escalera
            .and_then(|k| esc.escaleras.get(usize::from(k)))
            .is_some_and(|l| alcanza(l, e.pos));
        // El transporte (level2p/player.c:1134-1137): cambia de sitio aquí, antes de leer los ejes y de moverse, y sale
        // andando de allí con la velocidad que llevaba. Ni `safePos` ni `prevPos` lo siguen hasta `Obj_Move`.
        if let Some(otros) = transporte {
            let (pos, rot) = crate::partida::punto_salida(esc, e.pos, otros, rand)
                .unwrap_or((self.inicio.pos, [self.inicio.cabeceo, self.inicio.guinada]));
            self.colocar(e, pos, rot);
        }
        let enfundaba = self.armas.cambiando;
        self.armas
            .antes(&esc.armas, &mandos, self.en_suelo, &s, rand);
        // `PL_HOLSTERING`: solo en el paso en que empieza (`Player_HolsterWeapon`).
        let enfunda = self.armas.cambiando && !enfundaba;
        self.alto_del_arma(esc);
        self.actualizar(esc, c, pulsadas);
        if escalera && self.agachado {
            self.levantarse();
        }
        self.controlar(e, c, pulsadas, escalera, modo);
        if !escalera && self.ancla.is_none() {
            self.gravedad = true;
        }
        let en_marcha = self.avance != Fx::CERO || self.vel.x != Fx::CERO;
        self.empujon();
        let s = self
            .armas
            .sistema(&esc.armas, mandos.disparar, self.agachado);
        self.armas.despues(&esc.armas, en_marcha, &s, rand);
        self.alto_del_arma(esc);
        self.gesto_del_cuerpo(e, escalera, enfunda);
        if escalera {
            self.en_escalera = true;
        } else if self.en_escalera {
            self.vel.y = Fx::CERO;
            self.en_escalera = false;
        }
        let _ = self.mover(esc, e);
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
        let disparo = self.armas.usar(&esc.armas, &s);
        let lanza = self.lanzamiento_cuerpo(esc);
        let carga = self.armas.carga;
        if let Some(v) = &mut self.partida.visible {
            v.lanzar(lanzaba, lanza, carga);
        }
        disparo
    }

    /// Lo que hace con la granada, para los brazos del cuerpo.
    fn lanzamiento_cuerpo(&self, esc: &Escenario) -> crate::cuerpo::Lanzamiento {
        let armado = self.armas.armado(&esc.armas);
        crate::cuerpo::Lanzamiento {
            arma: self
                .armas
                .arma(&esc.armas)
                .filter(|_| armado)
                .map(|d| d.tipo),
            mantiene: self.armas.mantenido,
            lanza: self.armas.lanzamiento > 0,
        }
    }

    /// Lo que mira `PlayerBody_Update` (player.c:1324, tras los mandos y antes de `Obj_Move`), que se anima cuando ya
    /// se sabe lo que gira ([`crate::Mundo::paso`]).
    fn gesto_del_cuerpo(&mut self, e: &Entidad, escalera: bool, enfunda: bool) {
        // `Player_SetStanding` y `Player_SetCrouching` (player.c:115-129): con los máximos de los ejes de lado, de
        // andar y de guiñada.
        let factores = [LATERAL, ANDAR, GUINADA]
            .map(|k| 0x1000_0000 / self.ejes[k].max.saturating_add(1).max(1));
        let Some(v) = &mut self.partida.visible else {
            return;
        };
        v.gesto = Some(crate::cuerpo::Gesto {
            pos: e.pos,
            previa: v.pos_previa,
            escalera,
            en_suelo: self.en_suelo,
            vel_y: self.vel.y.0,
            herido: self.partida.herido,
            enfunda,
            agachado: self.agachado,
            factores,
        });
        v.pos_previa = e.pos;
    }

    /// Salto, agacharse y la altura del ojo (`Player_Update`, 0x8007A6B0).
    fn actualizar(&mut self, esc: &Escenario, c: &Comando, pulsadas: u16) {
        if !self.armas.apuntando
            && self.en_suelo
            && pulsadas & accion::SALTAR != 0
            && !self.agachado
        {
            self.en_suelo = false;
            self.vel.y = Fx(if self.truco_salto { SALTO_TRUCO } else { SALTO });
            // Con el potenciador del aire (LEVEL2P), a la cuarta parte y suena.
            if self.partida.tiene(crate::partida::Poder::Aire) {
                self.vel.y = Fx(self.vel.y.0 >> 2);
                self.partida.salto_aire = true;
            }
        }
        // CTL_CROUCH alterna: al agacharse solo cambia la meta del ojo; al llegar, Player_Crouch. En el
        // esquema 5 no con R2 (`g_CtlActExcl`). No se levanta con `OBJ2_CROUCHED`, que le pone el
        // programa de su arma cuando el guion se lo pide (los pasajes bajos; player.c:678).
        if pulsadas & accion::AGACHARSE != 0
            && !crate::mando::agacharse_anulado(&self.mando.config(), c)
        {
            if self.agachado {
                if self.armas.anim.flags2 & crate::enemigo::obj2::AGACHADO == 0 {
                    self.levantarse();
                }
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
                && (self.avance != Fx::CERO || self.vel.x != Fx::CERO || self.giro.spin[1] != 0)
            {
                self.ojo - self.ojo_meta
            } else {
                self.ojo_meta - self.ojo
            };
            self.ojo += d;
            if self.ojo == self.ojo_meta && self.agachado {
                self.agacharse(esc.altura_agachado);
            }
        } else if self.agachado && !self.sobre {
            self.altura = esc.altura_agachado;
            self.centro_limites = 0;
        }
    }

    /// Al sacar un arma (`Player_SelectWeapon`), la altura de su modelo (`InitRenderObject`), o la de agachado
    /// si lo está (aunque esté encima de un objeto). Pública para las pruebas del oráculo.
    pub fn alto_del_arma(&mut self, esc: &Escenario) {
        if let Some(h) = self.armas.alto_nuevo.take() {
            self.altura = if self.agachado {
                esc.altura_agachado
            } else {
                h
            };
        }
    }

    /// `Player_Crouch` (0x800798AC): altura de agachado (si no está encima de un objeto) y ejes de
    /// andar y de lado a la cuarta parte. `altura` es la de agachado del escenario.
    pub fn agacharse(&mut self, altura: i32) {
        self.agachado = true;
        self.cabeceo_fijo = false;
        if !self.sobre {
            self.altura = altura;
            self.centro_limites = 0;
        }
        for k in [ANDAR, LATERAL] {
            self.ejes[k].max = BASE[k] >> 2;
        }
    }

    /// `Player_Stand` (0x80079718): de pie al momento, sin mirar si cabe (como el original; quien la
    /// llama al pulsar agacharse mira antes `OBJ2_CROUCHED`): la altura
    /// de pie (`standHeight`), el centro de la esfera de límites a −100 (`boundLocal.vy`), los ejes de andar
    /// y de lado a su escala y el ojo a −240.
    pub fn levantarse(&mut self) {
        self.agachado = false;
        self.cabeceo_fijo = false;
        self.altura = ALTURA;
        self.centro_limites = crate::objetos::CENTRO_DE_PIE as i16;
        for k in [ANDAR, LATERAL] {
            self.ejes[k].max = BASE[k];
        }
        self.ojo_meta = OJO;
    }

    /// Guiñada y cabeceo con los ejes (`girar`, `mirar`) más el ratón (`guinada`, `cabeceo`).
    /// Pública para las pruebas del oráculo.
    pub fn girar(&mut self, e: &mut Entidad, c: &Comando, guinada: i32, cabeceo: i32) {
        e.rot[1] = e.rot[1].envuelto(guinada.wrapping_add(c.guinada));
        // `PlayerPitch`: el eje del original es negativo hacia arriba y resta su mitad.
        let mut p = self.cabeceo.0;
        if cabeceo != 0 {
            p = p.saturating_sub(-cabeceo >> 1);
        }
        p = p.saturating_add(c.cabeceo);
        self.cabeceo = Angulo(p.clamp(-CABECEO_MAX, CABECEO_MAX));
    }

    /// Los ejes del mando (`Player_Control`, 0x8007F300, con el cabeceo de los modos de apuntar 1 y 2).
    /// En la escalera, andar sube o baja; si no se mueve por ella, se vuelve a leer el eje (y avanza
    /// otra vez su aceleración, como en el original) para andar.
    /// Apuntando, los pies se quedan en `aimAnchor`, sin gravedad ni suelo, y el eje de lado solo deja
    /// asomarse (al doble, suavizado); al dejar de apuntar vuelven al ancla.
    fn controlar(&mut self, e: &mut Entidad, c: &Comando, pulsadas: u16, escalera: bool, m: u8) {
        if self.armas.apuntando {
            let a = *self.ancla.get_or_insert(e.pos);
            self.gravedad = false;
            self.avance = Fx::CERO;
            let v = self.ejes[LATERAL].leer(c.lateral, ACEL_ANDAR);
            self.mov.x += a.x - e.pos.x;
            e.pos.y = a.y;
            self.mov.y = Fx::CERO;
            self.mov.z += a.z - e.pos.z;
            self.asomo = (v * 2 + self.asomo * 3) >> 2;
            self.vel.x = Fx(self.asomo);
        } else {
            if let Some(a) = self.ancla.take() {
                e.pos = a;
                self.asomo = 0;
                self.gravedad = true;
            }
            // Con el potenciador lento (LEVEL2P), más despacio (el eje del original es negativo
            // hacia delante).
            if !(escalera && self.trepar(e, c)) {
                let v = self.ejes[ANDAR].leer(c.andar, ACEL_ANDAR);
                self.avance = Fx(-self.partida.lento(-v));
            }
            let v = self
                .partida
                .lento(self.ejes[LATERAL].leer(c.lateral, ACEL_ANDAR));
            // En LEVEL2P, de lado en la escalera sube un poco más (level2p/player.c:3122-3123; no está en
            // level/player.c:2388-2389).
            if self.mira_2p && escalera && v != 0 {
                self.vel.y += Fx(0x1000);
            }
            self.vel.x = Fx(v);
        }
        // Con el potenciador de parado (LEVEL2P), quieto.
        if self.partida.tiene(crate::partida::Poder::Parado) {
            self.vel.x = Fx::CERO;
            self.avance = Fx::CERO;
        }
        // Manteniendo `CTL_FREE_AIM` el original no lee la guiñada ni el cabeceo con la mira móvil
        // (`Player_CenterCrosshair` en vez de `PlayerAxis(AXIS_YAW)` y `PlayerAxisWith`, player.c:2420-2421).
        // En los demás modos lee la guiñada y el cabeceo según el modo de apuntar (player.c:2514-2547): con
        // el 1, manteniéndolo, `PlayerPitchCenter` en vez de `PlayerAxisWithFlag`; con el 2 (el del esquema
        // 5), pulsarlo fija o suelta el cabeceo (`PL_PITCH_LOCK`) y, suelto, lee el cabeceo apuntando
        // (`PlayerAxisWith`) y si no lo devuelve al centro. Lo que no se lee se queda con el valor y la
        // velocidad de antes. El modo 0 no lo carga ningún esquema (`CtlSetAimMode` solo con 1 y 2).
        let cfg = self.mando.config();
        let libre = c.tiene(accion::APUNTAR_LIBRE);
        let movil = m < modo::APUNTAR_PRECISION;
        let (leer_cabeceo, centrar) = if movil {
            (!libre, false)
        } else if cfg.modo_apuntar == 2 {
            if pulsadas & accion::APUNTAR_LIBRE != 0 {
                self.cabeceo_fijo = !self.cabeceo_fijo;
            }
            let suelto = !self.cabeceo_fijo;
            (
                suelto && self.armas.apuntando,
                suelto && !self.armas.apuntando,
            )
        } else {
            (!libre, libre)
        };
        let g = if libre && movil {
            0
        } else {
            self.ejes[GUINADA].leer(c.girar, ACEL_GIRO)
        };
        let mut p = if leer_cabeceo {
            self.ejes[CABECEO].leer(c.mirar, ACEL_GIRO)
        } else {
            0
        };
        // Sin cabeceo, el stick de andar también sube y baja la mira o la vista: con la mira móvil
        // siempre (`PlayerAxisWith`) y en los demás modos solo apuntando (`PlayerAxisWithFlag`). Es
        // `CtlAxisValueWith(pad, 0, 2, 1)`, el stick de andar leído con la configuración del cabeceo,
        // que no lleva botón (`CtlLoadScheme`): con o sin triángulo. La cruceta no: solo el stick, que
        // en el comando es lo de en medio (±127 son botones, [`crate::mando::STICK_MAX`]), leído como
        // los demás sticks.
        if p == 0
            && leer_cabeceo
            && cabeceo_con_andar(m, self.armas.apuntando)
            && c.andar != 0
            && c.andar.unsigned_abs() < 127
        {
            p = self.cabeceo_del_andar(c.andar);
        }
        let (g, p) = if m < modo::APUNTAR_PRECISION {
            self.mira_movil(m, c, g, p)
        } else {
            self.mira_fija(m, g, p, centrar)
        };
        let antes = [self.cabeceo.0, e.rot[1].0];
        self.girar(e, c, g, p);
        // Con la mira móvil en su borde, el cuerpo gira a la vez que la vista (`obj->rot.y += v`, player.c:2440, y
        // `obj->rot.x`, :2467-2477, con su tope). En los demás modos lo alcanza después
        // ([`crate::Mundo::apuntar_jugadores`]).
        if m < modo::APUNTAR_PRECISION {
            self.giro.sumar([
                self.cabeceo.0.wrapping_sub(antes[0]),
                e.rot[1].0.wrapping_sub(antes[1]),
            ]);
        }
        self.modo_previo = m;
    }

    /// El modo de control que toca (`Player_GetCtlMode`).
    pub fn modo(&self, esc: &Escenario) -> u8 {
        self.modo_con(esc, self.armas.apuntando)
    }

    /// [`Jugador::modo`] apuntando o no (`PL_AIMING`).
    fn modo_con(&self, esc: &Escenario, apuntando: bool) -> u8 {
        use armas::tipo::*;
        let t = self.armas.arma(&esc.armas).map(|d| d.tipo);
        match (apuntando, t) {
            (true, Some(PISTOLA | ESCOPETA | COLT | SILENCIADA | GARAND)) => modo::APUNTAR_TIRO,
            (true, Some(SUBFUSIL | THOMPSON | BAR)) => modo::APUNTAR_AUTOMATICA,
            (true, Some(FRANCOTIRADOR)) => modo::APUNTAR_PRECISION,
            (true, Some(BAZOOKA)) => modo::APUNTAR_COHETE,
            (true, Some(GRANADA | SALUDO | GRANADA_ALEMANA)) => modo::APUNTAR_LANZAR,
            (false, Some(SUBFUSIL | THOMPSON | BAR)) => modo::AUTOMATICA,
            (false, Some(BAZOOKA | GRANADA | SALUDO | GRANADA_ALEMANA)) => modo::PESADA,
            _ => modo::TIRO,
        }
    }

    /// El freno del giro con un enemigo bajo la mira: a la mitad, o a la cuarta parte si está lejos.
    fn frenar(&self, v: i32) -> i32 {
        if self.sobre_enemigo & bajo_mira::ENEMIGO == 0 {
            v
        } else if self.sobre_enemigo & bajo_mira::LEJOS != 0 {
            v >> 2
        } else {
            v >> 1
        }
    }

    /// `PlayerScaleAim` (player.c:2307-2320): el giro con la mira móvil a 3/8 sin FAST AIM
    /// (`PL_SLOW_AIM`, como de serie) y a 9/16 con ella, y el freno. Pública para las pruebas del oráculo.
    pub fn escala_movil(&self, v: i32) -> i32 {
        self.frenar(if self.mando.rapida {
            (v >> 1) + (v >> 4)
        } else {
            (v >> 1) - (v >> 3)
        })
    }

    /// `PlayerScale`: con la mira telescópica, a la octava parte; con la mira móvil, `PlayerScaleAim`;
    /// si no, el freno.
    pub fn escala(&self, m: u8, v: i32) -> i32 {
        if self.armas.mira {
            v >> 3
        } else if m < modo::APUNTAR_PRECISION {
            self.escala_movil(v)
        } else {
            self.frenar(v)
        }
    }

    /// Lo que su mira está más arriba que la de LEVEL: [`SUBIDA_MIRA_2P`] en la partida a dos, 0 si no.
    pub fn subida_mira(&self) -> i32 {
        if self.mira_2p { SUBIDA_MIRA_2P } else { 0 }
    }

    /// Las líneas de la mira por cada `max` de `aimPitch`: 120 en LEVEL, 60 en LEVEL2P.
    fn escala_mira(&self) -> i32 {
        if self.mira_2p { 60 } else { 120 }
    }

    /// `Player_CenterCrosshair`: el desvío de la mira a 3/4 y la mira hacia el centro, sin salir de su
    /// margen. Pública para las pruebas del oráculo.
    pub fn centrar_mira(&mut self) {
        let max = [self.ejes[GUINADA].max, self.ejes[CABECEO].max].map(|x| x.max(1));
        let [rx, ry] = self.rango_mira;
        let (cy, ey) = (
            armas::MIRA.1 as i32 - self.subida_mira(),
            self.escala_mira(),
        );
        self.desvio[0] = (self.desvio[0] * 3) >> 2;
        let t = i32::from(((self.desvio[0] << 8) / max[0]) as i16);
        self.cruz[0] = if t.abs() <= rx {
            t + 0x100
        } else if self.desvio[0] > 0 {
            rx + 0x100
        } else {
            0x100 - rx
        };
        self.desvio[1] = (self.desvio[1] * 3) >> 2;
        let u = i32::from((self.desvio[1] * ey / max[1]) as i16);
        self.cruz[1] = if u.abs() <= ry {
            u + cy
        } else if self.desvio[1] > 0 {
            ry + cy
        } else {
            cy - ry
        };
    }

    /// Modos 0 y 1: los ejes mueven la mira por la pantalla, y la vista solo gira cuando la mira llega
    /// a su borde. Con `CTL_FREE_AIM` la mira vuelve al centro (`Player_CenterCrosshair`). Devuelve el
    /// giro y el cabeceo que pasan a la vista.
    fn mira_movil(&mut self, m: u8, c: &Comando, g: i32, p: i32) -> (i32, i32) {
        if m != self.modo_previo {
            self.desvio = [0; 2];
            self.sobre_enemigo = 0;
        }
        let max = [self.ejes[GUINADA].max, self.ejes[CABECEO].max].map(|x| x.max(1));
        let [rx, ry] = self.rango_mira;
        // El centro y la escala verticales: 0x83 y 120 en LEVEL, 0x47 y 60 en LEVEL2P.
        let (cy, ey) = (
            armas::MIRA.1 as i32 - self.subida_mira(),
            self.escala_mira(),
        );
        if c.tiene(accion::APUNTAR_LIBRE) {
            self.centrar_mira();
            return (0, 0);
        }
        let mut giro = 0;
        let v = self.escala_movil(g);
        self.desvio[0] += v >> 3;
        let q = (self.desvio[0] << 8) / max[0];
        if i32::from(q as i16).abs() <= rx {
            self.cruz[0] = q + 0x100;
        } else {
            if self.desvio[0] > 0 {
                self.cruz[0] = rx + 0x100;
                self.desvio[0] = rx * max[0] / 256;
            } else {
                self.cruz[0] = 0x100 - rx;
                self.desvio[0] = -(rx * max[0]) / 256;
            }
            giro = v;
        }
        // El eje del original es negativo hacia arriba.
        let mut cabeceo = 0;
        let v = self.escala_movil(-p);
        self.desvio[1] += v >> 3;
        let q = self.desvio[1] * ey / max[1];
        if i32::from(q as i16).abs() <= ry {
            self.cruz[1] = q + cy;
        } else {
            if self.desvio[1] > 0 {
                self.cruz[1] = ry + cy;
                self.desvio[1] = ry * max[1] / ey;
            } else {
                self.cruz[1] = cy - ry;
                self.desvio[1] = -(ry * max[1]) / ey;
            }
            cabeceo = -v;
        }
        (giro, cabeceo)
    }

    /// Los demás modos: los ejes giran la vista, rebajados (`PlayerScale`); la mira, en su sitio. Con
    /// `CTL_FREE_AIM` el cabeceo vuelve poco a poco al centro (`PlayerPitchCenter`).
    fn mira_fija(&mut self, m: u8, g: i32, p: i32, centrar: bool) -> (i32, i32) {
        if m != self.modo_previo {
            self.desvio = [0; 2];
            self.sobre_enemigo = 0;
            let (x, y) = if m == modo::APUNTAR_COHETE {
                armas::MIRA_COHETE
            } else {
                armas::MIRA
            };
            self.cruz = [i32::from(x), i32::from(y) - self.subida_mira()];
        }
        let g = self.escala(m, g);
        if centrar {
            self.cabeceo = Angulo(cabeceo_al_centro(self.cabeceo.0));
            return (g, 0);
        }
        (g, -self.escala(m, -p))
    }

    /// Subir o bajar por la escalera (`Player_ClimbLadder`, 0x8007F1E0): sin gravedad ni avance, adelante
    /// sube a la mitad de la velocidad de andar y atrás baja hasta el suelo. Devuelve si se mueve.
    fn trepar(&mut self, e: &Entidad, c: &Comando) -> bool {
        self.vel.y = Fx::CERO;
        self.avance = Fx::CERO;
        self.gravedad = false;
        // El eje del original es negativo hacia delante.
        let v = -self.ejes[ANDAR].leer(c.andar, ACEL_ANDAR) >> 1;
        let v = self.partida.lento(v);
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

    /// De dónde venía el golpe fuerte respecto al cuerpo (`PlayerBody_StartDeath`, player.c): el punto del golpe
    /// (`golpe_desde`) menos la altura del pecho (`altura` y 0x96 por encima de los pies), girado con
    /// `RotMatrixY(-rot.y >> 16)`. `[1] > 0` (por debajo del pecho) lo derriba; si no, sale lanzado. Pública para las
    /// pruebas del oráculo.
    pub fn golpe_relativo(&self, e: &Entidad) -> [i32; 3] {
        let d = self.partida.golpe_desde;
        let v = [
            e.pos.x.0.wrapping_sub(d.x.0) >> 16,
            e.pos
                .y
                .0
                .wrapping_sub(d.y.0)
                .wrapping_sub(self.altura << 16)
                .wrapping_sub(0x96_0000)
                >> 16,
            e.pos.z.0.wrapping_sub(d.z.0) >> 16,
        ]
        .map(|c| i32::from(c as i16));
        // `RotMatrixY(-rot.y >> 16)`.
        let m = crate::gte::rot_yxz([0, self.giro.rot[1].wrapping_neg() >> 16, 0]);
        std::array::from_fn(|f| {
            ((0..3)
                .map(|k| i64::from(m[f][k]) * i64::from(v[k]))
                .sum::<i64>()
                >> 12) as i32
        })
    }

    /// `PlayerBody_StartDeath` de LEVEL2P (player.c:521), el cuerpo del jugador `jugador` que acaba de
    /// morir: tras un golpe fuerte (`PL_HURT_HARD`), con lo que venía (`hitFrom`) en sus ejes, derribado si
    /// venía de más de 150 por encima de la cabeza y si no lanzado lejos de él con un impulso que crece
    /// cuanto más cerca (un cuarto de alto con el potenciador del aire, que suena); si no, una de las
    /// tres muertes de pie al azar (`rand() & 0x1F`). Quieto y con gravedad. Se mueve en
    /// [`Jugador::mover_cuerpo`]. Pública para las pruebas del oráculo.
    pub fn empezar_cuerpo(
        &mut self,
        esc: &Escenario,
        e: &Entidad,
        jugador: usize,
        rand: &mut Rand,
    ) {
        use crate::partida::banim;
        let Some(anims) = esc.partida.cuerpos.get(jugador).filter(|a| !a.is_empty()) else {
            return;
        };
        self.vel = Vec3Fx::CERO;
        self.avance = Fx::CERO;
        self.gravedad = true;
        let anim = if self.partida.herida_fuerte {
            let out = self.golpe_relativo(e);
            let delante = out[2] > 0;
            if out[1] > 0 {
                if delante {
                    banim::DERRIBADO_DELANTE
                } else {
                    banim::DERRIBADO_ATRAS
                }
            } else {
                self.en_suelo = false;
                let d = 1000 - distancia_v(out).min(1000);
                self.vel.x = Fx(d.wrapping_mul(out[0]) << 3);
                self.avance = Fx(d.wrapping_mul(out[2]) << 3);
                self.vel.y = Fx(d.wrapping_mul(out[1]) << 3);
                if self.partida.tiene(crate::partida::Poder::Aire) {
                    self.partida.sonidos_cuerpo.push((
                        crate::partida::snd0::AIRE,
                        0x2_0000,
                        0x1999,
                    ));
                    self.vel.y = Fx(self.vel.y.0 >> 2);
                }
                if delante {
                    banim::LANZADO_DELANTE
                } else {
                    banim::LANZADO_ATRAS
                }
            }
        } else {
            match rand.rand() & 0x1F {
                0..=9 | 30 => banim::MUERE_1,
                10..=19 | 31 => banim::MUERE_2,
                _ => banim::MUERE_3,
            }
        };
        let mut c = crate::partida::Cuerpo {
            jugador: jugador as u8,
            inicio: self.muerte,
            ..Default::default()
        };
        // `PlayerBody_SetAnim` con otra animación y `PlayerBody_Advance` desde su primer fotograma.
        if let Some(a) = anims.get(usize::from(anim)) {
            c.anim = anim;
            c.banderas = a.banderas;
            c.rapidez = a.rapidez;
            c.ultimo = a.ultimo;
        }
        self.partida.cuerpo = Some(c);
        // `PL_DEATH_FADE_OUT` (player.c:529): su arma ya no se dibuja (`Player_Draw`, :1561).
        self.arma_caida = true;
        if let Some(v) = &mut self.partida.visible {
            v.gesto = None;
            v.seguir(&c);
            v.pos_previa = e.pos;
        }
    }

    /// Si choca con los demás en la pasada de choques (`Obj_CollideAll`): el que vuela no, y muerto
    /// tampoco (`Player_Die` le pone `OBJ2_NO_TOUCH`) desde el paso en que lo procesa (`muerte` 2): con la
    /// cámara de la muerte, choca ella. En los mapas de partida el muerto sí toca, sin que `Player_OnTouch` lo
    /// separe: de los jugadores entre sí se encarga [`crate::Mundo::choques_partida`].
    /// Pública para las pruebas del oráculo.
    pub fn choca(&self) -> bool {
        !self.vuelo && self.muerte <= 1 && self.camara.is_none()
    }

    /// El cabeceo que da el stick de andar `andar` cuando se lee como cabeceo (`CtlAxisValueWith(pad, 0, 2, 1)`: el
    /// stick de andar con la configuración del cabeceo, del revés con la vista invertida). Solo con los esquemas
    /// que lo encienden (`g_CtlAxesOn`: no el 0 ni el 5); si no, 0. Pública para las pruebas del oráculo.
    pub fn cabeceo_del_andar(&self, andar: i8) -> i32 {
        if !self.mando.config().ejes_con {
            return 0;
        }
        let v = self.ejes[CABECEO].stick(andar);
        if self.mando.invertir { -v } else { v }
    }

    /// El empujón del último golpe en cada paso (`Player_Update`, player.c:1286-1301), tras los mandos:
    /// mientras le quedan pasos (`knockFrames`), el movimiento pierde un cuarto de la velocidad y gana el
    /// empujón (`knock`); agachado, se acaba. Pública para las pruebas del oráculo.
    pub fn empujon(&mut self) {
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
    }

    /// El movimiento del cuerpo (`Obj_Move`): si choca con una pared (`ST_HIT_WALL`). Pública para las
    /// pruebas del oráculo.
    pub fn mover_cuerpo(&mut self, esc: &Escenario, e: &mut Entidad) {
        let pared = self.mover(esc, e);
        if let Some(c) = &mut self.partida.cuerpo {
            c.pared = pared;
        }
    }

    /// `PlayerBody_UpdateDead` de LEVEL2P (player.c:604) y el movimiento del cuerpo: al tocar el suelo,
    /// el lanzado (o el que chocó con una pared) pasa a derribado, y las muertes de pie suenan al llegar
    /// al fotograma en que el cuerpo cae; el lanzado que choca con una pared pasa a la animación de pared.
    /// Cada golpe suena con una de dos muestras al azar (`inl_Rand(2)`). Luego avanza la animación: con
    /// otra, desde su primer fotograma; pasado el último, se queda en él (`BODY_ENDED`) o vuelve a
    /// empezar. Con la misma, el cuerpo se mueve además lo que la raíz de los fotogramas por los que
    /// pasa (player.c:676-695). Pública para las pruebas del oráculo.
    pub fn paso_cuerpo(&mut self, esc: &Escenario, e: &mut Entidad, rand: &mut Rand) {
        use crate::partida::{banim, cuerpo_bit};
        let Some(mut c) = self.partida.cuerpo else {
            return;
        };
        let Some(anims) = esc.partida.cuerpos.get(usize::from(c.jugador)) else {
            return;
        };
        let def = |k: u8| anims.get(usize::from(k)).cloned().unwrap_or_default();
        c.acabada_antes = c.banderas & cuerpo_bit::ACABADA != 0;
        let k = c.anim;
        let mut golpe = 0;
        if self.en_suelo {
            match k {
                banim::LANZADO_DELANTE
                | banim::LANZADO_ATRAS_PARED
                | banim::LANZADO_ATRAS_PARED_FIN => {
                    golpe = 0x2_0000;
                    c.anim = banim::DERRIBADO_DELANTE;
                    self.vel.x = Fx::CERO;
                    self.avance = Fx::CERO;
                }
                banim::LANZADO_ATRAS
                | banim::LANZADO_DELANTE_PARED
                | banim::LANZADO_DELANTE_PARED_FIN => {
                    golpe = 0x2_0000;
                    c.anim = banim::DERRIBADO_ATRAS;
                    self.vel.x = Fx::CERO;
                    self.avance = Fx::CERO;
                }
                banim::MUERE_1 if !c.sono && c.visto >= 0x31 => golpe = 0x1_0000,
                banim::MUERE_2 if !c.sono && c.visto >= 0x3C => golpe = 0x1_0000,
                banim::MUERE_3 if !c.sono && c.visto >= 0x17 => golpe = 0x1_0000,
                _ => {}
            }
        } else if c.pared && (k == banim::LANZADO_ATRAS || k == banim::LANZADO_DELANTE) {
            c.anim = if k == banim::LANZADO_DELANTE {
                banim::LANZADO_DELANTE_PARED
            } else {
                banim::LANZADO_ATRAS_PARED
            };
            golpe = 0x2_0000;
            self.vel.x = Fx::CERO;
            self.avance = Fx::CERO;
        } else if c.banderas & cuerpo_bit::ACABADA != 0 {
            // `sel->anim`, la animación de pose de la que tiene.
            match def(k).pose {
                0x28 => c.anim = banim::LANZADO_DELANTE_PARED_FIN,
                0x27 => c.anim = banim::LANZADO_ATRAS_PARED_FIN,
                _ => {}
            }
        }
        if golpe > 0 {
            let n = muestra_caida(rand);
            self.partida.sonidos_cuerpo.push((n, golpe, 0x3333));
            c.sono = true;
        }
        // `PlayerBody_SetAnim` y `PlayerBody_Advance`.
        let nueva = c.anim != k;
        if nueva {
            let a = def(c.anim);
            c.banderas = a.banderas;
            c.rapidez = a.rapidez;
        } else if c.banderas & cuerpo_bit::ACABADA != 0 {
            c.rapidez = 0;
        } else {
            c.rapidez = def(k).rapidez;
        }
        let antes = c.visto;
        c.cuadro = c.cuadro.wrapping_add(c.rapidez);
        let f = i32::from((c.cuadro >> 16) as i16);
        if f < c.ultimo && !nueva {
            c.visto = c.visto.max(f);
        } else if nueva {
            if c.banderas & cuerpo_bit::SIN_REINICIO == 0 {
                c.cuadro = 0;
                c.visto = 0;
            }
            c.ultimo = def(c.anim).ultimo;
        } else {
            c.banderas &= !cuerpo_bit::BLOQUEADA;
            if c.banderas & cuerpo_bit::QUEDA != 0 {
                c.cuadro = c.ultimo << 16;
                c.visto = c.ultimo;
                c.rapidez = 0;
                c.banderas |= cuerpo_bit::ACABADA;
            } else {
                c.cuadro = c.cuadro.wrapping_sub(c.visto << 16);
                c.visto = (c.cuadro >> 16).min(c.ultimo);
            }
        }
        // Con la misma animación, la raíz de cada fotograma por el que pasa se suma al movimiento
        // (`obj->move += root << 11`), dando la vuelta al último si volvió a empezar.
        if !nueva {
            let raices = def(k).raices;
            let mut sumar = |f: i32| {
                let r = usize::try_from(f)
                    .ok()
                    .and_then(|i| raices.get(i))
                    .copied()
                    .unwrap_or_default();
                self.mov.x += Fx(i32::from(r[0]) << 11);
                self.mov.y += Fx(i32::from(r[1]) << 11);
                self.mov.z += Fx(i32::from(r[2]) << 11);
            };
            let mut frame = antes;
            while c.visto < frame {
                frame += 1;
                if frame > c.ultimo {
                    frame = 0;
                }
                sumar(frame);
            }
            while frame < c.visto {
                frame += 1;
                sumar(frame);
            }
        }
        self.partida.cuerpo = Some(c);
        if let Some(v) = &mut self.partida.visible {
            v.seguir(&c);
            v.cuadro_marca = c.visto;
            v.marca = e.pos;
            v.pos_previa = e.pos;
        }
        self.mover_cuerpo(esc, e);
    }

    /// Un paso de movimiento (`Obj_Move`, 0x8006C83C, la parte del jugador): gravedad, velocidad girada
    /// al mundo, paredes y suelo. `Player_OnCollide` para al jugador al aterrizar.
    fn mover(&mut self, esc: &Escenario, e: &mut Entidad) -> bool {
        // `Obj_SavePrevPos`.
        self.pos_previa = e.pos;
        let antes_en_suelo = self.en_suelo;
        self.vel.z = self.avance;
        // El empujón del potenciador (LEVEL2P), en el mundo.
        match self.partida.empuje {
            2 => self.mov.x += Fx(crate::partida::EMPUJE),
            3 => self.mov.x -= Fx(crate::partida::EMPUJE),
            4 => self.mov.z += Fx(crate::partida::EMPUJE),
            5 => self.mov.z -= Fx(crate::partida::EMPUJE),
            _ => {}
        }
        if !self.en_suelo && self.gravedad {
            // El truco del salto o el potenciador del aire (LEVEL2P): cae despacio.
            let aire = self.truco_salto || self.partida.tiene(crate::partida::Poder::Aire);
            self.vel.y = Fx(if aire {
                (self.vel.y.0 + GRAVEDAD_TRUCO).min(CAIDA_MAX_TRUCO)
            } else {
                (self.vel.y.0 + GRAVEDAD).min(CAIDA_MAX)
            });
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

        // Suelo: encima de un objeto o apuntando (`OBJ2_NO_FLOOR`) no se busca; sin suelo debajo,
        // vuelve atrás (un borde o fuera del mapa).
        // `ST_HIT_WALL`: atravesaba una pared (`res == 2`) o se ha deslizado por alguna; también el
        // borde sin suelo, abajo.
        let mut pared = r.planos > 0 || r.choque == Choque::Fuera;
        if self.sobre || self.ancla.is_some() {
            self.mov = Vec3Fx::CERO;
            self.pos_segura = e.pos;
            return pared;
        }
        match suelo(esc, e.pos) {
            None => {
                e.pos = self.pos_segura;
                if !antes_en_suelo {
                    e.pos.y = self.suelo_y;
                }
                self.en_suelo = true;
                pared = true;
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
                    // Aterriza (y Player_OnCollide lo para del todo, con `ST_BUMPED` si el arma lo
                    // pide en su variable 3).
                    e.pos.y = Fx::ent(h);
                    self.mov.y = Fx::CERO;
                    self.vel = Vec3Fx::CERO;
                    self.en_suelo = true;
                    let s = self.armas.sistema(&esc.armas, false, self.agachado);
                    if self.armas.anim.var(VAR_CHOQUE, &s) & 2 != 0 {
                        self.armas.anim.estado |= crate::anim::st::CHOCO;
                    }
                }
            }
        }
        self.mov = Vec3Fx::CERO;
        self.pos_segura = e.pos;
        pared
    }
}

/// La distancia aproximada de un vector (`inl_DistV` de player.c): el eje mayor más un cuarto de los
/// otros dos.
fn distancia_v(v: [i32; 3]) -> i32 {
    let mut a = v.map(i32::wrapping_abs);
    a.sort_unstable();
    a[2].wrapping_add(a[1].wrapping_add(a[0]) >> 2)
}

/// Distancia en planta aproximada de `Obj_DistXZ` (0x80050658): |dx| + |dz| − mín/2, en unidades.
pub fn distancia_xz(a: Vec3Fx, b: Vec3Fx) -> i32 {
    let dx = b.x.0.wrapping_sub(a.x.0).wrapping_abs();
    let dz = b.z.0.wrapping_sub(a.z.0).wrapping_abs();
    (dx >> 16) + (dz >> 16) - (dx.min(dz) >> 17)
}

/// Si el jugador en `pos` está al alcance de la escalera: a menos de su radio en planta y por debajo de
/// su tope (`Ladder_Update`, 0x800611D0). Pública para las pruebas del oráculo.
pub fn alcanza(l: &Escalera, pos: Vec3Fx) -> bool {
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
        // Un stick a medias: proporcional, sin aceleración (al tope, ±126, 255/256 de la escala).
        let mut m = mundo(0, 0, 0);
        m.paso(&esc, &[andar(64, 0)]);
        assert_eq!(
            pos(&m)[2],
            ((i64::from(VELOCIDAD) * 64 * 255 / (126 * 256)) >> 12 << 12) as i32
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

    fn con_armas() -> Escenario {
        Escenario {
            armas: crate::armas::pruebas::ranuras(),
            ..plano()
        }
    }

    #[test]
    fn apuntando_la_mira_se_mueve_y_la_vista_gira_en_el_borde() {
        let esc = con_armas();
        let mut m = mundo(0, 0, 0);
        m.paso(&esc, &[Comando::default()]);
        let c = Comando {
            acciones: accion::APUNTAR,
            girar: 127,
            ..Default::default()
        };
        let mut cruz = vec![];
        let mut giro = vec![];
        for _ in 0..40 {
            m.paso(&esc, &[c]);
            cruz.push(m.jugadores[0].cruz[0]);
            giro.push(m.entidad_jugador(0).unwrap().rot[1].0);
        }
        assert_eq!(m.jugadores[0].modo_previo, modo::APUNTAR_TIRO);
        // La mira va a la derecha sin girar la vista hasta su borde (0x100 + 0xD0); luego gira, a 3/8.
        assert!(cruz.windows(2).all(|w| w[1] >= w[0]), "{cruz:?}");
        let borde = cruz
            .iter()
            .position(|&x| x == 0x100 + RANGO_MIRA[0])
            .expect("llega al borde");
        assert!(borde > 3, "{cruz:?}");
        assert!(giro[..borde].iter().all(|&g| g == 0), "{giro:?}");
        let ultimo = giro[39] - giro[38];
        assert_eq!(ultimo, (GIRO >> 1) - (GIRO >> 3));
        // Con CTL_FREE_AIM vuelve al centro poco a poco.
        for _ in 0..40 {
            m.paso(&esc, &[accion(accion::APUNTAR | accion::APUNTAR_LIBRE)]);
        }
        assert_eq!(m.jugadores[0].cruz[0], 0x100);
        // Al dejar de apuntar, la mira vuelve a su sitio.
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.jugadores[0].cruz, [0x100, 0x83]);
    }

    #[test]
    fn un_enemigo_bajo_la_mira_frena_el_giro() {
        let esc = plano();
        let c = Comando {
            girar: 127,
            ..Default::default()
        };
        let mut giros = vec![];
        for marca in [0, bajo_mira::ENEMIGO, bajo_mira::ENEMIGO | bajo_mira::LEJOS] {
            let mut m = mundo(0, 0, 0);
            m.jugadores[0].sobre_enemigo = marca;
            m.paso(&esc, &[c]);
            giros.push(m.entidad_jugador(0).unwrap().rot[1].0);
        }
        assert_eq!(giros, [0x2_0000, 0x1_0000, 0x8000]);
    }

    #[test]
    fn apuntando_solo_se_asoma_de_lado() {
        let esc = con_armas();
        let mut m = mundo(0, 0, 0);
        m.paso(&esc, &[Comando::default()]);
        let c = Comando {
            acciones: accion::APUNTAR,
            lateral: 127,
            andar: 127,
            ..Default::default()
        };
        for _ in 0..30 {
            m.paso(&esc, &[c]);
        }
        // Al doble de la velocidad de lado, sin andar.
        let p = pos(&m);
        assert_eq!(p[2], 0);
        assert!((60..=70).contains(&(p[0] >> 16)), "{p:?}");
        // Al soltar, vuelve al ancla.
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(pos(&m), [0, 0, 0]);
        assert!(m.jugadores[0].ancla.is_none());
    }

    #[test]
    fn el_salto_sube_156_en_12_pasos() {
        let esc = plano();
        let mut m = mundo(0, 0, 0);
        // Empieza en el aire (`Player_Restart`): el primer paso lo posa en el suelo.
        m.paso(&esc, &[Comando::default()]);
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
    fn el_truco_del_salto_sube_y_cae_despacio() {
        let esc = plano();
        let mut m = mundo(0, 0, 0);
        // Empieza en el aire (`Player_Restart`): el primer paso lo posa en el suelo.
        m.paso(&esc, &[Comando::default()]);
        m.paso(&esc, &[accion(accion::SALTAR | accion::TRUCO_SALTO)]);
        assert!(m.jugadores[0].truco_salto);
        assert_eq!(m.jugadores[0].vel.y.0, SALTO_TRUCO + GRAVEDAD_TRUCO);
        let mut ys = vec![pos(&m)[1]];
        while !m.jugadores[0].en_suelo && ys.len() < 200 {
            m.paso(&esc, &[Comando::default()]);
            ys.push(pos(&m)[1]);
        }
        // Sube 52 pasos (0x68000 / 0x2000) y baja otros tantos.
        let alto = ys
            .iter()
            .enumerate()
            .min_by_key(|&(_, y)| *y)
            .map(|(k, _)| k);
        assert!(matches!(alto, Some(50..=52)), "{alto:?}");
        assert!((100..=106).contains(&ys.len()), "{}", ys.len());
        // Volver al inicio no lo quita.
        m.paso(&esc, &[accion(accion::REINICIAR)]);
        assert!(m.jugadores[0].truco_salto);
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

    /// Con `OBJ2_CROUCHED` (el de los pasajes bajos) pulsar agacharse no lo levanta; sin él, sí.
    #[test]
    fn no_se_levanta_con_obj2_crouched() {
        let esc = plano();
        let mut m = mundo(0, 0, 0);
        m.paso(&esc, &[accion(accion::AGACHARSE)]);
        for _ in 0..9 {
            m.paso(&esc, &[Comando::default()]);
        }
        assert!(m.jugadores[0].agachado);
        m.jugadores[0].armas.anim.flags2 |= crate::enemigo::obj2::AGACHADO;
        m.paso(&esc, &[accion(accion::AGACHARSE)]);
        m.paso(&esc, &[Comando::default()]);
        assert!(m.jugadores[0].agachado);
        assert_eq!(m.jugadores[0].altura, ALTURA_AGACHADO);
        m.jugadores[0].armas.anim.flags2 &= !crate::enemigo::obj2::AGACHADO;
        m.paso(&esc, &[accion(accion::AGACHARSE)]);
        assert!(!m.jugadores[0].agachado);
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
    fn con_varios_reaparece_antes_con_un_boton() {
        let esc = Escenario::default();
        let mut m = mundo(0, 0, 0);
        m.add_jugador(Inicio {
            pos: Vec3Fx::new(Fx::ent(1000), Fx::CERO, Fx::CERO),
            ..Default::default()
        });
        m.jugadores[0].herir(i32::MAX);
        let fuego = Comando {
            acciones: accion::DISPARAR,
            ..Default::default()
        };
        // L3 no cuenta (`0xF0FF`); los demás, solo acabada la muerte (sin cámara, los pasos del
        // fundido).
        let l3 = Comando {
            acciones: accion::APUNTAR_LIBRE,
            ..Default::default()
        };
        // El fundido empieza en el paso que procesa la muerte y ya cuenta 2 al acabarlo.
        for _ in 0..PASOS_MUERTE - 2 {
            m.paso(&esc, &[fuego, Comando::default()]);
            assert!(m.jugadores[0].muerte > 0);
        }
        m.paso(&esc, &[l3, Comando::default()]);
        assert!(m.jugadores[0].muerte > 0);
        let r2 = Comando {
            acciones: accion::APUNTAR,
            ..Default::default()
        };
        m.paso(&esc, &[r2, Comando::default()]);
        assert_eq!(m.jugadores[0].muerte, 0);
        assert_eq!(m.jugadores[0].vida, crate::armas::VIDA_MAX);
        // Solo, espera: el nivel vuelve a empezar al acabar el fundido.
        let mut m = mundo(0, 0, 0);
        m.jugadores[0].herir(i32::MAX);
        for _ in 0..PASOS_MUERTE + 10 {
            m.paso(&esc, &[fuego]);
        }
        assert!(m.jugadores[0].muerte > 0);
    }

    /// Con el código de medalla, cada vida empieza con la salud guardada del nivel (`Player_NewLife`,
    /// main_loop.c:312-318), no con la llena.
    #[test]
    fn reaparece_con_la_salud_del_codigo_de_medalla() {
        let esc = Escenario::default();
        let mut m = mundo(0, 0, 0);
        m.jugadores[0].salud_vida = Some(0x40_0000);
        m.entidades.get_mut(m.jugadores[0].entidad).unwrap().pos.y = Fx(FUERA_DEL_MUNDO + 1);
        m.paso(&esc, &[Comando::default()]);
        assert_eq!(m.jugadores[0].vida, 0);
        for _ in 0..ESPERA_REAPARECER {
            m.paso(&esc, &[Comando::default()]);
        }
        assert_eq!(m.jugadores[0].muerte, 0);
        assert_eq!(m.jugadores[0].vida, 0x40_0000);
        assert_eq!(m.jugadores[0].vida_max, crate::armas::VIDA_MAX);
        assert_eq!(m.jugadores[0].salud_vida, Some(0x40_0000));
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
