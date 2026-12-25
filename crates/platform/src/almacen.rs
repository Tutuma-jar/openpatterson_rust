//! Guardar y leer bytes por nombre: las partidas guardadas.
//!
//! En escritorio, un archivo por nombre en la carpeta de datos del usuario (`%APPDATA%\openpatterson`
//! en Windows, `$XDG_DATA_HOME/openpatterson` o `~/.local/share/openpatterson` en los demás; la variable
//! `OPENPATTERSON_DATOS` la cambia). En el navegador, `localStorage` en base64, con la clave
//! `openpatterson/<nombre>`.

/// Lo guardado con `nombre`; `None` si no hay nada (o no hay dónde guardar) y el fallo si hay algo que no se puede
/// leer.
pub fn leer(nombre: &str) -> Result<Option<Vec<u8>>, String> {
    imp::leer(nombre)
}

/// Guarda `datos` con `nombre`, en lugar de lo que hubiera.
pub fn guardar(nombre: &str, datos: &[u8]) -> Result<(), String> {
    imp::guardar(nombre, datos)
}

/// Borra lo guardado con `nombre` (si no había nada, no pasa nada).
pub fn borrar(nombre: &str) -> Result<(), String> {
    imp::borrar(nombre)
}

/// Un nombre que sirve igual como archivo y como clave: letras, cifras, `_`, `-` y `.`.
fn valido(nombre: &str) -> Result<(), String> {
    if !nombre.is_empty()
        && !nombre.starts_with('.')
        && nombre
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
    {
        Ok(())
    } else {
        Err(format!("nombre no válido: {nombre:?}"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::path::{Path, PathBuf};

    use super::valido;

    /// La carpeta de datos.
    pub fn carpeta() -> Option<PathBuf> {
        if let Some(d) = std::env::var_os("OPENPATTERSON_DATOS") {
            return Some(PathBuf::from(d));
        }
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(PathBuf::from)
        } else {
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        };
        base.map(|b| b.join("openpatterson"))
    }

    pub fn leer(nombre: &str) -> Result<Option<Vec<u8>>, String> {
        carpeta().map_or(Ok(None), |d| leer_en(&d, nombre))
    }

    pub fn guardar(nombre: &str, datos: &[u8]) -> Result<(), String> {
        guardar_en(&carpeta().ok_or("sin carpeta de datos")?, nombre, datos)
    }

    pub fn borrar(nombre: &str) -> Result<(), String> {
        borrar_en(&carpeta().ok_or("sin carpeta de datos")?, nombre)
    }

    pub fn leer_en(dir: &Path, nombre: &str) -> Result<Option<Vec<u8>>, String> {
        valido(nombre)?;
        let f = dir.join(nombre);
        match std::fs::read(&f) {
            Ok(d) => Ok(Some(d)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", f.display())),
        }
    }

    pub fn guardar_en(dir: &Path, nombre: &str, datos: &[u8]) -> Result<(), String> {
        valido(nombre)?;
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        // Primero a uno temporal y luego se cambia el nombre: un corte a medias no deja la partida rota.
        let tmp = dir.join(format!("{nombre}.tmp"));
        let f = dir.join(nombre);
        std::fs::write(&tmp, datos).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, &f).map_err(|e| format!("{}: {e}", f.display()))
    }

    pub fn borrar_en(dir: &Path, nombre: &str) -> Result<(), String> {
        valido(nombre)?;
        let f = dir.join(nombre);
        match std::fs::remove_file(&f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("{}: {e}", f.display()))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::valido;

    fn almacen() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    fn clave(nombre: &str) -> String {
        format!("openpatterson/{nombre}")
    }

    pub fn leer(nombre: &str) -> Result<Option<Vec<u8>>, String> {
        valido(nombre)?;
        let Some(a) = almacen() else { return Ok(None) };
        let s = a
            .get_item(&clave(nombre))
            .map_err(|e| format!("localStorage: {e:?}"))?;
        s.map(|s| super::base64::decodificar(&s).ok_or_else(|| format!("{nombre}: no es base64")))
            .transpose()
    }

    pub fn guardar(nombre: &str, datos: &[u8]) -> Result<(), String> {
        valido(nombre)?;
        almacen()
            .ok_or("sin localStorage")?
            .set_item(&clave(nombre), &super::base64::codificar(datos))
            .map_err(|e| format!("localStorage: {e:?}"))
    }

    pub fn borrar(nombre: &str) -> Result<(), String> {
        valido(nombre)?;
        almacen()
            .ok_or("sin localStorage")?
            .remove_item(&clave(nombre))
            .map_err(|e| format!("localStorage: {e:?}"))
    }
}

/// Base64 estándar con relleno, para `localStorage`, que solo guarda texto.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
mod base64 {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn codificar(datos: &[u8]) -> String {
        let mut s = String::with_capacity(datos.len().div_ceil(3) * 4);
        for t in datos.chunks(3) {
            let n = (u32::from(t[0]) << 16)
                | (u32::from(*t.get(1).unwrap_or(&0)) << 8)
                | u32::from(*t.get(2).unwrap_or(&0));
            for i in 0..4 {
                if i <= t.len() {
                    s.push(ABC[(n >> (18 - 6 * i)) as usize & 63] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    pub fn decodificar(s: &str) -> Option<Vec<u8>> {
        let b = s.trim_end_matches('=').as_bytes();
        let mut out = Vec::with_capacity(b.len() * 3 / 4);
        let (mut n, mut bits) = (0u32, 0);
        for &c in b {
            let v = ABC.iter().position(|&a| a == c)? as u32;
            n = (n << 6) | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((n >> bits) as u8);
            }
        }
        Some(out)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn ida_y_vuelta() {
            for n in 0..40u8 {
                let datos: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37) ^ 0xA5).collect();
                let s = super::codificar(&datos);
                assert_eq!(s.len() % 4, 0);
                assert_eq!(super::decodificar(&s).as_deref(), Some(&datos[..]));
            }
            assert_eq!(super::codificar(b"Man"), "TWFu");
            assert_eq!(super::codificar(b"Ma"), "TWE=");
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::imp::{borrar_en, guardar_en, leer_en};

    #[test]
    fn guardar_leer_y_borrar() {
        let dir =
            std::env::temp_dir().join(format!("openpatterson-almacen-{}", std::process::id()));
        let d = dir.as_path();
        assert_eq!(leer_en(d, "prueba"), Ok(None));
        guardar_en(d, "prueba", b"hola").unwrap();
        assert_eq!(leer_en(d, "prueba"), Ok(Some(b"hola".to_vec())));
        guardar_en(d, "prueba", b"adios").unwrap();
        assert_eq!(leer_en(d, "prueba"), Ok(Some(b"adios".to_vec())));
        borrar_en(d, "prueba").unwrap();
        borrar_en(d, "prueba").unwrap();
        assert_eq!(leer_en(d, "prueba"), Ok(None));
        assert!(guardar_en(d, "../fuera", b"x").is_err());
        // Algo que está y no se puede leer no es lo mismo que nada.
        std::fs::create_dir_all(d.join("carpeta")).unwrap();
        assert!(leer_en(d, "carpeta").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
