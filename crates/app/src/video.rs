//! El reproductor de vídeos `.STR` (`Movie_Play`, `docs/motor/video.md` del decomp): lee los sectores
//! en bruto del disco al ritmo del lector de CD, descomprime con el MDEC el último fotograma completo
//! y manda el audio XA a la mezcla. Termina en `lastFrame`, al acabarse el archivo, al saltarlo o con
//! un fotograma fuera de orden o de otro tamaño (`Movie_NextFrame`).
//!
//! El ritmo sale del audio: el lector entrega el XA a su frecuencia, así que los sectores por segundo
//! son los de audio por segundo por cada cuántos sectores viene uno de audio. Sin audio, 150 (300 a
//! doble velocidad).

use std::io::{Read, Seek};

use assets::movie::{Demux, Piece, RAW_SECTOR, xa};
use disc::Disc;

/// Sectores por segundo del lector a velocidad normal.
const SECTORES_POR_SEGUNDO: f64 = 150.0;
/// El tamaño de los fotogramas (`frameW`, `frameH` de `MovieMenu_OnDraw`).
const TAMANO: (u16, u16) = (320, 240);

/// Un vídeo en marcha.
pub struct Video {
    lba: u32,
    sectores: u32,
    /// El siguiente sector por leer y los que se deben (fracción incluida).
    siguiente: u32,
    debidos: f64,
    velocidad: f64,
    demux: Demux,
    /// El canal de audio que suena (el primero que aparece) y su decodificador.
    audio: Option<(u8, u8, xa::Decoder)>,
    /// El sector del último de audio, para medir cada cuántos viene.
    ultimo_audio: Option<u32>,
    /// El último fotograma (`lastFrame`): al pasarlo, se acaba.
    ultimo: u32,
    /// Los fotogramas leídos (`g_Movie.frameCount`).
    leidos: u32,
    /// El fotograma descomprimido más reciente, si es nuevo desde la última vez que se pidió.
    imagen: Option<render::Image>,
    pub acabado: bool,
    /// El marco que va encima de cada fotograma (`g_MovieFrameCb = Movie_DrawBorder`).
    pub marco: Option<std::sync::Arc<game::shell::Marco>>,
}

impl Video {
    /// Abre `ruta` (`MOVIE\INTRO\EA_LOGO.STR`). Hace falta una imagen con los sectores en bruto (no
    /// un `.iso`): el audio va en sectores Form 2.
    pub fn abrir<R: Read + Seek>(
        disc: &mut Disc<R>,
        ruta: &str,
        ultimo: u32,
        doble: bool,
    ) -> Result<Self, String> {
        let e = disc
            .find(ruta.trim_start_matches(['\\', '/']))
            .ok_or_else(|| format!("{ruta}: no está en el disco"))?
            .clone();
        let mut buf = [0u8; RAW_SECTOR];
        disc.image()
            .read_raw(e.lba, &mut buf)
            .map_err(|err| format!("{ruta}: {err}"))?;
        Ok(Self {
            lba: e.lba,
            sectores: e.sectors(),
            siguiente: 0,
            debidos: 0.0,
            velocidad: if doble { 2.0 } else { 1.0 } * SECTORES_POR_SEGUNDO,
            demux: Demux::new(),
            audio: None,
            ultimo_audio: None,
            ultimo,
            leidos: 0,
            imagen: None,
            acabado: false,
            marco: None,
        })
    }

    /// Avanza `segundos`: lee los sectores que tocan, manda su audio con `audio` y descomprime el
    /// último fotograma completo.
    pub fn avanzar<R: Read + Seek>(
        &mut self,
        disc: &mut Disc<R>,
        segundos: f64,
        mut audio: impl FnMut(u32, &[i16]),
    ) {
        if self.acabado {
            return;
        }
        self.debidos += segundos * self.velocidad;
        let mut buf = [0u8; RAW_SECTOR];
        let mut fotograma = None;
        let mut pcm = Vec::new();
        while self.debidos >= 1.0 {
            self.debidos -= 1.0;
            if self.siguiente >= self.sectores {
                if let Some(Piece::Frame(f)) = self.demux.finish() {
                    fotograma = Some(f);
                }
                self.acabado = true;
                break;
            }
            let lba = self.lba + self.siguiente;
            self.siguiente += 1;
            if let Err(e) = disc.image().read_raw(lba, &mut buf) {
                log::warn!("vídeo: sector {lba}: {e}");
                self.acabado = true;
                break;
            }
            match self.demux.push(&buf) {
                Ok(Some(Piece::Frame(f))) => {
                    // Pasado el último, anterior a los ya leídos (el `.STR` volvió a empezar) o de
                    // otro tamaño, se acaba.
                    self.leidos += 1;
                    if f.number > self.ultimo
                        || f.number < self.leidos
                        || (f.width, f.height) != TAMANO
                    {
                        self.acabado = true;
                        break;
                    }
                    fotograma = Some(f);
                }
                Ok(Some(Piece::Audio {
                    file,
                    channel,
                    coding,
                    groups,
                })) => {
                    let k = self.siguiente - 1;
                    if let Some(antes) = self.ultimo_audio
                        && k > antes
                    {
                        // Muestras por sector: 18 grupos de 8 unidades (4 bits) o 4 (8 bits) de 28.
                        let por_sector = if coding.bits == 4 { 4032.0 } else { 2016.0 };
                        let sps =
                            f64::from(coding.rate) * f64::from(coding.channels()) / por_sector;
                        self.velocidad = sps * f64::from(k - antes);
                    }
                    self.ultimo_audio = Some(k);
                    let (f, c, d) = self
                        .audio
                        .get_or_insert_with(|| (file, channel, xa::Decoder::new(coding)));
                    if (*f, *c) == (file, channel) && d.coding == coding {
                        let n = pcm.len();
                        if d.feed(&groups, &mut pcm).is_ok() && !coding.stereo {
                            // En mono, cada muestra a los dos lados.
                            let mono: Vec<i16> = pcm.drain(n..).collect();
                            pcm.extend(mono.iter().flat_map(|&m| [m, m]));
                        }
                    }
                }
                Ok(Some(Piece::Incomplete) | None) => {}
                Err(e) => log::warn!("vídeo: {e}"),
            }
        }
        if let Some((_, _, d)) = &self.audio
            && !pcm.is_empty()
        {
            audio(d.coding.rate, &pcm);
        }
        if let Some(f) = fotograma {
            match f.decode() {
                Ok(rgba) => {
                    self.imagen = Some(render::Image {
                        width: u32::from(f.width),
                        height: u32::from(f.height),
                        rgba,
                    });
                }
                Err(e) => log::warn!("vídeo: fotograma {}: {e}", f.number),
            }
        }
    }

    /// El fotograma nuevo desde la última vez, si lo hay, con el marco encima.
    pub fn imagen(&mut self) -> Option<render::Image> {
        let mut img = self.imagen.take()?;
        if let Some(m) = &self.marco {
            m.poner(&mut img.rgba);
        }
        Some(img)
    }
}
