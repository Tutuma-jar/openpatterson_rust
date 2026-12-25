//! El comparador P: la presentación por paso del nativo (`--presentacion`, `tools/nativo/FORMATO.md`,
//! «Presentación») frente a la del port.
//!
//! El nativo da, por paso, la tabla de ordenación dibujada (`ot`), los encendidos de voces de la SPU (`spu`) y
//! cada `Sound_Play` con sus argumentos (`sonido`). El port no tiene tabla de ordenación (dibuja mallas con
//! wgpu) ni SPU (mezcla él): de lo que manda a la pantalla y a los altavoces solo tiene lo mismo que el juego en
//! los sonidos pedidos, [`sim::Mundo::sonidos`], que son los argumentos de `Sound_Play`. Se comparan esos, paso
//! a paso y como conjunto (el orden dentro del paso depende del orden de los objetos); la tabla de ordenación
//! y la SPU se leen y se resumen, para el informe y para comparar el nativo consigo mismo.

use std::collections::BTreeMap;

use sim::Grabacion;

/// Los argumentos de un `Sound_Play` (sin el objeto).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SonidoP {
    pub banco: i32,
    pub muestra: i32,
    pub vol: i32,
    pub vol_azar: i32,
    pub tono: i32,
    pub tono_azar: i32,
    pub bucle: i32,
    pub alcance: i32,
    pub banderas: i32,
}

impl std::fmt::Display for SonidoP {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "banco={} muestra={} vol={} vol_azar={} tono={} tono_azar={} bucle={} alcance={} banderas={}",
            self.banco,
            self.muestra,
            self.vol,
            self.vol_azar,
            self.tono,
            self.tono_azar,
            self.bucle,
            self.alcance,
            self.banderas
        )
    }
}

/// Un paso de la presentación del nativo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PasoP {
    pub paso: u32,
    /// Primitivas por clase (`FT4`, `GT3`…), sumadas las tablas del paso.
    pub ot: BTreeMap<String, u32>,
    pub primitivas_2d: u32,
    pub encendidos: u32,
    pub sonidos: Vec<SonidoP>,
}

fn campo(l: &str, k: &str) -> Option<i32> {
    l.split_whitespace()
        .find_map(|c| c.strip_prefix(k)?.strip_prefix('='))?
        .parse()
        .ok()
}

/// Lee la presentación del nativo.
pub fn leer(texto: &str) -> Result<Vec<PasoP>, String> {
    let mut v: Vec<PasoP> = Vec::new();
    for (n, l) in texto.lines().enumerate() {
        let error = |e: &str| format!("línea {}: {e}: «{l}»", n + 1);
        if let Some(p) = l.strip_prefix("@ ") {
            v.push(PasoP {
                paso: p.trim().parse().map_err(|_| error("paso"))?,
                ..Default::default()
            });
            continue;
        }
        if l.starts_with('#') || l.trim().is_empty() {
            continue;
        }
        let Some(p) = v.last_mut() else {
            return Err(error("antes del primer paso"));
        };
        if let Some(r) = l.strip_prefix("ot ") {
            for c in r.split_whitespace().skip(1) {
                if let Some((k, x)) = c.split_once(':') {
                    *p.ot.entry(k.into()).or_default() +=
                        x.parse::<u32>().map_err(|_| error("ot"))?;
                }
            }
        } else if l.starts_with("  ") {
            p.primitivas_2d += 1;
        } else if l.starts_with("spu ") {
            p.encendidos += 1;
        } else if l.starts_with("sonido ") {
            let c = |k: &str| campo(l, k).ok_or_else(|| error(k));
            p.sonidos.push(SonidoP {
                banco: c("banco")?,
                muestra: c("muestra")?,
                vol: c("vol")?,
                vol_azar: c("vol_azar")?,
                tono: c("tono")?,
                tono_azar: c("tono_azar")?,
                bucle: c("bucle")?,
                alcance: c("alcance")?,
                banderas: c("banderas")?,
            });
        }
    }
    Ok(v)
}

/// La presentación del nativo sin las líneas `voces` ni el detalle de las primitivas 2D (lo que se guarda en `grabaciones/oraculo` como
/// `X.presentacion`): los pasos, el resumen de cada tabla, los encendidos de la SPU y los sonidos.
pub fn filtrar(texto: &str) -> String {
    texto
        .lines()
        .filter(|l| !l.starts_with("  ") && !l.starts_with("voces "))
        .map(|l| {
            format!(
                "{l}
"
            )
        })
        .collect()
}

/// Los sonidos que pide el port en cada paso al reproducir `g` (como [`crate::correr::port`]): el índice `i`
/// es el paso `i + 1`.
pub fn port<R: std::io::Read + std::io::Seek>(
    disco: &mut disc::Disc<R>,
    g: &Grabacion,
) -> Result<Vec<Vec<SonidoP>>, String> {
    let o = &g.arranque.partida;
    let mut nivel = game::nivel::cargar_con(disco, &g.arranque.nivel, o)?;
    let mut mundo = game::partida::crear(&nivel, &g.arranque);
    let mut esc = game::escenario::escenario(&nivel);
    let mut v = Vec::new();
    for c in &g.comandos {
        mundo.paso(&esc, c);
        v.push(
            mundo
                .sonidos
                .iter()
                .map(|s| SonidoP {
                    banco: i32::from(s.banco),
                    muestra: i32::from(s.muestra),
                    vol: s.volumen,
                    vol_azar: s.volumen_azar,
                    tono: s.tono,
                    tono_azar: s.tono_azar,
                    bucle: i32::from(s.bucle),
                    alcance: i32::from(s.alcance),
                    banderas: i32::from(s.banderas),
                })
                .collect(),
        );
        game::partida::seguir(disco, &g.arranque, &mut nivel, &mut esc, &mut mundo)?;
    }
    Ok(v)
}

/// El resultado del comparador P.
#[derive(Debug, Default)]
pub struct InformeP {
    pub pasos: usize,
    /// Pasos con los mismos sonidos pedidos.
    pub iguales: usize,
    /// La primera diferencia: paso, lo que solo pidió el nativo y lo que solo pidió el port.
    pub primera: Option<(u32, Vec<SonidoP>, Vec<SonidoP>)>,
    pub sonidos_nativo: usize,
    pub sonidos_port: usize,
    /// Resumen del nativo: primitivas por clase en todos los pasos, primitivas 2D y encendidos de la SPU.
    pub ot: BTreeMap<String, u64>,
    pub primitivas_2d: u64,
    pub encendidos: u64,
}

impl InformeP {
    pub fn texto(&self) -> String {
        let mut t = format!(
            "{} pasos; sonidos: {} iguales; {} pedidos en el nativo, {} en el port\n",
            self.pasos, self.iguales, self.sonidos_nativo, self.sonidos_port
        );
        match &self.primera {
            None => t.push_str("primera diferencia de sonidos: ninguna\n"),
            Some((p, n, q)) => {
                t.push_str(&format!("primera diferencia de sonidos: paso {p}\n"));
                for s in n {
                    t.push_str(&format!("  solo nativo: {s}\n"));
                }
                for s in q {
                    t.push_str(&format!("  solo port: {s}\n"));
                }
            }
        }
        let ot: Vec<String> = self.ot.iter().map(|(k, v)| format!("{k}:{v}")).collect();
        t.push_str(&format!(
            "nativo (sin pareja en el port): ot {}; 2D {}; encendidos de la SPU {}\n",
            ot.join(" "),
            self.primitivas_2d,
            self.encendidos
        ));
        t
    }
}

/// Lo que está en `a` y no en `b`, como conjuntos con repetición.
fn resta(a: &[SonidoP], b: &[SonidoP]) -> Vec<SonidoP> {
    let mut b: Vec<SonidoP> = b.to_vec();
    let mut r = Vec::new();
    for s in a {
        match b.iter().position(|x| x == s) {
            Some(i) => {
                b.swap_remove(i);
            }
            None => r.push(s.clone()),
        }
    }
    r
}

/// Compara la presentación del nativo con los sonidos del port (índice `i` = paso `i + 1`).
///
/// Un paso del nativo que salta números (tras la carga, `g_TickCount` pasa de 1 a 3 y ese fotograma corre dos
/// pasos de lógica: `Obj_UpdateAll` dos veces) se compara con todos los pasos del port desde el anterior del
/// nativo: los sonidos de los dos pasos de lógica caen en el mismo paso del nativo.
pub fn comparar(nativo: &[PasoP], port: &[Vec<SonidoP>]) -> InformeP {
    let mut inf = InformeP::default();
    let mut anterior = 0usize;
    for n in nativo {
        for (k, v) in &n.ot {
            *inf.ot.entry(k.clone()).or_default() += u64::from(*v);
        }
        inf.primitivas_2d += u64::from(n.primitivas_2d);
        inf.encendidos += u64::from(n.encendidos);
        if n.paso == 0 {
            continue;
        }
        let paso = n.paso as usize;
        let desde = std::mem::replace(&mut anterior, paso);
        if port.get(paso - 1).is_none() {
            continue;
        }
        let p: Vec<SonidoP> = port[desde.min(paso - 1)..paso].concat();
        let p = &p;
        inf.pasos += 1;
        inf.sonidos_nativo += n.sonidos.len();
        inf.sonidos_port += p.len();
        let (a, b) = (resta(&n.sonidos, p), resta(p, &n.sonidos));
        if a.is_empty() && b.is_empty() {
            inf.iguales += 1;
        } else if inf.primera.is_none() {
            inf.primera = Some((n.paso, a, b));
        }
    }
    inf
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const P: &str = "# presentación del nativo v1 programa=nativo_level
@ 1
ot n=4 FT4:2 TILE:1 MODO:1
  TILE 0,0 320x240 rgb=000000
spu voz=0 dir=01010 tono=0800 vol=12288,12288
sonido banco=0 muestra=24 vol=65536 vol_azar=0 tono=32768 tono_azar=13108 bucle=0 alcance=0 banderas=0
@ 3
sonido banco=1 muestra=2 vol=1 vol_azar=0 tono=65536 tono_azar=0 bucle=1 alcance=2 banderas=4
";

    #[test]
    fn lee_y_compara() {
        let n = leer(P).unwrap();
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].ot["FT4"], 2);
        assert_eq!((n[0].primitivas_2d, n[0].encendidos), (1, 1));
        assert_eq!(n[1].sonidos[0].bucle, 1);
        let port = vec![n[0].sonidos.clone(), vec![], vec![]];
        let inf = comparar(&n, &port);
        assert_eq!((inf.pasos, inf.iguales), (2, 1));
        let (p, a, b) = inf.primera.unwrap();
        assert_eq!((p, a.len(), b.len()), (3, 1, 0));
        assert_eq!(inf.encendidos, 1);
    }
}
