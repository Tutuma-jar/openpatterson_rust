//! Los triángulos de los actores de la shell (F8) frente a la presentación de `nativo_shell`
//! (`tools/nativo/FORMATO.md`, «Presentación»): en la shell, cada `POLY_GT3` de la tabla de ordenación sale con sus
//! tres puntos, sus UV, el color de cada vértice, la página y la paleta, en el orden en que se dibuja. El port da lo
//! mismo con los [`Triangulo`] de [`Shell::dibujos`].

use std::collections::BTreeMap;

use game::shell::dibujo::{Pieza, Triangulo};
use game::shell::flujo::Shell;

/// Un `POLY_GT3` como lo escribe el nativo: el código (0x34, o 0x36 semitransparente), los puntos, las UV
/// (`u | v << 8`), los colores (`r | g << 8 | b << 16`), la página y la paleta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gt3 {
    pub codigo: u8,
    pub xy: [[i16; 2]; 3],
    pub uv: [u16; 3],
    pub rgb: [u32; 3],
    pub tpage: u16,
    pub clut: u16,
}

impl Gt3 {
    /// El del port.
    pub fn de(t: &Triangulo) -> Self {
        Self {
            codigo: 0x34 | (u8::from(t.semi) << 1),
            xy: t.xy,
            uv: t.uv.map(|[u, v]| u16::from(u) | (u16::from(v) << 8)),
            rgb: t
                .colores
                .map(|[r, g, b]| u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)),
            tpage: t.tpage,
            clut: t.clut,
        }
    }

    /// Una línea `  GT3 #k c=34 x,y x,y x,y uv=… rgb=… tpage=… clut=…` del nativo.
    fn leer(l: &str) -> Result<Self, String> {
        let error = || format!("GT3 mal escrito: «{l}»");
        let c: Vec<&str> = l.split_whitespace().collect();
        if c.len() != 10 || c[0] != "GT3" {
            return Err(error());
        }
        let hex = |s: &str, k: &str| -> Result<u32, String> {
            let v = s
                .strip_prefix(k)
                .and_then(|v| v.strip_prefix('='))
                .ok_or_else(error)?;
            u32::from_str_radix(v, 16).map_err(|_| error())
        };
        let lista = |s: &str, k: &str| -> Result<[u32; 3], String> {
            let v = s
                .strip_prefix(k)
                .and_then(|v| v.strip_prefix('='))
                .ok_or_else(error)?;
            let p: Vec<&str> = v.split(',').collect();
            if p.len() != 3 {
                return Err(error());
            }
            let mut r = [0; 3];
            for (d, x) in r.iter_mut().zip(p) {
                *d = u32::from_str_radix(x, 16).map_err(|_| error())?;
            }
            Ok(r)
        };
        let punto = |s: &str| -> Result<[i16; 2], String> {
            let (x, y) = s.split_once(',').ok_or_else(error)?;
            Ok([
                x.parse().map_err(|_| error())?,
                y.parse().map_err(|_| error())?,
            ])
        };
        Ok(Self {
            codigo: hex(c[2], "c")? as u8,
            xy: [punto(c[3])?, punto(c[4])?, punto(c[5])?],
            uv: lista(c[6], "uv")?.map(|x| x as u16),
            rgb: lista(c[7], "rgb")?,
            tpage: hex(c[8], "tpage")? as u16,
            clut: hex(c[9], "clut")? as u16,
        })
    }
}

/// Los `POLY_GT3` de cada paso (`@ n`) de la presentación de `nativo_shell`, en el orden de dibujo.
pub fn leer_nativo(texto: &str) -> Result<BTreeMap<u32, Vec<Gt3>>, String> {
    let mut m: BTreeMap<u32, Vec<Gt3>> = BTreeMap::new();
    let mut paso = None;
    for l in texto.lines() {
        if let Some(p) = l.strip_prefix("@ ") {
            let p = p
                .trim()
                .parse()
                .map_err(|_| format!("paso mal escrito: «{l}»"))?;
            m.entry(p).or_default();
            paso = Some(p);
        } else if let Some(r) = l.strip_prefix("  GT3 ") {
            let p = paso.ok_or("GT3 antes del primer paso")?;
            m.entry(p)
                .or_default()
                .push(Gt3::leer(&format!("GT3 {r}"))?);
        }
    }
    Ok(m)
}

/// Los triángulos que dibujó el port en este paso, en orden. También con [`Shell::negro`] (el paso en que se deja
/// la pantalla): el nativo dibuja esa tabla y luego una vacía, y su paso lleva las dos.
pub fn del_port(s: &Shell) -> Vec<Gt3> {
    s.dibujos
        .iter()
        .filter_map(|d| match d {
            Pieza::Triangulo(t, _) => Some(Gt3::de(t)),
            Pieza::Imagen(_) => None,
        })
        .collect()
}

/// FNV-1a de los triángulos de un paso, campo a campo.
pub fn huella(v: &[Gt3]) -> u32 {
    let mut h = 0x811C_9DC5u32;
    let mut b = |x: u32| {
        for k in x.to_le_bytes() {
            h = (h ^ u32::from(k)).wrapping_mul(0x0100_0193);
        }
    };
    for t in v {
        b(u32::from(t.codigo));
        for p in t.xy {
            b(p[0] as u16 as u32 | (u32::from(p[1] as u16) << 16));
        }
        for k in 0..3 {
            b(u32::from(t.uv[k]));
            b(t.rgb[k]);
        }
        b(u32::from(t.tpage) | (u32::from(t.clut) << 16));
    }
    h
}

/// Los triángulos de cada paso sin los datos del disco (lo que se guarda en `grabaciones/oraculo` como
/// `shell_X.gt3`): `@ paso n=<cuántos> fnv=<huella>`, solo los pasos con alguno.
pub fn filtrar(texto: &str) -> Result<String, String> {
    let mut t =
        String::from("# triángulos de los actores por paso: cuántos y su huella (FNV-1a)\n");
    for (p, v) in leer_nativo(texto)? {
        if !v.is_empty() {
            t.push_str(&format!("@ {p} n={} fnv={:08X}\n", v.len(), huella(&v)));
        }
    }
    Ok(t)
}

/// Cuántos triángulos y su huella por paso: de una presentación entera o de una filtrada ([`filtrar`]). En las dos,
/// los pasos que faltan hasta el último no tienen ninguno.
pub fn resumen(texto: &str) -> Result<BTreeMap<u32, (usize, u32)>, String> {
    let mut m = BTreeMap::new();
    if !texto
        .lines()
        .next()
        .is_some_and(|l| l.starts_with("# triángulos"))
    {
        m = leer_nativo(texto)?
            .into_iter()
            .map(|(p, v)| (p, (v.len(), huella(&v))))
            .collect();
    }
    for l in texto
        .lines()
        .filter(|l| l.starts_with("@ ") && l.contains(" fnv="))
    {
        let error = || format!("línea mal escrita: «{l}»");
        let c: Vec<&str> = l.split_whitespace().collect();
        let p: u32 = c.get(1).and_then(|x| x.parse().ok()).ok_or_else(error)?;
        let n = c
            .get(2)
            .and_then(|x| x.strip_prefix("n=")?.parse().ok())
            .ok_or_else(error)?;
        let h = c
            .get(3)
            .and_then(|x| u32::from_str_radix(x.strip_prefix("fnv=")?, 16).ok())
            .ok_or_else(error)?;
        m.insert(p, (n, h));
    }
    if let Some(&ultimo) = m.keys().next_back() {
        let vacio = (0, huella(&[]));
        for p in 1..ultimo {
            m.entry(p).or_insert(vacio);
        }
    }
    Ok(m)
}

/// Lo distinto: los pasos comparados, los que tienen triángulos, los distintos y el primero.
#[derive(Debug, Default)]
pub struct InformeModelos {
    pub pasos: usize,
    pub con_triangulos: usize,
    pub triangulos: usize,
    pub distintos: usize,
    pub primera: Option<String>,
}

/// Compara paso a paso los del nativo con los del port (los pasos que solo tiene uno no cuentan); con los
/// triángulos del nativo (`detalle`, de una presentación entera), la primera diferencia dice cuál.
pub fn comparar(
    nativo: &BTreeMap<u32, (usize, u32)>,
    port: &BTreeMap<u32, Vec<Gt3>>,
    detalle: Option<&BTreeMap<u32, Vec<Gt3>>>,
) -> InformeModelos {
    let mut inf = InformeModelos::default();
    for (paso, &(n, h)) in nativo {
        let Some(p) = port.get(paso) else {
            continue;
        };
        inf.pasos += 1;
        inf.con_triangulos += usize::from(n > 0);
        inf.triangulos += n;
        if n == p.len() && h == huella(p) {
            continue;
        }
        inf.distintos += 1;
        if inf.primera.is_none() {
            let k = detalle
                .and_then(|d| d.get(paso))
                .and_then(|d| d.iter().zip(p).position(|(a, b)| a != b).map(|k| (k, d[k])));
            inf.primera = Some(match k {
                Some((k, d)) => {
                    format!("paso {paso}, triángulo {k}: nativo {d:?}, port {:?}", p[k])
                }
                None => format!("paso {paso}: nativo {n} triángulos, port {}", p.len()),
            });
        }
    }
    inf
}

impl InformeModelos {
    pub fn texto(&self) -> String {
        format!(
            "pasos comparados: {}, con triángulos: {} ({} triángulos), distintos: {}\nprimera diferencia: {}\n",
            self.pasos,
            self.con_triangulos,
            self.triangulos,
            self.distintos,
            self.primera.as_deref().unwrap_or("ninguna")
        )
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lee_los_gt3_de_la_presentacion() {
        let m = leer_nativo(t0()).unwrap();
        assert_eq!(m[&1], []);
        assert_eq!(
            m[&5],
            [Gt3 {
                codigo: 0x34,
                xy: [[121, 125], [118, 124], [-3, 120]],
                uv: [0x7E0C, 0x7D04, 0x7518],
                rgb: [0x464646, 0xD5D5D5, 0x404040],
                tpage: 9,
                clut: 0x67,
            }]
        );
        let t = Triangulo {
            xy: [[121, 125], [118, 124], [-3, 120]],
            uv: [[0x0C, 0x7E], [0x04, 0x7D], [0x18, 0x75]],
            colores: [[0x46; 3], [0xD5; 3], [0x40; 3]],
            tpage: 9,
            clut: 0x67,
            semi: false,
        };
        assert_eq!(Gt3::de(&t), m[&5][0]);
        // Filtrada, la misma huella y los pasos sin triángulos hasta el último.
        let f = resumen(&filtrar(t0()).unwrap()).unwrap();
        assert_eq!(f, resumen(t0()).unwrap());
        assert_eq!(f[&1], (0, huella(&[])));
        assert_eq!(f[&5].0, 1);
        let inf = comparar(&f, &[(1, vec![]), (5, vec![Gt3::de(&t)])].into(), None);
        assert_eq!((inf.pasos, inf.distintos, inf.triangulos), (2, 0, 1));
        let inf = comparar(&f, &[(5, vec![])].into(), Some(&m));
        assert_eq!(
            inf.primera.as_deref(),
            Some("paso 5: nativo 1 triángulos, port 0")
        );
    }

    fn t0() -> &'static str {
        "# presentación\n@ 1\not n=4 F4:1\n@ 5\not n=2 GT3:2\n  GT3 #6 c=34 121,125 118,124 -3,120 \
         uv=7E0C,7D04,7518 rgb=464646,D5D5D5,404040 tpage=0009 clut=0067\n  FT4 #7 x\n"
    }
}
