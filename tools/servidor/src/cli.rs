//! La línea de órdenes y el bucle del servidor: un hilo acepta conexiones, otro por cliente las lee y
//! escribe, y el principal da los pasos de la partida a su ritmo.

use std::collections::BTreeMap;
use std::io;
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant};

use net::{Config, Id, Salida, Servidor, Suceso};
use sim::Arranque;
use tungstenite::{Message, WebSocket};

const USO: &str = "uso: servidor [--puerto 7777] [--nivel 1_1] [--semilla 1] [--jugadores 4] \
                   [--grabar partida.opgrab] [--exit-after segundos] [--municion]";

/// Un paso de lógica: dos VSync NTSC, 1001/30000 s (como `platform::time::TICK`, sin depender de la
/// ventana).
const PASO: Duration = Duration::from_nanos(33_366_667);
/// Pasos que se recuperan como mucho de golpe si el servidor se ha retrasado.
const RECUPERAR: u32 = 4;
/// Lo que duerme el hilo de un cliente cuando no hay nada que leer ni enviar.
const ESPERA: Duration = Duration::from_millis(1);

/// Del hilo de un cliente al principal.
enum Evento {
    Abierta(Id, Sender<Envio>),
    Mensaje(Id, Vec<u8>),
    Cerrada(Id),
}

/// Del principal al hilo de un cliente.
enum Envio {
    Mensaje(Vec<u8>),
    Cerrar,
}

struct Opciones {
    puerto: u16,
    config: Config,
    grabar: Option<String>,
    salir: Option<Duration>,
}

fn opciones() -> Result<Opciones, String> {
    let mut o = Opciones {
        puerto: 7777,
        config: Config {
            arranque: Arranque {
                nivel: "1_1".into(),
                semilla: 1,
                jugadores: 1,
                ..Default::default()
            },
            jugadores_max: 4,
        },
        grabar: None,
        salir: None,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut valor = || {
            it.next()
                .ok_or_else(|| format!("falta el valor de {a}\n{USO}"))
        };
        let num = |v: &str| v.parse::<u64>().map_err(|e| format!("{a} {v}: {e}"));
        match a.as_str() {
            "--puerto" => o.puerto = num(valor()?)? as u16,
            "--nivel" => o.config.arranque.nivel = valor()?.clone(),
            "--semilla" => o.config.arranque.semilla = num(valor()?)? as u32,
            "--jugadores" => o.config.jugadores_max = (num(valor()?)? as usize).clamp(1, 255),
            "--grabar" => o.grabar = Some(valor()?.clone()),
            "--municion" => o.config.arranque.partida.trucos |= sim::grabacion::truco::MUNICION,
            "--exit-after" => {
                let v = valor()?;
                let s: f64 = v.parse().map_err(|e| format!("{a} {v}: {e}"))?;
                o.salir = Some(Duration::from_secs_f64(s));
            }
            _ => return Err(format!("opción desconocida: {a}\n{USO}")),
        }
    }
    Ok(o)
}

pub fn main() -> ExitCode {
    match servir() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn servir() -> Result<(), String> {
    let o = opciones()?;
    let l = TcpListener::bind(("0.0.0.0", o.puerto))
        .map_err(|e| format!("puerto {}: {e}", o.puerto))?;
    let t0 = Instant::now();
    let registro = |s: &str| println!("[{:8.2}] {s}", t0.elapsed().as_secs_f64());
    registro(&format!(
        "escuchando en ws://0.0.0.0:{}: nivel {}, semilla {}, hasta {} jugadores",
        o.puerto, o.config.arranque.nivel, o.config.arranque.semilla, o.config.jugadores_max
    ));
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || aceptar(&l, &tx));

    let mut srv = Servidor::new(o.config);
    let mut clientes: BTreeMap<Id, Sender<Envio>> = BTreeMap::new();
    let mut siguiente = Instant::now() + PASO;
    loop {
        if o.salir.is_some_and(|s| t0.elapsed() >= s) {
            registro("--exit-after: salida");
            break;
        }
        // Los pasos que tocan.
        let mut n = 0;
        while Instant::now() >= siguiente && n < RECUPERAR {
            srv.paso();
            siguiente += PASO;
            n += 1;
        }
        if Instant::now() >= siguiente {
            siguiente = Instant::now() + PASO;
        }
        let evento = rx.recv_timeout(siguiente.saturating_duration_since(Instant::now()));
        let mut eventos = match evento {
            Ok(e) => vec![e],
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => return Err("el hilo de escucha terminó".into()),
        };
        eventos.extend(rx.try_iter());
        for e in eventos {
            match e {
                Evento::Abierta(id, s) => {
                    clientes.insert(id, s);
                    srv.conectar(id);
                }
                Evento::Mensaje(id, b) => srv.recibir(id, &b),
                Evento::Cerrada(id) => {
                    clientes.remove(&id);
                    srv.desconectar(id);
                }
            }
        }
        for s in srv.salida() {
            let (id, envio) = match s {
                Salida::Mensaje(id, b) => (id, Envio::Mensaje(b)),
                Salida::Cerrar(id) => (id, Envio::Cerrar),
            };
            if let Some(c) = clientes.get(&id) {
                let _ = c.send(envio);
            }
        }
        for s in srv.sucesos() {
            match s {
                Suceso::Entra { id, jugador, paso } => registro(&format!(
                    "entra la conexión {id} como jugador {jugador} en el paso {paso}"
                )),
                Suceso::Sale { id, jugador } => {
                    registro(&format!("sale el jugador {jugador} (conexión {id})"));
                    if srv.jugando() == 0 {
                        registro(&format!(
                            "sin jugadores: en pausa en el paso {}",
                            srv.pasos()
                        ));
                        guardar(&srv, o.grabar.as_deref(), &registro);
                    }
                }
                Suceso::Rechazo { id, motivo } => {
                    registro(&format!("conexión {id} rechazada: {motivo}"));
                }
                Suceso::Desincronia { paso, jugadores } => registro(&format!(
                    "DESINCRONÍA en el paso {paso}: las huellas de los jugadores {} y {} no coinciden",
                    jugadores[0], jugadores[1]
                )),
            }
        }
    }
    guardar(&srv, o.grabar.as_deref(), &registro);
    Ok(())
}

fn guardar(srv: &Servidor, ruta: Option<&str>, registro: &impl Fn(&str)) {
    let Some(ruta) = ruta else { return };
    match std::fs::write(ruta, srv.grabacion().to_bytes()) {
        Ok(()) => registro(&format!(
            "partida de {} pasos guardada en {ruta}",
            srv.pasos()
        )),
        Err(e) => registro(&format!("no se pudo guardar {ruta}: {e}")),
    }
}

/// Acepta conexiones y lanza un hilo por cada una.
fn aceptar(l: &TcpListener, tx: &Sender<Evento>) {
    let mut id: Id = 0;
    for s in l.incoming() {
        let Ok(s) = s else { continue };
        id += 1;
        let (tx, id) = (tx.clone(), id);
        std::thread::spawn(move || {
            if let Err(e) = cliente(s, id, &tx) {
                println!("conexión {id}: {e}");
            }
            let _ = tx.send(Evento::Cerrada(id));
        });
    }
}

/// Lleva la conexión `id`: lo que llega al principal y lo que este manda, hasta que se cierre.
fn cliente(s: TcpStream, id: Id, tx: &Sender<Evento>) -> Result<(), String> {
    let _ = s.set_nodelay(true);
    let quien = s.peer_addr().map_or("?".into(), |a| a.to_string());
    let mut ws: WebSocket<TcpStream> = tungstenite::accept(s).map_err(|e| e.to_string())?;
    // Sin bloquear, en vez de leer con tiempo límite: en Windows, un `recv` que agota su tiempo deja el
    // socket en un estado indeterminado (`SO_RCVTIMEO`) y la conexión acaba cayendo.
    ws.get_ref()
        .set_nonblocking(true)
        .map_err(|e| e.to_string())?;
    println!("conexión {id} desde {quien}");
    let (tx_envio, rx_envio): (Sender<Envio>, Receiver<Envio>) = mpsc::channel();
    tx.send(Evento::Abierta(id, tx_envio))
        .map_err(|e| e.to_string())?;
    loop {
        let mut ocupado = false;
        loop {
            match rx_envio.try_recv() {
                Ok(Envio::Mensaje(b)) => {
                    ocupado = true;
                    // Lo que no cabe en el socket queda en la cola de tungstenite.
                    ws.write(Message::binary(b)).map_err(|e| e.to_string())?;
                }
                Ok(Envio::Cerrar) | Err(TryRecvError::Disconnected) => {
                    cerrar(&mut ws);
                    return Ok(());
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        match ws.flush() {
            Ok(()) => {}
            Err(e) if bloquearia(&e) => {}
            Err(e) => return fin(e),
        }
        match ws.read() {
            Ok(Message::Binary(b)) => {
                ocupado = true;
                if tx.send(Evento::Mensaje(id, b.to_vec())).is_err() {
                    return Ok(());
                }
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => ocupado = true,
            Err(e) if bloquearia(&e) => {}
            Err(e) => return fin(e),
        }
        if !ocupado {
            std::thread::sleep(ESPERA);
        }
    }
}

/// Si el error es solo que el socket, sin bloquear, no tiene nada ahora.
fn bloquearia(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(e) if e.kind() == io::ErrorKind::WouldBlock)
}

/// El final de una conexión por un error: el cierre del otro lado, también sin despedirse (se cierra
/// su ventana), es una salida normal.
fn fin(e: tungstenite::Error) -> Result<(), String> {
    match e {
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => Ok(()),
        tungstenite::Error::Io(e)
            if matches!(
                e.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
            ) =>
        {
            Ok(())
        }
        e => Err(e.to_string()),
    }
}

/// Cierra la conexión después de enviar lo pendiente (un rechazo, por ejemplo), esperando como mucho
/// un segundo.
fn cerrar(ws: &mut WebSocket<TcpStream>) {
    let _ = ws.close(None);
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(1) {
        match ws.flush() {
            Err(e) if bloquearia(&e) => std::thread::sleep(ESPERA),
            _ => break,
        }
    }
}
