//! Le relais du jeu en ligne (voir `src/link.rs`), que chacun peut lancer :
//!
//! `relay [port] [retard] [gigue] [pertes]`
//!
//! Le port est 7777 par défaut. Le reste imite une mauvaise connexion, pour
//! essayer un jeu : le retard et la gigue de chaque paquet, en millisecondes,
//! et les paquets perdus, en pour cent.

use std::net::UdpSocket;
use std::time::{Duration, Instant};

use port_kit::link::Relay;

fn main() -> std::io::Result<()> {
    let mut numbers = std::env::args().skip(1).map(|a| a.parse::<u32>().unwrap_or(0));
    let port = numbers.next().unwrap_or(7777) as u16;
    let [delay, jitter, loss] = std::array::from_fn(|_| numbers.next().unwrap_or(0));
    let socket = UdpSocket::bind(("0.0.0.0", port))?;
    println!("Relay on UDP port {port}: delay {delay} ms, jitter {jitter} ms, loss {loss} %.");

    let mut relay = Relay::default();
    let mut waiting: Vec<(Instant, std::net::SocketAddr, Vec<u8>)> = Vec::new();
    let mut seed = 1u32;
    let mut below = |n: u32| {
        seed = seed.wrapping_mul(214_013).wrapping_add(2_531_011);
        (seed >> 16 & 0x7fff) % n
    };
    let mut buffer = [0; 1024];
    loop {
        // Rien à retarder : on peut dormir jusqu'au prochain paquet.
        let pause = if waiting.is_empty() { Duration::from_secs(1) } else { Duration::from_millis(1) };
        socket.set_read_timeout(Some(pause))?;
        if let Ok((n, from)) = socket.recv_from(&mut buffer) {
            let now = Instant::now();
            if let Some((to, data)) = relay.handle(from, &buffer[..n], now)
                && below(100) >= loss
            {
                let late = Duration::from_millis(u64::from(delay + below(jitter + 1)));
                waiting.push((now + late, to, data));
            }
        }
        let now = Instant::now();
        for (_, to, data) in waiting.extract_if(.., |p| p.0 <= now) {
            let _ = socket.send_to(&data, to);
        }
    }
}
