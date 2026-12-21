//! El mando de PlayStation y el [`Comando`] que da con cada esquema de control del original
//! (`CtlLoadScheme`, `control.c:351-510`).
//!
//! Un esquema ([`Config`]) es lo que `CtlLoadScheme` deja en las tablas del mando: los botones de cada
//! acción (`g_CtlActMask`, `g_CtlActExcl`), el stick de cada eje (`g_CtlAxes`), los botones de cada
//! control digital (`g_CtlDigital`), el modo de apuntar (`g_CtlAimMode`) y si el stick de andar
//! también cabecea (`g_CtlAxesOn`). [`comando`] es una función pura de los botones y los ejes, como
//! los lee `PadUpdate` (`g_PadButtons` y `g_PadSticks`), y [`pad`] es su inversa: da un estado del
//! mando que vuelve a dar el mismo comando. Con ella una grabación del port sirve también de entrada
//! para el nativo del decomp (`tools/oraculo`).
//!
//! Lo que el mando no puede dar (el ratón, las acciones de desarrollo y la pausa, que el port lleva
//! fuera de la simulación) no tiene inversa: [`pad`] lo dice con [`NoCabe`].

use serde::{Deserialize, Serialize};

use crate::comando::{Comando, accion};

/// Los bits de los botones en el formato de `g_PadButtons` (`PAD_*`, 1 pulsado): `(byte 2 << 8) |
/// byte 3` del búfer de libpad, a lógica positiva.
pub mod boton {
    pub const L2: u16 = 0x1;
    pub const R2: u16 = 0x2;
    pub const L1: u16 = 0x4;
    pub const R1: u16 = 0x8;
    pub const TRIANGULO: u16 = 0x10;
    pub const CIRCULO: u16 = 0x20;
    pub const CRUZ: u16 = 0x40;
    pub const CUADRADO: u16 = 0x80;
    pub const SELECT: u16 = 0x100;
    pub const L3: u16 = 0x200;
    pub const R3: u16 = 0x400;
    pub const START: u16 = 0x800;
    pub const ARRIBA: u16 = 0x1000;
    pub const DERECHA: u16 = 0x2000;
    pub const ABAJO: u16 = 0x4000;
    pub const IZQUIERDA: u16 = 0x8000;
}

/// Índices de [`Pad::ejes`]: los bytes 4 a 7 del búfer del mando analógico (`g_PadSticks.axis`), en
/// el orden del mando: stick derecho x e y, izquierdo x e y.
pub const EJE_DX: usize = 0;
pub const EJE_DY: usize = 1;
pub const EJE_IX: usize = 2;
pub const EJE_IY: usize = 3;

/// El byte de un eje suelto.
pub const CENTRO: u8 = 0x80;

/// Un eje a menos de esto del centro cuenta como suelto. Es la zona muerta del port (0,2 del
/// recorrido, la de `CtlAxisDefaultCalibration`), en bytes.
pub const ZONA_MUERTA: i32 = 25;

/// Los números de las acciones (`CTL_*`, level.h:380-391): índices de [`Config::acciones`].
pub mod ctl {
    pub const DISPARAR: usize = 0;
    pub const SALTAR: usize = 1;
    pub const ENFUNDAR: usize = 2;
    pub const AGACHARSE: usize = 3;
    /// `CTL_ACTION4`: el mismo botón que `CTL_ACTION`, y nadie la lee.
    pub const ACCION4: usize = 4;
    pub const USAR: usize = 5;
    pub const PAUSA: usize = 6;
    pub const APUNTAR_LIBRE: usize = 7;
    pub const APUNTAR: usize = 8;
}

/// Los números de los ejes y de los controles digitales (`AXIS_*`, level.h:394-397): índices de
/// [`Config::ejes`] y [`Config::digitales`].
pub mod eje {
    pub const ANDAR: usize = 0;
    pub const LATERAL: usize = 1;
    pub const CABECEO: usize = 2;
    pub const GIRO: usize = 3;
}

/// El bit de [`Comando::acciones`] de cada acción del mando, o ninguno: la 4 nadie la lee y la pausa
/// (START) la atiende el port fuera de la simulación.
const BITS: [u16; 9] = [
    accion::DISPARAR,
    accion::SALTAR,
    accion::ENFUNDAR,
    accion::AGACHARSE,
    0,
    accion::USAR,
    0,
    accion::APUNTAR_LIBRE,
    accion::APUNTAR,
];

/// Los botones de los dos trucos de `PlayerApplyOptions` (player.c:304-309), además de los de cada
/// uno: los mira en `g_PadButtons`, con cualquier esquema.
const TRUCOS: u16 = boton::L1 | boton::L2 | boton::R1 | boton::R2;
const TRUCO_SALTO: u16 = TRUCOS | boton::TRIANGULO | boton::ARRIBA;
const TRUCO_DANO: u16 = TRUCOS | boton::CRUZ | boton::ABAJO;

/// Las acciones que el port lleva en el comando pero que el mando no da: las de desarrollo y la
/// pausa (START la atiende el port fuera de la simulación).
const SIN_BOTON: u16 = accion::PAUSA
    | accion::VOLAR
    | accion::SIGUIENTE_ANIMACION
    | accion::REINICIAR
    | accion::SUBIR
    | accion::BAJAR
    | accion::RAPIDO;

/// El signo con que cada eje del original (`AXIS_*`: andar negativo adelante, de lado positivo a la
/// derecha, el cabeceo negativo arriba, el giro positivo a la derecha) pasa a su campo del
/// [`Comando`] (`andar` y `mirar` positivos adelante y arriba).
const SIGNO: [i32; 4] = [-1, 1, -1, 1];

/// Una acción de un esquema (`CtlSetAction`): los botones que hay que mantener todos
/// (`g_CtlActMask`) y los que, mantenidos todos a la vez, la anulan (`g_CtlActExcl`; 0, ninguno).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Accion {
    pub mascara: u16,
    pub excl: u16,
}

/// Un eje analógico de un esquema (`AxisCfg`, `CtlAxisSetup`): el byte del stick que lee
/// ([`EJE_DX`]…) y si va del revés.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Eje {
    pub stick: u8,
    pub invertir: bool,
}

/// Un control digital de un esquema (`Ctl`, `CtlDigitalSetup`): sus botones de cada sentido, el que
/// lo habilita (0, ninguno), si ese tiene que estar pulsado (`buttonHeld` 1) o suelto (0), y si va del
/// revés.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Digital {
    pub neg: u16,
    pub pos: u16,
    pub boton: u16,
    pub mantenido: bool,
    pub invertir: bool,
}

/// Un esquema de control cargado: lo que `CtlLoadScheme` deja en las tablas de un mando.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Config {
    /// Por acción ([`ctl`]).
    pub acciones: [Accion; 9],
    /// Por eje ([`eje`]).
    pub ejes: [Eje; 4],
    pub digitales: [Digital; 4],
    /// El modo de apuntar (`CtlSetAimMode`): 1 en los esquemas 0 a 4 y 2 en el 5.
    pub modo_apuntar: u8,
    /// `g_CtlAxesOn`: sin cabeceo, el stick de andar también cabecea (`CtlAxisValueWith`). No en los
    /// esquemas 0 y 5.
    pub ejes_con: bool,
    /// El mando es analógico (`g_PadAnalog`): sin él no se leen los sticks (`PlayerAxis`). El
    /// esquema 5 es el del mando digital (`PlayerApplyOptions`).
    pub analogico: bool,
}

/// El esquema del mando digital (`PlayerApplyOptions`, player.c:365).
pub const DIGITAL: u8 = 5;

const fn a(mascara: u16) -> Accion {
    Accion { mascara, excl: 0 }
}

const fn d(neg: u16, pos: u16, boton: u16, mantenido: bool, invertir: bool) -> Digital {
    Digital {
        neg,
        pos,
        boton,
        mantenido,
        invertir,
    }
}

/// Los ejes de un esquema: el stick de andar, de lado, el cabeceo (del revés con `invertir`) y el giro.
const fn sticks(s: [u8; 4], invertir: bool) -> [Eje; 4] {
    [
        Eje {
            stick: s[0],
            invertir: false,
        },
        Eje {
            stick: s[1],
            invertir: false,
        },
        Eje {
            stick: s[2],
            invertir,
        },
        Eje {
            stick: s[3],
            invertir: false,
        },
    ]
}

/// El esquema `n` (`CtlLoadScheme(pad, n, invertir, …)`, control.c:351-510), con el cabeceo del revés
/// si `invertir`. Fuera de 0 a 5, el 0 (lo que hace `PlayerApplyOptions` con un esquema que no es del
/// 1 al 4: [`efectivo`]). Lo que el port no usa de la tabla no está: las escalas y las aceleraciones
/// son las mismas en todos los esquemas (salvo las del stick del cabeceo y el giro del 5, que con el
/// mando digital no se leen).
pub const fn esquema(n: u8, invertir: bool) -> Config {
    use boton::*;
    const fn acciones(m: [u16; 9]) -> [Accion; 9] {
        [
            a(m[0]),
            a(m[1]),
            a(m[2]),
            a(m[3]),
            a(m[4]),
            a(m[5]),
            a(m[6]),
            a(m[7]),
            a(m[8]),
        ]
    }
    match n {
        // control.c:353-377.
        5 => {
            let mut acc = acciones([
                CRUZ,
                TRIANGULO,
                CIRCULO,
                L2,
                CUADRADO,
                CUADRADO,
                START,
                L2 | R2,
                R2,
            ]);
            acc[ctl::AGACHARSE].excl = R2;
            Config {
                acciones: acc,
                ejes: sticks([3, 2, 1, 0], invertir),
                digitales: [
                    d(ARRIBA, ABAJO, R2, false, false),
                    d(L1, R1, 0, true, false),
                    d(ARRIBA, ABAJO, R2, true, invertir),
                    d(IZQUIERDA, DERECHA, 0, true, false),
                ],
                modo_apuntar: 2,
                ejes_con: false,
                analogico: false,
            }
        }
        // control.c:403-427.
        1 => Config {
            acciones: acciones([
                CRUZ, TRIANGULO, CIRCULO, L2, CUADRADO, CUADRADO, START, L3, R2,
            ]),
            ejes: sticks([3, 0, 1, 2], invertir),
            digitales: [
                d(ARRIBA, ABAJO, TRIANGULO, false, false),
                d(L1, R1, 0, false, false),
                d(ARRIBA, ABAJO, TRIANGULO, true, invertir),
                d(IZQUIERDA, DERECHA, 0, false, false),
            ],
            modo_apuntar: 1,
            ejes_con: true,
            analogico: true,
        },
        // control.c:428-452.
        2 => Config {
            acciones: acciones([R2, L1, CRUZ, R3, R1, R1, START, CUADRADO, L2]),
            ejes: sticks([3, 0, 1, 2], invertir),
            digitales: [
                d(ARRIBA, ABAJO, CIRCULO, false, false),
                d(IZQUIERDA, DERECHA, CIRCULO, true, false),
                d(ARRIBA, ABAJO, CIRCULO, true, invertir),
                d(IZQUIERDA, DERECHA, CIRCULO, false, false),
            ],
            modo_apuntar: 1,
            ejes_con: true,
            analogico: true,
        },
        // control.c:453-477.
        3 => Config {
            acciones: acciones([R2, CRUZ, CIRCULO, L1, R1, R1, START, R3, L2]),
            ejes: sticks([3, 2, 1, 0], invertir),
            digitales: [
                d(ARRIBA, ABAJO, TRIANGULO, false, false),
                d(IZQUIERDA, DERECHA, TRIANGULO, false, false),
                d(ARRIBA, ABAJO, TRIANGULO, true, invertir),
                d(IZQUIERDA, DERECHA, TRIANGULO, true, false),
            ],
            modo_apuntar: 1,
            ejes_con: true,
            analogico: true,
        },
        // control.c:478-502.
        4 => Config {
            acciones: acciones([CUADRADO, CIRCULO, TRIANGULO, L2, CRUZ, CRUZ, START, R3, R2]),
            ejes: sticks([3, 2, 1, 0], invertir),
            digitales: [
                d(ARRIBA, ABAJO, CRUZ, false, false),
                d(IZQUIERDA, DERECHA, 0, false, false),
                d(ARRIBA, ABAJO, CRUZ, true, invertir),
                d(L1, R1, 0, false, false),
            ],
            modo_apuntar: 1,
            ejes_con: true,
            analogico: true,
        },
        // control.c:378-402.
        _ => Config {
            acciones: acciones([R2, L1, CRUZ, L2, R1, R1, START, R3, L3]),
            ejes: sticks([3, 2, 1, 0], invertir),
            digitales: [
                d(ARRIBA, ABAJO, TRIANGULO, false, false),
                d(IZQUIERDA, DERECHA, TRIANGULO, false, false),
                d(ARRIBA, ABAJO, TRIANGULO, true, invertir),
                d(IZQUIERDA, DERECHA, TRIANGULO, true, false),
            ],
            modo_apuntar: 1,
            ejes_con: false,
            analogico: true,
        },
    }
}

/// El esquema que carga LEVEL con la opción `config` de la shell (`GameOpts.p1Config`) y un mando
/// digital o no (`PlayerApplyOptions`, player.c:346-377): del 1 al 4 el suyo, cualquier otro el 0, y
/// con el mando digital siempre el 5.
pub const fn efectivo(config: u32, digital: bool) -> u8 {
    if digital {
        DIGITAL
    } else {
        match config {
            1..=4 => config as u8,
            _ => 0,
        }
    }
}

/// Las opciones de control de un jugador que cambian la simulación: las de la pantalla de control de
/// la shell (`GameOpts`, shell.h) que `PlayerApplyOptions` lleva al nivel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OpcionesMando {
    /// El esquema cargado, ya [`efectivo`]: 0 a 5.
    pub esquema: u8,
    /// La vista del revés (`pNInvertY`).
    pub invertir: bool,
    /// ZOOM AIM (`pNZoomAim`).
    pub zoom: bool,
    /// FAST AIM (`pNFastAim`).
    pub rapida: bool,
    /// La ayuda al apuntar (`p1AutoAim`, la del jugador 1: `g_LevelParams.autoAim`, cd.c:740). Solo
    /// cuenta la del jugador 0.
    pub ayuda: bool,
}

impl Default for OpcionesMando {
    /// Las de serie (`Opts_SetDefaults`, shell_main.c:326-378): el esquema 1, sin invertir, sin ZOOM
    /// AIM ni FAST AIM y con la ayuda al apuntar.
    fn default() -> Self {
        Self {
            esquema: 1,
            invertir: false,
            zoom: false,
            rapida: false,
            ayuda: true,
        }
    }
}

impl OpcionesMando {
    /// Su esquema cargado.
    pub const fn config(&self) -> Config {
        esquema(self.esquema, self.invertir)
    }
}

/// El estado del mando en un paso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pad {
    /// Los botones mantenidos ([`boton`]).
    pub botones: u16,
    /// Los cuatro ejes ([`EJE_DX`]…): 0 a 255, [`CENTRO`] suelto; x crece a la derecha e y hacia
    /// abajo.
    pub ejes: [u8; 4],
}

impl Default for Pad {
    /// Sin pulsar nada y con los sticks sueltos.
    fn default() -> Self {
        Self {
            botones: 0,
            ejes: [CENTRO; 4],
        }
    }
}

/// El byte de un eje de −1 a 1 (el de [`Pad::ejes`] de un mando de escritorio).
pub fn byte_de_eje(v: f32) -> u8 {
    (f32::from(CENTRO) + (v * 127.0).round()).clamp(0.0, 255.0) as u8
}

/// El mayor valor de un stick en un [`Comando`]: ±127 es de los botones (el control digital, con su
/// aceleración), así que el stick al tope da ±126. Así el comando dice de dónde viene cada eje, y la
/// simulación puede hacer lo que en el original solo hace el stick (`PlayerAxisWith`: el stick de
/// andar mueve la mira apuntando, la cruceta no).
pub const STICK_MAX: i8 = 126;

/// Lo que da un eje: −126…126 ([`STICK_MAX`]), 0 dentro de la zona muerta.
pub fn stick(byte: u8) -> i8 {
    let s =
        (i32::from(byte) - i32::from(CENTRO)).clamp(-i32::from(STICK_MAX), i32::from(STICK_MAX));
    if s.abs() < ZONA_MUERTA { 0 } else { s as i8 }
}

/// El byte que da `v` con [`stick`]: ±[`STICK_MAX`], el stick al tope (1 o 255).
fn byte_de_stick(v: i32) -> u8 {
    let v = if v.abs() >= i32::from(STICK_MAX) {
        v.signum() * 127
    } else {
        v
    };
    (i32::from(CENTRO) + v) as u8
}

/// Los cuatro ejes de un comando, en el orden de [`eje`].
fn ejes_de(c: &Comando) -> [i8; 4] {
    [c.andar, c.lateral, c.mirar, c.girar]
}

fn poner_ejes(c: &mut Comando, v: [i8; 4]) {
    [c.andar, c.lateral, c.mirar, c.girar] = v;
}

/// El sentido que pide el control digital `d` con los botones `b` (`CtlDigitalUpdate`,
/// control.c:133-148): solo si el botón que lo habilita está pulsado (o suelto, según `mantenido`;
/// `PadButtonsPressed`, pad.c:24-46); el negativo manda sobre el positivo; del revés con `invertir`.
pub fn sentido(d: &Digital, b: u16) -> i32 {
    let todos = |m: u16| m != 0 && b & m == m;
    let habilitado = d.boton == 0
        || if d.mantenido {
            todos(d.boton)
        } else {
            b & d.boton == 0
        };
    let s = if !habilitado {
        0
    } else if todos(d.neg) {
        -1
    } else if todos(d.pos) {
        1
    } else {
        0
    };
    if d.invertir { -s } else { s }
}

/// El comando que da el mando `p` con el esquema `cfg`: las acciones cuyos botones están todos
/// mantenidos (`g_CtlActMask`; la exclusión de `g_CtlActExcl` la aplica la simulación, que sabe cuándo
/// se pulsa: [`agacharse_anulado`]), los trucos, y por eje su control digital (±127, un botón, con la
/// aceleración del control digital) o, si no pide nada y el mando es analógico, su stick (`PlayerAxis`:
/// el digital manda sobre el stick).
pub fn comando(cfg: &Config, p: &Pad) -> Comando {
    let tiene = |m: u16| p.botones & m == m;
    let mut c = Comando::default();
    for (acc, bit) in cfg.acciones.iter().zip(BITS) {
        if acc.mascara != 0 && tiene(acc.mascara) {
            c.acciones |= bit;
        }
    }
    if tiene(TRUCO_SALTO) {
        c.acciones |= accion::TRUCO_SALTO;
    }
    if tiene(TRUCO_DANO) {
        c.acciones |= accion::TRUCO_DANO;
    }
    let v = std::array::from_fn(|k| {
        let s = sentido(&cfg.digitales[k], p.botones);
        let v = if s != 0 {
            s * 127
        } else if cfg.analogico {
            let e = cfg.ejes[k];
            let s = i32::from(stick(p.ejes[usize::from(e.stick & 3)]));
            if e.invertir { -s } else { s }
        } else {
            0
        };
        (SIGNO[k] * v) as i8
    });
    poner_ejes(&mut c, v);
    c
}

/// Si el agacharse pulsado en este paso se anula (`CtlActionPressed`, control.c:38-51: la exclusión
/// mira los botones de ahora): en el esquema 5, con R2, que es apuntar (control.c:357).
pub fn agacharse_anulado(cfg: &Config, c: &Comando) -> bool {
    let excl = cfg.acciones[ctl::AGACHARSE].excl;
    excl != 0 && botones_de_acciones(cfg, c.acciones) & excl == excl
}

/// Los botones de las acciones `acciones` con el esquema `cfg`: los de las acciones mantenidas.
pub fn botones_de_acciones(cfg: &Config, acciones: u16) -> u16 {
    cfg.acciones
        .iter()
        .zip(BITS)
        .filter(|&(_, bit)| bit != 0 && acciones & bit != 0)
        .fold(0, |b, (acc, _)| b | acc.mascara)
}

/// Por qué un comando no tiene mando que lo dé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct NoCabe {
    /// Giro del ratón (`guinada` o `cabeceo` distintos de 0).
    pub raton: bool,
    /// Acciones de desarrollo o la pausa.
    pub acciones: u16,
    /// Un eje entre 1 y la zona muerta.
    pub zona_muerta: bool,
    /// Un eje de stick (ni 0 ni ±127) con el mando digital, que no lee los sticks.
    pub stick: bool,
    /// Lo demás cabe, pero la combinación de botones da otro comando (un truco sin todas las
    /// acciones que lleva, o al revés).
    pub combinacion: bool,
}

impl std::fmt::Display for NoCabe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut partes = Vec::new();
        if self.raton {
            partes.push("ratón".to_string());
        }
        if self.acciones != 0 {
            partes.push(format!("acciones sin botón {:#06X}", self.acciones));
        }
        if self.zona_muerta {
            partes.push("eje en la zona muerta".to_string());
        }
        if self.stick {
            partes.push("stick con el mando digital".to_string());
        }
        if self.combinacion {
            partes.push("combinación de botones".to_string());
        }
        f.write_str(&partes.join(", "))
    }
}

/// Un mando que da `c` con [`comando`] y el esquema `cfg`, si lo hay. Los ejes a ±127 son botones (los
/// de su control digital, con el que lo habilita como esté); lo de en medio, sticks. Si el botón no
/// puede darlo (en el esquema 1, andar con triángulo, mirar sin él, o los botones ocupados por un
/// truco), no hay mando: el stick da como mucho ±[`STICK_MAX`].
pub fn pad(cfg: &Config, c: &Comando) -> Result<Pad, NoCabe> {
    let ejes = ejes_de(c);
    let no = NoCabe {
        raton: c.guinada != 0 || c.cabeceo != 0,
        acciones: c.acciones & SIN_BOTON,
        zona_muerta: cfg.analogico
            && ejes
                .iter()
                .any(|&v| v != 0 && i32::from(v).abs() < ZONA_MUERTA),
        stick: !cfg.analogico && ejes.iter().any(|&v| v != 0 && v.unsigned_abs() < 127),
        combinacion: false,
    };
    // Lo que no cabe queda fuera del comando que vuelve; con el resto, tiene que volver el mismo.
    let esperado = cabe(cfg, c);
    let mut base = botones_de_acciones(cfg, esperado.acciones);
    if esperado.tiene(accion::TRUCO_SALTO) {
        base |= TRUCO_SALTO;
    }
    if esperado.tiene(accion::TRUCO_DANO) {
        base |= TRUCO_DANO;
    }
    // Los botones libres: los de los controles digitales y los que los habilitan, salvo los de las
    // acciones (esos los pone `base`). Cada combinación de ellos sobre `base`, y los sticks dan lo que
    // falte. De las que dan el comando, la que más ejes da por botón y, a igualdad, la de menos botones.
    let de_acciones = cfg.acciones.iter().fold(0, |b, acc| b | acc.mascara);
    let libres = cfg
        .digitales
        .iter()
        .fold(0, |b, d| b | d.neg | d.pos | d.boton)
        & !de_acciones
        & !base;
    let bits: Vec<u16> = (0..16)
        .map(|i| 1 << i)
        .filter(|b| libres & b != 0)
        .collect();
    let esperados = ejes_de(&esperado);
    let mut mejor: Option<(u32, u32, Pad)> = None;
    for combinacion in 0..1u32 << bits.len() {
        let botones = bits
            .iter()
            .enumerate()
            .filter(|&(i, _)| combinacion & 1 << i != 0)
            .fold(base, |b, (_, &bit)| b | bit);
        let mut p = Pad {
            botones,
            ejes: [CENTRO; 4],
        };
        // Con los sticks sueltos, los ejes que ya dan los botones; los demás, al stick.
        let digital = ejes_de(&comando(cfg, &p));
        let mut por_boton = 0;
        for k in 0..4 {
            if digital[k] == 0 {
                if cfg.analogico {
                    let e = cfg.ejes[k];
                    let s = SIGNO[k] * i32::from(esperados[k]);
                    p.ejes[usize::from(e.stick & 3)] =
                        byte_de_stick(if e.invertir { -s } else { s });
                }
            } else if digital[k] == esperados[k] {
                por_boton += 1;
            }
        }
        if comando(cfg, &p) == esperado {
            let clave = (por_boton, 16 - botones.count_ones());
            if mejor.as_ref().is_none_or(|m| (m.0, m.1) < clave) {
                mejor = Some((clave.0, clave.1, p));
            }
        }
    }
    let no = NoCabe {
        combinacion: mejor.is_none(),
        ..no
    };
    match mejor {
        Some((.., p)) if no == NoCabe::default() => Ok(p),
        _ => Err(no),
    }
}

/// `c` sin lo que el mando no puede dar con `cfg`: el ratón, las acciones sin botón, los ejes de la
/// zona muerta y, con el mando digital, los sticks.
fn cabe(cfg: &Config, c: &Comando) -> Comando {
    let mut d = *c;
    d.guinada = 0;
    d.cabeceo = 0;
    d.acciones &= !SIN_BOTON;
    let v = ejes_de(&d).map(|v| {
        let v = v.max(-127);
        if cfg.analogico {
            if i32::from(v).abs() < ZONA_MUERTA {
                0
            } else {
                v
            }
        } else if v.unsigned_abs() == 127 {
            v
        } else {
            0
        }
    });
    poner_ejes(&mut d, v);
    d
}

/// [`pad`] aunque no quepa todo: el mando más cercano, que da `c` sin el ratón, sin las acciones
/// sin botón y con los ejes de la zona muerta a 0 (y, si la combinación es imposible, sin los trucos).
pub fn pad_aproximado(cfg: &Config, c: &Comando) -> Pad {
    let mut d = cabe(cfg, c);
    pad(cfg, &d).unwrap_or_else(|_| {
        d.acciones &= !(accion::TRUCO_SALTO | accion::TRUCO_DANO);
        pad(cfg, &d).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNO: Config = esquema(1, false);

    #[test]
    fn todos_los_mandos_vuelven() {
        // Los comandos que da cualquier mando tienen inversa exacta, con cada esquema: botones por
        // muestreo y ejes por muestreo.
        let ejes = [0u8, 0x67, 0x68, 0x80, 0x99, 0xFF];
        for n in 0..=5 {
            for invertir in [false, true] {
                let cfg = esquema(n, invertir);
                let mut vistos = 0;
                for botones in (0..=u16::MAX).step_by(257).chain([
                    TRUCO_SALTO,
                    TRUCO_DANO,
                    TRUCO_SALTO | TRUCO_DANO,
                    boton::TRIANGULO | boton::ARRIBA,
                    boton::L1 | boton::R1,
                    boton::ARRIBA | boton::ABAJO | boton::R2,
                ]) {
                    for &a in &ejes {
                        for &b in &ejes {
                            let p = Pad {
                                botones,
                                ejes: [a, b, b, a],
                            };
                            let c = comando(&cfg, &p);
                            let q =
                                pad(&cfg, &c).unwrap_or_else(|e| panic!("{n}: {p:?} → {c:?}: {e}"));
                            assert_eq!(comando(&cfg, &q), c, "{n}: {p:?} → {q:?}");
                            vistos += 1;
                        }
                    }
                }
                assert!(vistos > 9_000);
            }
        }
    }

    #[test]
    fn todos_los_ejes_vuelven() {
        for v in -127..=127i8 {
            for k in 0..4 {
                let mut c = Comando::default();
                *[&mut c.andar, &mut c.lateral, &mut c.girar, &mut c.mirar][k] = v;
                for a in [0, accion::SALTAR] {
                    c.acciones = a;
                    match pad(&UNO, &c) {
                        Ok(p) => assert_eq!(comando(&UNO, &p), c),
                        Err(e) if e.zona_muerta => {
                            assert!(v != 0 && i32::from(v).abs() < ZONA_MUERTA);
                        }
                        // ±127 es la cruceta: andar con triángulo o mirar sin él no lo da.
                        Err(e) => {
                            let tri = a != 0;
                            assert!(e.combinacion && v.abs() == 127, "{c:?}");
                            assert!((k == 0 && tri) || (k == 3 && !tri), "{c:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn botones_del_esquema_1() {
        let c = Comando {
            acciones: accion::DISPARAR | accion::AGACHARSE,
            andar: 127,
            girar: -127,
            lateral: 127,
            mirar: 60,
            ..Default::default()
        };
        let p = pad(&UNO, &c).unwrap();
        assert_eq!(
            p.botones,
            boton::CRUZ | boton::L2 | boton::ARRIBA | boton::IZQUIERDA | boton::R1
        );
        assert_eq!(p.ejes, [CENTRO, CENTRO - 60, CENTRO, CENTRO]);
        // Andar con triángulo: el stick, porque la cruceta mira; al tope, ±126.
        let c = Comando {
            acciones: accion::SALTAR,
            andar: STICK_MAX,
            ..Default::default()
        };
        let p = pad(&UNO, &c).unwrap();
        assert_eq!(p.botones, boton::TRIANGULO);
        assert_eq!(p.ejes[EJE_IY], CENTRO - 127);
        // Andar a 127 con triángulo sería la cruceta, que con triángulo mira: no hay mando.
        let c = Comando {
            acciones: accion::SALTAR,
            andar: 127,
            ..Default::default()
        };
        assert!(pad(&UNO, &c).unwrap_err().combinacion);
        // El stick al tope no es un botón.
        assert_eq!(stick(0), -STICK_MAX);
        assert_eq!(stick(1), -STICK_MAX);
        assert_eq!(stick(255), STICK_MAX);
    }

    #[test]
    fn el_boton_negativo_manda() {
        // `CtlDigitalUpdate` (control.c:143-147): con los dos botones de un par, el negativo (L1, arriba,
        // izquierda); del revés, al contrario.
        let p = |botones| Pad {
            botones,
            ..Default::default()
        };
        let c = comando(
            &UNO,
            &p(boton::L1 | boton::R1 | boton::ARRIBA | boton::ABAJO),
        );
        assert_eq!((c.lateral, c.andar), (-127, 127));
        let c = comando(&UNO, &p(boton::IZQUIERDA | boton::DERECHA));
        assert_eq!(c.girar, -127);
        let inv = esquema(1, true);
        let c = comando(&inv, &p(boton::TRIANGULO | boton::ARRIBA | boton::ABAJO));
        assert_eq!(c.mirar, -127);
    }

    #[test]
    fn los_esquemas_del_original() {
        let p = |botones| Pad {
            botones,
            ..Default::default()
        };
        // El 0 (control.c:378-402): R2 dispara, L1 salta, X cambia de arma, R1 usa, R3 centra y L3
        // apunta; la cruceta anda y va de lado y, con triángulo, mira y gira. Sin el stick de andar
        // cabeceando.
        let cero = esquema(0, false);
        let c = comando(&cero, &p(boton::R2 | boton::L1 | boton::CRUZ | boton::R1));
        assert_eq!(
            c.acciones,
            accion::DISPARAR | accion::SALTAR | accion::ENFUNDAR | accion::USAR
        );
        let c = comando(&cero, &p(boton::ARRIBA | boton::DERECHA));
        assert_eq!((c.andar, c.lateral, c.mirar, c.girar), (127, 127, 0, 0));
        let c = comando(&cero, &p(boton::TRIANGULO | boton::ARRIBA | boton::DERECHA));
        assert_eq!((c.andar, c.lateral, c.mirar, c.girar), (0, 0, 127, 127));
        assert!(!cero.ejes_con && cero.modo_apuntar == 1);
        // El 2 (control.c:428-452): círculo cambia la cruceta de andar y girar a mirar e ir de lado; el
        // stick derecho va de lado y mira y el izquierdo anda y gira.
        let dos = esquema(2, false);
        let c = comando(&dos, &p(boton::CIRCULO | boton::ABAJO | boton::IZQUIERDA));
        assert_eq!((c.andar, c.lateral, c.mirar, c.girar), (0, -127, -127, 0));
        assert_eq!(c.acciones, 0);
        let c = comando(
            &dos,
            &Pad {
                botones: boton::R3 | boton::CUADRADO | boton::L2,
                ejes: [0xFF, 0x80, 0x00, 0x80],
            },
        );
        assert_eq!(
            c.acciones,
            accion::AGACHARSE | accion::APUNTAR_LIBRE | accion::APUNTAR
        );
        assert_eq!((c.lateral, c.girar), (STICK_MAX, -STICK_MAX));
        // El 3 (control.c:453-477): el stick izquierdo anda y va de lado y el derecho mira y gira.
        let tres = esquema(3, false);
        let c = comando(
            &tres,
            &Pad {
                botones: boton::CRUZ | boton::L1,
                ejes: [0xFF, 0x00, 0x00, 0x80],
            },
        );
        assert_eq!(c.acciones, accion::SALTAR | accion::AGACHARSE);
        assert_eq!(
            (c.andar, c.lateral, c.mirar, c.girar),
            (0, -STICK_MAX, STICK_MAX, STICK_MAX)
        );
        // El 4 (control.c:478-502): cuadrado dispara, círculo salta, triángulo cambia de arma, X usa;
        // L1 y R1 giran y X cambia la cruceta de andar a mirar.
        let cuatro = esquema(4, false);
        let c = comando(&cuatro, &p(boton::R1 | boton::IZQUIERDA | boton::ARRIBA));
        assert_eq!((c.andar, c.lateral, c.mirar, c.girar), (127, -127, 0, 127));
        let c = comando(&cuatro, &p(boton::CRUZ | boton::ARRIBA));
        assert_eq!((c.andar, c.mirar, c.acciones), (0, 127, accion::USAR));
        // El 5 (control.c:353-377), el del mando digital: R2 apunta y con él la cruceta mira; L2 y R2
        // a la vez centran; L2 agacha salvo con R2; sin sticks.
        let cinco = esquema(DIGITAL, false);
        let c = comando(
            &cinco,
            &Pad {
                botones: boton::R2 | boton::ARRIBA,
                ejes: [0, 0, 0, 0],
            },
        );
        assert_eq!((c.andar, c.lateral, c.mirar, c.girar), (0, 0, 127, 0));
        assert_eq!(c.acciones, accion::APUNTAR);
        let c = comando(&cinco, &p(boton::L2 | boton::R2));
        assert_eq!(
            c.acciones,
            accion::AGACHARSE | accion::APUNTAR | accion::APUNTAR_LIBRE
        );
        assert!(agacharse_anulado(&cinco, &c));
        assert!(!agacharse_anulado(
            &UNO,
            &comando(&UNO, &p(boton::L2 | boton::R2))
        ));
        assert!(!cinco.analogico && !cinco.ejes_con && cinco.modo_apuntar == 2);
        // Con el mando digital, un stick no cabe.
        let e = pad(
            &cinco,
            &Comando {
                andar: 60,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(e.stick);
    }

    #[test]
    fn el_esquema_de_las_opciones() {
        // `PlayerApplyOptions` (player.c:346-377).
        assert_eq!(efectivo(1, false), 1);
        assert_eq!(efectivo(4, false), 4);
        assert_eq!(efectivo(0, false), 0);
        assert_eq!(efectivo(7, false), 0);
        assert_eq!(efectivo(2, true), DIGITAL);
        assert_eq!(OpcionesMando::default().config(), UNO);
    }

    #[test]
    fn lo_que_no_cabe() {
        let raton = Comando {
            guinada: 5,
            ..Default::default()
        };
        assert!(pad(&UNO, &raton).unwrap_err().raton);
        let volar = Comando {
            acciones: accion::VOLAR,
            ..Default::default()
        };
        assert_eq!(pad(&UNO, &volar).unwrap_err().acciones, accion::VOLAR);
        let truco_a_medias = Comando {
            acciones: accion::TRUCO_SALTO,
            ..Default::default()
        };
        assert!(pad(&UNO, &truco_a_medias).unwrap_err().combinacion);
        assert_eq!(pad_aproximado(&UNO, &raton), Pad::default());
        assert_eq!(byte_de_eje(-1.0), 1);
        assert_eq!(byte_de_eje(1.0), 255);
        assert_eq!(byte_de_eje(0.0), CENTRO);
    }
}
