//! La box, pour qui héberge : elle dit son adresse publique et ouvre un port
//! vers cette machine (UPnP : une question à tout le réseau, puis quelques
//! requêtes HTTP), sans service extérieur. Beaucoup de box l'acceptent, pas
//! toutes : [`Door`] dit ce qu'il en est.

use std::io::{Error, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Où demander s'il y a une box, et ce qu'on cherche.
const EVERYONE: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);
const GATEWAYS: [&str; 2] = ["urn:schemas-upnp-org:device:InternetGatewayDevice:1", "urn:schemas-upnp-org:device:InternetGatewayDevice:2"];
/// Les services d'une box qui ouvrent des ports.
const SERVICES: [&str; 2] = [":WANIPConnection:", ":WANPPPConnection:"];
/// Le temps laissé à la box, pour la trouver puis pour chaque requête.
const PATIENCE: Duration = Duration::from_secs(2);
/// Une réponse au plus, en octets.
const ANSWER: u64 = 256 * 1024;
/// Le port se referme seul au bout de ce temps, s'il n'est pas redemandé à la
/// moitié.
const LEASE: Duration = Duration::from_secs(3600);
/// La box ne sait ouvrir un port que sans limite de temps.
const ONLY_PERMANENT: &str = "<errorCode>725</errorCode>";

/// Ce que la box a répondu.
pub enum Door {
    /// Le port est ouvert, tant qu'on garde [`Opened`].
    Open(Ipv4Addr, Opened),
    /// L'adresse publique est connue, mais la box n'ouvre pas le port.
    Closed(Ipv4Addr),
    /// L'opérateur partage l'adresse entre abonnés : on ne peut pas m'atteindre.
    Shared,
    /// Pas de réponse.
    Silent,
}

/// Demande à la box d'ouvrir le port UDP `port` vers `me`, cette machine.
pub fn open(port: u16, me: Ipv4Addr) -> Door {
    let Some(router) = find(me, EVERYONE.into()) else { return Door::Silent };
    router.open(port, me)
}

/// Un port ouvert sur la box, refermé quand on le lâche.
pub struct Opened {
    close: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.close = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Le service d'une box qui ouvre des ports.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Router {
    address: SocketAddrV4,
    /// Le chemin des requêtes, et le nom du service.
    path: String,
    service: String,
}

/// Cherche la box, depuis l'adresse `me`.
fn find(me: Ipv4Addr, everyone: SocketAddr) -> Option<Router> {
    let socket = UdpSocket::bind((me, 0)).ok()?;
    socket.set_read_timeout(Some(Duration::from_millis(100))).ok()?;
    let start = Instant::now();
    let mut asked = None::<Instant>;
    while start.elapsed() < PATIENCE {
        // La question peut se perdre : elle est répétée.
        if asked.is_none_or(|asked| asked.elapsed() > PATIENCE / 3) {
            asked = Some(Instant::now());
            for what in GATEWAYS {
                let question = format!("M-SEARCH * HTTP/1.1\r\nHOST: {EVERYONE}\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {what}\r\n\r\n");
                socket.send_to(question.as_bytes(), everyone).ok()?;
            }
        }
        let mut buffer = [0; 2048];
        let Ok((n, _)) = socket.recv_from(&mut buffer) else { continue };
        let answer = String::from_utf8_lossy(&buffer[..n]);
        let location = answer.lines().filter_map(|line| line.split_once(':')).find(|(name, _)| name.trim().eq_ignore_ascii_case("location"));
        if let Some(router) = location.and_then(|(_, url)| Router::read(url.trim())) {
            return Some(router);
        }
    }
    None
}

/// L'adresse et le chemin d'une URL `http://…`, dont l'hôte est un numéro du
/// réseau local : la box, pas un site.
fn split_url(url: &str) -> Option<(SocketAddrV4, &str)> {
    let rest = url.strip_prefix("http://")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let address = host.parse().or_else(|_| host.parse().map(|ip| SocketAddrV4::new(ip, 80))).ok()?;
    let near = address.ip().is_private() || address.ip().is_link_local() || address.ip().is_loopback();
    near.then_some((address, if path.is_empty() { "/" } else { path }))
}

/// Ce que contient la première balise `name` de `xml`.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = xml.split_once(&format!("<{name}>"))?;
    Some(rest.split_once(&format!("</{name}>"))?.0.trim())
}

impl Router {
    /// Lit la description de la box, à l'adresse `url`.
    fn read(url: &str) -> Option<Router> {
        let (address, path) = split_url(url)?;
        let description = http(address, &format!("GET {path} HTTP/1.0\r\nHost: {address}\r\n\r\n")).ok()?;
        description.split("<service>").skip(1).find_map(|block| {
            let service = tag(block, "serviceType").filter(|s| SERVICES.iter().any(|known| s.contains(known)))?;
            let control = tag(block, "controlURL")?;
            let (address, path) = match split_url(control) {
                Some((address, path)) => (address, path.to_string()),
                None => (address, format!("/{}", control.trim_start_matches('/'))),
            };
            Some(Router { address, path, service: service.to_string() })
        })
    }

    /// Une action de la box ; rend sa réponse, ou en erreur ce qu'elle a
    /// répondu à la place.
    fn act(&self, action: &str, arguments: &[(&str, &str)]) -> Result<String, String> {
        let arguments: String = arguments.iter().map(|(name, value)| format!("<{name}>{value}</{name}>")).collect();
        let Router { address, path, service } = self;
        let body = format!(
            "<?xml version=\"1.0\"?>\r\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{service}\">{arguments}</u:{action}></s:Body></s:Envelope>\r\n"
        );
        let head = format!(
            "POST {path} HTTP/1.0\r\nHost: {address}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{service}#{action}\"\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        let answer = http(*address, &(head + &body)).map_err(|e| e.to_string())?;
        let done = answer.lines().next().is_some_and(|status| status.split(' ').nth(1) == Some("200"));
        if done { Ok(answer) } else { Err(answer) }
    }

    fn open(self, port: u16, me: Ipv4Addr) -> Door {
        let public = self.act("GetExternalIPAddress", &[]).ok();
        let Some(public) = public.and_then(|answer| tag(&answer, "NewExternalIPAddress")?.parse().ok()) else { return Door::Silent };
        if !reachable(public) {
            return Door::Shared;
        }
        let lease = match self.map(port, me, LEASE) {
            Ok(_) => Some(LEASE),
            Err(why) if why.contains(ONLY_PERMANENT) && self.map(port, me, Duration::ZERO).is_ok() => None,
            Err(_) => return Door::Closed(public),
        };
        let (close, closed) = channel::<()>();
        let thread = std::thread::spawn(move || {
            while let Some(lease) = lease
                && closed.recv_timeout(lease / 2) == Err(RecvTimeoutError::Timeout)
            {
                let _ = self.map(port, me, lease);
            }
            // Sans limite de temps, il n'y a qu'à attendre la fin.
            let _ = closed.recv();
            let port = port.to_string();
            let _ = self.act("DeletePortMapping", &[("NewRemoteHost", ""), ("NewExternalPort", &port), ("NewProtocol", "UDP")]);
        });
        Door::Open(public, Opened { close: Some(close), thread: Some(thread) })
    }

    fn map(&self, port: u16, me: Ipv4Addr, lease: Duration) -> Result<String, String> {
        let (port, me, lease) = (port.to_string(), me.to_string(), lease.as_secs().to_string());
        self.act(
            "AddPortMapping",
            &[
                ("NewRemoteHost", ""),
                ("NewExternalPort", &port),
                ("NewProtocol", "UDP"),
                ("NewInternalPort", &port),
                ("NewInternalClient", &me),
                ("NewEnabled", "1"),
                ("NewPortMappingDescription", "Port Kit"),
                ("NewLeaseDuration", &lease),
            ],
        )
    }
}

/// Peut-on m'atteindre à cette adresse ? Pas si l'opérateur la partage
/// (100.64.0.0/10), ou si la box est elle-même derrière une autre.
fn reachable(public: Ipv4Addr) -> bool {
    let shared = public.octets()[0] == 100 && public.octets()[1] & 0xC0 == 64;
    !(shared || public.is_private() || public.is_link_local() || public.is_loopback() || public.is_unspecified())
}

/// Envoie une requête et rend la réponse, en-têtes compris.
fn http(address: SocketAddrV4, request: &str) -> Result<String, Error> {
    let mut stream = TcpStream::connect_timeout(&address.into(), PATIENCE)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    stream.write_all(request.as_bytes())?;
    let mut answer = Vec::new();
    match stream.take(ANSWER).read_to_end(&mut answer) {
        // Une box qui garde la connexion ouverte a quand même répondu.
        Err(e) if answer.is_empty() || !matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => Err(e),
        _ => Ok(String::from_utf8_lossy(&answer).into_owned()),
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use super::*;

    const ME: Ipv4Addr = Ipv4Addr::LOCALHOST;

    /// Une fausse box, à l'adresse publique `public` ; rend où la chercher et
    /// les actions reçues. `refuse` : elle n'ouvre pas les ports ; `permanent` :
    /// elle ne les ouvre que sans limite de temps.
    fn fake(public: &'static str, refuse: bool, permanent: bool) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
        let (udp, tcp) = (UdpSocket::bind((ME, 0)).unwrap(), TcpListener::bind((ME, 0)).unwrap());
        let (everyone, page) = (udp.local_addr().unwrap(), tcp.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut buffer = [0; 2048];
            while let Ok((n, from)) = udp.recv_from(&mut buffer) {
                assert!(buffer[..n].starts_with(b"M-SEARCH * HTTP/1.1\r\n"));
                let _ = udp.send_to(format!("HTTP/1.1 200 OK\r\nLocation: http://{page}/desc.xml\r\n\r\n").as_bytes(), from);
            }
        });
        let seen = Arc::new(Mutex::new(Vec::new()));
        let actions = seen.clone();
        std::thread::spawn(move || {
            for mut stream in tcp.incoming().flatten() {
                let mut request = String::new();
                let mut buffer = [0; 4096];
                while !request.contains("GET /desc.xml") && !request.contains("</s:Envelope>") {
                    let n = stream.read(&mut buffer).unwrap();
                    request += std::str::from_utf8(&buffer[..n]).unwrap();
                }
                let action = request.split_once("#").map(|(_, rest)| rest.split('"').next().unwrap().to_string());
                let lease = tag(&request, "NewLeaseDuration").unwrap_or("").to_string();
                let answer = match action.as_deref() {
                    None => "200 OK\r\n\r\n<service><serviceType>urn:x:Autre:1</serviceType><controlURL>/non</controlURL></service><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>ctl/ip</controlURL></service>".to_string(),
                    Some("GetExternalIPAddress") => format!("200 OK\r\n\r\n<NewExternalIPAddress>{public}</NewExternalIPAddress>"),
                    Some("AddPortMapping") if refuse => "500 Error\r\n\r\n<errorCode>718</errorCode>".into(),
                    Some("AddPortMapping") if permanent && lease != "0" => format!("500 Error\r\n\r\n{ONLY_PERMANENT}"),
                    Some(_) => "200 OK\r\n\r\n".into(),
                };
                if let Some(action) = action {
                    assert!(request.starts_with("POST /ctl/ip HTTP/1.0\r\n"));
                    actions.lock().unwrap().push(action + &lease);
                }
                stream.write_all(format!("HTTP/1.0 {answer}").as_bytes()).unwrap();
            }
        });
        (everyone, seen)
    }

    #[test]
    fn la_box_ouvre_le_port_puis_le_referme() {
        for (permanent, wanted) in [(false, "GetExternalIPAddress AddPortMapping3600 DeletePortMapping"), (true, "GetExternalIPAddress AddPortMapping3600 AddPortMapping0 DeletePortMapping")] {
            let (everyone, seen) = fake("198.51.100.7", false, permanent);
            let Door::Open(public, opened) = find(ME, everyone).unwrap().open(7777, ME) else { panic!("le port devait s'ouvrir") };
            assert_eq!(public, Ipv4Addr::new(198, 51, 100, 7));
            drop(opened);
            assert_eq!(seen.lock().unwrap().join(" "), wanted);
        }
    }

    #[test]
    fn une_box_qui_refuse_se_reconnait() {
        let door = |public, refuse| find(ME, fake(public, refuse, false).0).unwrap().open(7777, ME);
        assert!(matches!(door("198.51.100.7", true), Door::Closed(_)));
        assert!(matches!(door("100.72.3.4", false), Door::Shared));
        assert!(matches!(door("192.168.0.2", false), Door::Shared));
        assert!(matches!(door("", false), Door::Silent));
    }

    #[test]
    fn seule_une_adresse_du_reseau_est_une_box() {
        assert_eq!(split_url("http://192.168.1.1/a/b"), Some((SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 1), 80), "/a/b")));
        assert_eq!(split_url("http://10.0.0.1:5000"), Some((SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 1), 5000), "/")));
        assert_eq!((split_url("http://198.51.100.7/a"), split_url("https://192.168.1.1/"), split_url("/ctl")), (None, None, None));
    }

    /// La vraie box, sans rien y changer ni montrer son adresse :
    /// `cargo test --lib la_vraie_box -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn la_vraie_box() {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        socket.connect("192.0.2.1:9").unwrap();
        let std::net::IpAddr::V4(me) = socket.local_addr().unwrap().ip() else { return };
        let Some(router) = find(me, EVERYONE.into()) else { return println!("pas de réponse") };
        let public = router.act("GetExternalIPAddress", &[]).ok().and_then(|a| tag(&a, "NewExternalIPAddress")?.parse().ok());
        println!("box trouvée ; adresse publique donnée : {}, joignable : {}", public.is_some(), public.is_some_and(reachable));
    }
}
