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
