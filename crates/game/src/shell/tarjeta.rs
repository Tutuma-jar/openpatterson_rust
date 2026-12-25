//! Las partidas guardadas como la tarjeta de memoria del original (`card.c` del decomp): quince bloques, una partida
//! por bloque (`Card_SaveFile` escribe 0x2000 bytes y pone un 1 en el byte 3 de la cabecera, card.c:206-287), y lo que
//! guardan entre fotogramas las pantallas de guardar y de cargar (`save_menu.c`, `load_menu.c`). La lógica de las dos
//! está en `flujo/guardar.rs`.
//!
//! Cada bloque es un archivo del almacén de la aplicación ([`archivo`]). El primero es `partida`, el único que había
//! antes de las quince líneas: la partida de entonces sale en la lista como una más.

use super::progreso::{Progreso, Titulo};

/// Los bloques de la tarjeta y las líneas de la lista (`lineName[15]`, shell.h:572).
pub const BLOQUES: usize = 15;

/// Lo que dice la lista de un archivo que no es una partida del juego (`s_SaveBuildList_Used`, SHELL.BIN 0x8003B320).
/// Aquí, el que está dañado sin título legible.
pub const OCUPADO: &[u8; 10] = b"block used";

/// El archivo del almacén del bloque `b` (0 a 14): `partida`, `partida2`… `partida15`.
pub fn archivo(b: usize) -> String {
    if b == 0 {
        "partida".into()
    } else {
        format!("partida{}", b + 1)
    }
}

/// Lo que hay en un bloque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bloque {
    Libre,
    Datos(Vec<u8>),
    /// Hay un archivo, pero no se pudo leer.
    Ilegible,
}

/// Un archivo de la tarjeta en la lista: su bloque y su título, si se lee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Linea {
    pub bloque: usize,
    pub titulo: Option<Titulo>,
}

impl Linea {
    /// Las letras de la línea (`lineName`).
    pub fn nombre(&self) -> &[u8; 10] {
        self.titulo.as_ref().map_or(OCUPADO, |t| &t.nombre)
    }
}

/// El paso de la máquina de la tarjeta (`g_SaveStep`, `g_LoadStep`: `STEP_*`, shell.h:81-91). Faltan los que no pone
/// nadie (`STEP_POLL`, `STEP_CLOSE`, `STEP_RESET`) y `STEP_FORMAT`: aquí no hay nada que formatear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paso {
    /// `STEP_DETECT`: busca la tarjeta y lee su directorio.
    #[default]
    Buscar = 0,
    /// `STEP_HEADERS`: lee las cabeceras, una por fotograma.
    Cabeceras = 1,
    /// `STEP_TRANSFER`: escribe o lee la partida.
    Pasar = 4,
    /// `STEP_DELETE`: el de sustituir.
    Borrar = 5,
    /// `STEP_LIST`: la lista, a la espera de elegir.
    Lista = 8,
    /// `STEP_ASK`: la pregunta de sustituir.
    Preguntar = 9,
    /// `STEP_DONE`: cargada, espera para salir.
    Hecho = 10,
}

/// Los mensajes de la pantalla de guardar (`SAVE_*`, shell.h:93-104): su sitio entre los del fondo.
pub mod guardar {
    pub const NADA: i32 = -1;
    pub const COMPROBANDO: i32 = 0;
    pub const ELEGIR: i32 = 2;
    pub const GUARDANDO: i32 = 4;
    pub const GUARDADA: i32 = 5;
    pub const FALLO: i32 = 8;
    pub const SUSTITUIR: i32 = 10;
}

/// Los de la de cargar (`LOAD_*`, shell.h:105-113).
pub mod cargar {
    pub const NADA: i32 = -1;
    pub const COMPROBANDO: i32 = 0;
    pub const ELEGIR: i32 = 2;
    pub const CARGANDO: i32 = 3;
    pub const CARGADA: i32 = 4;
    pub const FALLO: i32 = 6;
}

/// Los anchos con que el guion marca las imágenes del fondo (`img->w`): los mensajes, las marcas de las líneas, los
/// dígitos, el rótulo del porcentaje y el icono.
pub const MARCA_MENSAJE: i32 = 0x309;
pub const MARCA_LINEA: i32 = 0x378;
pub const MARCA_DIGITO: i32 = 0x3E8;
pub const MARCA_PORCIENTO: i32 = 0x457;
pub const MARCA_HECHO: i32 = 0x8AE;
pub const MARCA_ICONO: i32 = 0x1C;
/// Las 27 imágenes de letra del fondo, desde la cuarta (`FindOption(menu->backdrop, 3)`, save_menu.c:77): de la A a la
/// Z y el comodín (la letra 0xFF).
pub const LETRAS: std::ops::Range<usize> = 3..30;
/// Lo que avanza cada letra (`x += 0xE`, save_menu.c:755).
pub const PASO_LETRA: i32 = 0xE;
/// Las dos filas de dígitos (unidades y decenas) y el signo, seguidos, que se ocultan cada fotograma (`i < 0x15`).
pub const DIGITOS: usize = 0x15;
/// El elemento de la pregunta de sustituir (`FindItemById(menu, 0xF)`).
pub const SI_O_NO: usize = 0xF;

/// El `.rsc` y la imagen del icono de las partidas (`msave\icon1.tim`, la primera de ancho 999 del fondo de guardar,
/// que `Card_SaveFile` mete en la cabecera del archivo).
pub const RECURSOS_ICONO: [&str; 2] = [r"DATA\SCR1\MSAVE.RSC", r"DATA\SCR2\MSAVE.RSC"];
pub const ICONO: &str = r"msave\icon1.tim";

/// Lo que guardan las dos pantallas entre fotogramas: los globales `g_Save*` y `g_Load*`, el directorio (`g_CardDir`)
/// y las líneas montadas (`SaveData`).
#[derive(Debug, Clone, Default)]
pub struct Tarjeta {
    /// `g_SaveStep`, `g_LoadStep`.
    pub paso: Paso,
    /// `g_SavePrompt`, `g_LoadPrompt`.
    pub mensaje: i32,
    /// `g_SaveListOn`, `g_LoadListOn`: se dibuja la lista.
    pub lista: bool,
    /// `g_SaveStepDelay`, `g_LoadStepDelay`: lo que espera la máquina.
    pub espera_paso: i32,
    /// `g_SaveDelay`, `g_LoadDelay`: lo que no se lee el mando.
    pub espera_mando: i32,
    /// `g_SaveSlot`, `g_LoadSlot`: la línea elegida.
    pub elegida: usize,
    /// `g_LoadFailed`: falló la carga; acabada la espera, vuelve el mensaje de comprobar.
    pub fallo: bool,
    /// `g_CardDir.valid`: el directorio está leído. Lo borra `Card_Reset` (al entrar y tras escribir, o si falla).
    pub leida: bool,
    /// Los archivos leídos (`g_CardDir.ent`) y cuántas cabeceras van (`hdrIdx`).
    pub archivos: Vec<Linea>,
    pub cabeceras: usize,
    /// Las líneas de la lista (`Save_BuildList`); las que faltan hasta [`BLOQUES`] están libres.
    pub lineas: Vec<Linea>,
}

impl Tarjeta {
    /// Pone el paso y la misma espera para la máquina y para el mando, como hace siempre el original.
    pub fn a(&mut self, paso: Paso, espera: i32) {
        self.paso = paso;
        self.espera_paso = espera;
        self.espera_mando = espera;
    }

    /// `Card_ReadDir` (card.c:463-487): los archivos que hay, por el orden de sus bloques.
    pub fn leer(&mut self, bloques: &[Bloque]) {
        self.archivos = bloques
            .iter()
            .take(BLOQUES)
            .enumerate()
            .filter_map(|(bloque, b)| {
                let titulo = match b {
                    Bloque::Libre => return None,
                    Bloque::Datos(d) => Progreso::leer_titulo(d),
                    Bloque::Ilegible => None,
                };
                Some(Linea { bloque, titulo })
            })
            .collect();
        self.cabeceras = 0;
        self.leida = true;
    }

    /// El bloque donde va la partida: el de la línea elegida o, si está libre, el primero sin archivo
    /// (`MemCardCreateFile`: da igual qué línea libre se elija).
    pub fn destino(&self) -> Option<usize> {
        match self.lineas.get(self.elegida) {
            Some(l) => Some(l.bloque),
            None => (0..BLOQUES).find(|&b| self.lineas.iter().all(|l| l.bloque != b)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn partida(nombre: &[u8]) -> Bloque {
        let mut p = Progreso::default();
        p.poner_nombre(nombre);
        Bloque::Datos(p.guardar())
    }

    /// La partida de antes de las quince líneas es la del primer bloque.
    #[test]
    fn los_archivos_de_los_bloques() {
        let v: Vec<String> = (0..BLOQUES).map(archivo).collect();
        assert_eq!(v[..3], ["partida", "partida2", "partida3"]);
        assert_eq!(v[14], "partida15");
    }

    /// Las líneas salen por el orden de los bloques, sin huecos; una dañada no quita las demás, y la partida nueva va
    /// al primer bloque libre.
    #[test]
    fn el_directorio() {
        let mut t = Tarjeta::default();
        let mut b = vec![Bloque::Libre; BLOQUES];
        t.leer(&b);
        assert!(t.archivos.is_empty());
        assert_eq!(t.destino(), Some(0));
        b[0] = partida(b"JIMMY");
        b[1] = Bloque::Datos(b"rota".to_vec());
        b[3] = partida(b"MANON");
        b[4] = Bloque::Ilegible;
        t.leer(&b);
        t.lineas = t.archivos.clone();
        let v: Vec<(usize, &[u8; 10])> = t.lineas.iter().map(|l| (l.bloque, l.nombre())).collect();
        assert_eq!(
            v,
            [
                (0, b"JIMMY     "),
                (1, b"block used"),
                (3, b"MANON     "),
                (4, b"block used")
            ]
        );
        t.elegida = 2;
        assert_eq!(t.destino(), Some(3));
        // Cualquier línea libre: el primer hueco.
        t.elegida = 9;
        assert_eq!(t.destino(), Some(2));
    }
}
