//! Las pantallas del mando de la shell: la de control (`m_ctrl`, `src/shell/ctrl_menu.c` del decomp), la del
//! esquema (`m_config`, `config_menu.c`) y la de calibrar el mando analógico (`m_calib`, `calib_menu.c`).
//!
//! Aquí está lo que guardan entre fotogramas y sus constantes; lo que hace cada una al entrar, al leer el mando y al
//! atender la orden está en [`super::flujo`]. Las opciones van en [`super::progreso::Progreso::mandos`].

/// Los elementos de `m_ctrl` que enlaza `Ctrl_BindItems` (`s_CtrlBindItems_Item1` a `Item3`, SHELL.BIN 0x8003A1FC,
/// 0x8003A210 y 0x8003A228) y el de calibrar (`s_CtrlEnableItems_Item`, 0x8003A23C).
pub const CTRL_INVERTIR: &str = "m_ctrl_i_inv_y_x";
pub const CTRL_ESQUEMA: &str = "m_ctrl_i_player_config";
pub const CTRL_VIBRACION: &str = "m_ctrl_vibration";
pub const CTRL_CALIBRAR: &str = "m_ctrl_i_calb";

/// Los sonidos propios: el de elegir jugador y entrar en el esquema (0xD), el de cambiar una opción con la X (0xB),
/// el de mover el cursor de `m_config` (0x1F) y el de lo que no se puede (`SFX_DENIED`, shell.h:1647).
pub const SFX_JUGADOR: u16 = 0xD;
pub const SFX_OPCION: u16 = 0xB;
pub const SFX_ESQUEMA: u16 = 0x1F;
pub const SFX_NO: u16 = 0x17;

/// Los elementos que se activan en cada paso de la calibración (`k_CalibSetStep_Tbl`, SHELL.BIN 0x80039FAC): en el 0,
/// elegir stick (izquierdo y derecho); en el 1, las cinco posiciones (centro y las cuatro esquinas).
pub const PASOS_CALIBRAR: [[u8; 7]; 2] = [[1, 1, 0, 0, 0, 0, 0], [0, 0, 1, 1, 1, 1, 1]];
/// El ancho con que el guion marca los avisos del fondo de `m_calib` y los rótulos de sus elementos
/// (`Calib_ShowHint`, `Calib_ShowLabels`: `w == 0x309`).
pub const ANCHO_AVISO: i32 = 0x309;
/// Los anchos que marcan la imagen del stick izquierdo y la del derecho (`FindOptionByTag`, `CalibMenu_OnDraw`).
pub const ANCHO_IZQUIERDO: i32 = 0x378;
pub const ANCHO_DERECHO: i32 = 0x3E7;
/// Las imágenes del fondo de `m_calib`: la semitransparente (`CalibMenu_OnEnter`), el marcador del stick
/// (`Calib_PlaceMarker`) y los avisos de posición mal (`Calib_ShowHint(menu, 5)`) y de calibración hecha (6).
pub const FONDO_SEMI: usize = 3;
pub const FONDO_MARCADOR: usize = 4;
pub const AVISO_MAL: usize = 5;
pub const AVISO_HECHO: usize = 6;
/// La espera tras un aviso (`inputDelay = 0x3C`) y la de salir si el mando deja de ser analógico (`leaveDelay = 0xF`).
pub const ESPERA_AVISO: i32 = 0x3C;
pub const ESPERA_SALIDA: i32 = 0xF;

/// Lo que guardan las pantallas del mando entre fotogramas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    /// `g_CurPlayer`: el jugador cuyo mando se lee en `m_ctrl`, `m_config` y `m_calib` (0 o 1).
    pub jugador: usize,
    /// El jugador cuyas opciones enlazó `Ctrl_BindItems` en los elementos de `m_ctrl`.
    pub enlazado: usize,
    /// `m_config`: el jugador del esquema que se edita (`ConfigData.pConfig`, por `GameOpts.curPlayer`) y el que
    /// tenía al entrar (`ConfigData.config`, que el triángulo restaura).
    pub esquema_de: usize,
    pub esquema_antes: u8,
    /// `g_CalibStep`: 0 elegir stick, 1 sus posiciones.
    pub paso: u8,
    /// `g_CalibStick`: 0 el izquierdo, 1 el derecho.
    pub stick: usize,
    /// `g_CalibRange`: el bloque de calibración que se escribe (jugador y stick), el que eligió el último
    /// `Calib_ResetRange`.
    pub rango: (usize, usize),
    /// `g_CalibLeaving`: se sale porque el mando dejó de ser analógico (o tras ello).
    pub saliendo: bool,
    /// `CalibData.leaveDelay` y `hdr.inputDelay`: pasos de espera antes de salir y tras un aviso.
    pub espera_salida: i32,
    pub espera: i32,
    /// `CalibData.advance`: tras la última posición se vuelve a elegir stick.
    pub avanzar: bool,
}

impl Default for Control {
    /// Como los deja `Opts_SetDefaults` (shell_main.c:355-366): el jugador 1, el stick izquierdo y el último bloque
    /// reiniciado, el del stick derecho del jugador 2.
    fn default() -> Self {
        Self {
            jugador: 0,
            enlazado: 0,
            esquema_de: 0,
            esquema_antes: 0,
            paso: 0,
            stick: 0,
            rango: (1, 1),
            saliendo: false,
            espera_salida: 0,
            espera: 0,
            avanzar: false,
        }
    }
}

/// Si la posición `id` de la calibración (2 el centro; 3 a 6, las esquinas desde arriba a la izquierda en el sentido
/// de las agujas del reloj) está en su sitio con el bloque `r` (`CalibMenu_OnCommand`, calib_menu.c:171-246).
pub fn en_su_sitio(id: usize, r: &[u8; 10]) -> bool {
    let centro = |v: u8| (0x6C..0x95).contains(&v);
    let bajo = |v: u8| v < 0x15;
    let alto = |v: u8| v >= 0xEB;
    match id {
        2 => centro(r[0]) && centro(r[1]),
        3 => bajo(r[2]) && bajo(r[3]),
        4 => alto(r[4]) && bajo(r[5]),
        5 => alto(r[6]) && alto(r[7]),
        6 => bajo(r[8]) && alto(r[9]),
        _ => false,
    }
}

/// `Calib_PlaceMarker` (calib_menu.c:262-286): dónde va el marcador con el stick en `v` (0 a 255) en el rectángulo
/// `a`–`b` de la tabla de la pantalla, con la cuenta en coma flotante del original (`(f32)(v * (b - a)) / 255.0f`,
/// truncada).
pub fn marcador(v: u8, a: i32, b: i32) -> i32 {
    ((i32::from(v) * (b - a)) as f32 / 255.0f32) as i32 + a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posiciones_de_la_calibracion() {
        let mut r = super::super::progreso::CALIBRACION;
        // La de serie: el centro y las cuatro esquinas, todas en su sitio.
        assert!((2..=6).all(|id| en_su_sitio(id, &r)));
        r[0] = 0x95;
        assert!(!en_su_sitio(2, &r));
        r[0] = 0x6C;
        assert!(en_su_sitio(2, &r));
        r[5] = 0x15;
        assert!(!en_su_sitio(4, &r));
        r[9] = 0xEA;
        assert!(!en_su_sitio(6, &r));
        assert!(!en_su_sitio(1, &r));
    }

    #[test]
    fn el_marcador_en_la_tabla() {
        // La tabla de `m_calib`: x de 78 a 186 e y de 73 a 135.
        assert_eq!(marcador(0, 78, 186), 78);
        assert_eq!(marcador(0xFF, 78, 186), 186);
        assert_eq!(marcador(0x80, 78, 186), 78 + 54);
        assert_eq!(marcador(0x80, 73, 135), 73 + 31);
        assert_eq!(marcador(1, 73, 135), 73);
    }
}
