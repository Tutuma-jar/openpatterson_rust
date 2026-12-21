//! La pantalla del nombre del jugador (`m_pname`, `src/shell/pname_menu.c` del decomp): un teclado en pantalla
//! como el de la máquina Enigma, que sale al guardar una partida sin nombre desde la sala de guerra o desde el fin
//! de misión.
//!
//! Aquí está lo que guarda entre fotogramas y lo que hace cada tecla (`PName_PressKey`); el teclado, el fundido y
//! la pantalla siguiente están en [`super::flujo`].

use super::progreso::Progreso;

/// El `.rsc` de la pantalla (`s_PNameRsc`, SHELL.BIN 0x8003BB9C).
pub const RECURSOS: &str = r"DATA\SCR2\MPNAME.RSC";
/// Teclas especiales del teclado (`MenuImage.index` en `PName_PressKey`, pname_menu.c:188 y :202): la flecha borra
/// y la de la derecha acepta el nombre.
pub const TECLA_BORRAR: usize = 0x12;
pub const TECLA_ACEPTAR: usize = 0x1B;
/// Sonidos al pulsar la X (`PNameMenu_OnInput`, pname_menu.c:244-250): borrar, aceptar y una letra.
pub const SFX_BORRAR: u16 = 0x11;
pub const SFX_ACEPTAR_NOMBRE: u16 = 0x18;
pub const SFX_LETRA: u16 = 0xF;
/// El alto con que el guion marca las imágenes de letra del fondo (`s->h == 0x309`, pname_menu.c:218); su ancho es
/// el código de la letra.
pub const ALTO_LETRA: i32 = 0x309;
/// El elemento con las diez casillas de las letras tecleadas (`s_PNameLeave_Item`, SHELL.BIN 0x8003BBB4).
pub const CASILLAS: &str = "m_letters_dummy";

/// Lo que guarda la pantalla entre fotogramas: los globales `g_PNameText`, `g_PNameLen` y `g_PNameLeaving`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NombreJugador {
    /// `g_PNameText`: las letras tecleadas (11 bytes; el último no se escribe nunca y sigue a 0).
    pub texto: [u8; 11],
    /// `g_PNameLen`: dónde va la siguiente (0 a 9; con diez letras se queda en 9 y la siguiente sustituye a la
    /// décima).
    pub largo: usize,
    /// `g_PNameLeaving`: se salió con el triángulo, sin nombre.
    pub dejando: bool,
}

impl NombreJugador {
    /// `PNameMenu_OnEnter` (pname_menu.c:52): sin letras (`g_PNameText[0..=10] = 0`, `g_PNameLen = 0`) y sin salir.
    pub fn entrar(&mut self) {
        *self = Self::default();
    }

    /// La tecla de borrar (pname_menu.c:188-200): quita la última letra, o con las diez solo la décima (`g_PNameLen`
    /// se queda en 9 si `g_PNameText[9]` no es 0). Devuelve la casilla que queda vacía (`FindOption(..,
    /// g_PNameLen)->tex = 0`).
    pub fn borrar(&mut self) -> usize {
        if self.largo < 9 || self.texto[self.largo] == 0 {
            self.largo = self.largo.saturating_sub(1);
        }
        self.texto[self.largo] = 0;
        self.largo
    }

    /// Una letra (pname_menu.c:210-228): su código (`cur->w`) en `g_PNameText[g_PNameLen]` y el largo sube, como
    /// mucho a 9. Devuelve la casilla en que va su imagen.
    pub fn letra(&mut self, c: i32) -> usize {
        let k = self.largo;
        self.texto[k] = c as u8;
        self.largo = (k + 1).min(9);
        k
    }

    /// La tecla de aceptar (pname_menu.c:202-208): con al menos una letra, el nombre pasa a `GameOpts.name`
    /// (`strcpy`) y la partida queda con nombre (`g_PlayerNamed = 1`); devuelve si se aceptó (y hay que fundir).
    pub fn aceptar(&self, p: &mut Progreso) -> bool {
        if self.texto[0] == 0 {
            return false;
        }
        p.poner_nombre(&self.texto);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrar_deja_el_nombre_vacio() {
        let mut n = NombreJugador {
            texto: *b"ABCDEFGHIJ\0",
            largo: 9,
            dejando: true,
        };
        n.entrar();
        assert_eq!(n, NombreJugador::default());
    }

    #[test]
    fn diez_letras_como_mucho() {
        let mut n = NombreJugador::default();
        for (i, c) in b"QWERTZUIOA".iter().enumerate() {
            assert_eq!(n.letra(i32::from(*c)), i);
        }
        assert_eq!(n.largo, 9);
        assert_eq!(&n.texto, b"QWERTZUIOA\0");
        // La undécima sustituye a la décima (`g_PNameLen >= 10` → 9).
        assert_eq!(n.letra(i32::from(b'P')), 9);
        assert_eq!(&n.texto, b"QWERTZUIOP\0");
        assert_eq!(n.largo, 9);
    }

    #[test]
    fn borrar_con_diez_quita_solo_la_decima() {
        let mut n = NombreJugador::default();
        for c in b"QWERTZUIOA" {
            n.letra(i32::from(*c));
        }
        // `g_PNameLen` 9 con `g_PNameText[9]` puesto: no baja, solo se borra la décima.
        assert_eq!(n.borrar(), 9);
        assert_eq!(n.largo, 9);
        assert_eq!(&n.texto, b"QWERTZUIO\0\0");
        // Ya vacía la décima, baja.
        assert_eq!(n.borrar(), 8);
        assert_eq!(&n.texto, b"QWERTZUI\0\0\0");
        let mut v = NombreJugador::default();
        assert_eq!(v.borrar(), 0);
        assert_eq!(v.largo, 0);
        v.letra(i32::from(b'A'));
        assert_eq!(v.borrar(), 0);
        assert_eq!(v.texto, [0; 11]);
    }

    #[test]
    fn aceptar_exige_una_letra_y_copia_como_strcpy() {
        let mut p = Progreso::default();
        assert_eq!(&p.nombre, b"noname\0\0\0\0\0");
        let mut n = NombreJugador::default();
        assert!(!n.aceptar(&mut p));
        assert_eq!(&p.nombre, b"noname\0\0\0\0\0");
        for c in b"ABCDEFGHIJ" {
            n.letra(i32::from(*c));
        }
        assert!(n.aceptar(&mut p));
        assert_eq!(&p.nombre, b"ABCDEFGHIJ\0");
        assert_eq!(p.nombre_texto(), "ABCDEFGHIJ");
        // Uno más corto deja lo de detrás del 0 (`strcpy`).
        let mut n = NombreJugador::default();
        n.letra(i32::from(b'Q'));
        assert!(n.aceptar(&mut p));
        assert_eq!(&p.nombre, b"Q\0CDEFGHIJ\0");
        assert_eq!(p.nombre_texto(), "Q");
    }
}
