//! Las pantallas de dos jugadores (`m_play`, `m_uniform` y `m_multopt`; `play_menu.c`, `uniform_menu.c` y
//! `mult_opt_menu.c` del decomp): lo que se elige en ellas y lo que guardan entre fotogramas. Cómo se mueven está en
//! [`super::flujo`].

use super::menus::{Elemento, Imagen};

/// Los `.rsc` de las tres (`s_PlayRsc`, `s_UniformRsc` y `s_MultOptRsc`), sin carpeta ni extensión.
pub const RECURSOS_JUGAR: &str = "MPLAY";
pub const RECURSOS_UNIFORME: &str = "MUNIF";
pub const RECURSOS_OPCIONES: &str = "MMULTOPT";

/// Las imágenes del fondo de `m_play`: la primera de las seis del ventilador y las dos del aviso de que falta un mando
/// (`PlayMenu_OnEnter`, play_menu.c:56-66).
pub const VENTILADOR: usize = 3;
pub const ASPAS: usize = 6;
pub const AVISO: [usize; 2] = [9, 10];

/// Las filas de `m_play` (`MenuItem.id`): empezar, volver y los personajes (`PlayMenu_OnInput`, play_menu.c:195-213).
pub const FILA_EMPEZAR: usize = 0;
pub const FILA_VOLVER: usize = 2;
pub const FILA_PERSONAJES: usize = 3;
/// Las filas de `m_multopt` (mult_opt_menu.c, `MultOptMenu_Create`): el tipo de partida, las armas y el escenario.
pub const FILA_TIPO: usize = 0;
pub const FILA_ARMAS: usize = 1;
pub const FILA_ESCENARIO: usize = 2;

/// Entrar en los personajes (play_menu.c:197), cambiar de uniforme y fijarlo (`UniformMenu_OnCommand`,
/// uniform_menu.c:142 y :166).
pub const SFX_PERSONAJES: u16 = 0x2F;
pub const SFX_CAMBIAR: u16 = 0x29;
pub const SFX_FIJAR: u16 = 0x2A;
/// Las opciones (`MultOptMenu_OnCommand`, mult_opt_menu.c:176-184): las armas, el escenario y el tipo de partida, por tiempo o por victorias.
pub const SFX_ARMAS: u16 = 0x2E;
pub const SFX_ESCENARIO: u16 = 0x2C;
pub const SFX_TIEMPO: u16 = 0x2D;
pub const SFX_VICTORIAS: u16 = 0x2B;
/// La primera opción del tipo de partida que es por victorias (`item->option->index < 5`, mult_opt_menu.c:180).
pub const PRIMERA_VICTORIAS: usize = 5;

/// El vaivén del rótulo de cada jugador mientras elige y ya fijado (`label->pulse.period`, uniform_menu.c:64 y :169).
pub const PERIODO_ELIGE: i32 = 10;
pub const PERIODO_FIJADO: i32 = -1;

/// La partida a dos que se elige: las variables del SLUS que lee LEVEL2P. Siguen al volver de un nivel y no se guardan
/// con la partida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartidaDos {
    /// `g_MultLimit` (0x80039C6C): de 0 a 4, por tiempo; de 5 a 7, por victorias.
    pub limite: u8,
    /// `g_MultWeapons` (0x80039C70).
    pub armas: u8,
    /// `g_MultStage` (0x80039C74).
    pub escenario: u8,
    /// `g_MultChar1` y `g_MultChar2` (0x80039C78 y 0x80039C7C).
    pub personajes: [u8; 2],
}

impl Default for PartidaDos {
    /// Los de `Opts_NewGame` (shell_main.c): los personajes 1 y 0 y el primer escenario; el límite y las armas, a 0 en
    /// el SLUS.
    fn default() -> Self {
        Self {
            limite: 0,
            armas: 0,
            escenario: 0,
            personajes: [1, 0],
        }
    }
}

impl PartidaDos {
    /// El nivel de LEVEL2P del escenario (el `switch` de `main`, main_text2.c:677-685), como `12_n`: en el disco los
    /// niveles van desde 1.
    pub fn id(&self) -> String {
        let nivel = match self.escenario {
            0 => 3,
            3 => 5,
            5 => 0,
            n => n,
        };
        format!("12_{}", nivel + 1)
    }

    /// `Opts_NewGame` no toca el límite ni las armas.
    pub fn nueva_partida(&mut self) {
        *self = Self {
            limite: self.limite,
            armas: self.armas,
            ..Self::default()
        };
    }
}

/// Lo que guardan las pantallas entre fotogramas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Dos {
    pub partida: PartidaDos,
    /// Lo último lanzado fue una partida a dos (`g_LaunchMode == LAUNCH_MULTI`).
    pub lanzada: bool,
    /// Lo que ha fijado cada uno en `m_uniform` (`g_UniformLocked1/2` y `g_UniformPick1/2`).
    pub fijados: [Option<u8>; 2],
    /// El aspa que se ve en `m_play` y lo que le queda (`PlayData.cur` y `.timer`).
    pub aspa: usize,
    pub espera: i32,
}

impl Dos {
    /// Un fotograma del ventilador (`PlayMenu_OnDraw`, play_menu.c:163-172): cada aspa, dos.
    pub fn girar(&mut self) {
        self.espera -= 1;
        if self.espera < 0 {
            self.espera = 1;
            self.aspa = (self.aspa + 1) % ASPAS;
        }
    }
}

/// Marca la opción `n` de `e` y deja ver y elegir solo las abiertas (el bit i, la i); si la marcada no lo está, pasa a
/// la primera (`Uniform_ShowUnlocked`, uniform_menu.c:79; `MultOpt_EnableStages`, mult_opt_menu.c:90).
pub fn abiertas(e: &mut Elemento, n: u8, bits: u32) {
    e.opcion = usize::from(n).min(e.opciones.len().saturating_sub(1));
    for (i, o) in e.opciones.iter_mut().enumerate() {
        let cerrada = bits.checked_shr(i as u32).unwrap_or(0) & 1 == 0;
        o.oculta = cerrada;
        o.deshabilitada = cerrada;
    }
    let abierta = |o: &Imagen| !o.deshabilitada;
    if !e.opciones.get(e.opcion).is_some_and(abierta)
        && let Some(i) = e.opciones.iter().position(abierta)
    {
        e.opcion = i;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El `switch` de `main` (main_text2.c:677-685): el escenario de la shell y su nivel de LEVEL2P.
    #[test]
    fn el_nivel_de_cada_escenario() {
        let ids: Vec<String> = (0..7)
            .map(|escenario| {
                PartidaDos {
                    escenario,
                    ..Default::default()
                }
                .id()
            })
            .collect();
        assert_eq!(
            ids,
            ["12_4", "12_2", "12_3", "12_6", "12_5", "12_1", "12_7"]
        );
    }

    /// `Opts_NewGame` deja los personajes y el escenario de serie, y el límite y las armas como están.
    #[test]
    fn la_partida_nueva_deja_el_limite_y_las_armas() {
        let mut p = PartidaDos {
            limite: 6,
            armas: 3,
            escenario: 4,
            personajes: [5, 2],
        };
        p.nueva_partida();
        assert_eq!(
            p,
            PartidaDos {
                limite: 6,
                armas: 3,
                escenario: 0,
                personajes: [1, 0],
            }
        );
    }

    /// `timer` y `cur` empiezan en 1 y 0; cada aspa se ve dos fotogramas, salvo la primera, uno, y a las seis vuelve.
    #[test]
    fn cada_aspa_dos_fotogramas() {
        let mut d = Dos {
            espera: 1,
            ..Default::default()
        };
        let v: Vec<usize> = (0..13)
            .map(|_| {
                d.girar();
                d.aspa
            })
            .collect();
        assert_eq!(v, [0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 0, 0]);
    }
}
