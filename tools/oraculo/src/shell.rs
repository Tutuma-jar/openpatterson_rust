//! La shell del port frente al volcado de `nativo_shell` (`tools/nativo/FORMATO.md`, «Volcado»): estado de
//! los menús por fotograma.
//!
//! El volcado del nativo trae, en cada fotograma de la shell (`g_ShellFrame`), la pantalla, el elemento
//! elegido, su opción, lo que se lanza y los botones del mando 1 que leyó `Pad_Update` (`mando`). La línea
//! `n` se escribe tras leer el mando del fotograma `n` y antes de su `Menu_RunFrame`: su estado es el que
//! dejó el fotograma `n - 1`. El port parte de [`Shell::new`] (la línea 1, antes de ningún
//! `Menu_RunFrame`), da un [`Shell::paso`] por fotograma con los botones de la línea `n` y se compara con la
//! línea `n + 1`.
//!
//! Lo que el port pide fuera se contesta como el modelo del nativo (`tools/nativo/src/shell_sdk.rs`): cada
//! vídeo acaba al momento (el STR del nativo acaba en su primer fotograma), no hay tarjeta (cargar y guardar
//! fallan) y ninguna voz suena.

use game::shell::flujo::{Boton, Salida, Shell, botones};

/// El estado de los menús en un fotograma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EstadoShell {
    pub paso: u32,
    pub menu: String,
    pub cursor: String,
    pub opcion: Option<u32>,
    pub mision: u32,
    pub nivel: u32,
    pub hecho: bool,
    /// Los botones del mando 1 leídos en este fotograma (solo el nativo).
    pub mando: u16,
}

fn campo<'a>(l: &'a str, k: &str) -> Option<&'a str> {
    l.split_whitespace()
        .find_map(|c| c.strip_prefix(k)?.strip_prefix('='))
}

fn hex(l: &str, k: &str) -> Result<u32, String> {
    let v = campo(l, k).ok_or_else(|| format!("falta {k}: {l}"))?;
    u32::from_str_radix(v, 16).map_err(|_| format!("{k}={v} no es hexadecimal"))
}

/// Un nombre de pantalla o de elemento como se guarda en `grabaciones/oraculo` (los nombres salen de los
/// guiones del disco, que no entran en el repositorio): `#` y su FNV-1a de 32 bits.
pub fn cifrado(nombre: &str) -> String {
    let h = nombre.bytes().fold(0x811C_9DC5u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    format!("#{h:08X}")
}

/// El volcado de `nativo_shell` sin nombres: cada pantalla y elemento, [`cifrado`], y solo los campos que se
/// comparan (lo que se guarda en `grabaciones/oraculo`).
pub fn filtrar(texto: &str) -> Result<String, String> {
    let mut t = String::new();
    for e in leer_nativo(texto)? {
        let c = |n: &str| {
            if n.starts_with('#') {
                n.to_string()
            } else {
                cifrado(n)
            }
        };
        t.push_str(&format!(
            "paso={:08X} menu={} cursor={} opcion={:08X} mision={:08X} nivel={:08X} hecho={:08X} mando={:08X}
",
            e.paso,
            c(&e.menu),
            c(&e.cursor),
            e.opcion.unwrap_or(0xFFFF_FFFF),
            e.mision,
            e.nivel,
            u32::from(e.hecho),
            e.mando
        ));
    }
    Ok(t)
}

/// Las líneas de fotograma del volcado del nativo (sin la del paso 0, anterior a los menús, ni la de fin).
pub fn leer_nativo(texto: &str) -> Result<Vec<EstadoShell>, String> {
    let mut v = Vec::new();
    for l in texto.lines().filter(|l| l.starts_with("paso=")) {
        let menu = campo(l, "menu").unwrap_or("-");
        if menu == "-" {
            continue;
        }
        let cursor = campo(l, "cursor").unwrap_or("-");
        let cursor = cursor
            .split_once(':')
            .map_or(cursor, |(_, n)| n)
            .to_string();
        let opcion = hex(l, "opcion")?;
        v.push(EstadoShell {
            paso: hex(l, "paso")?,
            menu: menu.to_string(),
            cursor,
            opcion: (opcion != 0xFFFF_FFFF).then_some(opcion),
            mision: hex(l, "mision")?,
            nivel: hex(l, "nivel")?,
            hecho: hex(l, "hecho")? != 0,
            mando: hex(l, "mando")? as u16,
        });
    }
    if v.is_empty() {
        return Err("el volcado no tiene fotogramas de la shell".into());
    }
    Ok(v)
}

/// Un nombre como lo escribe el nativo: espacios y lo no imprimible, `_`.
fn nombre(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_graphic() { c } else { '_' })
        .collect()
}

/// Los botones de la shell desde `g_PadBits1` (lógica positiva, `include/pad.h`).
fn pulsados(m: u16) -> [bool; 7] {
    botones(|b| {
        let bit = match b {
            Boton::Arriba => 0x1000,
            Boton::Abajo => 0x4000,
            Boton::Izquierda => 0x8000,
            Boton::Derecha => 0x2000,
            Boton::Cruz => 0x0040,
            Boton::Triangulo => 0x0010,
            Boton::Start => 0x0800,
        };
        m & bit != 0
    })
}

fn estado(s: &Shell, paso: u32, hecho: bool) -> EstadoShell {
    let p = &s.menus.pantallas[s.actual];
    let e = p.elementos.get(p.cursor);
    EstadoShell {
        paso,
        menu: nombre(&p.nombre),
        cursor: e.map_or("-".into(), |e| nombre(&e.nombre)),
        opcion: e.and_then(|e| (!e.opciones.is_empty()).then_some(e.opcion as u32)),
        mision: s.lanzado.mision as u32,
        nivel: s.lanzado.nivel as u32,
        hecho,
        mando: 0,
    }
}

/// La shell del port con los botones del nativo, fotograma a fotograma, hasta que lanza una partida o se
/// acaba el volcado.
pub fn port<R: std::io::Read + std::io::Seek>(
    disco: &mut disc::Disc<R>,
    nativo: &[EstadoShell],
) -> Result<Vec<EstadoShell>, String> {
    let menus = game::shell::cargar(disco, 1)?;
    let mut s = Shell::new(menus, 1);
    let mut v = vec![estado(&s, nativo[0].paso, false)];
    for (n, sig) in nativo.iter().zip(nativo.iter().skip(1)) {
        s.voz_suena = false;
        s.paso(pulsados(n.mando));
        let mut hecho = false;
        // Lo pedido puede encadenar otra petición (un vídeo que acaba en otro vídeo): se atiende hasta que no
        // quede nada.
        let mut salidas = std::mem::take(&mut s.salidas);
        for _ in 0..16 {
            let mut mas = false;
            for o in salidas {
                match o {
                    Salida::Video { .. } => {
                        s.video_acabado(false);
                        mas = true;
                    }
                    Salida::Cargar => {
                        s.cargado(None);
                        mas = true;
                    }
                    Salida::Guardar => {
                        s.guardado(false);
                        mas = true;
                    }
                    Salida::Jugar(_) => hecho = true,
                    _ => {}
                }
            }
            if !mas {
                break;
            }
            salidas = std::mem::take(&mut s.salidas);
        }
        v.push(estado(&s, sig.paso, hecho));
        if hecho {
            break;
        }
    }
    Ok(v)
}

/// Lo distinto: el primer fotograma y campo que no coinciden y la secuencia de pantallas de cada lado.
pub struct InformeShell {
    pub primera: Option<String>,
    /// Fotogramas con algún campo distinto.
    pub distintos: usize,
    pub fotogramas: usize,
    pub pantallas_nativo: Vec<String>,
    pub pantallas_port: Vec<String>,
}

impl InformeShell {
    /// El texto que se guarda en el `.estado` de `replay oraculo`.
    pub fn texto(&self) -> String {
        let mut t = format!(
            "fotogramas comparados: {}, distintos: {}\n",
            self.fotogramas, self.distintos
        );
        t.push_str(&format!(
            "primera diferencia: {}\n",
            self.primera.as_deref().unwrap_or("ninguna")
        ));
        t.push_str(&format!(
            "pantallas nativo: {}\n",
            self.pantallas_nativo.join(" ")
        ));
        t.push_str(&format!(
            "pantallas port: {}\n",
            self.pantallas_port.join(" ")
        ));
        t
    }
}

fn pantallas(v: &[EstadoShell]) -> Vec<String> {
    let mut r: Vec<String> = Vec::new();
    for e in v {
        if r.last() != Some(&e.menu) {
            r.push(e.menu.clone());
        }
    }
    r
}

/// El nombre del port, cifrado si el del nativo lo está.
fn como(nativo: &str, port: &str) -> String {
    if nativo.starts_with('#') && !port.starts_with('#') {
        cifrado(port)
    } else {
        port.to_string()
    }
}

fn diferencia(n: &EstadoShell, p: &EstadoShell) -> Option<String> {
    let campos: [(&str, String, String); 6] = [
        ("menu", n.menu.clone(), como(&n.menu, &p.menu)),
        ("cursor", n.cursor.clone(), como(&n.cursor, &p.cursor)),
        (
            "opcion",
            format!("{:?}", n.opcion),
            format!("{:?}", p.opcion),
        ),
        ("hecho", n.hecho.to_string(), p.hecho.to_string()),
        ("mision", n.mision.to_string(), p.mision.to_string()),
        ("nivel", n.nivel.to_string(), p.nivel.to_string()),
    ];
    campos
        .into_iter()
        .find(|(_, a, b)| a != b)
        .map(|(k, a, b)| format!("fotograma {} campo {k}: nativo {a}, port {b}", n.paso))
}

/// Compara fotograma a fotograma (el port tiene como mucho tantos como el nativo): la primera diferencia
/// y cuántos fotogramas difieren.
pub fn comparar(nativo: &[EstadoShell], port: &[EstadoShell]) -> InformeShell {
    let difs: Vec<String> = nativo
        .iter()
        .zip(port)
        .filter_map(|(n, p)| diferencia(n, p))
        .collect();
    let mut primera = difs.first().cloned();
    let fotogramas = nativo.len().min(port.len());
    if primera.is_none() && port.len() < nativo.len() {
        let n = &nativo[port.len()];
        primera = Some(format!(
            "fotograma {}: el port lanzó la partida y el nativo sigue en {}",
            n.paso, n.menu
        ));
    }
    InformeShell {
        primera,
        distintos: difs.len(),
        fotogramas,
        pantallas_nativo: pantallas(nativo),
        pantallas_port: pantallas(port)
            .iter()
            .map(|m| como(nativo.first().map_or("", |n| n.menu.as_str()), m))
            .collect(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const VOLCADO: &str = "\
paso=00000000 semilla=00000000 menu=- cursor=- opcion=- hecho=00000000
paso=00000001 semilla=0 menu=m_a cursor=00000000:m_a_uno opcion=FFFFFFFF lanzar=0 mision=00000000 nivel=00000000 dificultad=0 hecho=00000000 opciones=0 mando=00000000
paso=00000002 semilla=0 menu=m_b cursor=00000001:m_b dos opcion=00000002 lanzar=1 mision=00000003 nivel=00000001 dificultad=0 hecho=00000001 opciones=0 mando=00000840
fin shell_entry volvió vsync=9 paso=00000002 menu=m_b
";

    #[test]
    fn lee_el_volcado_sin_la_linea_previa_ni_el_fin() {
        let v = leer_nativo(VOLCADO).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].cursor, "m_b");
        assert_eq!(v[1].opcion, Some(2));
        assert_eq!(
            (v[1].mision, v[1].nivel, v[1].hecho, v[1].mando),
            (3, 1, true, 0x840)
        );
        assert_eq!(v[0].opcion, None);
    }

    #[test]
    fn filtrar_cifra_los_nombres_y_se_vuelve_a_leer() {
        let f = filtrar(VOLCADO).unwrap();
        assert!(!f.contains("m_a"));
        let v = leer_nativo(&f).unwrap();
        assert_eq!(v[0].menu, cifrado("m_a"));
        assert_eq!(v[1].mando, 0x840);
        // Lo cifrado se compara con el nombre del port cifrado.
        let mut p = leer_nativo(VOLCADO).unwrap();
        assert!(comparar(&v, &p).primera.is_none());
        p[1].opcion = Some(1);
        let inf = comparar(&v, &p);
        assert_eq!(inf.distintos, 1);
        assert!(inf.primera.unwrap().contains("campo opcion"));
    }

    #[test]
    fn el_port_que_lanza_antes_es_una_diferencia() {
        let v = leer_nativo(VOLCADO).unwrap();
        let inf = comparar(&v, &v[..1]);
        assert!(inf.primera.unwrap().contains("el port lanzó"));
    }

    #[test]
    fn botones_del_mando() {
        let b = pulsados(0x0840);
        assert_eq!(b, [false, false, false, false, true, false, true]);
    }
}
