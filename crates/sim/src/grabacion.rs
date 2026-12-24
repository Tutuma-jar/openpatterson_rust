//! Grabaciones (cómo empieza la partida y los comandos de cada paso) y trazas (cómo va el estado en
//! cada paso). Una grabación reproducida da siempre la misma traza: es la base de las pruebas de
//! regresión, de la red y de las repeticiones.

use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::comando::Comando;
use crate::escenario::Escenario;
use crate::mando::OpcionesMando;
use crate::mundo::Mundo;

/// Versión del formato de [`Grabacion`]. Sube cuando cambia el formato o la simulación de forma que
/// las grabaciones viejas ya no dan lo mismo.
pub const VERSION: u32 = 9;

/// Firma del principio de un archivo de grabación (`.opgrab`).
const FIRMA: &[u8; 8] = b"OPGRAB\r\n";

/// Cómo empieza una partida: lo que, además de los comandos, decide el resultado.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arranque {
    /// Nivel, `misión_nivel` (`1_1`).
    pub nivel: String,
    /// Semilla del generador de la simulación.
    pub semilla: u32,
    pub jugadores: u8,
    /// La animación con la que empiezan las entidades animadas que la tienen.
    pub animacion: Option<u16>,
    /// Dónde empieza el jugador 0 si no es en su inicio: x, y, z del ojo (unidades del mundo) y
    /// guiñada y cabeceo (4096 por vuelta).
    pub vista: Option<[i32; 5]>,
    /// Las opciones de la partida (las de la pantalla de dos jugadores de la shell) y los trucos
    /// encendidos ([`OpcionesPartida::trucos`]).
    pub partida: OpcionesPartida,
}

impl Arranque {
    /// Con el truco `t` ([`truco`]) encendido.
    pub fn truco(&self, t: u32) -> bool {
        self.partida.trucos & t != 0
    }
}

/// Las opciones de la partida, las que LEVEL y LEVEL2P leen de la shell (`g_MultLimit`,
/// `g_MultWeapons`, `g_MultChar1`/`2` y `g_GameOpts.cheatsOn`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpcionesPartida {
    /// La opción de límites (`g_MultLimit`: índice de `g_KillLimits` y `g_TimeLimits`); sin ella, la
    /// partida no acaba.
    pub limite: Option<u8>,
    /// El juego de armas (`g_MultWeapons`, 0 a 4: `Set1` a `Set5`), en los mapas de partida.
    pub armas: u8,
    /// Los personajes de los jugadores 0 y 1 (`g_MultChar1`, `g_MultChar2`: índices de `g_CharNames`),
    /// en los mapas de partida. Los demás jugadores llevan el de su paridad.
    pub personajes: [u8; 2],
    /// Los trucos encendidos (`g_GameOpts.cheatsOn`, bits de [`truco`]).
    pub trucos: u32,
    /// Con el código de medalla de la shell (`GameOpts.medalCode`, la contraseña `Code_SetMedalCode`), la salud con
    /// que empieza cada vida del jugador: la guardada para el nivel (`LevelRec.health`; `Player_NewLife`,
    /// main_loop.c:312-318). Sin él, la llena. Solo en LEVEL. Desde la versión 7.
    pub salud: Option<i32>,
    /// Las opciones de control de cada jugador (las de la pantalla de control de la shell que
    /// `PlayerApplyOptions` lleva al nivel), por número de jugador; los que no tienen, las de serie
    /// ([`OpcionesMando::default`]). Desde la versión 8.
    pub mandos: Vec<OpcionesMando>,
}

impl OpcionesPartida {
    /// Las opciones de control del jugador `i`.
    pub fn mando(&self, i: usize) -> OpcionesMando {
        self.mandos.get(i).copied().unwrap_or_default()
    }
}

/// [`OpcionesPartida`] de la versión 7, sin [`OpcionesPartida::mandos`].
#[derive(Deserialize)]
struct OpcionesPartidaV7 {
    limite: Option<u8>,
    armas: u8,
    personajes: [u8; 2],
    trucos: u32,
    salud: Option<i32>,
}

/// [`Arranque`] de la versión 7.
#[derive(Deserialize)]
struct ArranqueV7 {
    nivel: String,
    semilla: u32,
    jugadores: u8,
    animacion: Option<u16>,
    vista: Option<[i32; 5]>,
    partida: OpcionesPartidaV7,
}

/// [`Grabacion`] de la versión 7.
#[derive(Deserialize)]
struct GrabacionV7 {
    _version: u32,
    arranque: ArranqueV7,
    comandos: Vec<Vec<Comando>>,
}

/// [`OpcionesPartida`] de las versiones 5 y 6, sin [`OpcionesPartida::salud`].
#[derive(Deserialize)]
struct OpcionesPartidaV6 {
    limite: Option<u8>,
    armas: u8,
    personajes: [u8; 2],
    trucos: u32,
}

impl From<OpcionesPartidaV6> for OpcionesPartida {
    fn from(o: OpcionesPartidaV6) -> Self {
        Self {
            limite: o.limite,
            armas: o.armas,
            personajes: o.personajes,
            trucos: o.trucos,
            salud: None,
            mandos: Vec::new(),
        }
    }
}

/// [`Arranque`] de la versión 6.
#[derive(Deserialize)]
struct ArranqueV6 {
    nivel: String,
    semilla: u32,
    jugadores: u8,
    animacion: Option<u16>,
    vista: Option<[i32; 5]>,
    partida: OpcionesPartidaV6,
}

/// [`Grabacion`] de la versión 6.
#[derive(Deserialize)]
struct GrabacionV6 {
    _version: u32,
    arranque: ArranqueV6,
    comandos: Vec<Vec<Comando>>,
}

/// Bits de [`OpcionesPartida::trucos`] (`CHEAT_*`, decomp: `level.h:400-407`). [`TAF`](truco::TAF) y
/// [`ALAMBRE`](truco::ALAMBRE) no cambian la simulación: son de la carga y del dibujo.
pub mod truco {
    /// `CHEAT_DROPS` (0x1): lo que suelta un jugador al morir es un potenciador al azar, de su dueño
    /// (solo en la partida).
    pub const SOLTAR: u32 = 0x1;
    /// `CHEAT_TAF` (0x2): las texturas alternativas, `{nivel}1.TAF` (`level_entry`: `g_TafVariant`).
    pub const TAF: u32 = 0x2;
    /// `CHEAT_ALARM` (0x4): las alarmas suenan con un sonido al azar (`Alarm_Create`). Solo en LEVEL.
    pub const ALARMA: u32 = 0x4;
    /// `CHEAT_WIREFRAME` (0x8): el escenario en alambre (`level_entry`: `g_TspDebugDraw`).
    pub const ALAMBRE: u32 = 0x8;
    /// `CHEAT_RAPID_FIRE` (0x10): menos espera entre disparos (`Player_Fire`). Solo en LEVEL.
    pub const FUEGO_RAPIDO: u32 = 0x10;
    /// `CHEAT_RICOCHET` (0x20): las balas, perdigones y cohetes del jugador rebotan
    /// (`Bullet_Create`, `Pellet_Create`, `Rocket_Create`). Solo en LEVEL; en LEVEL2P es un potenciador.
    pub const REBOTE: u32 = 0x20;
    /// `CHEAT_AMMO` (0x40): todas las armas del nivel llenas al empezar (`Player_Restart`) y munición
    /// infinita (`Player_Reload`, `Player_ThrowGrenade`). Sin él, una partida nueva empieza sin
    /// munición (`g_GameOpts.mis[].lv[].ammo` a −1).
    pub const MUNICION: u32 = 0x40;
    /// `CHEAT_INVINCIBLE` (0x80): nada le quita salud al jugador (`Player_OnDamage`). Solo en LEVEL.
    pub const INVENCIBLE: u32 = 0x80;
    /// Los que también valen en la partida a dos (LEVEL2P): los demás son de `src/level` o, en
    /// LEVEL2P, potenciadores.
    pub const DE_PARTIDA: u32 = SOLTAR | TAF | ALAMBRE | MUNICION;
}

impl Default for OpcionesPartida {
    /// Sin límites, el primer juego de armas, JIMMY contra GUNTHER y sin trucos.
    fn default() -> Self {
        Self {
            limite: None,
            armas: 0,
            personajes: [1, 0],
            trucos: 0,
            salud: None,
            mandos: Vec::new(),
        }
    }
}

/// [`Arranque`] de la versión 5, con la munición llena aparte de los trucos.
#[derive(Deserialize)]
struct ArranqueV5 {
    nivel: String,
    semilla: u32,
    jugadores: u8,
    animacion: Option<u16>,
    vista: Option<[i32; 5]>,
    municion_llena: bool,
    partida: OpcionesPartidaV6,
}

/// [`Grabacion`] de la versión 5.
#[derive(Deserialize)]
struct GrabacionV5 {
    _version: u32,
    arranque: ArranqueV5,
    comandos: Vec<Vec<Comando>>,
}

/// [`Arranque`] de la versión 4, sin [`OpcionesPartida`].
#[derive(Deserialize)]
struct ArranqueV4 {
    nivel: String,
    semilla: u32,
    jugadores: u8,
    animacion: Option<u16>,
    vista: Option<[i32; 5]>,
    municion_llena: bool,
}

/// [`Grabacion`] de la versión 4.
#[derive(Deserialize)]
struct GrabacionV4 {
    _version: u32,
    arranque: ArranqueV4,
    comandos: Vec<Vec<Comando>>,
}

/// Una grabación.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grabacion {
    pub version: u32,
    pub arranque: Arranque,
    /// Por paso, un comando por jugador.
    pub comandos: Vec<Vec<Comando>>,
}

impl Grabacion {
    pub fn new(arranque: Arranque) -> Self {
        Self {
            version: VERSION,
            arranque,
            comandos: Vec::new(),
        }
    }

    /// El archivo: la firma y la grabación con `postcard`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = FIRMA.to_vec();
        out.extend(postcard::to_allocvec(self).expect("serializar en memoria no falla"));
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let datos = bytes
            .strip_prefix(FIRMA)
            .ok_or("no es una grabación (falta la firma OPGRAB)")?;
        // La versión va la primera: las de la 4, la 5 y la 6 se leen con su forma. La 4 pasa con las
        // opciones de partida por defecto (la simulación de un jugador no ha cambiado); en la 4 y la 5, la
        // munición llena pasa a ser el truco de munición ([`truco::MUNICION`]); hasta la 6, sin la salud
        // del código de medalla; hasta la 7, sin las opciones de control (las de serie).
        let (version, _) = postcard::take_from_bytes::<u32>(datos)
            .map_err(|e| format!("grabación dañada: {e}"))?;
        if version == 7 {
            let g: GrabacionV7 =
                postcard::from_bytes(datos).map_err(|e| format!("grabación dañada: {e}"))?;
            let a = g.arranque;
            let o = a.partida;
            return Ok(Self {
                version: VERSION,
                arranque: Arranque {
                    nivel: a.nivel,
                    semilla: a.semilla,
                    jugadores: a.jugadores,
                    animacion: a.animacion,
                    vista: a.vista,
                    partida: OpcionesPartida {
                        limite: o.limite,
                        armas: o.armas,
                        personajes: o.personajes,
                        trucos: o.trucos,
                        salud: o.salud,
                        mandos: Vec::new(),
                    },
                },
                comandos: g.comandos,
            });
        }
        if version == 6 {
            let g: GrabacionV6 =
                postcard::from_bytes(datos).map_err(|e| format!("grabación dañada: {e}"))?;
            let a = g.arranque;
            return Ok(Self {
                version: VERSION,
                arranque: Arranque {
                    nivel: a.nivel,
                    semilla: a.semilla,
                    jugadores: a.jugadores,
                    animacion: a.animacion,
                    vista: a.vista,
                    partida: a.partida.into(),
                },
                comandos: g.comandos,
            });
        }
        if version == 5 {
            let g: GrabacionV5 =
                postcard::from_bytes(datos).map_err(|e| format!("grabación dañada: {e}"))?;
            let a = g.arranque;
            let mut partida: OpcionesPartida = a.partida.into();
            if a.municion_llena {
                partida.trucos |= truco::MUNICION;
            }
            return Ok(Self {
                version: VERSION,
                arranque: Arranque {
                    nivel: a.nivel,
                    semilla: a.semilla,
                    jugadores: a.jugadores,
                    animacion: a.animacion,
                    vista: a.vista,
                    partida,
                },
                comandos: g.comandos,
            });
        }
        if version == 4 {
            let g: GrabacionV4 =
                postcard::from_bytes(datos).map_err(|e| format!("grabación dañada: {e}"))?;
            let a = g.arranque;
            return Ok(Self {
                version: VERSION,
                arranque: Arranque {
                    nivel: a.nivel,
                    semilla: a.semilla,
                    jugadores: a.jugadores,
                    animacion: a.animacion,
                    vista: a.vista,
                    partida: OpcionesPartida {
                        trucos: if a.municion_llena { truco::MUNICION } else { 0 },
                        ..OpcionesPartida::default()
                    },
                },
                comandos: g.comandos,
            });
        }
        let g: Self = postcard::from_bytes(datos).map_err(|e| format!("grabación dañada: {e}"))?;
        // La 8 tiene la forma de la 9, que solo cambia la simulación: el cuerpo del jugador gira hacia la mira.
        if !matches!(g.version, 8 | VERSION) {
            return Err(format!(
                "grabación de la versión {}, se espera la {VERSION}",
                g.version
            ));
        }
        Ok(Self {
            version: VERSION,
            ..g
        })
    }
}

/// La traza: una línea de texto por paso, para que un cambio se vea con un `diff`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Traza {
    pub lineas: Vec<String>,
}

impl Traza {
    /// La línea del estado de `m`: el paso, la huella y, por jugador, su posición (16.16 en
    /// hexadecimal), guiñada y cabeceo, y su salud (16.16), ranura, cargador y munición.
    pub fn linea(m: &Mundo) -> String {
        let mut s = format!("{:6} {:016X}", m.paso, m.huella());
        for j in &m.jugadores {
            if let Some(e) = m.entidades.get(j.entidad) {
                let _ = write!(
                    s,
                    " | {:08X} {:08X} {:08X} {:07X} {:08X} {:06X} {} {} {}",
                    e.pos.x.0,
                    e.pos.y.0,
                    e.pos.z.0,
                    e.rot[1].0,
                    j.cabeceo.0,
                    j.vida,
                    j.armas.slot(),
                    j.armas
                        .cargador
                        .get(usize::from(j.armas.ranura))
                        .unwrap_or(&0),
                    j.armas
                        .municion
                        .get(usize::from(j.armas.ranura))
                        .unwrap_or(&0),
                );
            }
        }
        s
    }

    pub fn anotar(&mut self, m: &Mundo) {
        self.lineas.push(Self::linea(m));
    }

    /// La huella del último paso.
    pub fn ultima(&self) -> Option<&str> {
        self.lineas.last().map(String::as_str)
    }

    pub fn texto(&self) -> String {
        let mut s = self.lineas.join("\n");
        s.push('\n');
        s
    }

    pub fn from_texto(s: &str) -> Self {
        Self {
            lineas: s.lines().map(str::to_string).collect(),
        }
    }

    /// El primer paso en que `self` y `otra` difieren (por número de línea, desde 0), si lo hay.
    pub fn primera_diferencia(&self, otra: &Traza) -> Option<usize> {
        let n = self.lineas.len().max(otra.lineas.len());
        (0..n).find(|&i| self.lineas.get(i) != otra.lineas.get(i))
    }
}

/// Reproduce los comandos de `g` sobre `m` (ya preparado con su arranque) en el escenario `esc` y
/// devuelve la traza: la línea del estado inicial y una por paso.
pub fn reproducir(m: &mut Mundo, esc: &Escenario, g: &Grabacion) -> Traza {
    let mut t = Traza::default();
    t.anotar(m);
    for c in &g.comandos {
        m.paso(esc, c);
        t.anotar(m);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fijo::{Angulo, Vec3Fx};
    use crate::jugador::Inicio;
    use crate::suelo::pruebas::{suelo_plano, zona};

    fn escenario() -> Escenario {
        Escenario {
            zonas: vec![zona(
                [-3000, -3000, 3000, 3000],
                &suelo_plano(-3000, -3000, 3000, 3000, 0),
            )],
            ..Default::default()
        }
    }

    fn grabacion() -> Grabacion {
        let mut g = Grabacion::new(Arranque {
            nivel: "1_1".into(),
            semilla: 3,
            jugadores: 2,
            animacion: Some(4),
            vista: None,
            partida: Default::default(),
        });
        for i in 0..50 {
            g.comandos.push(vec![
                Comando {
                    andar: 127,
                    guinada: i * 0x10_0000,
                    ..Default::default()
                },
                Comando {
                    lateral: -64,
                    ..Default::default()
                },
            ]);
        }
        g
    }

    fn mundo() -> Mundo {
        let mut m = Mundo::new(3);
        for x in [0, 500] {
            m.add_jugador(Inicio {
                pos: Vec3Fx::de_unidades([x, 0, 0]),
                guinada: Angulo(0),
                cabeceo: Angulo(0),
            });
        }
        m
    }

    #[test]
    fn archivo_ida_y_vuelta() {
        let g = grabacion();
        let bytes = g.to_bytes();
        assert_eq!(Grabacion::from_bytes(&bytes), Ok(g));
        assert!(Grabacion::from_bytes(b"otra cosa").is_err());
        let mut vieja = grabacion();
        vieja.version = 0;
        assert!(Grabacion::from_bytes(&vieja.to_bytes()).is_err());
    }

    /// Las grabaciones de la versión 6 (sin la salud del código de medalla) se siguen leyendo, sin ella; la 7 la
    /// guarda.
    #[test]
    fn lee_la_version_6() {
        #[derive(Serialize)]
        struct V6 {
            version: u32,
            nivel: String,
            semilla: u32,
            jugadores: u8,
            animacion: Option<u16>,
            vista: Option<[i32; 5]>,
            limite: Option<u8>,
            armas: u8,
            personajes: [u8; 2],
            trucos: u32,
            comandos: Vec<Vec<Comando>>,
        }
        let g = grabacion();
        let a = &g.arranque;
        let v6 = V6 {
            version: 6,
            nivel: a.nivel.clone(),
            semilla: a.semilla,
            jugadores: a.jugadores,
            animacion: a.animacion,
            vista: a.vista,
            limite: Some(2),
            armas: 3,
            personajes: [4, 5],
            trucos: truco::INVENCIBLE,
            comandos: g.comandos.clone(),
        };
        let mut bytes = FIRMA.to_vec();
        bytes.extend(postcard::to_allocvec(&v6).unwrap());
        let leida = Grabacion::from_bytes(&bytes).unwrap();
        assert_eq!(leida.version, VERSION);
        assert_eq!(
            leida.arranque.partida,
            OpcionesPartida {
                limite: Some(2),
                armas: 3,
                personajes: [4, 5],
                trucos: truco::INVENCIBLE,
                salud: None,
                mandos: Vec::new(),
            }
        );
        assert_eq!(leida.comandos, g.comandos);
        let mut nueva = g.clone();
        nueva.arranque.partida.salud = Some(0x30_0000);
        assert_eq!(Grabacion::from_bytes(&nueva.to_bytes()), Ok(nueva));
    }

    /// Las de la versión 8, de antes de que el cuerpo girara hacia la mira, tienen la misma forma; las de una que
    /// aún no existe no se leen.
    #[test]
    fn lee_la_version_8() {
        let g = grabacion();
        let de = |version| Grabacion {
            version,
            ..g.clone()
        };
        assert_eq!(Grabacion::from_bytes(&de(8).to_bytes()), Ok(de(VERSION)));
        assert!(Grabacion::from_bytes(&de(VERSION + 1).to_bytes()).is_err());
    }

    /// Las de la versión 7 (sin las opciones de control) se leen con las de serie; la 8 las guarda.
    #[test]
    fn lee_la_version_7() {
        #[derive(Serialize)]
        struct V7 {
            version: u32,
            nivel: String,
            semilla: u32,
            jugadores: u8,
            animacion: Option<u16>,
            vista: Option<[i32; 5]>,
            limite: Option<u8>,
            armas: u8,
            personajes: [u8; 2],
            trucos: u32,
            salud: Option<i32>,
            comandos: Vec<Vec<Comando>>,
        }
        let g = grabacion();
        let a = &g.arranque;
        let v7 = V7 {
            version: 7,
            nivel: a.nivel.clone(),
            semilla: a.semilla,
            jugadores: a.jugadores,
            animacion: a.animacion,
            vista: a.vista,
            limite: None,
            armas: 1,
            personajes: [1, 0],
            trucos: 0,
            salud: Some(0x30_0000),
            comandos: g.comandos.clone(),
        };
        let mut bytes = FIRMA.to_vec();
        bytes.extend(postcard::to_allocvec(&v7).unwrap());
        let leida = Grabacion::from_bytes(&bytes).unwrap();
        assert_eq!(leida.version, VERSION);
        assert_eq!(leida.arranque.partida.salud, Some(0x30_0000));
        assert_eq!(leida.arranque.partida.armas, 1);
        assert!(leida.arranque.partida.mandos.is_empty());
        assert_eq!(leida.arranque.partida.mando(1), OpcionesMando::default());
        assert_eq!(leida.comandos, g.comandos);
        let mut nueva = g.clone();
        nueva.arranque.partida.mandos = vec![
            OpcionesMando {
                esquema: 5,
                invertir: true,
                zoom: true,
                rapida: true,
                ayuda: false,
            },
            OpcionesMando::default(),
        ];
        assert_eq!(Grabacion::from_bytes(&nueva.to_bytes()), Ok(nueva.clone()));
        assert_eq!(nueva.arranque.partida.mando(0).esquema, 5);
    }

    #[test]
    fn la_misma_traza_cada_vez() {
        let g = grabacion();
        let a = reproducir(&mut mundo(), &escenario(), &g);
        let b = reproducir(&mut mundo(), &escenario(), &g);
        assert_eq!(a.lineas.len(), 51);
        assert_eq!(a.primera_diferencia(&b), None);
        assert_eq!(Traza::from_texto(&a.texto()), a);
        // Un comando distinto se nota desde su paso.
        let mut g2 = g.clone();
        g2.comandos[20][1].lateral = 10;
        let c = reproducir(&mut mundo(), &escenario(), &g2);
        assert_eq!(a.primera_diferencia(&c), Some(21));
    }
}
