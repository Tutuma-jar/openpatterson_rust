//! El registro de llamadas (`--llamadas`) y la cobertura (`--cobertura`) del nativo
//! (`tools/nativo/FORMATO.md`).

use std::collections::BTreeMap;

/// Las funciones que corrieron hasta el paso `paso`, desde la línea anterior del registro (las de
/// ese fotograma), con sus veces. `None` si el registro acaba antes.
pub fn del_paso(texto: &str, paso: u32) -> Option<(u32, Vec<(String, u32)>)> {
    for l in texto.lines() {
        let Some((n, resto)) = l.split_once(':') else {
            continue;
        };
        let Ok(n) = n.trim().parse::<u32>() else {
            continue;
        };
        if n >= paso {
            let v = resto
                .split_whitespace()
                .filter_map(|t| {
                    let (f, k) = t.split_once('=')?;
                    Some((f.to_string(), k.parse().ok()?))
                })
                .collect();
            return Some((n, v));
        }
    }
    None
}

/// Una línea de la cobertura: veces que corrió, primer paso (−1 si nunca) y dónde está.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cobertura {
    pub veces: u64,
    pub primer_paso: i64,
    pub donde: String,
}

/// Lee un archivo de cobertura.
pub fn cobertura(texto: &str) -> BTreeMap<String, Cobertura> {
    texto
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut c = l.splitn(4, '\t');
            let f = c.next()?.to_string();
            let veces = c.next()?.parse().ok()?;
            let primer_paso = c.next()?.parse().ok()?;
            let donde = c.next().unwrap_or("").to_string();
            Some((
                f,
                Cobertura {
                    veces,
                    primer_paso,
                    donde,
                },
            ))
        })
        .collect()
}

/// Junta varias coberturas: las veces se suman y el primer paso es el menor de los que corrieron.
pub fn juntar(a: &mut BTreeMap<String, Cobertura>, b: &BTreeMap<String, Cobertura>) {
    for (f, c) in b {
        a.entry(f.clone())
            .and_modify(|x| {
                x.veces += c.veces;
                if c.primer_paso >= 0 && (x.primer_paso < 0 || c.primer_paso < x.primer_paso) {
                    x.primer_paso = c.primer_paso;
                }
            })
            .or_insert_with(|| c.clone());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn registro() {
        let t = "1: A=2 B=1\n3: C=4\n";
        assert_eq!(super::del_paso(t, 2).unwrap(), (3, vec![("C".into(), 4)]));
        assert_eq!(super::del_paso(t, 1).unwrap().1.len(), 2);
        assert!(super::del_paso(t, 4).is_none());
    }

    #[test]
    fn coberturas() {
        let mut a = super::cobertura("# x\nF\t0\t-1\ta.c:1\nG\t3\t5\tb.c:2\n");
        let b = super::cobertura("F\t2\t9\ta.c:1\nG\t1\t2\tb.c:2\n");
        super::juntar(&mut a, &b);
        assert_eq!((a["F"].veces, a["F"].primer_paso), (2, 9));
        assert_eq!((a["G"].veces, a["G"].primer_paso), (4, 2));
    }
}
