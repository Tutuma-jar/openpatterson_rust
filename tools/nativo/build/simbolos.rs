//! Los símbolos del decomp (`config/symbols*.txt`): nombre -> dirección, y si es función.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub enum Clase {
    /// Un dato del juego (cadena, tabla, variable): vive en la RAM en su dirección original.
    Dato(u32),
    /// Una función (del juego o del SDK) en su dirección original.
    Funcion(u32),
    /// Sin dirección conocida: la tiene que dar el arnés.
    Desconocido,
}

pub struct Simbolos {
    tabla: BTreeMap<String, (u32, bool)>,
}

impl Simbolos {
    /// Los símbolos que ve un overlay: los del SLUS (`symbols.txt`), las entradas de los overlays que cita el SLUS
    /// (`symbols.slus_009.74.txt`) y los del overlay (`symbols.<exe>.txt`, que mandan en su espacio).
    pub fn leer(decomp: &Path, exe: &str) -> Simbolos {
        let mut tabla = BTreeMap::new();
        let propio = format!("symbols.{exe}.txt");
        for f in ["symbols.txt", "symbols.slus_009.74.txt", propio.as_str()] {
            let texto = fs::read_to_string(decomp.join("config").join(f))
                .unwrap_or_else(|e| panic!("{f}: {e}"));
            for linea in texto.lines() {
                let (cuerpo, comentario) = match linea.find("//") {
                    Some(i) => (&linea[..i], &linea[i..]),
                    None => (linea, ""),
                };
                let Some((nombre, valor)) = cuerpo.split_once('=') else {
                    continue;
                };
                let nombre = nombre.trim();
                let valor = valor.trim().trim_end_matches(';').trim();
                let Some(hex) = valor.strip_prefix("0x") else {
                    continue;
                };
                let Ok(dir) = u32::from_str_radix(hex, 16) else {
                    continue;
                };
                let funcion = comentario.contains("type:func");
                tabla.insert(nombre.to_string(), (dir, funcion));
            }
        }
        Simbolos { tabla }
    }

    /// Los datos con nombre (no funciones), por dirección.
    pub fn datos(&self) -> Vec<(u32, String)> {
        let mut v: Vec<(u32, String)> = self
            .tabla
            .iter()
            .filter(|(_, (_, f))| !*f)
            .map(|(n, (d, _))| (*d, n.clone()))
            .collect();
        v.sort();
        v
    }

    /// La dirección del primer símbolo detrás de `dir` (para el tamaño de una tabla sin declarar).
    pub fn siguiente(&self, dir: u32) -> Option<u32> {
        self.tabla.values().map(|v| v.0).filter(|&d| d > dir).min()
    }

    pub fn clasificar(&self, nombre: &str) -> Clase {
        if let Some(&(dir, funcion)) = self.tabla.get(nombre) {
            return if funcion {
                Clase::Funcion(dir)
            } else {
                Clase::Dato(dir)
            };
        }
        // Los nombres automáticos de splat llevan la dirección: D_80012345, jtbl_80012345...
        if let Some((pre, hex)) = nombre.rsplit_once('_')
            && matches!(pre, "D" | "jtbl" | "jpt" | "B")
            && hex.len() == 8
            && let Ok(dir) = u32::from_str_radix(hex, 16)
        {
            return Clase::Dato(dir);
        }
        if let Some(hex) = nombre.strip_prefix("func_")
            && hex.len() == 8
            && let Ok(dir) = u32::from_str_radix(hex, 16)
        {
            return Clase::Funcion(dir);
        }
        Clase::Desconocido
    }
}
