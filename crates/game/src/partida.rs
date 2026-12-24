//! La partida: el mundo de la simulación creado desde un nivel y un [`Arranque`].

use assets::bsd::{ClassExt, SceneDef};
use sim::colores::{ColorAnimado, ColoresAnimados, PLAZAS};
use sim::entidad::{Anim, Animacion, Entidad};
use sim::escenario::Escenario;
use sim::fijo::{Angulo, Fx, Vec3Fx};
use sim::rand::Rand;
use sim::{Arranque, Inicio, Mundo};

use crate::nivel::{self, EYE_HEIGHT, Nivel};

/// Crea el mundo del nivel `nivel` con el arranque `a`:
///
/// - un jugador por cada uno de `a.jugadores`, en su punto de inicio (el del jugador 0 si el suyo no
///   existe, y el centro del nivel si tampoco); el 0, en `a.vista` si la hay, y entonces en modo
///   vuelo, para que la cámara se quede donde se ha puesto;
/// - el mensaje 0 a las entidades con guion, que crean los soldados, los objetos y los recogibles;
/// - sin guiones, todos ellos al empezar, y una entidad por cada objeto con esqueleto, sin programa y
///   con alguna animación con fotogramas, que repite la primera (o `a.animacion` si la tiene);
/// - los colores animados de la escena.
pub fn crear(nivel: &Nivel, a: &Arranque) -> Mundo {
    let esc = crate::escenario::escenario(nivel);
    crear_con(nivel, &esc, a)
}

/// [`crear`] con el escenario ya hecho.
pub fn crear_con(nivel: &Nivel, esc: &Escenario, a: &Arranque) -> Mundo {
    crear_seguido(nivel, esc, a, Rand::new(a.semilla), None)
}

/// [`crear_con`] con el generador `rand` en el estado en que lo dejó el mundo anterior: el original
/// siembra una sola vez (`srand` en `Shell_Init`) y el estado sigue corriendo entre vidas y niveles.
/// Con `vida`, el mundo que se acaba en una vida nueva (`InitNewLife`): los jugadores siguen siendo
/// los mismos objetos, con las banderas de su guion (`obj->scriptBytes`).
fn crear_seguido(
    nivel: &Nivel,
    esc: &Escenario,
    a: &Arranque,
    rand: Rand,
    vida: Option<&Mundo>,
) -> Mundo {
    let mut m = Mundo::new(a.semilla);
    m.rand = rand;
    m.configurar_partida(esc, &a.partida);
    for j in 0..usize::from(a.jugadores.max(1)) {
        let mut inicio = inicio(nivel, j);
        if let (0, Some([x, y, z, g, c])) = (j, a.vista) {
            inicio = Inicio {
                pos: Vec3Fx::new(Fx::ent(x), Fx::ent(y - i32::from(EYE_HEIGHT)), Fx::ent(z)),
                guinada: Angulo::de_unidades(g).envuelto(0),
                cabeceo: Angulo::de_unidades(c),
            };
        }
        let i = m.add_jugador(inicio);
        // Los trucos de `g_GameOpts.cheatsOn` (shell_main.c:906); en la partida (LEVEL2P) solo valen los suyos:
        // los demás son de `src/level` o allí potenciadores.
        m.jugadores[i].trucos = if esc.partida.activa {
            a.partida.trucos & sim::grabacion::truco::DE_PARTIDA
        } else {
            a.partida.trucos
        };
        // `Player_NewLife` (main_loop.c:312-318), solo en LEVEL: con el código de medalla, la salud guardada del nivel.
        if let (false, Some(v)) = (esc.partida.activa, a.partida.salud) {
            m.jugadores[i].salud_vida = Some(v);
            m.jugadores[i].vida = v;
        }
        if j == 0 && a.vista.is_some() {
            m.jugadores[i].vuelo = true;
        }
    }
    // Las opciones de control de cada jugador (`Player_Init` → `PlayerApplyOptions`), ya con todos los
    // jugadores (la mira de la partida a dos).
    for (i, j) in m.jugadores.iter_mut().enumerate() {
        j.aplicar_opciones(a.partida.mando(i));
    }
    // Con guiones, los soldados, perros y recogibles los crean ellos (`Scene_InitEntityScripts` y
    // `Func_Spawn`); sin guiones, todos al empezar.
    let guiones = !esc.guion.guiones.is_empty();
    if !guiones {
        for k in 0..esc.soldados.len() {
            m.add_enemigo(esc, k as u16);
        }
        for k in 0..esc.objetos.len() {
            m.add_objeto(esc, k as u16);
        }
    }
    // El visor sin guiones: una entidad por cada objeto con esqueleto sin programa, que repite una
    // animación (M, `--animacion`). Con guiones, los objetos los crean ellos y corren su programa.
    let animados = if guiones { Vec::new() } else { nivel.objetos() };
    for o in animados {
        if o.blanco.is_some() && esc.actor(o.def).is_some() {
            continue;
        }
        // Los objetos del escenario con programa ya los ha creado `add_objeto`, y corren el suyo.
        if o.del_escenario
            && esc
                .objetos
                .iter()
                .any(|d| usize::from(d.entidad) == o.entidad && d.programas.is_some())
        {
            continue;
        }
        let Some(def) = nivel.bsd.obj_def(o.def) else {
            continue;
        };
        if !nivel::tiene_esqueleto(def) {
            continue;
        }
        let n = def.anim.as_ref().map_or(0, Vec::len);
        let animaciones: Vec<Animacion> = (0..n)
            .filter_map(|i| {
                let f = nivel::fotogramas(&nivel.bsd, def, i);
                (f > 0).then(|| Animacion {
                    numero: i as u16,
                    fotogramas: u16::try_from(f).unwrap_or(u16::MAX),
                })
            })
            .collect();
        if animaciones.is_empty() {
            continue;
        }
        let mut anim = Anim {
            animaciones,
            actual: 0,
            fotograma: 0,
        };
        if let Some(n) = a.animacion {
            anim.poner(n);
        }
        m.entidades.crear(Entidad {
            pos: Vec3Fx::de_unidades(o.pos),
            rot: o.rot.map(|r| Angulo::de_unidades(i32::from(r))),
            modelo: Some(o.def),
            anim: Some(anim),
            blanco: o.blanco,
        });
    }
    // Los recogibles de la escena (`Pickup_CreateForEntity`).
    if let (false, Some(ents)) = (guiones, &nivel.bsd.entities) {
        for e in &ents.list {
            let d = &e.def;
            let Some(s) = &d.script else {
                continue;
            };
            let ClassExt::Pickup { amount, kind, .. } = &s.class else {
                continue;
            };
            let Some(c) = esc.clase_recogible(*kind) else {
                continue;
            };
            // En la partida, los del juego de armas (`Pickup_CreateForEntity`), colocados en su
            // entidad (`SpawnEntityPickup`: `Obj_PlaceAtEntity`, con su posición y sus ángulos).
            if esc.partida.activa {
                if crate::escenario::del_juego_de_armas(nivel, s) {
                    m.poner_recogible_entidad(
                        esc,
                        c,
                        [d.pos[0], d.pos[1], d.pos[2]],
                        [d.rot[0], d.rot[1], d.rot[2]].map(|r| Angulo::de_unidades(i32::from(r))),
                        crate::escenario::reaparece(s),
                    );
                }
                continue;
            }
            m.poner_recogible(
                esc,
                c,
                Vec3Fx::de_unidades([d.pos[0], d.pos[1], d.pos[2]]),
                [d.rot[0], d.rot[1], d.rot[2]].map(|r| Angulo::de_unidades(i32::from(r))),
                *amount,
            );
        }
    }
    m.colores = colores(&nivel.bsd.scene);
    if guiones {
        if let Some(antes) = vida {
            m.paso = antes.paso;
            for (j, k) in m.jugadores.iter().zip(&antes.jugadores) {
                if let Some(&(_, b)) = antes
                    .guiones
                    .banderas_obj
                    .iter()
                    .find(|(h, _)| *h == k.entidad)
                {
                    m.guiones.banderas_obj.push((j.entidad, b));
                }
            }
        }
        m.arrancar_guiones(esc, vida.is_none());
    }
    m.sonar_entrada(esc);
    // `InitMoon` → `Stars_Init`, después de los guiones y del sonido de entrada, en todos los niveles:
    // gasta 511 números del `rand` de la partida.
    m.estrellas = sim::cielo::estrellas(nivel.bsd.scene.stars, &mut m.rand);
    m
}

/// Cuántos jugadores pueden tener su propio inicio en el escenario; el resto aparece en el del 0.
pub const JUGADORES_MAX: usize = 8;

/// Dónde empieza el jugador `j`: en su punto de inicio, en el del jugador 0 si el suyo no existe, y en
/// el centro del nivel si tampoco.
pub fn inicio(nivel: &Nivel, j: usize) -> Inicio {
    let (pos, rot) = nivel
        .inicio(j)
        .or_else(|| nivel.inicio(0))
        .unwrap_or((nivel.centro(), [0; 3]));
    // `Player_PlaceAtStart`: el cabeceo es el giro en x de la entidad (`ctl->pitch = obj->rot.x`).
    Inicio {
        pos: Vec3Fx::de_unidades(pos),
        guinada: Angulo::de_unidades(i32::from(rot[1])),
        cabeceo: Angulo::de_unidades(i32::from(rot[0])),
    }
}

/// Los colores animados de `SceneDef`: las listas y el estado inicial que trae el archivo (índice,
/// color y contador de cada `AnimColor`, en +0xDC + 0x14 · i).
fn colores(scene: &SceneDef) -> Option<ColoresAnimados> {
    if scene.anim_colors == 0 {
        return None;
    }
    let word = |at: usize| {
        scene
            .raw
            .get(at..at + 4)
            .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let n = (scene.anim_colors.max(0) as usize).min(PLAZAS);
    let lista = (0..PLAZAS)
        .map(|i| {
            let at = 0xDC + 0x14 * i;
            ColorAnimado {
                colores: if i < n {
                    scene.anim_color_tab.get(i).cloned().unwrap_or_default()
                } else {
                    Vec::new()
                },
                indice: word(at + 8),
                color: word(at + 0xC),
                contador: word(at + 0x10) as i32,
            }
        })
        .collect();
    Some(ColoresAnimados { lista })
}

/// El mundo de `nivel` tras ganar el anterior, `antes` (del nivel `id_antes`, con el escenario
/// `esc_antes`): una partida nueva con el arranque `a` y tantos jugadores como había, que sigue
/// contando los pasos (las huellas de la red van por paso) y con el azar donde lo dejó.
pub fn pasar(
    nivel: &Nivel,
    a: &Arranque,
    antes: &Mundo,
    id_antes: &str,
    esc_antes: &Escenario,
) -> Mundo {
    // `Progress_SaveWeapons`: dentro de la misión, cada arma empieza con la munición que le quedaba;
    // en el primer nivel de una misión, sin nada (la de partida nueva).
    let misma_mision = id_antes.split('_').next() == nivel.id.split('_').next();
    let dotaciones: Vec<Vec<i16>> = antes
        .jugadores
        .iter()
        .map(|j| {
            if misma_mision {
                j.armas.dotacion(&esc_antes.armas)
            } else {
                Vec::new()
            }
        })
        .collect();
    let a = Arranque {
        nivel: nivel.id.clone(),
        jugadores: u8::try_from(antes.jugadores.len()).unwrap_or(u8::MAX),
        vista: None,
        ..a.clone()
    };
    let esc = crate::escenario::escenario(nivel);
    let mut m = crear_seguido(nivel, &esc, &a, antes.rand.clone(), None);
    for (j, d) in m.jugadores.iter_mut().zip(dotaciones) {
        j.dotacion = d;
    }
    m.paso = antes.paso;
    m
}

/// Lo que vale el fundido de la muerte del único jugador (que empieza al acabar la cámara de la
/// muerte, `Player_UpdateDead`) cuando llega la vida nueva: cuando el fundido se borra. Sin cámara de
/// la muerte, [`sim::jugador::NEGRO_SIN_CAMARA`] más ([`sim::jugador::Jugador::fin_fundido`]).
pub const PASOS_MUERTE: u16 = sim::jugador::PASOS_MUERTE;

/// Si toca vida nueva (`LVL_RESPAWN`): con un solo jugador, cuando se borra el fundido de su muerte.
/// Con varios, cada uno reaparece por su cuenta (lo hace la simulación).
pub fn toca_vida_nueva(m: &Mundo) -> bool {
    matches!(m.jugadores.as_slice(), [j] if j.fundido >= j.fin_fundido())
}

/// La vida nueva (`InitNewLife`): el nivel vuelve a empezar sin recargarlo, con la munición con la que
/// se entró en él, la salud llena, el paso que seguía y el azar donde lo dejó.
pub fn vida_nueva(nivel: &Nivel, esc: &Escenario, a: &Arranque, antes: &Mundo) -> Mundo {
    let a = Arranque {
        nivel: nivel.id.clone(),
        jugadores: u8::try_from(antes.jugadores.len()).unwrap_or(u8::MAX),
        vista: None,
        ..a.clone()
    };
    let mut m = crear_seguido(nivel, esc, &a, antes.rand.clone(), Some(antes));
    for (j, k) in m.jugadores.iter_mut().zip(&antes.jugadores) {
        j.dotacion.clone_from(&k.dotacion);
        // Ni `Player_Die` ni la vida nueva tocan lo que giraba el cuerpo (`spin`), y `Player_PlaceAtStart` lo deja como
        // su desfase (level/spawn.c:426-427).
        j.giro.spin = k.giro.spin;
        j.giro.colocar(j.giro.rot);
        // El objeto cámara sobrevive a `InitNewLife` (`Camera_Create` va solo con el nivel; la vida nueva hace
        // `Camera_Init`): su animación sigue donde la dejó la cámara de la muerte, sin volver a crearse (ni gastar el
        // azar de su primer paso), y su giro y su pose, los últimos.
        j.rot_camara = k.camara.as_ref().map_or(k.rot_camara, |c| c.rot);
        j.pose_camara = k.camara.as_ref().map_or(k.pose_camara, |c| c.posada);
        j.camara_lista = k
            .camara
            .as_ref()
            .map(|c| Box::new(c.anim.clone()))
            .or_else(|| k.camara_lista.clone());
    }
    m.paso = antes.paso;
    // El objeto escena sobrevive a `InitNewLife`: los colores animados siguen su fase…
    m.colores.clone_from(&antes.colores);
    // La distancia de la niebla que haya puesto un guion (`g_pScene->fogDist`)…
    m.guiones.niebla = antes.guiones.niebla;
    // Y la variable de los puntos de la escena que haya cambiado la orden 53
    // (`AnimCmd_SetScenePoint`: `scene->points[i].scriptVar`). Quien los ocupaba (`hUser`) era un
    // soldado o un perro, que la vida nueva borra: su handle queda viejo y el punto, libre. Si
    // ninguna variable ha cambiado, la lista queda vacía, como en un mundo nuevo.
    let puntos: Vec<_> = antes
        .puntos
        .iter()
        .map(|p| sim::enemigo::PuntoVivo {
            var: p.var,
            usuario: 0,
        })
        .collect();
    if puntos.iter().zip(&esc.puntos).any(|(p, f)| p.var != f.var) {
        m.puntos = puntos;
    }
    // `Decals_Reset` borra las marcas pero no `g_LastDecalPos`.
    m.marcas.ultima = antes.marcas.ultima;
    m
}

/// Lo que pasa entre dos pasos fuera de la simulación, igual en el visor, en la red y al reproducir:
/// con el nivel ganado, el siguiente de la campaña (que se carga del disco); con el único jugador
/// muerto, la vida nueva. Devuelve el nivel nuevo, si se ha pasado.
pub fn seguir<R: std::io::Read + std::io::Seek>(
    disco: &mut disc::Disc<R>,
    a: &Arranque,
    nivel: &mut Nivel,
    esc: &mut Escenario,
    mundo: &mut Mundo,
) -> Result<Option<String>, String> {
    if mundo.guiones.ganado
        && let Some(id) = crate::campana::siguiente(&nivel.id)
    {
        let otro = nivel::cargar(disco, &id)?;
        let otro_esc = crate::escenario::escenario(&otro);
        *mundo = pasar(&otro, a, mundo, &nivel.id, esc);
        *nivel = otro;
        *esc = otro_esc;
        return Ok(Some(id));
    }
    if toca_vida_nueva(mundo) {
        *mundo = vida_nueva(nivel, esc, a, mundo);
    }
    Ok(None)
}

/// Reproduce la grabación `g` desde su arranque, con [`seguir`] tras cada paso, y devuelve su traza.
pub fn reproducir<R: std::io::Read + std::io::Seek>(
    disco: &mut disc::Disc<R>,
    g: &sim::Grabacion,
) -> Result<sim::Traza, String> {
    let o = &g.arranque.partida;
    let mut nivel = nivel::cargar_con(disco, &g.arranque.nivel, o)?;
    let mut mundo = crear(&nivel, &g.arranque);
    let mut esc = crate::escenario::escenario(&nivel);
    let mut t = sim::Traza::default();
    t.anotar(&mundo);
    for c in &g.comandos {
        mundo.paso(&esc, c);
        t.anotar(&mundo);
        seguir(disco, &g.arranque, &mut nivel, &mut esc, &mut mundo)?;
    }
    Ok(t)
}

/// El resultado de un nivel para la shell (`g_LevelResult`, `UpdateLevelStats`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoNivel {
    /// Munición de cada arma de `g_Weapons` al acabar (−1, sin el arma) y sus bajas.
    pub municion: Vec<i16>,
    pub bajas_arma: Vec<u32>,
    /// Objetivos cumplidos y totales.
    pub cumplidos: usize,
    pub objetivos: usize,
    /// Los objetivos principales cumplidos (`g_bPrimaryObjectivesComplete`): por el guion o porque
    /// están todos.
    pub completo: bool,
    /// Salud del jugador 0, 16.16.
    pub salud: i32,
    pub estadisticas: sim::estadisticas::Estadisticas,
}

/// El resultado del nivel de `m` (del jugador 0, como el original).
pub fn resultado(m: &Mundo, esc: &Escenario) -> ResultadoNivel {
    let j = m.jugadores.first();
    let objetivos = m.guiones.objetivos.len();
    let cumplidos = m.guiones.objetivos.iter().filter(|o| o.hecho).count();
    ResultadoNivel {
        municion: j.map_or_else(
            || vec![-1; sim::armas::ARMAS_DEL_JUEGO],
            |j| j.armas.dotacion(&esc.armas),
        ),
        bajas_arma: m.estadisticas.bajas_arma.to_vec(),
        cumplidos,
        objetivos,
        completo: m.guiones.primarios != 0 || cumplidos == objetivos,
        salud: j.map_or(0, |j| j.vida),
        estadisticas: m.estadisticas.clone(),
    }
}
