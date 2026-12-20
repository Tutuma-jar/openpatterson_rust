//! Las contraseñas de la máquina Enigma (`m_enigma`, `src/shell/enigma_menu.c` del decomp) y los créditos de
//! DreamWorks a los que llevan las de los extras (`m_dwiemp`, `src/shell/dwi_emp_menu.c`).
//!
//! El texto de cada contraseña y su manejador se leen de la tabla `g_Codes` de `SHELL.BIN`; aquí solo está lo que
//! hace cada manejador (`Code_*`) y la búsqueda (`Enigma_FindCode`).

use std::io::{Read, Seek};

use disc::Disc;

use super::progreso::{MISIONES, Progreso};

/// `g_Codes` (SHELL.BIN 0x8007B680, `config/symbols.shell.txt`): `Code` de 0x10 bytes, el manejador en +0 y el
/// texto en +4 (`char text[12]`, enigma_menu.c:5-8).
pub const TABLA: u32 = 0x8007_B680;
/// Las contraseñas que recorre `Enigma_FindCode` (`i < 0x3D`, enigma_menu.c:311).
pub const CUANTAS: usize = 0x3D;
const TAM: usize = 0x10;
const TEXTO: usize = 12;

/// Lo que hace una contraseña: su manejador de `g_Codes` (las direcciones, de `config/symbols.shell.txt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manejador {
    /// `Code_SetCheat` (0x80048830): enciende el truco `1 << índice` (`GameOpts.cheats`).
    Truco,
    /// `Code_CompleteMission` (0x80048850): la misión `índice - 8` queda hecha.
    Mision,
    /// `Code_SetBonus` (0x800487B4): a los créditos.
    Bonus,
    /// `Code_OpenMission` (0x8004889C): abre el primer nivel de la misión `índice - 0x14`.
    Abrir,
    /// `Code_Unlock` (0x800488F4): el bit `índice - 0x1C` de `GameOpts.unlocked`.
    Desbloquear,
    /// `Code_OpenMpStage` (0x80048918): el bit `índice - 0x33` de `GameOpts.mpStages`.
    Escenario,
    /// `Code_All` (0x8004893C): arma la 0x3B o hace las 0x3A primeras.
    Todo,
    /// `Code_SetMedalCode` (0x80048A00): `GameOpts.medalCode` a 1.
    Medalla,
}

impl Manejador {
    /// El manejador de esa dirección de SHELL.BIN.
    pub fn de(dir: u32) -> Option<Self> {
        Some(match dir {
            0x8004_8830 => Self::Truco,
            0x8004_8850 => Self::Mision,
            0x8004_87B4 => Self::Bonus,
            0x8004_889C => Self::Abrir,
            0x8004_88F4 => Self::Desbloquear,
            0x8004_8918 => Self::Escenario,
            0x8004_893C => Self::Todo,
            0x8004_8A00 => Self::Medalla,
            _ => return None,
        })
    }
}

/// La tabla de contraseñas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contrasenas {
    /// Cada una: su manejador y su texto (hasta 11 letras más el 0 final).
    pub codigos: Vec<(Manejador, Vec<u8>)>,
}

impl Contrasenas {
    /// Lee `g_Codes` de `SHELL.BIN`.
    pub fn leer<R: Read + Seek>(disc: &mut Disc<R>) -> Result<Self, String> {
        let exe = crate::nivel::leer(disc, "SHELL.BIN")?;
        Self::de_shell(&exe)
    }

    /// Desde los bytes de `SHELL.BIN` (un overlay que se carga tal cual en 0x80039D90).
    pub fn de_shell(exe: &[u8]) -> Result<Self, String> {
        let ov = assets::exe::Overlay::parse(exe).map_err(|e| format!("SHELL.BIN: {e}"))?;
        let im = ov.image();
        let o = im
            .offset(TABLA)
            .filter(|o| o + CUANTAS * TAM <= exe.len())
            .ok_or("SHELL.BIN: no llega a g_Codes")?;
        let mut codigos = Vec::with_capacity(CUANTAS);
        for k in 0..CUANTAS {
            let e = &exe[o + k * TAM..o + (k + 1) * TAM];
            let dir = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            let m = Manejador::de(dir)
                .ok_or_else(|| format!("SHELL.BIN: contraseña {k:#x} con manejador {dir:#010x}"))?;
            let texto: Vec<u8> = e[4..4 + TEXTO]
                .iter()
                .copied()
                .take_while(|&b| b != 0)
                .collect();
            codigos.push((m, texto));
        }
        Ok(Self { codigos })
    }

    /// `Enigma_FindCode` (enigma_menu.c:305): el índice de la contraseña tecleada, la primera de la tabla igual a
    /// `texto` (`strcmp`). La 0x3C solo vale sin ningún nivel evaluado de las 8 misiones (`rating >= 0`, :313-330)
    /// y la 0x3B solo armada por la 0x3A (`g_AllCodesArmed`, :332).
    pub fn buscar(&self, texto: &[u8], p: &Progreso, armada: bool) -> Option<usize> {
        let texto: Vec<u8> = texto.iter().copied().take_while(|&b| b != 0).collect();
        for (i, (_, t)) in self.codigos.iter().enumerate().take(CUANTAS) {
            if *t != texto {
                continue;
            }
            if i == 0x3C {
                // `WHILE(j < 8)` y `for (k = 0; k < 4; k++)`: los cuatro niveles de cada misión de `g_Missions`.
                let evaluado = MISIONES
                    .iter()
                    .any(|m| p.misiones[m.slot].niveles.iter().any(|n| n.nota >= 0));
                return (!evaluado).then_some(i);
            }
            if i != 0x3B || armada {
                return Some(i);
            }
        }
        None
    }

    /// `Enigma_Submit` (enigma_menu.c:297): el manejador de la contraseña `k` (`g_Codes[r].run(menu, r)`).
    pub fn ejecutar(&self, k: usize, p: &mut Progreso, e: &mut Enigma, c: &mut Creditos) {
        let Some(&(m, _)) = self.codigos.get(k) else {
            return;
        };
        match m {
            // `Code_SetBonus` (:343): a los créditos, con 1, 2, 0 o 3 en `g_CreditsBonus`.
            Manejador::Bonus => {
                e.bonus = true;
                c.bonus = match k {
                    16 => 1,
                    17 => 2,
                    19 => 3,
                    _ => 0,
                };
            }
            // `Code_SetCheat` (:362): `g_GameOpts.cheats |= 1 << bit`.
            Manejador::Truco => p.trucos |= 1u32.checked_shl(k as u32).unwrap_or(0),
            // `Code_CompleteMission` (:368): `g_GameOpts.mis[g_Missions[code - 8].slot].done = 1`.
            Manejador::Mision => {
                if let Some(t) = k.checked_sub(8).and_then(|i| MISIONES.get(i)) {
                    p.misiones[t.slot].hecha = true;
                }
            }
            // `Code_OpenMission` (:378): `mis[g_Missions[i].slot].lv[0].open = 1`, salvo `i == 6`.
            Manejador::Abrir => {
                if let Some(i) = k.checked_sub(0x14)
                    && i != 6
                    && let Some(t) = MISIONES.get(i)
                {
                    p.misiones[t.slot].niveles[0].abierto = true;
                }
            }
            // `Code_Unlock` (:389): `g_GameOpts.unlocked |= 1 << (code - 0x1C)`.
            Manejador::Desbloquear => {
                p.desbloqueado |= desplazado(k, 0x1C);
            }
            // `Code_OpenMpStage` (:395): `g_GameOpts.mpStages |= 1 << (code - 0x33)`.
            Manejador::Escenario => {
                p.escenarios |= desplazado(k, 0x33);
            }
            // `Code_All` (:402): la 0x3A arma la 0x3B; la 0x3B, armada, hace las 0x3A primeras (y la rama de otro
            // índice, que no se alcanza, también).
            Manejador::Todo => {
                if k == 0x3A {
                    e.armada = true;
                } else if k != 0x3B || e.armada {
                    for i in 0..0x3A {
                        self.ejecutar(i, p, e, c);
                    }
                }
            }
            // `Code_SetMedalCode` (:423).
            Manejador::Medalla => p.codigo_medalla = 1,
        }
    }
}

fn desplazado(k: usize, base: usize) -> u32 {
    k.checked_sub(base)
        .and_then(|b| 1u32.checked_shl(b as u32))
        .unwrap_or(0)
}

/// Lo que guarda la pantalla de contraseñas entre fotogramas (los globales `g_Enigma*` y `g_AllCodesArmed`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Enigma {
    /// `g_EnigmaText`: las letras tecleadas (11 bytes, el último siempre 0).
    pub texto: [u8; 11],
    /// `g_EnigmaLen`: dónde va la siguiente (0 a 9).
    pub largo: usize,
    /// `g_EnigmaBonus`: al salir, a los créditos.
    pub bonus: bool,
    /// `g_EnigmaOk` y `g_EnigmaBad`: el aviso de acierto o de error parpadea.
    pub ok: bool,
    pub mal: bool,
    /// `g_EnigmaBlinkTimer`, `g_EnigmaBlinkOn` y `g_EnigmaBlinks`.
    pub espera: i32,
    pub encendido: bool,
    pub parpadeos: i32,
    /// `g_AllCodesArmed`: la 0x3A armó la 0x3B.
    pub armada: bool,
}

/// Teclas especiales del teclado (`MenuImage.index` en `Enigma_PressKey`, enigma_menu.c:236 y :252).
pub const TECLA_BORRAR: usize = 0x12;
pub const TECLA_ENVIAR: usize = 0x1B;
/// Las imágenes del fondo de acierto (0x1D a 0x1F) y de error (0x20 a 0x22) (enigma_menu.c:83-88).
pub const AVISO_OK: [usize; 3] = [0x1D, 0x1F, 0x1E];
pub const AVISO_MAL: [usize; 3] = [0x20, 0x22, 0x21];
/// El alto con que el guion marca las imágenes de letra del fondo (`p->h == 0x309`, enigma_menu.c:283); su ancho
/// es el código de la letra.
pub const ALTO_LETRA: i32 = 0x309;
/// El elemento con las diez casillas de las letras tecleadas (`s_EnigmaLeave_Item`).
pub const CASILLAS: &str = "m_letters_dummy";

/// Lo que guarda la pantalla de créditos (`g_CreditsPage`, `g_CreditsBonus` y su `data[0x18]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Creditos {
    pub pagina: i32,
    /// 0 los de siempre, 1 y 2 dos páginas sueltas, 3 los del equipo.
    pub bonus: u8,
    /// Se sale al título (triángulo).
    pub dejando: bool,
}

impl Default for Creditos {
    /// `DwiEmpMenu_Create` (dwi_emp_menu.c:21): página 1 y sin variante.
    fn default() -> Self {
        Self {
            pagina: 1,
            bonus: 0,
            dejando: false,
        }
    }
}

impl Creditos {
    /// `DwiEmpMenu_OnEnter` (dwi_emp_menu.c:61): el prefijo (`s_DwiEmpEnter_Fmt1` «mdwiemp» o `Fmt2` «mdwiteam»),
    /// el grupo y la página de la que toca.
    pub fn pagina_actual(&self) -> (&'static str, i32, i32) {
        let grupo = |p: i32| {
            let b = p % 10;
            ((p - 1) / 10 + 1, if b == 0 { 10 } else { b })
        };
        match self.bonus {
            1 => ("mdwiemp", 0xF, 1),
            2 => ("mdwiemp", 0xF, 2),
            3 => {
                let (a, b) = grupo(self.pagina);
                ("mdwiteam", a, b)
            }
            _ => {
                let (a, b) = grupo(self.pagina);
                ("mdwiemp", a, b)
            }
        }
    }

    /// `DwiEmpMenu_OnCommand` (dwi_emp_menu.c:129), acabado el fundido de salida: al título (y página 1 sin
    /// variante) al volver, al pasar la última página (0x12 de los de siempre, 0x16 de los del equipo) y siempre con
    /// la variante 1 o 2; si no, otra vez a los créditos.
    pub fn al_titulo(&mut self) -> bool {
        let fin = self.dejando
            || (self.bonus == 0 && self.pagina >= 0x12)
            || (self.bonus == 3 && self.pagina >= 0x16)
            || self.bonus == 1
            || self.bonus == 2;
        if fin {
            self.pagina = 1;
            self.bonus = 0;
        }
        fin
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una tabla como la del disco, con textos inventados (el orden de los manejadores es el de `g_Codes`).
    pub(crate) fn tabla() -> Contrasenas {
        let m = |k: usize| match k {
            0..8 => Manejador::Truco,
            8..0x10 => Manejador::Mision,
            0x10..0x14 => Manejador::Bonus,
            0x14..0x1C => Manejador::Abrir,
            0x1C..0x38 => Manejador::Desbloquear,
            0x38..0x3A => Manejador::Escenario,
            0x3A..0x3C => Manejador::Todo,
            _ => Manejador::Medalla,
        };
        Contrasenas {
            codigos: (0..CUANTAS)
                .map(|k| (m(k), format!("C{k:02X}").into_bytes()))
                .collect(),
        }
    }

    fn texto(k: usize) -> Vec<u8> {
        format!("C{k:02X}").into_bytes()
    }

    #[test]
    fn manejadores_de_symbols_shell() {
        assert_eq!(Manejador::de(0x8004_8830), Some(Manejador::Truco));
        assert_eq!(Manejador::de(0x8004_8A00), Some(Manejador::Medalla));
        assert_eq!(Manejador::de(0x8004_8A10), None);
    }

    #[test]
    fn buscar_exige_el_texto_entero() {
        let t = tabla();
        let p = Progreso::default();
        assert_eq!(t.buscar(&texto(5), &p, false), Some(5));
        assert_eq!(t.buscar(b"C0", &p, false), None);
        assert_eq!(t.buscar(b"C050", &p, false), None);
        // Lo que sigue al 0 no cuenta (`strcmp`).
        assert_eq!(t.buscar(b"C05\0X", &p, false), Some(5));
    }

    #[test]
    fn la_3b_solo_armada() {
        let t = tabla();
        let p = Progreso::default();
        assert_eq!(t.buscar(&texto(0x3B), &p, false), None);
        assert_eq!(t.buscar(&texto(0x3B), &p, true), Some(0x3B));
    }

    #[test]
    fn la_3c_solo_sin_notas() {
        let t = tabla();
        let mut p = Progreso::default();
        assert_eq!(t.buscar(&texto(0x3C), &p, false), Some(0x3C));
        // El slot 5 no es de ninguna misión de `g_Missions`: no cuenta.
        p.misiones[5].niveles[0].nota = 2;
        assert_eq!(t.buscar(&texto(0x3C), &p, false), Some(0x3C));
        p.misiones[8].niveles[3].nota = 0;
        assert_eq!(t.buscar(&texto(0x3C), &p, false), None);
    }

    #[test]
    fn cada_manejador() {
        let t = tabla();
        let mut p = Progreso::default();
        let (mut e, mut c) = (Enigma::default(), Creditos::default());
        t.ejecutar(7, &mut p, &mut e, &mut c);
        assert_eq!(p.trucos, 0x80);
        // 0xD: la misión 5 de `g_Missions`, slot 6.
        t.ejecutar(0xD, &mut p, &mut e, &mut c);
        assert!(p.misiones[6].hecha);
        // 0x1A: índice 6, que no abre nada; 0x1B: el 7, slot 8.
        let antes = p.clone();
        t.ejecutar(0x1A, &mut p, &mut e, &mut c);
        assert_eq!(p, antes);
        t.ejecutar(0x1B, &mut p, &mut e, &mut c);
        assert!(p.misiones[8].niveles[0].abierto);
        t.ejecutar(0x37, &mut p, &mut e, &mut c);
        assert_eq!(p.desbloqueado, 0x7F | 1 << 27);
        t.ejecutar(0x39, &mut p, &mut e, &mut c);
        assert_eq!(p.escenarios, 0x1F | 0x40);
        t.ejecutar(0x3C, &mut p, &mut e, &mut c);
        assert_eq!(p.codigo_medalla, 1);
        for (k, b) in [(16, 1), (17, 2), (18, 0), (19, 3)] {
            let (mut e, mut c) = (Enigma::default(), Creditos::default());
            t.ejecutar(k, &mut p, &mut e, &mut c);
            assert!(e.bonus);
            assert_eq!(c.bonus, b);
        }
    }

    #[test]
    fn todas_a_la_vez() {
        let t = tabla();
        let mut p = Progreso::default();
        let (mut e, mut c) = (Enigma::default(), Creditos::default());
        // Sin armar, la 0x3B no hace nada.
        t.ejecutar(0x3B, &mut p, &mut e, &mut c);
        assert_eq!(p, Progreso::default());
        t.ejecutar(0x3A, &mut p, &mut e, &mut c);
        assert!(e.armada);
        t.ejecutar(0x3B, &mut p, &mut e, &mut c);
        assert_eq!(p.trucos, 0xFF);
        assert_eq!(p.desbloqueado, 0x0FFF_FFFF);
        assert_eq!(p.escenarios, 0x7F);
        assert_eq!(p.codigo_medalla, 0);
        assert!(MISIONES.iter().all(|m| p.misiones[m.slot].hecha));
        // Abre todas menos la de índice 6 (slot 7, que ya no tenía el primer nivel abierto).
        for (i, m) in MISIONES.iter().enumerate() {
            assert_eq!(p.misiones[m.slot].niveles[0].abierto, i != 6, "misión {i}");
        }
        // Los extras, en orden: queda el último (0x13, variante 3).
        assert!(e.bonus);
        assert_eq!(c.bonus, 3);
    }

    #[test]
    fn paginas_de_creditos() {
        let mut c = Creditos::default();
        assert_eq!(c.pagina_actual(), ("mdwiemp", 1, 1));
        c.pagina = 10;
        assert_eq!(c.pagina_actual(), ("mdwiemp", 1, 10));
        c.pagina = 17;
        assert_eq!(c.pagina_actual(), ("mdwiemp", 2, 7));
        assert!(!c.al_titulo());
        c.pagina = 0x12;
        assert!(c.al_titulo());
        assert_eq!(c, Creditos::default());
        c.bonus = 3;
        c.pagina = 21;
        assert_eq!(c.pagina_actual(), ("mdwiteam", 3, 1));
        assert!(!c.al_titulo());
        c.pagina = 0x16;
        assert!(c.al_titulo());
        c.bonus = 2;
        assert_eq!(c.pagina_actual(), ("mdwiemp", 0xF, 2));
        assert!(c.al_titulo());
    }
}
