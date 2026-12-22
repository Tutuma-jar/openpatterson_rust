//! La shell en marcha: la pantalla actual, su fotograma (`Menu_RunFrame`, `menu_draw.c`) y lo que
//! hace cada pantalla al entrar, al leer el mando y al atender la orden (`*_menu.c` del decomp,
//! `docs/motor/menus.md` y `docs/motor/arranque.md`).
//!
//! La shell no toca disco, GPU ni altavoces: lo que necesita de fuera lo pide con [`Salida`] (cargar
//! las texturas de una pantalla, un sonido, un vídeo, jugar un nivel, guardar o cargar) y la aplicación
//! se lo da. Cada paso (30 por segundo, como el original) deja en [`Shell::dibujos`] lo que se ve.

use std::collections::HashMap;

use super::control::{self, Control};
use super::dibujo::{self, Fundido, Lista, Pieza, Sentido};
use super::dos::{self, Dos, PartidaDos};
use super::enigma::{self, Contrasenas, Creditos, Enigma};
use super::galeria::{self, Galeria};
use super::menus::{Elemento, Menus, Pantalla};
use super::modelo::{self, Vista};
use super::nombre::{self, NombreJugador};
use super::progreso::{
    Lanzado, MEDALLA_DWI, MEDALLA_HONOR, MEDALLA_PLATA, MISIONES, Progreso, TRUCO_INVENCIBLE,
};
use crate::partida::ResultadoNivel;

/// Los botones comunes de la shell que usan las pantallas de siempre (los de los dos mandos: `BTN_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boton {
    Arriba,
    Abajo,
    Izquierda,
    Derecha,
    Cruz,
    Triangulo,
    Start,
}

impl Boton {
    /// Su botón lógico ([`btn`]).
    const fn n(self) -> usize {
        match self {
            Boton::Arriba => btn::ARRIBA,
            Boton::Abajo => btn::ABAJO,
            Boton::Izquierda => btn::IZQUIERDA,
            Boton::Derecha => btn::DERECHA,
            Boton::Cruz => btn::CRUZ,
            Boton::Triangulo => btn::TRIANGULO,
            Boton::Start => btn::START,
        }
    }

    /// Su bit en los botones del mando (`PAD_*`, `include/pad.h`, a lógica positiva).
    pub const fn bit(self) -> u16 {
        match self {
            Boton::Arriba => pad::ARRIBA,
            Boton::Abajo => pad::ABAJO,
            Boton::Izquierda => pad::IZQUIERDA,
            Boton::Derecha => pad::DERECHA,
            Boton::Cruz => pad::CRUZ,
            Boton::Triangulo => pad::TRIANGULO,
            Boton::Start => pad::START,
        }
    }
}

const BOTONES: usize = 7;

/// Los bits de los botones del mando (`PAD_*`, `include/pad.h`; `g_PadBits1`, a lógica positiva).
pub mod pad {
    pub const L2: u16 = 0x1;
    pub const R2: u16 = 0x2;
    pub const L1: u16 = 0x4;
    pub const R1: u16 = 0x8;
    pub const TRIANGULO: u16 = 0x10;
    pub const CIRCULO: u16 = 0x20;
    pub const CRUZ: u16 = 0x40;
    pub const CUADRADO: u16 = 0x80;
    pub const SELECT: u16 = 0x100;
    pub const START: u16 = 0x800;
    pub const ARRIBA: u16 = 0x1000;
    pub const DERECHA: u16 = 0x2000;
    pub const ABAJO: u16 = 0x4000;
    pub const IZQUIERDA: u16 = 0x8000;
}

/// Los botones lógicos de la shell (`BTN_*`, shell.h:1607-1642): de 0 a 0x11, de cualquiera de los dos mandos; de
/// 0x12 a 0x19, solo del primero (`BTN1_*`), y de 0x1A a 0x21, solo del segundo (`BTN2_*`).
pub mod btn {
    pub const ARRIBA: usize = 0;
    pub const ABAJO: usize = 1;
    pub const IZQUIERDA: usize = 2;
    pub const DERECHA: usize = 3;
    pub const L1: usize = 4;
    pub const L2: usize = 5;
    pub const TRIANGULO: usize = 6;
    pub const CRUZ: usize = 7;
    pub const CUADRADO: usize = 8;
    pub const CIRCULO: usize = 9;
    pub const R1: usize = 10;
    pub const R2: usize = 11;
    pub const START: usize = 12;
    pub const SELECT: usize = 13;
    pub const STICK_IZQUIERDA: usize = 14;
    pub const STICK_DERECHA: usize = 15;
    pub const STICK_ARRIBA: usize = 16;
    pub const STICK_ABAJO: usize = 17;
    /// El botón `k` propio del mando `m` (0 o 1): `BTN1_*` o `BTN2_*`.
    pub const fn propio(m: usize, k: usize) -> usize {
        0x12 + 8 * m + k
    }
    /// Los propios de un mando, en el orden de `BTN1_*`.
    pub const P_IZQUIERDA: usize = 0;
    pub const P_DERECHA: usize = 1;
    pub const P_STICK_IZQUIERDA: usize = 2;
    pub const P_STICK_DERECHA: usize = 3;
    pub const P_CRUZ: usize = 4;
    pub const P_TRIANGULO: usize = 5;
    pub const P_START: usize = 6;
    pub const P_SELECT: usize = 7;
    /// Cuántos hay.
    pub const N: usize = 0x22;
}

/// El común que se gasta con cada botón propio de un mando (`g_PadEquiv1` y `g_PadEquiv2`, SHELL.BIN 0x8007BC88 y
/// 0x8007BCA8, las dos iguales): izquierda, derecha, stick a la izquierda y a la derecha, X, triángulo, START y SELECT.
const EQUIVALENTE: [usize; 8] = [
    btn::IZQUIERDA,
    btn::DERECHA,
    btn::STICK_IZQUIERDA,
    btn::STICK_DERECHA,
    btn::CRUZ,
    btn::TRIANGULO,
    btn::START,
    btn::SELECT,
];

/// El tipo de un mando para la shell (`PADTYPE_*`, shell.h:1601-1604; `Pad_CheckMode`).
pub mod tipo {
    pub const DIGITAL: u8 = 0;
    /// Analógico sin el modo extendido del DualShock.
    pub const ANALOGICO: u8 = 1;
    pub const DUALSHOCK: u8 = 2;
    pub const NINGUNO: u8 = 3;
}

/// Un mando en un fotograma, como lo lee `Pad_Update` de su búfer de libpad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadShell {
    /// Conectado (`g_PadBufN[0] == 0`).
    pub conectado: bool,
    /// Su tipo ([`tipo`]); sin conectar, da igual.
    pub tipo: u8,
    /// Los botones ([`pad`]).
    pub botones: u16,
    /// Los sticks: el izquierdo x e y y el derecho x e y (`g_Pad1LeftX`…; 0x80 en el centro).
    pub sticks: [u8; 4],
}

impl Default for PadShell {
    /// Sin conectar.
    fn default() -> Self {
        Self {
            conectado: false,
            tipo: tipo::NINGUNO,
            botones: 0,
            sticks: [0x80; 4],
        }
    }
}

impl PadShell {
    /// Un mando digital conectado con esos botones.
    pub fn digital(botones: u16) -> Self {
        Self {
            conectado: true,
            tipo: tipo::DIGITAL,
            botones,
            ..Self::default()
        }
    }
}

/// Un botón lógico (`PadBtn`): pulsado, `changed` (se invierte en cada flanco; al volver a 0 borra `used`) y `used`
/// (`Pad_Pressed` ya lo gastó).
#[derive(Debug, Clone, Copy, Default)]
struct Btn {
    abajo: bool,
    cambio: bool,
    usado: bool,
}

impl Btn {
    /// `PADBTN_TOGGLE` en un flanco.
    /// `true` en un flanco (`PADBTN_TOGGLE`, pad.c:20-24, que además suma uno a `g_TitleCount`).
    fn poner(&mut self, v: bool) -> bool {
        if v != self.abajo {
            self.cambio = !self.cambio;
            if !self.cambio {
                self.usado = false;
            }
            self.abajo = v;
            return true;
        }
        false
    }
}

/// Los mandos como los ve la shell (`Pad_Update`, `Pad_Pressed`, pad.c): las tablas de botones lógicos de los dos
/// (`g_PadBtn1`, `g_PadBtn2`), donde cada pulsación se da una vez, a quien la lea primero mientras sigue pulsado, sin
/// repetición; su tipo y sus sticks.
#[derive(Debug, Clone)]
pub struct Mando {
    b: [[Btn; btn::N]; 2],
    /// `g_PadType`.
    pub tipo: [u8; 2],
    /// Los sticks de la última lectura con el mando conectado.
    pub sticks: [[u8; 4]; 2],
    /// Conectado en la última lectura (`g_PadBufN[0] == 0`).
    pub conectado: [bool; 2],
}

impl Default for Mando {
    fn default() -> Self {
        Self {
            b: [[Btn::default(); btn::N]; 2],
            tipo: [tipo::NINGUNO; 2],
            sticks: [[0x80; 4]; 2],
            conectado: [false; 2],
        }
    }
}

impl Mando {
    /// `Pad_Update` (pad.c:80-171) con lo que dan los dos mandos. Devuelve los flancos, que el original suma a
    /// `g_TitleCount` (`PADBTN_TOGGLE`, pad.c:20).
    pub fn actualizar(&mut self, l: &[PadShell; 2]) -> u32 {
        let mut flancos = 0;
        let mut bits = [0u16; 2];
        let mut analogico = [false; 2];
        for m in 0..2 {
            self.conectado[m] = l[m].conectado;
            if l[m].conectado {
                bits[m] = l[m].botones;
                self.tipo[m] = l[m].tipo;
                self.sticks[m] = l[m].sticks;
                // `PAD_ANALOG`: `g_PadBitsN` (un `~` de 32 bits, nunca 0 con el mando) y analógico o DualShock.
                analogico[m] = matches!(l[m].tipo, tipo::ANALOGICO | tipo::DUALSHOCK);
            } else {
                self.tipo[m] = tipo::NINGUNO;
            }
        }
        let x = |m: usize| self.sticks[m][0];
        let y = |m: usize| self.sticks[m][1];
        // Los propios de cada mando, en su tabla.
        for m in 0..2 {
            let v = [
                bits[m] & pad::IZQUIERDA != 0,
                bits[m] & pad::DERECHA != 0,
                analogico[m] && x(m) < 9,
                analogico[m] && x(m) >= 0xF7,
                bits[m] & pad::CRUZ != 0,
                bits[m] & pad::TRIANGULO != 0,
                bits[m] & pad::START != 0,
                bits[m] & pad::SELECT != 0,
            ];
            for (k, v) in v.into_iter().enumerate() {
                flancos += u32::from(self.b[m][btn::propio(m, k)].poner(v));
            }
        }
        // Los comunes, de cualquiera de los dos, en las dos tablas; el stick cuenta cerca de sus extremos.
        let cualquiera = |b: u16| (bits[0] | bits[1]) & b != 0;
        let stick = |f: &dyn Fn(usize) -> bool| (analogico[0] && f(0)) || (analogico[1] && f(1));
        let comunes = [
            (btn::ARRIBA, cualquiera(pad::ARRIBA)),
            (btn::ABAJO, cualquiera(pad::ABAJO)),
            (btn::IZQUIERDA, cualquiera(pad::IZQUIERDA)),
            (btn::DERECHA, cualquiera(pad::DERECHA)),
            (btn::L1, cualquiera(pad::L1)),
            (btn::L2, cualquiera(pad::L2)),
            (btn::TRIANGULO, cualquiera(pad::TRIANGULO)),
            (btn::CRUZ, cualquiera(pad::CRUZ)),
            (btn::CUADRADO, cualquiera(pad::CUADRADO)),
            (btn::CIRCULO, cualquiera(pad::CIRCULO)),
            (btn::R1, cualquiera(pad::R1)),
            (btn::R2, cualquiera(pad::R2)),
            (btn::START, cualquiera(pad::START)),
            (btn::SELECT, cualquiera(pad::SELECT)),
            (btn::STICK_IZQUIERDA, stick(&|m| x(m) < 9)),
            (btn::STICK_DERECHA, stick(&|m| x(m) >= 0xF7)),
            (btn::STICK_ARRIBA, stick(&|m| y(m) < 9)),
            (btn::STICK_ABAJO, stick(&|m| y(m) >= 0xF7)),
        ];
        for (n, v) in comunes {
            flancos += u32::from(self.b[0][n].poner(v));
            flancos += u32::from(self.b[1][n].poner(v));
        }
        flancos
    }

    /// `Pad_Pressed` (pad.c:174-201): la pulsación del botón lógico `n`, si está por leer; la gasta, y también su
    /// común (o, con uno común, el mismo de la otra tabla).
    pub fn pulsado_n(&mut self, n: usize) -> bool {
        let propio1 = (0x12..0x1A).contains(&n);
        let propio2 = (0x1A..0x22).contains(&n);
        for (t, otra, fuera, base) in [(1, 0, propio1, 0x1A), (0, 1, propio2, 0x12)] {
            let b = &self.b[t][n];
            if b.cambio && !fuera && !b.usado {
                self.b[t][n].usado = true;
                if n < 0x12 {
                    self.b[otra][n].usado = true;
                } else if (base..base + 8).contains(&n) {
                    let m = EQUIVALENTE[n - base];
                    self.b[0][m].usado = true;
                    self.b[1][m].usado = true;
                }
                return true;
            }
        }
        false
    }

    /// `PadHit` de un botón común.
    pub fn pulsado(&mut self, b: Boton) -> bool {
        self.pulsado_n(b.n())
    }

    /// Una dirección con la cruceta o con el stick (`Any(BTN_LEFT, BTN_STICK_LEFT)`…).
    fn hacia(&mut self, b: Boton) -> bool {
        let stick = match b {
            Boton::Izquierda => btn::STICK_IZQUIERDA,
            Boton::Derecha => btn::STICK_DERECHA,
            Boton::Arriba => btn::STICK_ARRIBA,
            Boton::Abajo => btn::STICK_ABAJO,
            _ => return self.pulsado(b),
        };
        self.alguno_n(b.n(), stick)
    }

    /// Qué mando ha pulsado X o START, mirando por el `orden` de la pantalla (`BTN1_CROSS`, `BTN1_START`…).
    fn acepta(&mut self, orden: [(usize, usize); 4]) -> Option<usize> {
        orden
            .into_iter()
            .find(|&(m, k)| self.pulsado_n(btn::propio(m, k)))
            .map(|(m, _)| m)
    }

    /// `Any`: de dos, el primero que esté (sin gastar el segundo si es el primero).
    fn alguno(&mut self, a: Boton, b: Boton) -> bool {
        self.pulsado(a) || self.pulsado(b)
    }

    /// `Any` con botones lógicos.
    fn alguno_n(&mut self, a: usize, b: usize) -> bool {
        self.pulsado_n(a) || self.pulsado_n(b)
    }
}

/// Los pulsados, en el orden de [`Boton`].
pub fn botones(f: impl Fn(Boton) -> bool) -> [bool; BOTONES] {
    use Boton::*;
    [Arriba, Abajo, Izquierda, Derecha, Cruz, Triangulo, Start].map(f)
}

/// Lo que la shell pide a la aplicación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Salida {
    /// Cargar las texturas de la pantalla: el primer `.rsc` que exista de la lista.
    Recursos(Vec<String>),
    /// Un efecto del banco de la shell (`Shell.VAB`), con su tono (0x10000, el suyo).
    Sonido { id: u16, tono: u32 },
    /// Un efecto del banco de la shell cuya voz se vigila (`g_TitleVoiceChan`): la aplicación dice
    /// en [`Shell::voz_suena`] si sigue sonando.
    Voz(u16),
    /// El fondo sonoro del título (`g_TitleMutedVoice`): el efecto 4 en bucle, una octava abajo, se
    /// oye (`true`, al volumen de efectos) o calla.
    FondoTitulo(bool),
    /// Reproducir un vídeo y llamar luego a [`Shell::video_acabado`]; con `marco`, dentro del de la
    /// sala de cine (`Movie_DrawBorder`).
    Video {
        ruta: String,
        ultimo: u32,
        doble: bool,
        marco: bool,
    },
    /// Jugar el nivel y llamar luego a [`Shell::volver`].
    Jugar(Lanzado),
    /// Jugar la partida a dos y llamar luego a [`Shell::volver`].
    JugarDos(PartidaDos),
    /// Guardar [`Shell::progreso`] y dar el resultado a [`Shell::guardado`].
    Guardar,
    /// Leer la partida guardada y dársela a [`Shell::cargado`].
    Cargar,
    /// Cambiaron las opciones de sonido.
    Opciones,
}

/// Por qué se volvió de un nivel (`g_LevelExitReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Razon {
    /// Ganado (`REASON_WON`): con los objetivos principales o sin ellos.
    Ganado,
    /// Abandonado desde la pausa (`REASON_MENU`).
    Menu,
    /// Sin nivel: arranque o partida nueva (`REASON_TITLE`).
    Titulo,
    /// Ya apuntado (`REASON_DONE`).
    Hecho,
}

// Órdenes (`CMD_*`, y las de cada pantalla sobre los mismos números).
/// El valor inicial de `g_TitleCount` (en `.data` del SLUS, 0x80039C68): 1. El primer `Shell_Init` lo deja en 2 y
/// arranca con `mtitle2`.
pub const CUENTA_TITULO: u32 = 1;
/// Dónde está `g_TitleCount` en el SLUS.
pub const DIR_CUENTA_TITULO: u32 = 0x8003_9C68;

/// El orden en que se miran X y START en el título (title_menu.c:412) y en la sala de guerra (war_menu.c:214, 229).
const ACEPTA_UNO_A_UNO: [(usize, usize); 4] = [
    (0, btn::P_CRUZ),
    (0, btn::P_START),
    (1, btn::P_CRUZ),
    (1, btn::P_START),
];
/// El de las misiones (mission_menu.c:437-438).
const ACEPTA_MISION: [(usize, usize); 4] = [
    (0, btn::P_CRUZ),
    (1, btn::P_CRUZ),
    (0, btn::P_START),
    (1, btn::P_START),
];

const SALIR: u8 = 2;
const ANTERIOR: u8 = 3;
const SIGUIENTE: u8 = 4;
const DERECHA: u8 = 5;
const IZQUIERDA: u8 = 6;
const VOLVER: u8 = 7;
const ESPECIAL: u8 = 10;
const ESPECIAL2: u8 = 11;
const ESPECIAL3: u8 = 12;
const ESPECIAL4: u8 = 13;
// Las de la pantalla de contraseñas (`CMD_UP`, `CMD_DOWN` y `CMD_PRESS`, shell.h:1656-1659).
const ARRIBA: u8 = 7;
const ABAJO: u8 = 8;
const PULSAR: u8 = 10;
// La de salir sin nombre de la pantalla del nombre (`PNAME_ACCEPT`, shell.h:1677).
const NOMBRE_SALIR: u8 = 11;
// Las de las pantallas del mando (shell.h:1663-1666): volver al principio de `m_ctrl` (`CTRL_BACK`, 7), dejar el
// esquema como estaba (`CONFIG_KEEP`, 5), aceptar una posición de la calibración (`CALIB_ACCEPT`, 5) y repetirla
// (`CALIB_RETRY`, 6). Aquí con números propios: `m_ctrl` usa también `CMD_RIGHT` y `CMD_LEFT`.
const CTRL_VOLVER: u8 = 20;
const ESQUEMA_DEJAR: u8 = 21;
const CALIB_ACEPTAR: u8 = 22;
const CALIB_REPETIR: u8 = 23;
// Las de los personajes (`UNIFORM_*`), también con números propios: la del jugador 1 y la del 2.
const UNIFORME_IZQUIERDA: [u8; 2] = [24, 25];
const UNIFORME_DERECHA: [u8; 2] = [26, 27];
const UNIFORME_FIJAR: [u8; 2] = [28, 29];
const UNIFORME_SOLTAR: [u8; 2] = [30, 31];
// Las de la galería (`GALLERY_*`, shell.h:1669-1673); sale con `CMD_EXIT` ([`VOLVER`]).
const GALERIA_SIGUIENTE: u8 = 5;
const GALERIA_ANTERIOR: u8 = 6;
const GALERIA_VOLVER: u8 = 8;
const GALERIA_ENTRAR: u8 = 9;
const GALERIA_CAMBIAR: u8 = 10;

// Efectos comunes.
const SFX_MOVER: u16 = 5;
const SFX_ACEPTAR: u16 = 6;
const SFX_ATRAS: u16 = 7;

/// Pasos quieto en el título hasta el vídeo de demostración (`g_TitleTimeout`, 32 s).
pub const ESPERA_TITULO: i32 = 0x3C0;

/// Las cifras de la evaluación: hasta 999 999 (`Eval_FormatNumber`, `PmEval_FormatNumber`).
pub fn cifras(v: i64) -> String {
    if v > 999_999 {
        "999999".into()
    } else {
        v.max(0).to_string()
    }
}

/// Posiciones de los números de la evaluación del nivel (`g_PmEvalNumPos`).
const POS_PMEVAL: [[i32; 2]; 15] = [
    [285, 61],
    [371, 61],
    [288, 71],
    [224, 81],
    [167, 91],
    [280, 110],
    [347, 121],
    [319, 132],
    [125, 159],
    [134, 169],
    [134, 178],
    [165, 188],
    [175, 198],
    [333, 187],
    [344, 198],
];

/// Las de la evaluación de la partida (`g_EvalNumPos`).
const POS_EVAL: [[i32; 2]; 13] = [
    [288, 71],
    [224, 81],
    [167, 91],
    [280, 110],
    [347, 121],
    [319, 132],
    [125, 159],
    [134, 169],
    [134, 178],
    [165, 188],
    [175, 198],
    [333, 187],
    [344, 198],
];

/// Estrellas de cada nivel en la pantalla de misiones (`k_LevelStarPos`).
const POS_ESTRELLAS: [[[i32; 2]; 4]; 7] = [
    [[340, 81], [274, 93], [231, 106], [0, 0]],
    [[402, 79], [338, 93], [232, 106], [253, 119]],
    [[308, 79], [372, 92], [285, 105], [169, 118]],
    [[331, 81], [308, 93], [349, 106], [0, 0]],
    [[343, 79], [383, 93], [372, 106], [236, 119]],
    [[254, 80], [317, 93], [286, 106], [0, 0]],
    [[299, 79], [331, 92], [278, 107], [0, 0]],
];
const POS_MEDALLAS: [[i32; 2]; 7] = [
    [313, 68],
    [430, 81],
    [331, 93],
    [448, 106],
    [420, 120],
    [446, 133],
    [365, 147],
];
const NIVELES_MENU: [usize; 7] = [3, 4, 4, 3, 4, 3, 3];

/// La shell.
pub struct Shell {
    pub menus: Menus,
    /// Las pantallas recién montadas, para volver a montarlas al volver de un nivel.
    iniciales: Menus,
    /// La pantalla en curso.
    pub actual: usize,
    pub progreso: Progreso,
    pub razon: Razon,
    /// Lo último lanzado y si fue de la campaña (`LAUNCH_MISSION`).
    pub lanzado: Lanzado,
    pub de_campana: bool,
    /// El resultado del último nivel.
    pub resultado: Option<ResultadoNivel>,
    /// Hay progreso sin guardar (`g_UnsavedProgress`).
    pub sin_guardar: bool,
    guardado: bool,
    guardar_desde_mision: bool,
    video_vuelta: u8,
    video_de_galeria: bool,
    video_de_titulo: bool,
    video_tras_mision: bool,
    nota: i16,
    fundido: Fundido,
    retardo: i32,
    entrada: bool,
    entrar: bool,
    en_video: bool,
    pub mando: Mando,
    dejando: bool,
    titulo_espera: i32,
    titulo_agotado: bool,
    titulo_voz: Option<i32>,
    /// La voz pedida con [`Salida::Voz`] sigue sonando (`g_VoiceStatus[g_TitleVoiceChan] == 1`); lo
    /// pone la aplicación antes de cada paso.
    pub voz_suena: bool,
    /// La variante del título de este `Shell_Init` (1 o 2, `g_TitleVariant`).
    pub variante: u8,
    /// `g_TitleCount`: las cargas de la shell y los flancos de los botones; su paridad elige la variante.
    pub cuenta_titulo: u32,
    /// La vista de los modelos (`g_ViewState`, `View_Set`).
    pub vista: Vista,
    ambiente: [i32; 3],
    azar: u32,
    guerra_pregunta: bool,
    guerra_si: bool,
    mision_lista: bool,
    mision_eleccion: usize,
    mision_nivel: usize,
    postmis_orden: u8,
    postmis_ultimo: bool,
    audio_sube: [bool; 2],
    /// Se acaba de cargar una partida.
    cargada: bool,
    /// Los números que se dibujan (evaluaciones): texto y posición.
    numeros: Vec<(String, [i32; 2])>,
    /// Tamaño de cada textura cargada, por nombre en minúsculas (lo pone la aplicación).
    pub tamanos: HashMap<String, [i32; 2]>,
    /// Lo pedido en el último paso.
    pub salidas: Vec<Salida>,
    /// Lo que se ve, en orden de dibujo, y lo que resta el fundido (0–255).
    pub dibujos: Vec<Pieza>,
    pub resta: u8,
    /// Acaba de salir de una pantalla: este fotograma es negro.
    pub negro: bool,
    /// La tabla de contraseñas (`g_Codes`, la lee la aplicación de `SHELL.BIN`); vacía, ninguna vale.
    pub contrasenas: Contrasenas,
    /// La pantalla de contraseñas y la de créditos.
    pub enigma: Enigma,
    pub creditos: Creditos,
    /// La galería y sus diapositivas.
    pub galeria: Galeria,
    /// Las pantallas del mando.
    pub control: Control,
    /// Las pantallas de dos jugadores.
    pub dos: Dos,
    /// La razón de antes de la partida a dos (`g_MultExitReason`), que se repone al volver.
    pub razon_dos: Razon,
    /// La pantalla del nombre del jugador.
    pub jugador: NombreJugador,
    /// La partida tiene nombre, tecleado o cargado (`g_PlayerNamed`, del SLUS: sigue al volver de un nivel); sin
    /// él, guardar pide antes el nombre.
    pub con_nombre: bool,
}

impl Shell {
    /// La shell al arrancar el juego (`Shell_Init` la primera vez): opciones por defecto, partida
    /// nueva y el vídeo de EA. El título es el que toca por `g_TitleCount` ([`Shell::cuenta_titulo`]).
    pub fn new(mut menus: Menus) -> Self {
        // Lo que ponen las creadoras de las pantallas (`*Menu_Create`): el cursor de las
        // condecoraciones empieza en el segundo elemento (`menu->cur = menu->first->next`).
        if let Some(i) = menus.buscar("m_commend") {
            menus.pantallas[i].cursor = 1;
        }
        let mut s = Self {
            iniciales: menus.clone(),
            menus,
            actual: 0,
            progreso: Progreso::default(),
            razon: Razon::Titulo,
            lanzado: Lanzado::default(),
            de_campana: false,
            resultado: None,
            sin_guardar: false,
            guardado: false,
            guardar_desde_mision: false,
            video_vuelta: 0,
            video_de_galeria: false,
            video_de_titulo: false,
            video_tras_mision: false,
            nota: 0,
            fundido: Fundido::new(Sentido::Entrada),
            retardo: 8,
            entrada: false,
            entrar: true,
            en_video: false,
            mando: Mando::default(),
            dejando: false,
            titulo_espera: ESPERA_TITULO,
            titulo_agotado: false,
            titulo_voz: None,
            voz_suena: false,
            variante: 1,
            cuenta_titulo: CUENTA_TITULO,
            vista: Vista::default(),
            ambiente: [0; 3],
            azar: 0x1234_5678,
            guerra_pregunta: false,
            guerra_si: false,
            mision_lista: true,
            mision_eleccion: 0,
            mision_nivel: 0,
            postmis_orden: 0,
            postmis_ultimo: false,
            audio_sube: [true; 2],
            cargada: false,
            numeros: Vec::new(),
            tamanos: HashMap::new(),
            salidas: Vec::new(),
            dibujos: Vec::new(),
            resta: 0,
            negro: false,
            contrasenas: Contrasenas::default(),
            enigma: Enigma::default(),
            creditos: Creditos::default(),
            galeria: Galeria::default(),
            dos: Dos::default(),
            razon_dos: Razon::Ganado,
            jugador: NombreJugador::default(),
            control: Control::default(),
            // `Opts_SetDefaults` (shell_main.c:377).
            con_nombre: false,
        };
        s.crear_titulo();
        s.ir("m_movie_ea");
        s
    }

    /// `TitleMenu_Create` (title_menu.c:37-52), en cada `Shell_Init`: suma uno a `g_TitleCount` y monta la variante
    /// del título por su paridad (impar, `mtitle1`). También, de `Shell_Init` (shell_main.c:210-212), la vista a cero.
    fn crear_titulo(&mut self) {
        self.cuenta_titulo = self.cuenta_titulo.wrapping_add(1);
        self.variante = if self.cuenta_titulo & 1 != 0 { 1 } else { 2 };
        self.menus.usar_titulo(self.variante);
        // `Menu_SetSoundFn(menu, Screen_PlaySfx)` (title_menu.c:69): las pistas de sus actores suenan.
        if let Some(t) = self.menus.buscar("m_title") {
            for a in &mut self.menus.pantallas[t].actores {
                a.pista.con_sonido = true;
            }
        }
        self.vista = Vista::default();
    }

    /// Empieza en otra pantalla (para pruebas y capturas).
    pub fn empezar_en(&mut self, nombre: &str) {
        self.ir(nombre);
    }

    /// La nota de la última evaluación (`g_OverallRating`).
    pub fn nota(&self) -> i16 {
        self.nota
    }

    /// Se guarda desde el fin de misión (`g_SaveFromMission`): al acabar, se vuelve a él.
    pub fn guardar_desde_mision(&self) -> bool {
        self.guardar_desde_mision
    }

    /// El nombre de la pantalla en curso.
    pub fn nombre(&self) -> &str {
        &self.menus.pantallas[self.actual].nombre
    }

    fn ir(&mut self, nombre: &str) {
        modelo::descargar_actores(&mut self.menus.pantallas[self.actual].actores);
        match self.menus.buscar(nombre) {
            Some(i) => self.actual = i,
            None => {
                // Un enlace roto en el original deja la pantalla nula; aquí, el título.
                self.actual = self.menus.buscar("m_title").unwrap_or(0);
            }
        }
        self.entrar = true;
    }

    fn rand(&mut self) -> u32 {
        self.azar = self.azar.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (self.azar >> 16) & 0x7FFF
    }

    fn p(&mut self) -> &mut Pantalla {
        &mut self.menus.pantallas[self.actual]
    }

    fn sonido(&mut self, id: u16) {
        self.salidas.push(Salida::Sonido { id, tono: 0x10000 });
    }

    fn cursor(&self) -> usize {
        self.menus.pantallas[self.actual].cursor
    }

    fn fundir_salida(&mut self) {
        self.fundido = Fundido::new(Sentido::Salida);
        self.entrada = false;
    }

    /// El fundido de salida acabó: hay que elegir pantalla.
    fn salida_hecha(&self) -> bool {
        self.fundido.hecho && self.fundido.sentido == Sentido::Salida
    }

    /// La pantalla del enlace del elemento en curso.
    fn enlace(&self) -> Option<usize> {
        let p = &self.menus.pantallas[self.actual];
        p.elementos.get(p.cursor).and_then(|e| e.enlace)
    }

    fn a(&mut self, siguiente: Option<usize>) {
        modelo::descargar_actores(&mut self.menus.pantallas[self.actual].actores);
        self.actual = siguiente.unwrap_or_else(|| self.menus.buscar("m_title").unwrap_or(0));
        self.entrar = true;
        self.negro = true;
    }

    fn a_nombre(&mut self, n: &str) {
        let i = self.menus.buscar(n);
        self.a(i);
    }

    /// Un paso con los botones comunes `pulsados` en un mando digital (el primero; el segundo, sin conectar).
    pub fn paso(&mut self, pulsados: [bool; BOTONES]) {
        let mut b = 0;
        for (k, x) in [
            Boton::Arriba,
            Boton::Abajo,
            Boton::Izquierda,
            Boton::Derecha,
            Boton::Cruz,
            Boton::Triangulo,
            Boton::Start,
        ]
        .into_iter()
        .enumerate()
        {
            if pulsados[k] {
                b |= x.bit();
            }
        }
        self.paso_con(&[PadShell::digital(b), PadShell::default()]);
    }

    /// Un paso con lo que dan los dos mandos.
    pub fn paso_con(&mut self, mandos: &[PadShell; 2]) {
        let flancos = self.mando.actualizar(mandos);
        self.cuenta_titulo = self.cuenta_titulo.wrapping_add(flancos);
        self.salidas.clear();
        self.negro = false;
        // Con un vídeo no se dibuja la pantalla: `MovieMenu_OnDraw` (movie_menu.c:284-315) solo reproduce el vídeo
        // (`Menu_DrawBackdrop`), sin `Screen_Draw` ni sus actores.
        if self.en_video {
            self.dibujos.clear();
            return;
        }
        if self.entrar {
            self.entrar = false;
            self.al_entrar();
            if self.en_video {
                self.dibujos.clear();
                return;
            }
        }
        // `onDraw`: lo propio de la pantalla y `Screen_Draw`.
        self.antes_de_dibujar();
        let mut l = Lista::default();
        self.numeros_a(&mut l);
        let i = self.actual;
        l.pantalla(&mut self.menus.pantallas[i], &self.vista);
        self.dibujos = l.ordenar();
        // Lo que las pistas pidieron al cambiar de clave (`Screen_PlaySfx`, screen.c:191-211: el efecto al volumen de
        // los efectos), en el orden de los actores.
        let sonidos: Vec<i32> = self.menus.pantallas[i]
            .actores
            .iter_mut()
            .filter_map(|a| a.pista.sonar.take())
            .collect();
        for id in sonidos {
            self.sonido(id as u16);
        }
        if !self.fundido.hecho {
            self.retardo = 8;
            self.entrada = false;
        } else {
            self.retardo -= 1;
            if self.retardo < 0 {
                self.entrada = true;
                self.retardo = -1;
            }
        }
        self.resta = if self.fundido.hecho {
            if self.fundido.sentido == Sentido::Salida {
                255
            } else {
                0
            }
        } else {
            self.fundido.paso()
        };
        let orden = if self.entrada { self.leer() } else { 0 };
        self.atender(orden);
    }

    /// Acabó el vídeo que se pidió (`MovieMenu_OnCommand`). `saltado`: con START.
    pub fn video_acabado(&mut self, saltado: bool) {
        self.en_video = false;
        let nombre = self.nombre().to_owned();
        let p = &self.menus.pantallas[self.actual];
        let tiene = |pre: &str| {
            p.elementos
                .iter()
                .any(|e| e.nombre.starts_with(pre) && e.nombre.len() == pre.len() + 1)
        };
        let (breve, galeria) = (tiene("m_i_b"), tiene("m_i_g"));
        if saltado && ["m_movie_ea", "m_movie_dwi", "m_movie_moh"].contains(&nombre.as_str()) {
            return self.a_nombre("m_title");
        }
        if breve {
            if self.video_de_titulo {
                self.video_de_titulo = false;
                return self.a_nombre("m_title");
            }
        } else if galeria {
            if self.video_tras_mision {
                self.video_tras_mision = false;
                return self.a_nombre("m_pmeval");
            }
        } else if self.video_vuelta == 3 {
            self.video_vuelta = 2;
            return self.a_nombre("m_movie_mov_medal");
        } else if (self.video_vuelta == 1 || self.video_vuelta == 2) && !self.video_de_galeria {
            return self.a_nombre("m_postmis");
        }
        let e = self.enlace();
        self.a(e);
    }

    /// Se vuelve de un nivel (`Shell_Init` al volver): con `resultado` si se ganó, sin él si se
    /// abandonó desde la pausa. De una partida a dos, a `m_play` con la razón de antes (shell_main.c:288-290).
    pub fn volver(&mut self, resultado: Option<ResultadoNivel>) {
        // `Shell_Exit` liberó las pantallas (`Menu_FreeAll`) y `Shell_Init` las crea de nuevo, con
        // el mando a cero (`memset(g_PadBtn*)`).
        // Con ellas vuelven los datos de sus creadoras: el sentido de los volúmenes
        // (`g_AudioDir0/1 = 1`, `AudioMenu_Create`) y el cursor de las condecoraciones.
        self.menus = self.iniciales.clone();
        self.crear_titulo();
        self.audio_sube = [true; 2];
        // `EnigmaMenu_Create` desarma la 0x3B (enigma_menu.c:57) y `DwiEmpMenu_Create` deja los créditos en la
        // página 1 sin variante (dwi_emp_menu.c:38-40).
        self.enigma.armada = false;
        self.creditos = Creditos::default();
        // `GalleryMenu_Create` deja la galería sin serie (gallery_menu.c:40) y `SlideMenu_Create`, las diapositivas
        // en la primera de la serie 1 (slide_menu.c:36-38).
        self.galeria = Galeria::default();
        self.mando = Mando::default();
        self.razon = if resultado.is_some() {
            Razon::Ganado
        } else {
            Razon::Menu
        };
        self.resultado = resultado;
        self.video_tras_mision = false;
        self.video_de_titulo = false;
        self.video_de_galeria = false;
        self.video_vuelta = 0;
        self.guardado = false;
        self.guardar_desde_mision = false;
        self.nota = 0;
        self.fundido = Fundido::new(Sentido::Entrada);
        let completo = self.resultado.as_ref().is_some_and(|r| r.completo);
        let l = self.lanzado;
        if self.de_campana && self.razon == Razon::Ganado {
            if completo && l.ultimo() {
                self.video_tras_mision = true;
                self.ir(&format!("m_movie_g{}", l.mision + 1));
            } else if completo && l.nivel == 1 && l.mision == 7 {
                self.video_tras_mision = true;
                self.ir("m_movie_g7");
            } else {
                self.ir("m_pmeval");
            }
        } else if self.dos.lanzada {
            self.resultado = None;
            self.razon = self.razon_dos;
            self.ir("m_play");
        } else {
            self.ir("m_title");
        }
    }

    /// La partida leída tras [`Salida::Cargar`] (`Load_ApplyGame`).
    pub fn cargado(&mut self, p: Option<Progreso>) {
        if let Some(p) = p {
            self.progreso = p;
            self.razon = Razon::Hecho;
            self.sin_guardar = false;
            self.lanzado = Lanzado {
                mision: self.progreso.mision,
                nivel: self.progreso.nivel,
            };
            let m = self.progreso.mision;
            self.progreso.nivel_de[m] = self.progreso.nivel;
            self.cargada = true;
            // `Load_ApplyGame` (load_menu.c:378).
            self.con_nombre = true;
            self.salidas.push(Salida::Opciones);
            self.sonido(SFX_ACEPTAR);
            self.fundir_salida();
        } else {
            // `Load_Step`: sin partida o con una que no vale, atrás.
            self.sonido(SFX_ATRAS);
        }
    }

    /// El resultado de [`Salida::Guardar`] (`Save_Step`, `STEP_TRANSFER`): con la partida escrita, ya no
    /// queda nada sin guardar, suena aceptar y se sale; si no, suena atrás y todo sigue igual.
    pub fn guardado(&mut self, ok: bool) {
        if ok {
            self.sin_guardar = false;
            self.guardado = true;
            self.sonido(SFX_ACEPTAR);
            self.fundir_salida();
        } else {
            self.sonido(SFX_ATRAS);
        }
    }

    /// `Progress_Update`.
    fn apuntar(&mut self, seguir: bool) {
        if self.razon != Razon::Ganado || !self.de_campana {
            return;
        }
        if let Some(r) = self.resultado.clone() {
            let l = self.lanzado;
            self.progreso.apuntar(&l, &r, self.nota, seguir);
        }
        self.razon = Razon::Hecho;
    }

    /// `Game_SetLaunch(LAUNCH_MISSION)`.
    fn lanzar(&mut self) {
        self.lanzado = self.progreso.lanzar();
        self.de_campana = true;
        self.dos.lanzada = false;
        self.resultado = None;
    }

    /// `Game_SetLaunch(LAUNCH_MULTI)` (shell_main.c:909-913): la partida elegida; se apunta la razón de la última
    /// salida y lo de la campaña no se toca.
    fn lanzar_dos(&mut self) {
        self.de_campana = false;
        self.dos.lanzada = true;
        self.razon_dos = self.razon;
        self.resultado = None;
        self.salidas.push(Salida::JugarDos(self.dos.partida));
        self.entrar = true;
        self.negro = true;
    }

    /// `m_movie_bN` de la misión `mi`, o el informe si no es su primer nivel.
    fn a_informe(&mut self, mi: usize, nivel: usize) {
        self.video_de_titulo = false;
        if nivel == 0 {
            self.a_nombre(&format!("m_movie_b{}", mi + 1));
        } else {
            self.a_nombre("m_brief");
        }
    }

    // ---- entrar -------------------------------------------------------------------------------

    fn recursos(&mut self, base: &str) {
        self.salidas.push(Salida::Recursos(vec![
            format!(r"DATA\SCR1\{base}.RSC"),
            format!(r"DATA\SCR2\{base}.RSC"),
        ]));
    }

    fn al_entrar(&mut self) {
        let nombre = self.nombre().to_owned();
        self.numeros.clear();
        if nombre.starts_with("m_movie_") {
            let p = &self.menus.pantallas[self.actual];
            if let Some(m) = p.fondo.as_ref().and_then(|f| f.peliculas.first()) {
                // `MovieMenu_OnEnter`: las dos de medalla y las de informe llevan marco.
                let marco = ["m_movie_moh_medal", "m_movie_mov_medal"].contains(&nombre.as_str())
                    || nombre.starts_with("m_movie_b");
                self.salidas.push(Salida::Video {
                    ruta: m.ruta.clone(),
                    ultimo: m.ultimo.max(0) as u32,
                    doble: m.doble,
                    marco,
                });
                self.en_video = true;
            } else {
                let e = self.enlace();
                self.a(e);
            }
            return;
        }
        // `Screen_Enter`: también los modelos de los actores (`Menu_LoadActors`, screen.c:125).
        self.dejando = false;
        modelo::cargar_actores(&mut self.p().actores);
        match nombre.as_str() {
            "m_title" => {
                let v = self.variante;
                self.recursos(&format!("MTITLE{v}"));
                self.guardar_desde_mision = false;
                self.titulo_espera = ESPERA_TITULO;
                self.titulo_agotado = false;
                self.titulo_voz = None;
                let fila = if self.razon == Razon::Titulo { 1 } else { 0 };
                let p = self.p();
                let t: Vec<u32> = p.tabla.iter().skip(fila * 7).take(7).copied().collect();
                for (k, e) in p.elementos.iter_mut().enumerate() {
                    e.deshabilitado = t.get(k).is_some_and(|&v| v == 0);
                }
                p.cursor = if fila == 1 { 1 } else { 0 };
                // `View_Set(&k_TitleEnter_ViewPos, 0)` (title_menu.c:133-135).
                self.vista = Vista {
                    pos: self.menus.vista_titulo,
                    rot: [0; 3],
                };
                // La voz del fondo, con el volumen de efectos.
                self.salidas.push(Salida::FondoTitulo(true));
                for k in 0..3 {
                    self.ambiente[k] = (self.rand() % 300 + 150) as i32;
                }
            }
            "m_war" => {
                self.recursos("MWAR");
                self.guerra_pregunta = false;
                self.guerra_si = false;
            }
            "m_mission" => {
                self.recursos("MMISSION");
                self.mision_lista = true;
                self.mision_refrescar(None);
                let p = self.p();
                let e = &mut p.elementos[0];
                if e.opciones.get(e.opcion).is_none_or(|o| o.deshabilitada) {
                    e.opcion = 0;
                }
            }
            "m_brief" => {
                if self.progreso.mision == 6 {
                    self.progreso.mision = 7;
                }
                let m = self.progreso.mision;
                let (a, b) = (m + 1, self.progreso.nivel_de[m] + 1);
                self.salidas.push(Salida::Recursos(vec![format!(
                    r"DATA\SCR2\MBRIEF\M{a}\{b}.RSC"
                )]));
                let p = self.p();
                for (k, e) in p.elementos.iter_mut().enumerate().take(3) {
                    for (o, s) in e.opciones.iter_mut().zip(["l", "s", "r"]) {
                        o.nombre = format!(r"mbrief\m{a}\l{b}\{}{s}.tim", k + 1);
                    }
                }
                p.cursor = 0;
            }
            "m_pmeval" => {
                self.recursos("MPMEVAL");
                self.pmeval_entrar();
            }
            "m_postmis" => {
                self.recursos("MPOSTMIS");
                self.guardar_desde_mision = false;
                self.postmis_ultimo = self.lanzado.ultimo();
                self.postmis_preparar(false);
            }
            "m_option" => {
                self.recursos("MOPTION");
                let p = self.p();
                // El vídeo lo oculta y lo deshabilita el original (`OptionMenu_OnEnter`, option_menu.c:49-58).
                if let Some(e) = p.elementos.get_mut(4) {
                    e.deshabilitado = true;
                    e.oculto = true;
                }
            }
            "m_audio" => {
                self.recursos("MAUDIO");
                let o = &self.progreso;
                let v = [
                    o.volumen_efectos,
                    o.volumen_musica,
                    o.sonido_mono,
                    o.solo_ambiente,
                ];
                let p = self.p();
                for (e, v) in p.elementos.iter_mut().zip(v) {
                    e.opcion = usize::from(v).min(e.opciones.len().saturating_sub(1));
                }
                if let Some(f) = &mut p.fondo {
                    for k in [3, 4] {
                        if let Some(o) = f.opciones.get_mut(k) {
                            o.oculta = true;
                        }
                    }
                }
            }
            "m_commend" => {
                self.recursos("MCOMMEND");
                self.commend_pagina();
            }
            "m_secret" => {
                self.recursos("MSECRET");
                self.secreto_entrar();
            }
            "m_medals" => {
                self.recursos("MMEDALS");
                let m = self.progreso.medallas;
                let bits = [1, 2, 4, 8, 0x10, 0x20, 0x80, 0x100, 0x200, 0x400, 0x800];
                let p = self.p();
                for (e, b) in p.elementos.iter_mut().zip(bits) {
                    let tiene = m & b != 0;
                    e.deshabilitado = !tiene;
                    e.oculto = !tiene;
                }
                let ocultar: &[usize] = if m & MEDALLA_HONOR != 0 {
                    &[8, 9]
                } else if m & 0x400 != 0 {
                    &[8]
                } else {
                    &[]
                };
                for &k in ocultar {
                    p.elementos[k].oculto = true;
                    p.elementos[k].deshabilitado = true;
                }
                p.cursor = p
                    .elementos
                    .iter()
                    .position(|e| !e.deshabilitado)
                    .unwrap_or(0);
            }
            "m_eval" => {
                self.recursos("MEVAL");
                self.eval_entrar();
            }
            "m_enigma" => {
                // `EnigmaMenu_OnEnter` (enigma_menu.c:71), con `s_EnigmaRsc`.
                self.salidas
                    .push(Salida::Recursos(vec![r"DATA\SCR2\MENIGMA.RSC".into()]));
                self.enigma_entrar();
            }
            "m_pname" => {
                // `PNameMenu_OnEnter` (pname_menu.c:52), con `s_PNameRsc`.
                self.salidas
                    .push(Salida::Recursos(vec![nombre::RECURSOS.into()]));
                self.nombre_entrar();
            }
            "m_ctrl" => {
                self.recursos("MCTRL");
                self.ctrl_entrar();
            }
            "m_config" => {
                self.recursos("MCONFIG");
                self.esquema_entrar();
            }
            "m_calib" => {
                self.recursos("MCALIB");
                self.calib_entrar();
            }
            "m_dwiemp" => self.creditos_entrar(),
            "m_gallery" => self.galeria_entrar(),
            "m_slide" => self.diapositiva_entrar(),
            "m_play" => {
                self.recursos(dos::RECURSOS_JUGAR);
                self.jugar_entrar();
            }
            "m_uniform" => {
                self.recursos(dos::RECURSOS_UNIFORME);
                self.uniforme_entrar();
            }
            "m_multopt" => {
                self.recursos(dos::RECURSOS_OPCIONES);
                self.opciones_dos_entrar();
            }
            "m_save" => self.recursos("MSAVE"),
            "m_load" => self.recursos("MLOAD"),
            otra => {
                let base = format!("M{}", otra.trim_start_matches("m_").to_uppercase());
                self.recursos(&base);
            }
        }
        self.fundido = Fundido::new(Sentido::Entrada);
        self.entrada = false;
        self.retardo = 8;
    }

    // ---- dibujar ------------------------------------------------------------------------------

    fn antes_de_dibujar(&mut self) {
        if self.nombre() == "m_calib" {
            self.calib_dibujar();
        }
        if self.nombre() == "m_gallery" {
            self.galeria_dibujar();
        }
        if self.nombre() == "m_play" {
            self.dos.girar();
            let aspa = self.dos.aspa;
            if let Some(f) = &mut self.p().fondo {
                let aspas = f.opciones.iter_mut().skip(dos::VENTILADOR);
                for (k, o) in aspas.take(dos::ASPAS).enumerate() {
                    o.oculta = k != aspa;
                }
            }
        }
        if self.nombre() == "m_war" {
            // La pregunta de partida nueva: el cartel (3) y la casilla marcada, «no» (4) o «sí» (5).
            let (pregunta, si) = (self.guerra_pregunta, self.guerra_si);
            if let Some(f) = &mut self.p().fondo {
                for (k, ver) in [(3, pregunta), (4, pregunta && !si), (5, pregunta && si)] {
                    if let Some(o) = f.opciones.get_mut(k) {
                        o.oculta = !ver;
                    }
                }
            }
        }
        if self.nombre() == "m_title" {
            let c = self.cursor();
            let v = self.variante;
            // Con el cursor en las dos primeras, el segundo juego de luz de las poses (title_menu.c:368-372).
            for a in &mut self.p().actores {
                a.pista.luz_alterna = c < 2;
            }
            if let Some(f) = &mut self.p().fondo {
                let mut ver = |k: usize, si: bool| {
                    if let Some(o) = f.opciones.get_mut(k) {
                        o.oculta = !si;
                    }
                };
                ver(3, c != 6);
                ver(4, c == 6);
                if v == 1 {
                    ver(6, c == 2);
                } else {
                    ver(5, c != 5);
                    ver(6, c == 5);
                }
            }
        }
    }

    /// Los números de las evaluaciones, con las cifras del elemento `*_dummy_numbers` (cada cifra,
    /// tan ancha como su textura).
    fn numeros_a(&mut self, l: &mut Lista) {
        if self.numeros.is_empty() {
            return;
        }
        let i = self.actual;
        let p = &mut self.menus.pantallas[i];
        let Some(k) = p
            .elementos
            .iter()
            .position(|e| e.nombre.ends_with("_dummy_numbers"))
        else {
            return;
        };
        for (texto, [x0, y]) in &self.numeros {
            let mut x = *x0;
            for c in texto.bytes() {
                let d = usize::from(c - b'0');
                let Some(img) = p.elementos[k].opciones.get_mut(d) else {
                    continue;
                };
                let w = self
                    .tamanos
                    .get(&img.nombre.to_ascii_lowercase())
                    .map_or(8, |t| t[0]);
                let (ox, oy, od) = (img.x, img.y, img.profundidad);
                img.x = x;
                img.y = *y;
                img.profundidad = 0x3FC;
                l.fija(img);
                img.x = ox;
                img.y = oy;
                img.profundidad = od;
                x += w;
            }
        }
    }

    // ---- leer el mando ------------------------------------------------------------------------

    fn izq_der(&mut self) -> u8 {
        use Boton::*;
        if self.mando.hacia(Izquierda) {
            self.sonido(SFX_MOVER);
            ANTERIOR
        } else if self.mando.hacia(Derecha) {
            self.sonido(SFX_MOVER);
            SIGUIENTE
        } else {
            0
        }
    }

    fn cuatro(&mut self) -> u8 {
        use Boton::*;
        if self.mando.hacia(Izquierda) || self.mando.hacia(Arriba) {
            self.sonido(SFX_MOVER);
            ANTERIOR
        } else if self.mando.hacia(Derecha) || self.mando.hacia(Abajo) {
            self.sonido(SFX_MOVER);
            SIGUIENTE
        } else {
            0
        }
    }

    fn aceptar(&mut self) -> bool {
        self.mando.alguno(Boton::Start, Boton::Cruz)
    }

    fn leer(&mut self) -> u8 {
        use Boton::*;
        let c = self.cursor();
        match self.nombre().to_owned().as_str() {
            "m_title" => {
                if self.titulo_voz.is_some() {
                    return 0;
                }
                if self.titulo_espera <= 0 {
                    self.titulo_agotado = true;
                    return ESPECIAL;
                }
                self.titulo_espera -= 1;
                if let Some(m) = self.mando.acepta(ACEPTA_UNO_A_UNO) {
                    self.titulo_espera = ESPERA_TITULO;
                    // El mando 2, solo desde la tercera opción (title_menu.c:417-428).
                    if m == 0 || c >= 2 {
                        return SALIR;
                    }
                    self.sonido(control::SFX_NO);
                    return 0;
                }
                let o = self.izq_der();
                if o != 0 {
                    self.titulo_espera = ESPERA_TITULO;
                }
                o
            }
            "m_war" => {
                if self.guerra_pregunta {
                    if self.mando.pulsado(Triangulo) {
                        self.sonido(SFX_ATRAS);
                        return ESPECIAL2;
                    }
                    if self.mando.hacia(Izquierda) || self.mando.hacia(Derecha) {
                        self.sonido(SFX_MOVER);
                        return ESPECIAL3;
                    }
                    if self.mando.acepta(ACEPTA_UNO_A_UNO).is_some() {
                        if self.guerra_si {
                            self.sonido(SFX_ACEPTAR);
                            return ESPECIAL4;
                        }
                        self.sonido(SFX_ATRAS);
                        return ESPECIAL2;
                    }
                    return 0;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return VOLVER;
                }
                if let Some(m) = self.mando.acepta(ACEPTA_UNO_A_UNO) {
                    if c == 4 {
                        // La partida nueva, solo con el mando 1 (war_menu.c:251-262).
                        if m != 0 {
                            self.sonido(control::SFX_NO);
                            return 0;
                        }
                        if self.sin_guardar {
                            self.sonido(0x20);
                            self.guerra_pregunta = true;
                            return ESPECIAL;
                        }
                        self.sonido(SFX_ACEPTAR);
                    } else {
                        self.sonido([0x22, 0x21, 0x1F, 0x20][c.min(3)]);
                    }
                    return SALIR;
                }
                self.izq_der()
            }
            "m_mission" => {
                if let Some(m) = self.mando.acepta(ACEPTA_MISION) {
                    // Lanzar el nivel, solo con el mando 1 (mission_menu.c:449-454).
                    if !self.mision_lista && m != 0 {
                        self.sonido(control::SFX_NO);
                        return 0;
                    }
                    self.sonido(SFX_ACEPTAR);
                    if self.mision_lista {
                        self.mision_lista = false;
                        return VOLVER;
                    }
                    return DERECHA;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    if self.mision_lista {
                        return SALIR;
                    }
                    self.mision_lista = true;
                    return IZQUIERDA;
                }
                self.cuatro()
            }
            "m_brief" => {
                if self.mando.pulsado(Triangulo) {
                    if c > 0 {
                        self.sonido(SFX_MOVER);
                        return DERECHA;
                    }
                    self.sonido(SFX_ATRAS);
                    return IZQUIERDA;
                }
                if self.mando.pulsado(Start) {
                    self.sonido(SFX_ACEPTAR);
                    return SALIR;
                }
                if self.mando.pulsado(Cruz) {
                    self.sonido(SFX_MOVER);
                    return ANTERIOR;
                }
                if self.mando.hacia(Izquierda) {
                    return DERECHA;
                }
                if self.mando.hacia(Derecha) {
                    return SIGUIENTE;
                }
                0
            }
            "m_pmeval" | "m_eval" | "m_medals" => {
                if self.aceptar() {
                    self.sonido(SFX_ACEPTAR);
                    return SALIR;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return SALIR;
                }
                if self.nombre() == "m_medals" {
                    self.izq_der()
                } else {
                    0
                }
            }
            "m_postmis" => {
                let fila = c == 4 || c == 5;
                let op = self.menus.pantallas[self.actual].elementos[c].opcion;
                if self.aceptar() {
                    self.sonido(SFX_ACEPTAR);
                    return match c {
                        0 => SALIR,
                        1 => ESPECIAL3,
                        2 => DERECHA,
                        3 if self.sin_guardar => VOLVER,
                        3 => 9,
                        4 if op == 0 => ESPECIAL3,
                        5 if op == 0 => 9,
                        _ => {
                            self.salidas.pop();
                            self.sonido(SFX_ATRAS);
                            8
                        }
                    };
                }
                // El triángulo se lee siempre (y se gasta), pero solo sirve en las preguntas.
                if self.mando.pulsado(Triangulo) && fila {
                    self.sonido(SFX_ATRAS);
                    return 8;
                }
                match self.cuatro() {
                    ANTERIOR if fila => 11,
                    SIGUIENTE if fila => ESPECIAL,
                    o => o,
                }
            }
            "m_audio" => {
                if self.aceptar() {
                    self.sonido(if c >= 2 { 0xB } else { 0xE });
                    return DERECHA;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return SALIR;
                }
                self.izq_der()
            }
            "m_commend" => {
                if self.aceptar() {
                    self.sonido(if c == 0 { SFX_ACEPTAR } else { 0x1F });
                    return SALIR;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return VOLVER;
                }
                self.izq_der()
            }
            "m_secret" => {
                // `SecretMenu_OnInput`: aceptar cambia la fila; arriba e izquierda, la anterior; abajo y derecha, la
                // siguiente (suenan si la fila en curso está abierta).
                if self.aceptar() {
                    return DERECHA;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return SALIR;
                }
                let abierta = !self.p().elementos.get(c).is_none_or(|e| e.deshabilitado);
                let orden = if self.mando.hacia(Arriba) || self.mando.hacia(Izquierda) {
                    ANTERIOR
                } else if self.mando.hacia(Abajo) || self.mando.hacia(Derecha) {
                    SIGUIENTE
                } else {
                    return 0;
                };
                if abierta {
                    self.sonido(SFX_MOVER);
                }
                orden
            }
            "m_enigma" => {
                // `EnigmaMenu_OnInput` (enigma_menu.c:433): pulsar suena según la tecla (borrar 0x11, enviar nada,
                // una letra 0xF); las flechas, `SFX_MOVE`.
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return SALIR;
                }
                if self.mando.alguno(Cruz, Start) {
                    let k = self.enigma_tecla();
                    if k == enigma::TECLA_BORRAR {
                        self.sonido(0x11);
                    } else if k != enigma::TECLA_ENVIAR {
                        self.sonido(0xF);
                    }
                    return PULSAR;
                }
                let orden = if self.mando.hacia(Arriba) {
                    ARRIBA
                } else if self.mando.hacia(Abajo) {
                    ABAJO
                } else if self.mando.hacia(Izquierda) {
                    IZQUIERDA
                } else if self.mando.hacia(Derecha) {
                    DERECHA
                } else {
                    return 0;
                };
                self.sonido(SFX_MOVER);
                orden
            }
            "m_play" => self.jugar_leer(),
            "m_uniform" => self.uniforme_leer(),
            "m_multopt" => self.opciones_dos_leer(),
            "m_ctrl" => self.ctrl_leer(),
            "m_config" => self.esquema_leer(),
            "m_calib" => self.calib_leer(),
            "m_pname" => {
                // `PNameMenu_OnInput` (pname_menu.c:237): la X pulsa la tecla y suena según cuál (borrar 0x11,
                // aceptar 0x18, una letra 0xF); el triángulo sale sin nombre con `SFX_ACCEPT`; las flechas,
                // `SFX_MOVE`. START no hace nada.
                if self.mando.pulsado(Cruz) {
                    let id = match self.enigma_tecla() {
                        nombre::TECLA_BORRAR => nombre::SFX_BORRAR,
                        nombre::TECLA_ACEPTAR => nombre::SFX_ACEPTAR_NOMBRE,
                        _ => nombre::SFX_LETRA,
                    };
                    self.sonido(id);
                    return PULSAR;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ACEPTAR);
                    return NOMBRE_SALIR;
                }
                let orden = if self.mando.hacia(Arriba) {
                    ARRIBA
                } else if self.mando.hacia(Abajo) {
                    ABAJO
                } else if self.mando.hacia(Izquierda) {
                    IZQUIERDA
                } else if self.mando.hacia(Derecha) {
                    DERECHA
                } else {
                    return 0;
                };
                self.sonido(SFX_MOVER);
                orden
            }
            "m_dwiemp" => {
                // `DwiEmpMenu_OnInput` (dwi_emp_menu.c:160).
                if self.mando.alguno(Start, Cruz) {
                    self.sonido(SFX_ACEPTAR);
                    return SALIR;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return ANTERIOR;
                }
                0
            }
            "m_gallery" => self.galeria_leer(),
            "m_slide" => {
                // `SlideMenu_OnInput` (slide_menu.c:127-145): aceptar pasa a la siguiente; triángulo vuelve.
                if self.mando.alguno(Start, Cruz) {
                    self.sonido(SFX_ACEPTAR);
                    return SALIR;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return ANTERIOR;
                }
                0
            }
            "m_save" | "m_load" => {
                if self.aceptar() {
                    return ESPECIAL;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return VOLVER;
                }
                0
            }
            _ => {
                // `OptionMenu_OnInput`.
                if self.aceptar() {
                    return SALIR;
                }
                if self.mando.pulsado(Triangulo) {
                    self.sonido(SFX_ATRAS);
                    return VOLVER;
                }
                self.izq_der()
            }
        }
    }

    // ---- atender la orden ---------------------------------------------------------------------

    fn atender(&mut self, orden: u8) {
        let nombre = self.nombre().to_owned();
        if nombre == "m_title" {
            // Tras la voz de la opción 3, el fundido de salida empieza cuando calla o con la cuenta
            // en 0x29 (en la 42.ª vuelta).
            if let Some(n) = self.titulo_voz {
                if !self.voz_suena || n >= 0x29 {
                    self.titulo_voz = None;
                    self.fundir_salida();
                } else {
                    self.titulo_voz = Some(n + 1);
                }
            }
            self.titulo_ambiente();
        }
        if !self.fundido.hecho {
            return;
        }
        if self.salida_hecha() {
            return self.elegir_siguiente(&nombre);
        }
        if nombre == "m_enigma" {
            return self.enigma_orden(orden);
        }
        if nombre == "m_pname" {
            return self.nombre_orden(orden);
        }
        match nombre.as_str() {
            "m_uniform" => return self.uniforme_orden(orden),
            "m_ctrl" => return self.ctrl_orden(orden),
            "m_config" => return self.esquema_orden(orden),
            "m_calib" => return self.calib_orden(orden),
            _ => {}
        }
        if nombre == "m_gallery" {
            return self.galeria_orden(orden);
        }
        if nombre == "m_slide" {
            // `SlideMenu_OnCommand` (slide_menu.c:111-118): aceptar, la diapositiva siguiente; volver, a la galería.
            match orden {
                SALIR => self.galeria.diapositiva += 1,
                ANTERIOR => self.galeria.dejando = true,
                _ => return,
            }
            return self.fundir_salida();
        }
        if nombre == "m_dwiemp" {
            // `DwiEmpMenu_OnCommand` (dwi_emp_menu.c:129): aceptar pasa la página; volver sale al título.
            match orden {
                SALIR => {
                    self.creditos.pagina += 1;
                    self.fundir_salida();
                }
                ANTERIOR => {
                    self.creditos.dejando = true;
                    self.fundir_salida();
                }
                _ => {}
            }
            return;
        }
        let c = self.cursor();
        match (nombre.as_str(), orden) {
            (_, 0) => {}
            ("m_title", ESPECIAL) => self.fundir_salida(),
            ("m_title", SALIR) => {
                let enlace = self
                    .enlace()
                    .map(|i| self.menus.pantallas[i].nombre.clone());
                match (c, enlace.as_deref()) {
                    (3, _) => {
                        let id = 0x32 + (self.rand() % 3) as u16;
                        self.salidas.push(Salida::Voz(id));
                        self.titulo_voz = Some(0);
                        return;
                    }
                    (0 | 1, _) => self.sonido(SFX_ACEPTAR),
                    (_, Some("m_option")) => self.sonido(10),
                    (_, Some("m_gallery")) => self.sonido(0x19),
                    (_, Some("m_war")) => self.sonido(0x1E),
                    (_, Some("m_play")) => self.sonido(0x28),
                    _ => self.sonido(SFX_ACEPTAR),
                }
                self.fundir_salida();
            }
            // La pregunta se abre y se cierra con el «no» marcado (`g_WarPrompt = 4`).
            ("m_war", ESPECIAL2) => {
                self.guerra_pregunta = false;
                self.guerra_si = false;
            }
            ("m_war", ESPECIAL3) => self.guerra_si = !self.guerra_si,
            ("m_war", ESPECIAL4) => {
                self.guerra_pregunta = false;
                self.guerra_si = false;
                self.fundir_salida();
            }
            ("m_war", ESPECIAL) => self.guerra_si = false,
            ("m_mission", VOLVER) => {
                let m = self.menus.pantallas[self.actual].elementos[0].opcion;
                self.mision_refrescar(Some(m + 1));
            }
            ("m_mission", IZQUIERDA) => self.mision_refrescar(None),
            ("m_mission", DERECHA) => {
                let p = &self.menus.pantallas[self.actual];
                self.mision_eleccion = p.elementos[0].opcion;
                self.mision_nivel = p.elementos[1].opcion;
                self.dejando = true;
                self.fundir_salida();
            }
            ("m_mission", ANTERIOR) => {
                let p = self.p();
                let c = p.cursor;
                dibujo::izquierda(&mut p.elementos[c]);
            }
            ("m_mission", SIGUIENTE) => {
                let p = self.p();
                let c = p.cursor;
                dibujo::derecha(&mut p.elementos[c]);
            }
            ("m_commend", ANTERIOR) => {
                dibujo::anterior(self.p());
                self.commend_pagina();
            }
            ("m_commend", SIGUIENTE) => {
                dibujo::siguiente(self.p());
                self.commend_pagina();
            }
            ("m_brief", IZQUIERDA) => self.fundir_salida(),
            ("m_brief", ANTERIOR) => {
                if c + 1 >= 3 {
                    self.dejando = true;
                    self.fundir_salida();
                } else {
                    self.p().cursor += 1;
                }
            }
            ("m_brief", SALIR) => {
                self.dejando = true;
                self.fundir_salida();
            }
            ("m_brief", SIGUIENTE) => {
                if c + 1 < 3 {
                    self.sonido(SFX_MOVER);
                    self.p().cursor += 1;
                }
            }
            ("m_brief", DERECHA) => {
                if c > 0 {
                    self.sonido(SFX_MOVER);
                    self.p().cursor -= 1;
                }
            }
            ("m_postmis", SALIR | DERECHA | ESPECIAL3 | 9) => {
                self.postmis_orden = orden;
                self.fundir_salida();
            }
            ("m_postmis", VOLVER) => self.postmis_preparar(true),
            ("m_postmis", 8) => self.postmis_preparar(false),
            ("m_postmis", 11 | ESPECIAL) => {
                let p = self.p();
                let c = p.cursor;
                if orden == 11 {
                    dibujo::izquierda(&mut p.elementos[c]);
                } else {
                    dibujo::derecha(&mut p.elementos[c]);
                }
            }
            ("m_audio", DERECHA) => self.audio_cambiar(c),
            ("m_multopt", DERECHA) => self.opciones_dos_cambiar(c),
            ("m_secret", DERECHA) => self.secreto_cambiar(c),
            ("m_option", SALIR) => {
                self.sonido(match c {
                    0 => 0x15,
                    1 => 0x1F,
                    _ => 0x14,
                });
                self.fundir_salida();
            }
            ("m_save", ESPECIAL) => {
                if self.guardar_desde_mision {
                    self.apuntar(true);
                }
                // Lo demás, según cómo vaya (`Save_Step`, [`Shell::guardado`]).
                self.salidas.push(Salida::Guardar);
            }
            ("m_load", ESPECIAL) => self.salidas.push(Salida::Cargar),
            (_, SALIR) => self.fundir_salida(),
            (_, VOLVER) => {
                self.dejando = true;
                self.fundir_salida();
            }
            (_, ANTERIOR) => dibujo::anterior(self.p()),
            (_, SIGUIENTE) => dibujo::siguiente(self.p()),
            _ => {}
        }
    }

    /// Acabó el fundido de salida: la pantalla siguiente.
    fn elegir_siguiente(&mut self, nombre: &str) {
        let c = self.cursor();
        match nombre {
            "m_title" => {
                // Acabado el fundido, el fondo calla y cada actor salta a su clave siguiente
                // (`ActorTrack_NextKey`, title_menu.c:225-227).
                self.salidas.push(Salida::FondoTitulo(false));
                for a in &mut self.p().actores {
                    a.pista.siguiente(a.modelo.as_mut());
                }
                if self.titulo_agotado {
                    return self.a_nombre("m_movie_demo");
                }
                if c == 3 {
                    if self.progreso.mision == 6 {
                        self.progreso.mision = 7;
                    }
                    self.video_de_titulo = true;
                    let m = self.progreso.mision;
                    return self.a_nombre(&format!("m_movie_b{}", m + 1));
                }
                if c < 2 {
                    if self.progreso.mision == 6 {
                        self.progreso.mision = 7;
                    }
                    let m = self.progreso.mision;
                    let n = self.progreso.nivel_de[m];
                    self.a_informe(m, n);
                    self.lanzar();
                    return;
                }
                let e = self.enlace();
                self.a(e)
            }
            "m_war" => {
                if self.dejando {
                    return self.a_nombre("m_title");
                }
                if c == 4 {
                    self.nueva_partida();
                    self.lanzar();
                    let m = self.progreso.mision;
                    return self.a_informe(m, 0);
                }
                // `WarMenu_OnCommand` (war_menu.c:132): guardar sin nombre pide antes el nombre.
                if c == 3 && !self.con_nombre {
                    return self.a_nombre("m_pname");
                }
                let e = self.enlace();
                self.a(e)
            }
            "m_mission" => {
                if !self.dejando {
                    let e = self.enlace();
                    return self.a(e);
                }
                let pick = self.mision_eleccion;
                let mi = if pick == 6 { 7 } else { pick };
                self.progreso.mision = mi;
                self.progreso.nivel_de[mi] = self.mision_nivel;
                self.a_informe(pick, self.mision_nivel);
                self.lanzar();
            }
            "m_brief" => {
                if !self.dejando
                    && let Some(e) = self.enlace()
                {
                    return self.a(Some(e));
                }
                // `g_ShellDone`: al nivel.
                let l = self.lanzado;
                self.salidas.push(Salida::Jugar(l));
                self.entrar = true;
                self.negro = true;
            }
            "m_pmeval" => {
                match self.video_vuelta {
                    0 => {
                        let e = self.enlace();
                        self.a(e)
                    }
                    2 => self.a_nombre("m_movie_mov_medal"),
                    _ => self.a_nombre("m_movie_moh_medal"),
                }
                self.video_de_galeria = false;
            }
            "m_postmis" => {
                let completo = self.resultado.as_ref().is_some_and(|r| r.completo);
                match self.postmis_orden {
                    DERECHA => {
                        if completo {
                            self.apuntar(false);
                        }
                        let l = self.lanzado;
                        self.progreso.mision = l.mision;
                        self.progreso.nivel_de[l.mision] = l.nivel;
                        self.a_informe(l.mision, l.nivel);
                        self.lanzar();
                    }
                    ESPECIAL3 => {
                        if !self.guardado {
                            self.apuntar(true);
                        }
                        self.lanzar();
                        self.a_nombre("m_brief");
                    }
                    9 => {
                        if !self.guardado && completo {
                            self.apuntar(true);
                        }
                        self.a_nombre("m_title");
                    }
                    _ => {
                        // `PostMisMenu_OnCommand`, `CMD_LEAVE` (post_mis_menu.c:236-242): sin nombre, antes a
                        // pedirlo.
                        self.guardar_desde_mision = true;
                        if !self.con_nombre {
                            return self.a_nombre("m_pname");
                        }
                        let e = self.menus.buscar("m_save");
                        self.a(e);
                    }
                }
            }
            "m_save" => {
                if self.guardar_desde_mision {
                    self.guardar_desde_mision = false;
                    self.a_nombre("m_postmis")
                } else {
                    self.a_nombre("m_war")
                }
            }
            "m_load" => {
                if std::mem::take(&mut self.cargada) {
                    self.a_nombre("m_title")
                } else {
                    self.a_nombre("m_war")
                }
            }
            "m_commend" => {
                if self.dejando {
                    return self.a_nombre("m_war");
                }
                let e = self.enlace();
                self.a(e)
            }
            // `EnigmaMenu_OnCommand` (enigma_menu.c:126): con una contraseña de los extras, a los créditos; si no,
            // al enlace del teclado (opciones).
            "m_enigma" => {
                if self.enigma.bonus {
                    return self.a_nombre("m_dwiemp");
                }
                let e = self.enlace();
                self.a(e)
            }
            // `PNameMenu_OnCommand` (pname_menu.c:106-118): salido con el triángulo, al fin de misión (y ya no se
            // guarda desde él) o a la sala de guerra; aceptado el nombre, al enlace del teclado (guardar).
            "m_pname" => {
                if self.jugador.dejando {
                    if self.guardar_desde_mision {
                        self.a_nombre("m_postmis");
                        self.guardar_desde_mision = false;
                        return;
                    }
                    return self.a_nombre("m_war");
                }
                let e = self.enlace();
                self.a(e)
            }
            // `PlayMenu_OnCommand` (play_menu.c:86-94): la primera fila sale de la shell a la partida.
            "m_play" if c == dos::FILA_EMPEZAR => self.lanzar_dos(),
            "m_gallery" => self.galeria_siguiente(),
            // `SlideMenu_OnCommand` (slide_menu.c:100-109): saliendo o pasada la décima, a la galería y a la
            // primera; si no, al enlace del elemento (la misma pantalla, con la diapositiva siguiente).
            "m_slide" => {
                if self.galeria.dejando || self.galeria.diapositiva > galeria::DIAPOSITIVAS {
                    self.a_nombre("m_gallery");
                    self.galeria.diapositiva = 1;
                    return;
                }
                let e = self.enlace();
                self.a(e)
            }
            "m_dwiemp" => {
                if self.creditos.al_titulo() {
                    return self.a_nombre("m_title");
                }
                let e = self.enlace();
                self.a(e)
            }
            _ => {
                if self.dejando {
                    let destino = match nombre {
                        "m_audio" | "m_medals" | "m_eval" => None,
                        _ => Some("m_title"),
                    };
                    if let Some(d) = destino {
                        return self.a_nombre(d);
                    }
                }
                let e = self.enlace();
                self.a(e)
            }
        }
    }

    /// `Opts_NewGame`: deja las opciones de sonido.
    fn nueva_partida(&mut self) {
        let o = &self.progreso;
        let (a, b, c, d) = (
            o.volumen_musica,
            o.volumen_efectos,
            o.sonido_mono,
            o.solo_ambiente,
        );
        // `sprintf(g_GameOpts.name, "noname")` (shell_main.c:809) deja lo que sigue al 0 del nombre de antes.
        let mut nombre = o.nombre;
        // Tampoco toca las opciones del mando (`Opts_NewGame`, shell_main.c:804-871).
        let (mandos, jugador_mando) = (o.mandos, o.jugador_mando);
        self.progreso = Progreso {
            volumen_musica: a,
            volumen_efectos: b,
            sonido_mono: c,
            solo_ambiente: d,
            mandos,
            jugador_mando,
            ..Progreso::default()
        };
        std::mem::swap(&mut self.progreso.nombre, &mut nombre);
        self.progreso.poner_nombre(super::progreso::SIN_NOMBRE);
        self.dos.partida.nueva_partida();
        self.razon = Razon::Titulo;
        self.sin_guardar = false;
        // `g_PlayerNamed = 0` (shell_main.c:869).
        self.con_nombre = false;
    }

    // ---- título -------------------------------------------------------------------------------

    fn titulo_ambiente(&mut self) {
        if !self.fundido.hecho || self.fundido.sentido == Sentido::Salida {
            return;
        }
        if self.ambiente[0] <= 0 {
            let id = (self.rand() % 2 + 1) as u16;
            self.sonido(id);
            self.ambiente[0] = (self.rand() % 300 + 150) as i32;
        } else if self.ambiente[1] <= 0 {
            let id = if self.rand() % 2 == 0 { 8 } else { 9 };
            let tono = self.rand() % 0xC000 + 0xC000;
            self.salidas.push(Salida::Sonido { id, tono });
            self.ambiente[1] = (self.rand() % 300 + 150) as i32;
        } else if self.ambiente[2] <= 0 {
            self.sonido(0);
            self.ambiente[2] = (self.rand() % 300 + 150) as i32;
        }
        for a in &mut self.ambiente {
            *a -= 1;
        }
    }

    // ---- misiones -----------------------------------------------------------------------------

    /// Si el nivel `k` (desde 1) de la misión del menú `m` (desde 1) está abierto, y sus estrellas.
    fn estado_nivel(&self, m: usize, k: usize) -> (bool, usize) {
        let mi = if m == 7 { 7 } else { m - 1 };
        let ab = self.progreso.abierto(mi, k - 1);
        let nota = self.progreso.nota(mi, k - 1);
        (ab, (nota + 1).max(0) as usize)
    }

    /// `Mission_Refresh`: la lista de misiones (`None`) o los niveles de una.
    fn mision_refrescar(&mut self, mision: Option<usize>) {
        let abiertas: Vec<bool> = (1..=7).map(|m| self.estado_nivel(m, 1).0).collect();
        let medallas = self.progreso.medallas;
        let niveles: Vec<(bool, usize)> = match mision {
            Some(m) => (1..=4).map(|k| self.estado_nivel(m, k)).collect(),
            None => Vec::new(),
        };
        let p = self.p();
        // `Mission_HideAll`.
        for e in p.elementos.iter_mut().take(5) {
            for o in &mut e.opciones {
                o.oculta = true;
                o.deshabilitada = true;
            }
        }
        p.elementos[1].oculto = true;
        p.elementos[1].deshabilitado = true;
        if let Some(f) = &mut p.fondo {
            for o in f.opciones.iter_mut().skip(3) {
                o.oculta = true;
            }
        }
        let medalla_bit = |i: usize| 1u32 << if i == 6 { 7 } else { i };
        match mision {
            None => {
                for (i, &ab) in abiertas.iter().enumerate() {
                    for k in [2 * i, 2 * i + 1] {
                        if let Some(o) = p.elementos[4].opciones.get_mut(k) {
                            o.oculta = !ab;
                        }
                    }
                    if let Some(o) = p.elementos[0].opciones.get_mut(i) {
                        o.oculta = !ab;
                        o.deshabilitada = !ab;
                    }
                    if let Some(f) = &mut p.fondo
                        && let Some(o) = f.opciones.get_mut(15 + i)
                        && medallas & medalla_bit(i) != 0
                        && ab
                    {
                        o.oculta = false;
                        [o.x, o.y] = POS_MEDALLAS[i];
                    }
                }
                p.cursor = 0;
            }
            Some(m) => {
                for k in [2 * m - 2, 2 * m - 1] {
                    if let Some(o) = p.elementos[2].opciones.get_mut(k) {
                        o.oculta = false;
                    }
                }
                let mut s = 3;
                let primero = (m - 1) * 8;
                for i in primero..primero + 8 {
                    let k = (i - primero) / 2 + 1;
                    let (ab, estrellas) = niveles[k - 1];
                    let visible = NIVELES_MENU[m - 1] >= k && ab;
                    if let Some(o) = p.elementos[3].opciones.get_mut(i) {
                        o.oculta = !visible;
                    }
                    if visible && i & 1 == 1 {
                        let [mut x, y] = POS_ESTRELLAS[m - 1][k - 1];
                        for _ in 0..estrellas {
                            if let Some(f) = &mut p.fondo
                                && let Some(o) = f.opciones.get_mut(s)
                            {
                                o.x = x;
                                o.y = y;
                                o.oculta = false;
                            }
                            s += 1;
                            x += 0x14;
                        }
                    }
                }
                let fila = &mut p.elementos[1];
                fila.oculto = false;
                fila.deshabilitado = false;
                fila.opcion = 0;
                for (i, o) in fila.opciones.iter_mut().enumerate().take(4) {
                    let ab = niveles[i].0 && i < NIVELES_MENU[m - 1];
                    o.oculta = !ab;
                    o.deshabilitada = !ab;
                }
                p.cursor = 1;
                if let Some(f) = &mut p.fondo
                    && let Some(o) = f.opciones.get_mut(m + 14)
                    && medallas & medalla_bit(m - 1) != 0
                {
                    o.oculta = false;
                    o.x = POS_MEDALLAS[m - 1][0];
                    o.y = 68;
                }
            }
        }
    }

    // ---- evaluación ---------------------------------------------------------------------------

    fn pmeval_entrar(&mut self) {
        let Some(r) = self.resultado.clone() else {
            return;
        };
        self.guardado = false;
        if r.completo {
            self.sin_guardar = true;
        }
        let e = &r.estadisticas;
        let z = super::progreso::Zonas::de(&e.zonas);
        let pct = if e.disparos != 0 {
            ((e.aciertos as f32 / e.disparos as f32 * 100.0) as i64).min(100)
        } else {
            0
        };
        let v: [i64; 15] = [
            r.cumplidos as i64,
            r.objetivos as i64,
            e.disparos.into(),
            e.aciertos.into(),
            pct,
            e.recibidos.into(),
            e.rotos.into(),
            e.bajas.into(),
            z.cabeza.into(),
            z.torso.into(),
            z.pieza8.into(),
            z.piernas_a.into(),
            z.piernas_b.into(),
            z.brazos_a.into(),
            z.brazos_b.into(),
        ];
        self.numeros = v
            .iter()
            .zip(POS_PMEVAL)
            .map(|(&n, pos)| (cifras(n), pos))
            .collect();
        let l = self.lanzado;
        // El arma favorita (la primera con más bajas).
        let mut mejor = (0usize, 0u32);
        for (i, &k) in r.bajas_arma.iter().enumerate().take(13) {
            if k > mejor.1 {
                mejor = (i, k);
            }
        }
        // La zona más tocada (la última con más golpes) y su frase.
        let grupos = [
            z.cabeza,
            z.torso,
            z.pieza8,
            z.piernas_a + z.piernas_b,
            z.brazos_a + z.brazos_b,
        ];
        let mut g = (0usize, 0u32);
        for (i, &n) in grupos.iter().enumerate() {
            if n >= g.1 {
                g = (i, n);
            }
        }
        let (base, n) = [(13, 5), (5, 4), (9, 4), (2, 3), (0, 2)][g.0];
        let frase = base + (self.rand() % n) as usize;
        self.nota = Progreso::calificar(&l, &r);
        // `PmEval_ShowComplete` no mira si se superó el nivel.
        let truco = self.progreso.truco_ganado(&l, Some(self.nota)).is_some()
            || (self.progreso.medallas_nuevas(&l, Some(self.nota)) & MEDALLA_HONOR != 0
                && self.progreso.trucos & TRUCO_INVENCIBLE == 0);
        let medallas = if r.completo {
            self.progreso.medallas_nuevas(&l, Some(self.nota))
        } else {
            0
        };
        self.video_vuelta = match (medallas & MEDALLA_DWI != 0, medallas & MEDALLA_HONOR != 0) {
            (true, true) => 3,
            (true, false) => 2,
            (false, true) => 1,
            _ => 0,
        };
        let nota = self.nota;
        let largo_pct = self.numeros[4].0.len() as i32;
        let p = self.p();
        let e = &mut p.elementos;
        if let Some(fav) = e.get_mut(2) {
            fav.oculto = mejor.1 == 0;
            fav.opcion = mejor.0;
        }
        // Nadie oculta las cifras (`m_pmeval_dummy_numbers`, `PmEvalMenu_OnEnter`, pm_eval_menu.c:68-90): son el
        // primer elemento, el elegido, y con el estilo 8 (`MenuItem_DrawStyle8`, menu_draw.c:148-166) se ve su
        // opción actual, el «0», además de hacer de letra para los números (`PmEval_BuildNumber`).
        // `PmEval_ShowMission`: solo el rótulo de la misión y el nivel (sus `w` y `h` hacen de marca).
        if let Some(mis) = e.get_mut(1) {
            let t = (l.mision as i32 + 1, l.nivel as i32 + 1);
            for o in &mut mis.opciones {
                o.oculta = (o.w, o.h) != t;
            }
            mis.opcion = mis
                .opciones
                .iter()
                .position(|o| (o.w, o.h) == t)
                .unwrap_or(0);
        }
        if let Some(gun) = e.get_mut(3) {
            gun.oculto = g.1 == 0;
            gun.opcion = frase;
        }
        if let Some(ov) = e.get_mut(4) {
            ov.opcion = nota.max(0) as usize;
        }
        if let Some(f) = &mut p.fondo {
            let mut ver = |k: usize, si: bool| {
                if let Some(o) = f.opciones.get_mut(k) {
                    o.oculta = !si;
                }
            };
            ver(4, medallas != 0);
            ver(5, truco);
            ver(6, !r.completo);
            ver(7, !r.completo);
            if let Some(o) = f.opciones.get_mut(3) {
                o.x = largo_pct * 8 + 0xA7;
            }
        }
    }

    fn eval_entrar(&mut self) {
        let o = &self.progreso;
        let z = o.zonas;
        let pct = if o.disparos != 0 {
            ((o.aciertos as f32 / o.disparos as f32 * 100.0) as i64).clamp(0, 100)
        } else {
            0
        };
        let v: [i64; 13] = [
            o.disparos.into(),
            o.aciertos.into(),
            pct,
            o.recibidos.into(),
            o.rotos.into(),
            o.bajas.into(),
            z.cabeza.into(),
            z.torso.into(),
            z.pieza8.into(),
            z.piernas_a.into(),
            z.piernas_b.into(),
            z.brazos_a.into(),
            z.brazos_b.into(),
        ];
        self.numeros = v
            .iter()
            .zip(POS_EVAL)
            .map(|(&n, pos)| (cifras(n), pos))
            .collect();
        let mut mejor = (0usize, 0u32);
        for (i, &k) in o.bajas_arma.iter().enumerate() {
            if k >= mejor.1 {
                mejor = (i, k);
            }
        }
        let grupos = [
            z.cabeza,
            z.torso,
            z.pieza8,
            z.piernas_a + z.piernas_b,
            z.brazos_a + z.brazos_b,
        ];
        let mut g = (0usize, 0u32);
        for (i, &n) in grupos.iter().enumerate() {
            if n >= g.1 {
                g = (i, n);
            }
        }
        // Sin aciertos la imagen se oculta y la foto queda por sortear (`Eval_ShowGunEval`).
        if g.1 != 0 && self.progreso.foto_nueva {
            let (base, n) = [(13, 5), (5, 4), (9, 4), (2, 3), (0, 2)][g.0];
            self.progreso.foto = (base + self.rand() % n) as u8;
            self.progreso.foto_nueva = false;
        }
        let foto = usize::from(self.progreso.foto);
        let largo = self.numeros[2].0.len() as i32;
        let p = self.p();
        // Nadie oculta las cifras (`m_eval_dummy_numbers`): son el primer elemento, el elegido, y
        // con el estilo 8 se ve su opción actual, el «0», en (16, 99).
        if let Some(fav) = p.elementos.get_mut(1) {
            fav.oculto = mejor.1 == 0;
            fav.opcion = mejor.0;
        }
        if let Some(gun) = p.elementos.get_mut(2) {
            gun.oculto = g.1 == 0;
            gun.opcion = foto;
        }
        if let Some(f) = &mut p.fondo
            && let Some(o) = f.opciones.get_mut(3)
        {
            o.x = largo * 8 + 0xA7;
        }
    }

    /// `Commend_ShowPage` y `Commend_ShowMedals`: de las 11 medallas del grupo de la página elegida
    /// (`m_commend_medals` con el cursor en el primer elemento, si no `m_commend_eval`), solo se ven
    /// las ganadas. La 0–5 usa los bits 0–5 de las medallas y la 6–10, los bits 7–11; de bronce,
    /// plata y honor (8, 9 y 10) solo la más alta.
    fn commend_pagina(&mut self) {
        let m = self.progreso.medallas;
        let p = self.p();
        let grupo = if p.cursor == 0 {
            "m_commend_medals"
        } else {
            "m_commend_eval"
        };
        let Some(g) = p.elemento(grupo) else {
            return;
        };
        let o = &mut p.elementos[g].opciones;
        for (i, img) in o.iter_mut().enumerate().take(11) {
            let bit = if i < 6 { i } else { i + 1 };
            img.oculta = m & (1 << bit) == 0;
        }
        let ocultar: &[usize] = if m & MEDALLA_HONOR != 0 {
            &[8, 9]
        } else if m & MEDALLA_PLATA != 0 {
            &[8]
        } else {
            &[]
        };
        for &k in ocultar {
            if let Some(img) = o.get_mut(k) {
                img.oculta = true;
            }
        }
    }

    // ---- fin de misión ------------------------------------------------------------------------

    /// `PostMis_Setup`: lo que se ofrece; con `pregunta`, el «¿seguro?» de volver al cuartel.
    fn postmis_preparar(&mut self, pregunta: bool) {
        let completo = self.resultado.as_ref().is_some_and(|r| r.completo);
        let ver = [
            self.sin_guardar,
            completo && !self.postmis_ultimo,
            !(completo && self.guardado),
            true,
        ];
        let p = self.p();
        if let Some(f) = &mut p.fondo {
            for (k, &v) in ver.iter().enumerate() {
                for j in [3 + k, 7 + k] {
                    if let Some(o) = f.opciones.get_mut(j) {
                        o.oculta = pregunta || !v;
                    }
                }
            }
            for j in 11..14 {
                if let Some(o) = f.opciones.get_mut(j) {
                    o.oculta = !pregunta;
                }
            }
        }
        for (k, &v) in ver.iter().enumerate() {
            if let Some(e) = p.elementos.get_mut(k) {
                e.oculto = pregunta || !v;
                e.deshabilitado = pregunta || !v;
            }
        }
        let antes = p.cursor;
        for k in [4, 5] {
            if let Some(e) = p.elementos.get_mut(k) {
                let si = pregunta && k == 5;
                e.oculto = !si;
                e.deshabilitado = !si;
                if si {
                    e.opcion = 1;
                }
            }
        }
        p.cursor = if pregunta {
            5
        } else if antes == 4 {
            1
        } else if antes == 5 {
            3
        } else {
            (0..4).find(|&k| !p.elementos[k].deshabilitado).unwrap_or(3)
        };
    }

    // ---- sonido -------------------------------------------------------------------------------

    /// `Secret_ShowUnlocked` (secret_menu.c:72): solo se ven los trucos conseguidos (la fila k es el bit `1 << k` de
    /// [`Progreso::trucos`]), cada uno con su casilla según los encendidos ([`Progreso::trucos_activos`]); el cursor,
    /// en el primero que se puede elegir.
    fn secreto_entrar(&mut self) {
        let (ganados, activos) = (self.progreso.trucos, self.progreso.trucos_activos);
        let p = self.p();
        for (k, e) in p.elementos.iter_mut().enumerate() {
            let bit = 1u32.checked_shl(k as u32).unwrap_or(0);
            let ganado = ganados & bit != 0;
            e.oculto = !ganado;
            e.deshabilitado = !ganado;
            if ganado {
                e.opcion = usize::from(activos & bit != 0).min(e.opciones.len().saturating_sub(1));
            }
        }
        if let Some(k) = p.elementos.iter().position(|e| !e.deshabilitado) {
            p.cursor = k;
        }
    }

    /// `SecretMenu_OnCommand` con `CMD_RIGHT` (secret_menu.c:175) y `Cheat_SetFromOption`: en una fila abierta, la otra
    /// opción, su sonido (el truco 1, de las texturas, el suyo de sí o no; los demás, el de cambiar) y el truco
    /// encendido o apagado al momento.
    fn secreto_cambiar(&mut self, c: usize) {
        let i = self.actual;
        let Some(e) = self.menus.pantallas[i].elementos.get_mut(c) else {
            return;
        };
        if e.deshabilitado {
            return;
        }
        dibujo::derecha(e);
        let si = e.opcion == 1;
        self.sonido(match (c, si) {
            (1, true) => 0x12,
            (1, false) => 0x13,
            _ => 0xD,
        });
        let bit = 1u32.checked_shl(c as u32).unwrap_or(0);
        if si {
            self.progreso.trucos_activos |= bit;
        } else {
            self.progreso.trucos_activos &= !bit;
        }
    }

    // ---- dos jugadores ------------------------------------------------------------------------

    /// En esta pantalla un único mando es del segundo jugador, que el primero tiene el teclado: las de la partida a
    /// dos y, con el jugador 2 elegido, las del mando. En el original cada mando es el de su puerto.
    pub fn mando_solo_del_segundo(&self) -> bool {
        match self.nombre() {
            "m_play" | "m_uniform" | "m_multopt" => true,
            "m_ctrl" | "m_config" | "m_calib" => self.control.jugador != 0,
            _ => false,
        }
    }

    /// Enseña o quita el aviso de que falta un mando.
    fn jugar_aviso(&mut self, ver: bool) {
        if let Some(f) = &mut self.p().fondo {
            for k in dos::AVISO {
                if let Some(o) = f.opciones.get_mut(k) {
                    o.oculta = !ver;
                }
            }
        }
    }

    /// `PlayMenu_OnEnter` (play_menu.c:48-67): el ventilador desde el principio y sin aviso.
    fn jugar_entrar(&mut self) {
        self.dos.aspa = 0;
        self.dos.espera = 1;
        self.jugar_aviso(false);
    }

    /// `PlayMenu_OnInput` (play_menu.c:177-226): el aviso mientras falte un mando (`g_PadType[i] == PADTYPE_NONE`), sin el que no se empieza.
    fn jugar_leer(&mut self) -> u8 {
        let falta = self.mando.tipo.contains(&tipo::NINGUNO);
        self.jugar_aviso(falta);
        if self.aceptar() {
            match self.cursor() {
                dos::FILA_PERSONAJES => self.sonido(dos::SFX_PERSONAJES),
                dos::FILA_EMPEZAR if falta => {
                    self.sonido(control::SFX_NO);
                    return 0;
                }
                _ => self.sonido(SFX_ACEPTAR),
            }
            return SALIR;
        }
        if self.mando.pulsado(Boton::Triangulo) {
            self.p().cursor = dos::FILA_VOLVER;
            self.sonido(SFX_ATRAS);
            return SALIR;
        }
        self.izq_der()
    }

    /// `UniformMenu_OnEnter` (uniform_menu.c:58): los dos jugadores encendidos, cada uno con su personaje y sin fijarlo.
    fn uniforme_entrar(&mut self) {
        let (personajes, bits) = (self.dos.partida.personajes, self.progreso.desbloqueado);
        self.dos.fijados = [None; 2];
        for (j, n) in personajes.into_iter().enumerate() {
            self.uniforme_encender(j, true);
            if let Some(e) = self.p().elementos.get_mut(j) {
                dos::abiertas(e, n, bits);
            }
        }
    }

    /// El jugador `j` elige (`lit` y el vaivén del rótulo) o ya ha fijado el suyo.
    fn uniforme_encender(&mut self, j: usize, elige: bool) {
        if let Some(e) = self.p().elementos.get_mut(j) {
            e.encendido = elige;
            if let Some(r) = &mut e.rotulo {
                r.periodo = if elige {
                    dos::PERIODO_ELIGE
                } else {
                    dos::PERIODO_FIJADO
                };
            }
        }
    }

    /// `UniformMenu_OnInput` (uniform_menu.c:215): cada uno con su mando. El triángulo suelta lo fijado o, sin nada fijado por nadie, sale;
    /// si solo lo ha fijado el otro, no hace nada y se sigue leyendo.
    fn uniforme_leer(&mut self) -> u8 {
        for j in 0..2 {
            if self.mando.pulsado_n(btn::propio(j, btn::P_TRIANGULO)) {
                if self.dos.fijados[j].is_some() {
                    return UNIFORME_SOLTAR[j];
                }
                if self.dos.fijados[1 - j].is_none() {
                    self.sonido(SFX_ATRAS);
                    return SALIR;
                }
            }
        }
        for (j, orden) in UNIFORME_FIJAR.into_iter().enumerate() {
            if self.mando.pulsado_n(btn::propio(j, btn::P_CRUZ)) {
                return orden;
            }
        }
        for j in 0..2 {
            for (cruceta, stick, orden) in [
                (btn::P_IZQUIERDA, btn::P_STICK_IZQUIERDA, UNIFORME_IZQUIERDA),
                (btn::P_DERECHA, btn::P_STICK_DERECHA, UNIFORME_DERECHA),
            ] {
                let pulsado = self
                    .mando
                    .alguno_n(btn::propio(j, cruceta), btn::propio(j, stick));
                if pulsado && self.dos.fijados[j].is_none() {
                    return orden[j];
                }
            }
        }
        0
    }

    /// `UniformMenu_OnCommand` (uniform_menu.c:122-207).
    fn uniforme_orden(&mut self, orden: u8) {
        if orden == SALIR {
            return self.fundir_salida();
        }
        for j in 0..2 {
            let libre = self.dos.fijados[j].is_none();
            let Some(e) = self.p().elementos.get_mut(j) else {
                return;
            };
            if libre && (orden == UNIFORME_IZQUIERDA[j] || orden == UNIFORME_DERECHA[j]) {
                if orden == UNIFORME_IZQUIERDA[j] {
                    dibujo::izquierda(e);
                } else {
                    dibujo::derecha(e);
                }
                self.sonido(dos::SFX_CAMBIAR);
            } else if libre && orden == UNIFORME_FIJAR[j] {
                let n = Some(e.opcion as u8);
                // El que ya ha fijado el otro, no.
                if self.dos.fijados[1 - j] == n {
                    return self.sonido(control::SFX_NO);
                }
                self.sonido(dos::SFX_FIJAR);
                self.dos.fijados[j] = n;
                self.uniforme_encender(j, false);
            } else if orden == UNIFORME_SOLTAR[j] {
                self.dos.fijados[j] = None;
                self.uniforme_encender(j, true);
                self.sonido(SFX_ATRAS);
            }
        }
        if let [Some(a), Some(b)] = self.dos.fijados {
            self.dos.partida.personajes = [a, b];
            self.fundir_salida();
        }
    }

    /// `MultOptMenu_OnEnter` (mult_opt_menu.c:74): las filas con lo elegido y solo los escenarios abiertos. Si el elegido no lo está, se
    /// marca el primero, pero `g_MultStage` no cambia hasta tocar la fila.
    fn opciones_dos_entrar(&mut self) {
        let (p, bits) = (self.dos.partida, self.progreso.escenarios);
        for (fila, n, bits) in [
            (dos::FILA_TIPO, p.limite, u32::MAX),
            (dos::FILA_ARMAS, p.armas, u32::MAX),
            (dos::FILA_ESCENARIO, p.escenario, bits),
        ] {
            if let Some(e) = self.p().elementos.get_mut(fila) {
                dos::abiertas(e, n, bits);
            }
        }
    }

    /// `MultOptMenu_OnInput` (mult_opt_menu.c:194): solo el mando 1 mueve y cambia; el 2 vuelve con el triángulo y con lo demás suena la
    /// negativa.
    fn opciones_dos_leer(&mut self) -> u8 {
        if self.mando.pulsado(Boton::Triangulo) {
            self.sonido(SFX_ATRAS);
            return SALIR;
        }
        for (cruceta, stick, orden) in [
            (btn::P_IZQUIERDA, btn::P_STICK_IZQUIERDA, ANTERIOR),
            (btn::P_DERECHA, btn::P_STICK_DERECHA, SIGUIENTE),
        ] {
            let (a, b) = (btn::propio(0, cruceta), btn::propio(0, stick));
            if self.mando.alguno_n(a, b) {
                self.sonido(SFX_MOVER);
                return orden;
            }
        }
        let (cruz, start) = (btn::propio(0, btn::P_CRUZ), btn::propio(0, btn::P_START));
        if self.mando.alguno_n(cruz, start) {
            return DERECHA;
        }
        // `Any6`, en su orden.
        let segundo = [
            btn::P_CRUZ,
            btn::P_IZQUIERDA,
            btn::P_STICK_IZQUIERDA,
            btn::P_DERECHA,
            btn::P_STICK_DERECHA,
            btn::P_START,
        ];
        if segundo
            .into_iter()
            .any(|k| self.mando.pulsado_n(btn::propio(1, k)))
        {
            self.sonido(control::SFX_NO);
        }
        0
    }

    /// `MultOptMenu_OnCommand` con `CMD_RIGHT` (mult_opt_menu.c:134-185): la opción siguiente de la fila, que queda en su variable (`pOption`), y
    /// su sonido.
    fn opciones_dos_cambiar(&mut self, c: usize) {
        let Some(e) = self.p().elementos.get_mut(c) else {
            return;
        };
        dibujo::derecha(e);
        let n = e.opcion;
        let p = &mut self.dos.partida;
        let (dato, id) = match c {
            dos::FILA_ARMAS => (&mut p.armas, dos::SFX_ARMAS),
            dos::FILA_ESCENARIO => (&mut p.escenario, dos::SFX_ESCENARIO),
            _ if n < dos::PRIMERA_VICTORIAS => (&mut p.limite, dos::SFX_TIEMPO),
            _ => (&mut p.limite, dos::SFX_VICTORIAS),
        };
        *dato = n as u8;
        self.sonido(id);
    }

    // ---- contraseñas y créditos ---------------------------------------------------------------

    /// `EnigmaMenu_OnEnter` (enigma_menu.c:71): sin letras, los avisos ocultos y sin acierto, error ni extras; y lo de
    /// `EnigmaMenu_OnLeave` (:98) de la visita anterior, las casillas sin letra.
    fn enigma_entrar(&mut self) {
        let e = &mut self.enigma;
        e.texto = [0; 11];
        e.largo = 0;
        e.ok = false;
        e.mal = false;
        e.bonus = false;
        let p = &mut self.menus.pantallas[self.actual];
        if let Some(f) = &mut p.fondo {
            for k in enigma::AVISO_OK.into_iter().chain(enigma::AVISO_MAL) {
                if let Some(o) = f.opciones.get_mut(k) {
                    o.oculta = true;
                }
            }
        }
        if let Some(i) = p.elemento(enigma::CASILLAS) {
            for o in &mut p.elementos[i].opciones {
                o.nombre = "NULL".into();
            }
        }
    }

    /// La tecla elegida (`menu->cur->option->index`).
    fn enigma_tecla(&self) -> usize {
        let p = &self.menus.pantallas[self.actual];
        p.elementos.get(p.cursor).map_or(0, |e| e.opcion)
    }

    /// Muestra u oculta las tres imágenes de un aviso del fondo.
    fn enigma_aviso(&mut self, aviso: [usize; 3], ver: bool) {
        if let Some(f) = &mut self.p().fondo {
            for k in aviso {
                if let Some(o) = f.opciones.get_mut(k) {
                    o.oculta = !ver;
                }
            }
        }
    }

    /// `EnigmaMenu_OnCommand` (enigma_menu.c:120), con el fundido hecho y de entrada.
    fn enigma_orden(&mut self, orden: u8) {
        // Acierto: el aviso cambia cada 6 fotogramas (`g_EnigmaBlinkTimer-- <= 0`, y a 5) y a los cinco cambios se
        // aplica la contraseña y se sale (:137-151); error, igual con el suyo, que acaba oculto (:152-167).
        for (ok, aviso) in [(true, enigma::AVISO_OK), (false, enigma::AVISO_MAL)] {
            if (ok && !self.enigma.ok) || (!ok && (self.enigma.ok || !self.enigma.mal)) {
                continue;
            }
            let t = self.enigma.espera;
            self.enigma.espera -= 1;
            if t <= 0 {
                self.enigma.encendido = !self.enigma.encendido;
                let ver = self.enigma.encendido;
                self.enigma_aviso(aviso, ver);
                self.enigma.parpadeos += 1;
                self.enigma.espera = 5;
            }
            if self.enigma.parpadeos >= 5 {
                if ok {
                    // `Enigma_Submit` (:297) y `Fade_StartOut`.
                    let texto = self.enigma.texto;
                    if let Some(k) =
                        self.contrasenas
                            .buscar(&texto, &self.progreso, self.enigma.armada)
                    {
                        let t = std::mem::take(&mut self.contrasenas);
                        t.ejecutar(k, &mut self.progreso, &mut self.enigma, &mut self.creditos);
                        self.contrasenas = t;
                    }
                    self.fundir_salida();
                } else {
                    self.enigma_aviso(aviso, false);
                    self.enigma.mal = false;
                }
            }
            if ok {
                return;
            }
        }
        let c = self.cursor();
        let teclas = &mut self.menus.pantallas[self.actual].elementos[c];
        // El teclado, con las vueltas de enigma_menu.c:178-223.
        mover_teclado(teclas, orden);
        match orden {
            SALIR => self.fundir_salida(),
            PULSAR => self.enigma_pulsar(),
            _ => {}
        }
    }

    /// `Enigma_PressKey` (enigma_menu.c:227): borrar, enviar o una letra.
    fn enigma_pulsar(&mut self) {
        let tecla = self.enigma_tecla();
        let i = self.actual;
        let casillas = self.menus.pantallas[i].elemento(enigma::CASILLAS);
        if tecla == enigma::TECLA_BORRAR {
            // Quita la última letra; con las diez, solo la décima (:236-249).
            let e = &mut self.enigma;
            if e.largo < 9 || e.texto[e.largo] == 0 {
                e.largo = e.largo.saturating_sub(1);
            }
            e.texto[e.largo] = 0;
            let largo = e.largo;
            if let Some(o) = casillas.and_then(|k| self.p().elementos[k].opciones.get_mut(largo)) {
                o.nombre = "NULL".into();
            }
            return;
        }
        if tecla == enigma::TECLA_ENVIAR {
            // Con una contraseña que vale, el aviso de acierto y su sonido; si no, el de error y la 0x3B desarmada
            // (:252-273).
            let vale = self
                .contrasenas
                .buscar(&self.enigma.texto, &self.progreso, self.enigma.armada)
                .is_some();
            if vale {
                self.enigma_aviso(enigma::AVISO_OK, true);
                self.sonido(0x10);
            } else {
                self.enigma_aviso(enigma::AVISO_MAL, true);
                self.sonido(0x16);
                self.enigma.armada = false;
            }
            let e = &mut self.enigma;
            e.ok = vale;
            e.mal = !vale;
            e.espera = 5;
            e.encendido = true;
            e.parpadeos = 0;
            return;
        }
        // Una letra: el código de la tecla (`v->w`) y, en su casilla, la imagen del fondo de esa letra (`h == 0x309`
        // y `w` el código); como mucho 10 (:277-293).
        let p = &mut self.menus.pantallas[i];
        let c = p.elementos[p.cursor].opciones[tecla].w;
        let largo = self.enigma.largo;
        self.enigma.texto[largo] = c as u8;
        let letra = p.fondo.as_ref().and_then(|f| {
            f.opciones
                .iter()
                .find(|o| o.h == enigma::ALTO_LETRA && o.w == c)
                .map(|o| (o.nombre.clone(), o.alt))
        });
        if let (Some((nombre, alt)), Some(k)) = (letra, casillas)
            && let Some(o) = p.elementos[k].opciones.get_mut(largo)
        {
            o.nombre = nombre;
            o.alt = alt;
        }
        self.enigma.largo = (largo + 1).min(9);
    }

    // ---- las pantallas del mando ----------------------------------------------------------------

    /// El botón `k` propio del mando del jugador de las pantallas del mando (`BTN1_*` o `BTN2_*` por `g_CurPlayer`).
    fn propio(&self, k: usize) -> usize {
        btn::propio(self.control.jugador.min(1), k)
    }

    /// `CtrlMenu_OnEnter` (ctrl_menu.c:55-62): enlaza los elementos (`Ctrl_BindItems`, y `Menu_SyncSelection` de
    /// `Screen_Enter`) y el jugador de la pantalla es el que marca el elemento 0.
    fn ctrl_entrar(&mut self) {
        self.ctrl_enlazar();
        let j = self.p().elementos.first().map_or(0, |e| e.opcion);
        self.control.jugador = usize::from(j != 0);
    }

    /// `Ctrl_BindItems` (ctrl_menu.c:138-172) y `Menu_SyncSelection` (menu_draw.c:463): las filas quedan con las
    /// opciones del jugador que marca ahora el elemento 0 (antes de ponerle el valor de `GameOpts.curPlayer`), que pasa
    /// a ser el de la pantalla, y cada elemento enlazado muestra su valor (recortado a sus opciones).
    fn ctrl_enlazar(&mut self) {
        let i = self.actual;
        let j = usize::from(
            self.menus.pantallas[i]
                .elementos
                .first()
                .is_some_and(|e| e.opcion != 0),
        );
        self.control.enlazado = j;
        self.control.jugador = j;
        let m = self.progreso.mandos[j];
        let jugador = usize::from(self.progreso.jugador_mando);
        let p = &mut self.menus.pantallas[i];
        let poner = |p: &mut Pantalla, k: Option<usize>, v: usize| {
            if let Some(e) = k.and_then(|k| p.elementos.get_mut(k)) {
                e.opcion = v.min(e.opciones.len().saturating_sub(1));
            }
        };
        poner(p, Some(0), jugador);
        let inv = p.elemento(control::CTRL_INVERTIR);
        let esq = p.elemento(control::CTRL_ESQUEMA);
        let vib = p.elemento(control::CTRL_VIBRACION);
        poner(p, inv, usize::from(m.invertir));
        poner(p, inv.map(|k| k + 1), usize::from(m.ayuda));
        poner(p, inv.map(|k| k + 2), usize::from(m.zoom));
        poner(p, inv.map(|k| k + 3), usize::from(m.rapida));
        poner(p, vib, usize::from(m.vibracion));
        poner(p, esq, usize::from(m.config));
    }

    /// Escribe en las opciones la del elemento `k` de `m_ctrl` (lo que hacen `Right` y `Left` con `pOption`).
    fn ctrl_escribir(&mut self, k: usize) {
        let p = &self.menus.pantallas[self.actual];
        let Some(e) = p.elementos.get(k) else { return };
        let v = e.opcion;
        let (inv, esq, vib) = (
            p.elemento(control::CTRL_INVERTIR),
            p.elemento(control::CTRL_ESQUEMA),
            p.elemento(control::CTRL_VIBRACION),
        );
        let m = &mut self.progreso.mandos[self.control.enlazado];
        if k == 0 {
            self.progreso.jugador_mando = v as u8;
        } else if Some(k) == esq {
            m.config = v as u8;
        } else if Some(k) == vib {
            m.vibracion = v != 0;
        } else if let Some(d) = inv.and_then(|i| k.checked_sub(i)) {
            match d {
                0 => m.invertir = v != 0,
                1 => m.ayuda = v != 0,
                2 => m.zoom = v != 0,
                3 => m.rapida = v != 0,
                _ => {}
            }
        }
    }

    /// `Ctrl_EnableItems` (ctrl_menu.c:179-243): las filas que tienen sentido con el tipo del mando del jugador. El
    /// analógico oculta la vibración; el DualShock, calibrar; el digital (o ninguno) las dos, y entonces se ve el
    /// fondo 3. La imagen de vibración puesta (4) o quitada (5), solo con el DualShock. Si el cursor quedó en una fila
    /// deshabilitada, sube.
    fn ctrl_habilitar(&mut self) {
        use tipo::*;
        let jugador = self.control.jugador.min(1);
        let (a, b) = match self.mando.tipo[jugador] {
            ANALOGICO => (true, false),
            DUALSHOCK => (false, true),
            _ => (true, true),
        };
        let vibra = self.progreso.mandos[jugador].vibracion;
        let p = &mut self.menus.pantallas[self.actual];
        if let Some(r) = p
            .elemento(control::CTRL_ESQUEMA)
            .and_then(|k| p.elementos[k].rotulo.as_mut())
        {
            r.oculta = false;
        }
        if let Some(f) = &mut p.fondo {
            let mut ver = |k: usize, si: bool| {
                if let Some(o) = f.opciones.get_mut(k) {
                    o.oculta = !si;
                }
            };
            ver(6, false);
            ver(7, false);
            ver(3, a && b);
            ver(4, !a && vibra);
            ver(5, !a && !vibra);
        }
        for (nombre, quitar) in [(control::CTRL_CALIBRAR, b), (control::CTRL_VIBRACION, a)] {
            if let Some(k) = p.elemento(nombre) {
                p.elementos[k].oculto = quitar;
                p.elementos[k].deshabilitado = quitar;
            }
        }
        if p.elementos.get(p.cursor).is_some_and(|e| e.deshabilitado) {
            dibujo::anterior(p);
        }
    }

    /// `CtrlMenu_OnInput` (ctrl_menu.c:251-357).
    fn ctrl_leer(&mut self) -> u8 {
        let c = self.cursor();
        if c == 0 {
            // Elegir jugador: la X en el mando de ese jugador (conectado) pasa a sus opciones; la del otro, no. La
            // del segundo se mira primero y, si está, la del primero queda sin gastar.
            let a = self.mando.pulsado_n(btn::propio(1, btn::P_CRUZ));
            let b = !a && self.mando.pulsado_n(btn::propio(0, btn::P_CRUZ));
            if a || b {
                let opcion = self.p().elementos.first().map_or(0, |e| e.opcion);
                if (opcion == 0 && self.mando.conectado[0] && b)
                    || (opcion == 1 && self.mando.conectado[1] && a)
                {
                    self.sonido(control::SFX_JUGADOR);
                    return SIGUIENTE;
                }
                self.sonido(control::SFX_NO);
                return 0;
            }
            if self.mando.alguno_n(btn::IZQUIERDA, btn::STICK_IZQUIERDA) {
                self.sonido(control::SFX_JUGADOR);
                return IZQUIERDA;
            }
            if self.mando.alguno_n(btn::DERECHA, btn::STICK_DERECHA) {
                self.sonido(control::SFX_JUGADOR);
                return DERECHA;
            }
            if self.mando.pulsado(Boton::Triangulo) {
                self.sonido(SFX_ATRAS);
                return SALIR;
            }
            return 0;
        }
        // El resto, con el mando del jugador de la pantalla.
        if self.mando.alguno_n(
            self.propio(btn::P_IZQUIERDA),
            self.propio(btn::P_STICK_IZQUIERDA),
        ) {
            self.sonido(SFX_MOVER);
            return ANTERIOR;
        }
        if self.mando.alguno_n(
            self.propio(btn::P_DERECHA),
            self.propio(btn::P_STICK_DERECHA),
        ) {
            self.sonido(SFX_MOVER);
            return SIGUIENTE;
        }
        if self.mando.pulsado_n(self.propio(btn::P_TRIANGULO)) {
            self.sonido(SFX_ATRAS);
            return CTRL_VOLVER;
        }
        let cruz = self.propio(btn::P_CRUZ);
        if c == 1 || c == 6 {
            if !self.mando.pulsado_n(cruz) {
                return 0;
            }
            // Calibrar, solo con el mando analógico. El esquema suena 0xD con el primer jugador y `SFX_ACCEPT`
            // con el segundo.
            let jugador = self.control.jugador.min(1);
            if c == 6 && self.mando.tipo[jugador] != tipo::ANALOGICO {
                self.sonido(SFX_ATRAS);
                return 0;
            }
            self.sonido(if c == 1 && jugador == 0 {
                control::SFX_JUGADOR
            } else {
                SFX_ACEPTAR
            });
            return SALIR;
        }
        if self.mando.pulsado_n(cruz) {
            self.sonido(control::SFX_OPCION);
            return DERECHA;
        }
        0
    }

    /// `CtrlMenu_OnCommand` (ctrl_menu.c:75-131), con el fundido hecho y de entrada.
    fn ctrl_orden(&mut self, orden: u8) {
        let c = self.cursor();
        match orden {
            SALIR => return self.fundir_salida(),
            // Al principio, con los valores del jugador otra vez.
            CTRL_VOLVER => {
                self.p().cursor = 0;
                self.ctrl_enlazar();
            }
            // Subir se salta la fila del jugador.
            ANTERIOR => {
                dibujo::anterior(self.p());
                if self.cursor() == 0 {
                    dibujo::anterior(self.p());
                }
            }
            // Bajar desde la 6 o la 7, o desde la 5 con las dos siguientes deshabilitadas, avanza dos.
            SIGUIENTE => {
                let p = self.p();
                let quitada = |k: usize| p.elementos.get(k).is_some_and(|e| e.deshabilitado);
                if c == 6 || c == 7 || (c == 5 && quitada(6) && quitada(7)) {
                    dibujo::siguiente(p);
                }
                dibujo::siguiente(self.p());
            }
            DERECHA | IZQUIERDA => {
                let p = self.p();
                if let Some(e) = p.elementos.get_mut(c) {
                    if orden == DERECHA {
                        dibujo::derecha(e);
                    } else {
                        dibujo::izquierda(e);
                    }
                }
                self.ctrl_escribir(c);
                if c == 0 {
                    self.ctrl_enlazar();
                }
            }
            _ => {}
        }
        self.ctrl_habilitar();
    }

    /// `ConfigMenu_OnEnter` (config_menu.c:49-66): el esquema del jugador de `GameOpts.curPlayer`, el que tenía para
    /// restaurarlo, y el cursor en él (`pSel`, `Menu_SyncSelection`).
    fn esquema_entrar(&mut self) {
        let j = usize::from(self.progreso.jugador_mando != 0);
        let v = self.progreso.mandos[j].config;
        self.control.esquema_de = j;
        self.control.esquema_antes = v;
        let p = self.p();
        p.cursor = usize::from(v).min(p.elementos.len().saturating_sub(1));
    }

    /// `ConfigMenu_OnInput` (config_menu.c:117-160): con el mando del jugador de la pantalla.
    fn esquema_leer(&mut self) -> u8 {
        if self
            .mando
            .alguno_n(self.propio(btn::P_START), self.propio(btn::P_CRUZ))
        {
            self.sonido(SFX_ACEPTAR);
            return SALIR;
        }
        if self.mando.pulsado_n(self.propio(btn::P_TRIANGULO)) {
            self.sonido(SFX_ATRAS);
            return ESQUEMA_DEJAR;
        }
        if self.mando.alguno_n(
            self.propio(btn::P_IZQUIERDA),
            self.propio(btn::P_STICK_IZQUIERDA),
        ) {
            self.sonido(control::SFX_ESQUEMA);
            return ANTERIOR;
        }
        if self.mando.alguno_n(
            self.propio(btn::P_DERECHA),
            self.propio(btn::P_STICK_DERECHA),
        ) {
            self.sonido(control::SFX_ESQUEMA);
            return SIGUIENTE;
        }
        0
    }

    /// `ConfigMenu_OnCommand` (config_menu.c:85-110): mover el cursor cambia el esquema (`Next` y `Prev` escriben en
    /// `pSel`); el triángulo lo deja como estaba.
    fn esquema_orden(&mut self, orden: u8) {
        let j = self.control.esquema_de;
        match orden {
            SALIR => self.fundir_salida(),
            ESQUEMA_DEJAR => {
                self.progreso.mandos[j].config = self.control.esquema_antes;
                self.fundir_salida();
            }
            ANTERIOR | SIGUIENTE => {
                if orden == ANTERIOR {
                    dibujo::anterior(self.p());
                } else {
                    dibujo::siguiente(self.p());
                }
                self.progreso.mandos[j].config = self.cursor() as u8;
            }
            _ => {}
        }
    }

    /// `CalibMenu_OnEnter` (calib_menu.c:56-67).
    fn calib_entrar(&mut self) {
        if let Some(o) = self
            .p()
            .fondo
            .as_mut()
            .and_then(|f| f.opciones.get_mut(control::FONDO_SEMI))
        {
            o.semi = true;
        }
        self.calib_aviso(3);
        self.calib_paso(0);
        self.calib_rotulos(true);
        self.control.espera_salida = 0;
        self.control.saliendo = false;
    }

    /// `Calib_ShowHint` (calib_menu.c:313-328): muestra el aviso `k` del fondo o, con 3, oculta todos.
    fn calib_aviso(&mut self, k: usize) {
        let Some(f) = self.p().fondo.as_mut() else {
            return;
        };
        if k != 3 {
            if let Some(o) = f.opciones.get_mut(k) {
                o.oculta = false;
            }
        } else {
            for o in f
                .opciones
                .iter_mut()
                .filter(|o| o.w == control::ANCHO_AVISO)
            {
                o.oculta = true;
            }
        }
    }

    /// `Calib_ShowLabels` (calib_menu.c:331-346).
    fn calib_rotulos(&mut self, ver: bool) {
        for e in &mut self.p().elementos {
            if let Some(r) = e.rotulo.as_mut().filter(|r| r.w == control::ANCHO_AVISO) {
                r.oculta = !ver;
            }
        }
    }

    /// `Calib_SetStep` (calib_menu.c:351-366): los elementos del paso y el cursor en el primero (0) o en el centro.
    fn calib_paso(&mut self, n: u8) {
        let p = self.p();
        for (e, on) in p
            .elementos
            .iter_mut()
            .zip(control::PASOS_CALIBRAR[usize::from(n)])
        {
            e.deshabilitado = on == 0;
        }
        p.cursor = if n == 0 { 0 } else { 2 };
        self.control.paso = n;
    }

    /// `Calib_ResetRange` (calib_menu.c:289-310): el bloque del jugador y el stick de ahora, a la calibración de serie.
    fn calib_reiniciar(&mut self) {
        let r = (self.control.jugador.min(1), self.control.stick.min(1));
        self.control.rango = r;
        self.progreso.mandos[r.0].calibracion[r.1] = super::progreso::CALIBRACION;
    }

    /// `CalibMenu_OnDraw` (calib_menu.c:371-390): con el cursor en una posición, la imagen del stick que se calibra.
    fn calib_dibujar(&mut self) {
        let (c, stick) = (self.cursor(), self.control.stick);
        if let Some(f) = self.p().fondo.as_mut() {
            for o in &mut f.opciones {
                if o.w == control::ANCHO_IZQUIERDO {
                    o.oculta = !(c >= 2 && stick == 0);
                } else if o.w == control::ANCHO_DERECHO {
                    o.oculta = !(c >= 2 && stick != 0);
                }
            }
        }
    }

    /// `CalibMenu_OnInput` (calib_menu.c:393-492): con el mando del jugador de la pantalla.
    fn calib_leer(&mut self) -> u8 {
        if self.control.espera > 0 || self.control.espera_salida > 0 {
            return 0;
        }
        if self
            .mando
            .alguno_n(self.propio(btn::P_START), self.propio(btn::P_CRUZ))
        {
            if self.control.paso == 0 {
                self.sonido(SFX_ACEPTAR);
            }
            return CALIB_ACEPTAR;
        }
        // El triángulo: elegiendo stick, sale; en las posiciones, las anula y vuelve a elegir, en el mismo stick.
        if self.mando.pulsado_n(self.propio(btn::P_TRIANGULO)) {
            self.sonido(SFX_ATRAS);
            if self.control.paso == 0 {
                return SALIR;
            }
            let stick = self.control.stick;
            self.calib_reiniciar();
            self.calib_aviso(3);
            self.calib_paso(0);
            if stick == 1 {
                dibujo::siguiente(self.p());
            }
            return 0;
        }
        // SELECT repite las posiciones (y se gasta también fuera de ellas).
        if self.mando.pulsado_n(self.propio(btn::P_SELECT)) && self.control.paso == 1 {
            self.sonido(SFX_ATRAS);
            return CALIB_REPETIR;
        }
        if self.control.paso != 0 {
            return 0;
        }
        if self.mando.alguno_n(
            self.propio(btn::P_IZQUIERDA),
            self.propio(btn::P_STICK_IZQUIERDA),
        ) {
            self.sonido(SFX_MOVER);
            return ANTERIOR;
        }
        if self.mando.alguno_n(
            self.propio(btn::P_DERECHA),
            self.propio(btn::P_STICK_DERECHA),
        ) {
            self.sonido(SFX_MOVER);
            return SIGUIENTE;
        }
        0
    }

    /// `CalibMenu_OnCommand` (calib_menu.c:85-253), con el fundido hecho y de entrada.
    fn calib_orden(&mut self, orden: u8) {
        // Las esperas: la de salir y la que deja ver un aviso.
        if self.control.espera_salida > 0 {
            self.control.espera_salida -= 1;
            return;
        }
        if self.control.espera > 0 {
            self.calib_rotulos(false);
            self.control.espera -= 1;
            return;
        }
        self.calib_aviso(3);
        self.calib_rotulos(true);
        // Tras la última posición se vuelve a elegir stick; con el izquierdo recién hecho, el derecho.
        if self.control.avanzar {
            self.control.avanzar = false;
            self.calib_paso(0);
            if self.control.stick == 0 {
                dibujo::siguiente(self.p());
            }
        }
        if self.control.saliendo {
            self.calib_aviso(3);
            self.calib_paso(0);
            self.calib_reiniciar();
            return self.fundir_salida();
        }
        // Si el mando deja de ser analógico, se sale.
        let jugador = self.control.jugador.min(1);
        if self.mando.tipo[jugador] != tipo::ANALOGICO {
            self.control.saliendo = true;
            self.control.espera_salida = control::ESPERA_SALIDA;
            return;
        }
        if orden == SALIR {
            return self.fundir_salida();
        }
        let c = self.cursor();
        // En las posiciones, el marcador sigue al stick y apunta su posición en la casilla de la posición actual.
        if self.control.paso == 1 {
            if orden == CALIB_REPETIR {
                self.calib_aviso(3);
                self.calib_paso(1);
                self.calib_reiniciar();
                return;
            }
            if (2..=6).contains(&c) {
                self.calib_marcador(2 * (c - 2));
            }
        }
        if orden == CALIB_ACEPTAR {
            if self.control.paso == 0 {
                self.control.stick = usize::from(c != 0);
                self.calib_paso(1);
                self.calib_reiniciar();
            } else {
                let (j, s) = self.control.rango;
                let r = self.progreso.mandos[j].calibracion[s];
                if control::en_su_sitio(c, &r) {
                    self.sonido(SFX_ACEPTAR);
                    if c == 6 {
                        self.calib_aviso(3);
                        self.calib_aviso(control::AVISO_HECHO);
                        self.control.espera = control::ESPERA_AVISO;
                        self.control.avanzar = true;
                    } else {
                        dibujo::siguiente(self.p());
                    }
                } else {
                    self.sonido(SFX_ATRAS);
                    self.calib_aviso(3);
                    self.calib_aviso(control::AVISO_MAL);
                    self.control.espera = control::ESPERA_AVISO;
                }
            }
        }
        match orden {
            ANTERIOR => dibujo::anterior(self.p()),
            SIGUIENTE => dibujo::siguiente(self.p()),
            _ => {}
        }
    }

    /// `Calib_PlaceMarker` (calib_menu.c:254-286): el marcador (la imagen 4 del fondo) donde está el stick que se
    /// calibra del mando del jugador, en el rectángulo de la tabla de la pantalla, y esa posición en la casilla `k` del
    /// bloque de calibración.
    fn calib_marcador(&mut self, k: usize) {
        let jugador = self.control.jugador.min(1);
        let s = self.mando.sticks[jugador];
        let (x, y) = if self.control.stick == 0 {
            (s[0], s[1])
        } else {
            (s[2], s[3])
        };
        let (j, st) = self.control.rango;
        let r = &mut self.progreso.mandos[j].calibracion[st];
        r[k] = x;
        r[k + 1] = y;
        let p = self.p();
        let t: Vec<i32> = p.tabla.iter().map(|&v| v as i32).collect();
        if let (Some(f), [t0, t1, t2, t3, ..]) = (p.fondo.as_mut(), t.as_slice()) {
            if let Some(o) = f.opciones.get_mut(control::FONDO_MARCADOR) {
                o.oculta = false;
                o.x = control::marcador(x, *t0, *t2);
                o.y = control::marcador(y, *t1, *t3);
            }
        }
    }

    /// `PNameMenu_OnEnter` (pname_menu.c:52): sin letras ni salida; y lo de `PNameMenu_OnLeave` (:71) de la visita
    /// anterior, las casillas sin letra.
    fn nombre_entrar(&mut self) {
        self.jugador.entrar();
        let p = &mut self.menus.pantallas[self.actual];
        if let Some(i) = p.elemento(nombre::CASILLAS) {
            for o in &mut p.elementos[i].opciones {
                o.nombre = "NULL".into();
            }
        }
    }

    /// `PNameMenu_OnCommand` (pname_menu.c:98), con el fundido hecho y de entrada: el triángulo sale sin nombre
    /// (`g_PNameLeaving = 1` y fundido), las flechas mueven por el teclado y la X pulsa la tecla.
    fn nombre_orden(&mut self, orden: u8) {
        if orden == NOMBRE_SALIR {
            self.jugador.dejando = true;
            return self.fundir_salida();
        }
        let c = self.cursor();
        let teclas = &mut self.menus.pantallas[self.actual].elementos[c];
        // El teclado, con las vueltas de pname_menu.c:125-174.
        mover_teclado(teclas, orden);
        if orden == PULSAR {
            self.nombre_pulsar();
        }
    }

    /// `PName_PressKey` (pname_menu.c:179): borrar, aceptar o una letra.
    fn nombre_pulsar(&mut self) {
        let tecla = self.enigma_tecla();
        let i = self.actual;
        let casillas = self.menus.pantallas[i].elemento(nombre::CASILLAS);
        let casilla = match tecla {
            nombre::TECLA_BORRAR => self.jugador.borrar(),
            nombre::TECLA_ACEPTAR => {
                // Con al menos una letra: `g_PlayerNamed = 1`, `strcpy(g_GameOpts.name, g_PNameText)` y fundido.
                if self.jugador.aceptar(&mut self.progreso) {
                    self.con_nombre = true;
                    self.fundir_salida();
                }
                return;
            }
            _ => {
                // Una letra: el código de la tecla (`cur->w`) y, en su casilla, la imagen del fondo de esa letra
                // (`h == 0x309` y `w` el código), si la hay (:213-224).
                let p = &self.menus.pantallas[i];
                let c = p.elementos[p.cursor].opciones[tecla].w;
                let letra = p.fondo.as_ref().and_then(|f| {
                    f.opciones
                        .iter()
                        .find(|o| o.h == nombre::ALTO_LETRA && o.w == c)
                        .map(|o| (o.nombre.clone(), o.alt))
                });
                let k = self.jugador.letra(c);
                if let (Some((n, alt)), Some(e)) = (letra, casillas)
                    && let Some(o) = self.menus.pantallas[i].elementos[e].opciones.get_mut(k)
                {
                    o.nombre = n;
                    o.alt = alt;
                }
                return;
            }
        };
        // Borrar: la casilla de `g_PNameLen` queda sin letra.
        if let Some(o) = casillas.and_then(|e| self.p().elementos[e].opciones.get_mut(casilla)) {
            o.nombre = "NULL".into();
        }
    }

    /// `DwiEmpMenu_OnEnter` (dwi_emp_menu.c:61): el `.rsc` de la página (`s_DwiEmpEnter_Fmt3`,
    /// `data\scr3\%s\%d\%d.rsc`) y los nombres de las tres imágenes del fondo (`l`, `s` y `r` en las opciones 0, 1 y 2).
    fn creditos_entrar(&mut self) {
        let (pre, a, b) = self.creditos.pagina_actual();
        self.creditos.dejando = false;
        self.salidas.push(Salida::Recursos(vec![format!(
            r"DATA\SCR3\{}\{a}\{b}.RSC",
            pre.to_ascii_uppercase()
        )]));
        if let Some(f) = &mut self.p().fondo {
            for (k, s) in [(0, "l"), (2, "r"), (1, "s")] {
                if let Some(o) = f.opciones.get_mut(k) {
                    o.nombre = format!(r"{pre}\{a}\{b}\{s}.tim");
                }
            }
        }
    }

    /// `GalleryMenu_OnEnter` (gallery_menu.c:73-104): sus recursos (`s_GalleryRsc`, «data\scr1\mgal.rsc»), el
    /// cursor en las misiones (`s_GalleryEnter_Item`) y, con la serie cerrada, la primera abierta. No toca las
    /// diapositivas: siguen en la serie que dejó el último cambio de serie (o en la 1).
    fn galeria_entrar(&mut self) {
        self.salidas
            .push(Salida::Recursos(vec![r"data\scr1\mgal.rsc".into()]));
        self.galeria.salir = false;
        let p = &mut self.menus.pantallas[self.actual];
        p.cursor = p.elemento("m_gallery_i_mission").unwrap_or(0);
        if galeria::cerrada(&self.progreso, self.galeria.serie) {
            self.galeria.serie = galeria::primera(&self.progreso);
        }
    }

    /// `GalleryMenu_OnDraw` (gallery_menu.c:260-284): de las diez imágenes del fondo desde la 3, solo la de la
    /// serie (`set + 3`); las flechas (13 y 14) laten (periodo 10) con el cursor en las misiones y una serie.
    fn galeria_dibujar(&mut self) {
        let serie = self.galeria.serie;
        let c = self.cursor();
        let Some(f) = &mut self.p().fondo else {
            return;
        };
        for k in 3..13 {
            if let Some(o) = f.opciones.get_mut(k) {
                o.oculta = !(serie != galeria::NINGUNA && k as i32 == serie + 3);
            }
        }
        let periodo = if c == 0 && serie != galeria::NINGUNA {
            10
        } else {
            -1
        };
        for k in [13, 14] {
            if let Some(o) = f.opciones.get_mut(k) {
                o.periodo = periodo;
            }
        }
    }

    /// `GalleryMenu_OnInput` (gallery_menu.c:287-334).
    fn galeria_leer(&mut self) -> u8 {
        use Boton::*;
        let c = self.cursor();
        let hay = self.galeria.serie != galeria::NINGUNA;
        // Triángulo: en las misiones sale; en el vídeo o las diapositivas, vuelve a las misiones.
        if self.mando.pulsado(Triangulo) {
            if c == 0 {
                self.sonido(SFX_ATRAS);
                return VOLVER;
            }
            self.sonido(SFX_MOVER);
            return GALERIA_VOLVER;
        }
        // Con una serie: aceptar entra en ella o, dentro, abre su vídeo o sus diapositivas.
        if self.mando.alguno(Start, Cruz) && hay {
            if c == 0 {
                self.sonido(SFX_MOVER);
                return GALERIA_ENTRAR;
            }
            return SALIR;
        }
        // Abajo y derecha: la serie anterior o el otro elemento; arriba e izquierda, la siguiente o el otro.
        if (self.mando.hacia(Abajo) || self.mando.hacia(Derecha)) && hay {
            self.sonido(SFX_MOVER);
            return if c == 0 {
                GALERIA_ANTERIOR
            } else {
                GALERIA_CAMBIAR
            };
        }
        if (self.mando.hacia(Arriba) || self.mando.hacia(Izquierda)) && hay {
            self.sonido(SFX_MOVER);
            return if c == 0 {
                GALERIA_SIGUIENTE
            } else {
                GALERIA_CAMBIAR
            };
        }
        0
    }

    /// `GalleryMenu_OnCommand` (gallery_menu.c:186-254), con el fundido de entrada acabado.
    fn galeria_orden(&mut self, orden: u8) {
        if orden == VOLVER {
            self.galeria.salir = true;
            return self.fundir_salida();
        }
        if orden == GALERIA_VOLVER {
            let p = self.p();
            p.cursor = p.elemento("m_gallery_i_mission").unwrap_or(p.cursor);
        }
        if orden == GALERIA_ENTRAR {
            let p = self.p();
            p.cursor = p.elemento("m_gallery_i_history").unwrap_or(p.cursor);
        }
        if orden == GALERIA_CAMBIAR {
            if self.cursor() == 1 {
                dibujo::siguiente(self.p());
            } else {
                dibujo::anterior(self.p());
            }
        }
        if orden == SALIR && self.cursor() != 0 {
            // Las series 7 a 9 no tienen diapositivas.
            if self.cursor() == 2 && self.galeria.sin_diapositivas() {
                return self.sonido(0x17);
            }
            self.sonido(0x1A);
            return self.fundir_salida();
        }
        if orden == ANTERIOR {
            dibujo::anterior(self.p());
        }
        if orden == SIGUIENTE {
            dibujo::siguiente(self.p());
        }
        if orden == GALERIA_SIGUIENTE || orden == GALERIA_ANTERIOR {
            let p = self.progreso.clone();
            self.galeria.cambiar(&p, orden == GALERIA_SIGUIENTE);
        }
    }

    /// `GalleryMenu_OnCommand` acabado el fundido de salida (gallery_menu.c:162-184): al título, al vídeo de la
    /// serie (`m_movie_gN`, o el de su medalla, del que se vuelve por el enlace: `g_MovieReturn` y
    /// `g_MovieFromGallery`) o al enlace del elemento (las diapositivas).
    fn galeria_siguiente(&mut self) {
        if self.galeria.salir {
            return self.a_nombre("m_title");
        }
        if self.cursor() != 1 {
            let e = self.enlace();
            return self.a(e);
        }
        let serie = self.galeria.serie;
        if serie < galeria::SERIE_HONOR {
            return self.a_nombre(&format!("m_movie_g{}", serie + 1));
        }
        if serie == galeria::SERIE_HONOR {
            self.video_vuelta = 1;
            self.a_nombre("m_movie_moh_medal");
        } else {
            self.video_vuelta = 2;
            self.a_nombre("m_movie_mov_medal");
        }
        self.video_de_galeria = true;
    }

    /// `SlideMenu_OnEnter` (slide_menu.c:56-74): las imágenes 0, 2 y 1 del fondo con la l, la r y la s de la
    /// diapositiva y su `.rsc`.
    fn diapositiva_entrar(&mut self) {
        let (rsc, [l, r, s]) = self.galeria.rutas_diapositiva();
        if let Some(f) = &mut self.p().fondo {
            for (k, n) in [(0, l), (2, r), (1, s)] {
                if let Some(o) = f.opciones.get_mut(k) {
                    o.nombre = n;
                }
            }
        }
        self.salidas.push(Salida::Recursos(vec![rsc]));
        self.galeria.dejando = false;
    }

    fn audio_cambiar(&mut self, c: usize) {
        let i = self.actual;
        let e = &mut self.menus.pantallas[i].elementos[c];
        let n = e.opciones.len();
        if c < 2 {
            let sube = &mut self.audio_sube[c];
            if *sube {
                if e.opcion + 1 >= n {
                    *sube = false;
                    e.opcion = e.opcion.saturating_sub(1);
                } else {
                    e.opcion += 1;
                }
            } else if e.opcion == 0 {
                *sube = true;
                e.opcion = (e.opcion + 1).min(n.saturating_sub(1));
            } else {
                e.opcion -= 1;
            }
        } else {
            dibujo::derecha(e);
        }
        let v = self.menus.pantallas[self.actual].elementos[c].opcion as u8;
        let o = &mut self.progreso;
        match c {
            0 => o.volumen_efectos = v,
            1 => o.volumen_musica = v,
            2 => o.sonido_mono = v,
            _ => o.solo_ambiente = v,
        }
        // Solo los volúmenes se aplican en el acto (`Snd_ApplyOptions`, audio_menu.c:138 y :157);
        // estéreo y fondo esperan a la siguiente vez que se apliquen las opciones.
        if c < 2 {
            self.salidas.push(Salida::Opciones);
        }
    }
}

/// Las flechas por el teclado de la máquina Enigma y del nombre: una lista de 28 teclas en filas de 9, 9 y 10 (la
/// última, enviar o aceptar), en la que arriba y abajo son 9 o 10 pasos con las vueltas del original
/// (`EnigmaMenu_OnCommand`, enigma_menu.c:178-223; `PNameMenu_OnCommand`, pname_menu.c:125-174, el mismo código).
fn mover_teclado(teclas: &mut Elemento, orden: u8) {
    // `menu->cur->option->next == NULL`: la última tecla.
    let ultima = |e: &Elemento| e.opcion + 1 >= e.opciones.len();
    match orden {
        DERECHA => dibujo::derecha(teclas),
        IZQUIERDA => dibujo::izquierda(teclas),
        ABAJO => {
            let era_ultima = ultima(teclas);
            for _ in 0..9 {
                dibujo::derecha(teclas);
            }
            if !era_ultima && (teclas.opcion < 9 || ultima(teclas)) {
                dibujo::derecha(teclas);
            }
        }
        ARRIBA => {
            if ultima(teclas) {
                for _ in 0..10 {
                    dibujo::izquierda(teclas);
                }
            } else {
                if teclas.opcion < 9 {
                    dibujo::izquierda(teclas);
                }
                for _ in 0..9 {
                    dibujo::izquierda(teclas);
                }
            }
        }
        _ => {}
    }
}

/// La pantalla de un nivel de la campaña: la misión del menú (1–7) de `mi`.
pub fn mision_del_menu(mi: usize) -> usize {
    if mi >= 7 { 7 } else { mi + 1 }
}

/// El número de misiones de [`MISIONES`] (para quien recorra la tabla).
pub fn misiones() -> usize {
    MISIONES.len()
}

#[cfg(test)]
mod pruebas_mando {
    use super::*;

    fn leer(m: &mut Mando, a: PadShell, b: PadShell) {
        m.actualizar(&[a, b]);
    }

    #[test]
    fn cada_pulsacion_una_vez_y_sus_equivalentes() {
        let mut m = Mando::default();
        // La X del mando 1: el común y el propio.
        leer(&mut m, PadShell::digital(pad::CRUZ), PadShell::default());
        // Gastar el propio gasta también el común en las dos tablas (`g_PadEquiv1[4]`, la X).
        assert!(m.pulsado_n(btn::propio(0, btn::P_CRUZ)));
        assert!(!m.pulsado(Boton::Cruz));
        assert!(!m.pulsado_n(btn::propio(0, btn::P_CRUZ)));
        // Soltar y volver a pulsar: otra vez. Gastar el común no gasta el propio (se lee en la pantalla siguiente).
        leer(&mut m, PadShell::digital(0), PadShell::default());
        leer(&mut m, PadShell::digital(pad::CRUZ), PadShell::default());
        assert!(m.pulsado(Boton::Cruz));
        assert!(!m.pulsado(Boton::Cruz));
        assert!(m.pulsado_n(btn::propio(0, btn::P_CRUZ)));
        // La del mando 2 no es la del 1.
        leer(&mut m, PadShell::digital(0), PadShell::digital(pad::CRUZ));
        assert!(!m.pulsado_n(btn::propio(0, btn::P_CRUZ)));
        assert!(m.pulsado_n(btn::propio(1, btn::P_CRUZ)));
        assert!(!m.pulsado(Boton::Cruz));
    }

    #[test]
    fn el_stick_cuenta_solo_con_el_mando_analogico() {
        let mut m = Mando::default();
        let mut a = PadShell::digital(0);
        a.sticks = [0, 0x80, 0x80, 0x80];
        leer(&mut m, a, PadShell::default());
        assert!(!m.pulsado_n(btn::STICK_IZQUIERDA));
        assert_eq!(m.tipo, [tipo::DIGITAL, tipo::NINGUNO]);
        // Analógico: el stick a la izquierda (< 9) es un botón, en el común y en el propio; a 9, no.
        a.tipo = tipo::ANALOGICO;
        leer(&mut m, a, PadShell::default());
        assert!(m.pulsado_n(btn::STICK_IZQUIERDA));
        assert!(m.pulsado_n(btn::propio(0, btn::P_STICK_IZQUIERDA)));
        a.sticks[0] = 9;
        leer(&mut m, a, PadShell::default());
        a.sticks[0] = 0xF7;
        leer(&mut m, a, PadShell::default());
        assert!(!m.pulsado_n(btn::STICK_IZQUIERDA));
        assert!(m.pulsado_n(btn::STICK_DERECHA));
        // Sin conectar: ninguno, y sus sticks se quedan como estaban.
        leer(&mut m, PadShell::default(), PadShell::default());
        assert_eq!(m.tipo[0], tipo::NINGUNO);
        assert_eq!(m.sticks[0][0], 0xF7);
    }
}
