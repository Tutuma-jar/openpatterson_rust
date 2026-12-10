//! Cosas propias del navegador: elegir la imagen del disco y leerla sin copiarla entera a wasm.

use std::io::{self, Read, Seek, SeekFrom};

use js_sys::Uint8Array;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlElement, HtmlInputElement};

/// Ids de la página (`index.html`): el panel para elegir el disco, su `<input type=file>` y el texto de
/// estado.
const PANEL_ID: &str = "disco";
const INPUT_ID: &str = "disco-archivo";
const ESTADO_ID: &str = "disco-estado";

/// Bytes que viven en el montón de JavaScript, leídos con `Read + Seek`: cada lectura copia a wasm solo
/// el trozo pedido. Así una imagen de 700 MB no ocupa la memoria de wasm.
pub struct JsBytes {
    data: Uint8Array,
    len: u64,
    pos: u64,
}

impl JsBytes {
    pub fn new(data: Uint8Array) -> Self {
        let len = u64::from(data.length());
        Self { data, len, pos: 0 }
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Read for JsBytes {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = (self.len.saturating_sub(self.pos)).min(buf.len() as u64) as usize;
        if n == 0 {
            return Ok(0);
        }
        // Los índices de un Uint8Array son u32: una imagen de CD cabe de sobra.
        let start = self.pos as u32;
        self.data
            .subarray(start, start + n as u32)
            .copy_to(&mut buf[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for JsBytes {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let new = match pos {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        match new {
            Some(p) => {
                self.pos = p;
                Ok(p)
            }
            None => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "posición negativa",
            )),
        }
    }
}

fn element<T: JsCast>(id: &str) -> Option<T> {
    web_sys::window()?
        .document()?
        .get_element_by_id(id)?
        .dyn_into()
        .ok()
}

/// Cambia el texto de estado del panel del disco.
pub fn set_disc_status(text: &str) {
    if let Some(e) = element::<HtmlElement>(ESTADO_ID) {
        e.set_inner_text(text);
    }
}

fn show_panel(show: bool) {
    if let Some(e) = element::<HtmlElement>(PANEL_ID) {
        let _ = e
            .style()
            .set_property("display", if show { "grid" } else { "none" });
    }
}

/// Muestra el panel de la página para elegir la imagen del disco (`.bin` de 2352 o `.iso`), espera a que
/// el usuario elija una y la lee entera en memoria de JavaScript.
pub async fn pick_disc() -> Result<JsBytes, String> {
    let input = element::<HtmlInputElement>(INPUT_ID)
        .ok_or_else(|| format!("falta el elemento #{INPUT_ID} en la página"))?;
    show_panel(true);
    let file = loop {
        let changed = js_sys::Promise::new(&mut |resolve, _reject| {
            input.set_onchange(Some(&resolve));
        });
        let _ = JsFuture::from(changed).await;
        input.set_onchange(None);
        if let Some(file) = input.files().and_then(|f| f.get(0)) {
            break file;
        }
    };
    set_disc_status(&format!("Leyendo {}…", file.name()));
    let buffer = JsFuture::from(file.array_buffer())
        .await
        .map_err(|e| format!("no se pudo leer {}: {e:?}", file.name()))?;
    show_panel(false);
    Ok(JsBytes::new(Uint8Array::new(&buffer)))
}

/// Descarga la imagen del disco de una dirección (desarrollo: `?disco=http://127.0.0.1:8081/disco.bin`,
/// para probar sin elegir el archivo a mano).
pub async fn fetch_disc(url: &str) -> Result<JsBytes, String> {
    let window = web_sys::window().ok_or("sin ventana")?;
    set_disc_status(&format!("Descargando {url}…"));
    show_panel(true);
    let resp = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(|e| format!("no se pudo descargar {url}: {e:?}"))?;
    let resp: web_sys::Response = resp.dyn_into().map_err(|_| "respuesta no válida")?;
    if !resp.ok() {
        return Err(format!("{url}: HTTP {}", resp.status()));
    }
    let buffer = JsFuture::from(resp.array_buffer().map_err(|e| format!("{e:?}"))?)
        .await
        .map_err(|e| format!("no se pudo leer {url}: {e:?}"))?;
    show_panel(false);
    Ok(JsBytes::new(Uint8Array::new(&buffer)))
}

/// Valor de un parámetro de la dirección de la página (`?nivel=1_1`).
pub(crate) fn url_param(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    web_sys::UrlSearchParams::new_with_str(&search)
        .ok()?
        .get(name)
}
