//! Tablas de armas y de recogibles de `LEVEL.BIN`: datos del overlay, no de los `.BSD`.
//!
//! - `g_Weapons` (0x80093640): 13 `WeaponDef` de 0x44 bytes (`level.h:3387`; research Z11, AQ3).
//! - `g_PickupKinds` (0x8009E8E8): 20 `PickupKind` de 0x14 bytes (`level.h:2091`; `pickup.c`).
//! - Los textos de munición y de salud (`g_AmmoText0`…`12`, `g_CanteenText`…): punteros a cadenas,
//!   que `Weapons_SetAmmoText` (0x800469E0) copia a `WeaponDef.ammoText` al arrancar.
//!
//! - `g_EnemyWeapons` (0x80097FF0): 4 `EnemyWeapon` de 0x30 (`level.h:2827`; `Enemy_Fire`).
//! - `g_AttachmentDefs` (0x800980B0): 3 `AttachmentDef` de 0x3C, arma, casco y granada de un
//!   soldado (`level.h:2849`; `Enemy_SetAttachments`).
//! - `g_ScriptTexts` (0x80098188): 294 punteros a los textos de los guiones (`ShowScriptText`).
//!
//! Se leen de la imagen del overlay con [`Image`]; en la de LEVEL2P las direcciones son otras y no
//! se leen aquí.

use crate::Error;
use crate::exe::Image;
use crate::reader::cstr;

/// `g_Weapons` en LEVEL.
pub const G_WEAPONS: u32 = 0x8009_3640;
/// Armas de la tabla (`WPN_*`).
pub const NUM_WEAPONS: usize = 13;
pub(crate) const WEAPON_SIZE: u32 = 0x44;
/// `g_PickupKinds` en LEVEL.
pub const G_PICKUP_KINDS: u32 = 0x8009_E8E8;
/// Clases de recogible (`Pickup_FindKind` busca en 0x14).
pub const NUM_PICKUP_KINDS: usize = 20;
const PICKUP_KIND_SIZE: u32 = 0x14;
/// Punteros a los textos de munición de cada arma (`Weapons_SetAmmoText`; el del 7 va aparte).
const G_AMMO_TEXTS: [u32; NUM_WEAPONS] = [
    0x8009_E834,
    0x8009_E838,
    0x8009_E83C,
    0x8009_E840,
    0x8009_E844,
    0x8009_E848,
    0x8009_E84C,
    0x8009_E870,
    0x8009_E850,
    0x8009_E854,
    0x8009_E858,
    0x8009_E85C,
    0x8009_E860,
];
/// `g_CanteenText`, `g_FirstAidText`, `g_SurgeonPackText` (`HealthPickup_OnTouch`).
const G_HEALTH_TEXTS: [u32; 3] = [0x8009_E864, 0x8009_E868, 0x8009_E86C];
/// Las imágenes de fin de nivel (`Level_ShowEndScreen`): victoria, éxito, fracaso y vuelta al menú.
const S_FIN: [u32; 4] = [0x8003_C620, 0x8003_C630, 0x8003_C640, 0x8003_C650];
/// Los textos del menú de pausa (`Pause_Update`), en el orden de [`Pausa`].
const S_PAUSA: [u32; 12] = [
    0x8003_C524, // s_Paused
    0x8003_C52C, // s_MissionObjectives
    0x8003_C540, // s_TotalEnemiesNeutralized
    0x8003_C560, // s_XToAcceptStartToContinue
    0x8003_C584, // s_InsertController1
    0x8003_C5AC, // s_Dollar
    0x8003_C5B0, // s_Hash
    0x8003_C5B4, // s_Continue
    0x8003_C5C0, // s_Quit
    0x8003_C5C8, // s_AreYouSure
    0x8003_C5D8, // s_Yes
    0x8003_C5DC, // s_No
];
/// `g_FontU` y `g_FontV`: u y v de cada letra de la fuente del HUD, desde el carácter 0x21 (`Text_Draw`).
const G_FONT_U: u32 = 0x8009_9ED4;
const G_FONT_V: u32 = 0x8009_9F10;
/// Letras de la fuente: de 0x21 (`!`) a 0x5C (`\`).
pub const FONT_CHARS: usize = 60;
/// `g_HitQuadV0`…`2`: los tres vértices (`SVECTOR`) de la aguja del HUD (`HitIndicator_SetQuad`).
const G_HIT_QUAD_V: u32 = 0x8009_A5A0;
/// `g_EnemyWeapons` en LEVEL.
pub const G_ENEMY_WEAPONS: u32 = 0x8009_7FF0;
pub const NUM_ENEMY_WEAPONS: usize = 4;
const ENEMY_WEAPON_SIZE: u32 = 0x30;
/// `g_AttachmentDefs` en LEVEL.
pub const G_ATTACHMENT_DEFS: u32 = 0x8009_80B0;
pub const NUM_ATTACHMENTS: usize = 3;
const ATTACHMENT_SIZE: u32 = 0x3C;
/// `g_ScriptTexts` en LEVEL.
pub const G_SCRIPT_TEXTS: u32 = 0x8009_8188;
pub const NUM_SCRIPT_TEXTS: usize = 294;
/// `k_VabPitch` en LEVEL: el tono de la SPU de cada nota (`SoundBank_TonePitch` la lee en la nota
/// central + 4).
pub const K_VAB_PITCH: u32 = 0x8009_0FD0;
pub const NUM_VAB_PITCH: usize = 132;
/// Longitud máxima que se lee de un texto.
const MAX_TEXT: usize = 64;

/// Números de arma (`WPN_*`, `level.h`).
pub mod wpn {
    pub const PISTOL: usize = 0;
    pub const SMG: usize = 1;
    pub const BAZOOKA: usize = 2;
    pub const GRENADE: usize = 3;
    pub const SHOTGUN: usize = 4;
    pub const SNIPER: usize = 5;
    pub const THOMPSON: usize = 6;
    pub const SALUTE: usize = 7;
    pub const COLT45: usize = 8;
    pub const SILENCER: usize = 9;
    pub const GERMAN_GRENADE: usize = 10;
    pub const BAR: usize = 11;
    pub const GARAND: usize = 12;
}

/// Bits de [`WeaponDef::flags`] (`WEAPON_*`).
pub mod weapon_flags {
    /// Sin cargador ni recarga.
    pub const NO_CLIP: u16 = 0x1;
    /// `Projectile_Create` retrasa el proyectil tres cuartos de la distancia de la boca al cuerpo.
    pub const PULL_BACK: u16 = 0x2;
    /// La que se lleva si ninguna otra tiene munición (`Player_Restart`).
    pub const LAST_RESORT: u16 = 0x8;
    /// El disparo no lo oyen los enemigos y no suenan los casquillos.
    pub const QUIET: u16 = 0x10;
}

/// Un sonido de la tabla: muestra y banco (negativo, el del modelo; muestra −1, ninguno).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponSound {
    pub snd: i16,
    pub bank: i16,
}

/// Un arma del jugador (`WeaponDef`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeaponDef {
    /// +0x0: id del ObjDef del arma en primera persona.
    pub def_id: u32,
    /// +0x4: fotogramas entre disparos; positivo, automática (dispara con el botón mantenido).
    pub fire_delay: i16,
    /// +0x6: munición con la que empieza el nivel (0xFFFF en la tabla: la pone el nivel).
    pub ammo: u16,
    /// +0x8: máximo de la reserva (0 en las `NO_CLIP`).
    pub ammo_max: i16,
    /// +0xA: balas del cargador.
    pub clip_size: i16,
    /// +0xC, +0xE: articulaciones de atrás y de la boca del cañón si el modelo no trae esqueleto.
    pub rear_joint: i16,
    pub tip_joint: i16,
    /// +0x14…+0x22: disparo, sacar, guardar y recargar.
    pub fire_snd: WeaponSound,
    pub draw_snd: WeaponSound,
    pub holster_snd: WeaponSound,
    pub reload_snd: WeaponSound,
    /// +0x28: distinto de 0, acerca la vista al apuntar.
    pub aim_zoom: i16,
    /// +0x2A: [`weapon_flags`].
    pub flags: u16,
    /// +0x2C: daño de cada bala (16.16).
    pub damage: i32,
    /// +0x34: articulación del fogonazo.
    pub flash_joint: u16,
    /// +0x36: posición del fogonazo en el modelo.
    pub flash_pos: [i16; 3],
    /// Texto al recoger su munición (`g_AmmoText*`).
    pub ammo_text: String,
}

/// Qué da un recogible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickupEffect {
    /// Salud: 0 cantimplora, 1 botiquín, 2 botiquín grande (`HealthPickup_Init`).
    Health(u8),
    /// Munición del arma ([`wpn`]); la cantidad sale de la entidad (`Pickup_InitAmount`).
    Ammo(u8),
    /// Manda un mensaje a los guiones al tocarlo (`MsgPickup_OnTouch`, clases 15–19).
    Message,
}

/// Una clase de recogible (`PickupKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickupKind {
    /// +0x0: tipo de la entidad que la pide (hash del nombre; `EntityDefPickup`).
    pub kind: u32,
    /// +0x4: su modelo (hash del ObjDef); `0xFFFFFFFF`, ninguno.
    pub model: u32,
    pub effect: PickupEffect,
}

/// Tipo de proyectil del cohete de un enemigo (`EnemyWeapon.kind`; el resto, bala).
pub const ENEMY_ROCKET: i32 = 0x1773;

/// Un arma de soldado (`EnemyWeapon`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnemyWeapon {
    /// +0x0: modelo del arma; `Enemy_Create` elige el arma por él.
    pub model: u32,
    /// +0x4: [`ENEMY_ROCKET`] o bala.
    pub kind: i32,
    /// +0x8, +0xC: puntos de atrás y de la boca del cañón (articulaciones del modelo del arma).
    pub barrel_rear: i32,
    pub barrel_tip: i32,
    /// +0x10…+0x24: espera entre disparos, disparos por ráfaga y espera entre ráfagas, con su azar.
    pub shot_wait: u8,
    pub shot_wait_rnd: i32,
    pub burst: u8,
    pub burst_rnd: i32,
    pub pause: u8,
    pub pause_rnd: i32,
    /// +0x28: sonido del disparo (muestra y banco; negativos, ninguno o el del modelo).
    pub snd: i32,
    pub snd_bank: i32,
}

/// Una pieza suelta de un soldado (`AttachmentDef`): arma, casco o granada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttachmentDef {
    /// +0x0: pasos que dura suelta.
    pub life: i32,
    pub max_bounces: i32,
    pub friction: i32,
    /// +0xC: gravedad (16.16).
    pub gravity: i32,
    /// +0x10: velocidad horizontal al soltarla (16.16; −1, la que llevaba).
    pub speed: i32,
    pub vel_y: i32,
    /// +0x1C: giro al azar por paso, como mucho.
    pub spin: i32,
    /// +0x20: modelo que pasa a tener (0, el mismo).
    pub model: u32,
    /// +0x24: sonido al caer (−1, ninguno), su azar y su banco (negativo, el del modelo).
    pub sound: i32,
    pub sound_rnd: i32,
    pub sound_bank: i32,
    /// +0x30: ángulo en el que se queda.
    pub rest_rot: [i32; 3],
}

/// Las tablas de LEVEL que usan las armas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tables {
    pub weapons: Vec<WeaponDef>,
    pub pickups: Vec<PickupKind>,
    /// Textos de la cantimplora, el botiquín y el botiquín grande.
    pub health_texts: [String; 3],
    /// u y v de cada letra de la fuente del HUD, desde `!` ([`FONT_CHARS`]).
    pub font_u: Vec<u8>,
    pub font_v: Vec<u8>,
    /// Los vértices de la aguja del HUD, que se giran con el rumbo y se proyectan a 400.
    pub needle: [[i16; 3]; 3],
    /// Las armas de los soldados.
    pub enemy_weapons: Vec<EnemyWeapon>,
    /// Arma, casco y granada de un soldado al soltarse.
    pub attachments: Vec<AttachmentDef>,
    /// Los textos de los guiones por número (vacío donde el puntero no apunta a la imagen).
    pub script_texts: Vec<String>,
    /// Los textos del menú de pausa, por [`Pausa`].
    pub pause_texts: Vec<String>,
    /// Las rutas de las imágenes de fin de nivel: victoria, éxito, fracaso y vuelta al menú.
    pub end_tims: Vec<String>,
    /// El tono de la SPU de cada nota ([`K_VAB_PITCH`]; 0x1000 donde no se puede leer).
    pub vab_pitch: Vec<u16>,
}

impl Tables {
    /// Lee las tablas de la imagen de `LEVEL.BIN`.
    pub fn read(img: &Image) -> Result<Tables, Error> {
        let weapons = (0..NUM_WEAPONS)
            .map(|i| {
                weapon(
                    img,
                    G_WEAPONS + i as u32 * WEAPON_SIZE,
                    Some(G_AMMO_TEXTS[i]),
                )
            })
            .collect::<Result<_, _>>()?;
        let pickups = (0..NUM_PICKUP_KINDS)
            .map(|i| pickup_kind(img, i))
            .collect::<Result<_, _>>()?;
        let [a, b, c] = G_HEALTH_TEXTS;
        Ok(Tables {
            weapons,
            pickups,
            health_texts: [text(img, a)?, text(img, b)?, text(img, c)?],
            font_u: bytes(img, G_FONT_U, FONT_CHARS)?,
            font_v: bytes(img, G_FONT_V, FONT_CHARS)?,
            needle: [0, 1, 2].map(|i| {
                let at = G_HIT_QUAD_V + 8 * i;
                [h16(img, at), h16(img, at + 2), h16(img, at + 4)].map(|r| r.unwrap_or(0))
            }),
            enemy_weapons: (0..NUM_ENEMY_WEAPONS as u32)
                .map(|i| enemy_weapon(img, G_ENEMY_WEAPONS + i * ENEMY_WEAPON_SIZE))
                .collect::<Result<_, _>>()?,
            attachments: (0..NUM_ATTACHMENTS as u32)
                .map(|i| attachment(img, G_ATTACHMENT_DEFS + i * ATTACHMENT_SIZE))
                .collect::<Result<_, _>>()?,
            script_texts: (0..NUM_SCRIPT_TEXTS as u32)
                .map(|i| text(img, G_SCRIPT_TEXTS + 4 * i).unwrap_or_default())
                .collect(),
            pause_texts: S_PAUSA
                .iter()
                .map(|&a| cadena(img, a).unwrap_or_default())
                .collect(),
            end_tims: S_FIN
                .iter()
                .map(|&a| cadena(img, a).unwrap_or_default())
                .collect(),
            vab_pitch: (0..NUM_VAB_PITCH as u32)
                .map(|i| h16(img, K_VAB_PITCH + 2 * i).map_or(0x1000, |v| v as u16))
                .collect(),
        })
    }

    /// La clase de recogible de una entidad por su tipo (`Pickup_FindKind`).
    pub fn pickup(&self, kind: u32) -> Option<&PickupKind> {
        self.pickups.iter().find(|p| p.kind == kind)
    }

    /// El arma cuyo modelo en primera persona es `def_id`.
    pub fn weapon_by_def(&self, def_id: u32) -> Option<usize> {
        self.weapons.iter().position(|w| w.def_id == def_id)
    }
}

pub(crate) fn h16(img: &Image, addr: u32) -> Result<i16, Error> {
    let w = img.u32_at(addr & !3)?;
    Ok(if addr & 2 != 0 {
        (w >> 16) as i16
    } else {
        w as i16
    })
}

/// `n` bytes desde `addr`.
fn bytes(img: &Image, addr: u32, n: usize) -> Result<Vec<u8>, Error> {
    (0..n as u32)
        .map(|i| {
            let a = addr + i;
            img.u32_at(a & !3).map(|w| (w >> (8 * (a & 3))) as u8)
        })
        .collect()
}

fn sound(img: &Image, addr: u32) -> Result<WeaponSound, Error> {
    Ok(WeaponSound {
        snd: h16(img, addr)?,
        bank: h16(img, addr + 2)?,
    })
}

/// La cadena a la que apunta el puntero de `addr`.
/// Los textos de [`Tables::pause_texts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pausa {
    Pausado,
    Objetivos,
    Bajas,
    Ayuda,
    Mando,
    Casilla,
    Marca,
    Continuar,
    Salir,
    Seguro,
    Si,
    No,
}

/// La cadena que empieza en `addr`.
pub(crate) fn cadena(img: &Image, addr: u32) -> Result<String, Error> {
    let off = img
        .offset(addr)
        .ok_or_else(|| Error::bad(0, format!("texto en 0x{addr:08X} fuera de la imagen")))?;
    let end = (off + MAX_TEXT).min(img.bytes.len());
    Ok(cstr(&img.bytes[off..end]))
}

/// La cadena a la que apunta la palabra de `addr`.
pub(crate) fn text(img: &Image, addr: u32) -> Result<String, Error> {
    let p = img.u32_at(addr)?;
    let off = img
        .offset(p)
        .ok_or_else(|| Error::bad(0, format!("texto en 0x{p:08X} fuera de la imagen")))?;
    let end = (off + MAX_TEXT).min(img.bytes.len());
    Ok(cstr(&img.bytes[off..end]))
}

/// El `WeaponDef` en `at`, con el texto de su munición en el puntero `ammo_text` (sin él, vacío).
pub(crate) fn weapon(img: &Image, at: u32, ammo_text: Option<u32>) -> Result<WeaponDef, Error> {
    let h = |o: u32| h16(img, at + o);
    Ok(WeaponDef {
        def_id: img.u32_at(at)?,
        fire_delay: h(4)?,
        ammo: h(6)? as u16,
        ammo_max: h(8)?,
        clip_size: h(0xA)?,
        rear_joint: h(0xC)?,
        tip_joint: h(0xE)?,
        fire_snd: sound(img, at + 0x14)?,
        draw_snd: sound(img, at + 0x18)?,
        holster_snd: sound(img, at + 0x1C)?,
        reload_snd: sound(img, at + 0x20)?,
        aim_zoom: h(0x28)?,
        flags: h(0x2A)? as u16,
        damage: img.u32_at(at + 0x2C)? as i32,
        flash_joint: h(0x34)? as u16,
        flash_pos: [h(0x36)?, h(0x38)?, h(0x3A)?],
        ammo_text: match ammo_text {
            Some(a) => text(img, a)?,
            None => String::new(),
        },
    })
}

fn enemy_weapon(img: &Image, at: u32) -> Result<EnemyWeapon, Error> {
    let w = |o: u32| img.u32_at(at + o).map(|v| v as i32);
    let b = |o: u32| img.u32_at(at + o).map(|v| v as u8);
    Ok(EnemyWeapon {
        model: img.u32_at(at)?,
        kind: w(4)?,
        barrel_rear: w(8)?,
        barrel_tip: w(0xC)?,
        shot_wait: b(0x10)?,
        shot_wait_rnd: w(0x14)?,
        burst: b(0x18)?,
        burst_rnd: w(0x1C)?,
        pause: b(0x20)?,
        pause_rnd: w(0x24)?,
        snd: w(0x28)?,
        snd_bank: w(0x2C)?,
    })
}

fn attachment(img: &Image, at: u32) -> Result<AttachmentDef, Error> {
    let w = |o: u32| img.u32_at(at + o).map(|v| v as i32);
    Ok(AttachmentDef {
        life: w(0)?,
        max_bounces: w(4)?,
        friction: w(8)?,
        gravity: w(0xC)?,
        speed: w(0x10)?,
        vel_y: w(0x14)?,
        spin: w(0x1C)?,
        model: img.u32_at(at + 0x20)?,
        sound: w(0x24)?,
        sound_rnd: w(0x28)?,
        sound_bank: w(0x2C)?,
        rest_rot: [w(0x30)?, w(0x34)?, w(0x38)?],
    })
}

impl Tables {
    /// El arma de soldado cuyo modelo es `model` (`Enemy_Create`).
    pub fn enemy_weapon_by_model(&self, model: u32) -> Option<usize> {
        self.enemy_weapons.iter().position(|w| w.model == model)
    }
}

fn pickup_kind(img: &Image, i: usize) -> Result<PickupKind, Error> {
    let at = G_PICKUP_KINDS + i as u32 * PICKUP_KIND_SIZE;
    let weapon = h16(img, at + 0xA)?;
    // `HealthPickup_Init` reparte la salud por clase 0, 1 y 2; las de munición llevan su arma.
    let effect = if (0..NUM_WEAPONS as i16).contains(&weapon) {
        PickupEffect::Ammo(weapon as u8)
    } else if i < 3 {
        PickupEffect::Health(i as u8)
    } else {
        PickupEffect::Message
    };
    Ok(PickupKind {
        kind: img.u32_at(at)?,
        model: img.u32_at(at + 4)?,
        effect,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exe::OVERLAY_BASE;

    /// Una imagen de overlay sintética con una entrada de cada tabla y sus textos.
    fn imagen() -> Vec<u8> {
        let mut d = vec![0u8; (0x8009_E900 - OVERLAY_BASE) as usize + 0x200];
        let off = |a: u32| (a - OVERLAY_BASE) as usize;
        let mut w32 = |a: u32, v: u32| d[off(a)..off(a) + 4].copy_from_slice(&v.to_le_bytes());
        // Textos: todos apuntan a «SMG ROUNDS» en 0x8009E9F0.
        for a in G_AMMO_TEXTS.iter().chain(&G_HEALTH_TEXTS) {
            w32(*a, 0x8009_E9F0);
        }
        // Arma 1 (SMG).
        let a = G_WEAPONS + WEAPON_SIZE;
        w32(a, 0x6138_B27C);
        w32(a + 4, 0xFFFF_0004);
        w32(a + 8, 0x0020_03E7);
        w32(a + 0x28, 0x0008_0001);
        w32(a + 0x2C, 0x0001_3333);
        // Recogibles: 0 salud, 4 munición del arma 1, 15 mensaje.
        let p = |i: u32| G_PICKUP_KINDS + i * PICKUP_KIND_SIZE;
        for i in 0..NUM_PICKUP_KINDS as u32 {
            w32(p(i) + 8, 0xFFFF_0018);
        }
        w32(p(0), 0x6C8F_8AA8);
        w32(p(4), 0x9C57_B5EF);
        w32(p(4) + 8, 0x0001_0018);
        // Arma de soldado 0, casco y un texto de guion.
        w32(G_ENEMY_WEAPONS, 0x808C_B720);
        w32(G_ENEMY_WEAPONS + 0x10, 4);
        w32(G_ENEMY_WEAPONS + 0x18, 32);
        w32(G_ATTACHMENT_DEFS + ATTACHMENT_SIZE + 0x10, 10 << 16);
        w32(G_SCRIPT_TEXTS + 4, 0x8009_E9F0);
        d[off(0x8009_E9F0)..off(0x8009_E9F0) + 11].copy_from_slice(b"SMG ROUNDS\0");
        d
    }

    #[test]
    fn tablas() {
        let d = imagen();
        let img = Image {
            base: OVERLAY_BASE,
            bytes: &d,
        };
        let t = Tables::read(&img).unwrap();
        let smg = &t.weapons[wpn::SMG];
        assert_eq!(smg.def_id, 0x6138_B27C);
        assert_eq!((smg.fire_delay, smg.ammo, smg.ammo_max), (4, 0xFFFF, 999));
        assert_eq!((smg.clip_size, smg.aim_zoom, smg.flags), (32, 1, 8));
        assert_eq!(smg.damage, 0x1_3333);
        assert_eq!(smg.ammo_text, "SMG ROUNDS");
        assert_eq!(t.weapon_by_def(0x6138_B27C), Some(wpn::SMG));
        assert_eq!(t.pickups[0].effect, PickupEffect::Health(0));
        assert_eq!(t.pickup(0x9C57_B5EF).unwrap().effect, PickupEffect::Ammo(1));
        assert_eq!(t.pickups[15].effect, PickupEffect::Message);
        assert_eq!(t.health_texts[2], "SMG ROUNDS");
        assert_eq!(t.enemy_weapon_by_model(0x808C_B720), Some(0));
        assert_eq!(
            (t.enemy_weapons[0].shot_wait, t.enemy_weapons[0].burst),
            (4, 32)
        );
        assert_eq!(t.attachments[1].speed, 10 << 16);
        assert_eq!(t.script_texts[1], "SMG ROUNDS");
        assert_eq!(t.script_texts.len(), NUM_SCRIPT_TEXTS);
    }

    #[test]
    fn fuera_de_la_imagen() {
        let img = Image {
            base: OVERLAY_BASE,
            bytes: &[0; 0x100],
        };
        assert!(Tables::read(&img).is_err());
    }
}
