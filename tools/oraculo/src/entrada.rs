//! Una grabación del port como archivo de entrada del nativo (`tools/nativo/src/entrada.rs`).
//!
//! Una línea por paso: los botones en el formato de `g_PadButtons` y los cuatro ejes, en hexadecimal
//! (`N*` repite la línea). Con un esquema analógico todas las líneas llevan ejes, así que el mando es
//! analógico (0x73) en todo el recorrido: con él, LEVEL carga el esquema de control de las opciones
//! (`--esquema`, el del jugador en la grabación), y no hay cambio de modo a mitad (`PlayerApplyOptions`
//! cargaría el 5 de un mando digital y pararía al jugador 30 fotogramas). Con el esquema 5, el del
//! mando digital, ninguna lleva ejes (0x41).
//!
//! La línea `t` la toma el nativo en el VSync en que `g_TickCount` vale `t`, y la lee el `PadUpdate`
//! del fotograma que lleva `g_TickCount` a `t + 1`: es el comando `t` de la grabación (el port da el
//! paso `t + 1` con `comandos[t]`). En un fotograma que da dos pasos (el primero tras cargar), el
//! segundo vuelve a leer el mismo búfer: el nativo se salta una línea ahí, como haría la consola.

use sim::mando::{self, Config, NoCabe, Pad};
use sim::{Comando, Grabacion};

/// La entrada del nativo de una grabación.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entrada {
    /// El mando de cada paso.
    pub pasos: Vec<Pad>,
    /// Los pasos cuyo comando no tiene mando exacto, con el motivo: van con el más cercano
    /// ([`mando::pad_aproximado`]).
    pub aproximados: Vec<(usize, NoCabe)>,
    /// El mando es digital (el esquema 5): las líneas van sin ejes.
    pub digital: bool,
}

impl Entrada {
    /// La entrada de una lista de comandos con el esquema `cfg`.
    pub fn de_comandos<'a>(cfg: &Config, comandos: impl IntoIterator<Item = &'a Comando>) -> Self {
        let mut e = Self {
            digital: !cfg.analogico,
            ..Self::default()
        };
        for (i, c) in comandos.into_iter().enumerate() {
            let p = match mando::pad(cfg, c) {
                Ok(p) => p,
                Err(no) => {
                    e.aproximados.push((i, no));
                    mando::pad_aproximado(cfg, c)
                }
            };
            e.pasos.push(p);
        }
        e
    }

    /// La entrada del jugador `jugador` de `g`.
    pub fn de_grabacion(g: &Grabacion, jugador: usize) -> Result<Self, String> {
        if jugador >= usize::from(g.arranque.jugadores.max(1)) {
            return Err(format!(
                "la grabación es de {} jugadores",
                g.arranque.jugadores
            ));
        }
        Ok(Self::de_comandos(
            &g.arranque.partida.mando(jugador).config(),
            g.comandos.iter().map(|paso| &paso[jugador]),
        ))
    }

    /// El texto del archivo, con `cabecera` como comentario al principio.
    pub fn texto(&self, cabecera: &str) -> String {
        let mut s = String::new();
        for l in cabecera.lines() {
            s += &format!("# {l}\n");
        }
        let mut i = 0;
        while i < self.pasos.len() {
            let p = self.pasos[i];
            let n = self.pasos[i..].iter().take_while(|&&q| q == p).count();
            let linea = self.linea(p);
            if n > 1 {
                s += &format!("{n}*{linea}\n");
            } else {
                s += &linea;
                s.push('\n');
            }
            i += n;
        }
        s
    }

    /// La línea de un mando: sin ejes si es digital.
    fn linea(&self, p: Pad) -> String {
        if self.digital {
            format!("{:04X}", p.botones)
        } else {
            format!(
                "{:04X} {:02X} {:02X} {:02X} {:02X}",
                p.botones, p.ejes[0], p.ejes[1], p.ejes[2], p.ejes[3]
            )
        }
    }

    /// El texto de la entrada de dos mandos: en cada línea, el de `self` y, tras `|`, el de `otro` (el
    /// mando 2 de `nativo_level2p`). Si una es más corta, se sigue sin pulsar nada.
    pub fn texto_dos(&self, otro: &Entrada, cabecera: &str) -> String {
        let mut s = String::new();
        for l in cabecera.lines() {
            s += &format!("# {l}\n");
        }
        let reposo = Pad {
            botones: 0,
            ejes: [0x80; 4],
        };
        let n = self.pasos.len().max(otro.pasos.len());
        let par = |i: usize| {
            (
                self.pasos.get(i).copied().unwrap_or(reposo),
                otro.pasos.get(i).copied().unwrap_or(reposo),
            )
        };
        let mut i = 0;
        while i < n {
            let p = par(i);
            let k = (i..n).take_while(|&j| par(j) == p).count();
            let l = format!("{} | {}", self.linea(p.0), otro.linea(p.1));
            if k > 1 {
                s += &format!("{k}*{l}\n");
            } else {
                s += &l;
                s.push('\n');
            }
            i += k;
        }
        s
    }

    /// Lee el texto de un archivo de entrada (el formato del nativo: botones y, si acaso, los cuatro
    /// ejes; sin ejes, sueltos).
    pub fn leer(texto: &str) -> Result<Vec<Pad>, String> {
        let mut v = Vec::new();
        for (n, l) in texto.lines().enumerate() {
            let l = l.split('#').next().unwrap_or("").trim();
            if l.is_empty() {
                continue;
            }
            let error = |e: String| format!("línea {}: {e}", n + 1);
            let (veces, m) = match l.split_once('*') {
                Some((a, b)) => (
                    a.trim()
                        .parse::<usize>()
                        .map_err(|e| error(e.to_string()))?,
                    b.trim(),
                ),
                None => (1, l),
            };
            let hex = |t: &str| {
                u32::from_str_radix(t.trim_start_matches("0x"), 16)
                    .map_err(|e| error(e.to_string()))
            };
            let partes: Vec<&str> = m.split_whitespace().collect();
            let mut p = Pad {
                botones: hex(partes[0])? as u16,
                ..Pad::default()
            };
            match partes.len() {
                1 => {}
                5 => {
                    for (k, t) in partes[1..].iter().enumerate() {
                        p.ejes[k] = hex(t)?.min(0xFF) as u8;
                    }
                }
                _ => return Err(error("botones y, si acaso, cuatro ejes".into())),
            }
            v.extend(std::iter::repeat_n(p, veces));
        }
        Ok(v)
    }
}

/// Las opciones de línea de órdenes del nativo que reproducen el arranque de `g`: misión, nivel y
/// semilla de `rand` (la de la grabación: el port siembra su `rand` con ella, como `srand`). La
/// dificultad es la 1, la de serie del nativo. Error si el nivel no es de un jugador o el arranque
/// pide algo que el nativo no hace (vista libre, animación inicial, munición llena).
pub fn opciones_nativo(g: &Grabacion) -> Result<Vec<String>, String> {
    let a = &g.arranque;
    if let Some(e) = crate::nivel::escenario_2p(&a.nivel) {
        let o = &a.partida;
        if a.jugadores != 2 {
            return Err(format!(
                "nivel {}: nativo_level2p es de dos jugadores y la grabación de {}",
                a.nivel, a.jugadores
            ));
        }
        // Sin límite en el port (`docs/divergencias.md`), la opción 0 en el nativo, que siempre tiene una.
        let mut v: Vec<String> = vec![
            "--escenario".into(),
            e.to_string(),
            "--personaje1".into(),
            o.personajes[0].to_string(),
            "--personaje2".into(),
            o.personajes[1].to_string(),
            "--limite".into(),
            o.limite.unwrap_or(0).to_string(),
            "--armas".into(),
            o.armas.to_string(),
            "--semilla".into(),
            a.semilla.to_string(),
        ];
        // Los trucos de la partida (`sim::grabacion::truco`) son los bits de `g_GameOpts.cheatsOn`
        // (`SOLTAR` es `CHEAT_DROPS`); sin ninguno, la línea de órdenes de siempre.
        if o.trucos != 0 {
            v.extend(["--trucos".into(), format!("{:#x}", o.trucos)]);
        }
        v.extend(opciones_mando(a, 2));
        return Ok(v);
    }
    let (m, l) = crate::nivel::nativo(&a.nivel)
        .ok_or_else(|| format!("nivel {}: no es de la campaña de un jugador", a.nivel))?;
    if a.vista.is_some() || a.animacion.is_some() {
        return Err("el arranque pide vista o animación: el nativo no lo hace".into());
    }
    let mut v: Vec<String> = vec![
        "--mision".into(),
        m.to_string(),
        "--nivel".into(),
        l.to_string(),
        "--dificultad".into(),
        "1".into(),
        "--semilla".into(),
        a.semilla.to_string(),
    ];
    // Los trucos (`g_GameOpts.cheatsOn`) solo si hay alguno: la línea de órdenes de siempre no cambia.
    if a.partida.trucos != 0 {
        v.extend(["--trucos".into(), format!("{:#x}", a.partida.trucos)]);
    }
    v.extend(opciones_mando(a, 1));
    Ok(v)
}

/// Las opciones del mando de los jugadores de `a` que no son las de serie, como las pide el nativo (`--esquema`,
/// `--invertir`, `--ayuda`, `--rapida` y `--zoom`; con un 2 detrás, las del jugador 2). El esquema 5 no se pide: es el
/// del mando digital, y `PlayerApplyOptions` lo carga por sí mismo con la entrada sin ejes.
fn opciones_mando(a: &sim::Arranque, jugadores: usize) -> Vec<String> {
    let serie = sim::OpcionesMando::default();
    let mut v = Vec::new();
    for j in 0..jugadores {
        let m = a.partida.mando(j);
        let sufijo = if j == 0 { "" } else { "2" };
        if m.esquema != serie.esquema && m.esquema != mando::DIGITAL {
            v.extend([format!("--esquema{sufijo}"), m.esquema.to_string()]);
        }
        for (n, x, y) in [
            ("invertir", m.invertir, serie.invertir),
            ("ayuda", m.ayuda, serie.ayuda),
            ("rapida", m.rapida, serie.rapida),
            ("zoom", m.zoom, serie.zoom),
        ] {
            if x != y {
                v.extend([format!("--{n}{sufijo}"), u8::from(x).to_string()]);
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_y_vuelta_del_texto() {
        let cs = [
            Comando::default(),
            Comando::default(),
            Comando {
                andar: 127,
                girar: 60,
                acciones: sim::accion::DISPARAR,
                ..Default::default()
            },
            Comando {
                guinada: 7,
                lateral: -127,
                ..Default::default()
            },
        ];
        let uno = mando::esquema(1, false);
        let e = Entrada::de_comandos(&uno, &cs);
        assert_eq!(e.aproximados.len(), 1);
        assert_eq!(e.aproximados[0].0, 3);
        assert!(e.aproximados[0].1.raton);
        let t = e.texto("prueba");
        assert!(
            t.starts_with("# prueba\n2*0000 80 80 80 80\n1040 80 80 BC 80\n0004 80 80 80 80\n")
        );
        let v = Entrada::leer(&t).unwrap();
        assert_eq!(v, e.pasos);
        for (i, p) in v.iter().enumerate().take(3) {
            assert_eq!(mando::comando(&uno, p), cs[i]);
        }
        // Con el mando digital (el esquema 5), sin ejes.
        let cinco = mando::esquema(mando::DIGITAL, false);
        let e = Entrada::de_comandos(&cinco, &cs[2..3]);
        assert!(e.digital);
        assert_eq!(e.aproximados.len(), 1);
        assert!(e.texto("").starts_with("1040\n") || e.texto("").starts_with("0040\n"));
    }
}
