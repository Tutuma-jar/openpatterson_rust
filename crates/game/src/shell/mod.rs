//! La shell: las pantallas entre niveles (menús, informe, evaluación) y el progreso de la campaña.

pub mod control;
pub mod dibujo;
pub mod dos;
pub mod enigma;
pub mod flujo;
pub mod galeria;
pub mod menus;
pub mod modelo;
pub mod nombre;
pub mod progreso;
pub mod tarjeta;

use std::io::{Read, Seek};

use assets::rsc::Rsc;
use disc::Disc;

pub use menus::{Elemento, Imagen, Menus, Pantalla};

/// Los guiones de las pantallas, en el orden de las creadoras de `Shell_Init`. El título va aparte: hay
/// dos (`mtitle1` y `mtitle2`) y cada vez se usa uno (`g_TitleVariant`).
pub const GUIONES: [&str; 27] = [
    "mcinema", "mdev", "mgal", "mwar", "mplay", "munif", "moption", "mbrief", "menigma", "mctrl",
    "mconfig", "mmission", "mcalib", "maudio", "mvideo", "msecret", "mmultopt", "mpname", "msave",
    "mmedals", "meval", "mcommend", "mload", "mpmeval", "mpostmis", "mslide", "mdwiemp",
];

/// Lee `DATA\GLOBAL.RSC` y monta las pantallas, con el título `mtitle1` o `mtitle2`.
///
/// También busca lo que usan los actores de los dos títulos (sus texturas y sus mallas, en `MTITLE1.RSC` o
/// `MTITLE2.RSC` y en `GLOBAL2.RSC`, `Menu_LoadActors`) y lee la posición de la vista del título de `SHELL.BIN`
/// (`k_TitleEnter_ViewPos`).
pub fn cargar<R: Read + Seek>(disc: &mut Disc<R>, titulo: u8) -> Result<Menus, String> {
    let datos = crate::nivel::leer(disc, r"DATA\GLOBAL.RSC")?;
    let mut m = menus_de(&datos, titulo)?;
    let rsc = |disc: &mut Disc<R>, r: &str| -> Option<(Vec<u8>, Rsc)> {
        let d = crate::nivel::leer(disc, r).ok()?;
        let i = Rsc::parse(&d).ok()?;
        Some((d, i))
    };
    let global2 = rsc(disc, r"DATA\GLOBAL2.RSC");
    for (k, t) in m.titulos.iter_mut().enumerate() {
        let propio = [r"DATA\SCR1", r"DATA\SCR2"]
            .iter()
            .find_map(|d| rsc(disc, &format!(r"{d}\MTITLE{}.RSC", k + 1)));
        let r = modelo::buscar_actores(
            &mut t.actores,
            propio.as_ref().map(|(d, r)| (d.as_slice(), r)),
            global2.as_ref().map(|(d, r)| (d.as_slice(), r)),
        );
        // Un recurso que falta corta la carga sin más (`Menu_LoadActors` da -7 y `Screen_Enter` no lo mira).
        t.texturas_actores = r.unwrap_or_else(|(_, v)| v);
    }
    m.usar_titulo(titulo);
    let exe = crate::nivel::leer(disc, "SHELL.BIN")?;
    m.vista_titulo = modelo::vista_del_titulo(&exe)?;
    Ok(m)
}

/// Monta las pantallas desde los bytes de `GLOBAL.RSC`.
pub fn menus_de(datos: &[u8], titulo: u8) -> Result<Menus, String> {
    let rsc = Rsc::parse(datos).map_err(|e| format!("GLOBAL.RSC: {e}"))?;
    let guion = |g: &str, m: &mut Menus| -> Result<(), String> {
        let nombre = format!(r"global\script\{g}.sst");
        let e = rsc
            .find(&nombre)
            .ok_or_else(|| format!("GLOBAL.RSC: falta {nombre}"))?;
        m.leer(e.bytes(datos))
            .map_err(|err| format!("{nombre}: {err}"))
    };
    let mut m = Menus::default();
    for g in GUIONES {
        guion(g, &mut m)?;
    }
    for g in ["mtitle1", "mtitle2"] {
        let mut t = Menus::default();
        guion(g, &mut t)?;
        let p = t
            .pantallas
            .pop()
            .ok_or_else(|| format!("{g}: sin pantalla"))?;
        m.titulos.push(p);
    }
    m.usar_titulo(titulo);
    Ok(m)
}

/// El banco de efectos de la shell (`global\sound\Shell.VAB` de `GLOBAL.RSC`, `Sfx_LoadBank`): cada
/// efecto ya decodificado y su tono de la SPU (`Vab_TonePitch` con `g_ToneRateTbl`, que se toma igual a
/// la `k_VabPitch` de LEVEL).
pub struct Efectos {
    pub pcm: Vec<Vec<i16>>,
    pub tonos: Vec<u16>,
}

/// Lee el banco de efectos de la shell.
pub fn efectos<R: Read + Seek>(disc: &mut Disc<R>) -> Result<Efectos, String> {
    let datos = crate::nivel::leer(disc, r"DATA\GLOBAL.RSC")?;
    let rsc = Rsc::parse(&datos).map_err(|e| format!("GLOBAL.RSC: {e}"))?;
    let e = rsc
        .find(r"global\sound\Shell.VAB")
        .ok_or("GLOBAL.RSC: falta Shell.VAB")?;
    let vab = assets::vab::Vab::parse(e.bytes(&datos)).map_err(|e| format!("Shell.VAB: {e}"))?;
    let exe = crate::nivel::leer(disc, "LEVEL.BIN")?;
    let notas = assets::exe::Overlay::parse(&exe)
        .and_then(|ov| assets::armas::Tables::read(&ov.image()))
        .map(|t| t.vab_pitch)
        .map_err(|e| format!("LEVEL.BIN: {e}"))?;
    Ok(Efectos {
        pcm: (0..vab.vags.len()).map(|k| vab.decode(k)).collect(),
        tonos: (0..vab.vags.len())
            .map(|k| vab.tone_pitch(k, &notas))
            .collect(),
    })
}

/// Una imagen de un `.rsc` de la shell: su primera TIM (`TexList_Create` solo dibuja `tex->first`).
pub fn tim_de(datos: &[u8], rsc: &Rsc, nombre: &str) -> Option<assets::tim::Tim> {
    let e = rsc.find(nombre)?;
    assets::tim::Tim::parse(e.bytes(datos)).ok().map(|(t, _)| t)
}

/// Las imágenes fijas de carga de la shell (`Shell_ShowStill`, `s_Still*` de SHELL.BIN 0x8003B044):
/// el aviso legal al encender y la de misión nueva o fase siguiente al dejar la shell hacia un nivel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fija {
    Legal,
    MisionNueva,
    FaseSiguiente,
}

impl Fija {
    /// La de salir hacia un nivel: misión nueva en el primer nivel de una misión o en la partida
    /// entre jugadores (`g_GameOpts.level == 0 || g_GameOpts.mission == 0xB`), si no fase siguiente.
    pub fn de_salida(p: &progreso::Progreso) -> Self {
        if p.nivel == 0 || p.mision == 0xB {
            Fija::MisionNueva
        } else {
            Fija::FaseSiguiente
        }
    }

    /// El `.rsc` y sus dos mitades.
    fn rutas(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Fija::Legal => (
                r"DATA\SCR1\MSTILL\MLEGAL.RSC",
                r"mstill\mlegal\legal_l.tim",
                r"mstill\mlegal\legal_r.tim",
            ),
            Fija::MisionNueva => (
                r"DATA\SCR1\MSTILL\MSG.RSC",
                r"mstill\msg\newml.tim",
                r"mstill\msg\newmr.tim",
            ),
            Fija::FaseSiguiente => (
                r"DATA\SCR1\MSTILL\MSG2.RSC",
                r"mstill\msg2\nextml.tim",
                r"mstill\msg2\nextmr.tim",
            ),
        }
    }
}

/// Ancho y alto de una imagen fija: dos mitades de 256 × 240 (`Shell_ShowStill`: `setUV4(0, 0, 0xFF,
/// 0xEF)` en `(0, 0)` y en `(0x100, 0)`).
pub const FIJA: (u32, u32) = (512, 240);

/// Lee la imagen fija `f` en RGBA, con sus dos mitades una al lado de la otra (`Still_DrawFrame`).
/// Opaca: lo que la TIM deja transparente queda sobre el negro de la VRAM borrada.
pub fn imagen_fija<R: Read + Seek>(disc: &mut Disc<R>, f: Fija) -> Result<Vec<u8>, String> {
    let (ruta, izq, der) = f.rutas();
    let datos = crate::nivel::leer(disc, ruta)?;
    let rsc = Rsc::parse(&datos).map_err(|e| format!("{ruta}: {e}"))?;
    let (w, h) = (FIJA.0 as usize, FIJA.1 as usize);
    let mut rgba = vec![0u8; w * h * 4];
    for (k, nombre) in [izq, der].into_iter().enumerate() {
        let tim = tim_de(&datos, &rsc, nombre).ok_or_else(|| format!("{ruta}: falta {nombre}"))?;
        let px = tim.to_rgba(0);
        let (tw, th) = (tim.width(), tim.height());
        for y in 0..h.min(th) {
            for x in 0..(w / 2).min(tw) {
                let o = (y * w + k * w / 2 + x) * 4;
                let i = (y * tw + x) * 4;
                // Un texel 0 (transparente) es negro: lo que hay debajo.
                rgba[o..o + 3].copy_from_slice(&px[i..i + 3]);
            }
        }
    }
    for p in rgba.chunks_exact_mut(4) {
        p[3] = 255;
    }
    Ok(rgba)
}

/// Ancho y alto de los vídeos (`MovieMenu_OnDraw`: `frameW`, `frameH`).
pub const VIDEO: (usize, usize) = (320, 240);

/// Los trozos que copia `Movie_DrawBorder` (x, y, ancho, alto), respecto a la esquina del vídeo:
/// arriba, abajo, izquierda y derecha. El hueco que dejan es el de la pantalla de la sala de cine.
pub const TROZOS_MARCO: [(usize, usize, usize, usize); 4] = [
    (0, 0, 0x140, 0x27),
    (0, 0xD0, 0x140, 0x20),
    (0, 0x27, 0x31, 0xA9),
    (0x113, 0x27, 0x2D, 0xA9),
];

/// El marco de la sala de cine de los vídeos de informe y de medalla (`MovieMenu_OnEnter`,
/// `Movie_DrawBorder`): las cuatro TIM de `DATA\SCR3\MFRAME.RSC` quedan en la VRAM desde x 0x200 y
/// cada fotograma se copian encima del vídeo (`MoveImage`, sin transparencia) en sus cuatro trozos.
pub struct Marco {
    /// Lo que hay en la VRAM desde (0x200, 0), del tamaño del vídeo, en RGBA.
    rgba: Vec<u8>,
}

impl Marco {
    /// Lee el marco del disco.
    pub fn leer<R: Read + Seek>(disc: &mut Disc<R>) -> Result<Self, String> {
        const RUTA: &str = r"DATA\SCR3\MFRAME.RSC";
        let datos = crate::nivel::leer(disc, RUTA)?;
        let rsc = Rsc::parse(&datos).map_err(|e| format!("{RUTA}: {e}"))?;
        let (w, h) = VIDEO;
        let mut rgba = vec![0u8; w * h * 4];
        for p in ["l", "r", "t", "b"] {
            let nombre = format!(r"mframe\{p}.tim");
            let tim =
                tim_de(&datos, &rsc, &nombre).ok_or_else(|| format!("{RUTA}: falta {nombre}"))?;
            // Cada TIM, en su sitio de la VRAM (`MenuImage_Load`).
            let x0 = usize::from(tim.pixels.x).wrapping_sub(0x200);
            let y0 = usize::from(tim.pixels.y);
            let px = tim.to_rgba(0);
            let (tw, th) = (tim.width(), tim.height());
            for y in 0..th {
                for x in 0..tw {
                    let (vx, vy) = (x0.wrapping_add(x), y0 + y);
                    if vx >= w || vy >= h {
                        continue;
                    }
                    let o = (vy * w + vx) * 4;
                    let i = (y * tw + x) * 4;
                    rgba[o..o + 3].copy_from_slice(&px[i..i + 3]);
                }
            }
        }
        for p in rgba.chunks_exact_mut(4) {
            p[3] = 255;
        }
        Ok(Self { rgba })
    }

    /// Pone el marco encima de un fotograma del vídeo (RGBA de [`VIDEO`]).
    pub fn poner(&self, img: &mut [u8]) {
        let w = VIDEO.0;
        if img.len() != self.rgba.len() {
            return;
        }
        for (x, y, tw, th) in TROZOS_MARCO {
            for f in y..y + th {
                let o = (f * w + x) * 4;
                img[o..o + tw * 4].copy_from_slice(&self.rgba[o..o + tw * 4]);
            }
        }
    }
}
