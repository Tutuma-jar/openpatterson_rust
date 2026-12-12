//! Parches sobre las copias del C del decomp (`parches/*.txt`).
//!
//! Formato: fuera de los bloques, las líneas son comentario (qué se traduce y por qué). Cada cambio:
//!
//! ```text
//! @@ archivo: src/level/sky.c
//! @@ buscar
//! texto exacto (tiene que salir una sola vez)
//! @@ poner
//! texto nuevo
//! @@ fin
//! ```
//!
//! O, para no copiar al repositorio más C del decomp que el necesario, de un texto a otro (los dos incluidos; el
//! segundo, el primero que sale detrás del primero):
//!
//! ```text
//! @@ archivo: src/main/game_800169FC.c
//! @@ desde
//! void VectorNormalS(void) {
//! @@ hasta
//! /* libgte. Parte común
//! @@ poner
//! ...
//! @@ fin
//! ```
//!
//! Si el texto no sale exactamente una vez, la compilación para: el parche ya no vale para ese decomp. Un cambio sobre
//! un archivo que el programa no copia (los de `src/level` en la shell) no se aplica en ese programa.

use std::fs;
use std::path::Path;

pub fn aplicar(dir: &Path, c: &Path, _exe: &str) -> Vec<String> {
    let mut aplicados = Vec::new();
    let mut archivos: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    archivos.sort();
    for p in archivos {
        if p.extension().is_none_or(|x| x != "txt") {
            continue;
        }
        let texto = fs::read_to_string(&p).unwrap().replace("\r\n", "\n");
        let nombre = p.file_name().unwrap().to_string_lossy().to_string();
        let mut lineas = texto.lines().peekable();
        let mut n = 0;
        while let Some(l) = lineas.next() {
            let Some(archivo) = l.strip_prefix("@@ archivo: ") else {
                continue;
            };
            let archivo = archivo.trim();
            let modo = lineas.next();
            assert!(
                matches!(modo, Some("@@ buscar") | Some("@@ desde")),
                "{nombre}: falta «@@ buscar» o «@@ desde» tras {archivo}"
            );
            let mut buscar = Vec::new();
            let mut hasta: Option<Vec<&str>> = None;
            for l in lineas.by_ref() {
                if l == "@@ poner" {
                    break;
                }
                if l == "@@ hasta" {
                    hasta = Some(Vec::new());
                    continue;
                }
                match hasta.as_mut() {
                    Some(h) => h.push(l),
                    None => buscar.push(l),
                }
            }
            let mut poner = Vec::new();
            for l in lineas.by_ref() {
                if l == "@@ fin" {
                    break;
                }
                poner.push(l);
            }
            let buscar = buscar.join("\n");
            let poner = poner.join("\n");
            let ruta = c.join(archivo);
            if !ruta.exists() {
                continue;
            }
            let original = fs::read_to_string(&ruta)
                .unwrap_or_else(|e| panic!("{nombre}: {archivo}: {e}"))
                .replace("\r\n", "\n");
            let veces = original.matches(&buscar).count();
            assert!(
                veces == 1,
                "{nombre}: en {archivo} el texto buscado sale {veces} veces:\n{buscar}"
            );
            let nuevo = match hasta {
                None => original.replacen(&buscar, &poner, 1),
                Some(h) => {
                    let h = h.join("\n");
                    let i = original.find(&buscar).unwrap();
                    let j = original[i..]
                        .find(&h)
                        .unwrap_or_else(|| panic!("{nombre}: {archivo}: sin «hasta»:\n{h}"));
                    let fin = i + j + h.len();
                    format!("{}{}{}", &original[..i], poner, &original[fin..])
                }
            };
            fs::write(&ruta, nuevo).unwrap();
            n += 1;
        }
        aplicados.push(format!("{nombre}: {n} cambios"));
    }
    aplicados
}
