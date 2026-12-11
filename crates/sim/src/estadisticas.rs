//! Las estadísticas del nivel (`g_LevelShots`, `g_LevelHits`, `g_LevelKills`…), que la evaluación de
//! la shell suma a la partida (`Progress_AddStats`). Como en el original, son del nivel, no de cada
//! jugador.

use serde::{Deserialize, Serialize};

use crate::armas::ARMAS_DEL_JUEGO;

/// Las piezas de golpe de un soldado que se cuentan por separado (`g_LevelHitsHead` y
/// `g_LevelHitsPart1..16`).
pub const ZONAS: usize = 17;

/// Lo que se cuenta en un nivel (`ResetLevelStats`, a cero en cada vida nueva).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Estadisticas {
    /// Disparos y granadas de los jugadores (`g_LevelShots`).
    pub disparos: u32,
    /// Proyectiles de un jugador que quitan salud (`g_LevelHits`, una vez por proyectil).
    pub aciertos: u32,
    /// Golpes que reciben los jugadores (`Player_CountHitTaken`).
    pub recibidos: u32,
    /// Golpes cuerpo a cuerpo de los jugadores (`g_LevelMelee`, `Player_CountMelee`).
    pub golpes: u32,
    /// Soldados y perros muertos (`g_LevelKills`).
    pub bajas: u32,
    /// Objetos del escenario rotos (`g_LevelPropsBroken`).
    pub rotos: u32,
    /// Golpes que quitan salud a un soldado, por pieza (0, la cabeza; las de una explosión que
    /// den en la cabeza o los brazos cuentan como la 7, el torso).
    pub zonas: [u32; ZONAS],
    /// Bajas de cada arma de `g_Weapons` (`g_Weapons[].kills`).
    pub bajas_arma: [u32; ARMAS_DEL_JUEGO],
}

impl Estadisticas {
    /// Un golpe que quita salud a un soldado en la pieza `pieza`; `explosion` si es de una.
    pub fn zona(&mut self, pieza: usize, explosion: bool) {
        let z = if explosion && pieza <= 2 { 7 } else { pieza };
        if let Some(n) = self.zonas.get_mut(z) {
            *n += 1;
        }
    }

    /// Una baja (`Player_AddKills`), del arma `arma` si se sabe.
    pub fn baja(&mut self, arma: Option<u8>) {
        self.bajas += 1;
        if let Some(n) = arma.and_then(|a| self.bajas_arma.get_mut(usize::from(a))) {
            *n += 1;
        }
    }
}
