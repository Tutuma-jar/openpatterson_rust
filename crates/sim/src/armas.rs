//! Las armas del jugador: ranuras, munición, cargador, cadencia, recarga, cambio de arma, retroceso,
//! apuntar y granadas, como el original (`player.c`: Player_Update, Player_UseWeapon, Player_Fire,
//! Player_SelectWeapon, Player_HolsterWeapon, Player_NextSlot, Player_ThrowGrenade; `main_loop.c`:
//! Player_Restart; `projectile.c`: Player_Reload, Player_AddAmmo).
//!
//! Buena parte del arma va en los programas de animación de su modelo (ver [`crate::anim`]): la
//! petición de disparo arranca la animación de disparar, y es ella la que pone `PVAR_FIRE` en el
//! fotograma en que sale la bala; la de guardar el arma pone `PVAR_NEXT_WEAPON` al acabar. Aquí va lo
//! que hace el C alrededor.

use serde::{Deserialize, Serialize};

use crate::anim::{Animador, Entorno, Modelo, PideSonido, Sistema, pvar, req, st};
use crate::proyectil::{es_golpe, parte};
use crate::rand::Rand;

/// Las armas de la tabla `g_Weapons` (`WPN_*`).
pub mod tipo {
    pub const PISTOLA: u8 = 0;
    pub const SUBFUSIL: u8 = 1;
    pub const BAZOOKA: u8 = 2;
    pub const GRANADA: u8 = 3;
    pub const ESCOPETA: u8 = 4;
    pub const FRANCOTIRADOR: u8 = 5;
    pub const THOMPSON: u8 = 6;
    pub const SALUDO: u8 = 7;
    pub const COLT: u8 = 8;
    pub const SILENCIADA: u8 = 9;
    pub const GRANADA_ALEMANA: u8 = 10;
    pub const BAR: u8 = 11;
    pub const GARAND: u8 = 12;
}

/// `WeaponDef.flags` (`WEAPON_*`).
pub mod banderas {
    /// No usa cargador ni munición (el saludo).
    pub const SIN_CARGADOR: u16 = 0x1;
    /// El arma a la que se vuelve sin munición en ninguna otra.
    pub const ULTIMO_RECURSO: u16 = 0x8;
    /// El proyectil del jugador retrocede tres cuartos de lo que la boca dista del cuerpo
    /// (`WEAPON_PULL_BACK`, `Projectile_Create`).
    pub const RETRASAR: u16 = 0x2;
    /// No hace ruido de casquillos.
    pub const SILENCIOSA: u16 = 0x10;
}

/// Salud llena del jugador, 128 en 16.16 (`Player_NewLife`).
pub const VIDA_MAX: i32 = 0x80_0000;
/// Salud llena del jugador en los mapas de partida, 32 en 16.16 (LEVEL2P: `Player_Init`, el tope de
/// `Powerup_OnTouchHealth`).
pub const VIDA_PARTIDA: i32 = 0x20_0000;
/// Disparadores por canal del objeto del jugador (`Player_Create`).
pub const DISPARADORES: usize = 0x14;
/// Dónde está la mira en la pantalla de 512×240 (`crossX`, `crossY` de `Player_Init`): 11 líneas por
/// debajo del centro (0x78), y con el lanzacohetes, otra.
pub const MIRA: (i16, i16) = (0x100, 0x83);
pub const MIRA_COHETE: (i16, i16) = (0x10E, 0x73);
/// Zum sin apuntar, con la mira telescópica y apuntando con un arma que acerca (`Player_Update`).
pub const ZOOM_NORMAL: i32 = 0x190;
pub const ZOOM_MIRA: i32 = 0x98F;
pub const ZOOM_APUNTAR: i32 = 0x1DB;

/// Animaciones del arma con número fijo (`PANIM_*`).
const ANIM_SACAR: i32 = 0x2;
const ANIM_RECARGAR: i32 = 0x9;
const ANIM_GUARDAR: i32 = 0xA;
const ANIM_LANZAR_CORTO: i32 = 0xC;
const ANIM_LANZAR_LARGO: i32 = 0xE;
/// Retroceso máximo y lo que se recupera por paso.
const RETROCESO_MAX: i32 = 0xF_0000;
/// Carga máxima de una granada (pasos con el botón mantenido).
const CARGA_MAX: u8 = 0x1E;
/// Carga desde la que se lanza largo.
const CARGA_LARGA: u8 = 0xC;
/// Daño de la pieza 0 del arma en la mano, la del culatazo (`Player_SelectWeapon`: `damage` y
/// `baseDamage`), 16.16.
pub const DANO_CULATAZO: i32 = 0x5_0000;
/// El del culatazo en los mapas de partida (LEVEL2P: `Player_SelectWeapon`).
pub const DANO_CULATAZO_PARTIDA: i32 = 0x8_0000;
/// Pasos que quedan gastadas las piezas tras empezar una animación de golpe (`spentTimer`).
const PASOS_GASTADO: u8 = 4;
/// La clase de animación de los golpes (`AnimDef.classes & 8`), que gasta las piezas.
const CLASE_GOLPE: i32 = 0x8;

/// Un arma de las ranuras del nivel: su fila de `g_Weapons` y los programas de su modelo en primera
/// persona.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefArma {
    /// Su número en `g_Weapons` ([`tipo`]).
    pub tipo: u8,
    /// Su modelo en primera persona (`defId`).
    pub modelo: u32,
    /// Espera entre disparos (`fireDelay`): positiva, dispara mientras se mantiene; negativa, una vez
    /// por pulsación.
    pub espera: i16,
    /// Munición con la que se empieza (−1, sin el arma; partida nueva).
    pub municion: i16,
    pub municion_max: i16,
    pub cargador: i16,
    /// Articulaciones de atrás y de la boca del cañón.
    pub trasera: i16,
    pub punta: i16,
    /// Si acerca al apuntar (`aimZoom`).
    pub zoom: i16,
    /// [`banderas`].
    pub banderas: u16,
    /// Daño por proyectil, 16.16.
    pub dano: i32,
    /// La escala (16.16) del modelo de lo que dispara, con la que [`banderas::RETRASAR`] lo retrocede
    /// (`Obj_UpdateMatrix` la pone en su matriz): la del cohete en el bazooka (`Rocket_Create`); las
    /// balas no tienen modelo (0x10000).
    pub escala_disparo: i32,
    /// Fogonazo: articulación y posición respecto a ella.
    pub fogonazo_hueso: u16,
    pub fogonazo_pos: [i16; 3],
    pub anim: Modelo,
    /// El banco de sonidos de su modelo y los sonidos de disparar y recargar: muestra (negativa,
    /// ninguno) y banco (negativo, el del modelo).
    pub banco: i32,
    pub sonido_disparo: [i16; 2],
    pub sonido_recarga: [i16; 2],
    /// El de sacarla (`drawSnd`, `drawBank`) y el de guardarla (`holsterSnd`, `holsterBank`).
    pub sonido_sacar: [i16; 2],
    pub sonido_guardar: [i16; 2],
    /// Las piezas de golpe del jugador con esta arma en la mano (las del modelo del arma).
    pub partes: Vec<ParteJugador>,
    /// Los centros de esas piezas en cada fotograma de cada animación del modelo, en el espacio del
    /// modelo (`Obj_CalcHitPoints` sin la matriz ni la altura del ojo): el de las colgadas de una
    /// articulación; las demás, su desplazamiento. Vacío si el modelo no tiene esqueleto.
    pub centros: Vec<Vec<Vec<[i16; 3]>>>,
    /// De dónde sale el proyectil en cada fotograma de cada animación del modelo: el punto
    /// `throwPoint[1]` en los ejes de la articulación `throwJoint2` (`Weapon_GetBarrelPoints`, la
    /// boca del arma; en las granadas, la mano de `Player_ThrowGrenade`), en el espacio del modelo.
    /// Vacío si el modelo no tiene esqueleto: sale del ojo.
    pub boca: Vec<Vec<[i16; 3]>>,
    /// La cola del cañón: `throwPoint[0]` en los ejes de `throwJoint`; con la boca da el eje
    /// del arma (`Projectile_AimAngles` sin blanco).
    pub cola: Vec<Vec<[i16; 3]>>,
    /// La altura de su modelo (`ObjDef.height`, en unidades): la que toma el jugador al sacarla
    /// (`InitRenderObject` desde `Player_SelectWeapon`).
    pub alto: i32,
}

/// Una pieza de golpe del jugador (`ObjPart` del modelo del arma): fija respecto a sus pies o a la
/// altura de su ojo, o colgada de las articulaciones del arma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParteJugador {
    /// `PART_*` de partida (`baseKind`).
    pub clase: i32,
    pub radio: i32,
    /// `joint0`: 0xFFFE, a la altura del ojo; 0xFFFF, fija; otra, en las articulaciones del arma, con
    /// la pose de cada fotograma ([`DefArma::centros`]).
    pub junta: u16,
    pub offset: [i16; 3],
    /// Las zonas a las que pertenece (`zoneMask`): las que cambia la orden 12.
    pub zonas: i32,
    /// El daño que hace si golpea, el de partida y al que vuelve (`damage`, `baseDamage`), 16.16.
    pub dano: i32,
    pub dano_base: i32,
}

/// Una pieza de golpe del jugador en la partida: lo que le cambian la orden 12, el arma que saca y
/// los golpes (`ObjPart.kind`, `radius`, `damage` y `baseDamage`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PiezaArma {
    pub clase: i32,
    pub radio: i32,
    pub dano: i32,
    pub dano_base: i32,
}

/// `Obj_SetPartKinds`: en las piezas de las zonas `zonas`, la clase, el radio y el daño (16.16) dados;
/// 0, sin cambiar; negativos, los de partida.
pub fn poner_piezas(
    piezas: &mut [PiezaArma],
    partes: &[ParteJugador],
    zonas: i32,
    clase: i32,
    radio: i32,
    dano: i32,
) {
    for (p, base) in piezas.iter_mut().zip(partes) {
        if base.zonas & zonas == 0 {
            continue;
        }
        if clase > 0 {
            p.clase = clase;
        } else if clase < 0 {
            p.clase = base.clase;
        }
        if dano > 0 {
            p.dano = dano;
        } else if dano < 0 {
            p.dano = p.dano_base;
        }
        if radio > 0 {
            p.radio = radio;
        } else if radio < 0 {
            p.radio = base.radio;
        }
    }
}

/// Lo que el arma pide a las voces del jugador ([`Armas::sonidos`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PideArma {
    /// La orden 2 de su programa (`AnimCmd_PlaySound`).
    Anim(PideSonido),
    /// La de guardarla (`Player_HolsterWeapon`).
    Guardar,
    /// Apagar poco a poco las voces que el jugador ya tiene (`Sound_FadeOutObj`, `Player_SelectWeapon`).
    Apagar,
    /// La de sacarla (`Player_SelectWeapon`).
    Sacar,
    /// La de recargarla (`Player_Reload`).
    Recargar,
}

/// El entorno del programa del arma: las variables de sistema, lo que pide sonar (orden 2) y las
/// piezas que cambia la orden 12 (`AnimCmd_SetPartKinds`), que también se reponen al arrancar otra
/// animación en el canal 0 (`Obj_SetAnim`).
struct EntornoArma<'a> {
    s: Sistema,
    sonidos: Vec<PideSonido>,
    piezas: &'a mut Vec<PiezaArma>,
    partes: &'a [ParteJugador],
    radio_limites: &'a mut i32,
    /// Golpes contados (`Player_CountMelee`).
    golpes: u32,
}

impl Entorno for EntornoArma<'_> {
    fn sistema(&self, n: i32) -> i32 {
        self.s.sistema(n)
    }

    fn botones(&self) -> Option<[u32; 2]> {
        self.s.mando
    }

    fn orden(&mut self, a: &mut Animador, o: &[u32], _rand: &mut Rand) -> Option<u32> {
        let w = |i: usize| o.get(i).copied().unwrap_or(0);
        let h = w(0);
        match h >> 24 {
            2 => {
                let p = PideSonido::de(a, o, self);
                if p.muestra >= 0 {
                    self.sonidos.push(p);
                }
                Some(5)
            }
            0xC => {
                let mk = (h >> 16) & 0xFF;
                let arg = |i: usize| w(i + 1) as i32;
                let clase = if h & 0x2 != 0 {
                    -1
                } else if h & 0x1 != 0 {
                    a.arg(2, mk, arg(1), self)
                } else {
                    0
                };
                let radio = if h & 0x8 != 0 {
                    -1
                } else if h & 0x4 != 0 {
                    a.arg(3, mk, arg(2), self)
                } else {
                    0
                };
                let dano = if h & 0x20 != 0 {
                    -1
                } else if h & 0x10 != 0 {
                    a.arg(4, mk, arg(3), self)
                } else {
                    0
                };
                let zonas = a.arg(1, mk, arg(0), self);
                poner_piezas(
                    self.piezas,
                    self.partes,
                    zonas,
                    clase,
                    radio,
                    dano.wrapping_shl(16),
                );
                // En el jugador, las clases de golpe cuentan uno (`Player_CountMelee`).
                if es_golpe(clase) {
                    self.golpes += 1;
                }
                Some(4)
            }
            // `AnimCmd_SetOnObj` sobre el propio jugador (sin objeto ni tipo e instancia): los campos que
            // lleva el arma. Ningún programa del arma escribe en otro objeto ni otros campos.
            0x1F => {
                let mk = (h >> 16) & 0xFF;
                let val = a.arg(1, mk, w(1) as i32, self);
                let t = a.arg(2, mk, w(2) as i32, self);
                let idx = a.arg(3, mk, ((h >> 8) & 0xFF) as i32, self) as i8 as i32;
                let o = a.arg(4, mk, w(3) as i32, self);
                if o == 0 && (t == -1 || idx == -1) {
                    match h & 0xFF {
                        // `QRY_TOUCH_MUTE`, `QRY_INVULN`, `QRY_BOUND_RADIUS`.
                        5 => a.sin_toques = val >> 16,
                        6 => a.invulnerable = val >> 16,
                        19 => *self.radio_limites = val >> 16,
                        _ => {}
                    }
                }
                Some(3)
            }
            _ => None,
        }
    }

    fn arrancada(&mut self, canal: usize) {
        if canal == 0 {
            poner_piezas(self.piezas, self.partes, -1, -1, -1, -1);
        }
    }
}

impl DefArma {
    pub fn es_granada(&self) -> bool {
        self.tipo == tipo::GRANADA || self.tipo == tipo::GRANADA_ALEMANA
    }

    pub fn sin_cargador(&self) -> bool {
        self.banderas & banderas::SIN_CARGADOR != 0
    }
}

/// Lo que sale del arma en un paso: una bala (o seis perdigones, o un cohete) o una granada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Disparo {
    /// El arma ([`tipo`]).
    pub tipo: u8,
    /// Daño por proyectil, 16.16.
    pub dano: i32,
    /// Carga de la granada (0–30).
    pub carga: u8,
}

/// Lo que el jugador manda este paso al arma.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mandos {
    pub disparar: bool,
    pub disparar_pulsado: bool,
    pub enfundar: bool,
    pub usar: bool,
    pub apuntar: bool,
    /// La opción ZOOM AIM del jugador (`PL_ZOOM_AIM`).
    pub zoom: bool,
}

/// Las armas de `g_Weapons` (13).
pub const ARMAS_DEL_JUEGO: usize = 13;

/// El estado de las armas de un jugador (`PlayerCtl`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Armas {
    /// La ranura en la mano (`slot`); el arma es la de esa ranura.
    pub ranura: u8,
    /// Munición de reserva por ranura: −1, no tiene el arma.
    pub municion: Vec<i16>,
    pub municion_max: Vec<i16>,
    pub cargador: Vec<i16>,
    /// Pasos hasta poder pedir otro disparo (`fireWait`).
    pub espera: i16,
    /// La espera del último disparo (`autoFire`): positiva, se dispara manteniendo el botón.
    pub auto: i16,
    /// Retroceso en curso y lo que se le suma por paso (16.16; subfusiles y BAR).
    pub retroceso: i32,
    pub retroceso_add: i32,
    /// Carga de la granada y si el botón estaba mantenido (`throwCharge`, `fireHeld`).
    pub carga: u8,
    pub mantenido: bool,
    /// Pasos desde que empezó a lanzar y cuántos tarda en salir la granada (`throwTimer`,
    /// `throwDelay`).
    pub lanzamiento: u8,
    pub lanzamiento_espera: u8,
    /// Guardando el arma para cambiar (`switching`).
    pub cambiando: bool,
    /// `PL_AIMING`, `PL_SCOPE` y `PL_SMOOTH_ZOOM`.
    pub apuntando: bool,
    pub mira: bool,
    pub zoom_suave: bool,
    /// Zum en curso, al que va y su paso (400 sin zum).
    pub zoom: i32,
    pub zoom_meta: i32,
    pub zoom_paso: i32,
    /// Ha disparado en este paso (el fogonazo, `Flash_Trigger`).
    pub fogonazo: bool,
    /// El objeto del arma: su animación, sus variables y sus disparadores.
    pub anim: Animador,
    /// Lo que el arma pidió a las voces en este paso, en el orden del C, con la ranura del arma que lo pidió: al
    /// cambiar de arma, lo de antes es de la anterior y suena con su banco. [`crate::Mundo::paso`] lo vacía.
    pub sonidos: Vec<(u8, PideArma)>,
    /// Las piezas de golpe del arma en la mano ([`DefArma::partes`]).
    pub piezas: Vec<PiezaArma>,
    /// Pasos que quedan con las piezas gastadas (`spentTimer`).
    pub gastado: u8,
    /// El radio de la esfera de límites del jugador (`boundRadius`, 200 en `Player_Init`): su programa
    /// corre sobre el jugador y lo cambia con la orden 31 (el culatazo lo sube a 400 y lo devuelve a 200).
    pub radio_limites: i32,
    /// Los botones del mando del jugador en este paso y en el anterior ([`crate::Comando::botones`]):
    /// los que miran los disparadores de su programa, que corre sobre él.
    pub mando: [u32; 2],
    /// Con el potenciador de cadencia, cuánto se acorta la espera entre disparos (`fireShift`).
    #[serde(default)]
    pub cadencia: Option<u8>,
    /// Con el truco de munición (`CHEAT_AMMO`): recargar llena el cargador sin gastar reserva
    /// (`Player_Reload`) y lanzar no gasta granada (`Player_ThrowGrenade`).
    #[serde(default)]
    pub infinita: bool,
    /// Con el truco de fuego rápido (`CHEAT_RAPID_FIRE`): la espera entre disparos según
    /// [`MEMORIA_LIBRE_KB`] (`Player_Fire`).
    #[serde(default)]
    pub fuego_rapido: bool,
    /// Golpes que ha dado en este paso (`Player_CountMelee`), para las estadísticas.
    #[serde(skip)]
    pub golpes: u32,
    /// La altura del modelo del arma que acaba de sacar (`Player_SelectWeapon`), que el jugador recoge en el
    /// mismo paso ([`crate::jugador::Jugador`]).
    #[serde(skip)]
    pub alto_nuevo: Option<i32>,
    /// El daño de la pieza del culatazo al sacar un arma: [`DANO_CULATAZO`], o
    /// [`DANO_CULATAZO_PARTIDA`] en los mapas de partida.
    pub culatazo: i32,
}

impl Default for Armas {
    fn default() -> Self {
        Self {
            ranura: 0,
            municion: Vec::new(),
            municion_max: Vec::new(),
            cargador: Vec::new(),
            espera: 0,
            auto: 0,
            retroceso: 0,
            retroceso_add: 0,
            carga: 0,
            mantenido: false,
            lanzamiento: 0,
            lanzamiento_espera: 0,
            cambiando: false,
            apuntando: false,
            mira: false,
            zoom_suave: false,
            zoom: ZOOM_NORMAL,
            zoom_meta: 0,
            zoom_paso: 1,
            fogonazo: false,
            anim: Animador::new(&Modelo::default(), DISPARADORES),
            sonidos: Vec::new(),
            piezas: Vec::new(),
            gastado: 0,
            radio_limites: crate::objetos::RADIO_LIMITES,
            mando: [0; 2],
            cadencia: None,
            infinita: false,
            fuego_rapido: false,
            golpes: 0,
            alto_nuevo: None,
            culatazo: DANO_CULATAZO,
        }
    }
}

impl Armas {
    /// Si ya tiene las ranuras de `defs` (las del escenario).
    pub fn armado(&self, defs: &[DefArma]) -> bool {
        self.municion.len() == defs.len()
    }

    /// `PlayerCtl.slot`. Es [`Armas::ranura`], salvo en una vida nueva hasta que `Player_Restart` la elige
    /// ([`Armas::reiniciar`]): `Player_Reset` la pone a 0, y `ranura` sigue diciendo el arma de antes
    /// (`PlayerCtl.weapon`), que es con la que corre `ST_RESTARTED`.
    pub fn slot(&self) -> u8 {
        if self.municion.is_empty() {
            0
        } else {
            self.ranura
        }
    }

    /// El arma en la mano.
    pub fn arma<'d>(&self, defs: &'d [DefArma]) -> Option<&'d DefArma> {
        defs.get(usize::from(self.ranura))
    }

    fn modelo<'d>(&self, defs: &'d [DefArma]) -> &'d Modelo {
        static VACIO: Modelo = Modelo {
            programas: Vec::new(),
            primera: 0,
            fotogramas: Vec::new(),
            num_disparadores: 0,
        };
        self.arma(defs).map_or(&VACIO, |d| &d.anim)
    }

    /// Lo que consultan los programas del arma.
    pub fn sistema(&self, defs: &[DefArma], disparar: bool, agachado: bool) -> Sistema {
        Sistema {
            arma_jugador: self.arma(defs).map_or(0, |d| i32::from(d.tipo)),
            anim_jugador: self.anim.programa(0).map_or(-1, i32::from),
            fuego_mantenido: disparar,
            jugador_agachado: agachado,
            mando: Some(self.mando),
            ..Sistema::default()
        }
    }

    /// La munición de cada arma de `g_Weapons` al acabar el nivel (`UpdateLevelStats`): reserva más
    /// cargador de la ranura que la lleva; −1 la que no tiene.
    pub fn dotacion(&self, defs: &[DefArma]) -> Vec<i16> {
        let mut v = vec![-1i16; ARMAS_DEL_JUEGO];
        for (i, d) in defs.iter().enumerate() {
            let (Some(&m), Some(r)) = (self.municion.get(i), v.get_mut(usize::from(d.tipo))) else {
                continue;
            };
            *r = m.saturating_add(self.cargador.get(i).copied().unwrap_or(0));
        }
        v
    }

    /// Munición y arma de partida nueva (`Player_Restart` con `Player_Reset`): cada ranura con su
    /// munición inicial y el cargador vacío; si no hay arma de último recurso con munición, la primera
    /// de último recurso con 0; en la mano, la primera con munición, o la ranura 0 con 0.
    ///
    /// `dotacion` es la munición con la que se empieza cada arma de `g_Weapons` (por su [`DefArma::tipo`]),
    /// la que dejó el nivel anterior de la misión (`GameOpts.mis[].lv[].ammo`); sin ella, la de la definición.
    pub fn reiniciar(&mut self, defs: &[DefArma], s: &Sistema, rand: &mut Rand, dotacion: &[i16]) {
        let n = defs.len();
        // `ST_RESTARTED`, los disparadores y un paso de la animación, aún con el modelo del arma de antes.
        let a = &mut self.anim;
        a.estado = st::REINICIADO;
        a.peticion = 0;
        a.guion = 0;
        self.correr(defs, s, rand, true);
        self.municion = defs
            .iter()
            .map(|d| {
                if d.sin_cargador() {
                    0
                } else {
                    dotacion
                        .get(usize::from(d.tipo))
                        .copied()
                        .unwrap_or(d.municion)
                }
            })
            .collect();
        self.municion_max = defs
            .iter()
            .map(|d| if d.sin_cargador() { 0 } else { d.municion_max })
            .collect();
        // Con `CHEAT_AMMO`, cada ranura con su máximo antes de elegir la primera disponible (main_loop.c:248).
        if self.infinita {
            self.municion.clone_from(&self.municion_max);
        }
        self.cargador = vec![0; n];
        let primera = (0..n).find(|&i| self.municion[i] != -1);
        let recurso = |i: usize| defs[i].banderas & banderas::ULTIMO_RECURSO != 0;
        if !(0..n).any(|i| self.municion[i] != -1 && recurso(i)) {
            if let Some(j) = (0..n).find(|&j| recurso(j)) {
                self.municion[j] = 0;
            }
        }
        self.ranura = match primera {
            Some(i) => i as u8,
            None => {
                if let Some(m) = self.municion.first_mut() {
                    *m = 0;
                }
                0
            }
        };
        self.cambiando = false;
        self.retroceso = 0;
        self.retroceso_add = 0;
        self.apuntando = false;
        self.mira = false;
        self.zoom_suave = false;
        self.seleccionar(defs, s, rand);
    }

    /// Lo que `Player_Reset` cambia de las armas en una vida nueva (level/player.c:1105-1140): suelta la mira y el
    /// cambio de arma, quita el retroceso y las banderas que puso su programa (`flags`, `flags2`) y devuelve la esfera
    /// de límites a su radio. La munición la pone [`Armas::reiniciar`] en el paso siguiente. Lo demás no lo toca nadie:
    /// `fireWait`, `autoFire`, `throwCharge`, `throwTimer`, `throwDelay`, `fireHeld`, `spentTimer`, las variables
    /// (`Obj.vars`) y el canal 1 de la animación siguen como estaban.
    pub fn nueva_vida(&mut self) {
        self.municion.clear();
        self.cambiando = false;
        self.apuntando = false;
        self.mira = false;
        self.zoom_suave = false;
        self.retroceso = 0;
        self.retroceso_add = 0;
        self.fogonazo = false;
        self.radio_limites = crate::objetos::RADIO_LIMITES;
        self.anim.flags = 0;
        self.anim.flags2 = 0;
    }

    /// El arma en la mano pide `p` a las voces, detrás de lo ya pedido.
    fn pedir(&mut self, p: PideArma) {
        self.sonidos.push((self.ranura, p));
    }

    /// Si en este paso el arma ha pedido `p`.
    pub fn ha_pedido(&self, p: PideArma) -> bool {
        self.sonidos.iter().any(|s| s.1 == p)
    }

    /// Los disparadores (si `disparadores`) y un paso de la animación del arma en la mano, con lo que
    /// pide sonar y las piezas que cambia.
    fn correr(&mut self, defs: &[DefArma], s: &Sistema, rand: &mut Rand, disparadores: bool) {
        let m = self.modelo(defs);
        let partes = self.arma(defs).map_or(&[][..], |d| d.partes.as_slice());
        let mut e = EntornoArma {
            s: *s,
            sonidos: Vec::new(),
            piezas: &mut self.piezas,
            partes,
            radio_limites: &mut self.radio_limites,
            golpes: 0,
        };
        if disparadores {
            self.anim.disparadores(m, &mut e, rand);
        }
        self.anim.avanzar(m, &mut e, rand);
        let EntornoArma {
            sonidos, golpes, ..
        } = e;
        for p in sonidos {
            self.pedir(PideArma::Anim(p));
        }
        self.golpes += golpes;
    }

    /// Arranca la animación `n` del arma en la mano (`Obj_SetAnim` en el canal 0): si arranca, sus
    /// piezas vuelven a las de partida.
    pub fn poner_anim(&mut self, defs: &[DefArma], n: i32, forzar: bool) -> bool {
        let Some(d) = self.arma(defs) else {
            return false;
        };
        let ok = self.anim.poner(&d.anim, n, forzar, 0);
        if ok {
            poner_piezas(&mut self.piezas, &d.partes, -1, -1, -1, -1);
        }
        ok
    }

    /// Pone en la mano el arma de la ranura (`Player_SelectWeapon`): sale de la mira, cambia de modelo
    /// y arranca la animación de sacarla.
    pub fn seleccionar(&mut self, defs: &[DefArma], s: &Sistema, rand: &mut Rand) {
        if self.mira || self.zoom_suave {
            self.zoom = (self.zoom >> 2).max(ZOOM_NORMAL);
            self.mira = false;
            self.zoom_suave = false;
        }
        self.apuntando = false;
        let Some(d) = self.arma(defs) else {
            return;
        };
        // La altura y las piezas del modelo nuevo (`RenderObj_InitByType`).
        self.alto_nuevo = Some(d.alto);
        self.piezas = d
            .partes
            .iter()
            .map(|p| PiezaArma {
                clase: p.clase,
                radio: p.radio,
                dano: p.dano,
                dano_base: p.dano_base,
            })
            .collect();
        self.anim.cambiar_modelo(&d.anim);
        self.poner_anim(defs, ANIM_SACAR, true);
        self.correr(defs, s, rand, false);
        let r = usize::from(self.ranura);
        let vacio = self.cargador[r] == 0 && !d.sin_cargador();
        self.anim
            .poner_var(i32::from(pvar::VACIO), i32::from(vacio));
        self.anim.poner_var(i32::from(pvar::SIGUIENTE_ARMA), 0);
        self.cambiando = false;
        // Lo que ya sonaba, lo de este paso incluido, se apaga; la de sacar y lo que venga después, no
        // (player.c:1859-1871).
        self.pedir(PideArma::Apagar);
        self.pedir(PideArma::Sacar);
        // El daño de la pieza del culatazo.
        if let Some(p) = self.piezas.first_mut() {
            p.dano = self.culatazo;
            p.dano_base = self.culatazo;
        }
    }

    /// La siguiente ranura con el arma después de la actual, dando la vuelta (`Player_NextSlot`).
    pub fn siguiente(&self) -> Option<u8> {
        let n = self.municion.len();
        let actual = usize::from(self.ranura);
        (1..n)
            .map(|k| (actual + k) % n)
            .find(|&i| self.municion[i] != -1)
            .map(|i| i as u8)
    }

    /// Empieza a guardar el arma para cambiar a la siguiente (`Player_HolsterWeapon`). Pública para las
    /// pruebas del oráculo.
    pub fn guardar(&mut self, defs: &[DefArma]) {
        if self.siguiente().is_none() {
            return;
        }
        self.poner_anim(defs, ANIM_GUARDAR, false);
        self.cambiando = true;
        self.pedir(PideArma::Guardar);
    }

    /// Pasa munición de la reserva al cargador (`Player_Reload`). Devuelve si queda algo en él.
    pub fn recargar(&mut self, defs: &[DefArma]) -> bool {
        let Some(d) = self.arma(defs) else {
            return false;
        };
        let r = usize::from(self.ranura);
        let max = d.cargador;
        let falta = max.wrapping_sub(self.cargador[r]);
        if falta > 0 {
            // Con `CHEAT_AMMO` se llena sin tocar la reserva (projectile.c:1345-1356).
            if self.infinita {
                self.cargador[r] = max;
            } else if falta < self.municion[r] {
                self.cargador[r] = max;
                self.municion[r] -= falta;
            } else if self.municion[r] > 0 {
                self.cargador[r] += self.municion[r];
                self.municion[r] = 0;
            } else {
                return self.cargador[r] > 0;
            }
            if d.es_granada() {
                if self.cargador[r] != 0 {
                    self.anim.poner_var(i32::from(pvar::VACIO), 0);
                }
            } else if !self.cambiando {
                self.poner_anim(defs, ANIM_RECARGAR, true);
                self.pedir(PideArma::Recargar);
            }
        }
        true
    }

    /// Suma munición de reserva a una ranura, hasta su máximo; sin el arma, la consigue
    /// (`Player_AddAmmo`).
    pub fn sumar_municion(&mut self, ranura: usize, cuenta: i16) {
        let Some(m) = self.municion.get_mut(ranura) else {
            return;
        };
        *m = if *m < 0 {
            cuenta
        } else {
            m.saturating_add(cuenta).min(self.municion_max[ranura])
        };
    }

    /// Lo del arma antes de moverse (`Player_Update`, de apuntar a la petición de disparo).
    pub fn antes(
        &mut self,
        defs: &[DefArma],
        c: &Mandos,
        en_suelo: bool,
        s: &Sistema,
        rand: &mut Rand,
    ) {
        let Some(d) = self.arma(defs) else {
            return;
        };
        if en_suelo && c.apuntar {
            self.apuntando = true;
            if d.tipo == tipo::FRANCOTIRADOR {
                self.zoom_suave = false;
                self.mira = true;
                self.zoom_meta = ZOOM_MIRA;
            } else if c.zoom && d.zoom != 0 {
                // Zum suave solo con ZOOM AIM (`PL_ZOOM_AIM`, `player.c:520`), apagada de serie.
                self.mira = false;
                self.zoom_suave = true;
                self.zoom_meta = ZOOM_APUNTAR;
            }
        } else {
            self.apuntando = false;
            self.mira = false;
            self.zoom_suave = false;
        }
        if !self.cambiando && self.lanzamiento == 0 && c.enfundar {
            self.guardar(defs);
        }
        // Cambio de arma pedido por la animación de guardar; una granada sin ninguna se salta.
        let granada_vacia = |a: &Self, r: u8| {
            let r = usize::from(r);
            defs[r].es_granada() && a.cargador[r] == 0 && a.municion[r] == 0
        };
        if self.anim.var(i32::from(pvar::SIGUIENTE_ARMA), s) != 0 {
            self.anim.poner_var(i32::from(pvar::SIGUIENTE_ARMA), 0);
            if let Some(n) = self.siguiente() {
                self.ranura = n;
                if granada_vacia(self, n) {
                    if let Some(n) = self.siguiente() {
                        self.ranura = n;
                    }
                }
                self.seleccionar(defs, s, rand);
            }
        } else if granada_vacia(self, self.ranura) {
            if let Some(n) = self.siguiente() {
                self.ranura = n;
                self.seleccionar(defs, s, rand);
            }
        }
        let Some(d) = self.arma(defs) else {
            return;
        };
        if c.usar && !self.cambiando && !d.sin_cargador() && !self.recargar(defs) {
            self.anim.poner_var(i32::from(pvar::VACIO), 1);
        }
        self.retroceder();
        self.fogonazo = false;
        // Granadas: mantener carga y soltar lanza. Las demás: con `auto` positivo, mientras se
        // mantiene; si no, una vez por pulsación.
        let d = self.arma(defs).map(DefArma::es_granada);
        if d == Some(true) {
            self.gatillo_granada(c.disparar);
        } else if self.espera > 0 {
            self.espera -= 1;
        } else if if self.auto > 0 {
            c.disparar
        } else {
            c.disparar_pulsado
        } {
            self.anim.peticion |= req::DISPARAR;
        }
    }

    /// El retroceso de la vista en cada paso (`Player_Update`): `recoil` sube lo que pide `recoilAdd`
    /// hasta 0xF0000 y luego baja 0x7FFF (sube 0x1FFF por debajo de −0x2000, y si no, queda en
    /// 0), y `recoilAdd` baja 0x2000. Pública para las pruebas del oráculo.
    pub fn retroceder(&mut self) {
        self.retroceso = (self.retroceso + self.retroceso_add).min(RETROCESO_MAX);
        if self.retroceso > 0 {
            self.retroceso -= 0x7FFF;
        } else if self.retroceso < -0x2000 {
            self.retroceso += 0x1FFF;
        } else {
            self.retroceso = 0;
        }
        self.retroceso_add = if self.retroceso_add > 0x2000 {
            self.retroceso_add - 0x2000
        } else {
            0
        };
    }

    /// El gatillo de la granada en cada paso (`Player_Update`): mientras corre la espera (`fireWait`) no
    /// carga; sin un lanzamiento en marcha (`throwTimer`), mantener el disparo sube la carga
    /// (`throwCharge`, hasta 30; desde 0 al pulsarlo) y soltarlo pide el lanzamiento
    /// (`REQ_FIRE`). Pública para las pruebas del oráculo.
    pub fn gatillo_granada(&mut self, disparar: bool) {
        if self.espera > 0 {
            self.espera -= 1;
            self.mantenido = false;
        } else if self.lanzamiento == 0 {
            if disparar {
                if self.mantenido {
                    if self.carga < CARGA_MAX {
                        self.carga += 1;
                    }
                } else {
                    self.carga = 0;
                }
            }
            if !disparar && self.mantenido {
                self.anim.peticion |= req::DISPARAR;
            }
            self.mantenido = disparar;
        }
    }

    /// Lo del arma después de los mandos y antes de moverse (`Player_Update`, de `PVAR_MOVING` al
    /// final): la recarga sola, el zum y la animación.
    pub fn despues(&mut self, defs: &[DefArma], en_marcha: bool, s: &Sistema, rand: &mut Rand) {
        let Some(d) = self.arma(defs) else {
            return;
        };
        if self.apuntando || !en_marcha {
            self.anim.poner_var(i32::from(pvar::EN_MARCHA), 0);
            self.anim.peticion |= req::QUIETO;
        } else {
            self.anim.poner_var(i32::from(pvar::EN_MARCHA), 1);
            self.anim.peticion |= req::EN_MARCHA;
        }
        let r = usize::from(self.ranura);
        if !d.sin_cargador() && self.cargador[r] == 0 && self.espera <= 0 && self.municion[r] != 0 {
            self.recargar(defs);
        }
        // Tras empezar una animación de golpe, las piezas quedan gastadas unos pasos: un golpe no da
        // varias veces.
        if let Some(d) = self.arma(defs) {
            let golpe = self
                .anim
                .programa(0)
                .and_then(|n| d.anim.programas.get(usize::from(n)))
                .is_some_and(|p| p.clases & CLASE_GOLPE != 0);
            if self.gastado != 0 {
                self.gastado -= 1;
                if self.gastado == 0 {
                    poner_piezas(&mut self.piezas, &d.partes, 0xFFFF, -1, -1, -1);
                } else {
                    poner_piezas(&mut self.piezas, &d.partes, 0xFFFF, parte::GASTADA, 0, 0);
                }
            } else if golpe && self.anim.pose.fotograma == 0 {
                self.gastado = PASOS_GASTADO;
                poner_piezas(&mut self.piezas, &d.partes, 0xFFFF, parte::GASTADA, 0, 0);
            }
        }
        if self.mira || self.zoom_suave {
            if self.zoom < self.zoom_meta {
                if self.zoom_paso < 0x40 {
                    self.zoom_paso += 2;
                }
                self.zoom += self.zoom_paso;
            }
        } else {
            self.zoom = ZOOM_NORMAL;
        }
        if self.zoom == ZOOM_NORMAL {
            self.zoom_paso = 1;
        }
        self.animar(defs, s, rand);
    }

    /// Disparadores y un paso de la animación; después se borran el estado y las peticiones del paso.
    pub fn animar(&mut self, defs: &[DefArma], s: &Sistema, rand: &mut Rand) {
        self.correr(defs, s, rand, true);
        self.anim.estado = 0;
        self.anim.peticion = 0;
        self.anim.guion = 0;
    }

    /// Lo que pide la animación del arma (`Player_UseWeapon`), después de moverse: un disparo, un
    /// saludo o una granada.
    pub fn usar(&mut self, defs: &[DefArma], s: &Sistema) -> Option<Disparo> {
        let fuego = self.anim.var(i32::from(pvar::DISPARO), s);
        let d = self.arma(defs)?;
        let r = if d.es_granada() {
            self.lanzar(d, (fuego & 0xFF) as u8)
        } else if d.tipo == tipo::SALUDO {
            if fuego != 0 {
                self.auto = d.espera;
                self.espera = d.espera.wrapping_abs();
            }
            None
        } else if !d.sin_cargador() {
            self.disparar(d, (fuego & 0xFF) as u8)
        } else {
            None
        };
        self.anim.poner_var(i32::from(pvar::DISPARO), 0);
        r
    }

    /// `Player_Fire`: una bala menos y la espera al siguiente. Pública para las pruebas del oráculo.
    pub fn disparar(&mut self, d: &DefArma, fuego: u8) -> Option<Disparo> {
        let r = usize::from(self.ranura);
        if fuego == 0 || self.cargador[r] <= 0 {
            return None;
        }
        if matches!(d.tipo, tipo::SUBFUSIL | tipo::THOMPSON | tipo::BAR) {
            self.retroceso_add = (self.retroceso_add + 0x1_0000).min(0x1_0000);
        }
        if !(self.mira || self.zoom_suave) {
            self.fogonazo = true;
        }
        self.cargador[r] -= 1;
        if self.cargador[r] == 0 {
            self.anim.poner_var(i32::from(pvar::VACIO), 1);
        }
        // Con el truco de fuego rápido (LEVEL), la espera según la memoria libre (player.c:1787-1811);
        // con el potenciador de cadencia (LEVEL2P), acortada.
        if self.fuego_rapido {
            self.auto = espera_rapida(d.espera, MEMORIA_LIBRE_KB);
            self.espera = self.auto.wrapping_abs();
            return Some(Disparo {
                tipo: d.tipo,
                dano: d.dano,
                carga: 0,
            });
        }
        match self.cadencia {
            Some(k) if i32::from(d.espera).abs() > 1 << k => {
                self.auto = d.espera >> k;
                self.espera = d.espera.wrapping_abs() >> k;
            }
            Some(_) => {
                self.auto = if d.espera > 0 { 1 } else { -1 };
                self.espera = 1;
            }
            None => {
                self.auto = d.espera;
                self.espera = d.espera.wrapping_abs();
            }
        }
        Some(Disparo {
            tipo: d.tipo,
            dano: d.dano,
            carga: 0,
        })
    }

    /// `Player_ThrowGrenade`: al soltar arranca la animación de lanzar; la granada sale unos pasos
    /// después. Pública para las pruebas del oráculo.
    pub fn lanzar(&mut self, d: &DefArma, soltado: u8) -> Option<Disparo> {
        let r = usize::from(self.ranura);
        if soltado != 0 && self.cargador[r] != 0 && self.lanzamiento == 0 {
            self.anim.poner_var(i32::from(pvar::VACIO), 1);
            let largo = self.carga >= CARGA_LARGA;
            let n = if largo {
                ANIM_LANZAR_LARGO
            } else {
                ANIM_LANZAR_CORTO
            };
            if self.anim.poner(&d.anim, n, true, 0) {
                poner_piezas(&mut self.piezas, &d.partes, -1, -1, -1, -1);
            }
            self.lanzamiento_espera = match (d.tipo == tipo::GRANADA_ALEMANA, largo) {
                (true, false) => 0x12,
                (true, true) => 0xF,
                _ => 8,
            };
            self.lanzamiento = 1;
            self.auto = d.espera;
            self.espera = d.espera.wrapping_abs();
        }
        if self.lanzamiento == 0 {
            return None;
        }
        let t = self.lanzamiento;
        self.lanzamiento = self.lanzamiento.saturating_add(1);
        if t < self.lanzamiento_espera {
            return None;
        }
        // Una granada menos, salvo con `CHEAT_AMMO` (player.c:1640).
        if !self.infinita {
            self.cargador[r] -= 1;
        }
        self.lanzamiento = 0;
        Some(Disparo {
            tipo: d.tipo,
            dano: d.dano,
            carga: self.carga,
        })
    }
}

/// La memoria libre del heap en KB (`g_HeapFree >> 6`) que el port da por fija al truco de fuego
/// rápido (`Player_Fire`, player.c:1787): en el original depende de lo que el nivel tenga cargado en
/// cada momento. El nativo del decomp (`tools/nativo`) mide en los 24 niveles, en sus 600 primeros
/// pasos, de 49 KB (2_2) a 149 KB (2_1): siempre 35 o más, la cuarta parte de la espera. Se fija el
/// mínimo medido (`docs/divergencias.md`).
pub const MEMORIA_LIBRE_KB: i32 = 49;

/// La espera (`autoFire`) tras un disparo con el truco de fuego rápido, con `kb` de memoria libre
/// (`Player_Fire`, player.c:1787-1811): con menos de 20, cuatro veces la del arma; de 20 a 29, la del
/// arma; de 30 a 34, la mitad; con 35 o más, la cuarta parte; como poco, un paso (±1, con el signo
/// de la del arma: positiva, se dispara manteniendo).
pub fn espera_rapida(espera: i16, kb: i32) -> i16 {
    if kb < 20 {
        return espera.wrapping_mul(4);
    }
    let sh = match kb {
        30..=34 => 1,
        35.. => 2,
        _ => 0,
    };
    if i32::from(espera).abs() > 1 << sh {
        espera >> sh
    } else if espera > 0 {
        1
    } else {
        -1
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use super::*;
    use crate::anim::{Programa, trig};

    fn frame(anim: u32, desde: u32, hasta: u32) -> [u32; 2] {
        [anim, desde | (hasta << 16)]
    }

    /// Un modelo de arma: el 0 en reposo; el 2 (sacar) pone el disparador de disparo y pasa al 0;
    /// el 8 dispara en su primer fotograma y tarda 4; el 10 (guardar) pide la siguiente arma.
    pub fn modelo() -> Modelo {
        let p = |ordenes: Vec<u32>| Programa {
            clases: 1,
            prob: 100,
            ordenes,
        };
        let reposo = [frame(0, 0, 0).as_slice(), &[(7 << 24)]].concat();
        let sacar = [
            &[
                (0xD << 24) | u32::from(trig::PETICION_TODOS),
                req::DISPARAR,
                (0x1D << 24) | 8,
            ][..],
            &frame(1, 0, 2),
            &[(0x1D << 24)],
        ]
        .concat();
        let fuego = [
            &[(0x13 << 24) | u32::from(pvar::DISPARO), 1][..],
            &frame(2, 0, 3),
            &[(0x1D << 24)],
        ]
        .concat();
        let guardar = [
            &frame(3, 0, 2)[..],
            &[(0x13 << 24) | u32::from(pvar::SIGUIENTE_ARMA), 1],
            &frame(3, 2, 2),
            &[(9 << 24)],
        ]
        .concat();
        let mut programas = vec![p(vec![(0x31 << 24)]); 11];
        programas[0] = p(reposo);
        programas[2] = p(sacar);
        programas[8] = p(fuego);
        programas[10] = p(guardar);
        Modelo {
            programas,
            primera: 2,
            fotogramas: vec![1, 3, 4, 3],
            num_disparadores: 30,
        }
    }

    pub fn arma(t: u8, espera: i16, cargador: i16, banderas: u16) -> DefArma {
        DefArma {
            tipo: t,
            modelo: 0x100 + u32::from(t),
            espera,
            municion: -1,
            municion_max: 99,
            cargador,
            trasera: 0,
            punta: 1,
            zoom: 0,
            banderas,
            dano: 0x2_0000,
            escala_disparo: 0x1_0000,
            fogonazo_hueso: 0,
            fogonazo_pos: [0; 3],
            anim: modelo(),
            banco: 0,
            sonido_disparo: [-1, -1],
            sonido_recarga: [-1, -1],
            sonido_guardar: [-1, -1],
            sonido_sacar: [-1, -1],
            boca: Vec::new(),
            cola: Vec::new(),
            centros: Vec::new(),
            alto: crate::jugador::ALTURA,
            partes: vec![
                ParteJugador {
                    clase: 7,
                    radio: 50,
                    junta: 16,
                    offset: [-70, -60, 10],
                    zonas: 1,
                    dano: 0,
                    dano_base: 0,
                },
                ParteJugador {
                    clase: 1,
                    radio: 30,
                    junta: 0xFFFE,
                    offset: [-4, -13, 21],
                    zonas: 1,
                    dano: 0,
                    dano_base: 0,
                },
                ParteJugador {
                    clase: 1,
                    radio: 70,
                    junta: 0xFFFE,
                    offset: [-12, 55, 14],
                    zonas: 1,
                    dano: 0,
                    dano_base: 0,
                },
                ParteJugador {
                    clase: 1,
                    radio: 70,
                    junta: 0xFFFF,
                    offset: [-12, -61, 14],
                    zonas: 1,
                    dano: 0,
                    dano_base: 0,
                },
            ],
        }
    }

    /// El Garand y la granada de 1_1.
    pub fn ranuras() -> Vec<DefArma> {
        vec![
            arma(tipo::GARAND, 20, 8, banderas::ULTIMO_RECURSO),
            arma(tipo::GRANADA, -60, 1, 0),
        ]
    }

    fn paso(a: &mut Armas, defs: &[DefArma], c: Mandos, rand: &mut Rand) -> Option<Disparo> {
        let s = a.sistema(defs, c.disparar, false);
        a.antes(defs, &c, true, &s, rand);
        a.despues(defs, false, &s, rand);
        a.usar(defs, &s)
    }

    fn nuevo(defs: &[DefArma]) -> (Armas, Rand) {
        let mut a = Armas::default();
        let mut rand = Rand::new(1);
        a.reiniciar(defs, &Sistema::default(), &mut rand, &[]);
        (a, rand)
    }

    #[test]
    fn partida_nueva_con_el_garand_vacio() {
        let defs = ranuras();
        let (a, _) = nuevo(&defs);
        assert_eq!(a.ranura, 0);
        assert_eq!(a.municion, [0, -1]);
        assert_eq!(a.cargador, [0, 0]);
        assert_eq!(a.anim.programa(0), Some(2));
        assert_eq!(a.anim.var(i32::from(pvar::VACIO), &Sistema::default()), 1);
        assert_eq!(a.siguiente(), None);
    }

    #[test]
    fn sin_ultimo_recurso_empieza_en_la_primera_con_municion() {
        let mut defs = ranuras();
        defs[0].banderas = 0;
        defs[1].municion = 3;
        let (a, _) = nuevo(&defs);
        assert_eq!(a.ranura, 1);
        assert_eq!(a.municion, [-1, 3]);
    }

    /// `Player_Restart` (main_loop.c:284-292) corre un paso del programa antes de `Player_SelectWeapon`, aún con el
    /// modelo del arma que llevaba al morir, y las variables que ponga se quedan.
    #[test]
    fn al_reiniciar_corre_aun_el_arma_de_antes() {
        let mut defs = ranuras();
        // El programa de disparo de la granada, tras un fotograma, pone la variable 5; el del Garand, no.
        let orden = |v: u32| [(0x13 << 24) | 5, v];
        defs[1].anim.programas[8].ordenes =
            [&frame(2, 0, 0)[..], &orden(7), &frame(2, 1, 3)].concat();
        let (mut a, mut rand) = nuevo(&defs);
        a.ranura = 1;
        a.anim.cambiar_modelo(&defs[1].anim);
        assert!(a.poner_anim(&defs, 8, true));
        let s = Sistema::default();
        a.correr(&defs, &s, &mut rand, false);
        assert_eq!(a.anim.var(5, &s), 0);
        a.nueva_vida();
        a.reiniciar(&defs, &s, &mut rand, &[]);
        assert_eq!((a.ranura, a.anim.var(5, &s)), (0, 7));
    }

    #[test]
    fn recarga_lo_que_falta_o_lo_que_queda() {
        let defs = ranuras();
        let (mut a, _) = nuevo(&defs);
        a.sonidos.clear();
        a.municion[0] = 11;
        a.cargador[0] = 5;
        assert!(a.recargar(&defs));
        assert_eq!((a.cargador[0], a.municion[0]), (8, 8));
        // Suena la de recargar; con el cargador lleno, no.
        assert_eq!(std::mem::take(&mut a.sonidos), [(0, PideArma::Recargar)]);
        assert!(a.recargar(&defs));
        assert!(a.sonidos.is_empty());
        a.cargador[0] = 0;
        a.municion[0] = 3;
        assert!(a.recargar(&defs));
        assert_eq!((a.cargador[0], a.municion[0]), (3, 0));
        a.cargador[0] = 0;
        assert!(!a.recargar(&defs));
    }

    /// `Player_Restart` con `CHEAT_AMMO` (main_loop.c:248): todas las ranuras llenas antes de elegir la primera, que
    /// es la 0 aunque la dotación no la tuviera.
    #[test]
    fn con_municion_infinita_empieza_todo_lleno() {
        let mut defs = ranuras();
        defs[0].banderas = 0;
        let mut a = Armas {
            infinita: true,
            ..Default::default()
        };
        let mut dotacion = vec![-1; 0x40];
        dotacion[usize::from(tipo::GRANADA)] = 3;
        a.reiniciar(&defs, &Sistema::default(), &mut Rand::new(1), &dotacion);
        assert_eq!(a.municion, [99, 99]);
        assert_eq!(a.ranura, 0);
    }

    /// `CHEAT_AMMO` (projectile.c:1345-1356): el cargador se llena sin gastar reserva, también sin ella.
    #[test]
    fn con_municion_infinita_recarga_sin_gastar() {
        let defs = ranuras();
        let (mut a, _) = nuevo(&defs);
        a.infinita = true;
        a.municion[0] = 11;
        a.cargador[0] = 5;
        assert!(a.recargar(&defs));
        assert_eq!((a.cargador[0], a.municion[0]), (8, 11));
        a.cargador[0] = 0;
        a.municion[0] = 0;
        assert!(a.recargar(&defs));
        assert_eq!((a.cargador[0], a.municion[0]), (8, 0));
    }

    /// `CHEAT_AMMO` (player.c:1640): la granada sale sin gastarse.
    #[test]
    fn con_municion_infinita_la_granada_no_se_gasta() {
        let defs = ranuras();
        for infinita in [false, true] {
            let (mut a, _) = nuevo(&defs);
            a.infinita = infinita;
            a.ranura = 1;
            a.cargador[1] = 1;
            assert!(a.lanzar(&defs[1], 1).is_none());
            let mut salida = None;
            for _ in 0..16 {
                salida = salida.or(a.lanzar(&defs[1], 0));
            }
            assert!(salida.is_some());
            assert_eq!(a.cargador[1], if infinita { 1 } else { 0 });
        }
    }

    /// `Player_Fire` con `CHEAT_RAPID_FIRE` (player.c:1787-1811), por tramos de `g_HeapFree >> 6`.
    #[test]
    fn espera_del_fuego_rapido() {
        // Menos de 20 KB: cuatro veces.
        assert_eq!(espera_rapida(8, 19), 32);
        assert_eq!(espera_rapida(-3, 0), -12);
        // De 20 a 29: la misma, con 1 o −1 como poco.
        assert_eq!(espera_rapida(8, 20), 8);
        assert_eq!(espera_rapida(-8, 29), -8);
        assert_eq!(espera_rapida(1, 25), 1);
        assert_eq!(espera_rapida(0, 25), -1);
        // De 30 a 34: la mitad (|espera| > 2).
        assert_eq!(espera_rapida(8, 30), 4);
        assert_eq!(espera_rapida(-7, 34), -4);
        assert_eq!(espera_rapida(2, 34), 1);
        assert_eq!(espera_rapida(-2, 34), -1);
        // 35 o más: la cuarta parte (|espera| > 4).
        assert_eq!(espera_rapida(8, 35), 2);
        assert_eq!(espera_rapida(5, MEMORIA_LIBRE_KB), 1);
        assert_eq!(espera_rapida(4, MEMORIA_LIBRE_KB), 1);
        assert_eq!(espera_rapida(-4, MEMORIA_LIBRE_KB), -1);
        assert_eq!(espera_rapida(-9, MEMORIA_LIBRE_KB), -3);
    }

    #[test]
    fn el_fuego_rapido_acorta_la_espera() {
        let defs = ranuras();
        let (mut a, _) = nuevo(&defs);
        a.cargador[0] = 8;
        a.fuego_rapido = true;
        assert!(a.disparar(&defs[0], 1).is_some());
        assert_eq!((a.auto, a.espera), (5, 5));
        assert_eq!(a.cargador[0], 7);
        a.fuego_rapido = false;
        assert!(a.disparar(&defs[0], 1).is_some());
        assert_eq!((a.auto, a.espera), (20, 20));
    }

    #[test]
    fn suma_municion_hasta_el_maximo() {
        let defs = ranuras();
        let (mut a, _) = nuevo(&defs);
        a.sumar_municion(1, 2);
        assert_eq!(a.municion[1], 2);
        a.sumar_municion(0, 98);
        a.sumar_municion(0, 5);
        assert_eq!(a.municion[0], 99);
    }

    #[test]
    fn mantener_dispara_cada_espera() {
        let defs = ranuras();
        let (mut a, mut rand) = nuevo(&defs);
        a.municion[0] = 20;
        let mantener = Mandos {
            disparar: true,
            ..Mandos::default()
        };
        let mut pasos = Vec::new();
        for t in 0..80 {
            let c = Mandos {
                disparar_pulsado: t == 0,
                ..mantener
            };
            if paso(&mut a, &defs, c, &mut rand).is_some() {
                pasos.push(t);
            }
        }
        // El primero al pulsar (tras sacar el arma: la recarga sola la corta); después, cada 21 pasos
        // (20 de espera y uno para arrancar la animación de disparo).
        assert_eq!(pasos.len(), 4, "{pasos:?}");
        assert!(pasos.windows(2).all(|w| w[1] - w[0] == 21), "{pasos:?}");
        assert_eq!(a.cargador[0] + a.municion[0], 20 - 4);
    }

    #[test]
    fn sin_balas_no_dispara() {
        let defs = ranuras();
        let (mut a, mut rand) = nuevo(&defs);
        for t in 0..40 {
            let c = Mandos {
                disparar: true,
                disparar_pulsado: t % 2 == 0,
                ..Mandos::default()
            };
            assert_eq!(paso(&mut a, &defs, c, &mut rand), None);
        }
    }

    #[test]
    fn enfundar_cambia_a_la_siguiente_ranura() {
        let defs = ranuras();
        let (mut a, mut rand) = nuevo(&defs);
        a.municion[1] = 2;
        paso(
            &mut a,
            &defs,
            Mandos {
                enfundar: true,
                ..Mandos::default()
            },
            &mut rand,
        );
        assert!(a.cambiando);
        // Suena la de guardarla, una vez.
        assert!(a.ha_pedido(PideArma::Guardar));
        a.sonidos.clear();
        for _ in 0..5 {
            paso(&mut a, &defs, Mandos::default(), &mut rand);
        }
        assert!(!a.ha_pedido(PideArma::Guardar));
        assert_eq!(a.ranura, 1);
        assert!(!a.cambiando);
        assert_eq!(a.anim.programa(0), Some(2));
    }

    #[test]
    fn la_granada_sale_al_soltar_con_su_carga() {
        let defs = ranuras();
        let (mut a, mut rand) = nuevo(&defs);
        a.municion[1] = 2;
        a.ranura = 1;
        a.seleccionar(&defs, &Sistema::default(), &mut rand);
        let mut salida = None;
        for t in 0..60 {
            let c = Mandos {
                disparar: t < 20,
                disparar_pulsado: t == 0,
                ..Mandos::default()
            };
            if let Some(d) = paso(&mut a, &defs, c, &mut rand) {
                salida = Some((t, d));
                break;
            }
        }
        let (t, d) = salida.expect("sale la granada");
        assert_eq!(d.tipo, tipo::GRANADA);
        assert_eq!(d.carga, 19);
        assert!(t > 20, "{t}");
        assert_eq!(a.cargador[1], 0);
        assert_eq!(a.municion[1], 1);
    }
}
