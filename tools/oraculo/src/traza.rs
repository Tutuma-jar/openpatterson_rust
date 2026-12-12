//! La traza por paso en el formato del nativo (`tools/nativo/FORMATO.md`, «Traza»):
//!
//! ```text
//! # traza del nativo v1 mision=1 nivel=1 dificultad=1 semilla=0
//! @ 1
//! rand.semilla=2359694016
//! + jugador.obj
//! jugador.obj.pos.x=-850788352
//! - obj[00070006]
//! ```
//!
//! Cada bloque `@ N` lleva los campos que cambiaron desde el anterior (el primero, todos) y las
//! regiones que aparecen (`+`) o desaparecen (`-`). El port escribe el suyo igual ([`Escritor`]).

use std::collections::{BTreeMap, BTreeSet};

/// El estado completo en un paso: cada campo con su valor y las regiones vivas.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Estado {
    pub campos: BTreeMap<String, String>,
    pub regiones: BTreeSet<String>,
}

impl Estado {
    /// El valor de un campo.
    pub fn get(&self, clave: &str) -> Option<&str> {
        self.campos.get(clave).map(String::as_str)
    }

    /// El valor numérico de un campo.
    pub fn numero(&self, clave: &str) -> Option<i64> {
        self.get(clave)?.parse().ok()
    }

    /// Quita la región `r` con sus campos (y los de sus subregiones: `obj[H]` se lleva `obj[H].ctl`).
    fn quitar(&mut self, r: &str) {
        let prefijo = format!("{r}.");
        self.regiones.retain(|x| x != r && !x.starts_with(&prefijo));
        let claves: Vec<String> = self
            .campos
            .range(prefijo.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefijo))
            .map(|(k, _)| k.clone())
            .collect();
        for k in claves {
            self.campos.remove(&k);
        }
    }
}

/// Recorre la traza `texto` y llama a `f` con el número y el estado de cada paso, en orden. Para si
/// `f` devuelve `false`. Devuelve la cabecera (la línea `#` del principio, sin `# `).
pub fn recorrer(texto: &str, mut f: impl FnMut(u32, &Estado) -> bool) -> Result<String, String> {
    let mut cabecera = String::new();
    let mut estado = Estado::default();
    let mut paso: Option<u32> = None;
    for (n, l) in texto.lines().enumerate() {
        if let Some(c) = l.strip_prefix("# ") {
            if cabecera.is_empty() && paso.is_none() {
                cabecera = c.to_string();
            }
            continue;
        }
        if l.is_empty() {
            continue;
        }
        if let Some(p) = l.strip_prefix("@ ") {
            if let Some(anterior) = paso
                && !f(anterior, &estado)
            {
                return Ok(cabecera);
            }
            paso = Some(
                p.trim()
                    .parse()
                    .map_err(|e| format!("línea {}: {e}", n + 1))?,
            );
        } else if let Some(r) = l.strip_prefix("+ ") {
            estado.quitar(r);
            estado.regiones.insert(r.to_string());
        } else if let Some(r) = l.strip_prefix("- ") {
            estado.quitar(r);
        } else if let Some((k, v)) = l.split_once('=') {
            estado.campos.insert(k.to_string(), v.to_string());
        } else {
            return Err(format!("línea {}: no se entiende «{l}»", n + 1));
        }
    }
    if let Some(p) = paso {
        f(p, &estado);
    }
    Ok(cabecera)
}

/// Los estados de todos los pasos (para trazas cortas; las largas, mejor con [`recorrer`]).
pub fn estados(texto: &str) -> Result<Vec<(u32, Estado)>, String> {
    let mut v = Vec::new();
    recorrer(texto, |p, e| {
        v.push((p, e.clone()));
        true
    })?;
    Ok(v)
}

/// Escribe una traza bloque a bloque, con solo lo que cambia.
#[derive(Debug, Default)]
pub struct Escritor {
    anterior: Estado,
    texto: String,
}

impl Escritor {
    /// Empieza con la cabecera `cabecera` (sin `# `).
    pub fn new(cabecera: &str) -> Self {
        Self {
            anterior: Estado::default(),
            texto: format!("# {cabecera}\n"),
        }
    }

    /// Añade el bloque del paso `paso` con el estado `e`.
    pub fn bloque(&mut self, paso: u32, e: &Estado) {
        let t = &mut self.texto;
        *t += &format!("@ {paso}\n");
        // Las semillas van en cada bloque, como en el nativo.
        if let Some(s) = e.get("rand.semilla") {
            *t += &format!("rand.semilla={s}\n");
        }
        for r in self.anterior.regiones.difference(&e.regiones) {
            *t += &format!("- {r}\n");
        }
        let nuevas: BTreeSet<&String> = e.regiones.difference(&self.anterior.regiones).collect();
        for r in &nuevas {
            *t += &format!("+ {r}\n");
        }
        for (k, v) in &e.campos {
            if k == "rand.semilla" {
                continue;
            }
            let region_nueva = nuevas.iter().any(|r| k.starts_with(&format!("{r}.")));
            if region_nueva || self.anterior.campos.get(k) != Some(v) {
                *t += &format!("{k}={v}\n");
            }
        }
        self.anterior = e.clone();
    }

    pub fn texto(self) -> String {
        self.texto
    }
}

/// La traza `texto` con solo lo que se compara con el port (lo que se guarda en el repo,
/// `grabaciones/oraculo`):
///
/// - los campos que pide `conservar` y cuyo valor es un número (sin punteros ni nombres de función);
/// - de los objetos `obj[H]`, solo los de los tipos `tipos` (por su campo `type`), con su `+`/`-`;
/// - de las demás regiones, solo `jugador.obj`.
pub fn filtrar(texto: &str, conservar: impl Fn(&str) -> bool, tipos: &[u32]) -> String {
    // El tipo de cada objeto: los handles no se repiten (llevan el número de serie).
    let mut tipo: BTreeMap<&str, u32> = BTreeMap::new();
    for l in texto.lines() {
        if let Some((k, v)) = l.split_once('=')
            && let Some(r) = k.strip_suffix(".type")
            && r.starts_with("obj[")
            && !r.contains('.')
        {
            tipo.insert(r, v.parse().unwrap_or(u32::MAX));
        }
    }
    let objeto_que_entra = |r: &str| tipo.get(r).is_some_and(|t| tipos.contains(t));
    let region_de = |k: &str| -> Option<String> {
        let r = k.strip_prefix("obj[")?;
        let fin = r.find(']')?;
        Some(format!("obj[{}]", &r[..fin]))
    };
    let mut s = String::new();
    for l in texto.lines() {
        let entra = if l.starts_with('#') || l.starts_with("@ ") {
            true
        } else if let Some(r) = l.strip_prefix("+ ").or_else(|| l.strip_prefix("- ")) {
            r == "jugador.obj" || objeto_que_entra(r)
        } else if let Some((k, v)) = l.split_once('=') {
            let objeto = region_de(k).is_none_or(|r| objeto_que_entra(&r));
            objeto && conservar(k) && v.parse::<i64>().is_ok()
        } else {
            false
        };
        if entra {
            s += l;
            s.push('\n');
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "# traza del nativo v1 mision=1
@ 1
rand.semilla=5
+ jugador.obj
jugador.obj.pos.x=10
jugador.obj.onUpdate=&Player_Update
+ obj[00070006]
obj[00070006].type=5122
+ obj[00070006].ctl
obj[00070006].ctl.a=1
@ 3
rand.semilla=6
jugador.obj.pos.x=11
- obj[00070006]
";

    #[test]
    fn deltas() {
        let v = estados(T).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, 1);
        assert_eq!(v[0].1.numero("obj[00070006].ctl.a"), Some(1));
        assert_eq!(v[1].0, 3);
        assert_eq!(v[1].1.numero("jugador.obj.pos.x"), Some(11));
        assert_eq!(v[1].1.get("obj[00070006].type"), None);
        assert_eq!(v[1].1.regiones.len(), 1);
    }

    #[test]
    fn escribir_y_leer() {
        let v = estados(T).unwrap();
        let mut w = Escritor::new("traza del nativo v1 mision=1");
        for (p, e) in &v {
            w.bloque(*p, e);
        }
        let otra = estados(&w.texto()).unwrap();
        assert_eq!(otra, v);
    }

    #[test]
    fn solo_numeros() {
        let f = filtrar(T, |k| !k.contains(".ctl."), &[5122]);
        assert!(!f.contains("onUpdate"));
        assert!(!f.contains("ctl.a"));
        assert!(!f.contains("+ obj[00070006].ctl"));
        assert!(f.contains("+ obj[00070006]\n"));
        assert!(f.contains("- obj[00070006]\n"));
        assert!(f.contains("jugador.obj.pos.x=11"));
        let g = filtrar(T, |_| true, &[1]);
        assert!(!g.contains("obj[00070006]"));
    }
}
