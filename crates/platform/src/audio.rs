//! Salida de audio: un flujo estéreo que rellena la aplicación.
//!
//! La aplicación da una función que rellena muestras `f32` estéreo entrelazadas (izquierda, derecha)
//! a la frecuencia de [`Audio::frecuencia`]. En escritorio la llama el hilo de audio del sistema
//! (cpal); en el navegador, [`Audio::bombear`] desde el bucle, que encola búferes en un
//! `AudioContext` un poco por delante de lo que suena. El navegador no deja sonar hasta que el
//! usuario toca la página: el contexto se reanuda en la primera pulsación o tecla.

/// Rellena `muestras` (estéreo entrelazado) con lo que suena a continuación.
pub type Relleno = Box<dyn FnMut(&mut [f32]) + Send>;

/// La salida de audio abierta. Al soltarla, calla.
pub struct Audio {
    frecuencia: u32,
    #[cfg(not(target_arch = "wasm32"))]
    _flujo: cpal::Stream,
    #[cfg(target_arch = "wasm32")]
    web: web::Salida,
}

impl Audio {
    /// La frecuencia de muestreo de la salida.
    pub fn frecuencia(&self) -> u32 {
        self.frecuencia
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Audio {
    /// Abre la salida por defecto del sistema. `None` si no hay o no se puede abrir.
    pub fn abrir(mut relleno: Relleno) -> Option<Audio> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

        let dispositivo = cpal::default_host().default_output_device()?;
        let soportada = dispositivo
            .default_output_config()
            .map_err(|e| log::warn!("audio: sin configuración de salida: {e}"))
            .ok()?;
        let formato = soportada.sample_format();
        let config: cpal::StreamConfig = soportada.into();
        let canales = usize::from(config.channels).max(1);
        let frecuencia = config.sample_rate;
        let mut estereo = Vec::new();
        // Rellena en estéreo y lo pasa a los canales de la salida (mono, la media; más de dos, los
        // dos primeros y el resto en silencio).
        let mut mezclar = move |n: usize, poner: &mut dyn FnMut(usize, f32)| {
            estereo.resize(n * 2, 0.0);
            relleno(&mut estereo);
            for k in 0..n {
                let (l, r) = (estereo[2 * k], estereo[2 * k + 1]);
                if canales == 1 {
                    poner(k, (l + r) * 0.5);
                } else {
                    for c in 0..canales {
                        poner(k * canales + c, [l, r].get(c).copied().unwrap_or(0.0));
                    }
                }
            }
        };
        let error = |e| log::warn!("audio: {e}");
        let flujo = match formato {
            cpal::SampleFormat::F32 => dispositivo.build_output_stream(
                config,
                move |d: &mut [f32], _: &_| {
                    let n = d.len() / canales;
                    mezclar(n, &mut |i, v| d[i] = v);
                },
                error,
                None,
            ),
            cpal::SampleFormat::I16 => dispositivo.build_output_stream(
                config,
                move |d: &mut [i16], _: &_| {
                    let n = d.len() / canales;
                    mezclar(n, &mut |i, v| d[i] = (v.clamp(-1.0, 1.0) * 32767.0) as i16);
                },
                error,
                None,
            ),
            cpal::SampleFormat::U16 => dispositivo.build_output_stream(
                config,
                move |d: &mut [u16], _: &_| {
                    let n = d.len() / canales;
                    mezclar(n, &mut |i, v| {
                        d[i] = ((v.clamp(-1.0, 1.0) * 32767.0) as i32 + 32768) as u16
                    });
                },
                error,
                None,
            ),
            otro => {
                log::warn!("audio: formato de salida no admitido: {otro:?}");
                return None;
            }
        };
        let flujo = flujo
            .map_err(|e| log::warn!("audio: no se puede abrir la salida: {e}"))
            .ok()?;
        flujo
            .play()
            .map_err(|e| log::warn!("audio: no arranca: {e}"))
            .ok()?;
        log::info!("audio: {frecuencia} Hz, {canales} canales, {formato:?}");
        Some(Audio {
            frecuencia,
            _flujo: flujo,
        })
    }

    /// En escritorio no hace nada: rellena el hilo de audio.
    pub fn bombear(&mut self) {}
}

#[cfg(target_arch = "wasm32")]
impl Audio {
    /// Crea el `AudioContext`. `None` si el navegador no lo tiene.
    pub fn abrir(relleno: Relleno) -> Option<Audio> {
        let web = web::Salida::new(relleno)?;
        Some(Audio {
            frecuencia: web.frecuencia(),
            web,
        })
    }

    /// Encola lo que falte para ir [`web::ADELANTO`] segundos por delante de lo que suena.
    pub fn bombear(&mut self) {
        self.web.bombear();
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use web_sys::{AudioContext, AudioContextState};

    use super::Relleno;

    /// Segundos de audio encolados por delante.
    pub const ADELANTO: f64 = 0.12;
    /// Muestras por búfer encolado.
    const BLOQUE: usize = 1024;

    pub struct Salida {
        ctx: AudioContext,
        relleno: Relleno,
        siguiente: f64,
        estereo: Vec<f32>,
        canal: Vec<f32>,
    }

    impl Salida {
        pub fn new(relleno: Relleno) -> Option<Salida> {
            let ctx = AudioContext::new()
                .map_err(|e| log::warn!("audio: sin AudioContext: {e:?}"))
                .ok()?;
            // El navegador lo deja suspendido hasta que el usuario hace algo en la página.
            if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
                let c = ctx.clone();
                let reanudar = Closure::<dyn FnMut()>::new(move || {
                    if c.state() != AudioContextState::Running {
                        let _ = c.resume();
                    }
                });
                for ev in ["pointerdown", "keydown", "touchstart"] {
                    let _ =
                        doc.add_event_listener_with_callback(ev, reanudar.as_ref().unchecked_ref());
                }
                reanudar.forget();
            }
            Some(Salida {
                ctx,
                relleno,
                siguiente: 0.0,
                estereo: Vec::new(),
                canal: Vec::new(),
            })
        }

        pub fn frecuencia(&self) -> u32 {
            self.ctx.sample_rate() as u32
        }

        pub fn bombear(&mut self) {
            if self.ctx.state() != AudioContextState::Running {
                return;
            }
            let ahora = self.ctx.current_time();
            if self.siguiente < ahora {
                self.siguiente = ahora + 0.02;
            }
            let frecuencia = self.ctx.sample_rate();
            while self.siguiente < ahora + ADELANTO {
                self.estereo.resize(BLOQUE * 2, 0.0);
                (self.relleno)(&mut self.estereo);
                let Ok(b) = self.ctx.create_buffer(2, BLOQUE as u32, frecuencia) else {
                    return;
                };
                for c in 0..2 {
                    self.canal.clear();
                    self.canal
                        .extend(self.estereo.iter().skip(c).step_by(2).copied());
                    let _ = b.copy_to_channel(&self.canal, c as i32);
                }
                let Ok(fuente) = self.ctx.create_buffer_source() else {
                    return;
                };
                fuente.set_buffer(Some(&b));
                let _ = fuente.connect_with_audio_node(&self.ctx.destination());
                let _ = fuente.start_with_when(self.siguiente);
                self.siguiente += BLOQUE as f64 / f64::from(frecuencia);
            }
        }
    }
}
