//! Los vectores por función del nativo (`--vectores`, `tools/nativo/FORMATO.md`):
//!
//! ```text
//! # Obj_UpdateMatrix src/level/objects.c:258 firma: v obj:p.Obj
//! llamada 3 paso=0
//!   desde Player_Init
//!   arg obj:p.Obj=obj[00030002]
//!   *obj.m.m[0][0]=4096
//!   vuelve=0
//!   despues *obj.m.m[0][0]=-1398
//!   mem jugador.m.m[0][0]: 4096 -> -1398
//! ```

use std::collections::BTreeMap;

/// Un valor tal como lo escribe el nativo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Valor {
    /// Un número (también `x86:XXXXXXXX`, que son los argumentos de 32 bits de las funciones del SDK
    /// que parecen direcciones, y la forma `N (0xN)` de la vuelta del SDK).
    Numero(i64),
    /// Una función: `&Nombre`.
    Funcion(String),
    /// Otro puntero: `obj[H]`, `obj[H]+0xOFF`, `ram:800XXXXX`, `scratch:1F80XXXX`.
    Puntero(String),
}

impl Valor {
    pub fn leer(t: &str) -> Self {
        let t = t.trim();
        let t = t.split_once(" (0x").map_or(t, |(a, _)| a);
        if let Ok(n) = t.parse::<i64>() {
            return Self::Numero(n);
        }
        if let Some(h) = t.strip_prefix("x86:")
            && let Ok(n) = u32::from_str_radix(h, 16)
        {
            return Self::Numero(i64::from(n));
        }
        match t.strip_prefix('&') {
            Some(f) => Self::Funcion(f.into()),
            None => Self::Puntero(t.into()),
        }
    }

    pub fn numero(&self) -> Option<i64> {
        match self {
            Self::Numero(n) => Some(*n),
            _ => None,
        }
    }
}

/// Un argumento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arg {
    pub nombre: String,
    /// Su tipo en los códigos de `include/gen.h` (`s32`, `p.Obj`…).
    pub tipo: String,
    pub valor: Valor,
}

/// Un cambio de memoria: nombre, antes y después.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mem {
    pub nombre: String,
    pub antes: Valor,
    pub despues: Valor,
}

/// Una llamada guardada.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Llamada {
    pub n: u32,
    pub paso: u32,
    pub desde: Option<String>,
    pub args: Vec<Arg>,
    /// Los campos de las estructuras de los argumentos antes de la llamada: `arg.campo` (sin el
    /// `*` del archivo).
    pub antes: BTreeMap<String, Valor>,
    /// La vuelta; `None` si no devuelve nada o no volvió.
    pub vuelve: Option<Valor>,
    /// Los campos que cambiaron (`arg.campo`).
    pub despues: BTreeMap<String, Valor>,
    pub mem: Vec<Mem>,
    /// Las matrices del GTE al entrar y al volver (`gte`, `despues gte`).
    pub gte: Option<Gte>,
    pub gte_despues: Option<Gte>,
    /// Los primeros bytes de lo que apuntan los punteros sin tipo de estructura, antes y después (`*a[0..32]`),
    /// por nombre del argumento.
    pub bytes: BTreeMap<String, Vec<u8>>,
    pub bytes_despues: BTreeMap<String, Vec<u8>>,
}

/// Las matrices del GTE en una llamada (`tools/nativo/FORMATO.md`, «Vectores»): rotación, luz y color (3×3, 1.3.12,
/// por filas), traslación y fondo, desplazamiento de pantalla (16.16) y distancia `h`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gte {
    pub rot: [i32; 9],
    pub tras: [i32; 3],
    pub luz: [i32; 9],
    pub color: [i32; 9],
    pub fondo: [i32; 3],
    pub ofs: [i32; 2],
    pub h: i32,
}

impl Gte {
    /// Lee `rot=… tras=… luz=… color=… fondo=… ofs=… h=…`.
    pub fn leer(t: &str) -> Option<Self> {
        fn n<const N: usize>(t: &str, k: &str) -> Option<[i32; N]> {
            let v = t
                .split_whitespace()
                .find_map(|c| c.strip_prefix(k)?.strip_prefix('='))?;
            let xs: Vec<i32> = v
                .split(',')
                .map(|x| x.parse().ok())
                .collect::<Option<_>>()?;
            xs.try_into().ok()
        }
        Some(Self {
            rot: n(t, "rot")?,
            tras: n(t, "tras")?,
            luz: n(t, "luz")?,
            color: n(t, "color")?,
            fondo: n(t, "fondo")?,
            ofs: n(t, "ofs")?,
            h: n::<1>(t, "h")?[0],
        })
    }
}

fn bytes(t: &str) -> Option<Vec<u8>> {
    t.split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).ok())
        .collect()
}

impl Llamada {
    /// El argumento `nombre`.
    pub fn arg(&self, nombre: &str) -> Option<&Arg> {
        self.args.iter().find(|a| a.nombre == nombre)
    }

    /// Los campos numéricos de la estructura a la que apunta el argumento `arg`, antes de la
    /// llamada, por su nombre dentro de ella (`pos.x`).
    pub fn campos_antes(&self, arg: &str) -> Campos {
        campos(&self.antes, arg)
    }

    /// Los mismos campos después de la llamada (los de antes con los que cambiaron).
    pub fn campos_despues(&self, arg: &str) -> Campos {
        let mut c = self.campos_antes(arg);
        c.0.extend(campos(&self.despues, arg).0);
        c
    }
}

fn campos(m: &BTreeMap<String, Valor>, arg: &str) -> Campos {
    let prefijo = format!("{arg}.");
    Campos(
        m.iter()
            .filter_map(|(k, v)| Some((k.strip_prefix(&prefijo)?.to_string(), v.numero()?)))
            .collect(),
    )
}

/// Campos numéricos de una estructura por su nombre (`pos.x`, `chan[0].frame`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Campos(pub BTreeMap<String, i64>);

impl Campos {
    pub fn get(&self, campo: &str) -> Result<i64, String> {
        self.0
            .get(campo)
            .copied()
            .ok_or_else(|| format!("falta el campo {campo}"))
    }

    /// Los campos de `self` que difieren de los de `otros` (solo los que están en `otros`): nombre,
    /// valor aquí y allí.
    pub fn diferencias(&self, otros: &Campos) -> Vec<(String, Option<i64>, i64)> {
        otros
            .0
            .iter()
            .filter(|(k, v)| self.0.get(*k) != Some(v))
            .map(|(k, v)| (k.clone(), self.0.get(k).copied(), *v))
            .collect()
    }
}

/// Los vectores de una función.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Vectores {
    pub funcion: String,
    /// Dónde está en el decomp (`src/level/objects.c:258`) o `SDK 0x...`.
    pub donde: String,
    /// La firma tal como la escribe el nativo.
    pub firma: String,
    pub llamadas: Vec<Llamada>,
}

impl Vectores {
    /// Lee un archivo de vectores.
    pub fn leer(texto: &str) -> Result<Self, String> {
        let mut v = Self::default();
        for (n, l) in texto.lines().enumerate() {
            let error = |e: &str| format!("línea {}: {e}: «{l}»", n + 1);
            if let Some(c) = l.strip_prefix("# ") {
                let (antes, firma) = c.split_once(" firma: ").unwrap_or((c, ""));
                let (f, donde) = antes.split_once(' ').unwrap_or((antes, ""));
                v.funcion = f.into();
                v.donde = donde.into();
                v.firma = firma.into();
            } else if let Some(r) = l.strip_prefix("llamada ") {
                let (k, p) = r.split_once(" paso=").ok_or_else(|| error("llamada"))?;
                v.llamadas.push(Llamada {
                    n: k.trim().parse().map_err(|_| error("número"))?,
                    paso: p.trim().parse().map_err(|_| error("paso"))?,
                    ..Default::default()
                });
            } else if let Some(r) = l.strip_prefix("  ") {
                let ll = v
                    .llamadas
                    .last_mut()
                    .ok_or_else(|| error("fuera de llamada"))?;
                if let Some(d) = r.strip_prefix("desde ") {
                    ll.desde = Some(d.into());
                } else if let Some(a) = r.strip_prefix("arg ") {
                    let (nt, val) = a.split_once('=').ok_or_else(|| error("arg"))?;
                    let (nombre, tipo) = nt.split_once(':').unwrap_or((nt, ""));
                    ll.args.push(Arg {
                        nombre: nombre.into(),
                        tipo: tipo.into(),
                        valor: Valor::leer(val),
                    });
                } else if let Some(x) = r.strip_prefix("vuelve=") {
                    ll.vuelve = Some(Valor::leer(x));
                } else if let Some(x) = r.strip_prefix("gte ") {
                    ll.gte = Some(Gte::leer(x).ok_or_else(|| error("gte"))?);
                } else if let Some(x) = r.strip_prefix("despues gte ") {
                    ll.gte_despues = Some(Gte::leer(x).ok_or_else(|| error("gte"))?);
                } else if let Some((k, val)) = r
                    .strip_prefix("despues *")
                    .and_then(|x| x.split_once('='))
                    .filter(|(k, _)| k.contains("[0.."))
                {
                    let nombre = k.split('[').next().unwrap_or(k);
                    ll.bytes_despues
                        .insert(nombre.into(), bytes(val).ok_or_else(|| error("bytes"))?);
                } else if let Some((k, val)) = r
                    .strip_prefix('*')
                    .and_then(|x| x.split_once('='))
                    .filter(|(k, _)| k.contains("[0.."))
                {
                    let nombre = k.split('[').next().unwrap_or(k);
                    ll.bytes
                        .insert(nombre.into(), bytes(val).ok_or_else(|| error("bytes"))?);
                } else if let Some(x) = r.strip_prefix("despues *") {
                    let (k, val) = x.split_once('=').ok_or_else(|| error("despues"))?;
                    ll.despues.insert(k.into(), Valor::leer(val));
                } else if let Some(x) = r.strip_prefix("mem ") {
                    // `mem ... (N cambios más)`: el nativo corta la lista de cambios.
                    if x.starts_with("... ") {
                        continue;
                    }
                    let (nombre, cambio) = x.rsplit_once(": ").ok_or_else(|| error("mem"))?;
                    let (a, d) = cambio.split_once(" -> ").ok_or_else(|| error("mem"))?;
                    ll.mem.push(Mem {
                        nombre: nombre.into(),
                        antes: Valor::leer(a),
                        despues: Valor::leer(d),
                    });
                } else if let Some(x) = r.strip_prefix('*') {
                    let (k, val) = x.split_once('=').ok_or_else(|| error("campo"))?;
                    ll.antes.insert(k.into(), Valor::leer(val));
                }
                // Lo demás (avisos del nativo, como «(no vuelve…)») no cuenta.
            }
        }
        Ok(v)
    }

    /// Lee `dir/<funcion>.txt`.
    pub fn de_carpeta(dir: &std::path::Path, funcion: &str) -> Result<Self, String> {
        let p = dir.join(format!("{funcion}.txt"));
        let t = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        Self::leer(&t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_el_gte_y_los_bytes_sin_tipo() {
        let t = "# inl_DotSV src/level/inlines.h:119 static firma: s32 a:p b:p
llamada 1 paso=39
  arg a:p=ram:8013C69C
  *a[0..32]=2B DF 00 01
  gte rot=1,2,3,4,5,6,7,8,9 tras=-1,0,1 luz=0,0,0,0,0,0,0,0,0 color=0,0,0,0,0,0,0,0,0 fondo=0,0,0 ofs=16777216,7864320 h=400
  vuelve=385
  despues *a[0..32]=2B DF 00 02
  despues gte rot=0,2,3,4,5,6,7,8,9 tras=-1,0,1 luz=0,0,0,0,0,0,0,0,0 color=0,0,0,0,0,0,0,0,0 fondo=0,0,0 ofs=16777216,7864320 h=400
";
        let v = Vectores::leer(t).unwrap();
        let l = &v.llamadas[0];
        assert_eq!(l.bytes["a"], vec![0x2B, 0xDF, 0, 1]);
        assert_eq!(l.bytes_despues["a"], vec![0x2B, 0xDF, 0, 2]);
        let g = l.gte.as_ref().unwrap();
        assert_eq!((g.rot[8], g.tras[0], g.ofs[0], g.h), (9, -1, 16777216, 400));
        assert_eq!(l.gte_despues.as_ref().unwrap().rot[0], 0);
        assert!(l.antes.is_empty());
    }

    const V: &str = "# Obj_UpdateMatrix src/level/objects.c:258 firma: v obj:p.Obj
llamada 3 paso=7
  desde Player_Init
  arg obj:p.Obj=obj[00030002]
  *obj.m.m[0][0]=4096
  *obj.pos.x=5
  *obj.onUpdate=&Player_Update
  despues *obj.m.m[0][0]=-1398
  mem jugador.m.m[0][0]: 4096 -> -1398
  mem jugador+0x350: 4096 -> 4294965898
# ratan2 SDK 0x8001536C firma: (SDK: a0-a3 -> v0)
";

    #[test]
    fn leer() {
        let v = Vectores::leer(V).unwrap();
        assert_eq!(v.funcion, "ratan2");
        let v = Vectores::leer(&V[..V.rfind("# ratan2").unwrap()]).unwrap();
        assert_eq!(v.funcion, "Obj_UpdateMatrix");
        assert_eq!(v.donde, "src/level/objects.c:258");
        assert_eq!(v.firma, "v obj:p.Obj");
        let l = &v.llamadas[0];
        assert_eq!(
            (l.n, l.paso, l.desde.as_deref()),
            (3, 7, Some("Player_Init"))
        );
        assert_eq!(
            l.arg("obj").unwrap().valor,
            Valor::Puntero("obj[00030002]".into())
        );
        assert_eq!(l.campos_antes("obj").get("pos.x"), Ok(5));
        assert_eq!(l.campos_despues("obj").get("m.m[0][0]"), Ok(-1398));
        assert_eq!(l.mem.len(), 2);
        assert_eq!(l.mem[1].despues, Valor::Numero(4294965898));
        assert_eq!(Valor::leer("266 (0x0000010A)"), Valor::Numero(266));
        assert_eq!(Valor::leer("x86:FFFFF444"), Valor::Numero(0xFFFFF444));
    }
}
