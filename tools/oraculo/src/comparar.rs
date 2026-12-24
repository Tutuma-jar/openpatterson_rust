//! Compara la traza del nativo con el estado del port paso a paso.
//!
//! - Solo se miran los pasos que están en las dos (el nativo escribe un bloque por fotograma; el
//!   primero tras la carga da dos pasos) y los campos que vuelca el port ([`crate::volcado`]).
//! - Los objetos de los tipos que vuelca el port se emparejan por tipo y orden de alta (el número de
//!   serie del handle del nativo, sus 16 bits altos); si en un tipo no hay los mismos en los dos, por
//!   posición, el más cercano primero. Lo que no se empareja se informa aparte, y que el número de
//!   objetos de un tipo no cuadre es también una diferencia.
//! - Da la primera diferencia (paso y campo) y la primera de cada campo.

use std::collections::BTreeMap;

use crate::traza::{self, Estado};
use crate::volcado::{self, EstadoPort, ObjPort};

/// Un objeto del nativo de un tipo que vuelca el port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjNativo {
    /// `obj[HANDLE]`.
    pub region: String,
    pub tipo: u32,
    /// El número de serie del handle (orden de alta).
    pub serie: u32,
    pub pos: [i32; 3],
}

/// Los objetos del nativo de los tipos de `tipos` en `e`, por orden de alta.
pub fn objetos_nativo(e: &Estado, tipos: &[u32]) -> Vec<ObjNativo> {
    let mut v: Vec<ObjNativo> = e
        .regiones
        .iter()
        .filter_map(|r| {
            let h = r.strip_prefix("obj[")?.strip_suffix(']')?;
            let handle = u32::from_str_radix(h, 16).ok()?;
            let tipo = e.numero(&format!("{r}.type"))? as u32;
            if !tipos.contains(&tipo) {
                return None;
            }
            let c = |k: &str| e.numero(&format!("{r}.pos.{k}")).unwrap_or(0) as i32;
            Some(ObjNativo {
                region: r.clone(),
                tipo,
                serie: handle >> 16,
                pos: [c("x"), c("y"), c("z")],
            })
        })
        .collect();
    v.sort_by_key(|o| (o.tipo, o.serie));
    v
}

/// Cómo quedan emparejados los objetos de un paso.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Emparejamiento {
    /// Índices en los objetos del nativo y del port.
    pub pares: Vec<(usize, usize)>,
    pub solo_nativo: Vec<usize>,
    pub solo_port: Vec<usize>,
    /// Los tipos que se emparejaron por posición porque no había los mismos.
    pub por_posicion: Vec<u32>,
}

/// Empareja los objetos del nativo con los del port.
pub fn emparejar(nativo: &[ObjNativo], port: &[ObjPort]) -> Emparejamiento {
    let mut r = Emparejamiento::default();
    let mut tipos: Vec<u32> = nativo
        .iter()
        .map(|o| o.tipo)
        .chain(port.iter().map(|o| o.tipo))
        .collect();
    tipos.sort_unstable();
    tipos.dedup();
    for t in tipos {
        let mut n: Vec<usize> = (0..nativo.len()).filter(|&i| nativo[i].tipo == t).collect();
        let mut p: Vec<usize> = (0..port.len()).filter(|&i| port[i].tipo == t).collect();
        n.sort_by_key(|&i| nativo[i].serie);
        p.sort_by_key(|&i| port[i].orden);
        if n.len() == p.len() {
            r.pares.extend(n.into_iter().zip(p));
            continue;
        }
        r.por_posicion.push(t);
        // Por posición: el par más cercano de los que quedan, hasta que se acabe un lado.
        let dist = |a: [i32; 3], b: [i32; 3]| -> i64 {
            (0..3)
                .map(|k| (i64::from(a[k]) - i64::from(b[k])).abs())
                .sum()
        };
        while !n.is_empty() && !p.is_empty() {
            let (mut mejor, mut d) = ((0, 0), i64::MAX);
            for (a, &i) in n.iter().enumerate() {
                for (b, &j) in p.iter().enumerate() {
                    let x = dist(nativo[i].pos, port[j].pos);
                    if x < d {
                        (mejor, d) = ((a, b), x);
                    }
                }
            }
            r.pares.push((n.remove(mejor.0), p.remove(mejor.1)));
        }
        r.solo_nativo.extend(n);
        r.solo_port.extend(p);
    }
    r
}

/// Una diferencia: en qué paso, qué campo (con el nombre del nativo; en un objeto,
/// `obj[HANDLE].campo`) y los dos valores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diferencia {
    pub paso: u32,
    pub campo: String,
    pub nativo: String,
    pub port: String,
}

impl std::fmt::Display for Diferencia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "paso {} {}: nativo {} port {}",
            self.paso, self.campo, self.nativo, self.port
        )
    }
}

/// El resultado de comparar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Informe {
    /// Pasos que se miraron (los que están en las dos).
    pub pasos: usize,
    /// El último paso del nativo y del port.
    pub ultimo_nativo: u32,
    pub ultimo_port: u32,
    pub primera: Option<Diferencia>,
    /// La primera diferencia de cada campo (los de objeto, por su nombre dentro del objeto:
    /// `obj.pos.x`), y cuántos pasos difiere.
    pub por_campo: BTreeMap<String, (Diferencia, usize)>,
    /// Objetos sin pareja: (paso de la primera vez, región o nombre, cuántos pasos).
    pub sin_pareja: BTreeMap<String, (u32, usize)>,
}

impl Informe {
    /// Un resumen de varias líneas.
    pub fn texto(&self) -> String {
        let mut s = format!(
            "{} pasos comparados (nativo hasta el {}, port hasta el {})\n",
            self.pasos, self.ultimo_nativo, self.ultimo_port
        );
        match &self.primera {
            None => s += "igual\n",
            Some(d) => s += &format!("primera diferencia: {d}\n"),
        }
        for (campo, (d, n)) in &self.por_campo {
            s += &format!("  {campo}: desde el paso {} ({n} pasos): {d}\n", d.paso);
        }
        for (r, (p, n)) in &self.sin_pareja {
            s += &format!("  sin pareja {r}: desde el paso {p} ({n} pasos)\n");
        }
        s
    }

    fn anotar(&mut self, d: Diferencia, campo_general: String) {
        if self.primera.is_none() {
            self.primera = Some(d.clone());
        }
        self.por_campo
            .entry(campo_general)
            .and_modify(|(_, n)| *n += 1)
            .or_insert((d, 1));
    }
}

/// Los campos de ángulo que el C acumula en un `s32` sin dar la vuelta (`PlayerCtl.yaw` y el `Obj.rot.y` del jugador) y el port lleva en
/// una vuelta (4096 en 16.16, [`sim::fijo::Angulo`]).
pub const ANGULOS: [&str; 2] = ["jugador.ctl.yaw", "jugador.obj.rot.y"];

/// Si `vn` y `vp` son el mismo ángulo de un campo de [`ANGULOS`] (iguales módulo una vuelta).
pub fn angulo(k: &str, vn: &str, vp: &str) -> bool {
    match (vn.parse::<i32>(), vp.parse::<i32>()) {
        (Ok(a), Ok(b)) if ANGULOS.contains(&k) => a.wrapping_sub(b) & 0x0FFF_FFFF == 0,
        _ => false,
    }
}

/// Compara el estado del nativo `n` con el del port `p` en el paso `paso`, y lo anota en `inf`.
pub fn comparar_paso(inf: &mut Informe, paso: u32, n: &Estado, p: &EstadoPort) {
    inf.pasos += 1;
    // Globales y jugador.
    for (k, vp) in &p.globales {
        let vn = n.get(k).unwrap_or("-");
        if vn != vp && !angulo(k, vn, vp) {
            inf.anotar(
                Diferencia {
                    paso,
                    campo: k.clone(),
                    nativo: vn.into(),
                    port: vp.clone(),
                },
                k.clone(),
            );
        }
    }
    // Un jugador en el nativo y no en el port (o al revés).
    if n.regiones.contains("jugador.obj") != p.globales.contains_key("jugador.obj.pos.x") {
        inf.anotar(
            Diferencia {
                paso,
                campo: "jugador.obj".into(),
                nativo: n.regiones.contains("jugador.obj").to_string(),
                port: p.globales.contains_key("jugador.obj.pos.x").to_string(),
            },
            "jugador.obj".into(),
        );
    }
    // Objetos.
    let on = objetos_nativo(n, &volcado::TIPOS);
    let e = emparejar(&on, &p.objetos);
    for &(i, j) in &e.pares {
        let r = &on[i].region;
        for (k, vp) in &p.objetos[j].campos {
            let vn = n.get(&format!("{r}.{k}")).unwrap_or("-");
            if vn != vp {
                inf.anotar(
                    Diferencia {
                        paso,
                        campo: format!("{r}.{k}"),
                        nativo: vn.into(),
                        port: vp.clone(),
                    },
                    format!("obj({:04X}).{k}", on[i].tipo),
                );
            }
        }
    }
    for t in volcado::TIPOS {
        let a = on.iter().filter(|o| o.tipo == t).count();
        let b = p.objetos.iter().filter(|o| o.tipo == t).count();
        if a != b {
            inf.anotar(
                Diferencia {
                    paso,
                    campo: format!("objetos de tipo {t:04X}"),
                    nativo: a.to_string(),
                    port: b.to_string(),
                },
                format!("objetos de tipo {t:04X}"),
            );
        }
    }
    let nombres = e
        .solo_nativo
        .iter()
        .map(|&i| format!("nativo {}", on[i].region))
        .chain(
            e.solo_port
                .iter()
                .map(|&j| format!("port {}", EstadoPort::region(&p.objetos[j]))),
        );
    for nombre in nombres {
        inf.sin_pareja
            .entry(nombre)
            .and_modify(|(_, c)| *c += 1)
            .or_insert((paso, 1));
    }
}

/// Compara la traza del nativo `texto` con los estados del port por paso (`port[k]` es el estado
/// tras el paso `k`; `port[0]`, el de antes del primero).
pub fn comparar(texto: &str, port: &[EstadoPort]) -> Result<Informe, String> {
    let mut inf = Informe {
        ultimo_port: port.len().saturating_sub(1) as u32,
        ..Default::default()
    };
    traza::recorrer(texto, |paso, n| {
        inf.ultimo_nativo = paso;
        if let Some(p) = port.get(paso as usize) {
            comparar_paso(&mut inf, paso, n, p);
        }
        true
    })?;
    Ok(inf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(tipo: u32, orden: usize, x: i32) -> ObjPort {
        ObjPort {
            tipo,
            orden,
            pos: [x, 0, 0],
            campos: [("pos.x".to_string(), x.to_string())].into(),
        }
    }

    fn nat(region: &str, tipo: u32, serie: u32, x: i32) -> ObjNativo {
        ObjNativo {
            region: region.into(),
            tipo,
            serie,
            pos: [x, 0, 0],
        }
    }

    #[test]
    fn por_orden_y_por_posicion() {
        let n = [
            nat("obj[00090001]", 0x1402, 9, 50),
            nat("obj[00050002]", 0x1402, 5, 10),
            nat("obj[00060003]", 0x1405, 6, 100),
        ];
        let p = [
            obj(0x1402, 0, 11),
            obj(0x1402, 1, 49),
            obj(0x1405, 0, 0),
            obj(0x1405, 1, 98),
        ];
        let e = emparejar(&n, &p);
        // Los soldados, por orden de alta: la serie 5 con el primero del port.
        assert!(e.pares.contains(&(1, 0)) && e.pares.contains(&(0, 1)));
        // Los perros no cuadran: por posición, y uno sin pareja.
        assert_eq!(e.por_posicion, vec![0x1405]);
        assert!(e.pares.contains(&(2, 3)));
        assert_eq!(e.solo_port, vec![2]);
    }

    #[test]
    fn primera_diferencia() {
        let t = "# t\n@ 1\nrand.semilla=1\ng.g_TickCount=1\n@ 3\nrand.semilla=2\ng.g_TickCount=3\n";
        let p = |paso: u32, s: u32| EstadoPort {
            globales: [
                ("g.g_TickCount".to_string(), paso.to_string()),
                ("rand.semilla".to_string(), s.to_string()),
            ]
            .into(),
            objetos: vec![],
        };
        let port = [p(0, 0), p(1, 1), p(2, 2), p(3, 9)];
        let inf = comparar(t, &port).unwrap();
        assert_eq!(inf.pasos, 2);
        let d = inf.primera.unwrap();
        assert_eq!((d.paso, d.campo.as_str()), (3, "rand.semilla"));
        assert_eq!((d.nativo.as_str(), d.port.as_str()), ("2", "9"));
    }
}
