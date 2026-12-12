//! Pasa a C el asm transliterado del SLUS (research S6/S16): `game_80010000.c` (con `comp_draw.h` y `skin_asm.h`) y
//! `game_800169FC.c`.
//!
//! Esas unidades ya son C «una sentencia por instrucción» sobre variables globales de registro
//! (`register u32 r_t0 asm("$8")`), salvo las instrucciones que el C no puede decir (ramas con hueco de retardo,
//! `jal`, `jr`, multiplicación, GTE, `lui %hi`), que van en sentencias `__asm__`. El traductor trabaja sobre el C ya
//! preprocesado (las macros `OVL`, `NAME`, `LBL` del decomp ya dan el nombre de cada símbolo y etiqueta) y:
//!
//! - cambia los registros globales por variables `u32` de la unidad (`$sp` es `nat_mips_sp`, la pila de MIPS que
//!   comparte con `SetSp`; `$zero` es una constante 0);
//! - traduce cada `__asm__` instrucción a instrucción (lista en `instruccion`):
//!   * ramas (`b`, `beq(z)`, `bne(z)`, `bltz`, `bgez`, `bgtz`, `blez`): la condición se evalúa antes del hueco de
//!     retardo, que se ejecuta siempre, y después el salto (`goto`);
//!   * `j etiqueta` -> hueco y `goto`; `jal f` y `bgezal`/`bltzal` -> hueco y llamada a la rutina (`asm_f`); `jr $ra`
//!     -> hueco y `return`; `jr $t0` de `Tri_Subdivide` -> su tabla de saltos como `switch`;
//!   * `mult`/`multu`/`div`/`mflo`/`mfhi` -> HI/LO de MIPS (con la división por cero de la consola);
//!   * `mtc2`/`mfc2`/`ctc2`/`cfc2`/`lwc2`/`swc2`/`cop2` -> el GTE en software;
//!   * `lui`/`addiu`/`lw`/`sw` con `%hi`/`%lo` de un símbolo -> su dirección partida como en MIPS;
//!   * aritmética, lógica, desplazamientos, cargas y almacenamientos -> su C;
//!   * `break` -> `nat_break`; `.set`, `.pushsection`, `.popsection`, `.size` -> nada;
//! - cada rutina pasa a llamarse `asm_<nombre>(void)` (el convenio de registros propio del asm) y, con su nombre, una
//!   envoltura de C (`u32 f(u32 a0, u32 a1, u32 a2, u32 a3)`) pone `$a0`-`$a3` y devuelve `$v0`, para el C del juego.
//!
//! La tabla de saltos de `Tri_Subdivide` salta dentro de `Tri_SubdivideMulti` (casos 3, 5, 6 y 7) y esta vuelve con
//! `b Tri_Subdivide_ret`: aquí `Tri_SubdivideMulti` recibe el caso por el que entra y vuelve a `Tri_Subdivide`, que
//! sigue en su etiqueta `ret`.

use std::collections::{BTreeMap, BTreeSet};

const REGS: [&str; 32] = [
    "zero", "at", "v0", "v1", "a0", "a1", "a2", "a3", "t0", "t1", "t2", "t3", "t4", "t5", "t6",
    "t7", "s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "t8", "t9", "k0", "k1", "gp", "sp", "fp",
    "ra",
];

/// Una sentencia `__asm__` del C preprocesado.
struct Asm {
    plantilla: String,
    salidas: Vec<String>,
    entradas: Vec<String>,
}

pub fn traducir(texto: &str, unidad: &str) -> Result<String, String> {
    let mut t = Traductor {
        unidad: unidad.to_string(),
        contador: 0,
        simbolos: BTreeSet::new(),
    };
    // 1. Recorre el texto: copia el C y traduce cada __asm__.
    let mut salida = String::new();
    let bytes = texto.as_bytes();
    let mut i = 0;
    let mut funcion_actual = String::new();
    let mut funciones: Vec<String> = Vec::new();
    let mut nivel_llaves = 0i32;
    let mut inicio_linea = true;
    while i < bytes.len() {
        let resto = &texto[i..];
        // Cadenas y caracteres del C: tal cual.
        let c = bytes[i];
        if c == b'"' || c == b'\'' {
            let fin = fin_literal(texto, i)?;
            salida.push_str(&texto[i..fin]);
            i = fin;
            inicio_linea = false;
            continue;
        }
        if c == b'{' {
            nivel_llaves += 1;
        }
        if c == b'}' {
            nivel_llaves -= 1;
        }
        // Declaración de registro global.
        if inicio_linea && resto.starts_with("register ") {
            let fin = resto.find(';').ok_or("registro sin ;")? + 1;
            let decl = &resto[..fin];
            let nombre = decl
                .split_whitespace()
                .find(|p| p.starts_with("r_"))
                .ok_or_else(|| format!("registro raro: {decl}"))?;
            match nombre {
                "r_sp" => salida.push_str("/* $sp: nat_mips_sp (nativo.h) */"),
                "r_zero" => salida.push_str("static const u32 r_zero = 0;"),
                _ => salida.push_str(&format!("static u32 {nombre};")),
            }
            i += fin;
            continue;
        }
        // Cabecera de función de nivel superior: `void Nombre(void) {`.
        if inicio_linea && nivel_llaves == 0 && resto.starts_with("void ") {
            let linea = &resto[..resto.find('\n').unwrap_or(resto.len())];
            if let Some(nombre) = cabecera_funcion(linea) {
                funcion_actual = nombre.clone();
                funciones.push(nombre.clone());
                if es_multi(&nombre) {
                    // Entra por el caso de la tabla de saltos de Tri_Subdivide (3: el principio).
                    let sfx = nombre.trim_start_matches("Tri_SubdivideMulti").to_string();
                    salida.push_str(&format!(
                        "void asm_{nombre}_caso(int nat_caso) {{\n    switch (nat_caso) {{\n    case 5: goto nat_LTri_Subdivide{sfx}_case5;\n    case 6: goto nat_LTri_Subdivide{sfx}_case6;\n    case 7: goto nat_LTri_Subdivide{sfx}_case7;\n    default: break;\n    }}"
                    ));
                } else {
                    salida.push_str(&format!("void asm_{nombre}(void) {{"));
                }
                i += linea.find('{').unwrap() + 1;
                nivel_llaves += 1;
                continue;
            }
        }
        // __asm__ / asm.
        if let Some(largo) = palabra_asm(resto)
            && (i == 0 || !es_ident(bytes[i - 1]))
        {
            let (a, fin) = leer_asm(texto, i + largo)?;
            // Termina en `;` (sentencia) o en `)` dentro de una declaración.
            let mut j = fin;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if nivel_llaves == 0 {
                // asm de nivel superior (.popsection, .size, .set): no hace nada en el nativo.
                if j < bytes.len() && bytes[j] == b';' {
                    j += 1;
                }
                salida.push_str("/* asm de nivel superior quitado */");
                i = j;
                continue;
            }
            let c = t
                .sentencia(&a, &funcion_actual)
                .map_err(|e| format!("{funcion_actual}: {e}\n  {}", a.plantilla))?;
            salida.push_str(&c);
            i = fin;
            inicio_linea = false;
            continue;
        }
        inicio_linea = c == b'\n';
        salida.push(c as char);
        i += 1;
    }

    // 2. Nombres: las rutinas del asm se llaman asm_<nombre> dentro; `r_sp` es la pila compartida.
    let mut salida = reemplazar_ident(&salida, "r_sp", "nat_mips_sp");
    for f in &funciones {
        if !es_multi(f) {
            salida = reemplazar_ident(&salida, f, &format!("asm_{f}"));
        }
    }
    // El reemplazo anterior también toca las cabeceras ya escritas `asm_X`: deshace `asm_asm_`.
    let salida = salida.replace("asm_asm_", "asm_");

    // 3. Delante: ayudas de MIPS, prototipos y los símbolos que cita el asm.
    let mut pre = String::from(PRELUDIO);
    for f in &funciones {
        if es_multi(f) {
            pre.push_str(&format!("void asm_{f}_caso(int nat_caso);\n"));
        } else {
            pre.push_str(&format!("void asm_{f}(void);\n"));
        }
    }
    // Los símbolos que el C ya declara (las tablas de la propia unidad, `const u32 x[]`, o `u32 x[]` si el juego
    // escribe en ellas) se adelantan con ese tipo.
    let sin_cadenas = quitar_cadenas(texto);
    for s in &t.simbolos {
        if contiene_ident(&sin_cadenas, s) {
            let cualif = if sin_cadenas.contains(&format!("const u32 {s}[]")) {
                "const "
            } else {
                ""
            };
            pre.push_str(&format!("extern {cualif}u32 {s}[];\n"));
        } else {
            pre.push_str(&format!("extern u8 {s}[];\n"));
        }
    }
    // 4. Detrás: las envolturas de C.
    let mut post = String::from(
        "\n/* Envolturas de C de las rutinas del asm (tools/nativo/build/traductor.rs). */\n",
    );
    for f in &funciones {
        let cuerpo = if es_multi(f) {
            format!("asm_{f}_caso(3)")
        } else {
            format!("asm_{f}()")
        };
        post.push_str(&format!(
            "u32 {f}(u32 a0, u32 a1, u32 a2, u32 a3) {{\n    r_a0 = a0; r_a1 = a1; r_a2 = a2; r_a3 = a3;\n    {cuerpo};\n    return r_v0;\n}}\n"
        ));
    }
    let _ = &t.unidad;
    Ok(insertar_preludio(&salida, &pre) + &post)
}

const PRELUDIO: &str = r#"
/* ---- Preludio del traductor (tools/nativo/build/traductor.rs) ---- */
void nat_gte_mtc2(u32 reg, u32 value);
u32 nat_gte_mfc2(u32 reg);
void nat_gte_ctc2(u32 reg, u32 value);
u32 nat_gte_cfc2(u32 reg);
void nat_gte_cop2(u32 op);
void nat_break(unsigned int code);
s32 psx_printf();
static u32 nat_hi, nat_lo;
static void nat_mult(u32 a, u32 b) {
    long long p = (long long) (s32) a * (long long) (s32) b;
    nat_lo = (u32) p;
    nat_hi = (u32) ((unsigned long long) p >> 32);
}
static void nat_multu(u32 a, u32 b) {
    unsigned long long p = (unsigned long long) a * (unsigned long long) b;
    nat_lo = (u32) p;
    nat_hi = (u32) (p >> 32);
}
/* div de MIPS: entre 0, LO = -1 (o 1 si el dividendo es negativo) y HI = el dividendo; 0x80000000 / -1 no desborda. */
static void nat_div(u32 a, u32 b) {
    s32 n = (s32) a, d = (s32) b;
    if (d == 0) {
        nat_lo = n < 0 ? 1u : 0xFFFFFFFFu;
        nat_hi = (u32) n;
    } else if (n == (s32) 0x80000000 && d == -1) {
        nat_lo = 0x80000000u;
        nat_hi = 0;
    } else {
        nat_lo = (u32) (n / d);
        nat_hi = (u32) (n % d);
    }
}
static void nat_divu(u32 a, u32 b) {
    if (b == 0) {
        nat_lo = 0xFFFFFFFFu;
        nat_hi = a;
    } else {
        nat_lo = a / b;
        nat_hi = a % b;
    }
}
/* %hi y %lo de una dirección, como los parte el ensamblador de MIPS (el %lo va con signo). */
#define NAT_HI16(a) ((((u32) (a) + 0x8000u) >> 16) & 0xFFFFu)
#define NAT_LO16(a) ((u32) (s32) (s16) ((u32) (a) & 0xFFFFu))
/* ---- fin del preludio ---- */
"#;

fn insertar_preludio(texto: &str, pre: &str) -> String {
    // Después de los typedef de common.h (u32, s16...): delante de la primera declaración de registro traducida.
    let marca = texto
        .find("static const u32 r_zero")
        .or_else(|| texto.find("static u32 r_"))
        .unwrap_or(0);
    format!("{}{}{}", &texto[..marca], pre, &texto[marca..])
}

fn es_multi(f: &str) -> bool {
    f.starts_with("Tri_SubdivideMulti")
}

struct Traductor {
    unidad: String,
    contador: u32,
    simbolos: BTreeSet<String>,
}

impl Traductor {
    fn sentencia(&mut self, a: &Asm, funcion: &str) -> Result<String, String> {
        self.contador += 1;
        let id = self.contador;
        // Operandos: %N -> su expresión (casi siempre una variable de registro).
        let operandos: Vec<String> = a.salidas.iter().chain(a.entradas.iter()).cloned().collect();
        let mut plantilla = a.plantilla.replace("%%", "%");
        for (n, op) in operandos.iter().enumerate().rev() {
            let reg = op
                .strip_prefix("r_")
                .map(|r| format!("${r}"))
                .unwrap_or_else(|| format!("@{op}@"));
            plantilla = plantilla.replace(&format!("%{n}"), &reg);
        }
        // Instrucciones (y etiquetas).
        let mut ins: Vec<String> = Vec::new();
        for l in plantilla.split(['\n', ';']) {
            let l = l.trim();
            if l.is_empty()
                || l.starts_with(".set")
                || l.starts_with(".pushsection")
                || l.starts_with(".popsection")
            {
                continue;
            }
            ins.push(l.to_string());
        }
        let mut c = String::from("{ ");
        let mut k = 0;
        while k < ins.len() {
            let l = &ins[k];
            if let Some(etq) = l.strip_suffix(':') {
                c.push_str(&format!("{}:; ", self.etiqueta(etq, id)));
                k += 1;
                continue;
            }
            let (op, args) = partir(l);
            if es_salto(&op) {
                let hueco = match ins.get(k + 1) {
                    Some(h) if !h.ends_with(':') => self.instruccion(h, id)?,
                    _ => String::new(),
                };
                c.push_str(&self.salto(&op, &args, &hueco, funcion, id)?);
                k += 2;
                continue;
            }
            c.push_str(&self.instruccion(l, id)?);
            k += 1;
        }
        c.push('}');
        Ok(c)
    }

    fn etiqueta(&self, etq: &str, id: u32) -> String {
        if let Some(n) = etq.strip_prefix(".L") {
            format!("nat_L{}", n)
        } else if etq.chars().all(|c| c.is_ascii_digit()) {
            format!("nat_loc{id}_{etq}")
        } else {
            format!("nat_L{etq}")
        }
    }

    fn destino(&self, d: &str, id: u32) -> String {
        if let Some(n) = d
            .strip_suffix('f')
            .filter(|n| n.chars().all(|c| c.is_ascii_digit()))
        {
            return format!("nat_loc{id}_{n}");
        }
        self.etiqueta(d, id)
    }

    fn salto(
        &mut self,
        op: &str,
        args: &[String],
        hueco: &str,
        funcion: &str,
        id: u32,
    ) -> Result<String, String> {
        let r = |s: &String| reg(s);
        let cond = match op {
            "b" | "j" => None,
            "beqz" => Some(format!("{} == 0", r(&args[0])?)),
            "bnez" => Some(format!("{} != 0", r(&args[0])?)),
            "beq" => Some(format!("{} == {}", r(&args[0])?, r(&args[1])?)),
            "bne" => Some(format!("{} != {}", r(&args[0])?, r(&args[1])?)),
            "bltz" | "bltzal" => Some(format!("(s32) {} < 0", r(&args[0])?)),
            "bgez" | "bgezal" => Some(format!("(s32) {} >= 0", r(&args[0])?)),
            "bgtz" => Some(format!("(s32) {} > 0", r(&args[0])?)),
            "blez" => Some(format!("(s32) {} <= 0", r(&args[0])?)),
            "jal" | "jr" => None,
            _ => return Err(format!("salto desconocido {op}")),
        };
        let objetivo = args.last().ok_or("salto sin destino")?.clone();
        match op {
            "jal" | "bgezal" | "bltzal" => {
                let llamada = self.llamada(&objetivo)?;
                Ok(match cond {
                    None => format!("{hueco}{llamada} "),
                    Some(c) => format!("{{ int nat_c = {c}; {hueco}if (nat_c) {{ {llamada} }} }} "),
                })
            }
            "jr" => {
                if objetivo == "$ra" {
                    Ok(format!("{hueco}return; "))
                } else if objetivo == "$t0" && funcion.starts_with("Tri_Subdivide") {
                    // Tabla de saltos de Tri_Subdivide (parches/slus_dibujo.txt deja en ella el número de caso).
                    let sfx = funcion.trim_start_matches("Tri_Subdivide");
                    let mut s = format!("{hueco}switch (r_t0) {{ ");
                    for n in 1..=7 {
                        if [1, 2, 4].contains(&n) {
                            s.push_str(&format!(
                                "case {n}: goto nat_LTri_Subdivide{sfx}_case{n}; "
                            ));
                        } else {
                            s.push_str(&format!(
                                "case {n}: asm_Tri_SubdivideMulti{sfx}_caso({n}); goto nat_LTri_Subdivide{sfx}_ret; "
                            ));
                        }
                    }
                    s.push_str("default: nat_break(0x7AB); } ");
                    Ok(s)
                } else {
                    Err(format!("jr {objetivo} sin traducción"))
                }
            }
            _ => {
                let destino = if es_multi(funcion) && objetivo.ends_with("_ret") {
                    // Tri_SubdivideMulti vuelve a la etiqueta `ret` de Tri_Subdivide (ver arriba).
                    "return".to_string()
                } else {
                    format!("goto {}", self.destino(&objetivo, id))
                };
                Ok(match cond {
                    None => format!("{hueco}{destino}; "),
                    Some(c) => format!("{{ int nat_c = {c}; {hueco}if (nat_c) {destino}; }} "),
                })
            }
        }
    }

    fn llamada(&mut self, f: &str) -> Result<String, String> {
        if f == "printf" {
            return Ok("r_v0 = (u32) psx_printf((char *) r_a0, r_a1, r_a2, r_a3);".into());
        }
        if es_multi(f) {
            return Ok(format!("asm_{f}_caso(3);"));
        }
        if !f.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(format!("llamada rara: {f}"));
        }
        Ok(format!("asm_{f}();"))
    }

    fn instruccion(&mut self, l: &str, _id: u32) -> Result<String, String> {
        let (op, a) = partir(l);
        let w = |d: &String, e: String| -> Result<String, String> {
            let d = reg(d)?;
            if d == "r_zero" {
                Ok(format!("(void) ({e}); "))
            } else {
                Ok(format!("{d} = (u32) ({e}); "))
            }
        };
        let r = |s: &String| reg(s);
        let imm = |s: &String| inmediato(s);
        Ok(match op.as_str() {
            "nop" => String::new(),
            "move" => w(&a[0], r(&a[1])?)?,
            "li" => w(&a[0], format!("{}u", imm(&a[1])?))?,
            "lui" => {
                if let Some(s) = simbolo_rel(&a[1], "%hi(") {
                    self.simbolos.insert(s.clone());
                    w(&a[0], format!("NAT_HI16(&{s}) << 16"))?
                } else {
                    w(&a[0], format!("(u32) ({}) << 16", imm(&a[1])?))?
                }
            }
            "addu" | "add" => w(&a[0], format!("{} + {}", r(&a[1])?, r(&a[2])?))?,
            "subu" | "sub" => w(&a[0], format!("{} - {}", r(&a[1])?, r(&a[2])?))?,
            "addiu" | "addi" => {
                if let Some(s) = simbolo_rel(&a[2], "%lo(") {
                    self.simbolos.insert(s.clone());
                    w(&a[0], format!("{} + NAT_LO16(&{s})", r(&a[1])?))?
                } else {
                    w(&a[0], format!("{} + (u32) ({})", r(&a[1])?, imm(&a[2])?))?
                }
            }
            "and" => w(&a[0], format!("{} & {}", r(&a[1])?, r(&a[2])?))?,
            "or" => w(&a[0], format!("{} | {}", r(&a[1])?, r(&a[2])?))?,
            "xor" => w(&a[0], format!("{} ^ {}", r(&a[1])?, r(&a[2])?))?,
            "nor" => w(&a[0], format!("~({} | {})", r(&a[1])?, r(&a[2])?))?,
            "andi" => w(
                &a[0],
                format!("{} & ((u32) ({}) & 0xFFFFu)", r(&a[1])?, imm(&a[2])?),
            )?,
            "ori" => w(
                &a[0],
                format!("{} | ((u32) ({}) & 0xFFFFu)", r(&a[1])?, imm(&a[2])?),
            )?,
            "xori" => w(
                &a[0],
                format!("{} ^ ((u32) ({}) & 0xFFFFu)", r(&a[1])?, imm(&a[2])?),
            )?,
            "slt" => w(&a[0], format!("(s32) {} < (s32) {}", r(&a[1])?, r(&a[2])?))?,
            "sltu" => w(&a[0], format!("{} < {}", r(&a[1])?, r(&a[2])?))?,
            "slti" => w(
                &a[0],
                format!("(s32) {} < (s32) ({})", r(&a[1])?, imm(&a[2])?),
            )?,
            "sltiu" => w(
                &a[0],
                format!("{} < (u32) (s32) ({})", r(&a[1])?, imm(&a[2])?),
            )?,
            "sll" => w(&a[0], format!("{} << ({} & 31)", r(&a[1])?, imm(&a[2])?))?,
            "srl" => w(&a[0], format!("{} >> ({} & 31)", r(&a[1])?, imm(&a[2])?))?,
            "sra" => w(
                &a[0],
                format!("(u32) ((s32) {} >> ({} & 31))", r(&a[1])?, imm(&a[2])?),
            )?,
            "sllv" => w(&a[0], format!("{} << ({} & 31)", r(&a[1])?, r(&a[2])?))?,
            "srlv" => w(&a[0], format!("{} >> ({} & 31)", r(&a[1])?, r(&a[2])?))?,
            "srav" => w(
                &a[0],
                format!("(u32) ((s32) {} >> ({} & 31))", r(&a[1])?, r(&a[2])?),
            )?,
            "mult" => format!("nat_mult({}, {}); ", r(&a[0])?, r(&a[1])?),
            "multu" => format!("nat_multu({}, {}); ", r(&a[0])?, r(&a[1])?),
            "div" | "divu" => {
                // `div $zero, a, b` (forma de gas que no añade la comprobación) o `div a, b`.
                let (x, y) = if a.len() == 3 {
                    (&a[1], &a[2])
                } else {
                    (&a[0], &a[1])
                };
                format!("nat_{op}({}, {}); ", r(x)?, r(y)?)
            }
            "mflo" => w(&a[0], "nat_lo".into())?,
            "mfhi" => w(&a[0], "nat_hi".into())?,
            "mtc2" => format!("nat_gte_mtc2({}, {}); ", cop(&a[1])?, r(&a[0])?),
            "ctc2" => format!("nat_gte_ctc2({}, {}); ", cop(&a[1])?, r(&a[0])?),
            "mfc2" => w(&a[0], format!("nat_gte_mfc2({})", cop(&a[1])?))?,
            "cfc2" => w(&a[0], format!("nat_gte_cfc2({})", cop(&a[1])?))?,
            "cop2" => format!("nat_gte_cop2({}u); ", imm(&a[0])?),
            "lwc2" => format!(
                "nat_gte_mtc2({}, *(u32 *) ({})); ",
                cop(&a[0])?,
                self.dir(&a[1])?
            ),
            "swc2" => format!(
                "*(u32 *) ({}) = nat_gte_mfc2({}); ",
                self.dir(&a[1])?,
                cop(&a[0])?
            ),
            "lw" => w(&a[0], format!("*(u32 *) ({})", self.dir(&a[1])?))?,
            "lh" => w(&a[0], format!("(s32) *(s16 *) ({})", self.dir(&a[1])?))?,
            "lhu" => w(&a[0], format!("*(u16 *) ({})", self.dir(&a[1])?))?,
            "lb" => w(&a[0], format!("(s32) *(s8 *) ({})", self.dir(&a[1])?))?,
            "lbu" => w(&a[0], format!("*(u8 *) ({})", self.dir(&a[1])?))?,
            "sw" => format!("*(u32 *) ({}) = {}; ", self.dir(&a[1])?, r(&a[0])?),
            "sh" => format!("*(u16 *) ({}) = (u16) {}; ", self.dir(&a[1])?, r(&a[0])?),
            "sb" => format!("*(u8 *) ({}) = (u8) {}; ", self.dir(&a[1])?, r(&a[0])?),
            "break" => format!(
                "nat_break({}u); ",
                a.first().map(imm).transpose()?.unwrap_or("0".into())
            ),
            ".size" => String::new(),
            _ => return Err(format!("instrucción sin traducción: {l}")),
        })
    }

    /// `desplazamiento(base)` -> dirección como u32 (el desplazamiento puede ser `%lo(símbolo)`).
    fn dir(&mut self, s: &str) -> Result<String, String> {
        let abre = s.rfind('(').ok_or_else(|| format!("dirección rara: {s}"))?;
        let base = reg(&s[abre + 1..s.len() - 1])?;
        let off = s[..abre].trim();
        if off.is_empty() {
            return Ok(base);
        }
        if let Some(sim) = simbolo_rel(off, "%lo(") {
            self.simbolos.insert(sim.clone());
            return Ok(format!("{base} + NAT_LO16(&{sim})"));
        }
        Ok(format!("{base} + (u32) ({})", inmediato(off)?))
    }
}

fn simbolo_rel(s: &str, pre: &str) -> Option<String> {
    let s = s.trim();
    let resto = s.strip_prefix(pre)?;
    // %lo(sym)  o  %lo(sym)($reg) ya separado por dir().
    let fin = resto.find(')')?;
    Some(resto[..fin].trim().to_string())
}

fn es_salto(op: &str) -> bool {
    matches!(
        op,
        "b" | "j"
            | "jal"
            | "jr"
            | "beqz"
            | "bnez"
            | "beq"
            | "bne"
            | "bltz"
            | "bgez"
            | "bgtz"
            | "blez"
            | "bgezal"
            | "bltzal"
    )
}

fn partir(l: &str) -> (String, Vec<String>) {
    let l = l.trim();
    let (op, resto) = match l.find(char::is_whitespace) {
        Some(i) => (&l[..i], l[i..].trim()),
        None => (l, ""),
    };
    let args = if resto.is_empty() {
        Vec::new()
    } else {
        resto.split(',').map(|s| s.trim().to_string()).collect()
    };
    (op.to_string(), args)
}

fn reg(s: &str) -> Result<String, String> {
    let s = s.trim();
    if let Some(op) = s.strip_prefix('@').and_then(|x| x.strip_suffix('@')) {
        return Ok(format!("(u32) ({op})"));
    }
    let n = s
        .strip_prefix('$')
        .ok_or_else(|| format!("registro raro: {s}"))?;
    let nombre = if let Ok(k) = n.parse::<usize>() {
        REGS.get(k).copied().ok_or("registro fuera de rango")?
    } else {
        n
    };
    let nombre = if nombre == "s8" { "fp" } else { nombre };
    if !REGS.contains(&nombre) {
        return Err(format!("registro desconocido: {s}"));
    }
    Ok(match nombre {
        "sp" => "nat_mips_sp".to_string(),
        "gp" => return Err("$gp no se usa en el nativo".into()),
        _ => format!("r_{nombre}"),
    })
}

/// Registro del GTE (`$9`).
fn cop(s: &str) -> Result<String, String> {
    let n = s
        .trim()
        .strip_prefix('$')
        .ok_or_else(|| format!("registro del GTE raro: {s}"))?;
    n.parse::<u32>()
        .map(|k| k.to_string())
        .map_err(|_| format!("registro del GTE raro: {s}"))
}

fn inmediato(s: &str) -> Result<String, String> {
    let s = s.trim();
    let (neg, v) = match s.strip_prefix('-') {
        Some(v) => (true, v),
        None => (false, s),
    };
    let n = if let Some(h) = v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).map_err(|_| format!("inmediato raro: {s}"))?
    } else {
        v.parse::<i64>()
            .map_err(|_| format!("inmediato raro: {s}"))?
    };
    let n = if neg { -n } else { n };
    Ok(format!("{}", n as i32))
}

fn cabecera_funcion(linea: &str) -> Option<String> {
    // void Nombre(void) {
    let resto = linea.strip_prefix("void ")?.trim_start();
    let abre = resto.find('(')?;
    let nombre = resto[..abre].trim();
    if !nombre
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
        || nombre.is_empty()
    {
        return None;
    }
    let tras = resto[abre..].trim();
    if tras.starts_with("(void)") && tras[6..].trim_start().starts_with('{') {
        Some(nombre.to_string())
    } else {
        None
    }
}

fn palabra_asm(s: &str) -> Option<usize> {
    for p in ["__asm__", "asm"] {
        if s.starts_with(p)
            && s[p.len()..]
                .chars()
                .next()
                .is_some_and(|c| !c.is_ascii_alphanumeric() && c != '_')
        {
            return Some(p.len());
        }
    }
    None
}

fn es_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn fin_literal(t: &str, i: usize) -> Result<usize, String> {
    let b = t.as_bytes();
    let q = b[i];
    let mut j = i + 1;
    while j < b.len() {
        if b[j] == b'\\' {
            j += 2;
            continue;
        }
        if b[j] == q {
            return Ok(j + 1);
        }
        j += 1;
    }
    Err("literal sin cerrar".into())
}

/// Lee `[volatile] ( "plantilla" ... : salidas : entradas : clobbers )` desde `i` (tras la palabra asm). Devuelve la
/// sentencia y la posición tras el `)` final.
fn leer_asm(t: &str, mut i: usize) -> Result<(Asm, usize), String> {
    let b = t.as_bytes();
    let saltar = |i: &mut usize| {
        while *i < b.len() && b[*i].is_ascii_whitespace() {
            *i += 1;
        }
    };
    saltar(&mut i);
    for p in ["__volatile__", "volatile"] {
        if t[i..].starts_with(p) {
            i += p.len();
        }
    }
    saltar(&mut i);
    if b.get(i) != Some(&b'(') {
        return Err(format!(
            "asm sin paréntesis cerca de {}",
            &t[i..(i + 40).min(t.len())]
        ));
    }
    i += 1;
    // Partes separadas por ':' a profundidad 0.
    let mut partes: Vec<String> = vec![String::new()];
    let mut prof = 0;
    loop {
        let c = *b.get(i).ok_or("asm sin cerrar")?;
        if c == b'"' {
            let f = fin_literal(t, i)?;
            partes.last_mut().unwrap().push_str(&t[i..f]);
            i = f;
            continue;
        }
        match c {
            b'(' => prof += 1,
            b')' if prof == 0 => {
                i += 1;
                break;
            }
            b')' => prof -= 1,
            b':' if prof == 0 => {
                partes.push(String::new());
                i += 1;
                continue;
            }
            _ => {}
        }
        partes.last_mut().unwrap().push(c as char);
        i += 1;
    }
    let plantilla = concatenar_cadenas(&partes[0])?;
    let ops = |k: usize| -> Vec<String> { partes.get(k).map(|p| operandos(p)).unwrap_or_default() };
    Ok((
        Asm {
            plantilla,
            salidas: ops(1),
            entradas: ops(2),
        },
        i,
    ))
}

/// `"=r"(r_t0), "r"(r_t1)` -> ["r_t0", "r_t1"].
fn operandos(p: &str) -> Vec<String> {
    let mut r = Vec::new();
    let mut prof = 0;
    let mut actual = String::new();
    let mut en_cadena = false;
    for c in p.chars() {
        if c == '"' {
            en_cadena = !en_cadena;
            continue;
        }
        if en_cadena {
            continue;
        }
        match c {
            '(' => {
                prof += 1;
                if prof == 1 {
                    continue;
                }
            }
            ')' => {
                prof -= 1;
                if prof == 0 {
                    r.push(actual.trim().to_string());
                    actual.clear();
                    continue;
                }
            }
            _ => {}
        }
        if prof > 0 {
            actual.push(c);
        }
    }
    r
}

/// Junta las cadenas adyacentes y quita los escapes de C.
fn concatenar_cadenas(s: &str) -> Result<String, String> {
    let mut r = String::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            let f = fin_literal(s, i)?;
            let dentro = &s[i + 1..f - 1];
            let mut cs = dentro.chars();
            while let Some(c) = cs.next() {
                if c == '\\' {
                    match cs.next() {
                        Some('n') => r.push('\n'),
                        Some('t') => r.push('\t'),
                        Some('"') => r.push('"'),
                        Some('\\') => r.push('\\'),
                        Some(o) => r.push(o),
                        None => {}
                    }
                } else {
                    r.push(c);
                }
            }
            i = f;
        } else {
            i += 1;
        }
    }
    Ok(r)
}

fn reemplazar_ident(t: &str, de: &str, a: &str) -> String {
    let mut r = String::with_capacity(t.len());
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            let f = fin_literal(t, i).unwrap_or(b.len());
            r.push_str(&t[i..f]);
            i = f;
            continue;
        }
        if t[i..].starts_with(de)
            && (i == 0 || !es_ident(b[i - 1]))
            && b.get(i + de.len()).is_none_or(|&c| !es_ident(c))
        {
            r.push_str(a);
            i += de.len();
            continue;
        }
        let c = t[i..].chars().next().unwrap();
        r.push(c);
        i += c.len_utf8();
    }
    r
}

fn quitar_cadenas(t: &str) -> String {
    let mut r = String::new();
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"' {
            i = fin_literal(t, i).unwrap_or(b.len());
            continue;
        }
        let c = t[i..].chars().next().unwrap();
        r.push(c);
        i += c.len_utf8();
    }
    r
}

fn contiene_ident(t: &str, s: &str) -> bool {
    let b = t.as_bytes();
    let mut desde = 0;
    while let Some(k) = t[desde..].find(s) {
        let i = desde + k;
        if (i == 0 || !es_ident(b[i - 1])) && b.get(i + s.len()).is_none_or(|&c| !es_ident(c)) {
            return true;
        }
        desde = i + s.len();
    }
    false
}

#[allow(dead_code)]
fn _no_usado(_: BTreeMap<(), ()>) {}
