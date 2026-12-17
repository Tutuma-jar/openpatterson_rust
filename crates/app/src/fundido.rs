//! El fundido a negro de `InitNewLife` (`ScreenFade_Create(FADE_ON, 0, 0xF, 0, 0xFF…, 0…)`), al
//! empezar el nivel y cada vida.

/// Pasos del fundido de `InitNewLife` hasta que se borra: 15 pasos de color y el que lo borra
/// (`ScreenFade_Update`, fade.c:12-52).
pub const NEGRO_VIDA: u8 = 0xF + 1;

/// El fundido de `InitNewLife`. En LEVEL la primitiva no recibe el color hasta el último paso, en el
/// que con `hold` 0 también se borra: se ve con el color inicial, 0xFF, que resta blanco (negro), desde
/// que se crea hasta que se borra en su paso 16.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FundidoVida(u8);

impl FundidoVida {
    /// Recién creado (`InitNewLife`).
    pub const fn nuevo() -> Self {
        Self(NEGRO_VIDA)
    }

    /// El de la vida con que empieza el nivel: con varios jugadores no hay (el `InitNewLife` de LEVEL2P
    /// no crea el fundido, src/level2p/main_loop.c:396).
    pub fn al_empezar(jugadores: usize) -> Self {
        if jugadores > 1 {
            Self::default()
        } else {
            Self::nuevo()
        }
    }

    /// Un paso (`ScreenFade_Update`).
    pub fn paso(&mut self) {
        self.0 = self.0.saturating_sub(1);
    }

    /// Sigue en la lista de objetos (`ScreenFade_Find`).
    pub const fn vivo(&self) -> bool {
        self.0 > 0
    }

    /// Lo que resta en la pantalla mientras se dibuja.
    pub fn color(&self) -> Option<u8> {
        self.vivo().then_some(0xFF)
    }
}
