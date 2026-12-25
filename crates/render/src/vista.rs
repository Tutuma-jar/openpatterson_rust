//! Las vistas de un fotograma: una a pantalla entera o, en la pantalla partida de LEVEL2P (`DrawFrame`,
//! level2p/display.c:131-182), una franja por jugador, de arriba abajo.

use crate::{Frame, Prim2d};

/// Un rectángulo de la superficie, en píxeles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub ancho: u32,
    pub alto: u32,
}

impl Rect {
    /// La franja `k` de las `n` en que se parte una superficie de `size` píxeles, de arriba abajo.
    pub fn franja(size: (u32, u32), k: u32, n: u32) -> Self {
        let n = n.max(1);
        let corte = |k: u32| (u64::from(size.1) * u64::from(k) / u64::from(n)) as u32;
        let y = corte(k);
        Self {
            x: 0,
            y,
            ancho: size.0,
            alto: corte(k + 1) - y,
        }
    }

    /// Sin ningún píxel (una ventana de una línea de alto partida en dos).
    pub fn vacio(&self) -> bool {
        self.ancho == 0 || self.alto == 0
    }
}

/// Lo que se ve en una franja: el mundo desde su cámara y, encima, su HUD, en los píxeles de su parte
/// de la pantalla del original (512 × 240 entre el número de vistas).
#[derive(Clone, Copy)]
pub struct Vista<'a> {
    pub frame: &'a Frame<'a>,
    pub hud: &'a [Prim2d],
}

/// Dónde se dibuja una vista: la franja `k` de las `n` en que se parte una superficie de `size` píxeles.
#[derive(Clone, Copy)]
pub(crate) struct Franja {
    pub size: (u32, u32),
    pub k: u32,
    pub n: u32,
}

impl Franja {
    pub fn rect(&self) -> Rect {
        Rect::franja(self.size, self.k, self.n)
    }

    /// De píxeles de la superficie a la pantalla del original (512 × 240), para tramar el mundo: escala y origen en
    /// x y en y. La franja lleva 240 / `n` líneas de alto y, en su centro, la columna 256; en pantalla ancha, las
    /// columnas siguen a los lados. Coincide con la del HUD ([`crate::HudViewport::trama`]) si cabe el 4:3.
    pub fn trama(&self) -> [f32; 4] {
        let rect = self.rect();
        let lineas = 240.0 / self.n.max(1) as f32;
        let ey = lineas / rect.alto.max(1) as f32;
        // Un píxel del original mide 4/3 · 240/512 de ancho por uno de alto.
        let ex = ey * 512.0 * 3.0 / (240.0 * 4.0);
        let centro = rect.x as f32 + rect.ancho as f32 / 2.0;
        // Cada franja tiene su origen, y 240 / n es múltiplo de 4: no hace falta sumar las de encima.
        [ex, ey, 256.0 - centro * ex, -(rect.y as f32) * ey]
    }
}
