//! Asks the router to let friends in from outside, for those who chose direct connections

use regex::Regex;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::LazyLock;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::{Instant, timeout_at};
use url::Url;

const ROUTERS: &str = "239.255.255.250:1900";
const KINDS: [&str; 5] = [
    "urn:schemas-upnp-org:device:InternetGatewayDevice:1",
    "urn:schemas-upnp-org:device:InternetGatewayDevice:2",
    "urn:schemas-upnp-org:service:WANIPConnection:1",
    "urn:schemas-upnp-org:service:WANIPConnection:2",
    "urn:schemas-upnp-org:service:WANPPPConnection:1",
];
/// Routers may drop a mapping, so it's asked for again well before it runs out
const LEASE: u32 = 7200;
pub(super) const RENEW: Duration = Duration::from_secs(45 * 60);

pub(super) fn is_public(ip: Ipv4Addr) -> bool {
    let shared = u32::from(ip) >> 22 == u32::from(Ipv4Addr::new(100, 64, 0, 0)) >> 22;
    !(ip.is_loopback() || ip.is_private() || ip.is_link_local() || shared || ip.octets()[0] == 0 || ip.octets()[0] >= 224)
}

/// This computer's addresses on its own networks
pub(super) fn lan_addresses() -> Vec<String> {
    let networks = sysinfo::Networks::new_with_refreshed_list();
    let mut found: Vec<_> = networks
        .iter()
        .filter(|(name, _)| !["docker", "veth", "virbr", "br-", "vmnet", "vboxnet"].iter().any(|v| name.starts_with(v)))
        .flat_map(|(_, data)| data.ip_networks())
        .filter_map(|network| match network.addr {
            IpAddr::V4(ip) if ip.is_private() => Some(ip.to_string()),
            _ => None,
        })
        .collect();
    found.sort();
    found.dedup();
    found.truncate(4);
    found
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Service {
    kind: String,
    control: Url,
}

/// The best port mapping service in a router's description
fn service(xml: &str, location: &Url) -> Option<Service> {
    static TAGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)<(?:\w+:)?(URLBase|serviceType|controlURL)>\s*([^<]*?)\s*</").expect("our own")
    });
    let mut base = location.clone();
    let (mut kind, mut best) = ("", None);
    for tag in TAGS.captures_iter(xml) {
        let text = tag.get(2).map_or("", |m| m.as_str());
        match &tag[1] {
            "URLBase" => base = Url::parse(text).unwrap_or(base),
            "serviceType" => kind = text,
            _ => {
                let rank = ["WANPPPConnection", "WANIPConnection:1", "WANIPConnection:2"].iter().rposition(|k| kind.contains(k));
                if rank.is_some() && rank > best.as_ref().map(|(r, _, _)| *r) {
                    best = rank.map(|rank| (rank, kind.to_owned(), text));
                }
            }
        }
    }
    let (_, kind, control) = best?;
    Some(Service { kind, control: base.join(control).ok()? })
}

pub(super) struct Mapping {
    http: reqwest::Client,
    service: Service,
    client: IpAddr,
    inside: u16,
    pub outside: u16,
}

impl Mapping {
    /// Has the router send what comes in on a port of its own to `port` here
    pub async fn new(port: u16) -> Result<Self, String> {
        // the router is on this network
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(4))
            .build()
            .map_err(|err| err.to_string())?;
        let location = discover().await?;
        let read = async { http.get(location.clone()).send().await?.error_for_status()?.text().await };
        let description = read.await.map_err(|_: reqwest::Error| "The router's UPnP description could not be read")?;
        let service = service(&description, &location).ok_or("The router doesn't offer port mapping")?;
        let client = address_towards(&location).await.ok_or("Couldn't tell this computer's address on the router's network")?;
        let mut mapping = Self { http, service, client, inside: port, outside: port };
        // a router behind another one (carrier-grade NAT) can't be reached from outside
        if let Ok(answer) = mapping.ask("GetExternalIPAddress", "").await
            && let Some(ip) = external_address(&answer)
            && !is_public(ip)
        {
            return Err("Your router is behind another network (carrier-grade NAT), so friends can't reach it directly".into());
        }
        mapping.add().await?;
        Ok(mapping)
    }

    async fn add(&mut self) -> Result<(), String> {
        let mut lease = LEASE;
        for port in (self.outside..=u16::MAX).take(5) {
            loop {
                let args = format!(
                    "<NewRemoteHost></NewRemoteHost><NewExternalPort>{port}</NewExternalPort><NewProtocol>TCP</NewProtocol>\
                     <NewInternalPort>{}</NewInternalPort><NewInternalClient>{}</NewInternalClient><NewEnabled>1</NewEnabled>\
                     <NewPortMappingDescription>BRTHRHD party world</NewPortMappingDescription><NewLeaseDuration>{lease}</NewLeaseDuration>",
                    self.inside, self.client
                );
                let refusal = match self.ask("AddPortMapping", &args).await {
                    Ok(_) => {
                        self.outside = port;
                        return Ok(());
                    }
                    Err(refusal) => refusal,
                };
                if lease > 0 && (refusal.contains("725") || refusal.contains("OnlyPermanentLeasesSupported")) {
                    lease = 0;
                } else if refusal.contains("718") || refusal.contains("ConflictInMappingEntry") {
                    break;
                } else {
                    return Err("The router refused the port mapping".into());
                }
            }
        }
        Err("The router refused the port mapping".into())
    }

    pub async fn renew(&mut self) -> Result<(), String> {
        self.add().await
    }

    pub async fn remove(self) {
        let args = format!("<NewRemoteHost></NewRemoteHost><NewExternalPort>{}</NewExternalPort><NewProtocol>TCP</NewProtocol>", self.outside);
        let _ = self.ask("DeletePortMapping", &args).await;
    }

    async fn ask(&self, action: &str, args: &str) -> Result<String, String> {
        let kind = &self.service.kind;
        let body = format!(
            r#"<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:{action} xmlns:u="{kind}">{args}</u:{action}></s:Body></s:Envelope>"#
        );
        let answer = self
            .http
            .post(self.service.control.clone())
            .header("Content-Type", "text/xml; charset=\"utf-8\"")
            .header("SOAPAction", format!("\"{kind}#{action}\""))
            .body(body)
            .send()
            .await
            .map_err(|err| err.to_string())?;
        let ok = answer.status().is_success();
        let text = answer.text().await.map_err(|err| err.to_string())?;
        if ok { Ok(text) } else { Err(text) }
    }
}

fn external_address(answer: &str) -> Option<Ipv4Addr> {
    let (_, rest) = answer.split_once("<NewExternalIPAddress>")?;
    rest.split_once('<')?.0.trim().parse().ok()
}

fn location(answer: &str) -> Option<Url> {
    let line = answer.lines().find(|l| l.get(..9).is_some_and(|start| start.eq_ignore_ascii_case("location:")))?;
    Url::parse(line[9..].trim()).ok().filter(|url| url.scheme() == "http")
}

async fn discover() -> Result<Url, String> {
    let socket = UdpSocket::bind("0.0.0.0:0").await.map_err(|_| "Could not open a UDP socket")?;
    for kind in KINDS {
        let search = format!("M-SEARCH * HTTP/1.1\r\nHOST: {ROUTERS}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {kind}\r\n\r\n");
        let _ = socket.send_to(search.as_bytes(), ROUTERS).await;
    }
    let end = Instant::now() + Duration::from_secs(3);
    let mut answer = [0; 4096];
    while let Ok(Ok((length, from))) = timeout_at(end, socket.recv_from(&mut answer)).await {
        // only a router describes itself, not something that points elsewhere
        if let Some(url) = location(&String::from_utf8_lossy(&answer[..length]))
            && url.host_str() == Some(&from.ip().to_string())
        {
            return Ok(url);
        }
    }
    Err("No UPnP router answered".into())
}

async fn address_towards(router: &Url) -> Option<IpAddr> {
    let to = SocketAddr::new(router.host_str()?.parse().ok()?, router.port_or_known_default()?);
    let socket = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    socket.connect(to).await.ok()?;
    Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_unspecified())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn public_addresses() {
        for (ip, public) in [
            ("8.8.8.8", true), ("100.63.0.1", true), ("100.64.0.1", false), ("100.127.255.255", false), ("100.128.0.1", true),
            ("192.168.1.1", false), ("10.1.1.1", false), ("172.31.0.1", false), ("172.32.0.1", true), ("127.0.0.1", false),
            ("169.254.1.1", false), ("0.0.0.0", false), ("239.1.1.1", false),
        ] {
            assert_eq!(is_public(ip.parse().unwrap()), public, "{ip}");
        }
    }

    const DESCRIPTION: &str = r#"<?xml version="1.0"?><root><URLBase>http://192.168.1.1:5000/</URLBase><device><serviceList>
        <service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/l3</controlURL></service>
        <service><serviceType>urn:schemas-upnp-org:service:WANPPPConnection:1</serviceType><controlURL>/ppp</controlURL></service>
        <service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><SCPDURL>/x</SCPDURL><controlURL>ctl/ip</controlURL></service>
        </serviceList></device></root>"#;

    #[test]
    fn descriptions_of_routers() {
        let from = Url::parse("http://192.168.1.1:49152/desc/root.xml").unwrap();
        let found = service(DESCRIPTION, &from).unwrap();
        assert_eq!((found.kind.as_str(), found.control.as_str()), ("urn:schemas-upnp-org:service:WANIPConnection:1", "http://192.168.1.1:5000/ctl/ip"));
        assert_eq!(service("<root><serviceType>x</serviceType><controlURL>/a</controlURL></root>", &from), None);
        let answer = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1\r\nLocation: http://192.168.1.1:49152/r.xml\r\n\r\n";
        assert_eq!(location(answer).unwrap().port(), Some(49152));
        assert_eq!(location("LOCATION: file:///etc/passwd\r\n"), None);
    }

    /// A router that has a mapping on that port already, and only does permanent ones
    #[tokio::test]
    async fn asks_until_the_router_agrees() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let control = Url::parse(&format!("http://{}/ctl", listener.local_addr().unwrap())).unwrap();
        let router = tokio::spawn(async move {
            let mut asked = Vec::new();
            for (status, body) in [(500, "<errorCode>718</errorCode>"), (500, "<errorCode>725</errorCode>"), (200, "<ok/>"), (200, "<ok/>")] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = String::new();
                while !request.contains("</s:Envelope>") {
                    let mut part = [0; 2048];
                    let n = socket.read(&mut part).await.unwrap();
                    request += std::str::from_utf8(&part[..n]).unwrap();
                }
                asked.push(request);
                let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                socket.write_all(head.as_bytes()).await.unwrap();
            }
            asked
        });
        let service = Service { kind: "urn:schemas-upnp-org:service:WANIPConnection:1".into(), control };
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut mapping = Mapping { http, service, client: "192.168.1.5".parse().unwrap(), inside: 4000, outside: 4000 };
        mapping.add().await.unwrap();
        assert_eq!(mapping.outside, 4001);
        mapping.remove().await;
        let asked = router.await.unwrap();
        assert!(asked[2].contains("<NewExternalPort>4001<") && asked[2].contains("<NewLeaseDuration>0<") && asked[2].contains("<NewInternalPort>4000<"));
        assert!(asked[3].contains("DeletePortMapping") && asked[3].contains("<NewExternalPort>4001<"));
    }
}
