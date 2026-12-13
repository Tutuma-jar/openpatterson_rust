//! El mando de PlayStation y el [`Comando`] que da: la traducción del esquema de control 1 del
//! original (`CtlLoadScheme`, `control.c`), que es el de serie (`Opts_SetDefaults`: `p1Config = 1`) y
//! el que carga LEVEL con un mando analógico (`PlayerApplyOptions`).
//!
//! [`comando`] es una función pura de los botones y los ejes, como los lee `PadUpdate`
//! (`g_PadButtons` y `g_PadSticks`), y [`pad`] es su inversa: da un estado del mando que vuelve a dar
//! el mismo comando. Con ella una grabación del port sirve también de entrada para el nativo del
//! decomp (`tools/oraculo`).
//!
//! Lo que el mando no puede dar (el ratón, las acciones de desarrollo y la pausa, que el port lleva
//! fuera de la simulación) no tiene inversa: [`pad`] lo dice con [`NoCabe`].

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

/// Las acciones que salen de un botón, con el esquema 1.
const ACCIONES: [(u16, u16); 7] = [
    (boton::CRUZ, accion::DISPARAR),
    (boton::TRIANGULO, accion::SALTAR),
    (boton::CIRCULO, accion::ENFUNDAR),
    (boton::L2, accion::AGACHARSE),
    (boton::CUADRADO, accion::USAR),
    (boton::R2, accion::APUNTAR),
    (boton::L3, accion::APUNTAR_LIBRE),
];

/// Los botones de los dos trucos de `PlayerApplyOptions`, además de los de cada uno.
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
fn byte_de_stick(v: i8) -> u8 {
    let v = i32::from(v);
    let v = if v.abs() >= i32::from(STICK_MAX) {
        v.signum() * 127
    } else {
        v
    };
    (i32::from(CENTRO) + v) as u8
}

/// El comando que da el mando `p` con el esquema 1: X dispara, triángulo salta, círculo cambia de
/// arma, L2 agacha, cuadrado usa, R2 apunta y L3 vuelve a centrar la mira; el stick izquierdo anda y
/// gira y el derecho va de lado y mira; la cruceta anda (con triángulo, mira) y gira, y L1 y R1 van
/// de lado. Un eje digital pulsado manda sobre su stick y da ±127 (un botón, con la aceleración del
/// control digital). Mantener L1, L2, R1 y R2 con triángulo y arriba, o con X y abajo, pone los
/// trucos (`PlayerApplyOptions`).
pub fn comando(p: &Pad) -> Comando {
    let b = |mascara: u16| p.botones & mascara == mascara;
    let mut c = Comando::default();
    for (bit, a) in ACCIONES {
        if b(bit) {
            c.acciones |= a;
        }
    }
    if b(TRUCO_SALTO) {
        c.acciones |= accion::TRUCO_SALTO;
    }
    if b(TRUCO_DANO) {
        c.acciones |= accion::TRUCO_DANO;
    }
    let digital = |pos: u16, neg: u16| 127 * (i8::from(b(pos)) - i8::from(b(neg)));
    let eje = |analogico: i8, digital: i8| if digital != 0 { digital } else { analogico };
    let cruceta = digital(boton::ARRIBA, boton::ABAJO);
    let triangulo = b(boton::TRIANGULO);
    c.andar = eje(
        stick(p.ejes[EJE_IY]).saturating_neg(),
        if triangulo { 0 } else { cruceta },
    );
    c.mirar = eje(
        stick(p.ejes[EJE_DY]).saturating_neg(),
        if triangulo { cruceta } else { 0 },
    );
    c.girar = eje(
        stick(p.ejes[EJE_IX]),
        digital(boton::DERECHA, boton::IZQUIERDA),
    );
    c.lateral = eje(stick(p.ejes[EJE_DX]), digital(boton::R1, boton::L1));
    c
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
        if self.combinacion {
            partes.push("combinación de botones".to_string());
        }
        f.write_str(&partes.join(", "))
    }
}

/// Un mando que da `c` con [`comando`], si lo hay. Los ejes a ±127 son botones: la cruceta, L1 y R1
/// o izquierda y derecha. Si el botón no puede darlo (andar con triángulo, mirar sin él, o los botones
/// ocupados por un truco), no hay mando: el stick da como mucho ±[`STICK_MAX`].
pub fn pad(c: &Comando) -> Result<Pad, NoCabe> {
    let mut no = NoCabe {
        raton: c.guinada != 0 || c.cabeceo != 0,
        acciones: c.acciones & SIN_BOTON,
        zona_muerta: [c.andar, c.lateral, c.girar, c.mirar]
            .iter()
            .any(|&v| v != 0 && i32::from(v).abs() < ZONA_MUERTA),
        combinacion: false,
    };
    // Lo que no cabe queda fuera del comando que vuelve; con el resto, tiene que volver el mismo.
    let esperado = cabe(c);
    let mut base = 0;
    for (bit, a) in ACCIONES {
        if esperado.tiene(a) {
            base |= bit;
        }
    }
    if esperado.tiene(accion::TRUCO_SALTO) {
        base |= TRUCO_SALTO;
    }
    if esperado.tiene(accion::TRUCO_DANO) {
        base |= TRUCO_DANO;
    }
    // Cada par de botones de un eje digital, en sus cuatro estados (ninguno, uno, otro, los dos), sobre
    // los que ya pone `base`; los sticks dan lo que falte. De los que dan el comando, el que más ejes
    // da por botón y, a igualdad, el de menos botones.
    let pares = [
        (boton::ARRIBA, boton::ABAJO),
        (boton::R1, boton::L1),
        (boton::DERECHA, boton::IZQUIERDA),
    ];
    let estados = |(a, b): (u16, u16)| [0, a, b, a | b];
    let mut mejor: Option<(u32, u32, Pad)> = None;
    for e0 in estados(pares[0]) {
        for e1 in estados(pares[1]) {
            for e2 in estados(pares[2]) {
                let botones = base | e0 | e1 | e2;
                let mut p = Pad {
                    botones,
                    ejes: [CENTRO; 4],
                };
                // Con los sticks sueltos, los ejes que ya dan los botones; los demás, al stick.
                let digital = comando(&p);
                let mut por_boton = 0;
                for (k, (d, v)) in [
                    (digital.lateral, esperado.lateral),
                    (
                        digital.mirar.saturating_neg(),
                        esperado.mirar.saturating_neg(),
                    ),
                    (digital.girar, esperado.girar),
                    (
                        digital.andar.saturating_neg(),
                        esperado.andar.saturating_neg(),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    if d == 0 {
                        p.ejes[k] = byte_de_stick(v);
                    } else if d == v {
                        por_boton += 1;
                    }
                }
                if comando(&p) == esperado {
                    let clave = (por_boton, 16 - botones.count_ones());
                    if mejor.as_ref().is_none_or(|m| (m.0, m.1) < clave) {
                        mejor = Some((clave.0, clave.1, p));
                    }
                }
            }
        }
    }
    no.combinacion = mejor.is_none();
    match mejor {
        Some((.., p)) if no == NoCabe::default() => Ok(p),
        _ => Err(no),
    }
}

/// `c` sin lo que el mando no puede dar: el ratón, las acciones sin botón y los ejes de la zona
/// muerta.
fn cabe(c: &Comando) -> Comando {
    let mut d = *c;
    d.guinada = 0;
    d.cabeceo = 0;
    d.acciones &= !SIN_BOTON;
    for v in [&mut d.andar, &mut d.lateral, &mut d.girar, &mut d.mirar] {
        if i32::from(*v).abs() < ZONA_MUERTA {
            *v = 0;
        }
        *v = (*v).max(-127);
    }
    d
}

/// [`pad`] aunque no quepa todo: el mando más cercano, que da `c` sin el ratón, sin las acciones
/// sin botón y con los ejes de la zona muerta a 0 (y, si la combinación es imposible, sin los trucos).
pub fn pad_aproximado(c: &Comando) -> Pad {
    let mut d = cabe(c);
    pad(&d).unwrap_or_else(|_| {
        d.acciones &= !(accion::TRUCO_SALTO | accion::TRUCO_DANO);
        pad(&d).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todos_los_mandos_vuelven() {
        // Los comandos que da cualquier mando tienen inversa exacta: botones a pares y ejes por
        // muestreo.
        let ejes = [
            0u8, 1, 0x40, 0x5A, 0x5B, 0x67, 0x68, 0x80, 0x98, 0x99, 0xC0, 0xFF,
        ];
        let mut vistos = 0;
        for botones in (0..=u16::MAX).step_by(97).chain([
            TRUCO_SALTO,
            TRUCO_DANO,
            TRUCO_SALTO | TRUCO_DANO,
            boton::TRIANGULO | boton::ARRIBA,
        ]) {
            for &a in &ejes {
                for &b in &ejes {
                    let p = Pad {
                        botones,
                        ejes: [a, b, b, a],
                    };
                    let c = comando(&p);
                    let q = pad(&c).unwrap_or_else(|e| panic!("{p:?} → {c:?}: {e}"));
                    assert_eq!(comando(&q), c, "{p:?} → {q:?}");
                    vistos += 1;
                }
            }
        }
        assert!(vistos > 90_000);
    }

    #[test]
    fn todos_los_ejes_vuelven() {
        for v in -127..=127i8 {
            for k in 0..4 {
                let mut c = Comando::default();
                *[&mut c.andar, &mut c.lateral, &mut c.girar, &mut c.mirar][k] = v;
                for a in [0, accion::SALTAR] {
                    c.acciones = a;
                    match pad(&c) {
                        Ok(p) => assert_eq!(comando(&p), c),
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
        let p = pad(&c).unwrap();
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
        let p = pad(&c).unwrap();
        assert_eq!(p.botones, boton::TRIANGULO);
        assert_eq!(p.ejes[EJE_IY], CENTRO - 127);
        // Andar a 127 con triángulo sería la cruceta, que con triángulo mira: no hay mando.
        let c = Comando {
            acciones: accion::SALTAR,
            andar: 127,
            ..Default::default()
        };
        assert!(pad(&c).unwrap_err().combinacion);
        // El stick al tope no es un botón.
        assert_eq!(stick(0), -STICK_MAX);
        assert_eq!(stick(1), -STICK_MAX);
        assert_eq!(stick(255), STICK_MAX);
    }

    #[test]
    fn lo_que_no_cabe() {
        let raton = Comando {
            guinada: 5,
            ..Default::default()
        };
        assert!(pad(&raton).unwrap_err().raton);
        let volar = Comando {
            acciones: accion::VOLAR,
            ..Default::default()
        };
        assert_eq!(pad(&volar).unwrap_err().acciones, accion::VOLAR);
        let truco_a_medias = Comando {
            acciones: accion::TRUCO_SALTO,
            ..Default::default()
        };
        assert!(pad(&truco_a_medias).unwrap_err().combinacion);
        assert_eq!(pad_aproximado(&raton), Pad::default());
        assert_eq!(byte_de_eje(-1.0), 1);
        assert_eq!(byte_de_eje(1.0), 255);
        assert_eq!(byte_de_eje(0.0), CENTRO);
    }
}
