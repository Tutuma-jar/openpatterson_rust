//! Generadores desde clang (fase N2): nada de desplazamientos escritos a mano.
//!
//! - `-Xclang -fdump-record-layouts-complete` sobre `game.h` (i686, con los parches del nativo) da la disposición de
//!   cada estructura: campo, desplazamiento (y bits) y tipo. Lo mismo para `mipsel` sobre el decomp sin parchear (el ABI
//!   de la consola): las dos tienen que coincidir campo a campo (`disposicion.txt`).
//! - `-Xclang -ast-dump=json` sobre `game.h` da los typedef y las globales; sobre cada unidad, la firma de cada función
//!   que define (también las `static`, y las `static inline` de las cabeceras del decomp).
//!
//! Con eso se escribe en C (`gen/tipos.c`) la tabla de cada estructura (campos con su desplazamiento, comprobados con
//! `_Static_assert(offsetof(...))` y `sizeof`), la de las globales (nombre, puntero, tipo) y, al final de la copia de
//! cada unidad, la de sus funciones (nombre, puntero, archivo:línea, firma): así se llega también a las `static`.

use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

/// Tipo de un campo, de un argumento o de una global.
#[derive(Clone, Debug, PartialEq)]
pub enum Tipo {
    Void,
    /// Entero o coma flotante: código (`s8`, `u8`, `s16`, `u16`, `s32`, `u32`, `s64`, `u64`, `f32`, `f64`) y tamaño.
    Escalar(&'static str, u32),
    /// Puntero; con la clave de la estructura a la que apunta, si es una.
    Ptr(Option<String>),
    FnPtr,
    /// Estructura o unión (clave de la disposición: `struct Obj`, `union X`, `struct (unnamed at …)`).
    Reg(String),
    /// Tabla: elemento y dimensiones (`None`: tamaño sin declarar).
    Tabla(Box<Tipo>, Vec<Option<u32>>),
}

/// Un campo hoja de una disposición, ya aplanado (`pos.x`, `chan`, `vars`).
#[derive(Clone, Debug)]
pub struct Campo {
    pub ruta: String,
    pub off: u32,
    /// Campo de bits: primer bit (desde `off`) y ancho; 0 si no lo es.
    pub bit: u32,
    pub bits: u32,
    pub tipo_texto: String,
    /// Miembro de una unión que no es el primero: comparte bytes con otro (no se vuelca, sí sirve para nombrar).
    pub alias: bool,
}

#[derive(Clone, Debug)]
pub struct Disposicion {
    pub clave: String,
    pub tam: u32,
    pub union: bool,
    pub campos: Vec<Campo>,
}

/// Lee la salida de `-fdump-record-layouts`.
pub fn leer_disposiciones(texto: &str) -> Vec<Disposicion> {
    let mut r = Vec::new();
    for bloque in texto.split("*** Dumping AST Record Layout").skip(1) {
        let lineas: Vec<(String, usize, String)> = bloque
            .lines()
            .filter_map(|l| {
                let (izq, der) = l.split_once('|')?;
                let sang = der.len() - der.trim_start().len();
                Some((izq.trim().to_string(), sang, der.trim().to_string()))
            })
            .collect();
        let Some((_, _, cab)) = lineas.first() else {
            continue;
        };
        let union = cab.starts_with("union ");
        let clave = cab.clone();
        let mut tam = 0;
        if let Some((_, _, l)) = lineas
            .iter()
            .find(|(o, _, l)| o.is_empty() && l.starts_with("[sizeof="))
        {
            tam = l["[sizeof=".len()..]
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .unwrap()
                .parse()
                .unwrap();
        }
        let cuerpo: Vec<&(String, usize, String)> = lineas
            .iter()
            .skip(1)
            .filter(|(o, _, _)| !o.is_empty())
            .collect();
        // Pila de contenedores: (profundidad, nombre, es unión, hijos vistos, alias).
        let mut pila: Vec<(usize, String, bool, u32, bool)> =
            vec![(0, String::new(), union, 0, false)];
        let mut campos = Vec::new();
        for (i, (o, sang, l)) in cuerpo.iter().enumerate() {
            let prof = (sang - 1) / 2;
            while pila.last().is_some_and(|p| p.0 >= prof) {
                pila.pop();
            }
            let (tipo, nombre) = l.rsplit_once(' ').unwrap_or(("", l));
            let padre = pila.last_mut().unwrap();
            padre.3 += 1;
            let alias = padre.4 || (padre.2 && padre.3 > 1);
            let siguiente = cuerpo.get(i + 1).map(|(_, s, _)| (s - 1) / 2);
            let hoja = siguiente.is_none_or(|p| p <= prof);
            let mut ruta: Vec<&str> = pila.iter().skip(1).map(|p| p.1.as_str()).collect();
            ruta.push(nombre);
            if hoja {
                let (off, bit, bits) = match o.split_once(':') {
                    Some((b, r)) => {
                        let (a, z) = r.split_once('-').unwrap();
                        let (a, z): (u32, u32) = (a.parse().unwrap(), z.parse().unwrap());
                        (b.parse().unwrap(), a, z - a + 1)
                    }
                    None => (o.parse().unwrap(), 0, 0),
                };
                campos.push(Campo {
                    ruta: ruta.join("."),
                    off,
                    bit,
                    bits,
                    tipo_texto: tipo.to_string(),
                    alias,
                });
            }
            pila.push((
                prof,
                nombre.to_string(),
                tipo.starts_with("union "),
                0,
                alias,
            ));
        }
        r.push(Disposicion {
            clave,
            tam,
            union,
            campos,
        });
    }
    r
}

/// Deja solo el nombre del archivo en `(unnamed at RUTA/archivo.h:L:C)`: la ruta cambia entre la copia parcheada y el
/// decomp.
pub fn sin_ruta(s: &str) -> String {
    let mut r = String::new();
    let mut resto = s;
    while let Some(i) = resto.find("(unnamed at ") {
        r.push_str(&resto[..i]);
        let fin = resto[i..].find(')').map_or(resto.len(), |j| i + j + 1);
        let dentro = &resto[i + "(unnamed at ".len()..fin - 1];
        let base = dentro.rsplit(['/', '\\']).next().unwrap_or(dentro);
        r.push_str(&format!("(unnamed at {base})"));
        resto = &resto[fin..];
    }
    r.push_str(resto);
    r
}

/// Los typedef, las globales y las estructuras que se conocen.
pub struct Tipos {
    pub typedefs: HashMap<String, String>,
    pub disp: BTreeMap<String, Disposicion>,
    /// Clave de la disposición -> nombre en C (el tag o el typedef de una anónima).
    pub nombres: BTreeMap<String, String>,
}

impl Tipos {
    pub fn nuevo(typedefs: HashMap<String, String>, disp: Vec<Disposicion>) -> Tipos {
        let mut nombres = BTreeMap::new();
        for d in &disp {
            if let Some(n) = d
                .clave
                .strip_prefix("struct ")
                .or(d.clave.strip_prefix("union "))
                && !n.contains('(')
                && !n.contains("::")
            {
                nombres.insert(d.clave.clone(), n.to_string());
            }
        }
        let mut tds: Vec<_> = typedefs.iter().collect();
        tds.sort();
        for (n, t) in tds {
            if disp.iter().any(|d| &d.clave == t) && t.contains("(unnamed at ") && !t.contains("::")
            {
                nombres.entry(t.clone()).or_insert(n.clone());
            }
        }
        Tipos {
            typedefs,
            disp: disp.into_iter().map(|d| (d.clave.clone(), d)).collect(),
            nombres,
        }
    }

    /// Clasifica un tipo escrito en C.
    pub fn tipo(&self, t: &str) -> Tipo {
        let t = t.trim();
        let t = t
            .trim_start_matches("const ")
            .trim_start_matches("volatile ")
            .trim();
        let t = t
            .trim_end_matches(" const")
            .trim_end_matches(" volatile")
            .trim();
        if t.contains("(*)") || t.contains("(*") {
            return Tipo::FnPtr;
        }
        if t.ends_with(']') {
            let i = t.find('[').unwrap();
            let elem = self.tipo(&t[..i]);
            let dims = t[i..]
                .split(['[', ']'])
                .filter(|s| !s.is_empty() || false)
                .map(|s| s.trim().parse().ok())
                .collect::<Vec<Option<u32>>>();
            let dims = if t[i..].contains("[]") && dims.is_empty() {
                vec![None]
            } else {
                dims
            };
            return Tipo::Tabla(Box::new(elem), dims);
        }
        if let Some(p) = t.strip_suffix('*') {
            return Tipo::Ptr(match self.tipo(p) {
                Tipo::Reg(k) => Some(k),
                _ => None,
            });
        }
        let esc = |c, n| Tipo::Escalar(c, n);
        match t {
            "void" => Tipo::Void,
            "char" | "signed char" => esc("s8", 1),
            "unsigned char" | "_Bool" => esc("u8", 1),
            "short" | "signed short" | "short int" => esc("s16", 2),
            "unsigned short" | "unsigned short int" => esc("u16", 2),
            "int" | "signed int" | "signed" | "long" | "long int" => esc("s32", 4),
            "unsigned int" | "unsigned" | "unsigned long" | "unsigned long int" => esc("u32", 4),
            "long long" | "long long int" => esc("s64", 8),
            "unsigned long long" | "unsigned long long int" => esc("u64", 8),
            "float" => esc("f32", 4),
            "double" | "long double" => esc("f64", 8),
            _ if t.starts_with("enum ") => esc("s32", 4),
            _ if t.starts_with("struct ") || t.starts_with("union ") => Tipo::Reg(t.to_string()),
            _ => match self.typedefs.get(t) {
                Some(d) if d != t => self.tipo(d),
                _ => Tipo::Void,
            },
        }
    }

    pub fn tam(&self, t: &Tipo) -> u32 {
        match t {
            Tipo::Void => 0,
            Tipo::Escalar(_, n) => *n,
            Tipo::Ptr(_) | Tipo::FnPtr => 4,
            Tipo::Reg(k) => self.disp.get(k).map_or(0, |d| d.tam),
            Tipo::Tabla(e, d) => self.tam(e) * d.iter().map(|x| x.unwrap_or(0)).product::<u32>(),
        }
    }

    /// Código del tipo para las firmas: `s32`, `p`, `p.Obj`, `fp`, `r.Obj.SIZE`, `v`.
    pub fn codigo(&self, t: &Tipo) -> String {
        match t {
            Tipo::Void => "v".into(),
            Tipo::Escalar(c, _) => c.to_string(),
            Tipo::Ptr(None) => "p".into(),
            Tipo::Ptr(Some(k)) => match self.nombres.get(k) {
                Some(n) => format!("p.{n}"),
                None => "p".into(),
            },
            Tipo::FnPtr => "fp".into(),
            Tipo::Reg(k) => format!(
                "r.{}.{}",
                self.nombres.get(k).cloned().unwrap_or("?".into()),
                self.tam(t)
            ),
            Tipo::Tabla(..) => "p".into(),
        }
    }
}

/// Una función definida en una unidad.
pub struct Funcion {
    pub nombre: String,
    pub archivo: String,
    pub linea: u64,
    pub estatica: bool,
    pub ret: String,
    pub params: Vec<(String, String)>,
}

/// Una global de `game.h`.
pub struct Global {
    pub nombre: String,
    pub tipo: String,
}

/// Recorre el JSON de clang en orden siguiendo el archivo y la línea (clang solo los escribe cuando cambian).
struct Pos {
    archivo: String,
    linea: u64,
}

fn seguir(v: &Value, p: &mut Pos) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                match k.as_str() {
                    "includedFrom" => {}
                    "file" => {
                        if let Some(s) = x.as_str() {
                            p.archivo = s.to_string();
                        }
                    }
                    "line" => {
                        if let Some(n) = x.as_u64() {
                            p.linea = n;
                        }
                    }
                    _ => seguir(x, p),
                }
            }
        }
        Value::Array(a) => {
            for x in a {
                seguir(x, p);
            }
        }
        _ => {}
    }
}

fn tipo_de(v: &Value) -> String {
    let t = &v["type"];
    t.get("desugaredQualType")
        .or(t.get("qualType"))
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string()
}

/// Lo que da el AST de `game.h`: typedef y globales.
pub fn leer_ast_cabecera(json: &[u8]) -> (HashMap<String, String>, Vec<Global>) {
    let v: Value = serde_json::from_slice(json).expect("JSON de clang");
    let mut typedefs = HashMap::new();
    let mut globales = Vec::new();
    for n in v["inner"].as_array().unwrap() {
        match n["kind"].as_str() {
            Some("TypedefDecl") => {
                if let Some(nombre) = n["name"].as_str() {
                    typedefs.insert(nombre.to_string(), tipo_de(n));
                }
            }
            Some("VarDecl") => {
                if let Some(nombre) = n["name"].as_str() {
                    globales.push(Global {
                        nombre: nombre.to_string(),
                        tipo: n["type"]["qualType"].as_str().unwrap_or("").to_string(),
                    });
                }
            }
            _ => {}
        }
    }
    (typedefs, globales)
}

/// Las funciones que define una unidad (con cuerpo), con su archivo y línea: las del decomp (`src/...` bajo `raiz_c`),
/// ni las de las cabeceras del arnés ni las del `include/` del decomp.
pub fn leer_ast_unidad(json: &[u8], tipos: &Tipos, raiz_c: &str) -> Vec<Funcion> {
    leer_funciones(json, tipos, &|archivo: &str| {
        let rel = archivo.strip_prefix(raiz_c)?.trim_start_matches('/');
        rel.starts_with("src/").then(|| rel.to_string())
    })
}

/// Las funciones definidas en el propio archivo `ruta` (el asm traducido, ya preprocesado).
pub fn leer_ast_unidad_suelta(json: &[u8], tipos: &Tipos, ruta: &str) -> Vec<Funcion> {
    leer_funciones(json, tipos, &|archivo: &str| {
        (archivo == ruta).then(|| ruta.to_string())
    })
}

fn leer_funciones(
    json: &[u8],
    tipos: &Tipos,
    filtro: &dyn Fn(&str) -> Option<String>,
) -> Vec<Funcion> {
    let v: Value = serde_json::from_slice(json).expect("JSON de clang");
    let mut p = Pos {
        archivo: String::new(),
        linea: 0,
    };
    let mut r = Vec::new();
    for n in v["inner"].as_array().unwrap() {
        seguir(&n["loc"], &mut p);
        let (archivo, linea) = (p.archivo.replace('\\', "/"), p.linea);
        seguir(&n["range"], &mut p);
        if n["kind"] == "FunctionDecl"
            && let Some(inner) = n["inner"].as_array()
            && inner.iter().any(|c| c["kind"] == "CompoundStmt")
            && let Some(rel) = filtro(&archivo)
        {
            {
                let qt = n["type"]["qualType"].as_str().unwrap_or("");
                let ret = tipo_retorno(qt);
                let params = inner
                    .iter()
                    .filter(|c| c["kind"] == "ParmVarDecl")
                    .map(|c| {
                        (
                            c["name"].as_str().unwrap_or("_").to_string(),
                            tipos.codigo(&tipos.tipo(&tipo_de(c))),
                        )
                    })
                    .collect();
                r.push(Funcion {
                    nombre: n["name"].as_str().unwrap().to_string(),
                    archivo: rel.clone(),
                    linea,
                    estatica: n["storageClass"] == "static",
                    ret: tipos.codigo(&tipos.tipo(&ret)),
                    params,
                });
            }
        }
        seguir(&n["inner"], &mut p);
    }
    r
}

/// El tipo de vuelta de un tipo de función (`Obj *(s32)` -> `Obj *`).
fn tipo_retorno(qt: &str) -> String {
    let b = qt.as_bytes();
    let mut prof = 0i32;
    for i in (0..b.len()).rev() {
        match b[i] {
            b')' => prof += 1,
            b'(' => {
                prof -= 1;
                if prof == 0 {
                    return qt[..i].trim().to_string();
                }
            }
            _ => {}
        }
    }
    qt.to_string()
}

/// Corre clang y devuelve la salida estándar.
pub fn clang_salida(clang: &Path, args: &[String]) -> Vec<u8> {
    let r = Command::new(clang)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("clang: {e}"));
    if !r.status.success() {
        panic!(
            "clang {:?}:\n{}",
            args.last(),
            String::from_utf8_lossy(&r.stderr)
        );
    }
    r.stdout
}

/// Compara la disposición del nativo (i686, parcheada) con la de la consola (mipsel, el decomp tal cual). Devuelve el
/// informe y el número de diferencias.
pub fn comparar(nativo: &[Disposicion], consola: &[Disposicion]) -> (String, usize) {
    let c: HashMap<String, &Disposicion> =
        consola.iter().map(|d| (sin_ruta(&d.clave), d)).collect();
    let mut inf = String::new();
    let mut dif = 0;
    let mut vistas = 0;
    for d in nativo {
        let k = sin_ruta(&d.clave);
        if k.contains("__NSConstantString") {
            continue;
        }
        let Some(o) = c.get(&k) else {
            let _ = writeln!(inf, "solo en el nativo: {k}");
            continue;
        };
        vistas += 1;
        if d.tam != o.tam {
            dif += 1;
            let _ = writeln!(
                inf,
                "DIFERENTE {k}: sizeof {} (nativo) / {} (consola)",
                d.tam, o.tam
            );
        }
        let mo: HashMap<&str, &Campo> = o.campos.iter().map(|f| (f.ruta.as_str(), f)).collect();
        for f in &d.campos {
            match mo.get(f.ruta.as_str()) {
                Some(g) if (g.off * 8 + g.bit, g.bits) == (f.off * 8 + f.bit, f.bits) => {}
                Some(g) => {
                    dif += 1;
                    let _ = writeln!(
                        inf,
                        "DIFERENTE {k}.{}: {}:{}+{} (nativo) / {}:{}+{} (consola)",
                        f.ruta, f.off, f.bit, f.bits, g.off, g.bit, g.bits
                    );
                }
                None => {
                    dif += 1;
                    let _ = writeln!(inf, "DIFERENTE {k}.{}: no está en la consola", f.ruta);
                }
            }
        }
        if o.campos.len() != d.campos.len() {
            dif += 1;
            let _ = writeln!(
                inf,
                "DIFERENTE {k}: {} campos (nativo) / {} (consola)",
                d.campos.len(),
                o.campos.len()
            );
        }
    }
    let cab = format!(
        "Disposición de las estructuras: nativo (i686-pc-windows-msvc, level.h parcheado) frente a la consola \
         (mipsel, el decomp tal cual).\n{vistas} estructuras comparadas, {dif} diferencias.\n"
    );
    (cab + &inf, dif)
}

fn c_cadena(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Base de un tipo para la tabla de campos (`NAT_*` de `c/gen.h`) y su índice de estructura (-1 si no lo es).
fn base(tipos: &Tipos, idx: &HashMap<String, usize>, t: &Tipo) -> (String, i32, i32) {
    match t {
        Tipo::Escalar(c, _) => (format!("NAT_{}", c.to_uppercase()), -1, -1),
        Tipo::Ptr(k) => (
            "NAT_PTR".into(),
            -1,
            k.as_ref()
                .and_then(|k| idx.get(k))
                .map_or(-1, |&i| i as i32),
        ),
        Tipo::FnPtr => ("NAT_FNPTR".into(), -1, -1),
        Tipo::Reg(k) => ("NAT_REG".into(), idx.get(k).map_or(-1, |&i| i as i32), -1),
        Tipo::Tabla(..) | Tipo::Void => {
            let _ = tipos;
            ("NAT_VOID".into(), -1, -1)
        }
    }
}

/// `gen/tipos.c`: las estructuras, sus campos y las globales.
pub fn escribir_tipos(tipos: &Tipos, globales: &[(String, Tipo, u32)], asserts: bool) -> String {
    let mut s = String::from(
        "/* Generado por build/generador.rs desde clang (-fdump-record-layouts-complete y -ast-dump=json). No editar. */\n\
         #include \"game.h\"\n#include \"gen.h\"\n\n",
    );
    let lista: Vec<&Disposicion> = tipos
        .disp
        .values()
        .filter(|d| tipos.nombres.contains_key(&d.clave) && !d.clave.contains(" __"))
        .collect();
    let idx: HashMap<String, usize> = lista
        .iter()
        .enumerate()
        .map(|(i, d)| (d.clave.clone(), i))
        .collect();
    let mut comprob = String::new();
    for (i, d) in lista.iter().enumerate() {
        let nombre = &tipos.nombres[&d.clave];
        let cty = if d.clave.contains("(unnamed") {
            nombre.clone()
        } else {
            d.clave.clone()
        };
        let _ = writeln!(s, "static const NatCampo nat_campos_{i}[] = {{");
        for f in &d.campos {
            let t = tipos.tipo(&f.tipo_texto);
            let (elem, dims) = match &t {
                Tipo::Tabla(e, d) => ((**e).clone(), d.clone()),
                _ => (t.clone(), vec![]),
            };
            let (b, sub, apunta) = base(tipos, &idx, &elem);
            let d1 = dims.first().copied().flatten().unwrap_or(0);
            let d2 = dims.get(1).copied().flatten().unwrap_or(0);
            let _ = writeln!(
                s,
                "    {{ {}, {}, {}, {}, {b}, {sub}, {apunta}, {d1}, {d2}, {}, {} }},",
                c_cadena(&f.ruta),
                f.off,
                f.bit,
                f.bits,
                tipos.tam(&elem),
                f.alias as u8
            );
            if asserts && f.bits == 0 && !f.ruta.contains("(") {
                let _ = writeln!(
                    comprob,
                    "_Static_assert(__builtin_offsetof({cty}, {}) == {}, \"{nombre}.{}\");",
                    f.ruta, f.off, f.ruta
                );
            }
        }
        let _ = writeln!(s, "    {{ 0 }}\n}};");
        if asserts {
            let _ = writeln!(
                comprob,
                "_Static_assert(sizeof({cty}) == {}, \"sizeof {nombre}\");",
                d.tam
            );
        }
    }
    let _ = writeln!(s, "\nconst NatTipo nat_tipos[] = {{");
    for (i, d) in lista.iter().enumerate() {
        let _ = writeln!(
            s,
            "    {{ {}, {}, nat_campos_{i}, {}, {} }},",
            c_cadena(&tipos.nombres[&d.clave]),
            d.tam,
            d.campos.len(),
            d.union as u8
        );
    }
    let _ = writeln!(s, "}};\nconst int nat_num_tipos = {};\n", lista.len());
    for (n, t, _) in globales {
        let _ = n;
        let _ = t;
    }
    let _ = writeln!(s, "const NatGlobal nat_globales[] = {{");
    for (n, t, cuenta) in globales {
        let (elem, dims) = match t {
            Tipo::Tabla(e, d) => ((**e).clone(), d.clone()),
            _ => (t.clone(), vec![]),
        };
        let (b, sub, apunta) = base(tipos, &idx, &elem);
        let d2 = dims.get(1).copied().flatten().unwrap_or(0);
        let _ = writeln!(
            s,
            "    {{ {}, (const void *) &{n}, {b}, {sub}, {apunta}, {cuenta}, {d2}, {} }},",
            c_cadena(n),
            tipos.tam(&elem)
        );
    }
    let _ = writeln!(s, "}};\nconst int nat_num_globales = {};\n", globales.len());
    s.push_str(&comprob);
    s
}

/// Tabla de las funciones de una unidad, para añadir al final de su copia.
pub fn escribir_funciones(id: &str, fs: &[Funcion]) -> String {
    let mut s = String::from("\n/* nativo: funciones de esta unidad (build/generador.rs) */\n");
    s.push_str("#include \"gen.h\"\n");
    let _ = writeln!(s, "const NatFnUnidad nat_fns_{id}[] = {{");
    for f in fs {
        let firma = std::iter::once(f.ret.clone())
            .chain(f.params.iter().map(|(n, t)| format!("{n}:{t}")))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = writeln!(
            s,
            "    {{ {}, (void *) {}, \"{}:{}{}\", {} }},",
            c_cadena(&f.nombre),
            f.nombre,
            f.archivo,
            f.linea,
            if f.estatica { " static" } else { "" },
            c_cadena(&firma)
        );
    }
    let _ = writeln!(s, "    {{ 0 }}\n}};");
    s
}

/// Qué estructura es el `ctl` de cada creadora, de las notas de `level.h` («Clase de Obj.ctl: la reserva Obj_Create en
/// X_Create» delante del `typedef`): `nat_clases_ctl[]`, pares (prefijo de la creadora, estructura).
pub fn escribir_clases_ctl(level_h: &str) -> String {
    let mut pares = Vec::new();
    let mut pendiente: Option<String> = None;
    for l in level_h.lines() {
        if let Some(i) = l.find("la reserva Obj_Create en ") {
            let resto = &l[i + "la reserva Obj_Create en ".len()..];
            let n: String = resto
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            pendiente = n.strip_suffix("_Create").map(|p| p.to_string());
        } else if let Some(p) = &pendiente
            && let Some(r) = l.trim_start().strip_prefix("} ")
            && let Some(nombre) = r.strip_suffix(';')
        {
            pares.push((p.clone(), nombre.trim().to_string()));
            pendiente = None;
        }
    }
    let mut s = String::from(
        "
const char *const nat_clases_ctl[] = {
",
    );
    for (p, n) in &pares {
        let _ = writeln!(s, "    \"{p}\", \"{n}\",");
    }
    s.push_str(
        "    0, 0
};
",
    );
    s
}
