//! Lectura mínima de una hoja `.cue`: el archivo de la primera pista y su modo.

use crate::Error;

/// Lo que interesa de una hoja `.cue`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cue {
    /// Nombre del archivo de la primera pista, relativo a la hoja.
    pub file: String,
    /// Modo de la primera pista, por ejemplo `MODE2/2352`.
    pub mode: String,
}

/// Lee la primera línea `FILE` y la primera `TRACK` de la hoja.
pub fn parse(text: &str) -> Result<Cue, Error> {
    let mut file = None;
    let mut mode = None;
    for line in text.lines() {
        let line = line.trim();
        let upper = line.to_ascii_uppercase();
        if file.is_none() && upper.starts_with("FILE ") {
            let rest = line[5..].trim();
            let name = if let Some(stripped) = rest.strip_prefix('"') {
                stripped.split('"').next().unwrap_or("")
            } else {
                rest.split_whitespace().next().unwrap_or("")
            };
            file = Some(name.to_string());
        } else if mode.is_none() && upper.starts_with("TRACK ") {
            mode = upper.split_whitespace().nth(2).map(str::to_string);
        }
    }
    match (file, mode) {
        (Some(file), Some(mode)) if !file.is_empty() => Ok(Cue { file, mode }),
        _ => Err(Error::Cue("falta FILE o TRACK".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hoja_de_una_pista() {
        let cue = parse(
            "FILE \"Medal of Honor (USA).bin\" BINARY\r\n  TRACK 01 MODE2/2352\r\n    INDEX 01 00:00:00\r\n",
        )
        .unwrap();
        assert_eq!(cue.file, "Medal of Honor (USA).bin");
        assert_eq!(cue.mode, "MODE2/2352");
    }

    #[test]
    fn hoja_sin_pista() {
        assert!(parse("FILE a.bin BINARY").is_err());
    }
}
