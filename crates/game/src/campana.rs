//! La campaña: las misiones de un jugador y sus niveles, en el orden en que se juegan.
//!
//! La tabla es la de `MisTbl_Init` (SHELL 0x80060C7C): 8 misiones con el índice de su registro de
//! progreso (`slot`, la misión de LEVEL menos 1) y su número de niveles. La campaña se salta la de
//! índice 6 (`Progress_NextLevel`, `Game_SetLaunch`: MSN8 no está en el disco) y en la última, MSN9, el
//! tercer nivel es el `LVL4` (`Game_SetLaunch`: con `level == 2` arranca el 3). Quedan 7 misiones y 24
//! niveles.

/// Una misión de la campaña.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mision {
    /// Su número en el disco (`DATA\MSN<n>`): `slot + 1`.
    pub numero: u8,
    /// Sus niveles en el disco (`LVL<n>`), en orden.
    pub niveles: &'static [u8],
}

/// Las misiones de la campaña, en orden (`g_Missions` sin el índice 6).
pub const MISIONES: [Mision; 7] = [
    Mision {
        numero: 1,
        niveles: &[1, 2, 3],
    },
    Mision {
        numero: 2,
        niveles: &[1, 2, 3, 4],
    },
    Mision {
        numero: 3,
        niveles: &[1, 2, 3, 4],
    },
    Mision {
        numero: 4,
        niveles: &[1, 2, 3],
    },
    Mision {
        numero: 5,
        niveles: &[1, 2, 3, 4],
    },
    Mision {
        numero: 7,
        niveles: &[1, 2, 3],
    },
    Mision {
        numero: 9,
        niveles: &[1, 2, 4],
    },
];

/// Los 24 niveles de la campaña (`1_1`…`9_4`), en el orden en que se juegan.
pub fn niveles() -> Vec<String> {
    MISIONES
        .iter()
        .flat_map(|m| m.niveles.iter().map(move |l| format!("{}_{l}", m.numero)))
        .collect()
}

/// Dónde está `id` en la campaña: índice de la misión en [`MISIONES`] y del nivel en ella.
pub fn posicion(id: &str) -> Option<(usize, usize)> {
    let (m, l) = id.split_once('_')?;
    let (m, l): (u8, u8) = (m.parse().ok()?, l.parse().ok()?);
    let im = MISIONES.iter().position(|x| x.numero == m)?;
    let il = MISIONES[im].niveles.iter().position(|&x| x == l)?;
    Some((im, il))
}

/// El nivel que sigue a `id` en la campaña, también si es el primero de la misión siguiente
/// (`Progress_NextLevel`); `None` tras el último o si `id` no es de la campaña.
pub fn siguiente(id: &str) -> Option<String> {
    let (im, il) = posicion(id)?;
    let m = &MISIONES[im];
    if let Some(l) = m.niveles.get(il + 1) {
        return Some(format!("{}_{l}", m.numero));
    }
    let m = MISIONES.get(im + 1)?;
    Some(format!("{}_{}", m.numero, m.niveles[0]))
}

/// Si `id` es el último nivel de su misión (tras él, el original vuelve a la shell con el vídeo de fin
/// de misión).
pub fn ultimo_de_su_mision(id: &str) -> bool {
    posicion(id).is_some_and(|(im, il)| il + 1 == MISIONES[im].niveles.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn veinticuatro_niveles_sin_la_mision_8() {
        let n = niveles();
        assert_eq!(n.len(), 24);
        assert_eq!(n.first().map(String::as_str), Some("1_1"));
        assert_eq!(n.last().map(String::as_str), Some("9_4"));
        assert!(
            !n.iter()
                .any(|x| x.starts_with("6_") || x.starts_with("8_") || x == "9_3")
        );
    }

    #[test]
    fn siguiente_cruza_las_misiones() {
        assert_eq!(siguiente("1_2").as_deref(), Some("1_3"));
        assert_eq!(siguiente("1_3").as_deref(), Some("2_1"));
        assert_eq!(siguiente("5_4").as_deref(), Some("7_1"));
        assert_eq!(siguiente("9_2").as_deref(), Some("9_4"));
        assert_eq!(siguiente("9_4"), None);
        assert_eq!(siguiente("12_1"), None);
        let n = niveles();
        for w in n.windows(2) {
            assert_eq!(siguiente(&w[0]).as_ref(), Some(&w[1]));
        }
    }

    #[test]
    fn ultimos_de_cada_mision() {
        let u: Vec<String> = niveles()
            .into_iter()
            .filter(|x| ultimo_de_su_mision(x))
            .collect();
        assert_eq!(u, ["1_3", "2_4", "3_4", "4_3", "5_4", "7_3", "9_4"]);
    }
}
