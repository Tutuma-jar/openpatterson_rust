//! La imagen fija de carga de la shell (`Shell_ShowStill`, `Still_DrawFrame`, `shell_main.c`): entra
//! con un fundido que resta, se queda mientras carga con su barra creciendo y sale con otro fundido.
//!
//! Cada fotograma de `Still_DrawFrame` acaba en `VSync(2)`: un paso. El fundido es un cuadro que resta
//! (`GetTPage(0, 2, …)`) encima de todo. En la carga no se dibuja nada: la barra se pinta con
//! `ClearImage` sobre la imagen que ya está en pantalla.

/// Lo que resta el fundido de entrada en cada paso (paso 0: de 0x80 a 2 de 0x15 en 0x15 y el último
/// otra vez).
const ENTRA: [u8; 8] = [0x80, 0x6B, 0x56, 0x41, 0x2C, 0x17, 0x02, 0x02];
/// Lo que resta el fundido de salida (paso 1: de 0 a 0x7E de 0x15 en 0x15) con la imagen dibujada
/// cada vez.
const SALE: [u8; 7] = [0x00, 0x15, 0x2A, 0x3F, 0x54, 0x69, 0x7E];
/// Lo mismo sin la imagen (al volver de un nivel, sobre la de fin que se quedó en los dos búferes): cada
/// búfer acumula lo que se le resta, uno de cada dos pasos.
const SALE_ACUMULADO: [u8; 7] = [0x00, 0x15, 0x2A, 0x54, 0x7E, 0xBD, 0xFC];

/// Pasos que se queda la imagen cargando. En el original, lo que tarda en cargarse lo que sigue (unos
/// 760 KB de `GLOBAL.RSC` y `GLOBAL2.RSC` tras el aviso legal, el nivel tras la de misión): aquí no hay
/// espera, así que se queda lo mismo que la de fin de nivel.
pub const PASOS_CARGA: u16 = 90;

/// La barra de carga (`ClearImage` en 0x8E, 0xCF, de 6 de alto): ancho de 0x18 a 0xF1 como mucho.
const BARRA_MIN: u16 = 0x18;
const BARRA_MAX: u16 = 0xF1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fase {
    Entra(u8),
    Carga(u16),
    Sale(u8),
    Hecha,
}

/// Una imagen fija en marcha.
#[derive(Debug, Clone)]
pub struct Fija {
    fase: Fase,
    /// Sale tras cargar (el aviso legal); si no, se queda hasta que lo que sigue la tape.
    sale: bool,
    acumula: bool,
    /// El color de la barra y si crece (sin crecer, se queda llena).
    barra: Option<([u8; 3], bool)>,
}

impl Fija {
    /// El aviso legal al encender (`Shell_ShowStill(0)` y `(1)` con `g_ShowLegal`): entra, se queda
    /// sin barra y sale.
    pub fn legal() -> Self {
        Self {
            fase: Fase::Entra(0),
            sale: true,
            acumula: false,
            barra: None,
        }
    }

    /// La de misión nueva o fase siguiente al dejar la shell (`Shell_Exit`): entra y se queda con la
    /// barra creciendo en `color`; LEVEL la sigue hasta llenarla.
    pub fn hacia_nivel(color: [u8; 3]) -> Self {
        Self {
            fase: Fase::Entra(0),
            sale: false,
            acumula: false,
            barra: Some((color, true)),
        }
    }

    /// La salida de la imagen de fin al volver a la shell (`Shell_ShowStill(1)` de `Shell_Init`), con
    /// la barra llena en `color`.
    pub fn hacia_shell(color: [u8; 3]) -> Self {
        Self {
            fase: Fase::Sale(0),
            sale: true,
            acumula: true,
            barra: Some((color, false)),
        }
    }

    /// El color de la barra al dejar la shell (`Shell_Exit`): más oscuro en el primer nivel de una
    /// misión y en la partida entre jugadores.
    pub fn color_hacia_nivel(primero: bool) -> [u8; 3] {
        if primero {
            [0x98, 0x50, 0x20]
        } else {
            [0xE5, 0x8A, 0x41]
        }
    }

    /// Un paso; `saltar` acaba la carga (la espera es de aquí, no del original). `true` al acabar.
    pub fn paso(&mut self, saltar: bool) -> bool {
        self.fase = match self.fase {
            Fase::Entra(k) if usize::from(k) + 1 < ENTRA.len() => Fase::Entra(k + 1),
            Fase::Entra(_) => Fase::Carga(0),
            Fase::Carga(k) if k + 1 < PASOS_CARGA && !saltar => Fase::Carga(k + 1),
            Fase::Carga(_) if self.sale => Fase::Sale(0),
            Fase::Carga(_) => Fase::Hecha,
            Fase::Sale(k) if usize::from(k) + 1 < SALE.len() => Fase::Sale(k + 1),
            Fase::Sale(_) | Fase::Hecha => Fase::Hecha,
        };
        self.fase == Fase::Hecha
    }

    /// Lo que resta el fundido ahora (0, nada).
    pub fn resta(&self) -> u8 {
        match self.fase {
            Fase::Entra(k) => ENTRA[usize::from(k)],
            Fase::Sale(k) if self.acumula => SALE_ACUMULADO[usize::from(k)],
            Fase::Sale(k) => SALE[usize::from(k)],
            Fase::Carga(_) => ENTRA[ENTRA.len() - 1],
            Fase::Hecha => 0,
        }
    }

    /// La barra (ancho y color), si se ve.
    pub fn barra(&self) -> Option<(i16, [u8; 3])> {
        let (color, crece) = self.barra?;
        let ancho = match (self.fase, crece) {
            (_, false) => BARRA_MAX,
            (Fase::Carga(k), true) => BARRA_MIN + (BARRA_MAX - BARRA_MIN) * (k + 1) / PASOS_CARGA,
            (Fase::Hecha, true) => BARRA_MAX,
            _ => return None,
        };
        Some((ancho as i16, color))
    }

    /// Lo que se dibuja encima de la imagen: la barra y el fundido.
    pub fn primitivas(&self) -> Vec<render::Prim2d> {
        let mut v = Vec::new();
        if let Some((ancho, color)) = self.barra() {
            v.push(render::Prim2d::F4 {
                xy: [
                    [0x8E, 0xCF],
                    [0x8E + ancho, 0xCF],
                    [0x8E, 0xCF + 6],
                    [0x8E + ancho, 0xCF + 6],
                ],
                color,
                blend: None,
            });
        }
        let r = self.resta();
        if r > 0 {
            v.push(render::Prim2d::F4 {
                xy: [[0, 0], [512, 0], [0, 240], [512, 240]],
                color: [r; 3],
                blend: Some(2),
            });
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_aviso_legal_entra_espera_y_sale() {
        let mut f = Fija::legal();
        assert_eq!(f.barra(), None);
        let mut restas = vec![f.resta()];
        let mut pasos = 1;
        while !f.paso(false) {
            restas.push(f.resta());
            pasos += 1;
        }
        assert_eq!(pasos, ENTRA.len() + usize::from(PASOS_CARGA) + SALE.len());
        assert_eq!(&restas[..ENTRA.len()], &ENTRA);
        assert_eq!(&restas[restas.len() - SALE.len()..], &SALE);
    }

    #[test]
    fn hacia_un_nivel_la_barra_crece_hasta_llenarse() {
        let mut f = Fija::hacia_nivel(Fija::color_hacia_nivel(true));
        assert_eq!(f.barra(), None);
        let mut anchos = Vec::new();
        while !f.paso(false) {
            if let Some((a, c)) = f.barra() {
                assert_eq!(c, [0x98, 0x50, 0x20]);
                anchos.push(a);
            }
        }
        assert_eq!(anchos.len(), usize::from(PASOS_CARGA));
        assert!(anchos.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(anchos.last(), Some(&(BARRA_MAX as i16)));
        assert_eq!(f.resta(), 0);
    }

    #[test]
    fn saltar_acaba_la_carga() {
        let mut f = Fija::hacia_nivel([0; 3]);
        for _ in 0..ENTRA.len() {
            assert!(!f.paso(true));
        }
        assert!(f.paso(true));
    }

    #[test]
    fn al_volver_se_apaga_hasta_el_negro() {
        let mut f = Fija::hacia_shell([1, 2, 3]);
        let mut restas = vec![f.resta()];
        while !f.paso(false) {
            restas.push(f.resta());
        }
        assert_eq!(restas, SALE_ACUMULADO);
        assert!(restas.windows(2).all(|w| w[0] < w[1]));
    }
}
