//! Los sucesos de sonido (`Sound_Play`; `sound.c`, `docs/motor/sonido.md` del decomp).
//!
//! La simulación no suena: deja en [`crate::Mundo::sonidos`] lo que pide sonar en cada paso, con su
//! banco, su muestra, quién lo emite y dónde, y quien dibuja el mundo lo mezcla. Lo único del sonido
//! que cambia la partida es que los soldados oyen (`QRY_HEARS`): para eso la simulación guarda los
//! sonidos con posición de los últimos pasos ([`Oido`]), sin depender de las voces de nadie.
//!
//! Divergencias: aquí siempre hay voz libre (el original tiene 23 y, sin ninguna, el sonido no
//! suena ni se oye), y el azar del tono y del volumen lo pone quien suena con el suyo (el original lo
//! saca del mismo `rand` que la partida).

use serde::{Deserialize, Serialize};

use crate::entidad::Handle;
use crate::escenario::Escenario;
use crate::fijo::Vec3Fx;

/// Muestras del banco 0 con número fijo (`SND0_*`).
pub mod snd0 {
    pub const REBOTE: i16 = 0x0;
    pub const EXPLOSION_A: i16 = 0x9;
    pub const EXPLOSION_B: i16 = 0xA;
    /// El trueno de los relámpagos (`Sky_FillGradientAlt`).
    pub const TRUENO: i16 = 0xB;
    pub const CARNE_A: i16 = 0xC;
    pub const CASQUILLO_A: i16 = 0x10;
    pub const DOLOR_A: i16 = 0x1B;
    pub const MUNICION: i16 = 0x20;
    pub const CULATAZO: i16 = 0x22;
    pub const CASCO: i16 = 0x23;
    pub const CABEZA: i16 = 0x25;
    pub const ENTRADA_M9L4: i16 = 0x51;
}

/// Banderas de una voz (`VOICE_*`).
pub mod voz {
    /// Sin posición: ni cambia con la distancia ni la oyen.
    pub const PLANO: u8 = 0x1;
    /// No la oyen los soldados.
    pub const CALLADO: u8 = 0x2;
    /// Empieza a un volumen plano, la cuarta parte del pedido en cada lado, y pasa a sonar con su
    /// posición en el siguiente cálculo del volumen (la orden 2 con `b & 3`, `AnimCmd_PlaySound`).
    pub const PLANO_AL_EMPEZAR: u8 = 0x4;
    /// Con [`PLANO_AL_EMPEZAR`], cada lado al azar hasta esa cuarta parte (`b & 2`).
    pub const PLANO_AL_AZAR: u8 = 0x8;
    /// Por la voz 0, la de la música (`PlaySfx0`), que `Sound_Update`, `Sound_FadeOutObj` y `QRY_HEARS` no miran: no
    /// la apaga nadie, no cambia de volumen y no la oyen los soldados. No es de `VOICE_*`: la pone el port.
    pub const APARTE: u8 = 0x10;
}

/// Pasos que un sonido se puede oír (`voice->age < 0x3C`) y que se tiene por voz de quien lo
/// emite (`SYS_TALKING`: `age < 0x78`).
pub const PASOS_OIDO: u8 = 0x3C;
pub const PASOS_VOZ: u32 = 0x78;

/// Un sonido que empieza en este paso (los argumentos de `Sound_Play`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Sonido {
    /// Banco (0–7) y muestra.
    pub banco: i16,
    pub muestra: i16,
    /// Quién suena: la voz le sigue mientras suena.
    pub emisor: Option<Handle>,
    /// Dónde, en unidades del mundo.
    pub pos: [i32; 3],
    /// Volumen y su azar (16.16: `0x20000` es el máximo de la voz), tono y su azar (16.16).
    pub volumen: i32,
    pub volumen_azar: i32,
    pub tono: i32,
    pub tono_azar: i32,
    pub bucle: bool,
    /// Curva de la distancia (0–3).
    pub alcance: u8,
    /// [`voz`].
    pub banderas: u8,
    /// La voz en bucle de un guion ([`crate::Mundo::bucles`]): calla cuando sale de la lista; 0,
    /// ninguna.
    pub bucle_guion: i32,
}

impl Sonido {
    /// Un sonido de `emisor` en `pos` con el tono normal y sin azar.
    pub fn new(
        banco: i16,
        muestra: i16,
        emisor: Option<Handle>,
        pos: Vec3Fx,
        volumen: i32,
    ) -> Self {
        Self {
            banco,
            muestra,
            emisor,
            pos: [pos.x.0 >> 16, pos.y.0 >> 16, pos.z.0 >> 16],
            volumen,
            volumen_azar: 0,
            tono: 0x1_0000,
            tono_azar: 0,
            bucle: false,
            alcance: 0,
            banderas: 0,
            bucle_guion: 0,
        }
    }

    pub fn tono(self, tono: i32, azar: i32) -> Self {
        Self {
            tono,
            tono_azar: azar,
            ..self
        }
    }

    pub fn alcance(self, alcance: u8) -> Self {
        Self { alcance, ..self }
    }

    pub fn banderas(self, banderas: u8) -> Self {
        Self { banderas, ..self }
    }
}

/// Pasos en que se apagan las voces del jugador al sacar un arma (`Sound_FadeOutObj(obj, 0xA)`,
/// `Player_SelectWeapon`, player.c:1859).
pub const PASOS_FUNDIDO_ARMA: u8 = 0xA;

/// Las voces de un objeto que se apagan poco a poco (`Sound_FadeOutObj`, sound.c:447-459): las que ya
/// sonaban y, de las que empiezan en este paso ([`crate::Mundo::sonidos`]), las `antes` primeras que son
/// suyas. Quien suena les quita volumen cada paso y las calla al acabar ([`crate::Mundo::fundidos`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fundido {
    pub emisor: Handle,
    /// Pasos que dura (`fadeOut`, `fadeOutLen`).
    pub pasos: u8,
    pub antes: usize,
}

/// Un sonido que los soldados pueden oír: de quién, dónde y cuántos pasos lleva.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Oido {
    pub emisor: Option<Handle>,
    pub pos: [i32; 3],
    pub edad: u8,
    /// Hasta cuándo se oye: 60 pasos o lo que suena la muestra si es menos.
    pub vida: u8,
}

/// El banco de un sonido: el suyo o, negativo, el del modelo.
pub fn banco(banco: i32, del_modelo: i32) -> i16 {
    if banco < 0 { del_modelo } else { banco }.clamp(-1, 0x7FFF) as i16
}

impl crate::Mundo {
    /// Empieza un sonido; si tiene posición y no es callado ni en bucle, los soldados lo pueden oír.
    pub(crate) fn sonar(&mut self, esc: &Escenario, s: Sonido) {
        let pasos = esc.duracion(s.banco, s.muestra, s.tono);
        if pasos == 0 {
            return;
        }
        if !s.bucle && s.banderas & (voz::PLANO | voz::CALLADO | voz::APARTE) == 0 {
            self.oidos.push(Oido {
                emisor: s.emisor,
                pos: s.pos,
                edad: 0,
                vida: pasos.min(u32::from(PASOS_OIDO)) as u8,
            });
        }
        self.sonidos.push(s);
    }

    /// `Sound_FadeOutObj(obj, pasos)` (sound.c:447-459): las voces de `h` que suenan, las de este paso
    /// incluidas, se apagan en `pasos` pasos ([`Fundido`]); `Sound_Update` mata la voz cuando la cuenta
    /// llega a 0 (sound.c:136-138, `Sound_KillVoice`), y desde el paso siguiente los soldados ya no la oyen
    /// (`QRY_HEARS` mira que la voz suene, anim_cmd.c:1109): lo que se oye de `h` dura como mucho `pasos`
    /// pasos más.
    pub fn fundir_voces(&mut self, h: Handle, pasos: u8) {
        self.fundidos.push(Fundido {
            emisor: h,
            pasos,
            antes: self.sonidos.len(),
        });
        for o in self.oidos.iter_mut().filter(|o| o.emisor == Some(h)) {
            o.vida = o.vida.min(o.edad.saturating_add(pasos));
        }
    }

    /// Al empezar el paso: fuera los sonidos del anterior; los que se oyen siguen a quien los emite y
    /// envejecen; y los casquillos que tocan (`DelayedSound_Update`).
    pub fn paso_sonidos(&mut self, esc: &Escenario) {
        self.sonidos.clear();
        for o in &mut self.oidos {
            o.edad = o.edad.saturating_add(1);
            if let Some(e) = o.emisor.and_then(|h| self.entidades.get(h)) {
                o.pos = [e.pos.x.0 >> 16, e.pos.y.0 >> 16, e.pos.z.0 >> 16];
            }
        }
        self.oidos.retain(|o| o.edad < o.vida);
        let mut k = 0;
        while k < self.casquillos.len() {
            let c = &mut self.casquillos[k];
            c.0 = c.0.saturating_sub(1);
            if c.0 > 0 {
                k += 1;
                continue;
            }
            // Suena desde su propio objeto, quieto donde se disparó.
            let (_, pos, tono) = self.casquillos.remove(k);
            let muestra = snd0::CASQUILLO_A | (self.rand.rand() & 1) as i16;
            self.sonar(
                esc,
                Sonido::new(0, muestra, None, pos, 0xCCCC).tono(tono, 0x199B),
            );
        }
    }

    /// `InitNewLife`: en la misión 9, nivel 4, el sonido de entrada desde el jugador al empezar el
    /// nivel y cada vida (`PlaySfx0(0, SND0_M9L4_START, g_pPlayerObj, 0x10000, …)`). Suena con lo que
    /// pide el mundo recién hecho, por la voz 0 ([`voz::APARTE`]): sacar el arma en el primer paso no lo apaga.
    pub fn sonar_entrada(&mut self, esc: &Escenario) {
        if esc.mision != 9 || esc.nivel != 4 {
            return;
        }
        let Some(h) = self.jugadores.first().map(|j| j.entidad) else {
            return;
        };
        let Some(pos) = self.entidades.get(h).map(|e| e.pos) else {
            return;
        };
        self.sonar(
            esc,
            Sonido::new(0, snd0::ENTRADA_M9L4, Some(h), pos, 0x1_0000).banderas(voz::APARTE),
        );
    }

    /// `DelayedSound_Create`: el casquillo suena de 8 a 23 pasos después (como mucho 5 a la vez).
    pub fn casquillo(&mut self, pos: Vec3Fx, tono: i32) {
        if self.casquillos.len() >= 5 {
            return;
        }
        let pasos = 8 + (self.rand.rand() & 0xF) as u8;
        self.casquillos.push((pasos, pos, tono));
    }
}

impl Escenario {
    /// Pasos que suena la muestra `muestra` del banco `banco` con el tono `tono` (16.16); 0, no suena
    /// (banco fuera de 0–7 o sin cargar, muestra que no existe o demasiado corta).
    pub fn duracion(&self, banco: i16, muestra: i16, tono: i32) -> u32 {
        let (Ok(b), Ok(m)) = (usize::try_from(banco), usize::try_from(muestra)) else {
            return 0;
        };
        if b >= 8 {
            return 0;
        }
        let Some(&d) = self.duraciones.get(b).and_then(|v| v.get(m)) else {
            return 0;
        };
        if d == 0 {
            return 0;
        }
        let tono = i64::from(tono.max(1));
        ((i64::from(d) << 16) / tono).clamp(1, 0xFFFF) as u32
    }
}
