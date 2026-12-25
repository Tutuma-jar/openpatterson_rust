//! Cuánto se nota el tramado de la GPU de la PS1 (`tramado.wgsl`).

/// Cómo pasa el color de 8 bits por canal a la imagen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tramado {
    /// El color completo: ni puntos ni franjas.
    #[default]
    No,
    /// El patrón de la consola con menos contraste, sobre el color completo.
    Suave,
    /// Como la GPU de la PS1: su matriz de 4 × 4 y 5 bits por canal.
    Ps1,
}

impl Tramado {
    /// El modo de nombre `s`: `no`, `suave` o `ps1`.
    pub fn de_nombre(s: &str) -> Option<Self> {
        match s {
            "no" => Some(Self::No),
            "suave" => Some(Self::Suave),
            "ps1" => Some(Self::Ps1),
            _ => None,
        }
    }

    /// Qué parte del camino va del color completo (0) al de la consola (1).
    pub(crate) fn fuerza(self) -> f32 {
        match self {
            Self::No => 0.0,
            Self::Suave => 0.4,
            Self::Ps1 => 1.0,
        }
    }

    /// `tramado.wgsl` con su constante `FUERZA`.
    pub(crate) fn wgsl(self) -> String {
        format!(
            "const FUERZA: f32 = {:?};\n{}",
            self.fuerza(),
            include_str!("tramado.wgsl")
        )
    }

    /// El canal de 8 bits `c` de un relleno, sin tramar, de 0 a 1: como `truncar` en `tramado.wgsl`.
    pub(crate) fn truncar(self, c: u8) -> f64 {
        let completo = (f64::from(c) / 248.0).min(1.0);
        let consola = f64::from(a_5_bits(c)) / 255.0;
        completo + (consola - completo) * f64::from(self.fuerza())
    }
}

/// El canal de 8 bits `c` en los 5 del búfer de la PS1, truncado, y de vuelta a 8.
pub(crate) fn a_5_bits(c: u8) -> u8 {
    (c & 0xF8) | (c >> 5)
}
