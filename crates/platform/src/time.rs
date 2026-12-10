//! Tiempo multiplataforma y el bucle de lógica a paso fijo.
//!
//! El original corre la lógica a 30 Hz: `Frame_Sync` espera dos VSync NTSC entre fotogramas y `MainLoop`
//! hace `g_FramesBehind + 1` pasos, con `g_FramesBehind` recortado a 3 (decomp: `docs/motor/arranque.md`,
//! «Un fotograma del nivel» y «Espera al VSync»). Aquí la lógica avanza al mismo ritmo y el dibujo va
//! aparte, a la frecuencia de la pantalla, interpolando con [`Steps::alpha`].

use std::time::Duration;

pub use web_time::Instant;

/// Tercios de nanosegundo por paso de lógica.
///
/// Un paso son dos VSync NTSC: 2 × 1001/60000 s = 1001/30000 s = 33 366 666,6… ns. En tercios de
/// nanosegundo es exacto (100 100 000) y el acumulador no deriva con el tiempo.
const TICK_THIRDS_NS: u64 = 100_100_000;

/// Pasos de lógica por segundo (≈ 29,97).
pub const TICKS_PER_SECOND: f64 = 30_000.0 / 1001.0;

/// Duración de un paso de lógica, redondeada al nanosegundo.
pub const TICK: Duration = Duration::from_nanos(TICK_THIRDS_NS.div_ceil(3));

/// Pasos de lógica que se hacen como mucho en un fotograma: el que toca más 3 de retraso
/// (decomp: `MainLoop`, `g_FramesBehind` recortado a 3). Si el fotograma tarda más, el resto se pierde
/// y el juego va más lento en vez de acelerarse para recuperar.
pub const MAX_STEPS_PER_FRAME: u32 = 4;

/// Lo que toca hacer en un fotograma.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Steps {
    /// Pasos de lógica que hay que ejecutar ahora.
    pub count: u32,
    /// Fracción del paso siguiente ya transcurrida, en `[0, 1)`: cuánto interpolar entre el estado
    /// anterior y el actual al dibujar.
    pub alpha: f32,
}

/// Acumulador del bucle a paso fijo.
#[derive(Debug, Default, Clone)]
pub struct FixedStep {
    /// Tiempo pendiente, en tercios de nanosegundo.
    acc: u64,
}

impl FixedStep {
    pub fn new() -> Self {
        Self::default()
    }

    /// Suma el tiempo transcurrido desde el fotograma anterior y dice cuántos pasos tocan.
    pub fn advance(&mut self, elapsed: Duration) -> Steps {
        let thirds = u64::try_from(elapsed.as_nanos().saturating_mul(3)).unwrap_or(u64::MAX);
        self.acc = self.acc.saturating_add(thirds);

        let pending = self.acc / TICK_THIRDS_NS;
        let count = if pending > u64::from(MAX_STEPS_PER_FRAME) {
            // Como el original: los pasos de más se descartan, solo se conserva la fracción.
            self.acc %= TICK_THIRDS_NS;
            MAX_STEPS_PER_FRAME
        } else {
            self.acc -= pending * TICK_THIRDS_NS;
            pending as u32
        };

        Steps {
            count,
            alpha: (self.acc as f64 / TICK_THIRDS_NS as f64) as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_paso_exacto() {
        let mut fs = FixedStep::new();
        // 1001/30000 s no es un número entero de ns: con 33 366 667 ns sobra menos de un ns.
        let s = fs.advance(TICK);
        assert_eq!(s.count, 1);
        assert!(s.alpha < 1e-6);
    }

    #[test]
    fn menos_de_un_paso_no_avanza() {
        let mut fs = FixedStep::new();
        let s = fs.advance(TICK / 2);
        assert_eq!(s.count, 0);
        assert!((s.alpha - 0.5).abs() < 1e-3);
    }

    #[test]
    fn los_restos_se_acumulan() {
        let mut fs = FixedStep::new();
        // Tres fotogramas de 22,3 ms (dos tercios de paso y algo) = 2 pasos.
        let counts: Vec<u32> = (0..3)
            .map(|_| fs.advance(Duration::from_micros(22_300)).count)
            .collect();
        assert_eq!(counts, [0, 1, 1]);
    }

    #[test]
    fn un_segundo_son_30000_entre_1001_pasos() {
        let mut fs = FixedStep::new();
        // 1001 s exactos en fotogramas de 1/60 s ≈ 30 000 pasos, sin deriva.
        let frame = Duration::from_nanos(1_000_000_000 / 60);
        let mut total = 0u64;
        let mut elapsed = Duration::ZERO;
        let target = Duration::from_secs(1001);
        while elapsed + frame <= target {
            total += u64::from(fs.advance(frame).count);
            elapsed += frame;
        }
        total += u64::from(fs.advance(target - elapsed).count);
        assert_eq!(total, 30_000);
    }

    #[test]
    fn tope_de_pasos_por_fotograma() {
        let mut fs = FixedStep::new();
        let s = fs.advance(TICK * 10 + TICK / 4);
        assert_eq!(s.count, MAX_STEPS_PER_FRAME);
        // Se conserva solo la fracción: el siguiente fotograma corto no recupera pasos perdidos.
        assert!((s.alpha - 0.25).abs() < 1e-3);
        assert_eq!(fs.advance(Duration::from_millis(1)).count, 0);
    }

    #[test]
    fn ritmo_aproximado() {
        assert!((TICKS_PER_SECOND - 29.97).abs() < 0.01);
        assert_eq!(TICK.as_nanos(), 33_366_667);
    }
}
