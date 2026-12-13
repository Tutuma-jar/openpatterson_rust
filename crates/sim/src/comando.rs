//! Lo que manda cada jugador en un paso de lógica. La simulación no lee el teclado ni el mando: cada
//! jugador (local, remoto o bot) le da un [`Comando`] por paso.
//!
//! Va a nivel de acción, no de botón: el original traduce el mando a 9 acciones (`CTL_*`, `level.h`) y
//! 4 ejes (`AXIS_*`) con un esquema configurable (`CtlLoadScheme`, `control.c`), y esa traducción es
//! de cada equipo. El ratón no cabe en un stick: sus giros llegan aparte, ya como ángulos.

use serde::{Deserialize, Serialize};

/// Bits de [`Comando::acciones`]. Los 9 primeros son las `CTL_*` del original, con su número.
pub mod accion {
    /// `CTL_FIRE`.
    pub const DISPARAR: u16 = 1 << 0;
    /// `CTL_JUMP`.
    pub const SALTAR: u16 = 1 << 1;
    /// `CTL_HOLSTER`: guardar el arma (cambio de arma).
    pub const ENFUNDAR: u16 = 1 << 2;
    /// `CTL_CROUCH`.
    pub const AGACHARSE: u16 = 1 << 3;
    /// `CTL_ACTION`: usar, recargar. (La 4, `CTL_ACTION4`, es el mismo botón y nadie la lee.)
    pub const USAR: u16 = 1 << 5;
    /// `CTL_PAUSE`.
    pub const PAUSA: u16 = 1 << 6;
    /// `CTL_FREE_AIM`.
    pub const APUNTAR_LIBRE: u16 = 1 << 7;
    /// `CTL_AIM`.
    pub const APUNTAR: u16 = 1 << 8;
    /// El truco del salto (`PlayerApplyOptions`: L1, L2, R1, R2, triángulo y arriba mantenidos):
    /// `PL_CHEAT_JUMP`.
    pub const TRUCO_SALTO: u16 = 1 << 4;
    /// El truco del daño (`PlayerApplyOptions`: L1, L2, R1, R2, equis y abajo mantenidos):
    /// `PL_CHEAT_DAMAGE`.
    pub const TRUCO_DANO: u16 = 1 << 9;

    // De desarrollo.

    /// Entrar o salir del modo vuelo: sin gravedad ni choques, como la cámara libre del visor.
    pub const VOLAR: u16 = 1 << 10;
    /// Pasar las entidades animadas a su siguiente animación.
    pub const SIGUIENTE_ANIMACION: u16 = 1 << 11;
    /// Volver al punto de inicio.
    pub const REINICIAR: u16 = 1 << 12;
    /// En vuelo, subir (−Y).
    pub const SUBIR: u16 = 1 << 13;
    /// En vuelo, bajar (+Y).
    pub const BAJAR: u16 = 1 << 14;
    /// En vuelo, ir 4 veces más rápido.
    pub const RAPIDO: u16 = 1 << 15;
}

/// El comando de un jugador para un paso.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Comando {
    /// Acciones mantenidas ([`accion`]); las pulsadas en este paso las deduce la simulación comparando
    /// con el comando anterior, como `CtlActionPressed` con `g_PadPrevButtons`.
    pub acciones: u16,
    /// Adelante (+) o atrás (−), −127…127 (`AXIS_WALK`). ±127 es un botón, con la aceleración del
    /// control digital; lo de en medio, un stick (al tope, ±126: [`crate::mando::STICK_MAX`]). Lo
    /// mismo en los otros tres ejes.
    pub andar: i8,
    /// Derecha (+) o izquierda (−), −127…127 (`AXIS_STRAFE`).
    pub lateral: i8,
    /// Girar a la derecha (+) o a la izquierda (−), −127…127 (`AXIS_YAW`).
    pub girar: i8,
    /// Mirar hacia arriba (+) o hacia abajo (−), −127…127 (`AXIS_PITCH`).
    pub mirar: i8,
    /// Giro a la derecha en este paso, en ángulo 16.16, que se suma al de `girar`: el del ratón.
    pub guinada: i32,
    /// Giro hacia arriba en este paso, en ángulo 16.16, que se suma al de `mirar`: el del ratón.
    pub cabeceo: i32,
}

/// Los botones del mando (`PAD_*`, 1 pulsado) que leen los disparadores de botones de los programas
/// de animación.
pub mod boton {
    pub const L2: u32 = 0x1;
    pub const R2: u32 = 0x2;
    pub const TRIANGULO: u32 = 0x10;
    pub const CIRCULO: u32 = 0x20;
    pub const CRUZ: u32 = 0x40;
    pub const CUADRADO: u32 = 0x80;
    pub const L3: u32 = 0x200;
}

impl Comando {
    /// Los botones que darían sus acciones con el esquema de control de serie (el 1 de
    /// `CtlLoadScheme`), que es el único: X dispara, triángulo salta, círculo cambia de arma, L2
    /// agacha, cuadrado usa, R2 apunta y L3 centra la mira. Los ejes no dan botones.
    pub fn botones(&self) -> u32 {
        let a = self.acciones;
        let b = |accion: u16, boton: u32| if a & accion != 0 { boton } else { 0 };
        b(accion::DISPARAR, boton::CRUZ)
            | b(accion::SALTAR, boton::TRIANGULO)
            | b(accion::ENFUNDAR, boton::CIRCULO)
            | b(accion::AGACHARSE, boton::L2)
            | b(accion::USAR, boton::CUADRADO)
            | b(accion::APUNTAR, boton::R2)
            | b(accion::APUNTAR_LIBRE, boton::L3)
    }

    /// Si mantiene la acción `a`.
    pub const fn tiene(&self, a: u16) -> bool {
        self.acciones & a != 0
    }
}
