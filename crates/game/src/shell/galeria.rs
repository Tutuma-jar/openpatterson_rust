//! La galería (`m_gallery`, `src/shell/gallery_menu.c` del decomp) y sus diapositivas (`m_slide`,
//! `src/shell/slide_menu.c`).
//!
//! La galería tiene diez series: las ocho de las misiones (0 a 7), que se abren con su misión hecha, y las de
//! las medallas Medal of Honor (8) y DWI (9). Cada una lleva a su vídeo (`m_movie_gN` o el de su medalla) y las
//! ocho primeras, salvo la 7, a sus diez diapositivas (`data\scr3\mslide\mN\M.rsc`).
//!
//! Aquí está lo que decide qué serie está abierta y cuál se elige; las pantallas, en [`super::flujo`].

use super::progreso::{MEDALLA_DWI, MEDALLA_HONOR, MISIONES, Progreso};

/// Las series de la galería (`Gallery_IsSetLocked`: `(u32) data->set < 10`, gallery_menu.c:53).
pub const SERIES: i32 = 10;

/// Sin serie elegida (`data->set = -1`, gallery_menu.c:40).
pub const NINGUNA: i32 = -1;

/// La serie de la medalla Medal of Honor y la de DWI (gallery_menu.c:54-56, 140-143).
pub const SERIE_HONOR: i32 = 8;
pub const SERIE_DWI: i32 = 9;

/// La última diapositiva de una serie: pasada la décima, se vuelve a la galería (`g_SlideIndex >= 0xB`,
/// slide_menu.c:102).
pub const DIAPOSITIVAS: i32 = 10;

/// El registro de progreso (`slot`) de la misión `i` del menú (`g_Missions[i].slot`).
fn hecha(p: &Progreso, i: usize) -> bool {
    p.misiones[MISIONES[i].slot].hecha
}

/// La serie 6 se abre también con el tercer nivel de la misión del conjunto 7 abierto
/// (`g_GameOpts.mis[g_Missions[7].slot].lv[2].open`), o con `mis[6].done` (el registro 6, sin pasar por
/// `g_Missions`).
fn seis(p: &Progreso) -> bool {
    p.misiones[MISIONES[7].slot].niveles[2].abierto || p.misiones[6].hecha
}

/// Si la serie `n` (0 a 9) está abierta (`Gallery_IsOpen`, gallery_menu.c:127-144): 0 a 7, con su misión
/// hecha (la 6, como [`seis`]); 8 y 9, con su medalla.
pub fn abierta(p: &Progreso, n: i32) -> bool {
    if n < 8 {
        if n == 6 {
            return seis(p);
        }
        return hecha(p, n as usize);
    }
    if n == SERIE_HONOR {
        return p.medallas & MEDALLA_HONOR != 0;
    }
    p.medallas & MEDALLA_DWI != 0
}

/// Si la serie elegida sigue cerrada al entrar (`Gallery_IsSetLocked`, gallery_menu.c:49-66). No es
/// [`abierta`]: la 9 y la 8 miran antes su medalla, y las demás (también la 6 si no la abre [`seis`]) la misión de
/// `g_Missions[set]`, así que la 6 sigue abierta con el registro 7 hecho.
///
/// La 8 sin la medalla Medal of Honor o la 9 sin la de DWI leen `g_Missions[8]` o `[9]`, fuera de la tabla
/// (sus 8 entradas, `globals.h:6`), en los búferes del mando que la siguen (`g_PadBufs`, 0x80038DF0): aquí,
/// cerrada (`docs/divergencias.md`).
pub fn cerrada(p: &Progreso, serie: i32) -> bool {
    if !(0..SERIES).contains(&serie) {
        return true;
    }
    if serie == SERIE_DWI && p.medallas & MEDALLA_DWI != 0 {
        return false;
    }
    if serie == SERIE_HONOR && p.medallas & MEDALLA_HONOR != 0 {
        return false;
    }
    if serie == 6 && seis(p) {
        return false;
    }
    match MISIONES.get(serie as usize) {
        Some(_) => !hecha(p, serie as usize),
        None => true,
    }
}

/// La serie que elige la galería al entrar con la suya cerrada (`GalleryMenu_OnEnter`, gallery_menu.c:83-102):
/// la de la misión más baja que esté hecha (la 6, como [`seis`]); sin ninguna, la de la medalla Medal of Honor o,
/// sin ella, la de DWI; [`NINGUNA`] si no hay.
pub fn primera(p: &Progreso) -> i32 {
    let mut serie = NINGUNA;
    if p.medallas & MEDALLA_DWI != 0 {
        serie = SERIE_DWI;
    }
    if p.medallas & MEDALLA_HONOR != 0 {
        serie = SERIE_HONOR;
    }
    for i in (0..8).rev() {
        let si = if i == 6 { seis(p) } else { hecha(p, i) };
        if si {
            serie = i as i32;
        }
    }
    serie
}

/// Lo que guarda la pantalla de la galería (`GalleryData`, shell.h:467-472) y lo que comparte con la de
/// diapositivas (`g_SlideSet`, `g_SlideIndex`, SHELL.BIN 0x8007E868 y 0x8007E86C).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Galeria {
    /// La serie elegida (`set`, 0 a 9; [`NINGUNA`]).
    pub serie: i32,
    /// Se sale al título (`exitPending`, la orden `CMD_EXIT`).
    pub salir: bool,
    /// La serie de diapositivas (`g_SlideSet`, desde 1) y la diapositiva (`g_SlideIndex`, desde 1).
    pub diapositivas: i32,
    pub diapositiva: i32,
    /// Se sale de las diapositivas a la galería (`SlideData.leaving`, triángulo).
    pub dejando: bool,
}

impl Default for Galeria {
    /// Como la dejan las creadoras (`Shell_Init`): `GalleryMenu_Create` sin serie (gallery_menu.c:33-40,
    /// `Mem_AllocZero`) y `SlideMenu_Create` en la primera diapositiva de la serie 1 (slide_menu.c:36-38).
    fn default() -> Self {
        Self {
            serie: NINGUNA,
            salir: false,
            diapositivas: 1,
            diapositiva: 1,
            dejando: false,
        }
    }
}

impl Galeria {
    /// Cambia a la serie siguiente (`GALLERY_NEXT_SET`, gallery_menu.c:223-238) o a la anterior
    /// (`GALLERY_PREV_SET`, 239-254), dando la vuelta, hasta una abierta (como mucho diez intentos). Cada
    /// intento deja las diapositivas en la primera de esa serie (`g_SlideSet = set + 1`, `g_SlideIndex = 1`).
    pub fn cambiar(&mut self, p: &Progreso, siguiente: bool) {
        for _ in 0..SERIES {
            if siguiente {
                self.serie += 1;
                if self.serie >= SERIES {
                    self.serie = 0;
                }
            } else {
                self.serie -= 1;
                if self.serie < 0 {
                    self.serie = SERIES - 1;
                }
            }
            self.diapositivas = self.serie + 1;
            self.diapositiva = 1;
            if abierta(p, self.serie) {
                return;
            }
        }
    }

    /// Si la serie elegida no tiene diapositivas: la 7, la 8 y la 9 (`(u32) (data->set - 7) < 3`,
    /// gallery_menu.c:208).
    pub fn sin_diapositivas(&self) -> bool {
        (self.serie.wrapping_sub(7) as u32) < 3
    }

    /// El `.rsc` de la diapositiva y sus tres imágenes, l, r y s (`s_SlideEnter_Fmt1` a `4`, SHELL.BIN
    /// 0x8003B614-0x8003B658: «data\scr3\mslide\m%d\%d.rsc» y «mslide\m%d\%d\l.tim»…).
    pub fn rutas_diapositiva(&self) -> (String, [String; 3]) {
        let (a, b) = (self.diapositivas, self.diapositiva);
        (
            format!(r"data\scr3\mslide\m{a}\{b}.rsc"),
            ["l", "r", "s"].map(|s| format!(r"mslide\m{a}\{b}\{s}.tim")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn con(f: impl FnOnce(&mut Progreso)) -> Progreso {
        let mut p = Progreso::default();
        f(&mut p);
        p
    }

    #[test]
    fn sin_progreso_no_hay_serie() {
        let p = Progreso::default();
        assert_eq!(primera(&p), NINGUNA);
        for n in 0..SERIES {
            assert!(!abierta(&p, n), "{n}");
            assert!(cerrada(&p, n), "{n}");
        }
        assert!(cerrada(&p, NINGUNA));
    }

    #[test]
    fn cada_serie_con_su_mision() {
        // g_Missions: los registros 0 a 4 y 6 a 8 (MisTbl_Init, shell_main.c:385-400).
        for (n, slot) in [(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (5, 6), (7, 8)] {
            let p = con(|p| p.misiones[slot].hecha = true);
            assert!(abierta(&p, n), "{n}");
            assert!(!cerrada(&p, n), "{n}");
            assert_eq!(primera(&p), n, "{n}");
        }
    }

    #[test]
    fn la_seis() {
        // Con el tercer nivel de la misión 7 (registro 8) abierto o con mis[6].done.
        let p = con(|p| p.misiones[8].niveles[2].abierto = true);
        assert!(abierta(&p, 6));
        assert!(!cerrada(&p, 6));
        assert_eq!(primera(&p), 6);
        // mis[6] es también el registro de la serie 5: abre la 5 y la 6, y se elige la 5.
        let p = con(|p| p.misiones[6].hecha = true);
        assert!(abierta(&p, 6) && abierta(&p, 5));
        assert_eq!(primera(&p), 5);
        // El registro 7 (el de g_Missions[6]) no la abre en Gallery_IsOpen ni en OnEnter, pero sí la deja
        // abierta en Gallery_IsSetLocked (gallery_menu.c:61).
        let p = con(|p| p.misiones[7].hecha = true);
        assert!(!abierta(&p, 6));
        assert_eq!(primera(&p), NINGUNA);
        assert!(!cerrada(&p, 6));
    }

    #[test]
    fn las_medallas() {
        let p = con(|p| p.medallas = MEDALLA_DWI);
        assert_eq!(primera(&p), SERIE_DWI);
        assert!(abierta(&p, 9) && !abierta(&p, 8));
        assert!(!cerrada(&p, 9));
        let p = con(|p| p.medallas = MEDALLA_DWI | MEDALLA_HONOR);
        assert_eq!(primera(&p), SERIE_HONOR);
        // Una misión gana a las medallas.
        let p = con(|p| {
            p.medallas = MEDALLA_DWI | MEDALLA_HONOR;
            p.misiones[3].hecha = true;
        });
        assert_eq!(primera(&p), 3);
        // Sin su medalla, la 8 y la 9 quedan cerradas (en el original, fuera de g_Missions).
        let p = con(|p| p.medallas = MEDALLA_DWI);
        assert!(cerrada(&p, 8));
        let p = con(|p| p.medallas = MEDALLA_HONOR);
        assert!(cerrada(&p, 9));
    }

    #[test]
    fn cambiar_de_serie() {
        let p = con(|p| {
            p.misiones[2].hecha = true;
            p.misiones[4].hecha = true;
            p.medallas = MEDALLA_DWI;
        });
        let mut g = Galeria {
            serie: primera(&p),
            ..Default::default()
        };
        assert_eq!(g.serie, 2);
        // OnEnter no toca g_SlideSet: sigue en la 1.
        assert_eq!((g.diapositivas, g.diapositiva), (1, 1));
        g.diapositiva = 5;
        g.cambiar(&p, true);
        assert_eq!((g.serie, g.diapositivas, g.diapositiva), (4, 5, 1));
        g.cambiar(&p, true);
        assert_eq!((g.serie, g.diapositivas), (9, 10));
        g.cambiar(&p, true);
        assert_eq!((g.serie, g.diapositivas), (2, 3));
        g.cambiar(&p, false);
        assert_eq!((g.serie, g.diapositivas), (9, 10));
        g.cambiar(&p, false);
        assert_eq!(g.serie, 4);
        // Sin ninguna abierta da diez vueltas y queda donde estaba.
        let mut g = Galeria {
            serie: 3,
            ..Default::default()
        };
        g.cambiar(&Progreso::default(), true);
        assert_eq!((g.serie, g.diapositivas), (3, 4));
    }

    #[test]
    fn diapositivas() {
        let mut g = Galeria::default();
        for (s, sin) in [
            (0, false),
            (6, false),
            (7, true),
            (8, true),
            (9, true),
            (-1, false),
        ] {
            g.serie = s;
            assert_eq!(g.sin_diapositivas(), sin, "{s}");
        }
        g.diapositivas = 4;
        g.diapositiva = 10;
        let (rsc, tim) = g.rutas_diapositiva();
        assert_eq!(rsc, r"data\scr3\mslide\m4\10.rsc");
        assert_eq!(
            tim,
            [
                r"mslide\m4\10\l.tim",
                r"mslide\m4\10\r.tim",
                r"mslide\m4\10\s.tim"
            ]
        );
    }
}
