//! Lo que suena: las voces de los sonidos que pide el mundo, como la SPU del original (`sound.c`,
//! `docs/motor/sonido.md` del decomp).
//!
//! Cada paso, los sonidos nuevos del mundo ([`sim::Mundo::sonidos`]) toman una de las 23 voces libres
//! (sin ninguna, no suenan) con su muestra decodificada del banco del nivel y su tono, y todas las
//! voces ajustan su volumen por lado según dónde están respecto al jugador propio
//! (`Sound_CalcVolume`). El hilo de audio mezcla las voces con esos volúmenes. El azar del tono y del
//! volumen es cosmético: lo pone aquí un generador propio, fuera de la simulación.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use game::nivel::Nivel;
use render::Camera;
use sim::entidad::Handle;
use sim::rand::Rand;
use sim::sonido::{Sonido, voz};

/// Voces de la SPU que usan los sonidos (la 0 queda fuera).
const VOCES: usize = 23;
/// Las voces de los efectos de la shell: las 12 últimas, de la 12 a la 23 de la SPU (`Sfx_AllocVoice`).
const VOCES_SHELL: usize = 12;
/// Pasos que suena como mucho una voz que no está en bucle.
const PASOS_MAX: u32 = 351;
/// Volumen de efectos de las opciones (`g_LevelParams.sound = sfxVolume · 0x2A`; por defecto, 4:
/// `Opts_SetDefaults`).
const VOLUMEN_EFECTOS: i32 = 4 * 0x2A;
/// Volumen de la música con el de las opciones por defecto, 4 (`Music_KeyOn`).
const VOLUMEN_MUSICA: f32 = 0x3000 as f32 / VOL_SPU;
/// Frecuencia de la música (tono 0x800).
const HZ_MUSICA: f64 = 22_050.0;
/// Volumen máximo de una voz de la SPU.
const VOL_SPU: f32 = 0x3FFF as f32;
/// Frecuencia de una muestra a tono 0x1000.
const HZ_SPU: f64 = 44_100.0;

/// Una voz tal como la mezcla el hilo de audio.
#[derive(Clone)]
struct VozAudio {
    pcm: Arc<[i16]>,
    /// Por dónde va (en muestras) y cuánto avanza por muestra de salida.
    cursor: f64,
    avance: f64,
    bucle: bool,
    /// Volumen por lado (0–1) al que se llega y el que lleva, que se acerca poco a poco.
    meta: [f32; 2],
    actual: [f32; 2],
    /// La muestra se acabó: la voz queda libre.
    acabada: bool,
}

/// Lo que comparte el hilo de audio.
#[derive(Default)]
struct Mezcla {
    voces: Vec<Option<VozAudio>>,
    /// La música (la voz 0), en bucle.
    musica: Option<VozAudio>,
    /// En pausa: todo calla y se queda donde estaba (`g_PauseVoicesMuted`, `g_PauseStreams`).
    pausa: bool,
    /// El audio que llega por trozos (el XA de los vídeos).
    flujo: Option<Flujo>,
}

/// Audio estéreo que llega por trozos y se remuestrea a la salida.
#[derive(Default)]
struct Flujo {
    /// Muestras intercaladas (izquierda, derecha) por sonar.
    muestras: VecDeque<i16>,
    /// Entre el primer par y el segundo (0–1) y cuánto avanza por muestra de salida.
    cursor: f64,
    avance: f64,
}

impl Flujo {
    fn rellenar(&mut self, salida: &mut [f32]) {
        for par in salida.chunks_exact_mut(2) {
            while self.cursor >= 1.0 && self.muestras.len() >= 4 {
                self.muestras.drain(..2);
                self.cursor -= 1.0;
            }
            if self.muestras.len() < 4 {
                return;
            }
            let f = self.cursor as f32;
            for (c, s) in par.iter_mut().enumerate() {
                let a = f32::from(self.muestras[c]);
                let b = f32::from(self.muestras[2 + c]);
                *s += (a + (b - a) * f) / 32768.0;
            }
            self.cursor += self.avance;
        }
    }
}

impl Mezcla {
    fn rellenar(&mut self, salida: &mut [f32]) {
        salida.fill(0.0);
        if self.pausa {
            return;
        }
        if let Some(f) = &mut self.flujo {
            f.rellenar(salida);
        }
        let n = salida.len() / 2;
        for v in self.voces.iter_mut().chain([&mut self.musica]).flatten() {
            if v.acabada || v.pcm.is_empty() {
                continue;
            }
            let largo = v.pcm.len() as f64;
            for k in 0..n {
                if v.cursor >= largo {
                    if v.bucle {
                        v.cursor %= largo;
                    } else {
                        v.acabada = true;
                        break;
                    }
                }
                let i = v.cursor as usize;
                let f = (v.cursor - i as f64) as f32;
                let a = f32::from(v.pcm[i]);
                let b = f32::from(*v.pcm.get(i + 1).unwrap_or(&v.pcm[i]));
                let m = (a + (b - a) * f) / 32768.0;
                for c in 0..2 {
                    v.actual[c] += (v.meta[c] - v.actual[c]) * 0.002;
                    salida[2 * k + c] += m * v.actual[c];
                }
                v.cursor += v.avance;
            }
        }
        for s in salida.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
    }
}

/// Una voz vista desde el juego: lo que hace falta para su volumen.
#[derive(Clone, Copy)]
struct Voz {
    emisor: Option<Handle>,
    pos: [i32; 3],
    /// Volumen 8.16 (hasta 0xFF0000), curva de distancia y banderas.
    volumen: i32,
    alcance: u8,
    banderas: u8,
    bucle: bool,
    /// La voz en bucle de un guion: calla cuando la simulación la quita.
    bucle_guion: i32,
    edad: u32,
    /// Lo que se pidió: una voz en bucle vuelve a sonar con ello al acabar la muestra.
    pedido: Sonido,
}

/// Las muestras de un banco: decodificadas la primera vez que suenan, y su tono.
#[derive(Default)]
struct Banco {
    pcm: Vec<Option<Arc<[i16]>>>,
    tonos: Vec<u16>,
}

/// La salida de sonido de la aplicación.
pub struct Sonidos {
    audio: Option<platform::audio::Audio>,
    mezcla: Arc<Mutex<Mezcla>>,
    voces: Vec<Option<Voz>>,
    bancos: Vec<Banco>,
    rand: Rand,
    /// La música ya se ha pedido (`g_MusicActivated`).
    pub con_musica: bool,
    /// La música del nivel ya decodificada, para volver a empezarla en la vida nueva.
    pista: Option<Arc<[i16]>>,
    /// Sonidos que no vienen del mundo (el trueno), para el paso siguiente.
    pendientes: Vec<sim::sonido::Sonido>,
}

impl Sonidos {
    /// Abre la salida de audio; sin ella, todo sigue igual en silencio.
    pub fn new() -> Self {
        let mezcla = Arc::new(Mutex::new(Mezcla {
            voces: vec![None; VOCES],
            musica: None,
            pausa: false,
            flujo: None,
        }));
        let m = Arc::clone(&mezcla);
        let audio = platform::audio::Audio::abrir(Box::new(move |s| match m.lock() {
            Ok(mut m) => m.rellenar(s),
            Err(_) => s.fill(0.0),
        }));
        if audio.is_none() {
            log::warn!("sin salida de audio: el juego sigue en silencio");
        }
        Self {
            audio,
            mezcla,
            voces: vec![None; VOCES],
            bancos: Vec::new(),
            rand: Rand::new(0x50_4E44),
            con_musica: false,
            pista: None,
            pendientes: Vec::new(),
        }
    }

    /// Calla todo, música incluida (`InitNewLife`); la pista del nivel se guarda para [`Self::reanudar`].
    pub fn callar(&mut self) {
        self.voces.fill(None);
        self.con_musica = false;
        if let Ok(mut m) = self.mezcla.lock() {
            m.voces.fill(None);
            m.musica = None;
        }
    }

    /// Empieza un flujo estéreo de `hz` muestras por segundo (el audio de un vídeo); `None` lo quita.
    pub fn flujo(&mut self, hz: Option<u32>) {
        let salida = self.audio.as_ref().map_or(48_000, |a| a.frecuencia());
        if let Ok(mut m) = self.mezcla.lock() {
            m.flujo = hz.map(|hz| Flujo {
                avance: f64::from(hz) / f64::from(salida),
                ..Default::default()
            });
        }
    }

    /// Empieza el flujo a `hz` si no estaba ya en marcha.
    pub fn empezar_flujo(&mut self, hz: u32) {
        let falta = self
            .mezcla
            .lock()
            .map(|m| m.flujo.is_none())
            .unwrap_or(false);
        if falta {
            self.flujo(Some(hz));
        }
    }

    /// Añade al flujo muestras intercaladas (izquierda, derecha).
    pub fn meter(&mut self, pcm: &[i16]) {
        if let Ok(mut m) = self.mezcla.lock()
            && let Some(f) = &mut m.flujo
        {
            f.muestras.extend(pcm);
        }
    }

    /// Pone `volumen` (0–1) a los dos lados de las voces que suenan (`SsUtSetVVol` de
    /// `Snd_ApplyOptions`).
    pub fn volumen_voces(&mut self, volumen: f32) {
        if let Ok(mut m) = self.mezcla.lock() {
            for v in m.voces.iter_mut().flatten() {
                v.meta = [volumen; 2];
                v.actual = [volumen; 2];
            }
        }
    }

    /// Calla o vuelve a sonar todo sin perder por dónde iba (la pausa).
    pub fn pausar(&mut self, pausa: bool) {
        if let Ok(mut m) = self.mezcla.lock() {
            m.pausa = pausa;
        }
    }

    /// Vuelve a empezar la música del nivel si ya se decodificó; si no, `false`.
    pub fn reanudar(&mut self) -> bool {
        match self.pista.clone() {
            Some(p) => {
                self.empezar(p);
                true
            }
            None => false,
        }
    }

    /// Calla todo, música incluida, y toma los bancos de `nivel`.
    pub fn nivel(&mut self, nivel: &Nivel) {
        self.pista = None;
        self.voces.fill(None);
        self.con_musica = false;
        if let Ok(mut m) = self.mezcla.lock() {
            m.voces.fill(None);
            m.musica = None;
        }
        self.bancos = nivel
            .bancos
            .iter()
            .map(|b| Banco {
                pcm: vec![None; b.vags.len()],
                tonos: (0..b.vags.len())
                    .map(|k| b.tone_pitch(k, &nivel.tablas.vab_pitch))
                    .collect(),
            })
            .collect();
    }

    /// Pide un sonido que no viene del mundo; suena en el paso siguiente.
    pub fn pedir(&mut self, s: sim::sonido::Sonido) {
        self.pendientes.push(s);
    }

    /// Un efecto suelto (los de la shell, `Sfx_KeyOn`): `pcm` a `tono` de la SPU (0x1000, 44 100 Hz)
    /// con `volumen` (0–1) a los dos lados, en la primera voz libre de las de la shell
    /// (`Sfx_AllocVoice`); sin ninguna, no suena. Con `bucle`, la muestra entera se repite hasta que
    /// la voz se quite. Da la voz (`g_SfxLastVoice`).
    pub fn efecto(
        &mut self,
        pcm: Arc<[i16]>,
        tono: f64,
        volumen: f32,
        bucle: bool,
    ) -> Option<usize> {
        let audio = self.audio.as_ref()?;
        let avance = tono / f64::from(0x1000) * HZ_SPU / f64::from(audio.frecuencia());
        let mut m = self.mezcla.lock().ok()?;
        let k = (VOCES - VOCES_SHELL..VOCES)
            .find(|&k| self.voces[k].is_none() && m.voces[k].as_ref().is_none_or(|v| v.acabada))?;
        m.voces[k] = Some(VozAudio {
            pcm,
            cursor: 0.0,
            avance,
            bucle,
            meta: [volumen; 2],
            actual: [volumen; 2],
            acabada: false,
        });
        Some(k)
    }

    /// La voz `k` de un efecto sigue sonando (`g_VoiceStatus[k] == 1`).
    pub fn suena(&self, k: usize) -> bool {
        self.mezcla.lock().is_ok_and(|m| {
            m.voces
                .get(k)
                .is_some_and(|v| v.as_ref().is_some_and(|v| !v.acabada))
        })
    }

    /// Pone `volumen` (0–1) a los dos lados de la voz `k` (`SsUtSetVVol`).
    pub fn volumen_voz(&mut self, k: usize, volumen: f32) {
        if let Ok(mut m) = self.mezcla.lock()
            && let Some(Some(v)) = m.voces.get_mut(k)
        {
            v.meta = [volumen; 2];
            v.actual = [volumen; 2];
        }
    }

    /// Empieza la música `pcm`, en bucle (`Music_Start`).
    pub fn musica(&mut self, pcm: Vec<i16>) {
        let pcm: Arc<[i16]> = Arc::from(pcm);
        self.pista = Some(Arc::clone(&pcm));
        self.empezar(pcm);
    }

    fn empezar(&mut self, pcm: Arc<[i16]>) {
        self.con_musica = true;
        let Some(audio) = &self.audio else { return };
        let avance = HZ_MUSICA / f64::from(audio.frecuencia());
        if let Ok(mut m) = self.mezcla.lock() {
            m.musica = Some(VozAudio {
                pcm,
                cursor: 0.0,
                avance,
                bucle: true,
                meta: [VOLUMEN_MUSICA; 2],
                actual: [VOLUMEN_MUSICA; 2],
                acabada: false,
            });
        }
    }

    /// En el navegador, encola lo que va a sonar.
    pub fn bombear(&mut self) {
        if let Some(a) = &mut self.audio {
            a.bombear();
        }
    }

    /// Tras un paso del mundo: arrancan sus sonidos nuevos y cada voz ajusta su volumen según dónde
    /// está respecto al jugador `yo` (sus pies) y la mirada de `camara`.
    pub fn paso(&mut self, nivel: &Nivel, mundo: &sim::Mundo, yo: usize, camara: &Camera) {
        let Some(audio) = &self.audio else { return };
        let hz = f64::from(audio.frecuencia());
        let oyente = mundo
            .entidad_jugador(yo)
            .map(|e| [e.pos.x.0 >> 16, e.pos.y.0 >> 16, e.pos.z.0 >> 16]);
        let compartida = Arc::clone(&self.mezcla);
        let Ok(mut mezcla) = compartida.lock() else {
            return;
        };
        let mut repetir = Vec::new();
        // Las voces que acabaron, las que pasan de su tiempo y las de bucle cuyo emisor ya no está.
        for (k, v) in self.voces.iter_mut().enumerate() {
            let Some(voz) = v else { continue };
            voz.edad += 1;
            let sin_emisor = voz.emisor.is_some_and(|h| mundo.entidades.get(h).is_none())
                || (voz.bucle_guion != 0 && !mundo.bucles.contains(&voz.bucle_guion));
            let acabada = mezcla.voces[k].as_ref().is_none_or(|a| a.acabada);
            if (acabada && !voz.bucle)
                || (!voz.bucle && voz.edad >= PASOS_MAX)
                || (voz.bucle && sin_emisor)
            {
                *v = None;
                mezcla.voces[k] = None;
                continue;
            }
            // Sigue a su objeto mientras exista.
            if let Some(e) = voz.emisor.and_then(|h| mundo.entidades.get(h)) {
                voz.pos = [e.pos.x.0 >> 16, e.pos.y.0 >> 16, e.pos.z.0 >> 16];
            }
            if acabada {
                repetir.push(k);
            }
        }
        // Las voces en bucle que acabaron su muestra vuelven a sonar con lo pedido, con su azar de
        // nuevo y la curva de distancia 0 (`Sound_PlayOnVoice` desde `Sound_Update`).
        for k in repetir {
            let Some(voz) = self.voces[k] else { continue };
            let s = Sonido {
                pos: voz.pos,
                alcance: 0,
                banderas: voz.pedido.banderas & !(voz::PLANO_AL_EMPEZAR | voz::PLANO_AL_AZAR),
                ..voz.pedido
            };
            let Some(pcm) = self.muestra(nivel, &s) else {
                self.voces[k] = None;
                mezcla.voces[k] = None;
                continue;
            };
            let tono = self.tono(&s);
            self.voces[k] = Some(self.voz(&s));
            mezcla.voces[k] = Some(VozAudio::nueva(pcm, HZ_SPU * f64::from(tono) / 4096.0 / hz));
        }
        let pendientes = std::mem::take(&mut self.pendientes);
        for s in mundo.sonidos.iter().chain(&pendientes) {
            let Some(k) = self.voces.iter().position(Option::is_none) else {
                break;
            };
            let Some(pcm) = self.muestra(nivel, s) else {
                continue;
            };
            let tono = self.tono(s);
            let voz = self.voz(s);
            log::debug!(
                "voz {k}: banco {} muestra {} tono {tono:#X} ({} muestras)",
                s.banco,
                s.muestra,
                pcm.len()
            );
            self.voces[k] = Some(voz);
            mezcla.voces[k] = Some(VozAudio::nueva(pcm, HZ_SPU * f64::from(tono) / 4096.0 / hz));
        }
        for (k, v) in self.voces.iter().enumerate() {
            let (Some(voz), Some(a)) = (v, &mut mezcla.voces[k]) else {
                continue;
            };
            let [l, r] = match oyente {
                // `AnimCmd_PlaySound` con `b & 3`: el primer cálculo, plano a la cuarta parte de lo
                // pedido (al azar hasta ella con `b & 2`).
                _ if voz.edad == 0 && voz.banderas & voz::PLANO_AL_EMPEZAR != 0 => {
                    let q = voz.pedido.volumen >> 2;
                    let mut lado = || {
                        if voz.banderas & voz::PLANO_AL_AZAR == 0 {
                            q
                        } else if q != 0 {
                            ((i64::from(self.rand.rand()) * i64::from(q)) >> 15) as i32
                        } else {
                            0
                        }
                    };
                    let (l, r) = (lado(), lado());
                    [l.min(0x3FFF), r.min(0x3FFF)]
                }
                Some(o) if voz.banderas & voz::PLANO == 0 => volumen_3d(voz, o, camara),
                _ => {
                    let v = ((voz.volumen >> 10) * VOLUMEN_EFECTOS) >> 8;
                    [v, v]
                }
            };
            a.meta = [l as f32 / VOL_SPU, r as f32 / VOL_SPU];
            // Al arrancar, directamente a su volumen.
            if a.actual[0] < 0.0 {
                a.actual = a.meta;
            }
        }
    }

    /// La muestra de un sonido, decodificada la primera vez. `None` si el banco o la muestra no
    /// existen o es demasiado corta para sonar (menos de 13 bloques, `Sound_StartVoice`).
    fn muestra(&mut self, nivel: &Nivel, s: &Sonido) -> Option<Arc<[i16]>> {
        let (b, m) = (
            usize::try_from(s.banco).ok()?,
            usize::try_from(s.muestra).ok()?,
        );
        let vab = nivel.bancos.get(b)?;
        if vab.vags.get(m)?.len() / 8 < 13 {
            return None;
        }
        let banco = self.bancos.get_mut(b)?;
        let hueco = banco.pcm.get_mut(m)?;
        Some(Arc::clone(
            hueco.get_or_insert_with(|| Arc::from(vab.decode(m))),
        ))
    }

    /// El tono de la SPU del sonido: el de su muestra por el pedido, con su azar
    /// (`Sound_StartVoice`).
    fn tono(&mut self, s: &Sonido) -> u16 {
        let base = usize::try_from(s.banco)
            .ok()
            .and_then(|b| self.bancos.get(b))
            .and_then(|b| b.tonos.get(usize::try_from(s.muestra).ok()?))
            .copied()
            .unwrap_or(0x1000);
        let mut p = (i64::from(base) * i64::from(s.tono)) >> 16;
        let var = i64::from(s.tono_azar);
        let k = (p * var) >> 15;
        if k != 0 {
            p += ((p * var) >> 16) - i64::from(self.rand.rand()) % k;
        }
        (p & 0xFFFF).clamp(1, 0x3FFF) as u16
    }

    /// La voz de un sonido: su volumen con su azar (`Sound_Play`).
    fn voz(&mut self, s: &Sonido) -> Voz {
        let mut v = (i64::from(s.volumen) << 7).min(0xFF_0000);
        let azar = i64::from(s.volumen_azar);
        if azar != 0 {
            let x = v * azar;
            if x > 0 {
                v += x - i64::from(self.rand.rand()) % (2 * x);
            }
        }
        Voz {
            emisor: s.emisor,
            pos: s.pos,
            volumen: v.clamp(0, 0xFF_0000) as i32,
            alcance: s.alcance,
            banderas: s.banderas,
            bucle: s.bucle,
            bucle_guion: s.bucle_guion,
            edad: 0,
            pedido: *s,
        }
    }
}

impl VozAudio {
    /// La voz de un efecto que empieza: la muestra se toca una vez (los bucles los repite
    /// [`Sonidos::paso`]) y el volumen se pone de golpe al primer cálculo.
    fn nueva(pcm: Arc<[i16]>, avance: f64) -> Self {
        Self {
            pcm,
            cursor: 0.0,
            avance,
            bucle: false,
            meta: [0.0; 2],
            actual: [-1.0; 2],
            acabada: false,
        }
    }
}

/// `Sound_DistVolume`: entero hasta 256 de distancia y en línea recta hasta 0 a 256 + 6912 (curva
/// 0), 7936, 8960 o 9984, por el volumen de efectos.
pub fn volumen_distancia(dist: i32, alcance: u8) -> i32 {
    let dist = dist.max(0x100);
    let tramo = match alcance {
        1 => 7936,
        2 => 8960,
        3 => 9984,
        _ => 6912,
    };
    let r = ((dist - 0x100) << 0xC) / tramo;
    ((0x1000 - r).max(0) * VOLUMEN_EFECTOS) >> 7
}

/// `inl_Dist`: la distancia aproximada, el eje mayor más un cuarto de los otros dos.
fn distancia_aprox(v: [i32; 3]) -> i32 {
    let mut e = v.map(i32::abs);
    e.sort_unstable();
    e[2] + ((e[0] + e[1]) >> 2)
}

/// La matriz de la vista que usa `Sound_ToListener` (`cam->xform.m`, `Camera_BuildMatrix`): la derecha, abajo y
/// adelante de la cámara en 4.12, las filas al doble y la de abajo a 5/8 de eso. El original la saca en entero del
/// ojo, la mirada y el punto de al lado; aquí sale de la cámara con que se dibuja.
pub fn matriz_oyente(camara: &Camera) -> sim::gte::Matriz {
    let f = camara.forward();
    let abajo = camara.down();
    let derecha = abajo.cross(f);
    let fila = |v: render::glam::Vec3| v.to_array().map(|c| (c * 4096.0).round() as i32);
    // La derecha y la vertical, encogidas como en `Camera_BuildMatrix` (`Camera::escala`).
    let e = camara.escala;
    let (r, u, d) = (fila(derecha * e), fila(abajo * e), fila(f));
    [
        r.map(|c| c * 2),
        u.map(|c| (c * 5 / 8) << 1),
        d.map(|c| c * 2),
    ]
}

/// `Sound_ToListener`: la posición `pos` de una voz en los ejes de la vista `m` ([`matriz_oyente`]) desde
/// `oyente` (los pies del blanco de la cámara): la diferencia en 16 bits (`SVECTOR`) por `rtv0`, leída de los
/// IR (16 bits, saturados). Las distancias salen al doble (y a 1,25 en vertical) de las del mundo.
pub fn al_oyente(m: &sim::gte::Matriz, pos: [i32; 3], oyente: [i32; 3]) -> [i32; 3] {
    let d = std::array::from_fn(|k| pos[k].wrapping_sub(oyente[k]) as i16);
    sim::gte::aplicar_giro(m, d)
}

/// `Sound_CalcVolume` de un jugador, tras `Sound_ToListener` (`v`): el volumen por la distancia y su curva
/// (`alcance`); el reparto entre los dos lados, por la x dividida por la profundidad pasados 400; y por el volumen
/// de la voz (`volumen`, 8.16 · 128): izquierdo y derecho, sin recortar.
pub fn volumen_voz(v: [i32; 3], alcance: u8, volumen: i32) -> [i32; 2] {
    let vol = volumen_distancia(distancia_aprox(v).wrapping_abs(), alcance);
    let mut x = v[0];
    if v[2] > 400 {
        x /= v[2].abs() - 400;
    }
    let a = x.abs();
    let (l, r) = if a > 0x400 {
        if x > 0 { (0, vol) } else { (vol, 0) }
    } else {
        let mas = ((a * 2 + 0x800) * vol) / 4096;
        let menos = ((0x800 - a * 2) * vol) / 4096;
        if x >= 0 { (menos, mas) } else { (mas, menos) }
    };
    let s = volumen >> 16;
    [((l * s) / 4096) << 6, ((r * s) / 4096) << 6]
}

/// El volumen izquierdo y derecho (0–0x3FFF) de una voz con posición vista desde `oyente` mirando como
/// `camara` ([`al_oyente`] y [`volumen_voz`]), recortado a 0x3FFF (divergencia «El volumen de cada lado»).
fn volumen_3d(voz: &Voz, oyente: [i32; 3], camara: &Camera) -> [i32; 2] {
    let v = al_oyente(&matriz_oyente(camara), voz.pos, oyente);
    volumen_voz(v, voz.alcance, voz.volumen).map(|c| c.min(0x3FFF))
}

/// El audio del CD en mono (`Snd_SetCdMix(0x7F, 1)`, `DsMix`): cada lado lleva los dos canales a
/// 0x7F (de 0x80), con tope.
pub fn cd_en_mono(pcm: &mut [i16]) {
    for par in pcm.chunks_exact_mut(2) {
        let m = (i32::from(par[0]) + i32::from(par[1])) * 0x7F / 0x80;
        let m = m.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        par[0] = m;
        par[1] = m;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distancia() {
        let lleno = (0x1000 * VOLUMEN_EFECTOS) >> 7;
        assert_eq!(volumen_distancia(0, 0), lleno);
        assert_eq!(volumen_distancia(256, 3), lleno);
        assert_eq!(volumen_distancia(256 + 6912, 0), 0);
        assert_eq!(volumen_distancia(256 + 9984, 3), 0);
        assert_eq!(
            volumen_distancia(256 + 3456, 0),
            (0x800 * VOLUMEN_EFECTOS) >> 7
        );
        assert_eq!(volumen_distancia(100_000, 1), 0);
    }

    fn voz(pos: [i32; 3]) -> Voz {
        Voz {
            emisor: None,
            pos,
            volumen: 0x10000 << 7,
            alcance: 0,
            banderas: 0,
            bucle: false,
            bucle_guion: 0,
            edad: 0,
            pedido: Sonido::new(0, 0, None, sim::fijo::Vec3Fx::default(), 0x10000),
        }
    }

    #[test]
    fn distancia_aproximada() {
        assert_eq!(distancia_aprox([300, -100, 40]), 335);
        assert_eq!(distancia_aprox([0, 0, -1000]), 1000);
    }

    #[test]
    fn paneo() {
        let c = Camera::default();
        // Delante y cerca: igual por los dos lados.
        let [l, r] = volumen_3d(&voz([0, 0, 200]), [0; 3], &c);
        assert_eq!(l, r);
        assert!(l > 0);
        // Muy a la derecha y cerca: solo por la derecha.
        let [l, r] = volumen_3d(&voz([2000, 0, 0]), [0; 3], &c);
        assert_eq!(l, 0);
        assert!(r > 0);
        let [l, r] = volumen_3d(&voz([-2000, 0, 0]), [0; 3], &c);
        assert!(l > 0);
        assert_eq!(r, 0);
        // Mirando a la derecha (+X), lo que está en +X queda delante.
        let c = Camera {
            yaw: std::f32::consts::FRAC_PI_2,
            ..Camera::default()
        };
        let [l, r] = volumen_3d(&voz([2000, 0, 0]), [0; 3], &c);
        assert!((l - r).abs() <= 1 << 6);
    }

    #[test]
    fn mezcla() {
        let mut m = Mezcla {
            musica: None,
            pausa: false,
            flujo: None,
            voces: vec![Some(VozAudio {
                pcm: Arc::from(vec![16384i16; 4]),
                cursor: 0.0,
                avance: 1.0,
                bucle: false,
                meta: [1.0, 0.5],
                actual: [1.0, 0.5],
                acabada: false,
            })],
        };
        let mut s = vec![0.0; 12];
        m.rellenar(&mut s);
        assert!((s[0] - 0.5).abs() < 1e-3);
        assert!((s[1] - 0.25).abs() < 1e-3);
        assert_eq!(s[8], 0.0);
        assert!(m.voces[0].as_ref().unwrap().acabada);
    }

    #[test]
    fn el_cd_en_mono_suma_los_dos_lados_con_tope() {
        let mut pcm = [1000, -200, 30000, 30000, -128, 0];
        cd_en_mono(&mut pcm);
        assert_eq!(pcm, [793, 793, 32767, 32767, -127, -127]);
    }
}
