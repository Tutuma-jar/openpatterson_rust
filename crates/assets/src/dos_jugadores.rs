//! Tablas de `LEVEL2P.BIN`, el overlay de la partida a dos (`docs/motor/dos_jugadores.md` del decomp):
//! datos del overlay, no de los `.BSD`.
//!
//! - `g_PickupKinds` (0x8009ABF8): 43 `PickupKind` de 0x34 bytes (`level.h:2101`): los recogibles de
//!   los mapas de partida (salud, munición y la munición inicial de cada arma) y lo que suelta un
//!   jugador al morir (su munición o, con el truco, un potenciador).
//! - `g_KillLimits` (0x80096928) y `g_TimeLimits` (0x80096948): los límites de la partida, indexados
//!   por la opción de la shell (`Match_ReadLimits`).
//! - `g_CharFiles` (0x8009B694) y `g_CharNames` (0x8009B708): archivo y nombre de cada personaje.
//! - `g_WeaponSetFiles` (0x8009B77C): los cinco juegos de armas.
//! - Los textos del marcador, del final de la partida y de los potenciadores.
//! - `g_BodyAnims` (0x8009A738): 46 `BodyAnimDef` de 0x18 bytes (`level.h:2205`), las animaciones del
//!   cuerpo visible de cada jugador (`PlayerCtl.bodyAnim`).
//! - `g_BodyWeapons` (0x8009A668): 13 `BodyWeapon` de 0x10 bytes (`level.h:2900`), el arma que lleva
//!   en la mano el cuerpo visible.

use crate::Error;
use crate::armas::{NUM_WEAPONS, WEAPON_SIZE, WeaponDef, cadena, h16, text, weapon};
use crate::exe::Image;

/// `g_PickupKinds` en LEVEL2P.
pub const G_PICKUP_KINDS: u32 = 0x8009_ABF8;
/// Clases de recogible (`Pickup_FindKind` busca en 0x2B).
pub const NUM_PICKUP_KINDS: usize = 0x2B;
/// `g_Weapons` en LEVEL2P (symbols.level2p.txt:375).
pub const G_WEAPONS_2P: u32 = 0x8008_F920;
const PICKUP_KIND_SIZE: u32 = 0x34;
/// `g_KillLimits` y `g_TimeLimits`: 8 opciones de la shell.
const G_KILL_LIMITS: u32 = 0x8009_6928;
const G_TIME_LIMITS: u32 = 0x8009_6948;
pub const NUM_LIMITS: usize = 8;
/// `g_CharFiles`, `g_CharNames`: 29 personajes.
const G_CHAR_FILES: u32 = 0x8009_B694;
const G_CHAR_NAMES: u32 = 0x8009_B708;
pub const NUM_CHARS: usize = 29;
/// `g_WeaponSetFiles`: `Set1` a `Set5`.
const G_WEAPON_SET_FILES: u32 = 0x8009_B77C;
pub const NUM_WEAPON_SETS: usize = 5;
/// `s_PowerupFir`…`s_PowerupBlk`: los nombres cortos de los 12 potenciadores que duran, en el orden de
/// `Powerup_Grant` (todos menos `POWER_SWAP_AMMO`).
const S_POWERUPS: u32 = 0x8003_D288;
/// `g_pPowerupRefusedText`: «WAITING FOR OPPONENT».
const G_REFUSED_TEXT: u32 = 0x8009_B4B4;
/// `s_NameScoreFmt2` (marcador), `s_TimeFmt` (tiempo que queda) y `s_PressSelectToExit`.
const S_SCORE_FMT: u32 = 0x8003_D1B4;
const S_TIME_FMT: u32 = 0x8003_D1C0;
const S_PRESS_SELECT: u32 = 0x8003_C4A8;
/// `g_BodyAnims`: 46 de 0x18 bytes.
const G_BODY_ANIMS: u32 = 0x8009_A738;
pub const NUM_BODY_ANIMS: usize = 46;
const BODY_ANIM_SIZE: u32 = 0x18;
/// `g_BodyWeapons`, por arma (`WPN_*`).
const G_BODY_WEAPONS: u32 = 0x8009_A668;
const BODY_WEAPON_SIZE: u32 = 0x10;
/// `s_InsertController1` y `s_InsertController2`: lo que dice la pausa del mando que falta.
const S_INSERT_CONTROLLER: [u32; 2] = [0x8003_C3AC, 0x8003_C3D4];
/// `s_PlayersDir` y `s_WeaponsDir`.
const S_PLAYERS_DIR: u32 = 0x8003_D6CC;
const S_WEAPONS_DIR: u32 = 0x8003_D6FC;

/// Clases de recogible de LEVEL2P (`PickupKind.kind`, `POWER_*`).
pub mod clase {
    /// Lo que suelta un jugador al morir (`PICKUP_DROP`).
    pub const SUELTA: u16 = 0;
    pub const SALUD: u16 = 1;
    pub const MUNICION: u16 = 2;
    pub const CADENCIA: u16 = 3;
    pub const AQUILES: u16 = 4;
    pub const REBOTE: u16 = 5;
    pub const MAS_DANO: u16 = 6;
    pub const MENOS_DANO: u16 = 7;
    pub const AIRE: u16 = 8;
    pub const CAMBIO_MUNICION: u16 = 9;
    pub const PARADO: u16 = 10;
    pub const LENTO: u16 = 11;
    pub const REVES: u16 = 12;
    pub const AZAR: u16 = 13;
    pub const EMPUJE: u16 = 14;
    pub const SALTO: u16 = 15;
    /// La munición con la que empieza un arma en la partida (`Powerup_InitWeaponAmmo`): no se crea.
    pub const MUNICION_INICIAL: u16 = 16;
}

/// Una animación del cuerpo visible de LEVEL2P (`BodyAnimDef`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BodyAnim2p {
    /// +0x0: `BODY_*` (1, se queda en el último fotograma; 4, no se cambia hasta que acabe; 8, no
    /// vuelve a empezar).
    pub flags: u32,
    /// +0x4: la animación de pose del modelo del cuerpo.
    pub anim: u16,
    /// +0x8: de qué sale su velocidad (`PlayerBody_AnimSpeed`): de lo que se ha movido en el paso de lado
    /// (1), en vertical (2) o adelante (3), o del giro extra en X, Y o Z (4 a 6); otro, quieta.
    pub speed_kind: i32,
    /// +0xC: el factor de la velocidad (`PlayerCtl.bodySpeedFactors`).
    pub factor: i32,
    /// +0x10: lo que multiplica la velocidad (`>> 10`).
    pub speed_scale: i32,
    /// +0x14: su velocidad (16.16 fotogramas por paso), si es 0 o más; si no, sale del movimiento.
    pub fixed_speed: i32,
}

/// El arma que lleva en la mano el cuerpo visible de LEVEL2P (`BodyWeapon`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BodyWeapon2p {
    /// +0x0: su modelo (hash del `ObjDef`).
    pub model: u32,
    /// +0x4: la articulación en la que va.
    pub joint: i32,
    /// +0x8: su posición en los ejes de la articulación.
    pub offset: [i16; 3],
}

/// Una clase de recogible de LEVEL2P (`PickupKind`, rama `#else`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickupKind2p {
    /// +0x0: tipo de la entidad que la pide (hash).
    pub kind: u32,
    /// +0x4: su modelo (hash del `ObjDef`; `0xFFFFFFFF`, ninguno).
    pub model: u32,
    /// +0xA: [`clase`].
    pub class: u16,
    /// +0xC: parámetro: el de su efecto o, en los de munición, el arma (`WPN_*`).
    pub param: u16,
    /// +0xE: munición que da.
    pub ammo: u16,
    /// +0x18: nombre (`PickupCtl.name`).
    pub name: String,
    /// +0x2C: muestra del banco 0 que dice su nombre (−1, ninguna).
    pub announce: i32,
}

/// Las tablas de `LEVEL2P.BIN`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tables2p {
    /// `g_Weapons` de LEVEL2P (0x8008F920): la misma tabla que la de LEVEL con otros sonidos de disparo y de recarga
    /// y otro daño en varias armas. Sin el texto de la munición.
    pub weapons: Vec<WeaponDef>,
    pub pickups: Vec<PickupKind2p>,
    /// Bajas para ganar y pasos que dura la partida por opción; −1, sin límite.
    pub kill_limits: [i32; NUM_LIMITS],
    pub time_limits: [i32; NUM_LIMITS],
    /// Ruta (desde la carpeta de los personajes, sin `_p1.TAF`) y nombre de cada personaje.
    pub char_files: Vec<String>,
    pub char_names: Vec<String>,
    /// Los archivos de los juegos de armas (`Set1`…), sin extensión.
    pub weapon_sets: Vec<String>,
    /// Las carpetas de los personajes y de los juegos de armas (`DATA\TwoPlayr\…\`).
    pub players_dir: String,
    pub weapons_dir: String,
    /// Los nombres cortos de los potenciadores que duran, por clase (de [`clase::CADENCIA`] a
    /// [`clase::SALTO`]; el de [`clase::CAMBIO_MUNICION`], vacío).
    pub powerup_names: Vec<String>,
    /// «WAITING FOR OPPONENT»: el potenciador que no se puede coger.
    pub refused_text: String,
    /// El formato de una línea del marcador (`%-10s %3ld`), del tiempo que queda
    /// (`TIME     %2lu %02lu`) y el texto de salir al acabar.
    pub score_fmt: String,
    pub time_fmt: String,
    pub press_select: String,
    /// `g_BodyAnims`, por `BANIM_*`.
    pub body_anims: Vec<BodyAnim2p>,
    /// `g_BodyWeapons`, por arma (`WPN_*`).
    pub body_weapons: Vec<BodyWeapon2p>,
    /// Lo que dice la pausa del mando de cada jugador que falta.
    pub insert_controller: [String; 2],
}

impl Tables2p {
    /// Lee las tablas de la imagen de `LEVEL2P.BIN`.
    pub fn read(img: &Image) -> Result<Tables2p, Error> {
        let pickups = (0..NUM_PICKUP_KINDS as u32)
            .map(|i| pickup_kind(img, G_PICKUP_KINDS + i * PICKUP_KIND_SIZE))
            .collect::<Result<_, _>>()?;
        let limits = |at: u32| -> Result<[i32; NUM_LIMITS], Error> {
            let mut out = [0; NUM_LIMITS];
            for (i, o) in out.iter_mut().enumerate() {
                *o = img.u32_at(at + 4 * i as u32)? as i32;
            }
            Ok(out)
        };
        let lista = |at: u32, n: usize| -> Result<Vec<String>, Error> {
            (0..n as u32).map(|i| text(img, at + 4 * i)).collect()
        };
        // Los nombres cortos van en palabras seguidas, en el orden de las clases que duran.
        let mut powerup_names = Vec::new();
        let mut k = 0;
        for c in clase::CADENCIA..=clase::SALTO {
            if c == clase::CAMBIO_MUNICION {
                powerup_names.push(String::new());
            } else {
                powerup_names.push(cadena(img, S_POWERUPS + 4 * k)?);
                k += 1;
            }
        }
        let weapons = (0..NUM_WEAPONS as u32)
            .map(|i| weapon(img, G_WEAPONS_2P + i * WEAPON_SIZE, None))
            .collect::<Result<_, _>>()?;
        Ok(Tables2p {
            weapons,
            pickups,
            kill_limits: limits(G_KILL_LIMITS)?,
            time_limits: limits(G_TIME_LIMITS)?,
            char_files: lista(G_CHAR_FILES, NUM_CHARS)?,
            char_names: lista(G_CHAR_NAMES, NUM_CHARS)?,
            weapon_sets: lista(G_WEAPON_SET_FILES, NUM_WEAPON_SETS)?,
            players_dir: cadena(img, S_PLAYERS_DIR)?,
            weapons_dir: cadena(img, S_WEAPONS_DIR)?,
            powerup_names,
            refused_text: text(img, G_REFUSED_TEXT)?,
            score_fmt: cadena(img, S_SCORE_FMT)?,
            time_fmt: cadena(img, S_TIME_FMT)?,
            press_select: cadena(img, S_PRESS_SELECT)?,
            body_anims: (0..NUM_BODY_ANIMS as u32)
                .map(|i| {
                    let at = G_BODY_ANIMS + i * BODY_ANIM_SIZE;
                    Ok(BodyAnim2p {
                        flags: img.u32_at(at)?,
                        anim: h16(img, at + 4)? as u16,
                        speed_kind: img.u32_at(at + 8)? as i32,
                        factor: img.u32_at(at + 0xC)? as i32,
                        speed_scale: img.u32_at(at + 0x10)? as i32,
                        fixed_speed: img.u32_at(at + 0x14)? as i32,
                    })
                })
                .collect::<Result<_, Error>>()?,
            body_weapons: (0..NUM_WEAPONS as u32)
                .map(|i| {
                    let at = G_BODY_WEAPONS + i * BODY_WEAPON_SIZE;
                    Ok(BodyWeapon2p {
                        model: img.u32_at(at)?,
                        joint: img.u32_at(at + 4)? as i32,
                        offset: [h16(img, at + 8)?, h16(img, at + 0xA)?, h16(img, at + 0xC)?],
                    })
                })
                .collect::<Result<_, Error>>()?,
            insert_controller: [
                cadena(img, S_INSERT_CONTROLLER[0])?,
                cadena(img, S_INSERT_CONTROLLER[1])?,
            ],
        })
    }

    /// La clase de recogible de una entidad por su tipo (`Pickup_FindKind`).
    pub fn pickup(&self, kind: u32) -> Option<&PickupKind2p> {
        self.pickups.iter().find(|p| p.kind == kind)
    }

    /// El nombre corto del potenciador de la clase `c` (vacío si no tiene).
    pub fn powerup_name(&self, c: u16) -> &str {
        usize::from(c)
            .checked_sub(usize::from(clase::CADENCIA))
            .and_then(|i| self.powerup_names.get(i))
            .map_or("", String::as_str)
    }
}

fn pickup_kind(img: &Image, at: u32) -> Result<PickupKind2p, Error> {
    let h = |o: u32| h16(img, at + o).map(|v| v as u16);
    let name = cadena(img, at + 0x18)?;
    Ok(PickupKind2p {
        kind: img.u32_at(at)?,
        model: img.u32_at(at + 4)?,
        class: h(0xA)?,
        param: h(0xC)?,
        ammo: h(0xE)?,
        // `name[0x14]` no siempre acaba en 0 dentro de sus 20 bytes («GERMAN GRENADE AMMO» los
        // llena): se corta ahí.
        name: name.chars().take(0x14).collect(),
        announce: img.u32_at(at + 0x2C)? as i32,
    })
}

/// Formatea una línea del marcador (`s_NameScoreFmt`, `%-10s %3ld`): el nombre a la izquierda en 10
/// columnas y las bajas a la derecha en 3.
pub fn linea_marcador(nombre: &str, bajas: i32) -> String {
    format!("{nombre:<10} {bajas:>3}")
}

/// Formatea el tiempo que queda (`s_TimeFmt`, `TIME     %2lu %02lu`).
pub fn linea_tiempo(minutos: u32, segundos: u32) -> String {
    format!("TIME     {minutos:>2} {segundos:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatos_del_marcador() {
        assert_eq!(linea_marcador("JIMMY", 3), "JIMMY        3");
        assert_eq!(linea_marcador("VON BRAUN", -1), "VON BRAUN   -1");
        assert_eq!(linea_tiempo(2, 5), "TIME      2 05");
    }
}
