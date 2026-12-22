//! El archivo de entrada: una línea por paso de lógica (el juego lee los mandos una vez por fotograma, en `PadUpdate`)
//! con los botones del mando 1 en hexadecimal, en el formato de `g_PadButtons` del juego (`(byte 2 << 8) | byte 3` del
//! búfer de libpad, a lógica positiva: 0x1000 arriba, 0x4000 abajo, 0x8000 izquierda, 0x2000 derecha, 0x0800
//! START...), y opcionalmente los cuatro bytes de los ejes tal como van en el búfer (bytes 4 a 7, 0x80 en el centro):
//! con ejes el mando es analógico (0x73) en ese paso; sin ellos, digital (0x41). Detrás de una `|`, lo mismo para el
//! mando 2 (sin `|` en ningún paso, el mando 2 está desconectado; con `| -`, lo está en ese paso). `#` empieza un
//! comentario; `N*LÍNEA` repite la línea N pasos. Sin archivo, o pasado su final, no se pulsa nada.
//!
//! Por defecto la línea N es la del paso de lógica N (`g_TickCount`). Con una línea `@fotogramas` (o la opción
//! `--fotogramas`) la línea N es la del fotograma N, contado como VSync/2 desde que arranca el programa: así se maneja
//! lo que no avanza `g_TickCount` (la pausa, el fin de nivel y la shell).

/// Lo que da un mando en un paso.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mando {
    pub botones: u16,
    pub ejes: Option<[u8; 4]>,
}

/// Lo que dan los mandos en un paso: el 1 y, si está conectado, el 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Paso {
    pub botones: u16,
    pub ejes: Option<[u8; 4]>,
    pub mando2: Option<Mando>,
    /// El mando 2, desenchufado en este paso (`| -`).
    pub sin_mando2: bool,
}

/// El archivo leído.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entrada {
    pub pasos: Vec<Paso>,
    /// Indexada por fotograma (VSync/2) en vez de por `g_TickCount`.
    pub fotogramas: bool,
    /// Algún paso trae el mando 2.
    pub dos_mandos: bool,
}

fn mando(m: &str, error: &dyn Fn(String) -> String) -> Result<Mando, String> {
    let hex = |t: &str| u32::from_str_radix(t.trim_start_matches("0x"), 16);
    let partes: Vec<&str> = m.split_whitespace().collect();
    if partes.is_empty() {
        return Err(error("faltan los botones".into()));
    }
    let botones = hex(partes[0]).map_err(|e| error(e.to_string()))?;
    let ejes = match partes.len() {
        1 => None,
        5 => {
            let mut e = [0u8; 4];
            for (k, t) in partes[1..].iter().enumerate() {
                e[k] = hex(t).map_err(|x| error(x.to_string()))?.min(0xFF) as u8;
            }
            Some(e)
        }
        _ => return Err(error("botones y, si acaso, cuatro ejes".into())),
    };
    Ok(Mando {
        botones: botones as u16,
        ejes,
    })
}

/// Lee el texto del archivo de entrada.
pub fn leer(texto: &str) -> Result<Entrada, String> {
    let mut e = Entrada::default();
    for (n, l) in texto.lines().enumerate() {
        let l = l.split('#').next().unwrap().trim();
        if l.is_empty() {
            continue;
        }
        if l == "@fotogramas" {
            e.fotogramas = true;
            continue;
        }
        let error = |x: String| format!("línea {}: {x}", n + 1);
        let (veces, m) = match l.split_once('*') {
            Some((a, b)) => (
                a.trim()
                    .parse::<usize>()
                    .map_err(|x| error(x.to_string()))?,
                b.trim(),
            ),
            None => (1, l),
        };
        let (m1, m2) = match m.split_once('|') {
            Some((a, b)) => (a, Some(b)),
            None => (m, None),
        };
        let m1 = mando(m1, &error)?;
        let sin_mando2 = m2.is_some_and(|t| t.trim() == "-");
        let m2 = m2
            .filter(|_| !sin_mando2)
            .map(|t| mando(t, &error))
            .transpose()?;
        e.dos_mandos |= m2.is_some();
        let paso = Paso {
            botones: m1.botones,
            ejes: m1.ejes,
            mando2: m2,
            sin_mando2,
        };
        e.pasos.extend(std::iter::repeat_n(paso, veces));
    }
    Ok(e)
}

#[cfg(test)]
mod pruebas {
    #[test]
    fn entrada() {
        let e = super::leer(
            "# nada
2*0x1000
0800 80 80 00 FF
",
        )
        .unwrap();
        let b = |botones, ejes| super::Paso {
            botones,
            ejes,
            mando2: None,
            sin_mando2: false,
        };
        assert_eq!(
            e.pasos,
            vec![
                b(0x1000, None),
                b(0x1000, None),
                b(0x0800, Some([0x80, 0x80, 0x00, 0xFF]))
            ]
        );
        assert!(!e.fotogramas && !e.dos_mandos);
        assert!(super::leer("zz").is_err());
        assert!(super::leer("1 2").is_err());
        assert!(super::leer("1 | 2 3").is_err());
    }

    /// `| -`: el mando 2, sin enchufar en ese paso.
    #[test]
    fn el_mando_2_desenchufado() {
        let e = super::leer("2*0040 | -\n0000 | 2000\n").unwrap();
        assert!(e.dos_mandos);
        let v: Vec<_> = e.pasos.iter().map(|p| p.sin_mando2).collect();
        assert_eq!(v, [true, true, false]);
    }

    #[test]
    fn dos_mandos_y_fotogramas() {
        let e = super::leer(
            "@fotogramas
3*0 | 4000 80 80 80 00
0800
",
        )
        .unwrap();
        assert!(e.fotogramas && e.dos_mandos);
        assert_eq!(e.pasos.len(), 4);
        assert_eq!(
            e.pasos[0].mando2,
            Some(super::Mando {
                botones: 0x4000,
                ejes: Some([0x80, 0x80, 0x80, 0])
            })
        );
        assert_eq!(e.pasos[3].mando2, None);
    }
}
