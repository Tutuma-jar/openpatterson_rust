//! La partida entre jugadores de LEVEL2P (`level2p/powerup.c`, `level2p/player.c` y
//! `level2p/main_loop.c`): las bajas, los límites y el fin de la partida, los potenciadores, lo que
//! suelta el que muere, la reaparición en un punto de salida y la cola del locutor.
//!
//! El original es de dos jugadores; aquí, de los que haya. Donde el original mira «el otro
//! jugador», aquí se mira su rival ([`Mundo::rival`]): con dos, el otro; con más, el más cercano en
//! planta. Lo que es de la partida en sí (recogibles que caducan y reaparecen, potenciadores, lo que
//! se suelta al morir, los puntos de salida y el locutor) solo corre en los mapas de partida
//! ([`DefPartida::activa`]); las bajas, el marcador y los límites, con más de un jugador.

use serde::{Deserialize, Serialize};

use crate::comando::Comando;
use crate::escenario::Escenario;
use crate::fijo::{Angulo, Fx, Vec3Fx};
use crate::mando::{boton, pad_aproximado};
use crate::mundo::Mundo;
use crate::sonido::{Sonido, voz};

/// Tipo de las entidades que son puntos de salida (`ETYPE_SPAWN`).
pub const TIPO_SALIDA: u32 = 0xFD09_2133;
/// Distancia en planta a los jugadores desde la que un punto de salida está lejos
/// (`Player_PickSpawnPoint`: `0x07D00000`).
pub const LEJOS_SALIDA: i32 = 2000;
/// Pasos durante los que la primera baja no cuenta tras quedar por debajo de 0 (`Player_AddKills`).
pub const ESPERA_BAJAS: u32 = 150;
/// Pasos que se ve el nombre de lo cogido (`Powerup_Announce`) y el rechazo (`Powerup_ShowRefused`).
pub const PASOS_ANUNCIO: u16 = 0x96;
pub const PASOS_RECHAZO: u16 = 0x1E;
/// Lo que dura un recogible de partida en el suelo sin cogerse (`Pickup_Create`: `life` 0x384).
pub const VIDA_RECOGIBLE: u16 = 0x384;
/// Cada cuántos pasos busca suelo el que cae (`Powerup_UpdateFalling`).
pub const CADA_CAIDA: u32 = 0x20;
/// Ranuras de potenciador por jugador (`PlayerCtl.powerups`).
pub const RANURAS: usize = 4;
/// Lo que empuja el potenciador de empujón por paso (`Obj_Move`).
pub const EMPUJE: i32 = 0xA_0000;

/// Lo que mueve en un paso el potenciador del empujón hacia `dir` (`g_PushDir`, de 2 a 5; `Obj_Move`, objects.c:1563-1579).
pub fn empujon(dir: u8) -> Vec3Fx {
    let (x, z) = match dir {
        2 => (EMPUJE, 0),
        3 => (-EMPUJE, 0),
        4 => (0, EMPUJE),
        5 => (0, -EMPUJE),
        _ => (0, 0),
    };
    Vec3Fx::new(Fx(x), Fx(0), Fx(z))
}
/// Los modelos de lo que suelta un jugador con el truco de soltar, según el dueño
/// (`Player_DropPowerup`).
pub const MODELOS_SUELTA: [u32; 2] = [0x7FC2_236C, 0xE6CB_72D6];

/// Muestras del banco 0 de la partida (`SND0_*`).
pub mod snd0 {
    /// El salto con el potenciador del aire.
    pub const AIRE: i16 = 0x2E;
    /// El transporte, y la burla de la cruceta sin pulsar.
    pub const TRANSPORTE: i16 = 0x35;
    /// El golpe del cuerpo al caer (una de las dos).
    pub const CAIDA_A: i16 = 0x19;
    /// «contra» y «gana» del locutor.
    pub const CONTRA: i16 = 0x36;
    pub const GANA: i16 = 0x37;
}

/// Trucos de la partida (`CHEAT_*`, `g_GameOpts.cheatsOn`).
pub mod truco {
    /// Lo que suelta el que muere es un potenciador al azar (`CHEAT_DROPS`).
    pub const SOLTAR: u32 = crate::grabacion::truco::SOLTAR;
}

/// Los potenciadores (`POWER_*`), en el orden de sus clases de recogible (de la 3 a la 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Poder {
    /// Dispara más deprisa («FIR»).
    Cadencia,
    /// Casi invulnerable salvo en el talón («ACH»).
    Aquiles,
    /// Sus balas rebotan («RFL»).
    Rebote,
    /// Hace más daño («DMX»).
    MasDano,
    /// El rival hace menos daño («DMD»).
    MenosDano,
    /// Salta y cae despacio («AIR»).
    Aire,
    /// Se queda con la munición mayor de las dos (no dura).
    CambioMunicion,
    /// El rival no anda («FRZ»).
    Parado,
    /// El rival anda más despacio («SLW»).
    Lento,
    /// Los mandos del rival, al revés («REV»).
    Reves,
    /// Los mandos del rival, al azar («RND»).
    Azar,
    /// Al rival lo empuja una fuerza («FRC»).
    Empuje,
    /// Con la acción salta a un punto de salida («BLK»).
    Transporte,
}

impl Poder {
    pub const TODOS: [Poder; 13] = [
        Poder::Cadencia,
        Poder::Aquiles,
        Poder::Rebote,
        Poder::MasDano,
        Poder::MenosDano,
        Poder::Aire,
        Poder::CambioMunicion,
        Poder::Parado,
        Poder::Lento,
        Poder::Reves,
        Poder::Azar,
        Poder::Empuje,
        Poder::Transporte,
    ];

    /// El de la clase de recogible `clase` (`PickupKind.kind`, de 3 a 15).
    pub fn de_clase(clase: u16) -> Option<Poder> {
        Self::TODOS.get(usize::from(clase.checked_sub(3)?)).copied()
    }

    /// Su clase de recogible.
    pub fn clase(self) -> u16 {
        self as u16 + 3
    }

    /// Lo que dura (`Powerup_Init*`); el cambio de munición no dura.
    pub fn duracion(self) -> i16 {
        match self {
            Poder::Rebote | Poder::Transporte => 0x708,
            Poder::Parado | Poder::Reves | Poder::Azar => 0x258,
            Poder::CambioMunicion => 0,
            _ => 0x4B0,
        }
    }

    /// Perjudica: va al rival del dueño del recogible (`Powerup_Grant`).
    pub fn malo(self) -> bool {
        matches!(
            self,
            Poder::MenosDano
                | Poder::Parado
                | Poder::Lento
                | Poder::Reves
                | Poder::Azar
                | Poder::Empuje
        )
    }
}

/// Un potenciador en una ranura (`PowerupSlot`): su clase y lo que le queda (negativo: en pausa,
/// mientras el jugador o su rival están muertos).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Potenciador {
    pub poder: Poder,
    pub tiempo: i16,
}

/// Los mandos cambiados por los potenciadores de mandos al revés o al azar (`CtlLoadSchemeAltered`,
/// control.c:514-693), sobre el esquema 1, el del port (`sim::mando::comando`).
///
/// Como en el original, cada uno de los cuatro controles (andar, de lado, el cabeceo y el giro, en el
/// orden de `AXIS_*`) lee un stick del mando (`CtlAxisSetStick`: un byte de [`crate::mando::Pad::ejes`])
/// y un par de botones (`CtlDigitalSetButtons`), del revés o no. El mando sale del comando
/// ([`MandosCambiados::aplicar`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MandosCambiados {
    /// El stick (0–3, el índice de `Pad::ejes` y de `g_PadSticks.axis`) de andar, de lado, el cabeceo
    /// y el giro (`AxisCfg.stick`).
    pub sticks: [u8; 4],
    /// Los botones (`PAD_*`) del sentido negativo y del positivo de cada uno (`Ctl.btnNeg`,
    /// `Ctl.btnPos`).
    pub botones: [[u16; 2]; 4],
    /// Andar, de lado y el giro, del revés (`inv`); el cabeceo, del revés (`flip`): este, sin mirar la
    /// vista invertida del jugador, que `CtlLoadSchemeAltered` sustituye.
    pub inv: bool,
    pub flip: bool,
}

impl MandosCambiados {
    /// El esquema 1 sin cambiar (`CtlLoadScheme(pad, 1, 0, …)`, control.c:403-427): andar con el stick
    /// izquierdo vertical (3) y arriba y abajo, de lado con el derecho horizontal (0) y L1 y R1, el
    /// cabeceo con el derecho vertical (1) y arriba y abajo, y el giro con el izquierdo horizontal (2)
    /// e izquierda y derecha.
    pub const NORMAL: Self = Self {
        sticks: [3, 0, 1, 2],
        botones: [
            [boton::ARRIBA, boton::ABAJO],
            [boton::L1, boton::R1],
            [boton::ARRIBA, boton::ABAJO],
            [boton::IZQUIERDA, boton::DERECHA],
        ],
        inv: false,
        flip: false,
    };

    /// Mandos al revés (efecto 1, control.c:589-593 y 622-635) para un jugador sin la vista invertida:
    /// los sticks y los botones del esquema 1, todo del revés.
    pub const REVES: Self = Self::reves(false);

    /// [`MandosCambiados::REVES`] para un jugador con la vista invertida o no: el cabeceo, al contrario
    /// de como lo tenga (`flip = !flip`).
    pub const fn reves(invertir: bool) -> Self {
        Self {
            inv: true,
            flip: !invertir,
            ..Self::NORMAL
        }
    }

    /// Mandos al azar (efecto 2, control.c:531-588): del revés o no al azar (`flip` y luego `inv`), los
    /// cuatro sticks barajados sin repetir y los botones según el stick que le toca a cada uno: la
    /// cruceta en su sentido o, de lado con los sticks 0 y 1, L1 y R1. Los del cabeceo no miran su
    /// stick: copian los de andar.
    pub fn azar(rand: &mut crate::rand::Rand) -> Self {
        let flip = rand.rand() & 1 != 0;
        let inv = rand.rand() & 1 != 0;
        let andar = (rand.rand() & 3) as u8;
        let lado = loop {
            let k = (rand.rand() & 3) as u8;
            if k != andar {
                break k;
            }
        };
        let cabeceo = loop {
            let k = (rand.rand() & 3) as u8;
            if k != andar && k != lado {
                break k;
            }
        };
        let giro = loop {
            let k = (rand.rand() & 3) as u8;
            if k != andar && k != lado && k != cabeceo {
                break k;
            }
        };
        // Los sticks verticales (1 y 3), arriba y abajo; los horizontales (0 y 2), izquierda y derecha.
        let cruceta = |k: u8| {
            if k & 1 != 0 {
                [boton::ARRIBA, boton::ABAJO]
            } else {
                [boton::IZQUIERDA, boton::DERECHA]
            }
        };
        let de_lado = match lado {
            3 => [boton::ARRIBA, boton::ABAJO],
            2 => [boton::IZQUIERDA, boton::DERECHA],
            _ => [boton::L1, boton::R1],
        };
        Self {
            sticks: [andar, lado, cabeceo, giro],
            botones: [cruceta(andar), de_lado, cruceta(andar), cruceta(giro)],
            inv,
            flip,
        }
    }

    /// El comando con estos mandos. Del comando sale el mando del esquema 1 que lo da (lo que hace
    /// `sim::mando::pad`, y lo que recibe el nativo del oráculo): de un eje a ±127, sus botones (andar
    /// y el cabeceo, arriba y abajo, este con triángulo; de lado, L1 y R1; el giro, izquierda y
    /// derecha), y del resto, su stick (andar y el cabeceo, cambiados de signo: arriba es negativo).
    /// Cada control lee entonces sus botones, solo con triángulo suelto andar y pulsado el cabeceo,
    /// como en el esquema 1 (el `button` de cada control, que `CtlDigitalSetButtons` no cambia) y, sin
    /// ellos, su stick (`PlayerAxis`: el digital manda sobre el stick), del revés o no; andar y el
    /// cabeceo vuelven al signo del comando. Con la vista invertida (`invertir`), el cabeceo del
    /// comando viene del revés ([`crate::mando::esquema`]) y aquí se le quita primero: el del mando lo
    /// da `flip`. El ratón (`guinada`, `cabeceo`), que el original no tiene ni invierte, sigue en su eje,
    /// del revés con `inv` y con el cabeceo cambiado respecto al del jugador.
    pub fn aplicar(&self, c: Comando, invertir: bool) -> Comando {
        let raton = c;
        let c = if invertir {
            Comando {
                mirar: c.mirar.saturating_neg().max(-127),
                ..c
            }
        } else {
            c
        };
        let es_boton = |v: i8| v.unsigned_abs() >= 127;
        let triangulo = c.tiene(crate::comando::accion::SALTAR) || es_boton(c.mirar);
        // Los botones de los ejes del comando y los sticks (en unidades de `mando::stick`, positivos
        // abajo y a la derecha), en el orden de `Pad::ejes`.
        let mut botones = 0u16;
        let mut par = |v: i8, neg: u16, pos: u16| {
            if es_boton(v) {
                botones |= if v < 0 { neg } else { pos };
            }
        };
        par(c.andar, boton::ABAJO, boton::ARRIBA);
        par(c.mirar, boton::ABAJO, boton::ARRIBA);
        par(c.lateral, boton::L1, boton::R1);
        par(c.girar, boton::IZQUIERDA, boton::DERECHA);
        let stick = |v: i8| if es_boton(v) { 0 } else { i32::from(v) };
        let sticks = [
            stick(c.lateral),
            -stick(c.mirar),
            stick(c.girar),
            -stick(c.andar),
        ];
        let pulsado = |b: u16| botones & b == b;
        let habilitado = [!triangulo, true, triangulo, true];
        // Andar y el cabeceo, negativos hacia arriba en el original y positivos en el comando.
        const SIGNO: [i32; 4] = [-1, 1, -1, 1];
        let eje = |k: usize| {
            let [neg, pos] = self.botones[k];
            let v = if habilitado[k] && pulsado(neg) {
                -127
            } else if habilitado[k] && pulsado(pos) {
                127
            } else {
                sticks[usize::from(self.sticks[k] & 3)]
            };
            let rev = if k == 2 { self.flip } else { self.inv };
            let v = if rev { -v } else { v };
            (SIGNO[k] * v).clamp(-127, 127) as i8
        };
        Comando {
            andar: eje(0),
            lateral: eje(1),
            mirar: eje(2),
            girar: eje(3),
            guinada: if self.inv {
                c.guinada.wrapping_neg()
            } else {
                c.guinada
            },
            cabeceo: if self.flip != invertir {
                raton.cabeceo.wrapping_neg()
            } else {
                raton.cabeceo
            },
            ..raton
        }
    }
}

/// El texto que se le enseña a un jugador al coger algo (`Powerup_Announce`) o al no poder
/// quedárselo (`Powerup_ShowRefused`), con sus pasos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Anuncio {
    /// La clase de recogible (índice en [`Escenario::recogibles`]) cuyo nombre sale; ninguna, el
    /// rechazo («WAITING FOR OPPONENT»).
    pub clase: Option<u8>,
    /// Dónde, en la pantalla de 512×240: baja y va a la derecha una fila por potenciador.
    pub x: i16,
    pub y: i16,
    /// Pasos desde que salió y los que dura.
    pub pasos: u16,
    pub dura: u16,
}

/// Lo de la partida que es de cada jugador (`PlayerCtl` de LEVEL2P).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DelJugador {
    /// Las bajas (`kills`): +1 por cada rival que mata, −1 por matarse; nunca menos de 0.
    pub bajas: i16,
    /// Hasta qué paso la primera baja no cuenta tras quedar por debajo de 0 (`killsBlockUntil`).
    pub bloqueo: u32,
    /// Puede burlarse (`PL_CAN_TAUNT`): ha sumado una baja y no ha reaparecido su rival.
    pub burla: bool,
    /// Sus potenciadores, como mucho [`RANURAS`].
    pub potenciadores: Vec<Potenciador>,
    /// Los parámetros de los que lo tienen (`fireShift`, `damageUpShift`, `damageDownShift`,
    /// `slowShift`).
    pub cadencia: u8,
    pub mas_dano: u8,
    pub menos_dano: u8,
    pub lento: u8,
    /// Los mandos cambiados, si los tiene.
    pub mandos: Option<MandosCambiados>,
    /// La dirección del empujón de este paso (`g_PushDir` si tiene el empujón; 0, ninguna).
    pub empuje: u8,
    /// Enseña el marcador (`scoreShown`).
    pub marcador: bool,
    /// El texto de lo último que ha cogido o del rechazo.
    pub anuncio: Option<Anuncio>,
    /// Ha saltado con el potenciador del aire en este paso: suena (solo salida).
    #[serde(skip)]
    pub salto_aire: bool,
    /// La salud perdida que se acumula (`hurtAccum`: lo que quita cada golpe, la mitad en cada paso
    /// vivo) y si el golpe de este paso la ha dejado por encima de 0x5FFFF (`PL_HURT_HARD`, que decide
    /// cómo cae al morir); de dónde venía el último golpe (`hitFrom`).
    pub herida: i32,
    pub herida_fuerte: bool,
    pub golpe_desde: Vec3Fx,
    /// Le ha dado un golpe que le quita salud desde su último paso (`PL_HURT` o `PL_HURT_HARD`).
    pub herido: bool,
    /// Su cuerpo, muerto.
    pub cuerpo: Option<Cuerpo>,
    /// El cuerpo que ven los demás, vivo o muerto; solo en los mapas de partida.
    pub visible: Option<Box<crate::cuerpo::CuerpoVisible>>,
    /// Su esfera de límites arrastrada; solo en los mapas de partida.
    pub limites: Option<crate::objetos::Limites>,
    /// Lo que ha sonado el cuerpo en este paso (muestra del banco 0, volumen y azar del tono; solo
    /// salida).
    #[serde(skip)]
    pub sonidos_cuerpo: Vec<(i16, i32, i32)>,
}

impl DelJugador {
    /// `Player_OnDamage` de LEVEL2P con un golpe que le quita `perdida` de salud desde `desde`
    /// (`src->prevPos`): la salud perdida se acumula (`hurtAccum`) y, por encima de 0x5FFFF, el golpe
    /// es fuerte (`PL_HURT_HARD`); `hitFrom` es de dónde venía (player.c:2088 y 2115-2120). Pública
    /// para las pruebas del oráculo.
    pub fn sumar_herida(&mut self, perdida: i32, desde: Vec3Fx) {
        self.herida = self.herida.wrapping_add(perdida);
        if self.herida > crate::proyectil::HERIDA_FUERTE {
            self.herida_fuerte = true;
        }
        self.herido |= perdida != 0;
        self.golpe_desde = desde;
    }

    /// El final de `Player_Update` de LEVEL2P en un paso vivo (player.c:1342-1345): se olvida el golpe y si fue
    /// fuerte, y la salud perdida acumulada se queda en la mitad. Pública para las pruebas del oráculo.
    pub fn acabar_paso_vivo(&mut self) {
        self.herida_fuerte = false;
        self.herido = false;
        if self.herida > 0 {
            self.herida >>= 1;
        }
    }

    /// Tiene el potenciador `p` (`powerFlags`).
    pub fn tiene(&self, p: Poder) -> bool {
        self.potenciadores.iter().any(|x| x.poder == p)
    }

    /// `Powerups_Resume`: los potenciadores en pausa (de tiempo negativo) vuelven a contar. Pública
    /// para las pruebas del oráculo.
    pub fn reanudar(&mut self) {
        for x in &mut self.potenciadores {
            if x.tiempo < 0 {
                x.tiempo = -x.tiempo;
            }
        }
    }

    /// `Powerups_Pause`: los potenciadores que corren (de tiempo positivo) se ponen en pausa (tiempo
    /// negativo). Pública para las pruebas del oráculo.
    pub fn pausar(&mut self) {
        for x in &mut self.potenciadores {
            if x.tiempo > 0 {
                x.tiempo = -x.tiempo;
            }
        }
    }

    /// La velocidad `v` con el potenciador de lentitud (`>> slowShift`).
    pub(crate) fn lento(&self, v: i32) -> i32 {
        if self.tiene(Poder::Lento) {
            v >> self.lento
        } else {
            v
        }
    }
}

/// Lo fijo de la partida que da el nivel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DefPartida {
    /// El nivel es un mapa de partida (los de la misión 12, que carga LEVEL2P).
    pub activa: bool,
    /// Los límites de bajas y de tiempo (en pasos) de cada opción de la partida (`g_MultLimit`;
    /// −1, sin límite).
    pub limites_bajas: [i32; 8],
    pub limites_tiempo: [i32; 8],
    /// Los puntos de salida (`ETYPE_SPAWN`), en el orden de las entidades.
    pub salidas: Vec<Salida>,
    /// Las animaciones del cuerpo de cada jugador (`g_BodyAnims` con el modelo de su cuerpo), por
    /// `BANIM_*`; vacías, sin cuerpo.
    pub cuerpos: [Vec<AnimCuerpo>; 2],
    /// Los modelos de esos cuerpos; vacíos, sin cuerpo visible.
    pub modelos: [crate::cuerpo::ModeloCuerpo; 2],
}

/// Una animación del cuerpo visible de un jugador de la partida (`BodyAnimDef` y su animación de pose
/// en el modelo del cuerpo).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnimCuerpo {
    /// La animación de pose (`BodyAnimDef.anim`).
    pub pose: u16,
    /// El último fotograma (`numFrames − 1`, `bodyLastFrame`).
    pub ultimo: i32,
    /// Fotogramas por paso, 16.16 (`fixedSpeed`; las del cuerpo muerto la tienen fija).
    pub rapidez: i32,
    /// Lo que mueve a las que no la tienen fija.
    pub mueve: Option<Mueve>,
    /// `BODY_*`.
    pub banderas: u32,
    /// La raíz de cada fotograma de su animación de pose (`frames[i].root`), que el cuerpo del muerto
    /// suma a su movimiento al pasar por él (`PlayerBody_UpdateDead`).
    pub raices: Vec<[i16; 3]>,
}

/// De dónde sale la velocidad de una animación del cuerpo que no la tiene fija (`PlayerBody_AnimSpeed`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mueve {
    /// Lo que la mueve (`speedKind`): lo que se ha movido de lado (1), en vertical (2) o adelante (3), o lo que gira
    /// en cabeceo (4) o en guiñada (5).
    pub clase: i32,
    /// Su factor (`factorIdx`, índice de `bodySpeedFactors`).
    pub factor: i32,
    /// Lo que la multiplica (`speedScale`, `>> 10`).
    pub escala: i32,
}

/// Animaciones del cuerpo visible (`BANIM_*`) del jugador muerto.
pub mod banim {
    pub const MUERE_1: u8 = 0x20;
    pub const MUERE_2: u8 = 0x21;
    pub const MUERE_3: u8 = 0x22;
    pub const DERRIBADO_ATRAS: u8 = 0x23;
    pub const DERRIBADO_DELANTE: u8 = 0x24;
    pub const LANZADO_ATRAS: u8 = 0x25;
    pub const LANZADO_DELANTE: u8 = 0x26;
    pub const LANZADO_ATRAS_PARED: u8 = 0x27;
    pub const LANZADO_DELANTE_PARED: u8 = 0x28;
    pub const LANZADO_ATRAS_PARED_FIN: u8 = 0x29;
    pub const LANZADO_DELANTE_PARED_FIN: u8 = 0x2A;
}

/// `BODY_*` (`BodyAnimDef.flags`, `PlayerCtl.bodyAnimFlags`).
pub mod cuerpo_bit {
    /// Se queda en el último fotograma.
    pub const QUEDA: u32 = 0x1;
    /// Ha llegado al final.
    pub const ACABADA: u32 = 0x2;
    /// No se cambia hasta que acabe.
    pub const BLOQUEADA: u32 = 0x4;
    /// No vuelve a empezar al cambiar a ella.
    pub const SIN_REINICIO: u32 = 0x8;
}

/// El cuerpo visible del jugador muerto de la partida (`PlayerBody_StartDeath`,
/// `PlayerBody_UpdateDead` de LEVEL2P): su animación y su fotograma, que dicen cuándo acaba
/// (`BODY_ENDED`, desde entonces puede volver antes con un botón), y si ya sonó al caer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cuerpo {
    /// De qué jugador es (sus animaciones, [`DefPartida::cuerpos`]).
    pub jugador: u8,
    /// `bodyAnim`.
    pub anim: u8,
    /// `bodyFrame` (16.16), `bodyAnimSpeed` y `bodyLastFrame`.
    pub cuadro: i32,
    pub rapidez: i32,
    pub ultimo: i32,
    /// `sel->frame`: el fotograma que se ve.
    pub visto: i32,
    /// `bodyAnimFlags`.
    pub banderas: u32,
    /// `BODY_ENDED` al empezar este paso: lo que mira `Player_UpdateDead` antes de avanzar el cuerpo.
    pub acabada_antes: bool,
    /// Ya sonó la caída (`PL_FALL_SOUND`).
    pub sono: bool,
    /// Chocó con una pared en el último movimiento (`ST_HIT_WALL`).
    pub pared: bool,
    /// [`crate::jugador::Jugador::muerte`] en el paso de `Player_StartDeath`, desde el que cuentan los
    /// pasos hasta la vuelta (`respawnTime = g_TickCount + 300`).
    pub inicio: u16,
}

/// Un punto de salida: dónde y hacia dónde.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Salida {
    pub pos: [i16; 3],
    pub rot: [i16; 3],
}

/// Una voz de la cola del locutor (`SoundQueueEntry`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VozLocutor {
    /// Pasos que espera desde que acaba la anterior; negativo, suena sin esperar a que acabe.
    pub retardo: i32,
    pub banco: i16,
    pub muestra: i16,
    pub volumen: i32,
    pub tono: i32,
    pub tono_azar: i32,
}

/// Los pasos que tarda la cola del locutor en ver que su voz ha acabado, además de lo que suena la muestra
/// ([`crate::escenario::Escenario::duracion`], pasos enteros por abajo). `SoundQueue_Update` espera a que
/// `Sound_Update` (sound.c:81, al final del paso, después de la cola) ponga `g_SoundQueueVoice` a −1, y eso tarda:
/// la voz empieza al final del paso en que se pide (`SpuSetKey`); `SpuGetAllKeysStatus`, al principio de cada
/// `Sound_Update`, la ve acabada (estado 3) en el primer paso en que ha sonado entera (1 más: por arriba, no por
/// abajo); la apaga (`keyoff`) y en el siguiente la ve callada y pone el −1 (1 más), y la cola, que va antes, lo ve en
/// el otro (1 más). Con las voces del anuncio del comienzo de `locutor_12_2_25`, 26 y 19 pasos de muestra y 29 y 22
/// hasta que la cola sigue.
pub const FIN_DE_VOZ: u32 = 3;

/// La cola del locutor (`g_SoundQueue`): ocho voces en círculo que suenan una tras otra.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Locutor {
    pub voces: [Option<VozLocutor>; 8],
    pub cabeza: u8,
    pub cola: u8,
    /// Ya cuenta el retardo de la voz de la cabeza, hasta el paso `cuando`.
    pub esperando: bool,
    pub cuando: u32,
    /// La cola ve acabada la voz que suena en este paso (`g_SoundQueueVoice`; con [`FIN_DE_VOZ`]).
    pub sonando: Option<u32>,
}

impl Locutor {
    /// `SoundQueue_Push`: no mira si está llena.
    pub fn meter(&mut self, v: VozLocutor) {
        self.voces[usize::from(self.cola & 7)] = Some(v);
        self.cola = (self.cola + 1) & 7;
    }
}

/// Lo de la partida que cambia.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Partida {
    /// Los límites de bajas y de tiempo (`g_MatchKillLimit`, `g_MatchTimeLimit`; −1, ninguno).
    pub limite_bajas: i32,
    pub limite_tiempo: i32,
    /// Acabada (`g_MatchOver`): ya no se cuentan bajas y SELECT sale.
    pub acabada: bool,
    /// Los trucos ([`truco`]).
    pub trucos: u32,
    /// El dueño de lo último que se soltó (`g_pDropOwner`).
    pub dueno_suelta: Option<u8>,
    /// Hacia dónde empuja el empujón (`g_PushDir`: 2 a 5; 0, ninguno).
    pub empuje: u8,
    pub locutor: Locutor,
    /// Ya ha anunciado el comienzo.
    pub empezada: bool,
    /// Es un mapa de partida (LEVEL2P): los jugadores tienen su salud y su culatazo
    /// ([`crate::jugador::Jugador::reglas_partida`]).
    pub activa: bool,
}

impl Default for Partida {
    fn default() -> Self {
        Self {
            limite_bajas: -1,
            limite_tiempo: -1,
            acabada: false,
            trucos: 0,
            dueno_suelta: None,
            empuje: 0,
            locutor: Locutor::default(),
            empezada: false,
            activa: false,
        }
    }
}

/// Distancia aproximada en planta (`Vec_ApproxDistXZ`): la suma de las dos menos la mitad de la
/// menor, en 16.16.
pub fn distancia_xz(a: Vec3Fx, b: Vec3Fx) -> i32 {
    let dx = b.x.0.wrapping_sub(a.x.0).wrapping_abs();
    let dz = b.z.0.wrapping_sub(a.z.0).wrapping_abs();
    dx.wrapping_add(dz).wrapping_sub(dx.min(dz) >> 1)
}

/// El sonido de uno de los [`DelJugador::sonidos_cuerpo`] (muestra, volumen y azar del tono) del cuerpo
/// del objeto `h` en `pos`: del banco 0 y a medio tono. Pública para las pruebas del oráculo.
pub fn sonido_cuerpo(
    (n, v, azar): (i16, i32, i32),
    h: crate::entidad::Handle,
    pos: Vec3Fx,
) -> Sonido {
    Sonido::new(0, n, Some(h), pos, v).tono(0x8000, azar)
}

/// `Player_PickSpawnPoint` (level/spawn.c:433, la de LEVEL2P): un punto de salida al azar de los que quedan a 2000 o más
/// en planta de `yo` y de los `otros` o, si no hay ninguno, el primero; posado en el suelo, con el cabeceo y la guiñada
/// que da a la vista. `None` si el escenario no tiene (allí, `Player_PlaceAtStart`).
pub(crate) fn punto_salida(
    esc: &Escenario,
    yo: Vec3Fx,
    otros: &[Vec3Fx],
    rand: &mut crate::rand::Rand,
) -> Option<(Vec3Fx, [Angulo; 2])> {
    let salidas = &esc.partida.salidas;
    if salidas.is_empty() {
        return None;
    }
    let lejos = |s: &Salida| {
        let v = Vec3Fx::de_unidades(s.pos);
        std::iter::once(&yo)
            .chain(otros)
            .all(|&o| distancia_xz(v, o) >= LEJOS_SALIDA << 16)
    };
    let n = salidas.iter().filter(|s| lejos(s)).count() as i32;
    let elegido = rand.hasta(n) as usize;
    let s = salidas.iter().filter(|s| n == 0 || lejos(s)).nth(elegido)?;
    let mut pos = Vec3Fx::de_unidades(s.pos);
    if let Some(f) = crate::suelo::suelo(esc, pos) {
        pos.y = Fx::ent(f.altura);
    }
    Some((
        pos,
        [s.rot[0], s.rot[1]].map(|r| Angulo::de_unidades(i32::from(r))),
    ))
}

impl Mundo {
    /// Pone los límites y los trucos de la partida de las opciones `o`.
    pub fn configurar_partida(&mut self, esc: &Escenario, o: &crate::OpcionesPartida) {
        let p = &mut self.partida;
        p.trucos = o.trucos;
        p.activa = esc.partida.activa;
        (p.limite_bajas, p.limite_tiempo) = match o.limite.map(usize::from) {
            Some(k) if k < 8 => (esc.partida.limites_bajas[k], esc.partida.limites_tiempo[k]),
            _ => (-1, -1),
        };
    }

    /// El rival del jugador `i`: con dos, el otro; con más, el más cercano en planta (con empate, el
    /// primero). Ninguno si juega solo.
    pub fn rival(&self, i: usize) -> Option<usize> {
        let p = self.pos_jugador(i);
        (0..self.jugadores.len())
            .filter(|&k| k != i)
            .min_by_key(|&k| distancia_xz(p, self.pos_jugador(k)))
    }

    /// Al empezar el paso: la cola del locutor (`SoundQueue_Update`, antes de contar el paso) y, en el
    /// primero de un mapa de partida, el anuncio del comienzo (`AnnounceMatchStart`).
    pub(crate) fn partida_antes(&mut self, esc: &Escenario) {
        if esc.partida.activa && !self.partida.empezada {
            self.partida.empezada = true;
            let l = &mut self.partida.locutor;
            l.meter(voz_locutor(0x19, 4, 5, 0x1_0000, 0x1_0000, 0));
            l.meter(voz_locutor(0, 0, snd0::CONTRA, 0x1_0000, 0x1_0000, 0));
            l.meter(voz_locutor(0, 5, 5, 0x1_0000, 0x1_0000, 0));
        }
        let paso = self.paso;
        let l = &mut self.partida.locutor;
        if l.sonando.is_some_and(|h| paso >= h) {
            l.sonando = None;
        }
        if l.cabeza == l.cola || l.sonando.is_some() {
            return;
        }
        let Some(v) = l.voces[usize::from(l.cabeza)] else {
            return;
        };
        if !l.esperando {
            l.esperando = true;
            l.cuando = paso.wrapping_add_signed(v.retardo);
            return;
        }
        if paso < l.cuando {
            return;
        }
        l.voces[usize::from(l.cabeza)] = None;
        l.cabeza = (l.cabeza + 1) & 7;
        l.esperando = false;
        let dura = esc.duracion(v.banco, v.muestra, v.tono);
        l.sonando = (dura > 0).then(|| paso.wrapping_add(dura + FIN_DE_VOZ));
        if let Some(n) = &mut l.voces[usize::from(l.cabeza)]
            && n.retardo < 0
        {
            l.sonando = None;
            n.retardo = -n.retardo;
        }
        let s = Sonido::new(v.banco, v.muestra, None, Vec3Fx::CERO, v.volumen)
            .tono(v.tono, v.tono_azar)
            .banderas(voz::PLANO);
        self.sonar(esc, s);
    }

    /// `Player_AddKills`: suma `n` bajas al jugador `i`. Pública para las pruebas del oráculo.
    pub fn sumar_bajas(&mut self, i: usize, n: i16) {
        if self.partida.acabada {
            return;
        }
        let paso = self.paso;
        let Some(j) = self.jugadores.get_mut(i) else {
            return;
        };
        let p = &mut j.partida;
        if p.bajas == 0 && (paso.wrapping_sub(p.bloqueo) as i32) < 0 && n > 0 {
            p.bloqueo = paso;
        } else {
            p.bajas = p.bajas.wrapping_add(n);
            if n > 0 {
                p.burla = true;
            } else if p.bajas < 0 {
                p.bajas = 0;
                p.bloqueo = paso.wrapping_add(ESPERA_BAJAS);
            }
        }
        let bajas = p.bajas;
        if self.partida.limite_bajas != -1
            && bajas as i32 as u32 >= self.partida.limite_bajas as u32
        {
            self.resultados();
        }
    }

    /// `Match_ShowResults`: la partida acaba y el locutor dice quién gana (`AnnounceLeader`, con los
    /// dos primeros jugadores, de los que hay voz). Pública para las pruebas del oráculo.
    pub fn resultados(&mut self) {
        if self.partida.acabada {
            return;
        }
        for j in &mut self.jugadores {
            j.partida.marcador = false;
        }
        let bajas = |k: usize| self.jugadores.get(k).map_or(0, |j| j.partida.bajas);
        let (a, b) = (bajas(0), bajas(1));
        let (gana, pierde) = match a.cmp(&b) {
            std::cmp::Ordering::Greater => (4, 5),
            std::cmp::Ordering::Less => (5, 4),
            std::cmp::Ordering::Equal => (0, 0),
        };
        if gana != 0 && self.jugadores.len() > 1 {
            let l = &mut self.partida.locutor;
            l.meter(voz_locutor(0x19, gana, 5, 0x1_0000, 0x1_0000, 0));
            l.meter(voz_locutor(0, 0, snd0::GANA, 0x1_0000, 0x1_0000, 0));
            l.meter(voz_locutor(0, pierde, 5, 0x1_0000, 0x1_0000, 0));
        }
        self.partida.acabada = true;
    }

    /// Lo de la partida de cada jugador antes de su paso: los mandos cambiados, la cadencia de tiro
    /// y el empujón. Devuelve el comando con el que se mueve. Pública para las pruebas del oráculo.
    pub fn partida_mandos(&mut self, i: usize, c: Comando) -> Comando {
        let empuje = self.partida.empuje;
        let j = &mut self.jugadores[i];
        let p = &mut j.partida;
        p.salto_aire = false;
        p.empuje = if p.tiene(Poder::Empuje) { empuje } else { 0 };
        j.armas.cadencia = p.tiene(Poder::Cadencia).then_some(p.cadencia);
        match p.mandos {
            Some(m) => m.aplicar(c, j.mando.invertir),
            None => c,
        }
    }

    /// Lo de la partida tras el paso de los jugadores: los que acaban de morir
    /// (`Player_StartDeath`), los que vuelven (`Player_Reset` y `Player_PickSpawnPoint`), las burlas
    /// y el transporte con la acción, y la cuenta de los potenciadores (`Powerups_Update`).
    pub(crate) fn partida_jugadores(&mut self, esc: &Escenario, sucesos: &[SucesoJugador]) {
        for s in sucesos {
            match *s {
                SucesoJugador::Muere(i, pos) => self.empezar_muerte(esc, i, pos),
                SucesoJugador::Vuelve(i, pos) => self.volver(esc, i, pos),
                SucesoJugador::Accion {
                    jugador,
                    burla,
                    transporte,
                } => {
                    if burla {
                        self.burla(jugador);
                    }
                    // Ya se ha movido ([`Jugador::paso`]): suena donde estaba, justo antes.
                    if let Some(pos) = transporte {
                        let h = self.jugadores[jugador].entidad;
                        let s = Sonido::new(0, snd0::TRANSPORTE, Some(h), pos, 0x1_0000)
                            .tono(0x8000, 0x1999);
                        self.sonar(esc, s);
                    }
                }
            }
        }
        for i in 0..self.jugadores.len() {
            self.cerrar_paso_jugador(esc, i);
        }
        // `MainLoop`: con límite de tiempo, al llegar a él, los resultados.
        if !self.partida.acabada
            && self.partida.limite_tiempo != -1
            && self.paso >= self.partida.limite_tiempo as u32
        {
            self.resultados();
        }
    }

    /// El final del paso del jugador `i` en la partida: el sonido del salto con el potenciador del
    /// aire, la cuenta de sus potenciadores (`Powerups_Update(obj, 0)`, al final de `Player_Update`) y
    /// el tiempo de su anuncio. Pública para las pruebas del oráculo.
    pub fn cerrar_paso_jugador(&mut self, esc: &Escenario, i: usize) {
        if self.jugadores[i].partida.salto_aire {
            let h = self.jugadores[i].entidad;
            let pos = self.pos_jugador(i);
            let s = Sonido::new(0, snd0::AIRE, Some(h), pos, 0x2_0000).tono(0x8000, 0x1999);
            self.sonar(esc, s);
        }
        self.contar_potenciadores(i, false);
        let p = &mut self.jugadores[i].partida;
        if let Some(a) = &mut p.anuncio {
            a.pasos += 1;
            if a.pasos >= a.dura {
                p.anuncio = None;
            }
        }
    }

    /// Lo de la partida con el jugador `i` que acaba de volver a la vida (`Jugador::reaparecer`) desde
    /// `pos`: sus potenciadores (`Player_Reset`), el rival ya no puede burlarse (`PL_CAN_TAUNT`, que
    /// quita `Player_UpdateDead` al pedir la vida nueva) y, en el mapa de partida, un punto de salida
    /// (`Player_PickSpawnPoint` desde `Player_NewLife`). Pública para las pruebas del oráculo.
    pub fn volver(&mut self, esc: &Escenario, i: usize, pos: Vec3Fx) {
        self.reiniciar_potenciadores(i);
        if let Some(r) = self.rival(i) {
            self.jugadores[r].partida.burla = false;
        }
        if esc.partida.activa {
            self.elegir_salida(esc, i, pos);
        }
    }

    /// `Player_StartDeath` del jugador `i`, muerto en `pos`: el marcador de todos los que lo
    /// enseñan y el suyo, lo que suelta, la pausa de los potenciadores de su rival y su grito.
    /// Pública para las pruebas del oráculo.
    pub fn empezar_muerte(&mut self, esc: &Escenario, i: usize, pos: Vec3Fx) {
        // `PlayerBody_StartDeath`: cómo cae el cuerpo (y, de pie, una de tres al azar), antes de soltar
        // nada.
        let h = self.jugadores[i].entidad;
        if esc.partida.activa
            && let Some(e) = self.entidades.get(h)
        {
            self.jugadores[i].empezar_cuerpo(esc, e, i, &mut self.rand);
        }
        if esc.partida.activa {
            self.soltar_al_morir(esc, i, pos);
        }
        self.jugadores[i].partida.marcador = true;
        if let Some(r) = self.rival(i) {
            self.jugadores[r].partida.pausar();
        }
        // El grito, en la voz de su personaje (los bancos 4 y 5, de los dos primeros jugadores).
        if esc.partida.activa && i < 2 {
            let h = self.jugadores[i].entidad;
            let n = 3 + self.rand.hasta(2) as i16;
            let s = Sonido::new(4 + i as i16, n, Some(h), pos, 0x2_0000).tono(0x8000, 0x1999);
            self.sonar(esc, s);
        }
        // Y el cuerpo se mueve en este paso (`Obj_Move`, tras `Player_Update`).
        if self.jugadores[i].partida.cuerpo.is_some()
            && let Some(e) = self.entidades.get_mut(h)
        {
            self.jugadores[i].mover_cuerpo(esc, e);
            let pos = e.pos;
            for c in std::mem::take(&mut self.jugadores[i].partida.sonidos_cuerpo) {
                self.sonar(esc, sonido_cuerpo(c, h, pos));
            }
        }
    }

    /// `Player_Reset` de LEVEL2P: los potenciadores que corren del jugador `i` se acaban y los que
    /// estaban en pausa, suyos y de su rival, vuelven a contar; fuera el marcador. Pública para las
    /// pruebas del oráculo.
    pub fn reiniciar_potenciadores(&mut self, i: usize) {
        // `Player_Reset` también borra la salud perdida acumulada (`hurtAccum`, player.c:1732).
        self.jugadores[i].partida.herida = 0;
        self.jugadores[i].partida.herida_fuerte = false;
        self.jugadores[i].partida.herido = false;
        self.contar_potenciadores(i, true);
        self.jugadores[i].partida.reanudar();
        if let Some(r) = self.rival(i) {
            self.jugadores[r].partida.reanudar();
        }
        self.jugadores[i].partida.marcador = false;
    }

    /// `Powerups_Update`: descuenta los potenciadores que corren del jugador `i` y quita los que se
    /// acaban o, con `todos`, todos los que corren; el último ocupa el hueco del que se quita.
    /// Pública para las pruebas del oráculo.
    pub fn contar_potenciadores(&mut self, i: usize, todos: bool) {
        let mut k = 0;
        while k < self.jugadores[i].partida.potenciadores.len() {
            let p = &mut self.jugadores[i].partida.potenciadores[k];
            if p.tiempo >= 0 {
                p.tiempo -= 1;
                if todos || p.tiempo == 0 {
                    let poder = p.poder;
                    self.jugadores[i].partida.potenciadores.swap_remove(k);
                    self.acabar_potenciador(i, poder);
                    continue;
                }
            }
            k += 1;
        }
    }

    /// `Powerup_Expire`: deshace el efecto del potenciador `p` del jugador `i`. Pública para las
    /// pruebas del oráculo.
    pub fn acabar_potenciador(&mut self, i: usize, p: Poder) {
        match p {
            Poder::Reves | Poder::Azar => self.jugadores[i].partida.mandos = None,
            // El empujón se apaga si ningún otro lo tiene.
            Poder::Empuje => {
                let otro = self
                    .jugadores
                    .iter()
                    .enumerate()
                    .any(|(k, j)| k != i && j.partida.tiene(Poder::Empuje));
                if !otro {
                    self.partida.empuje = 0;
                }
            }
            _ => {}
        }
    }

    /// `Powerup_Grant`: apunta el potenciador `p` (con el parámetro `param`) al dueño `dueno` del
    /// recogible o, si perjudica, a su rival. Si ya tiene uno de esa clase, lo renueva en su ranura;
    /// si no y las 4 están ocupadas, no se lo da. Si él o su rival están muertos, empieza en pausa.
    /// Devuelve a quién se lo ha dado. Pública para las pruebas del oráculo.
    pub fn conceder(&mut self, dueno: usize, p: Poder, param: u8) -> Option<usize> {
        let a = if p.malo() { self.rival(dueno)? } else { dueno };
        let k = {
            let lista = &self.jugadores[a].partida.potenciadores;
            match lista.iter().position(|x| x.poder == p) {
                Some(k) => k,
                None if lista.len() < RANURAS => lista.len(),
                None => return None,
            }
        };
        match p {
            Poder::Reves => {
                let invertir = self.jugadores[a].mando.invertir;
                self.jugadores[a].partida.mandos = Some(MandosCambiados::reves(invertir))
            }
            Poder::Azar => {
                self.jugadores[a].partida.mandos = Some(MandosCambiados::azar(&mut self.rand))
            }
            Poder::Empuje => self.partida.empuje = (self.rand.rand() & 3) as u8 + 2,
            _ => {}
        }
        let muerto = self.jugadores[a].muerte > 0
            || self.rival(a).is_some_and(|r| self.jugadores[r].muerte > 0);
        let d = &mut self.jugadores[a].partida;
        match p {
            Poder::Cadencia => d.cadencia = param,
            Poder::MasDano => d.mas_dano = param,
            Poder::MenosDano => d.menos_dano = param,
            Poder::Lento => d.lento = param,
            _ => {}
        }
        let tiempo = if muerto { -p.duracion() } else { p.duracion() };
        let x = Potenciador { poder: p, tiempo };
        if k == d.potenciadores.len() {
            d.potenciadores.push(x);
        } else {
            d.potenciadores[k] = x;
        }
        Some(a)
    }

    /// `Player_PickSpawnPoint` del jugador `i`, que estaba en `desde`, al volver a la vida ([`punto_salida`]): pasa allí
    /// mirando como el punto. Sin puntos de salida se queda en su inicio. Pública para las pruebas del oráculo.
    pub fn elegir_salida(&mut self, esc: &Escenario, i: usize, desde: Vec3Fx) {
        let otros = self.pos_de_otros(i);
        let Some((pos, rot)) = punto_salida(esc, desde, &otros, &mut self.rand) else {
            return;
        };
        let j = &mut self.jugadores[i];
        if let Some(e) = self.entidades.get_mut(j.entidad) {
            j.colocar(e, pos, rot);
            j.pos_previa = pos;
        }
    }

    /// Dónde están los jugadores que no son el `i`.
    pub(crate) fn pos_de_otros(&self, i: usize) -> Vec<Vec3Fx> {
        (0..self.jugadores.len())
            .filter(|&k| k != i)
            .map(|k| self.pos_jugador(k))
            .collect()
    }

    /// `Player_Taunt` (level2p/player.c:3516): la burla según la cruceta (la que da el comando sin cambiar con el
    /// esquema del jugador: en el 1, andar y girar), con el gesto que hace el cuerpo en este mismo paso y por la cola del
    /// locutor con la voz del rival.
    fn burla(&mut self, i: usize) {
        let j = &self.jugadores[i];
        let botones = pad_aproximado(&j.mando.config(), &j.previo).botones;
        // La voz del rival (`(pad ^ 1) + 4`): cada jugador tiene la del personaje de su paridad.
        let otro = self.rival(i).unwrap_or(i ^ 1) as i16 % 2 + 4;
        let k = if botones & boton::IZQUIERDA != 0 {
            4
        } else if botones & boton::DERECHA != 0 {
            3
        } else if botones & boton::ARRIBA != 0 {
            1
        } else if botones & boton::ABAJO != 0 {
            5
        } else {
            2
        };
        if let Some(v) = &mut self.jugadores[i].partida.visible {
            // `ctl->flags += k << PL_TAUNT_SHIFT`: 1 arriba y abajo, 3 a la derecha y 2 a la izquierda y sin cruceta. El
            // campo es de 2 bits.
            let gesto = match k {
                1 | 5 => 1,
                3 => 3,
                _ => 2,
            };
            v.burla = (v.burla + gesto) & 3;
        }
        let l = &mut self.partida.locutor;
        match k {
            1 => l.meter(voz_locutor(0, otro, 5, 0x2_0000, 0x1_6666, 0)),
            2 => {
                l.meter(voz_locutor(0, 0, snd0::TRANSPORTE, 0x2_0000, 0x7333, 0));
                l.meter(voz_locutor(
                    -0x1D,
                    0,
                    snd0::TRANSPORTE,
                    0x2_0000,
                    0x8CCC,
                    0x666,
                ));
            }
            3 => {
                l.meter(voz_locutor(0, otro, 5, 0x2_0000, 0x1_1999, 0));
                l.meter(voz_locutor(3, 0, 0xC, 0x2_0000, 0x1_4CCC, 0));
                l.meter(voz_locutor(-4, 0, 0xD, 0x2_0000, 0x1_4CCC, 0));
                l.meter(voz_locutor(2, 0, 0xD, 0x2_0000, 0x1_8000, 0));
            }
            4 => {
                l.meter(voz_locutor(0, otro, 5, 0x2_0000, 0x1_1999, 0));
                l.meter(voz_locutor(6, 0, snd0::TRANSPORTE, 0x2_0000, 0x7333, 0));
                l.meter(voz_locutor(
                    -0x1E,
                    0,
                    snd0::TRANSPORTE,
                    0x2_0000,
                    0x8CCC,
                    0x666,
                ));
            }
            _ => l.meter(voz_locutor(0, otro, 5, 0x2_0000, 0xB333, 0)),
        }
        self.jugadores[i].partida.burla = false;
    }

    /// Puede burlarse con la acción (`Player_Update`): si puede (`PL_CAN_TAUNT`) o, acabada la
    /// partida, si va por delante de su rival.
    pub(crate) fn puede_burlarse(&self, i: usize) -> bool {
        let p = &self.jugadores[i].partida;
        p.burla
            || (self.partida.acabada
                && self
                    .rival(i)
                    .is_some_and(|r| self.jugadores[r].partida.bajas < p.bajas))
    }

    /// `Player_DropPowerup`: lo que suelta el jugador `i` al morir en `pos`: la munición que llevaba
    /// o, con el truco de soltar, un potenciador al azar (1 de cada 32, la munición). El dueño
    /// empieza siendo su rival y luego va pasando de un jugador al siguiente. Pública para las
    /// pruebas del oráculo.
    pub fn soltar_al_morir(&mut self, esc: &Escenario, i: usize, pos: Vec3Fx) {
        use crate::recogible::Efecto;
        let trucos = self.partida.trucos & truco::SOLTAR != 0;
        let clase = if trucos {
            let poder = match self.rand.rand() & 0x1F {
                0 | 14 => Some(Poder::Cadencia),
                1 | 15 => Some(Poder::Aquiles),
                2 | 16 | 27 => Some(Poder::Rebote),
                3 | 17 | 20 => Some(Poder::MasDano),
                4 | 18 => Some(Poder::MenosDano),
                5 | 19 | 28 => Some(Poder::Aire),
                6 => Some(Poder::CambioMunicion),
                7 | 21 => Some(Poder::Parado),
                8 | 22 | 29 => Some(Poder::Lento),
                9 | 23 => Some(Poder::Reves),
                10 | 24 | 31 => Some(Poder::Azar),
                11 | 25 => Some(Poder::Empuje),
                12 | 26 | 30 => Some(Poder::Transporte),
                _ => None,
            };
            esc.recogibles.iter().position(|c| match (c.efecto, poder) {
                (Efecto::Potenciador(p, _), Some(q)) => p == q,
                (Efecto::Suelta, None) => true,
                _ => false,
            })
        } else {
            esc.recogibles
                .iter()
                .position(|c| c.efecto == Efecto::Suelta)
        };
        let n = self.jugadores.len();
        let dueno = match self.partida.dueno_suelta {
            Some(d) => (usize::from(d) + 1) % n.max(1),
            None => self.rival(i).unwrap_or(i),
        };
        self.partida.dueno_suelta = Some(dueno as u8);
        let Some(clase) = clase else {
            return;
        };
        let a = &self.jugadores[i].armas;
        let suelta = esc.recogibles[clase].efecto == Efecto::Suelta;
        let municion: Vec<(u8, i16)> = if suelta {
            (0..esc.armas.len().min(RANURAS))
                .map(|r| {
                    let m = a.municion.get(r).copied().unwrap_or(-1);
                    let c = a.cargador.get(r).copied().unwrap_or(0);
                    let t = m.wrapping_add(c);
                    if t > 0 { (r as u8, t) } else { (0, 0) }
                })
                .chain(std::iter::repeat((0, 0)))
                .take(RANURAS)
                .collect()
        } else {
            Vec::new()
        };
        let modelo = trucos.then(|| MODELOS_SUELTA[dueno.min(1)]);
        let u = [pos.x.0 >> 16, pos.y.0 >> 16, pos.z.0 >> 16].map(|c| c as i16);
        if let Some(r) = self.poner_recogible_partida(esc, clase as u8, u, [Angulo(0); 3], None) {
            let r = &mut self.recogibles[r];
            r.dueno = Some(dueno as u8);
            r.suelta = municion;
            if modelo.is_some() {
                r.modelo = modelo;
            }
        }
    }
}

/// Lo que pasa a un jugador en su paso que la partida tiene que atender después.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SucesoJugador {
    /// Acaba de morir (el paso de `Player_Die`), donde estaba.
    Muere(usize, Vec3Fx),
    /// Ha vuelto (`Player_NewLife`), desde donde estaba muerto.
    Vuelve(usize, Vec3Fx),
    /// Ha pulsado la acción vivo: se burla si puede y el cargador no se puede recargar.
    Accion {
        jugador: usize,
        burla: bool,
        /// Si se ha transportado, dónde estaba.
        transporte: Option<Vec3Fx>,
    },
}

/// Una voz para la cola del locutor (los argumentos de `SoundQueue_Push` que se usan).
fn voz_locutor(
    retardo: i32,
    banco: i16,
    muestra: i16,
    volumen: i32,
    tono: i32,
    tono_azar: i32,
) -> VozLocutor {
    VozLocutor {
        retardo,
        banco,
        muestra,
        volumen,
        tono,
        tono_azar,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comando::{Comando, accion};
    use crate::jugador::Inicio;
    use crate::objetos::limites_en_su_sitio;
    use crate::recogible::{ClaseRecogible, Efecto};
    use crate::suelo::pruebas::{suelo_plano, zona};

    fn escenario() -> Escenario {
        Escenario {
            zonas: vec![zona(
                [-5000, -5000, 5000, 5000],
                &suelo_plano(-5000, -5000, 5000, 5000, 0),
            )],
            armas: crate::armas::pruebas::ranuras(),
            recogibles: vec![ClaseRecogible {
                tipo: 0x10,
                modelo: None,
                efecto: Efecto::Potenciador(Poder::MasDano, 1),
                centro: [0, -20, 0],
                radio: 30,
                cantidad: 0,
                anuncio: -1,
            }],
            partida: DefPartida {
                activa: true,
                limites_bajas: [3; 8],
                limites_tiempo: [-1; 8],
                cuerpos: Default::default(),
                modelos: Default::default(),
                salidas: vec![
                    Salida {
                        pos: [0, 0, 0],
                        rot: [0; 3],
                    },
                    Salida {
                        pos: [4000, 0, 4000],
                        rot: [0; 3],
                    },
                ],
            },
            ..Default::default()
        }
    }

    fn mundo(esc: &Escenario) -> Mundo {
        let mut m = Mundo::new(1);
        for x in [0, 3000] {
            m.add_jugador(Inicio {
                pos: Vec3Fx::de_unidades([x, 0, 0]),
                guinada: Angulo(0),
                cabeceo: Angulo(0),
            });
        }
        m.paso(esc, &[Comando::default(); 2]);
        m
    }

    #[test]
    fn las_bajas_y_el_limite() {
        let esc = escenario();
        let mut m = mundo(&esc);
        m.configurar_partida(
            &esc,
            &crate::OpcionesPartida {
                limite: Some(0),
                ..Default::default()
            },
        );
        assert_eq!(m.partida.limite_bajas, 3);
        m.sumar_bajas(0, 1);
        assert_eq!(m.jugadores[0].partida.bajas, 1);
        assert!(m.jugadores[0].partida.burla);
        // Matarse a sí mismo con 0 se queda en 0 y la primera baja siguiente no cuenta.
        m.sumar_bajas(1, -1);
        assert_eq!(m.jugadores[1].partida.bajas, 0);
        m.sumar_bajas(1, 1);
        assert_eq!(m.jugadores[1].partida.bajas, 0);
        m.sumar_bajas(1, 1);
        assert_eq!(m.jugadores[1].partida.bajas, 1);
        // Al límite, la partida acaba y no se cuentan más.
        m.sumar_bajas(0, 1);
        assert!(!m.partida.acabada);
        m.sumar_bajas(0, 1);
        assert!(m.partida.acabada);
        m.sumar_bajas(0, 1);
        assert_eq!(m.jugadores[0].partida.bajas, 3);
        // El locutor anuncia al que va delante.
        assert_ne!(m.partida.locutor.cabeza, m.partida.locutor.cola);
    }

    #[test]
    fn los_potenciadores_van_al_dueno_o_al_rival_y_caben_cuatro() {
        let esc = escenario();
        let mut m = mundo(&esc);
        assert_eq!(m.conceder(0, Poder::MasDano, 2), Some(0));
        assert_eq!(m.jugadores[0].partida.mas_dano, 2);
        // Los malos, al rival.
        assert_eq!(m.conceder(0, Poder::Lento, 1), Some(1));
        assert!(m.jugadores[1].partida.tiene(Poder::Lento));
        for p in [Poder::Cadencia, Poder::Rebote, Poder::Aire] {
            assert_eq!(m.conceder(0, p, 1), Some(0));
        }
        assert_eq!(m.conceder(0, Poder::Aquiles, 0), None);
        // El que ya tiene se renueva en su ranura.
        m.jugadores[0].partida.potenciadores[0].tiempo = 5;
        assert_eq!(m.conceder(0, Poder::MasDano, 2), Some(0));
        assert_eq!(
            m.jugadores[0].partida.potenciadores[0].tiempo,
            Poder::MasDano.duracion()
        );
        // Se acaban al llegar a 0.
        m.jugadores[0].partida.potenciadores[0].tiempo = 1;
        m.paso(&esc, &[Comando::default(); 2]);
        assert!(!m.jugadores[0].partida.tiene(Poder::MasDano));
        assert_eq!(m.jugadores[0].partida.potenciadores.len(), 3);
    }

    /// `Powerups_Update` (powerup.c:1052-1078): el que se acaba deja su hueco al último de la lista
    /// (`--numPowerups`), que se mira en la misma vuelta (`i--`). En los datos del nativo ningún jugador
    /// lleva más de dos a la vez, y con dos da lo mismo quién ocupa el hueco.
    #[test]
    fn al_acabarse_uno_el_ultimo_ocupa_su_hueco() {
        let esc = escenario();
        let mut m = mundo(&esc);
        let p = |poder, tiempo| Potenciador { poder, tiempo };
        m.jugadores[0].partida.potenciadores = vec![
            p(Poder::Cadencia, 1),
            p(Poder::Rebote, 50),
            p(Poder::Aire, 30),
        ];
        m.contar_potenciadores(0, false);
        assert_eq!(
            m.jugadores[0].partida.potenciadores,
            vec![p(Poder::Aire, 29), p(Poder::Rebote, 49)]
        );
    }

    #[test]
    fn con_el_rival_muerto_se_pausan() {
        let esc = escenario();
        let mut m = mundo(&esc);
        m.conceder(0, Poder::Rebote, 0);
        let t = m.jugadores[0].partida.potenciadores[0].tiempo;
        m.empezar_muerte(&esc, 1, Vec3Fx::CERO);
        assert!(m.jugadores[1].partida.marcador);
        assert_eq!(m.jugadores[0].partida.potenciadores[0].tiempo, -t);
        m.contar_potenciadores(0, false);
        assert_eq!(m.jugadores[0].partida.potenciadores[0].tiempo, -t);
        m.reiniciar_potenciadores(1);
        assert_eq!(m.jugadores[0].partida.potenciadores[0].tiempo, t);
        assert!(!m.jugadores[1].partida.marcador);
    }

    /// `Obj_CollideAll` de LEVEL2P con un recogible: prueba con el segundo jugador y luego con el primero
    /// (level/objects.c:1323). Un muerto no lo coge (`Powerup_CanTake`), pero su esfera de límites va a su sitio. El que se
    /// borra al cogerlo aún lo coge el otro: `OBJ_DELETED` se mira tras las piezas (:1363-1374), y no tiene.
    #[test]
    fn el_recogible_y_los_dos_jugadores() {
        let esc = escenario();
        // Los dos a su lado, con `muertos` y si reaparece: quién lo coge y a quién le pone la esfera.
        let coge = |muertos: [bool; 2], reaparece| {
            let mut m = mundo(&esc);
            let h = m.jugadores[1].entidad;
            m.entidades.get_mut(h).unwrap().pos.x = Fx::ent(150);
            m.paso(&esc, &[Comando::default(); 2]);
            m.poner_limites(1);
            m.paso += 1;
            for (j, muerto) in m.jugadores.iter_mut().zip(muertos) {
                j.muerte = u16::from(muerto) * 5;
            }
            let k = m
                .poner_recogible_partida(&esc, 0, [75, 0, 0], [Angulo(0); 3], reaparece)
                .unwrap();
            m.tocar_recogible(&esc, k);
            (
                [0, 1].map(|i| m.jugadores[i].partida.tiene(Poder::MasDano)),
                [0, 1].map(|i| m.jugadores[i].partida.limites.unwrap().paso == m.paso),
                m.recogibles.len(),
            )
        };
        // Escondido (`collideMask` 0) ya no toca al primero.
        assert_eq!(coge([false; 2], Some(5)), ([false, true], [false, true], 1));
        assert_eq!(coge([false; 2], None), ([true; 2], [true; 2], 0));
        assert_eq!(coge([false, true], Some(5)), ([true, false], [true; 2], 1));
        assert_eq!(coge([true, false], None), ([false, true], [true; 2], 0));
        assert_eq!(coge([true; 2], None), ([false; 2], [true; 2], 1));
    }

    /// La esfera de límites del recogible de una entidad no se mueve con él: queda como al crearlo, en su altura de
    /// `Pickup_Create` y sin girar, hasta que se posa (`Powerup_UpdateFalling`) o alguien lo toca (`Obj_UpdateBounds`).
    /// Escondido deja de buscar suelo: vuelve con `Powerup_Update`.
    #[test]
    fn la_esfera_del_recogible_se_queda_donde_se_calculo() {
        let mut esc = escenario();
        esc.recogibles[0].centro = [-8, 0, -25];
        let media = [Angulo(0), Angulo::de_unidades(2048), Angulo(0)];
        let crea = |x, cayendo| {
            let mut m = mundo(&esc);
            let k = m
                .poner_recogible_entidad(&esc, 0, [x, -40, 700], media, Some(5))
                .unwrap();
            m.recogibles[k].cayendo = cayendo;
            (m, k)
        };
        // Al posarse, girada; si no cae, no cambia sola.
        for (cae, z) in [(true, 725), (false, 675)] {
            let (mut m, k) = crea(-3000, cae);
            assert_eq!(m.recogibles[k].centro, Some([-3008, -6, 675]));
            for _ in 0..CADA_CAIDA {
                m.paso(&esc, &[Comando::default(); 2]);
            }
            let x = if cae { -2992 } else { -3008 };
            assert_eq!(m.recogibles[k].centro, Some([x, -6, z]));
            assert!(!m.recogibles[k].cayendo);
        }
        // Un jugador que toca la esfera de antes la pone en su sitio; el que solo toca la de ahora, no.
        let r = esc.recogibles[0].radio;
        for (dz, toca) in [(-1, true), (1, false)] {
            let (mut m, k) = crea(0, true);
            m.paso += 1;
            let lejos = m.jugadores[0].armas.radio_limites + r - 20;
            let l = m.jugadores[0].partida.limites.as_mut().unwrap();
            l.centro = [0, -6, 700 + (dz * lejos) as i16];
            m.tocar_recogible(&esc, k);
            let hay = m.recogibles[k].centro.unwrap();
            assert_eq!(hay, if toca { [8, -40, 725] } else { [-8, -6, 675] });
            assert_eq!(m.recogibles[k].oculto > 0, toca);
            assert_eq!(m.recogibles[k].cayendo, !toca);
        }
    }

    #[test]
    fn el_recogible_se_esconde_y_reaparece() {
        let esc = escenario();
        let mut m = mundo(&esc);
        let k = m
            .poner_recogible_partida(&esc, 0, [0, 0, 0], [Angulo(0); 3], Some(5))
            .unwrap();
        assert_eq!(m.recogibles[k].cuenta, Some(VIDA_RECOGIBLE));
        m.paso(&esc, &[Comando::default(); 2]);
        // Al tocarlo, su esfera de límites vuelve a su sitio (`Obj_UpdateBounds`); la del otro, no.
        let sello = |i: usize| m.jugadores[i].partida.limites.unwrap().paso == m.paso;
        assert!(sello(0) && !sello(1));
        assert!(m.jugadores[0].partida.tiene(Poder::MasDano));
        assert!(m.jugadores[0].partida.anuncio.is_some());
        assert_eq!(m.recogibles[k].oculto, 5);
        for _ in 0..4 {
            m.paso(&esc, &[Comando::default(); 2]);
        }
        assert_eq!(m.recogibles[k].oculto, 1);
        // Sin reaparecer, se borra al cogerlo; lejos de todos, caduca.
        let n = m.recogibles.len();
        m.poner_recogible_partida(&esc, 0, [0, 0, 0], [Angulo(0); 3], None);
        m.paso(&esc, &[Comando::default(); 2]);
        assert!(m.recogibles.len() <= n);
        let k = m
            .poner_recogible_partida(&esc, 0, [-3000, 0, -3000], [Angulo(0); 3], None)
            .unwrap();
        m.recogibles[k].cuenta = Some(2);
        let n = m.recogibles.len();
        m.paso(&esc, &[Comando::default(); 2]);
        assert_eq!(m.recogibles.len(), n);
        m.paso(&esc, &[Comando::default(); 2]);
        assert_eq!(m.recogibles.len(), n - 1);
    }

    #[test]
    fn al_volver_sale_lejos_de_los_demas() {
        let esc = escenario();
        let mut m = mundo(&esc);
        // El rival está en (3000, 0, 0): la salida del origen está a 3000 en planta, la otra a más.
        m.elegir_salida(&esc, 0, Vec3Fx::CERO);
        let p = m.pos_jugador(0);
        assert!(
            distancia_xz(p, Vec3Fx::CERO) >= LEJOS_SALIDA << 16
                || distancia_xz(p, Vec3Fx::de_unidades([4000, 0, 4000])) == 0,
            "{p:?}"
        );
    }

    /// `Player_StartDeath` para el giro del cuerpo (level2p/player.c:298) y `Player_PickSpawnPoint` lo pone en la
    /// salida con el desfase que da `spin` (level/spawn.c:500-501): tras morir, ninguno.
    #[test]
    fn al_volver_de_morir_el_cuerpo_mira_como_la_vista() {
        let mut esc = escenario();
        for s in &mut esc.partida.salidas {
            s.rot = [0, 512, 0];
        }
        let mut m = mundo(&esc);
        m.jugadores[0].herir(i32::MAX);
        let j = &mut m.jugadores[0];
        j.giro.spin = [3 << 16, -30 << 16];
        j.giro.desfase = [5 << 16, 70 << 16];
        let mut pasos = 0;
        while m.jugadores[0].muerte > 0 {
            m.paso(&esc, &[Comando::default(); 2]);
            pasos += 1;
            assert!(pasos < 1000, "no vuelve");
        }
        let g = &m.jugadores[0].giro;
        assert_eq!(g.rot, [0, 512 << 16]);
        assert_eq!((g.spin, g.desfase), ([0; 2], [0; 2]));
    }

    /// Ni `Player_Restart` ni `Player_Reset` (level/player.c, level2p/player.c) borran `knockFrames`, y muerto no corre:
    /// los pasos que le quedan al empujón del golpe mortal lo mueven al volver. Los números son los de
    /// `toma_12_2_633` (T9), del 690 al 697.
    #[test]
    fn el_empujon_sigue_en_la_vida_nueva() {
        for activa in [false, true] {
            let mut esc = escenario();
            esc.partida.activa = activa;
            let mut m = mundo(&esc);
            let j = &mut m.jugadores[0];
            j.herir(i32::MAX);
            j.empuje = Vec3Fx::new(Fx(366_624), Fx(0), Fx(123_648));
            j.empuje_pasos = 8;
            let quietos = [Comando::default(); 2];
            let mut pasos = 0;
            m.paso(&esc, &quietos);
            while m.jugadores[0].muerte > 0 {
                m.paso(&esc, &quietos);
                pasos += 1;
                assert!(pasos < 1000, "no vuelve");
            }
            let p = m.pos_jugador(0);
            for n in 1..=10 {
                m.paso(&esc, &quietos);
                let q = m.pos_jugador(0);
                let dado = n.min(8);
                assert_eq!(
                    [q.x.0 - p.x.0, q.z.0 - p.z.0],
                    [366_624 * dado, 123_648 * dado],
                    "{activa} {n}"
                );
            }
        }
    }

    /// La vida nueva es el mismo `Obj` y el mismo `PlayerCtl`: lo que no escriben `Player_NewLife`, `Player_Restart`,
    /// `Player_Reset` ni `Camera_Init` sigue como estaba al morir, y lo mismo por las dos vías del port, `reaparecer`
    /// (varios jugadores) y `heredar` (uno). La tabla, en el informe de F11b.
    #[test]
    fn la_vida_nueva_conserva_lo_que_no_toca_el_original() {
        let esc = escenario();
        let mut m = mundo(&esc);
        let nuevo = m.jugadores[0].clone();
        let v = |x: i32| Vec3Fx::new(Fx(x), Fx(x + 1), Fx(x + 2));
        let mut e = m.entidad_jugador(0).unwrap().clone();
        let j = &mut m.jugadores[0];
        j.empuje = v(10);
        j.empuje_pasos = 8;
        j.mov = v(20);
        j.pos_segura = v(30);
        j.suelo_y = Fx(40);
        j.vel = v(50);
        j.avance = Fx(60);
        j.asomo = 70;
        j.en_escalera = true;
        for (k, x) in j.ejes.iter_mut().enumerate() {
            (x.valor, x.velocidad) = (80 + k as i32, 90 + k as i32);
        }
        j.previo.acciones = accion::DISPARAR;
        j.modo_previo = 3;
        j.cruz = [100, 101];
        j.desvio = [110, 111];
        j.giro.spin = [120, 121];
        j.dotacion = vec![7];
        let a = &mut j.armas;
        (a.espera, a.auto, a.carga, a.mantenido) = (12, 13, 14, true);
        (a.lanzamiento, a.lanzamiento_espera, a.gastado) = (15, 16, 17);
        (a.zoom, a.zoom_meta, a.zoom_paso) = (500, 501, 5);
        a.anim.vars[2] = 1;
        a.anim.bits = 4;
        // Y lo que sí pone.
        (a.retroceso, a.retroceso_add, a.cambiando) = (1, 1, true);
        (a.apuntando, a.mira, a.zoom_suave) = (true, true, true);
        a.radio_limites = 400;
        a.ranura = 1;
        j.cabeceo = Angulo(5);
        j.ancla = Some(v(0));
        j.en_suelo = true;
        j.gravedad = false;
        j.agacharse(120);
        (j.muerte, j.fundido, j.arma_caida, j.causa) = (9, 9, true, 5);
        (j.sacudida, j.sacudida_pasos, j.ojo) = (3, 3, -80);
        j.golpes = [1; 4];
        j.vida = 0;
        let antes = j.clone();
        let mut hereda = nuevo.clone();
        hereda.heredar(&antes);
        j.reaparecer(&mut e);
        for (via, j) in [("reaparecer", &*j), ("heredar", &hereda)] {
            let k = &antes;
            assert_eq!((j.empuje, j.empuje_pasos), (k.empuje, 8), "{via}");
            assert_eq!((j.mov, j.pos_segura), (k.mov, k.pos_segura), "{via}");
            assert_eq!((j.suelo_y, j.avance), (k.suelo_y, k.avance), "{via}");
            assert_eq!(
                (j.vel.x, j.vel.y, j.vel.z),
                (k.vel.x, Fx(0), k.vel.z),
                "{via}"
            );
            assert_eq!((j.asomo, j.en_escalera), (70, true), "{via}");
            for (x, y) in j.ejes.iter().zip(&k.ejes) {
                assert_eq!((x.valor, x.velocidad), (y.valor, y.velocidad), "{via}");
            }
            assert_eq!(j.ejes.map(|x| x.max), nuevo.ejes.map(|x| x.max), "{via}");
            assert_eq!((&j.previo, j.modo_previo), (&k.previo, 3), "{via}");
            assert_eq!((j.cruz, j.desvio), ([100, 101], [110, 0]), "{via}");
            assert_eq!(
                (j.giro.spin, j.giro.desfase),
                ([120, 121], [120, 121]),
                "{via}"
            );
            assert_eq!(j.dotacion, [7], "{via}");
            let (a, b) = (&j.armas, &k.armas);
            assert_eq!((a.espera, a.auto, a.carga, a.mantenido), (12, 13, 14, true));
            assert_eq!(
                (a.lanzamiento, a.lanzamiento_espera, a.gastado),
                (15, 16, 17),
                "{via}"
            );
            assert_eq!((a.zoom, a.zoom_meta, a.zoom_paso), (500, 501, 5), "{via}");
            assert_eq!((&a.anim.vars, a.anim.bits), (&b.anim.vars, 4), "{via}");
            assert_eq!((a.retroceso, a.retroceso_add, a.cambiando), (0, 0, false));
            assert_eq!((a.apuntando, a.mira, a.zoom_suave), (false, false, false));
            assert_eq!((a.radio_limites, a.municion.len()), (200, 0), "{via}");
            // `Player_Reset` pone `slot` a 0; el arma sigue siendo la de antes hasta `Player_Restart`.
            assert_eq!((a.slot(), a.ranura), (0, 1), "{via}");
            assert_eq!((j.cabeceo, j.ancla), (nuevo.inicio.cabeceo, None), "{via}");
            assert_eq!((j.en_suelo, j.gravedad, j.agachado), (false, true, false));
            assert_eq!(
                (j.muerte, j.fundido, j.arma_caida, j.causa),
                (0, 0, false, -1)
            );
            assert_eq!((j.sacudida, j.sacudida_pasos, j.ojo), (0, 0, nuevo.ojo));
            assert_eq!((j.golpes, j.vida), ([0; 4], j.vida_max), "{via}");
            assert!(j.reaparecido, "{via}");
        }
    }

    /// `Player_StartDeath`: la cámara pasa a su cuerpo (`CAM_BODY`) cuando la de ese paso ya había actualizado, con el
    /// cuerpo dibujado en el paso anterior, y su arma deja de dibujarse (`PL_DEATH_FADE_OUT`). Al volver, la primera
    /// persona y el arma.
    #[test]
    fn el_muerto_mira_desde_su_cuerpo() {
        use crate::cuerpo::{Hueso, Postura};
        let mut esc = escenario();
        for k in 0..2 {
            esc.partida.cuerpos[k] = vec![
                AnimCuerpo {
                    ultimo: 7,
                    rapidez: 0x1_0000,
                    ..Default::default()
                };
                0x2E
            ];
            let q = vec![[0, 0, 0, 0x1000]; 22];
            // La raíz baja 10 en cada fotograma.
            let clip = (0..8).map(|f| Postura {
                q: q.clone(),
                raiz: [0, f * 10, 0],
            });
            esc.partida.modelos[k].poses = vec![clip.collect(); 0x30];
            esc.partida.modelos[k].huesos = (0..22)
                .map(|j| Hueso {
                    junta: j,
                    padre: j.checked_sub(1),
                    pos: [0, if j == 13 { -200 } else { 0 }, 0],
                })
                .collect();
        }
        let mut m = mundo(&esc);
        let quietos = [Comando::default(); 2];
        m.paso(&esc, &quietos);
        m.jugadores[0].herir(i32::MAX);
        m.paso(&esc, &quietos);
        let visible = |m: &Mundo| m.jugadores[0].partida.visible.clone().unwrap();
        assert!(m.jugadores[0].muerte > 0 && visible(&m).vista.is_none());
        assert!(m.jugadores[0].arma_caida);
        for _ in 0..3 {
            let mut antes = visible(&m);
            m.paso(&esc, &quietos);
            antes.mirar_muerto(m.jugadores[0].giro.rot[1] >> 16, 0);
            let mira = visible(&m).vista;
            assert!(mira.is_some() && mira == antes.vista);
        }
        let mut pasos = 0;
        while m.jugadores[0].muerte > 0 {
            assert!(m.jugadores[0].partida.cuerpo.is_some());
            m.paso(&esc, &quietos);
            pasos += 1;
            assert!(pasos < 1000, "no vuelve");
        }
        // Sin el cuerpo del muerto, que lo dibujaría como tal (`Mundo::posar_cuerpos`).
        assert!(m.jugadores[0].partida.cuerpo.is_none());
        assert!(visible(&m).vista.is_none() && !m.jugadores[0].arma_caida);
    }

    /// `Player_Taunt` (level2p/player.c:3536-3562) y `PlayerBody_Update` (:712-714): cada dirección de la cruceta tiene
    /// su animación, la 0x2B, la 0x2C o la 0x2D, y empieza en el paso en que se pide.
    #[test]
    fn el_cuerpo_se_burla_en_el_mismo_paso() {
        let mut esc = escenario();
        for a in &mut esc.partida.cuerpos {
            *a = vec![AnimCuerpo::default(); 0x2E];
        }
        for x in &mut esc.partida.modelos {
            x.poses = vec![vec![crate::cuerpo::Postura::default()]];
        }
        let casos = [
            (0, 0x2C),
            (boton::ARRIBA, 0x2B),
            (boton::ABAJO, 0x2B),
            (boton::DERECHA, 0x2D),
            (boton::IZQUIERDA, 0x2C),
            // De lado con el esquema 1 no es la cruceta.
            (boton::R1, 0x2C),
        ];
        for (cruceta, anim) in casos {
            let mut m = mundo(&esc);
            m.paso(&esc, &[Comando::default(); 2]);
            let c = crate::mando::comando(
                &m.jugadores[0].mando.config(),
                &crate::mando::Pad {
                    botones: cruceta | boton::CUADRADO,
                    ..Default::default()
                },
            );
            assert!(c.tiene(crate::accion::USAR));
            let cuerpo = |m: &Mundo| {
                let v = m.jugadores[0].partida.visible.as_ref().unwrap();
                (v.anim, v.burla)
            };
            // Sin una baja no hay burla.
            let mut sin = m.clone();
            sin.paso(&esc, &[c, Comando::default()]);
            assert!(!(0x2B..=0x2D).contains(&cuerpo(&sin).0));
            m.jugadores[0].partida.burla = true;
            m.paso(&esc, &[c, Comando::default()]);
            assert_eq!(cuerpo(&m), (anim, 0), "{cruceta:#x}");
            assert!(!m.jugadores[0].partida.burla);
        }
    }

    /// El potenciador de transporte (level2p/player.c:1134-1137) coloca al jugador en una salida sin parar el giro del
    /// cuerpo, que pasa a ser su desfase (`Player_PickSpawnPoint`, level/spawn.c:500-501).
    #[test]
    fn la_salida_deja_el_giro_como_desfase() {
        let mut esc = escenario();
        for s in &mut esc.partida.salidas {
            s.rot = [0, 512, 0];
        }
        let mut m = mundo(&esc);
        let j = &mut m.jugadores[0];
        j.giro.spin = [3 << 16, -30 << 16];
        j.giro.desfase = [5 << 16, 70 << 16];
        m.elegir_salida(&esc, 0, Vec3Fx::CERO);
        let g = &m.jugadores[0].giro;
        assert_eq!(g.rot, [0, 512 << 16]);
        assert_eq!(g.spin, [3 << 16, -30 << 16]);
        assert_eq!(g.desfase, g.spin);
    }

    /// Un mundo con el jugador 0 y su esfera de límites quietos, y el centro de esta.
    fn con_esfera(esc: &Escenario) -> (Mundo, [i16; 3]) {
        let mut m = mundo(esc);
        for _ in 0..3 {
            m.paso(esc, &[Comando::default(); 2]);
        }
        m.poner_limites(0);
        let l = m.jugadores[0].partida.limites.unwrap();
        (m, l.centro)
    }

    fn centro_esfera(m: &Mundo) -> [i16; 3] {
        m.jugadores[0].partida.limites.unwrap().centro
    }

    /// `Obj_TrackBounds` arrastra la esfera con `pos - prevPos`, y `prevPos` la guarda `Obj_Move` (level/objects.c:1505)
    /// después de que `Player_Control` haya vuelto al ancla al soltar la mira (level2p/player.c:3103): la esfera se queda
    /// donde estaba asomado. `safePos` tampoco lo sigue hasta `Obj_Move`.
    #[test]
    fn soltar_la_mira_no_arrastra_la_esfera() {
        let esc = escenario();
        let (mut m, _) = con_esfera(&esc);
        let ancla = m.pos_jugador(0);
        let h = m.jugadores[0].entidad;
        m.entidades.get_mut(h).unwrap().pos.x += Fx::ent(70);
        m.paso(&esc, &[Comando::default(); 2]);
        m.poner_limites(0);
        let asomado = centro_esfera(&m);
        m.jugadores[0].ancla = Some(ancla);
        for _ in 0..5 {
            m.paso(&esc, &[Comando::default(); 2]);
            assert_eq!(m.pos_jugador(0), ancla);
            assert_eq!(centro_esfera(&m), asomado);
        }
        assert_eq!(asomado[0] - (ancla.x.0 >> 16) as i16, 70);
    }

    /// Al soltar la mira, `Player_Control` cambia `pos` y no `safePos`: si en el ancla `Obj_Move` no encuentra suelo, el
    /// jugador vuelve a donde estaba asomado (level/objects.c:1801 la guardó allí), no al ancla. Con paredes de por
    /// medio, las corridas `ancla_12_2_pared*` de T9.
    #[test]
    fn soltar_la_mira_deja_safe_pos() {
        let esc = escenario();
        let (mut m, _) = con_esfera(&esc);
        let asomado = m.pos_jugador(0);
        m.jugadores[0].ancla = Some(Vec3Fx::de_unidades([6000, 0, 0]));
        m.paso(&esc, &[Comando::default(); 2]);
        assert_eq!(m.pos_jugador(0), asomado);
        assert!(m.jugadores[0].ancla.is_none());
    }

    /// Apuntando, `Player_Control` devuelve la altura a la del ancla antes de `Obj_Move` (level2p/player.c:3135): con
    /// velocidad de caída vuelve a caer en cada paso y la esfera la suma cada vez, aunque él no baje.
    #[test]
    fn apuntar_cayendo_arrastra_la_esfera() {
        let esc = escenario();
        let (mut m, _) = con_esfera(&esc);
        let apunta = Comando {
            acciones: accion::APUNTAR,
            ..Default::default()
        };
        let h = m.jugadores[0].entidad;
        m.entidades.get_mut(h).unwrap().pos.y -= Fx::ent(500);
        m.paso(&esc, &[apunta, Comando::default()]);
        assert!(m.jugadores[0].ancla.is_some());
        m.jugadores[0].vel.y = Fx::ent(10);
        m.paso(&esc, &[apunta, Comando::default()]);
        let (y, c) = (m.pos_jugador(0).y, centro_esfera(&m));
        for n in 1..=4 {
            m.paso(&esc, &[apunta, Comando::default()]);
            assert_eq!(m.pos_jugador(0).y, y, "{n}");
            assert_eq!(centro_esfera(&m), [c[0], c[1] + 10 * n, c[2]], "{n}");
        }
    }

    /// `Player_UpdateMounted` también coloca al jugador en su `onUpdate`: bajarse del arma fija y volver a donde estaba
    /// no arrastra la esfera.
    #[test]
    fn bajarse_del_arma_fija_no_arrastra_la_esfera() {
        let esc = escenario();
        let (mut m, c) = con_esfera(&esc);
        let guardada = m.pos_jugador(0) + Vec3Fx::de_unidades([300, 0, 0]);
        m.jugadores[0].montado = Some(crate::arma_fija::Montado {
            arma: None,
            guardada,
            mira: 0,
        });
        m.paso(&esc, &[Comando::default(); 2]);
        assert_eq!(m.pos_jugador(0), guardada);
        assert_eq!(centro_esfera(&m), c);
    }

    /// El transporte (level2p/player.c:1134-1137) cambia al jugador de sitio en su `onUpdate`, antes de leer el mando y
    /// de `Obj_Move`: sale andando de la salida en ese mismo paso, `prevPos` es la salida (la esfera se queda en el
    /// sitio viejo hasta que toca ponerla: `blk_b` de la revisión, del paso 1641 al 1664) y el salto cuenta entero
    /// como movimiento del cuerpo. No toca la velocidad ni el giro.
    #[test]
    fn el_transporte_es_antes_de_moverse() {
        let mut esc = escenario();
        esc.duraciones = vec![vec![10; 0x40]];
        for s in &mut esc.partida.salidas {
            s.pos = [4000, 0, -1500];
        }
        for c in esc.partida.cuerpos.iter_mut().take(2) {
            *c = vec![
                AnimCuerpo {
                    ultimo: 7,
                    rapidez: 0x1_0000,
                    ..Default::default()
                };
                0x2E
            ];
        }
        let (mut m, _) = con_esfera(&esc);
        m.conceder(0, Poder::Transporte, 0);
        let v = crate::cuerpo::CuerpoVisible::new(m.pos_jugador(0), &[]);
        m.jugadores[0].partida.visible = Some(Box::new(v));
        let anda = Comando {
            andar: 127,
            ..Default::default()
        };
        for _ in 0..4 {
            m.paso(&esc, &[anda, Comando::default()]);
        }
        let mut quieto = m.clone();
        let (desde, c) = (m.pos_jugador(0), centro_esfera(&m));
        let usa = Comando {
            acciones: accion::USAR,
            ..anda
        };
        m.paso(&esc, &[usa, Comando::default()]);
        // El mismo paso sin transportarse: lo que se mueve.
        quieto.paso(&esc, &[anda, Comando::default()]);
        let resta = |a: Vec3Fx, b: Vec3Fx| Vec3Fx::new(a.x - b.x, a.y - b.y, a.z - b.z);
        let movido = resta(quieto.pos_jugador(0), desde);
        assert!(movido.x.0 != 0 || movido.z.0 != 0);
        let salida = Vec3Fx::de_unidades([4000, 0, -1500]);
        assert_eq!(m.jugadores[0].pos_previa, salida);
        assert_eq!(m.pos_jugador(0), salida + movido);
        assert_eq!(m.jugadores[0].vel, quieto.jugadores[0].vel);
        assert_eq!(centro_esfera(&m), centro_esfera(&quieto));
        assert!((centro_esfera(&m)[0] - c[0]).abs() < 100);
        // El cuerpo vio el salto en ese paso.
        let v = |m: &Mundo| m.jugadores[0].partida.visible.as_ref().unwrap().pos_previa;
        let (a, b) = (v(&m), v(&quieto));
        assert_eq!(resta(a, b), resta(salida, desde));
        // Suena donde estaba.
        assert!(m.sonidos.iter().any(|s| s.muestra == snd0::TRANSPORTE
            && s.pos == [desde.x, desde.y, desde.z].map(|c| c.0 >> 16)));
    }

    /// El que vuelve a la vida lo hace después de los choques (`Level_Respawn`): el salto a la salida no arrastra su
    /// esfera nueva ni es un movimiento suyo, y en el paso siguiente la mueve lo que lo mueva a él.
    #[test]
    fn la_vuelta_no_arrastra_la_esfera() {
        let esc = escenario();
        let mut m = mundo(&esc);
        m.jugadores[0].herir(i32::MAX);
        m.jugadores[0].empuje = Vec3Fx::new(Fx(-3 << 16), Fx(0), Fx(-6 << 16));
        m.jugadores[0].empuje_pasos = 8;
        m.paso(&esc, &[Comando::default(); 2]);
        while m.jugadores[0].muerte > 0 {
            m.paso(&esc, &[Comando::default(); 2]);
        }
        let salida = m.pos_jugador(0);
        assert_eq!(m.jugadores[0].pos_previa, salida);
        let c = limites_en_su_sitio(&m.jugadores[0], m.entidad_jugador(0).unwrap());
        for n in 1..=8 {
            m.paso(&esc, &[Comando::default(); 2]);
            assert_eq!(centro_esfera(&m)[0], c[0] - 3 * n);
            assert_eq!(centro_esfera(&m)[2], c[2] - 6 * n);
        }
    }

    #[test]
    fn los_mandos_al_reves() {
        let c = Comando {
            andar: 100,
            lateral: -50,
            girar: 20,
            mirar: -10,
            ..Default::default()
        };
        let r = MandosCambiados::REVES.aplicar(c, false);
        assert_eq!((r.andar, r.lateral, r.girar, r.mirar), (-100, 50, -20, 10));
        // Con la vista invertida, el comando ya trae el cabeceo del revés (10 con el mando que sin
        // invertir da −10): al revés, al contrario de como lo tiene el jugador (`flip = !flip`), el del
        // mando sin invertir.
        let inv = Comando { mirar: 10, ..c };
        let r = MandosCambiados::reves(true).aplicar(inv, true);
        assert_eq!((r.andar, r.lateral, r.girar, r.mirar), (-100, 50, -20, -10));
        // Al azar el cabeceo no mira la vista del jugador (`flip` sale del azar).
        let m = MandosCambiados {
            flip: false,
            ..MandosCambiados::NORMAL
        };
        assert_eq!(m.aplicar(inv, true).mirar, -10);
    }

    /// Lo que lee el original de los cuatro controles con los mandos `m` y el mando `p` (`PlayerAxis`:
    /// `CtlDigitalUpdate` y, sin dirección, `CtlAxisValue`), en el signo del comando.
    fn del_mando(m: &MandosCambiados, p: &crate::mando::Pad) -> [i8; 4] {
        let pulsado = |b: u16| p.botones & b == b;
        let triangulo = pulsado(boton::TRIANGULO);
        let habilitado = [!triangulo, true, triangulo, true];
        std::array::from_fn(|k| {
            let [neg, pos] = m.botones[k];
            let v = if habilitado[k] && pulsado(neg) {
                -127
            } else if habilitado[k] && pulsado(pos) {
                127
            } else {
                i32::from(crate::mando::stick(p.ejes[usize::from(m.sticks[k])]))
            };
            let rev = if k == 2 { m.flip } else { m.inv };
            let v = if rev { -v } else { v };
            (if k % 2 == 0 { -v } else { v }) as i8
        })
    }

    #[test]
    fn los_mandos_cambiados_leen_el_mando_del_comando() {
        // Con el mando que da cada comando (`mando::pad`, el del nativo del oráculo), los mandos
        // cambiados dan lo que leería el original: sin cambiar, el mismo comando; al revés, los ejes
        // cambiados de signo; al azar, cada control con su stick y sus botones.
        use crate::comando::accion;
        use crate::mando::{Pad, comando, esquema, pad};
        let uno = esquema(1, false);
        let ejes = [0u8, 0x40, 0x80, 0x99, 0xC0, 0xFF];
        let mut rand = crate::rand::Rand::new(7);
        let azar: Vec<MandosCambiados> =
            (0..64).map(|_| MandosCambiados::azar(&mut rand)).collect();
        let mut vistos = 0;
        for botones in (0..=u16::MAX).step_by(251) {
            for (i, &a) in ejes.iter().enumerate() {
                for &b in &ejes {
                    let c = comando(
                        &uno,
                        &Pad {
                            botones,
                            ejes: [a, b, ejes[(i + 2) % ejes.len()], b ^ 0x55],
                        },
                    );
                    // Los trucos (L1, L2, R1 y R2 a la vez) no van en la partida (`Mundo::paso`): el
                    // comando no lleva L1 y R1 juntos, y aquí tampoco.
                    if c.tiene(accion::TRUCO_SALTO) || c.tiene(accion::TRUCO_DANO) {
                        continue;
                    }
                    let p = pad(&uno, &c).unwrap();
                    assert_eq!(MandosCambiados::NORMAL.aplicar(c, false), c, "{p:?}");
                    let r = MandosCambiados::REVES.aplicar(c, false);
                    assert_eq!(
                        [r.andar, r.lateral, r.mirar, r.girar],
                        [-c.andar, -c.lateral, -c.mirar, -c.girar],
                        "{p:?}"
                    );
                    for m in &azar {
                        let r = m.aplicar(c, false);
                        assert_eq!(
                            [r.andar, r.lateral, r.mirar, r.girar],
                            del_mando(m, &p),
                            "{m:?} {p:?}"
                        );
                        vistos += 1;
                    }
                }
            }
        }
        assert!(vistos > 500_000, "{vistos}");
    }

    #[test]
    fn los_mandos_al_azar_del_nativo() {
        // `CtlLoadSchemeAltered(0, 1, 0, 2)` de recoger_12_2 (paso 1417) con la semilla 1365130408:
        // sticks 0, 2, 1 y 3, cabeceo del revés, y los botones de `CtlDigitalSetButtons`.
        let mut r = crate::rand::Rand::new(1_365_130_408);
        let m = MandosCambiados::azar(&mut r);
        assert_eq!(r.estado(), 2_851_539_523);
        assert_eq!(m.sticks, [0, 2, 1, 3]);
        assert_eq!((m.inv, m.flip), (false, true));
        assert_eq!(
            m.botones,
            [
                [0x8000, 0x2000],
                [0x8000, 0x2000],
                [0x8000, 0x2000],
                [0x1000, 0x4000]
            ]
        );
    }
}
