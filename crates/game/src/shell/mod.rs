//! La shell: las pantallas entre niveles (menús, informe, evaluación) y el progreso de la campaña.

pub mod dibujo;
pub mod flujo;
pub mod menus;
pub mod progreso;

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
pub fn cargar<R: Read + Seek>(disc: &mut Disc<R>, titulo: u8) -> Result<Menus, String> {
    let datos = crate::nivel::leer(disc, r"DATA\GLOBAL.RSC")?;
    menus_de(&datos, titulo)
}

/// Monta las pantallas desde los bytes de `GLOBAL.RSC`.
pub fn menus_de(datos: &[u8], titulo: u8) -> Result<Menus, String> {
    let rsc = Rsc::parse(datos).map_err(|e| format!("GLOBAL.RSC: {e}"))?;
    let mut m = Menus::default();
    let titulo = format!("mtitle{}", titulo.clamp(1, 2));
    for g in GUIONES.iter().copied().chain([titulo.as_str()]) {
        let nombre = format!(r"global\script\{g}.sst");
        let e = rsc
            .find(&nombre)
            .ok_or_else(|| format!("GLOBAL.RSC: falta {nombre}"))?;
        m.leer(e.bytes(datos))
            .map_err(|err| format!("{nombre}: {err}"))?;
    }
    m.enlazar();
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
