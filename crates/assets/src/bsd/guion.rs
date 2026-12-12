//! El código de los guiones de nivel (`Script_Run`, 0x800672E0, `script.c:1044`): una máquina de
//! pila con 24 operaciones. Aquí solo se decodifica (para listarlo y, más adelante, interpretarlo);
//! la semántica está en `docs/motor/guiones.md` del decomp.
//!
//! Los operandos de 2 y 4 bytes van alineados desde el principio del guion (`AlignUp`). Los saltos
//! son posiciones absolutas dentro del guion.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::Script;

/// Tipos de literal de la operación 2 (`T_*`, `level.h:1266`).
pub mod tipo {
    pub const BYTE: u8 = 0x9;
    pub const INT: u8 = 0xA;
    pub const UINT: u8 = 0xB;
    pub const INT_C: u8 = 0xC;
    pub const INT_D: u8 = 0xD;
    pub const FLOAT: u8 = 0xE;
    pub const STRING: u8 = 0xF;
    pub const PTR: u8 = 0x10;
}

/// Ámbitos de la operación 2 y 3 (`SCOPE_*`, `script.c:1025`).
pub mod ambito {
    pub const FLAG: u8 = 0xF0;
    pub const FLAG16: u8 = 0xF1;
    pub const SCRIPT_FLAG: u8 = 0xF2;
    pub const SCRIPT_FLAG16: u8 = 0xF3;
    pub const TRIG: u8 = 0xF4;
    pub const TRIG16: u8 = 0xF7;
    pub const OBJ: u8 = 0xFA;
    pub const OBJ16: u8 = 0xFD;
}

/// Nombres de las 22 instrucciones (`g_ScriptFuncs`, 0x8009D5C0).
pub const INSTRUCCIONES: [&str; 22] = [
    "RegisterMsg",
    "UnregisterMsg",
    "SendMsg",
    "SetScriptFlags",
    "Spawn",
    "DeleteObj",
    "Effect",
    "Query",
    "ShowText",
    "HasTag",
    "ShareTag",
    "SetGoal",
    "SendMsgTo",
    "SetLevelState",
    "AddObjective",
    "RemoveObjective",
    "CompleteObjective",
    "IsObjectiveDone",
    "StepTexAnim",
    "PlaySound",
    "StopSound",
    "SetTexAnimFrame",
];

/// De quién es una variable: quien atiende (0), quien envía (1) o el tercero (2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Quien {
    Atiende,
    Envia,
    Otro,
}

impl Quien {
    fn de(n: u8) -> Quien {
        match n {
            0 => Quien::Atiende,
            1 => Quien::Envia,
            _ => Quien::Otro,
        }
    }
}

/// Lo que mete la operación 2.
#[derive(Debug, Clone, PartialEq)]
pub enum Valor {
    /// Un literal entero con su tipo (`T_BYTE` sale como `T_UINT`).
    Entero {
        tipo: u8,
        v: i32,
    },
    Real(f32),
    Cadena(Vec<u8>),
    /// La dirección de 4 bytes del propio guion (`T_PTR`): su posición.
    Puntero(usize),
    /// Una bandera del que atiende (`objeto: true`, `SCOPE_FLAG`) o del guion (`SCOPE_SCRIPT_FLAG`):
    /// `bit` 1–8 o 9 (el byte).
    Bandera {
        del_guion: bool,
        bit: u8,
        indice: u16,
    },
    /// La entidad (`SCOPE_TRIG`) o el objeto (`SCOPE_OBJ`) de alguien.
    Cosa {
        objeto: bool,
        quien: Quien,
    },
    /// La variable `indice` de la definición de alguien (`Script_PushVar`).
    Variable {
        quien: Quien,
        indice: u16,
    },
}

/// Una operación del guion.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Nada,
    Saca,
    Mete(Valor),
    /// Saca la cima y la guarda en una bandera.
    Guarda {
        del_guion: bool,
        bit: u8,
        indice: u16,
    },
    /// 4–15: `==`, `&&`, `||`, `!`, `<`, `>`, `<=`, `>=`, `+`, `-`, `*`, `/`.
    Opera(u8),
    SaltaSiCero(u16),
    Salta(u16),
    Llama(u16),
    Fin,
    PrimeraVez,
    MarcaPrimeraVez,
    Traza(i32),
}

/// Un guion que no se puede decodificar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Malo {
    pub pos: usize,
    pub que: String,
}

struct Cursor<'a> {
    b: &'a [u8],
    pc: usize,
}

impl Cursor<'_> {
    fn malo(&self, que: impl Into<String>) -> Malo {
        Malo {
            pos: self.pc,
            que: que.into(),
        }
    }
    fn u8(&mut self) -> Result<u8, Malo> {
        let v = *self
            .b
            .get(self.pc)
            .ok_or_else(|| self.malo("fuera del guion"))?;
        self.pc += 1;
        Ok(v)
    }
    fn alinea(&mut self, a: usize) {
        self.pc = self.pc.next_multiple_of(a);
    }
    fn u16(&mut self) -> Result<u16, Malo> {
        self.alinea(2);
        let s = self
            .b
            .get(self.pc..self.pc + 2)
            .ok_or_else(|| self.malo("fuera del guion"))?;
        self.pc += 2;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, Malo> {
        self.alinea(4);
        let s = self
            .b
            .get(self.pc..self.pc + 4)
            .ok_or_else(|| self.malo("fuera del guion"))?;
        self.pc += 4;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }
    /// El índice de una bandera o variable: un byte o, por el camino de 16 bits, un `u16` alineado.
    /// El original lee ese `u16` de una dirección equivocada (`script.c:1172`); un guion que
    /// funcione no lo usa, así que se lee donde está.
    fn indice(&mut self, ancho: bool) -> Result<u16, Malo> {
        if ancho {
            self.u16()
        } else {
            self.u8().map(u16::from)
        }
    }
}

/// Decodifica la operación de `pc`; devuelve la operación y dónde empieza la siguiente.
pub fn decodificar(bytes: &[u8], pc: usize) -> Result<(Op, usize), Malo> {
    let mut c = Cursor { b: bytes, pc };
    let op = match c.u8()? {
        0 => Op::Nada,
        1 => Op::Saca,
        2 => {
            let arg = c.u8()?;
            if arg >= ambito::TRIG {
                let scope = arg;
                let arg = c.u8()?;
                let ancho =
                    (ambito::TRIG16..ambito::TRIG16 + 3).contains(&arg) || arg >= ambito::OBJ16;
                let indice = c.indice(ancho)?;
                let objeto = scope >= ambito::OBJ;
                let base = if objeto { ambito::OBJ } else { ambito::TRIG };
                let quien = Quien::de((scope - base) % 3);
                if arg == tipo::PTR {
                    Op::Mete(Valor::Cosa { objeto, quien })
                } else {
                    Op::Mete(Valor::Variable { quien, indice })
                }
            } else if (ambito::FLAG..ambito::FLAG + 4).contains(&arg) {
                let bit = c.u8()?;
                let ancho = arg == ambito::FLAG16 || arg == ambito::SCRIPT_FLAG16;
                let indice = c.indice(ancho)?;
                Op::Mete(Valor::Bandera {
                    del_guion: arg >= ambito::SCRIPT_FLAG,
                    bit,
                    indice,
                })
            } else {
                match arg {
                    tipo::BYTE => Op::Mete(Valor::Entero {
                        tipo: tipo::UINT,
                        v: i32::from(c.u8()?),
                    }),
                    tipo::INT | tipo::UINT | tipo::INT_C | tipo::INT_D => Op::Mete(Valor::Entero {
                        tipo: arg,
                        v: c.u32()? as i32,
                    }),
                    tipo::FLOAT => Op::Mete(Valor::Real(f32::from_bits(c.u32()?))),
                    tipo::PTR => {
                        c.alinea(4);
                        let p = c.pc;
                        c.u32()?;
                        Op::Mete(Valor::Puntero(p))
                    }
                    tipo::STRING => {
                        let n = usize::from(c.u8()?);
                        let s = bytes
                            .get(c.pc..c.pc + n)
                            .ok_or_else(|| c.malo("cadena fuera del guion"))?
                            .to_vec();
                        c.pc += n + 1;
                        Op::Mete(Valor::Cadena(s))
                    }
                    t => return Err(c.malo(format!("tipo de literal 0x{t:X}"))),
                }
            }
        }
        3 => {
            let scope = c.u8()?;
            if !(ambito::FLAG..ambito::FLAG + 4).contains(&scope) {
                // El original solo saca la cima.
                Op::Saca
            } else {
                let bit = c.u8()?;
                let ancho = scope == ambito::FLAG16 || scope == ambito::SCRIPT_FLAG16;
                let indice = c.indice(ancho)?;
                Op::Guarda {
                    del_guion: scope >= ambito::SCRIPT_FLAG,
                    bit,
                    indice,
                }
            }
        }
        n @ 4..=15 => Op::Opera(n),
        16 => Op::SaltaSiCero(c.u16()?),
        17 => Op::Salta(c.u16()?),
        18 => Op::Llama(u16::from(c.u8()?)),
        19 => Op::Llama(c.u16()?),
        20 => Op::Fin,
        21 => Op::PrimeraVez,
        22 => Op::MarcaPrimeraVez,
        // La traza: el original solo hace un `DebugPrintf` y, del literal de 4 bytes, lee un byte
        // (`x = code[pc]`, `script.c:1368`); aquí se lista entero. Avanza lo mismo.
        23 => {
            let t = c.u8()?;
            match t {
                tipo::BYTE => Op::Traza(i32::from(c.u8()?)),
                tipo::INT | tipo::UINT => Op::Traza(c.u32()? as i32),
                t => return Err(c.malo(format!("tipo de traza 0x{t:X}"))),
            }
        }
        n => {
            return Err(Malo {
                pos: pc,
                que: format!("operación {n}"),
            });
        }
    };
    Ok((op, c.pc))
}

/// Todo el código alcanzable de un guion desde sus manejadores, por posición.
pub fn codigo(s: &Script) -> Result<BTreeMap<usize, Op>, Malo> {
    let mut hecho = BTreeMap::new();
    let mut pendientes: Vec<usize> = s.handlers.iter().map(|&(_, p)| usize::from(p)).collect();
    while let Some(mut pc) = pendientes.pop() {
        while !hecho.contains_key(&pc) {
            let (op, sig) = decodificar(&s.bytes, pc)?;
            let sigue = match op {
                Op::Fin => false,
                Op::Salta(d) => {
                    pendientes.push(usize::from(d));
                    false
                }
                Op::SaltaSiCero(d) => {
                    pendientes.push(usize::from(d));
                    true
                }
                _ => true,
            };
            hecho.insert(pc, op);
            if !sigue {
                break;
            }
            pc = sig;
        }
    }
    Ok(hecho)
}

/// Las instrucciones (`g_ScriptFuncs`) que llama un guion.
pub fn llamadas(s: &Script) -> Result<BTreeSet<u16>, Malo> {
    Ok(codigo(s)?
        .values()
        .filter_map(|op| match op {
            Op::Llama(n) => Some(*n),
            _ => None,
        })
        .collect())
}

fn nombre_quien(q: Quien) -> &'static str {
    match q {
        Quien::Atiende => "yo",
        Quien::Envia => "emisor",
        Quien::Otro => "otro",
    }
}

impl fmt::Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Op::Nada => write!(f, "nada"),
            Op::Saca => write!(f, "saca"),
            Op::Mete(v) => match v {
                Valor::Entero { v, .. } => write!(f, "mete {v}"),
                Valor::Real(x) => write!(f, "mete {x}"),
                Valor::Cadena(s) => write!(f, "mete \"{}\"", String::from_utf8_lossy(s)),
                Valor::Puntero(p) => write!(f, "mete &0x{p:X}"),
                Valor::Bandera {
                    del_guion,
                    bit,
                    indice,
                } => write!(
                    f,
                    "mete {}[{indice}].{}",
                    if *del_guion { "guion" } else { "banderas" },
                    if *bit == 9 {
                        "byte".into()
                    } else {
                        format!("bit{bit}")
                    }
                ),
                Valor::Cosa { objeto, quien } => write!(
                    f,
                    "mete {}.{}",
                    nombre_quien(*quien),
                    if *objeto { "objeto" } else { "entidad" }
                ),
                Valor::Variable { quien, indice } => {
                    write!(f, "mete {}.var{indice}", nombre_quien(*quien))
                }
            },
            Op::Guarda {
                del_guion,
                bit,
                indice,
            } => write!(
                f,
                "guarda {}[{indice}].{}",
                if *del_guion { "guion" } else { "banderas" },
                if *bit == 9 {
                    "byte".into()
                } else {
                    format!("bit{bit}")
                }
            ),
            Op::Opera(n) => {
                let s = [
                    "==", "&&", "||", "!", "<", ">", "<=", ">=", "+", "-", "*", "/",
                ];
                write!(f, "{}", s[usize::from(*n) - 4])
            }
            Op::SaltaSiCero(d) => write!(f, "si 0 salta 0x{d:X}"),
            Op::Salta(d) => write!(f, "salta 0x{d:X}"),
            Op::Llama(n) => match INSTRUCCIONES.get(usize::from(*n)) {
                Some(s) => write!(f, "llama {s}"),
                None => write!(f, "llama {n}"),
            },
            Op::Fin => write!(f, "fin"),
            Op::PrimeraVez => write!(f, "primera vez"),
            Op::MarcaPrimeraVez => write!(f, "marca primera vez"),
            Op::Traza(x) => write!(f, "traza {x}"),
        }
    }
}

/// El listado de un guion: cada manejador con su mensaje y el código alcanzable.
pub fn listado(s: &Script) -> String {
    let mut t = String::new();
    for (k, (msg, pos)) in s.handlers.iter().enumerate() {
        t += &format!("  manejador {k}: mensaje {msg} en 0x{pos:X}\n");
    }
    match codigo(s) {
        Ok(c) => {
            let entradas: BTreeSet<usize> =
                s.handlers.iter().map(|&(_, p)| usize::from(p)).collect();
            for (pc, op) in c {
                if entradas.contains(&pc) {
                    t += "\n";
                }
                t += &format!("  {pc:04X}  {op}\n");
            }
        }
        Err(m) => t += &format!("  (no se decodifica en 0x{:X}: {})\n", m.pos, m.que),
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guion(codigo: &[u8]) -> Script {
        // Un manejador del mensaje 0 en 8, sin banderas.
        let mut bytes = vec![1, 0, 0, 0, 0, 0, 8, 0];
        bytes.extend_from_slice(codigo);
        Script {
            offset: 0,
            handlers: vec![(0, 8)],
            bytes,
        }
    }

    #[test]
    fn decodifica_literales_alineados_y_llamadas() {
        // mete byte 3; mete int (alineado a 12) 7; llama 13 (SetLevelState); fin
        let s = guion(&[2, 9, 3, 2, 0xA, 0, 0, 0, 7, 0, 0, 0, 18, 13, 20]);
        let c = codigo(&s).unwrap();
        let ops: Vec<_> = c.values().cloned().collect();
        assert_eq!(
            ops,
            vec![
                Op::Mete(Valor::Entero {
                    tipo: tipo::UINT,
                    v: 3
                }),
                Op::Mete(Valor::Entero {
                    tipo: tipo::INT,
                    v: 7
                }),
                Op::Llama(13),
                Op::Fin
            ]
        );
        assert_eq!(llamadas(&s).unwrap(), BTreeSet::from([13]));
    }

    #[test]
    fn sigue_los_saltos() {
        // 8: si 0 salta 0xE; 0xB..: fin; 0xE: llama 4; fin
        let s = guion(&[16, 0, 0xE, 0, 20, 0, 18, 4, 20]);
        let c = codigo(&s).unwrap();
        assert!(c.values().any(|o| *o == Op::Llama(4)));
    }

    #[test]
    fn variables_de_quien_envia() {
        let s = guion(&[2, 0xF5, 0, 21, 20]);
        let c = codigo(&s).unwrap();
        assert_eq!(
            c[&8],
            Op::Mete(Valor::Variable {
                quien: Quien::Envia,
                indice: 21
            })
        );
    }
}
