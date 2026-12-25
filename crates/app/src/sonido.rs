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
/// Volumen de efectos de las opciones por defecto (`g_LevelParams.sound = sfxVolume · 0x2A`, cd.c:735;
/// `sfxVolume` 4: `Opts_SetDefaults`).
const VOLUMEN_EFECTOS: i32 = 4 * 0x2A;
/// Frecuencia de la música (tono 0x800).
const HZ_MUSICA: f64 = 22_050.0;
/// Volumen máximo de una voz de la SPU.
const VOL_SPU: f32 = 0x3FFF as f32;
/// Frecuencia de una muestra a tono 0x1000.
const HZ_SPU: f64 = 44_100.0;

/// Las opciones de sonido que lee el nivel al empezar (`Level_ReadOptions`, cd.c:722-743): el volumen de
/// efectos (`g_LevelParams.sound`), el de la música (`g_GameOpts.musicVolume`, `Music_KeyOn`) y el estéreo
/// (`g_LevelParams.stereo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpcionesSonido {
    /// `sfxVolume · 0x2A` (cd.c:735).
    pub efectos: i32,
    /// `musicVolume`, 0–6.
    pub musica: u8,
    /// `sfxStatus == 0` (cd.c:739): con 1 (mono) o 2 (sin efectos en la shell), mono.
    pub estereo: bool,
}

impl Default for OpcionesSonido {
    /// Las de `Opts_SetDefaults`: volúmenes 4 y estéreo.
    fn default() -> Self {
        Self::de(4, 4, 0)
    }
}

impl OpcionesSonido {
    /// Las del progreso de la shell (`g_GameOpts.sfxVolume`, `musicVolume` y `sfxStatus`).
    pub fn de(volumen_efectos: u8, volumen_musica: u8, sfx_status: u8) -> Self {
        Self {
            efectos: i32::from(volumen_efectos) * 0x2A,
            musica: volumen_musica,
            estereo: sfx_status == 0,
        }
    }

    /// El volumen de la voz de la música (`Music_KeyOn`, music.c:122-139), de 0x3FFF.
    pub fn volumen_musica(self) -> i32 {
        match self.musica {
            1 => 0x800,
            2 => 0x1000,
            3 => 0x2000,
            4 => 0x3000,
            5 => 0x3800,
            6 => 0x3FFF,
            _ => 0,
        }
    }
}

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
    /// Empezó con la pausa abierta (los sonidos del menú): suena aunque todo lo demás calle.
    en_pausa: bool,
}

/// Lo que comparte el hilo de audio.
#[derive(Default)]
struct Mezcla {
    voces: Vec<Option<VozAudio>>,
    /// La voz 0: la música, en bucle, o el sonido de entrada de 9_4 ([`voz::APARTE`]).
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
        if !self.pausa
            && let Some(f) = &mut self.flujo
        {
            f.rellenar(salida);
        }
        let n = salida.len() / 2;
        let pausa = self.pausa;
        for v in self.voces.iter_mut().chain([&mut self.musica]).flatten() {
            // En la pausa, solo las voces que empezaron en ella.
            if v.acabada || v.pcm.is_empty() || (pausa && !v.en_pausa) {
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
    /// Pasos que le quedan al apagado pedido (`fadeOut`, `Sound_FadeOutObj`), 0 sin él, y el último
    /// volumen por lado que se le puso (el que lee `SpuGetVoiceVolume` para bajarlo).
    fundido: u8,
    lados: Option<[i32; 2]>,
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
    /// Las opciones de sonido del nivel ([`Self::opciones`]).
    opciones: OpcionesSonido,
}

impl Sonidos {
    /// Abre la salida de audio; sin ella, todo sigue igual en silencio.
    pub fn new() -> Self {
        let mezcla = Self::mezcla_vacia();
        let m = Arc::clone(&mezcla);
        let audio = platform::audio::Audio::abrir(Box::new(move |s| match m.lock() {
            Ok(mut m) => m.rellenar(s),
            Err(_) => s.fill(0.0),
        }));
        if audio.is_none() {
            log::warn!("sin salida de audio: el juego sigue en silencio");
        }
        Self::con(audio, mezcla)
    }

    /// Sin salida de audio, para las pruebas.
    #[cfg(test)]
    pub(crate) fn mudos() -> Self {
        Self::con(None, Self::mezcla_vacia())
    }

    fn mezcla_vacia() -> Arc<Mutex<Mezcla>> {
        Arc::new(Mutex::new(Mezcla {
            voces: vec![None; VOCES],
            ..Default::default()
        }))
    }

    fn con(audio: Option<platform::audio::Audio>, mezcla: Arc<Mutex<Mezcla>>) -> Self {
        Self {
            audio,
            mezcla,
            voces: vec![None; VOCES],
            bancos: Vec::new(),
            rand: Rand::new(0x50_4E44),
            con_musica: false,
            pista: None,
            pendientes: Vec::new(),
            opciones: OpcionesSonido::default(),
        }
    }

    /// Toma las opciones de sonido para los niveles que empiecen (`Level_ReadOptions`); la música que ya
    /// suena cambia de volumen con la vida nueva o la pista siguiente, como `Music_KeyOn`.
    pub fn opciones(&mut self, o: OpcionesSonido) {
        self.opciones = o;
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

    /// Calla o vuelve a sonar todo sin perder por dónde iba (la pausa): al abrirla, también los sonidos de
    /// una pausa anterior que aún suenan (`MuteVoices` calla las 24 voces).
    pub fn pausar(&mut self, pausa: bool) {
        if let Ok(mut m) = self.mezcla.lock() {
            m.pausa = pausa;
            if pausa {
                for v in m.voces.iter_mut().flatten() {
                    v.en_pausa = false;
                }
            }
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
            en_pausa: false,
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
        let volumen = self.opciones.volumen_musica() as f32 / VOL_SPU;
        if let Ok(mut m) = self.mezcla.lock() {
            m.musica = Some(VozAudio {
                pcm,
                cursor: 0.0,
                avance,
                bucle: true,
                meta: [volumen; 2],
                actual: [volumen; 2],
                acabada: false,
                en_pausa: false,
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
    /// está respecto a los `oyentes`: cada jugador que escucha en este equipo (sus pies) y su cámara
    /// ([`volumen_oyentes`]).
    pub fn paso(&mut self, nivel: &Nivel, mundo: &sim::Mundo, oyentes: &[(usize, Camera)]) {
        let Some(audio) = &self.audio else { return };
        let hz = f64::from(audio.frecuencia());
        self.paso_a(hz, nivel, mundo, oyentes);
    }

    /// [`Self::paso`] con una salida de `hz` muestras por segundo.
    fn paso_a(&mut self, hz: f64, nivel: &Nivel, mundo: &sim::Mundo, oyentes: &[(usize, Camera)]) {
        let oyentes: Vec<Oyente> = oyentes
            .iter()
            .filter_map(|(k, camara)| Oyente::new(mundo, *k, camara))
            .collect();
        let pendientes = std::mem::take(&mut self.pendientes);
        // Las muestras nuevas se decodifican antes de coger la mezcla: el hilo de audio no espera por ellas.
        for s in mundo.sonidos.iter().chain(&pendientes) {
            self.muestra(nivel, s);
        }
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
        // `Sound_FadeOutObj` (sound.c:447-459): las voces del objeto empiezan a apagarse. Va antes de
        // repetir las de bucle, como en el original, donde `Sound_PlayOnVoice` lo deshace (sound.c:427).
        for f in &mundo.fundidos {
            for v in self.voces.iter_mut().flatten() {
                if v.emisor == Some(f.emisor) {
                    v.fundido = f.pasos;
                }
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
        for (i, s) in mundo.sonidos.iter().chain(&pendientes).enumerate() {
            if s.banderas & voz::APARTE != 0 {
                // La voz 0 es la de la música: si el guion ya la ha pedido, la pisa antes de sonar
                // (`InitNewLife`, main_loop.c:403-425); y si llega después, la corta ([`Self::empezar`]).
                if !self.con_musica
                    && !mundo.guiones.musica
                    && let Some(pcm) = self.muestra(nivel, s)
                {
                    let tono = self.tono(s);
                    let v = volumen_oyentes(&self.voz(s), &oyentes, &self.opciones);
                    let mut a = VozAudio::nueva(pcm, HZ_SPU * f64::from(tono) / 4096.0 / hz);
                    a.meta = v.map(|c| c as f32 / VOL_SPU);
                    a.actual = a.meta;
                    mezcla.musica = Some(a);
                }
                continue;
            }
            let Some(k) = self.voces.iter().position(Option::is_none) else {
                break;
            };
            let Some(pcm) = self.muestra(nivel, s) else {
                continue;
            };
            let tono = self.tono(s);
            let mut voz = self.voz(s);
            // Las del objeto que sonaron en este paso antes de su `Sound_FadeOutObj` también se apagan.
            if let Some(f) = mundo
                .fundidos
                .iter()
                .rev()
                .find(|f| s.emisor == Some(f.emisor) && i < f.antes)
            {
                voz.fundido = f.pasos;
            }
            log::debug!(
                "voz {k}: banco {} muestra {} tono {tono:#X} ({} muestras)",
                s.banco,
                s.muestra,
                pcm.len()
            );
            self.voces[k] = Some(voz);
            mezcla.voces[k] = Some(VozAudio::nueva(pcm, HZ_SPU * f64::from(tono) / 4096.0 / hz));
        }
        let o = self.opciones;
        for k in 0..self.voces.len() {
            let (Some(mut voz), Some(a)) = (self.voces[k], &mut mezcla.voces[k]) else {
                continue;
            };
            let calculado = match oyentes.as_slice() {
                // Apagándose: baja desde el último volumen ([`Voz::fundido`]).
                _ if voz.fundido != 0 && voz.lados.is_some() => voz.lados.unwrap_or_default(),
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
                    let (mut l, mut r) = (lado(), lado());
                    // Por el volumen de efectos (anim_cmd.c:192-206): solo 0 casa con los múltiplos de
                    // 0x2A de `g_LevelParams.sound`.
                    match o.efectos {
                        0 => (l, r) = (0, 0),
                        1 => (l, r) = (l >> 1, r >> 1),
                        3 => (l, r) = (l << 1, r << 1),
                        _ => {}
                    }
                    [l.min(0x3FFF), r.min(0x3FFF)]
                }
                [_, ..] if voz.banderas & voz::PLANO == 0 => volumen_oyentes(&voz, &oyentes, &o),
                _ => {
                    let v = ((voz.volumen >> 10) * o.efectos) >> 8;
                    [v, v]
                }
            };
            let ([l, r], muerta) = apagar(&mut voz, calculado);
            a.meta = [l as f32 / VOL_SPU, r as f32 / VOL_SPU];
            // Al arrancar, directamente a su volumen.
            if a.actual[0] < 0.0 {
                a.actual = a.meta;
            }
            if muerta {
                // `Sound_KillVoice` al acabar el apagado.
                self.voces[k] = None;
                mezcla.voces[k] = None;
            } else {
                self.voces[k] = Some(voz);
            }
        }
    }

    /// Un sonido de la pausa ([`crate::pausa::Efecto`]): `Sound_Play` del banco 0 desde el primero de los
    /// `oyentes` (`Pause_Update`: `g_pPlayerObj`, también en LEVEL2P), en una voz libre que suena aunque la pausa calle lo demás; sin ninguna, no suena.
    pub fn efecto_pausa(
        &mut self,
        nivel: &Nivel,
        mundo: &sim::Mundo,
        oyentes: &[(usize, Camera)],
        e: crate::pausa::Efecto,
    ) {
        let Some(audio) = &self.audio else { return };
        let hz = f64::from(audio.frecuencia());
        let Some(j) = oyentes.first().and_then(|o| mundo.jugadores.get(o.0)) else {
            return;
        };
        let Some(ent) = mundo.entidades.get(j.entidad) else {
            return;
        };
        let (muestra, volumen, tono) = e.sonido();
        let s = Sonido::new(0, muestra, Some(j.entidad), ent.pos, volumen).tono(tono, 0);
        let Some(k) = self.voces.iter().position(Option::is_none) else {
            return;
        };
        let Some(pcm) = self.muestra(nivel, &s) else {
            return;
        };
        let t = self.tono(&s);
        let voz = self.voz(&s);
        let oyentes: Vec<Oyente> = oyentes
            .iter()
            .filter_map(|(k, camara)| Oyente::new(mundo, *k, camara))
            .collect();
        let [l, r] = volumen_oyentes(&voz, &oyentes, &self.opciones);
        let Ok(mut mezcla) = self.mezcla.lock() else {
            return;
        };
        let mut a = VozAudio::nueva(pcm, HZ_SPU * f64::from(t) / 4096.0 / hz);
        a.en_pausa = true;
        a.meta = [l as f32 / VOL_SPU, r as f32 / VOL_SPU];
        a.actual = a.meta;
        self.voces[k] = Some(voz);
        mezcla.voces[k] = Some(a);
    }

    /// Un paso con la pausa abierta: `Sound_Update` sigue corriendo (`MainLoop`, main_loop.c:185) con las
    /// voces calladas (`MuteVoices`). Envejecen y las que no son de bucle se cortan a los 351 pasos
    /// (sound.c:107-110); las que se apagaban acaban de apagarse y se matan (sound.c:122-138); las del menú que
    /// acaban quedan libres.
    pub fn paso_pausa(&mut self) {
        let Ok(mut mezcla) = self.mezcla.lock() else {
            return;
        };
        for (k, v) in self.voces.iter_mut().enumerate() {
            let Some(voz) = v else { continue };
            voz.edad += 1;
            let a = &mezcla.voces[k];
            let acabada = a.as_ref().is_none_or(|a| a.en_pausa && a.acabada);
            let mut fuera = acabada || (!voz.bucle && voz.edad >= PASOS_MAX);
            if !fuera && voz.fundido != 0 {
                voz.fundido -= 1;
                fuera = voz.fundido == 0;
            }
            if fuera {
                *v = None;
                mezcla.voces[k] = None;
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
            fundido: 0,
            lados: None,
        }
    }
}

/// Un paso del apagado de `voz` (`Sound_Update`, sound.c:122-138): sin él, `calculado` tal cual; con él, cada
/// lado pierde su parte `>> (fadeOut / 7 + 3)` y la cuenta baja. Apunta el volumen que queda y da si la cuenta
/// ha llegado a 0 (la voz se mata, `Sound_KillVoice`).
fn apagar(voz: &mut Voz, calculado: [i32; 2]) -> ([i32; 2], bool) {
    let mut lados = calculado;
    let mut muerta = false;
    if voz.fundido != 0 {
        let sh = u32::from(voz.fundido) / 7 + 3;
        lados = lados.map(|c| (c - (c >> sh)).max(0));
        voz.fundido -= 1;
        muerta = voz.fundido == 0;
    }
    voz.lados = Some(lados);
    (lados, muerta)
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
            en_pausa: false,
        }
    }
}

/// `Sound_DistVolume` con el volumen de efectos por defecto ([`volumen_distancia_con`]).
pub fn volumen_distancia(dist: i32, alcance: u8) -> i32 {
    volumen_distancia_con(dist, alcance, VOLUMEN_EFECTOS)
}

/// `Sound_DistVolume` (sound.c:627-649): entero hasta 256 de distancia y en línea recta hasta 0 a 256 + 6912
/// (curva 0), 7936, 8960 o 9984, por el volumen de efectos `efectos` (`g_LevelParams.sound`).
pub fn volumen_distancia_con(dist: i32, alcance: u8, efectos: i32) -> i32 {
    let dist = dist.max(0x100);
    let tramo = match alcance {
        1 => 7936,
        2 => 8960,
        3 => 9984,
        _ => 6912,
    };
    let r = ((dist - 0x100) << 0xC) / tramo;
    ((0x1000 - r).max(0) * efectos) >> 7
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
/// de la voz (`volumen`, 8.16 · 128): izquierdo y derecho, sin recortar. Con las opciones por defecto
/// ([`volumen_voz_con`]).
pub fn volumen_voz(v: [i32; 3], alcance: u8, volumen: i32) -> [i32; 2] {
    volumen_voz_con(v, alcance, volumen, &OpcionesSonido::default())
}

/// `Sound_CalcVolume` (sound.c:656-697) con las opciones `o`: el volumen de efectos y, sin estéreo, la media
/// de los dos lados en los dos (sound.c:690-693).
pub fn volumen_voz_con(v: [i32; 3], alcance: u8, volumen: i32, o: &OpcionesSonido) -> [i32; 2] {
    let vol = volumen_distancia_con(distancia_aprox(v).wrapping_abs(), alcance, o.efectos);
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
    let (l, r) = if o.estereo {
        (l, r)
    } else {
        let m = (l + r) >> 1;
        (m, m)
    };
    let s = volumen >> 16;
    [((l * s) / 4096) << 6, ((r * s) / 4096) << 6]
}

/// `Sound_CalcVolume` de LEVEL2P (sound.c:698-730), con la voz en los ejes de cada jugador: el canal
/// izquierdo es del primero y el derecho del segundo, cada uno según su distancia y a mitad de volumen. Sin
/// estéreo, el mayor en los dos.
pub fn volumen_voz_dos(
    [a, b]: [[i32; 3]; 2],
    alcance: u8,
    volumen: i32,
    o: &OpcionesSonido,
) -> [i32; 2] {
    let [mut l, mut r] = [a, b]
        .map(|v| volumen_distancia_con(distancia_aprox(v).wrapping_abs(), alcance, o.efectos) >> 1);
    if !o.estereo {
        l = l.max(r);
        r = l;
    }
    let s = volumen >> 16;
    [((l * s) / 4096) << 6, ((r * s) / 4096) << 6]
}

/// Un jugador que escucha: sus pies, en unidades, y los ejes de su vista.
struct Oyente {
    pies: [i32; 3],
    ejes: sim::gte::Matriz,
}

impl Oyente {
    /// El jugador `k` de `mundo` con su cámara, si existe.
    fn new(mundo: &sim::Mundo, k: usize, camara: &Camera) -> Option<Self> {
        let e = mundo.entidad_jugador(k)?;
        Some(Self {
            pies: [e.pos.x, e.pos.y, e.pos.z].map(|c| c.0 >> 16),
            ejes: matriz_oyente(camara),
        })
    }
}

/// El volumen izquierdo y derecho (0–0x3FFF) de una voz con posición para los que escuchan en este equipo:
/// uno solo ([`volumen_voz_con`]) o los dos de la pantalla partida ([`volumen_voz_dos`]). Recortado a 0x3FFF
/// (divergencia «El volumen de cada lado»); sin nadie, callada.
fn volumen_oyentes(voz: &Voz, oyentes: &[Oyente], o: &OpcionesSonido) -> [i32; 2] {
    let ve = |q: &Oyente| al_oyente(&q.ejes, voz.pos, q.pies);
    match oyentes {
        [] => [0; 2],
        [a] => volumen_voz_con(ve(a), voz.alcance, voz.volumen, o),
        [a, b, ..] => volumen_voz_dos([ve(a), ve(b)], voz.alcance, voz.volumen, o),
    }
    .map(|c| c.min(0x3FFF))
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

    #[test]
    fn opciones_del_nivel() {
        // `Level_ReadOptions` (cd.c:735, 739) y `Music_KeyOn` (music.c:122-139).
        let o = OpcionesSonido::de(6, 2, 1);
        assert_eq!(o.efectos, 6 * 0x2A);
        assert!(!o.estereo);
        assert_eq!(o.volumen_musica(), 0x1000);
        assert!(!OpcionesSonido::de(4, 4, 2).estereo);
        assert_eq!(OpcionesSonido::default(), OpcionesSonido::de(4, 4, 0));
        assert_eq!(OpcionesSonido::default().volumen_musica(), 0x3000);
        let musica: Vec<i32> = (0..=7)
            .map(|n| OpcionesSonido::de(4, n, 0).volumen_musica())
            .collect();
        assert_eq!(
            musica,
            [0, 0x800, 0x1000, 0x2000, 0x3000, 0x3800, 0x3FFF, 0]
        );
        // `Sound_DistVolume` por `g_LevelParams.sound`: con 0, nada.
        assert_eq!(volumen_distancia_con(0, 0, 0), 0);
        assert_eq!(
            volumen_distancia_con(0, 0, 6 * 0x2A),
            (0x1000 * 6 * 0x2A) >> 7
        );
    }

    #[test]
    fn sin_estereo_la_media_en_los_dos_lados() {
        // Muy a la derecha: en estéreo solo por la derecha; en mono, la media (sound.c:690-693).
        let v = [2000, 0, 0];
        let vol = 0x10000 << 7;
        let [l, r] = volumen_voz_con(v, 0, vol, &OpcionesSonido::de(4, 4, 0));
        assert_eq!(l, 0);
        assert!(r > 0);
        let [ml, mr] = volumen_voz_con(v, 0, vol, &OpcionesSonido::de(4, 4, 1));
        assert_eq!(ml, mr);
        let d = volumen_distancia_con(distancia_aprox(v), 0, 4 * 0x2A);
        let s = vol >> 16;
        assert_eq!(ml, (((d >> 1) * s) / 4096) << 6);
    }

    #[test]
    fn el_fundido_baja_y_mata_la_voz() {
        // `Sound_FadeOutObj(obj, 0xA)` y diez `Sound_Update` (sound.c:122-138): cada uno quita
        // `>> (fadeOut / 7 + 3)`; al llegar a 0, la voz muere.
        let mut v = voz([0, 0, 0]);
        v.fundido = 0xA;
        let mut lados = [10752, 5000];
        let mut izquierdo = Vec::new();
        for k in 0..10 {
            let (l, muerta) = apagar(&mut v, lados);
            lados = l;
            izquierdo.push(l[0]);
            assert_eq!(muerta, k == 9, "paso {k}");
        }
        assert_eq!(
            izquierdo,
            [10080, 9450, 8860, 8307, 7269, 6361, 5566, 4871, 4263, 3731]
        );
        assert_eq!(v.fundido, 0);
        // Sin fundido, el volumen calculado tal cual.
        let (l, muerta) = apagar(&mut v, [7, 8]);
        assert_eq!((l, muerta), ([7, 8], false));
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
            fundido: 0,
            lados: None,
        }
    }

    #[test]
    fn distancia_aproximada() {
        assert_eq!(distancia_aprox([300, -100, 40]), 335);
        assert_eq!(distancia_aprox([0, 0, -1000]), 1000);
    }

    fn volumen_3d(v: &Voz, pies: [i32; 3], camara: &Camera, o: &OpcionesSonido) -> [i32; 2] {
        let oyente = Oyente {
            pies,
            ejes: matriz_oyente(camara),
        };
        volumen_oyentes(v, &[oyente], o)
    }

    /// `Sound_CalcVolume` de LEVEL2P: cada canal, la distancia a un jugador a mitad de volumen, mire hacia
    /// donde mire; sin estéreo, el mayor en los dos.
    #[test]
    fn con_dos_cada_canal_es_de_un_jugador() {
        let o = OpcionesSonido::default();
        let vol = 0x10000 << 7;
        // El primero, encima de la voz; el segundo, donde queda la mitad (256 + 3456).
        let [cerca, medio, lejos] = [[0; 3], [3712, 0, 0], [0, 0, 256 + 6912]];
        let lleno = ((volumen_distancia(0, 0) >> 1) * 0x80 / 4096) << 6;
        let mitad = ((volumen_distancia(3712, 0) >> 1) * 0x80 / 4096) << 6;
        assert!(lleno > mitad && mitad > 0);
        assert_eq!(volumen_voz_dos([cerca, medio], 0, vol, &o), [lleno, mitad]);
        assert_eq!(volumen_voz_dos([medio, cerca], 0, vol, &o), [mitad, lleno]);
        assert_eq!(volumen_voz_dos([lejos, medio], 0, vol, &o), [0, mitad]);
        // El lado y la mirada no cuentan.
        assert_eq!(
            volumen_voz_dos([cerca, [-3712, 0, 0]], 0, vol, &o),
            [lleno, mitad]
        );
        let mono = OpcionesSonido::de(4, 4, 1);
        assert_eq!(volumen_voz_dos([lejos, medio], 0, vol, &mono), [mitad; 2]);
        // Con las cámaras: la voz a la derecha del primero solo suena por la izquierda, la suya.
        let c = Camera::default();
        let [a, b] = [[0; 3], [20_000, 0, 0]].map(|pies| Oyente {
            pies,
            ejes: matriz_oyente(&c),
        });
        let [l, r] = volumen_oyentes(&voz([500, 0, 0]), &[a, b], &o);
        assert!(l > 0);
        assert_eq!(r, 0);
        assert_eq!(volumen_oyentes(&voz([0; 3]), &[], &o), [0; 2]);
    }

    #[test]
    fn paneo() {
        let c = Camera::default();
        // Delante y cerca: igual por los dos lados.
        let o = OpcionesSonido::default();
        let [l, r] = volumen_3d(&voz([0, 0, 200]), [0; 3], &c, &o);
        assert_eq!(l, r);
        assert!(l > 0);
        // Muy a la derecha y cerca: solo por la derecha.
        let [l, r] = volumen_3d(&voz([2000, 0, 0]), [0; 3], &c, &o);
        assert_eq!(l, 0);
        assert!(r > 0);
        let [l, r] = volumen_3d(&voz([-2000, 0, 0]), [0; 3], &c, &o);
        assert!(l > 0);
        assert_eq!(r, 0);
        // Mirando a la derecha (+X), lo que está en +X queda delante.
        let c = Camera {
            yaw: std::f32::consts::FRAC_PI_2,
            ..Camera::default()
        };
        let [l, r] = volumen_3d(&voz([2000, 0, 0]), [0; 3], &c, &o);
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
                en_pausa: false,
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
    fn en_la_pausa_solo_suenan_las_suyas() {
        let voz = |en_pausa| {
            Some(VozAudio {
                pcm: Arc::from(vec![16384i16; 8]),
                cursor: 0.0,
                avance: 1.0,
                bucle: false,
                meta: [1.0; 2],
                actual: [1.0; 2],
                acabada: false,
                en_pausa,
            })
        };
        let mut m = Mezcla {
            musica: voz(false),
            pausa: true,
            flujo: None,
            voces: vec![voz(false), voz(true)],
        };
        let mut s = vec![0.0; 4];
        m.rellenar(&mut s);
        // Solo la del menú (media escala); la otra y la música, quietas donde estaban.
        assert!((s[0] - 0.5).abs() < 1e-3);
        assert_eq!(m.voces[0].as_ref().unwrap().cursor, 0.0);
        assert_eq!(m.musica.as_ref().unwrap().cursor, 0.0);
        assert_eq!(m.voces[1].as_ref().unwrap().cursor, 2.0);
    }

    /// Un nivel ya cargado para las pruebas con disco, o `None` si no hay.
    fn nivel_del_disco(id: &str) -> Option<Nivel> {
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return None;
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        Some(game::nivel::cargar(&mut disc, id).expect("cargar el nivel"))
    }

    fn arranque(id: &str) -> sim::Arranque {
        sim::Arranque {
            nivel: id.into(),
            semilla: 1,
            jugadores: 1,
            animacion: None,
            vista: None,
            partida: Default::default(),
        }
    }

    const HZ: usize = 48_000;

    /// Un paso del juego y su trigésima de segundo de mezcla. Con cada voz que sigue, su muestra pedida, por
    /// dónde va (0–1), si se está apagando y su volumen.
    fn avanzar(
        s: &mut Sonidos,
        nivel: &Nivel,
        esc: &sim::escenario::Escenario,
        m: &mut sim::Mundo,
    ) -> Vec<([i16; 2], f64, bool, f32)> {
        m.paso(esc, &[sim::Comando::default()]);
        s.paso_a(HZ as f64, nivel, m, &[(0, Camera::default())]);
        let mut mezcla = s.mezcla.lock().unwrap();
        mezcla.rellenar(&mut vec![0.0; 2 * HZ / 30]);
        let voces = s.voces.iter().zip(&mezcla.voces);
        voces
            .filter_map(|(v, a)| {
                let (v, a) = (v.as_ref()?, a.as_ref()?);
                let va = (a.cursor / a.pcm.len() as f64).min(1.0);
                let volumen = a.meta[0].max(a.meta[1]);
                Some((
                    [v.pedido.banco, v.pedido.muestra],
                    va,
                    v.fundido != 0,
                    volumen,
                ))
            })
            .collect()
    }

    /// Con cada arma de cada nivel del disco: al sacarla vacía (la primera vez), la de recargar llega a la mezcla y
    /// suena hasta el final sin apagarse, y la segunda vez, con el cargador lleno, no se pide. Con `--nocapture`, la
    /// tabla de lo que suena cada vez.
    #[test]
    fn la_primera_vez_que_se_saca_cada_arma_suena_entera() {
        let Some(path) = std::env::var_os("OPENPATTERSON_DISC") else {
            eprintln!("prueba saltada: falta OPENPATTERSON_DISC");
            return;
        };
        let mut disc = disc::open_path(std::path::Path::new(&path)).expect("abrir la imagen");
        let siguiente = i32::from(sim::anim::pvar::SIGUIENTE_ARMA);
        let mut vistas = std::collections::BTreeMap::new();
        for id in game::nivel::ids(&disc) {
            let nivel = game::nivel::cargar(&mut disc, &id).expect("cargar el nivel");
            let esc = game::escenario::escenario(&nivel);
            let base = game::partida::crear(&nivel, &arranque(&id));
            for (r, d) in esc.armas.iter().enumerate() {
                let mut suena = Vec::new();
                for lleno in [false, true] {
                    let mut m = base.clone();
                    let mut s = Sonidos::mudos();
                    s.nivel(&nivel);
                    for _ in 0..90 {
                        avanzar(&mut s, &nivel, &esc, &mut m);
                    }
                    // La anterior en la mano y solo esta por delante, con reserva.
                    let a = &mut m.jugadores[0].armas;
                    let n = a.municion.len();
                    a.municion.fill(-1);
                    a.municion[r] = d.municion_max.max(1);
                    a.cargador[r] = if lleno { d.cargador.max(1) } else { 0 };
                    a.ranura = ((r + n - 1) % n) as u8;
                    a.anim.poner_var(siguiente, 1);
                    let mut voces = avanzar(&mut s, &nivel, &esc, &mut m);
                    assert_eq!(
                        usize::from(m.jugadores[0].armas.ranura),
                        r,
                        "{id} {}",
                        d.tipo
                    );
                    let yo = Some(m.jugadores[0].entidad);
                    let corte = m.fundidos.iter().rfind(|f| Some(f.emisor) == yo);
                    let corte = corte.expect("apaga las voces").antes;
                    let pedidos = |v: &[Sonido]| -> Vec<[i16; 2]> {
                        let v = v.iter().filter(|s| s.emisor == yo);
                        v.map(|s| [s.banco, s.muestra]).collect()
                    };
                    let (antes, despues) = m.sonidos.split_at(corte);
                    let (antes, despues) = (pedidos(antes), pedidos(despues));
                    let recarga = sim::sonido::banco(d.sonido_recarga[1].into(), d.banco);
                    let recarga = [recarga, d.sonido_recarga[0]];
                    let gasta = !lleno && !d.sin_cargador() && !d.es_granada();
                    if gasta && d.sonido_recarga[0] >= 0 {
                        assert!(despues.contains(&recarga), "{id} {}: no recarga", d.tipo);
                    }
                    // Lo pedido después del apagado suena hasta el final, sin apagarse y con volumen.
                    let mut faltan: Vec<_> = despues.iter().map(|k| (*k, 0.0)).collect();
                    for paso in 0.. {
                        faltan.retain_mut(|(k, va)| {
                            let de = format!("{id}, arma {}, {k:?}, paso {paso}", d.tipo);
                            let v = voces.iter().find(|v| v.0 == *k);
                            let v = v.unwrap_or_else(|| panic!("{de}: se corta en {va}"));
                            assert!(!v.2, "{de}: se apaga");
                            assert!(v.3 > 0.0, "{de}: callada");
                            *va = v.1;
                            *va < 1.0
                        });
                        if faltan.is_empty() {
                            break;
                        }
                        voces = avanzar(&mut s, &nivel, &esc, &mut m);
                    }
                    suena.push((antes, despues));
                }
                vistas
                    .entry((d.tipo, suena[0].clone(), suena[1].clone()))
                    .or_insert_with(Vec::new)
                    .push(id.clone());
            }
        }
        assert!(!vistas.is_empty());
        for ((tipo, primera, segunda), niveles) in vistas {
            println!(
                "arma {tipo} | 1.ª {primera:?} | 2.ª {segunda:?} | {}",
                niveles.join(" ")
            );
        }
    }

    /// [`Sonidos::paso_a`] decodifica las muestras nuevas antes de coger la mezcla. Aquí no la puede coger (la dejó
    /// envenenada un hilo que se cayó con ella) y se vuelve al intentarlo: lo que haya decodificado va antes.
    #[test]
    fn el_paso_decodifica_antes_de_coger_la_mezcla() {
        let Some(nivel) = nivel_del_disco("5_1") else {
            return;
        };
        let esc = game::escenario::escenario(&nivel);
        let mut m = game::partida::crear(&nivel, &arranque("5_1"));
        m.paso(&esc, &[sim::Comando::default()]);
        assert!(!m.sonidos.is_empty());
        let mut s = Sonidos::mudos();
        s.nivel(&nivel);
        let compartida = Arc::clone(&s.mezcla);
        let hilo = std::thread::spawn(move || {
            let _cogida = compartida.lock().unwrap();
            // Sin pasar por el aviso de pánico.
            std::panic::resume_unwind(Box::new(()));
        });
        assert!(hilo.join().is_err());
        assert!(s.mezcla.lock().is_err());
        s.paso_a(HZ as f64, &nivel, &m, &[(0, Camera::default())]);
        assert!(
            s.voces.iter().all(Option::is_none),
            "no ha cogido la mezcla"
        );
        for p in &m.sonidos {
            let pcm = &s.bancos[p.banco as usize].pcm[p.muestra as usize];
            assert!(pcm.is_some(), "{}/{} sin decodificar", p.banco, p.muestra);
        }
    }

    /// Solo una medida: con `--nocapture`, lo que tarda en decodificarse cada muestra del nivel la primera vez.
    #[test]
    fn lo_que_tarda_en_decodificarse_cada_muestra() {
        let Some(nivel) = nivel_del_disco("1_1") else {
            return;
        };
        let mut s = Sonidos::mudos();
        s.nivel(&nivel);
        let (mut total, mut peor, mut cuantas) = (0.0f64, (0.0f64, 0), 0);
        for (b, vab) in nivel.bancos.iter().enumerate() {
            for k in 0..vab.vags.len() {
                let t = std::time::Instant::now();
                let p = Sonido::new(b as i16, k as i16, None, Default::default(), 0x1_0000);
                let Some(pcm) = s.muestra(&nivel, &p) else {
                    continue;
                };
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                total += ms;
                cuantas += 1;
                if ms > peor.0 {
                    peor = (ms, pcm.len());
                }
            }
        }
        assert!(cuantas > 0);
        println!(
            "{cuantas} muestras: media {:.3} ms, la peor {:.3} ms ({} muestras de audio)",
            total / f64::from(cuantas),
            peor.0,
            peor.1
        );
    }

    /// El sonido de entrada de 9_4 va por la voz 0 (`PlaySfx0`): sacar el arma en el primer paso no lo apaga.
    #[test]
    fn la_entrada_de_9_4_no_se_apaga_al_sacar_el_arma() {
        let Some(nivel) = nivel_del_disco("9_4") else {
            return;
        };
        let esc = game::escenario::escenario(&nivel);
        let mut m = game::partida::crear(&nivel, &arranque("9_4"));
        assert_eq!(m.sonidos.len(), 1);
        assert!(m.oidos.is_empty());
        let mut s = Sonidos::mudos();
        s.nivel(&nivel);
        s.paso_a(HZ as f64, &nivel, &m, &[(0, Camera::default())]);
        println!(
            "9_4: el guion pide la música al empezar: {}",
            m.guiones.musica
        );
        let volumen = |s: &Sonidos| {
            let mezcla = s.mezcla.lock().unwrap();
            mezcla.musica.as_ref().map(|v| (v.meta, v.acabada))
        };
        let Some((antes, _)) = volumen(&s) else {
            assert!(m.guiones.musica, "sin música, la entrada suena");
            return;
        };
        assert!(antes[0] > 0.0);
        for _ in 0..20 {
            avanzar(&mut s, &nivel, &esc, &mut m);
        }
        assert_eq!(volumen(&s), Some((antes, false)));
    }

    #[test]
    fn el_cd_en_mono_suma_los_dos_lados_con_tope() {
        let mut pcm = [1000, -200, 30000, 30000, -128, 0];
        cd_en_mono(&mut pcm);
        assert_eq!(pcm, [793, 793, 32767, 32767, -127, -127]);
    }
}
