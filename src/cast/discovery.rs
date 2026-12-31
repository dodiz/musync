use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, SockAddr, Socket, Type};

use crate::cast::{CastDevice, DlnaEndpoints};
use crate::models::{CastProtocol, SavedCastDevice};

const MDNS_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;
const SSDP_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SSDP_PORT: u16 = 1900;

pub fn discover_lan_devices_streaming(
    saved: &[SavedCastDevice],
    mut on_update: impl FnMut(Vec<CastDevice>),
) -> Vec<CastDevice> {
    let (part_tx, part_rx) = crossbeam_channel::unbounded::<Vec<CastDevice>>();

    #[cfg(target_os = "linux")]
    {
        let tx = part_tx.clone();
        std::thread::Builder::new()
            .name("musync-cast-avahi".into())
            .spawn(move || {
                let devs = discover_avahi_google_cast();
                if !devs.is_empty() {
                    let _ = tx.send(devs);
                }
            })
            .ok();
    }

    {
        let tx = part_tx.clone();
        std::thread::Builder::new()
            .name("musync-cast-mdns".into())
            .spawn(move || {
                let devs = discover_google_cast();
                let _ = tx.send(devs);
            })
            .ok();
    }

    {
        let tx = part_tx.clone();
        let saved_dlna = saved.to_vec();
        std::thread::Builder::new()
            .name("musync-cast-dlna".into())
            .spawn(move || {
                let devs = discover_dlna_renderers(&saved_dlna);
                let _ = tx.send(devs);
            })
            .ok();
    }

    let saved_cast: Vec<SavedCastDevice> = saved
        .iter()
        .filter(|d| d.protocol == CastProtocol::GoogleCast)
        .cloned()
        .collect();
    if !saved_cast.is_empty() {
        let tx = part_tx.clone();
        std::thread::Builder::new()
            .name("musync-cast-manual".into())
            .spawn(move || {
                let mut found_all = Vec::new();
                for dev in saved_cast {
                    if let Ok(found) =
                        probe_manual_device(&dev.endpoint, Some(CastProtocol::GoogleCast))
                    {
                        found_all.push(CastDevice {
                            manual: true,
                            ..found
                        });
                    }
                }
                if !found_all.is_empty() {
                    let _ = tx.send(found_all);
                }
            })
            .ok();
    }

    drop(part_tx);

    let mut combined: Vec<CastDevice> = Vec::new();
    while let Ok(batch) = part_rx.recv() {
        if batch.is_empty() {
            continue;
        }
        combined.extend(batch);
        combined = normalize_and_dedup(combined);
        on_update(combined.clone());
    }

    normalize_and_dedup(combined)
}

fn normalize_and_dedup(devices: Vec<CastDevice>) -> Vec<CastDevice> {
    let mut by_id: HashMap<String, CastDevice> = HashMap::new();
    for dev in devices {
        match by_id.get_mut(&dev.id) {
            Some(existing) => {
                // Prefer IPv4 host over IPv6, and prefer richer metadata over generic fallback
                let existing_v4 = existing.host.parse::<Ipv4Addr>().is_ok();
                let new_v4 = dev.host.parse::<Ipv4Addr>().is_ok();
                let existing_generic = existing.model == "Google Cast" && !dev.model.is_empty();
                if (!existing_v4 && new_v4)
                    || (existing_v4 == new_v4
                        && ((existing_generic && dev.model != "Google Cast")
                            || (existing.name.starts_with("Chromecast-")
                                && !dev.name.starts_with("Chromecast-"))))
                {
                    let keep_manual = existing.manual || dev.manual;
                    *existing = dev;
                    existing.manual = keep_manual;
                } else {
                    existing.manual |= dev.manual;
                }
            }
            None => {
                by_id.insert(dev.id.clone(), dev);
            }
        }
    }
    let mut out: Vec<CastDevice> = by_id.into_values().collect();
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.host.cmp(&b.host))
    });
    out
}

pub fn probe_manual_device(
    raw_input: &str,
    proto_hint: Option<CastProtocol>,
) -> Result<CastDevice, String> {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() {
        return Err("Enter an IP address, host, or DLNA description URL".into());
    }

    if matches!(proto_hint, Some(CastProtocol::Dlna) | None)
        && (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
    {
        return fetch_dlna_renderer_from_location(trimmed, true)
            .ok_or_else(|| format!("No DLNA MediaRenderer found at {trimmed}"));
    }

    let (host, explicit_port) = split_host_port(trimmed);

    if matches!(proto_hint, Some(CastProtocol::GoogleCast) | None) {
        let port = explicit_port.unwrap_or(8009);
        if let Some(dev) = probe_google_cast_host(&host, port) {
            return Ok(dev);
        }
        if proto_hint == Some(CastProtocol::GoogleCast) {
            return Err(format!("Could not reach Google Cast on {host}:{port}"));
        }
    }

    if matches!(proto_hint, Some(CastProtocol::Dlna) | None) {
        if let Some(loc) = ssdp_unicast_probe(&host)
            && let Some(dev) = fetch_dlna_renderer_from_location(&loc, true)
        {
            return Ok(dev);
        }
        if let Some(p) = explicit_port {
            for candidate in [
                format!("http://{host}:{p}/description.xml"),
                format!("http://{host}:{p}/xml/device_description.xml"),
                format!("http://{host}:{p}/dmr.xml"),
            ] {
                if let Some(dev) = fetch_dlna_renderer_from_location(&candidate, true) {
                    return Ok(dev);
                }
            }
        }
        return Err(format!("No DLNA MediaRenderer responded at {host}"));
    }

    Err(format!("No supported Cast device found at {trimmed}"))
}

fn split_host_port(input: &str) -> (String, Option<u16>) {
    let cleaned = input
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or(input)
        .trim();
    if let Some((h, p)) = cleaned.rsplit_once(':')
        && let Ok(port) = p.parse::<u16>()
        && !h.contains(':')
    {
        return (h.to_string(), Some(port));
    }
    (cleaned.to_string(), None)
}

fn probe_google_cast_host(host: &str, port: u16) -> Option<CastDevice> {
    let addr = format!("{host}:{port}");
    let sock = std::net::TcpStream::connect_timeout(
        &resolve_first_addr(&addr)?,
        Duration::from_millis(1800),
    )
    .ok()?;
    drop(sock);

    let mut friendly_name = format!("Google Cast ({host})");
    let mut model = "Google Cast".to_string();
    let mut device_id = format!("cast:{host}:{port}");

    let cfg = ureq::config::Config::builder()
        .timeout_global(Some(Duration::from_millis(1500)))
        .build();
    let agent = ureq::Agent::new_with_config(cfg);
    if let Ok(resp) = agent
        .get(&format!(
            "http://{host}:8008/setup/eureka_info?params=name,device_info"
        ))
        .call()
        && let Ok(val) = resp.into_body().read_json::<serde_json::Value>()
    {
        if let Some(name) = val.get("name").and_then(|v| v.as_str())
            && !name.trim().is_empty()
        {
            friendly_name = name.trim().to_string();
        }
        if let Some(m) = val
            .pointer("/device_info/model_name")
            .and_then(|v| v.as_str())
            && !m.trim().is_empty()
        {
            model = m.trim().to_string();
        }
        if let Some(mac) = val
            .pointer("/device_info/mac_address")
            .and_then(|v| v.as_str())
        {
            device_id = format!("cast:{}", mac.replace(':', "").to_lowercase());
        }
    }

    Some(CastDevice {
        id: device_id,
        name: friendly_name,
        model,
        protocol: CastProtocol::GoogleCast,
        host: host.to_string(),
        port,
        dlna: None,
        volume_supported: true,
        manual: true,
    })
}

fn resolve_first_addr(addr: &str) -> Option<SocketAddr> {
    use std::net::ToSocketAddrs;
    addr.to_socket_addrs().ok()?.next()
}

fn primary_local_ipv4() -> Ipv4Addr {
    if let Ok(sock) = UdpSocket::bind(("0.0.0.0", 0))
        && sock.connect(("1.1.1.1", 80)).is_ok()
        && let Ok(SocketAddr::V4(local)) = sock.local_addr()
        && !local.ip().is_unspecified()
    {
        return *local.ip();
    }
    Ipv4Addr::UNSPECIFIED
}

fn default_gateway_ipv4(local_ip: Ipv4Addr) -> Option<Ipv4Addr> {
    #[cfg(target_os = "linux")]
    if let Ok(content) = std::fs::read_to_string("/proc/net/route") {
        for line in content.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 3
                && cols[1] == "00000000"
                && let Ok(gw_u32) = u32::from_str_radix(cols[2], 16)
                && gw_u32 != 0
            {
                let ip = Ipv4Addr::from(u32::from_be(gw_u32));
                return Some(ip);
            }
        }
    }
    let oct = local_ip.octets();
    if oct != [0, 0, 0, 0] {
        Some(Ipv4Addr::new(oct[0], oct[1], oct[2], 1))
    } else {
        None
    }
}

fn local_ipv4_addrs() -> Vec<Ipv4Addr> {
    let mut addrs = Vec::new();
    let primary = primary_local_ipv4();
    if !primary.is_unspecified() && !primary.is_loopback() {
        addrs.push(primary);
    }
    #[cfg(target_os = "linux")]
    if let Ok(content) = std::fs::read_to_string("/proc/net/fib_trie") {
        for ip in parse_proc_net_fib_trie(&content) {
            if !addrs.contains(&ip) {
                addrs.push(ip);
            }
        }
    }
    // Prefer RFC1918 private LAN addresses before VPN/public ranges
    addrs.sort_by_key(|ip| if is_rfc1918(*ip) { 0u8 } else { 1u8 });
    if addrs.is_empty() {
        addrs.push(Ipv4Addr::UNSPECIFIED);
    }
    addrs
}

fn is_rfc1918(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168)
}

fn parse_proc_net_fib_trie(content: &str) -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    let mut in_local = false;
    let mut prev_ip: Option<Ipv4Addr> = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "Local:" {
            in_local = true;
            prev_ip = None;
            continue;
        }
        if trimmed == "Main:" {
            in_local = false;
            prev_ip = None;
            continue;
        }
        if !in_local {
            continue;
        }
        if let Some(ip_str) = trimmed.strip_prefix("|-- ") {
            prev_ip = ip_str.trim().parse::<Ipv4Addr>().ok();
        } else if trimmed == "/32 host LOCAL"
            && let Some(ip) = prev_ip.take()
            && !ip.is_loopback()
            && !ip.is_link_local()
            && !ip.is_unspecified()
            && !out.contains(&ip)
        {
            out.push(ip);
        } else if !trimmed.starts_with('/') {
            prev_ip = None;
        }
    }
    out
}

#[cfg(target_os = "linux")]
fn discover_avahi_google_cast() -> Vec<CastDevice> {
    let Ok(mut child) = Command::new("avahi-browse")
        .args(["-rtkp", "_googlecast._tcp"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };

    let mut stdout = child.stdout.take();
    let deadline = Instant::now() + Duration::from_millis(1600);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }

    let mut output = String::new();
    if let Some(mut out) = stdout.take() {
        let _ = out.read_to_string(&mut output);
    }
    parse_avahi_browse_output(&output)
}

fn parse_avahi_browse_output(output: &str) -> Vec<CastDevice> {
    let mut out = Vec::new();
    for line in output.lines() {
        if !line.starts_with("=;") {
            continue;
        }
        let cols: Vec<&str> = line.splitn(10, ';').collect();
        if cols.len() < 9 {
            continue;
        }
        let proto = cols[2].trim();
        let instance = cols[3].trim();
        let addr_str = cols[7].trim();
        let port: u16 = cols[8].trim().parse().unwrap_or(8009);
        if addr_str.is_empty() || (proto == "IPv6" && addr_str.starts_with("fe80:")) {
            continue;
        }

        let txt_raw = cols.get(9).copied().unwrap_or("");
        let txt = parse_avahi_txt_tokens(txt_raw);

        let friendly = txt
            .get("fn")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| instance.to_string());
        let model = txt
            .get("md")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| "Google Cast".to_string());
        let id = txt
            .get("id")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|id| format!("cast:{id}"))
            .unwrap_or_else(|| format!("cast:{addr_str}:{port}"));

        out.push(CastDevice {
            id,
            name: friendly,
            model,
            protocol: CastProtocol::GoogleCast,
            host: addr_str.to_string(),
            port,
            dlna: None,
            volume_supported: true,
            manual: false,
        });
    }
    normalize_and_dedup(out)
}

fn parse_avahi_txt_tokens(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut rest = raw.trim();
    while !rest.is_empty() {
        if let Some(after_open) = rest.strip_prefix('"') {
            if let Some(end) = after_open.find('"') {
                let token = &after_open[..end];
                if let Some((k, v)) = token.split_once('=') {
                    map.insert(k.to_string(), v.to_string());
                }
                rest = after_open[end + 1..].trim_start();
            } else {
                break;
            }
        } else {
            let next_sp = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let token = &rest[..next_sp];
            if let Some((k, v)) = token.split_once('=') {
                map.insert(k.to_string(), v.to_string());
            }
            rest = rest[next_sp..].trim_start();
        }
    }
    map
}

fn bind_mdns_multicast_socket(ifaces: &[Ipv4Addr]) -> Option<UdpSocket> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    let _ = sock.set_reuse_address(true);
    #[cfg(unix)]
    let _ = sock.set_reuse_port(true);

    // On Linux, binding the multicast IP lets us coexist cleanly with avahi-daemon on 0.0.0.0:5353
    let bind_ip = if cfg!(target_os = "linux") {
        MDNS_ADDR
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    let bind_addr = SockAddr::from(SocketAddrV4::new(bind_ip, MDNS_PORT));
    if sock.bind(&bind_addr).is_err() {
        let fallback = SockAddr::from(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MDNS_PORT));
        sock.bind(&fallback).ok()?;
    }

    for &iface in ifaces {
        let _ = sock.join_multicast_v4(&MDNS_ADDR, &iface);
    }
    let std_sock: UdpSocket = sock.into();
    let _ = std_sock.set_nonblocking(true);
    Some(std_sock)
}

fn bind_lan_sender_socket(iface: Ipv4Addr) -> Option<UdpSocket> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    let addr = SockAddr::from(SocketAddrV4::new(iface, 0));
    sock.bind(&addr).ok()?;
    if !iface.is_unspecified() {
        let _ = sock.set_multicast_if_v4(&iface);
    }
    let _ = sock.set_multicast_loop_v4(false);
    let _ = sock.set_multicast_ttl_v4(255);
    let std_sock: UdpSocket = sock.into();
    let _ = std_sock.set_nonblocking(true);
    Some(std_sock)
}

fn discover_google_cast() -> Vec<CastDevice> {
    let ifaces = local_ipv4_addrs();
    let mcast_sock = bind_mdns_multicast_socket(&ifaces);

    let sender_socks: Vec<UdpSocket> = ifaces
        .iter()
        .filter_map(|&iface| bind_lan_sender_socket(iface))
        .collect();
    if mcast_sock.is_none() && sender_socks.is_empty() {
        return Vec::new();
    }

    let pkt_qm = build_mdns_query("_googlecast._tcp.local", 12, false);
    let pkt_qu = build_mdns_query("_googlecast._tcp.local", 12, true);
    let target = SocketAddrV4::new(MDNS_ADDR, MDNS_PORT);

    for s in &sender_socks {
        let _ = s.send_to(&pkt_qu, target);
        let _ = s.send_to(&pkt_qm, target);
    }

    let mut acc = MdnsAccumulator::default();
    let mut queried_instances: HashSet<String> = HashSet::new();
    let mut last_reprobe = Instant::now();
    let deadline = Instant::now() + Duration::from_millis(2000);
    let mut buf = [0u8; 4096];

    while Instant::now() < deadline {
        let mut any_packet = false;
        if let Some(ms) = mcast_sock.as_ref() {
            while let Ok((n, src)) = ms.recv_from(&mut buf) {
                any_packet = true;
                let src_v4 = match src {
                    SocketAddr::V4(v4) => Some(*v4.ip()),
                    SocketAddr::V6(_) => None,
                };
                parse_mdns_packet(&buf[..n], src_v4, &mut acc);
            }
        }
        for s in &sender_socks {
            while let Ok((n, src)) = s.recv_from(&mut buf) {
                any_packet = true;
                let src_v4 = match src {
                    SocketAddr::V4(v4) => Some(*v4.ip()),
                    SocketAddr::V6(_) => None,
                };
                parse_mdns_packet(&buf[..n], src_v4, &mut acc);
            }
        }

        // Follow up with SRV+TXT queries for any PTR-only announcements missing details
        for (inst_name, inst) in &acc.instances {
            if (inst.port.is_none() || !inst.txt.contains_key("fn"))
                && queried_instances.insert(inst_name.clone())
            {
                let srv_q = build_mdns_query(inst_name, 33, true);
                let txt_q = build_mdns_query(inst_name, 16, true);
                for s in &sender_socks {
                    let _ = s.send_to(&srv_q, target);
                    let _ = s.send_to(&txt_q, target);
                }
            }
        }

        if last_reprobe.elapsed() >= Duration::from_millis(750)
            && Instant::now() + Duration::from_millis(350) < deadline
        {
            last_reprobe = Instant::now();
            for s in &sender_socks {
                let _ = s.send_to(&pkt_qu, target);
            }
        }

        if !any_packet {
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    acc.into_cast_devices()
}

fn build_mdns_query(name: &str, qtype: u16, unicast_response: bool) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    // DNS Header: id=0, flags=0, qdcount=1, ancount=0, nscount=0, arcount=0
    pkt.extend_from_slice(&[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in name.trim_end_matches('.').split('.') {
        let bytes = label.as_bytes();
        pkt.push(bytes.len() as u8);
        pkt.extend_from_slice(bytes);
    }
    pkt.push(0);
    pkt.extend_from_slice(&qtype.to_be_bytes());
    let qclass: u16 = if unicast_response { 0x8001 } else { 0x0001 };
    pkt.extend_from_slice(&qclass.to_be_bytes());
    pkt
}

#[derive(Default)]
struct MdnsInstance {
    host_name: Option<String>,
    port: Option<u16>,
    txt: HashMap<String, String>,
    fallback_ip: Option<Ipv4Addr>,
}

#[derive(Default)]
struct MdnsAccumulator {
    instances: HashMap<String, MdnsInstance>,
    hosts_a: HashMap<String, Ipv4Addr>,
}

impl MdnsAccumulator {
    fn into_cast_devices(self) -> Vec<CastDevice> {
        let mut out = Vec::new();
        for (inst_name, inst) in self.instances {
            let ip = inst
                .host_name
                .as_ref()
                .and_then(|hn| self.hosts_a.get(&hn.to_ascii_lowercase()).copied())
                .or(inst.fallback_ip);
            let Some(ip) = ip else {
                continue;
            };
            let port = inst.port.unwrap_or(8009);
            let friendly = inst
                .txt
                .get("fn")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| {
                    inst_name
                        .split("._googlecast.")
                        .next()
                        .unwrap_or(&inst_name)
                        .to_string()
                });
            let model = inst
                .txt
                .get("md")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| "Google Cast".to_string());
            let id = inst
                .txt
                .get("id")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|id| format!("cast:{id}"))
                .unwrap_or_else(|| format!("cast:{ip}:{port}"));

            out.push(CastDevice {
                id,
                name: friendly,
                model,
                protocol: CastProtocol::GoogleCast,
                host: ip.to_string(),
                port,
                dlna: None,
                volume_supported: true,
                manual: false,
            });
        }
        out
    }
}

fn parse_mdns_packet(pkt: &[u8], src_ip: Option<Ipv4Addr>, acc: &mut MdnsAccumulator) {
    if pkt.len() < 12 {
        return;
    }
    let qd_count = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let an_count = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    let ns_count = u16::from_be_bytes([pkt[8], pkt[9]]) as usize;
    let ar_count = u16::from_be_bytes([pkt[10], pkt[11]]) as usize;

    let mut pos = 12usize;
    for _ in 0..qd_count {
        let Some((_name, next)) = read_dns_name(pkt, pos) else {
            return;
        };
        if next + 4 > pkt.len() {
            return;
        }
        pos = next + 4;
    }

    let total_rr = an_count + ns_count + ar_count;
    for _ in 0..total_rr {
        let Some((name, next)) = read_dns_name(pkt, pos) else {
            return;
        };
        if next + 10 > pkt.len() {
            return;
        }
        let rtype = u16::from_be_bytes([pkt[next], pkt[next + 1]]);
        let rdlen = u16::from_be_bytes([pkt[next + 8], pkt[next + 9]]) as usize;
        let rdata_start = next + 10;
        let rdata_end = rdata_start + rdlen;
        if rdata_end > pkt.len() {
            return;
        }
        pos = rdata_end;

        let name_lower = name.to_ascii_lowercase();
        match rtype {
            // PTR
            12 if name_lower.contains("_googlecast._tcp.local") => {
                if let Some((target, _)) = read_dns_name(pkt, rdata_start) {
                    let e = acc.instances.entry(target).or_default();
                    if e.fallback_ip.is_none() {
                        e.fallback_ip = src_ip;
                    }
                }
            }
            // SRV
            33 if name_lower.contains("_googlecast._tcp.local") && rdlen >= 6 => {
                let port = u16::from_be_bytes([pkt[rdata_start + 4], pkt[rdata_start + 5]]);
                if let Some((target, _)) = read_dns_name(pkt, rdata_start + 6) {
                    let e = acc.instances.entry(name).or_default();
                    e.host_name = Some(target);
                    e.port = Some(port);
                    if e.fallback_ip.is_none() {
                        e.fallback_ip = src_ip;
                    }
                }
            }
            // TXT
            16 if name_lower.contains("_googlecast._tcp.local") => {
                let e = acc.instances.entry(name).or_default();
                let mut tpos = rdata_start;
                while tpos < rdata_end {
                    let slen = pkt[tpos] as usize;
                    tpos += 1;
                    if tpos + slen > rdata_end {
                        break;
                    }
                    if let Ok(kv) = std::str::from_utf8(&pkt[tpos..tpos + slen])
                        && let Some((k, v)) = kv.split_once('=')
                    {
                        e.txt.insert(k.to_string(), v.to_string());
                    }
                    tpos += slen;
                }
            }
            // A
            1 if rdlen == 4 => {
                let ip = Ipv4Addr::new(
                    pkt[rdata_start],
                    pkt[rdata_start + 1],
                    pkt[rdata_start + 2],
                    pkt[rdata_start + 3],
                );
                acc.hosts_a.insert(name_lower, ip);
            }
            _ => {}
        }
    }
}

fn read_dns_name(pkt: &[u8], start: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut pos = start;
    let mut end_pos = None;
    let mut jumps = 0usize;

    loop {
        if pos >= pkt.len() || jumps > 16 {
            return None;
        }
        let len = pkt[pos];
        if len == 0 {
            if end_pos.is_none() {
                end_pos = Some(pos + 1);
            }
            break;
        }
        if (len & 0xC0) == 0xC0 {
            if pos + 1 >= pkt.len() {
                return None;
            }
            if end_pos.is_none() {
                end_pos = Some(pos + 2);
            }
            let ptr = (((len & 0x3F) as usize) << 8) | (pkt[pos + 1] as usize);
            pos = ptr;
            jumps += 1;
            continue;
        }
        let label_start = pos + 1;
        let label_end = label_start + (len as usize);
        if label_end > pkt.len() {
            return None;
        }
        let s = std::str::from_utf8(&pkt[label_start..label_end]).ok()?;
        labels.push(s.to_string());
        pos = label_end;
    }

    Some((labels.join("."), end_pos.unwrap_or(pos)))
}

fn discover_dlna_renderers(saved: &[SavedCastDevice]) -> Vec<CastDevice> {
    let ifaces = local_ipv4_addrs();
    let mut socks = Vec::new();
    for &iface in &ifaces {
        if let Some(sock) = bind_lan_sender_socket(iface) {
            let searches = [
                build_ssdp_msearch("urn:schemas-upnp-org:device:MediaRenderer:1"),
                build_ssdp_msearch("urn:schemas-upnp-org:service:AVTransport:1"),
            ];
            for search in &searches {
                let _ = sock.send_to(search.as_bytes(), SocketAddrV4::new(SSDP_ADDR, SSDP_PORT));
                if let Some(gw) = default_gateway_ipv4(iface) {
                    let _ = sock.send_to(search.as_bytes(), SocketAddrV4::new(gw, SSDP_PORT));
                }
                for dev in saved {
                    if dev.protocol == CastProtocol::Dlna
                        && let Ok(ip) = dev.endpoint.parse::<Ipv4Addr>()
                    {
                        let _ = sock.send_to(search.as_bytes(), SocketAddrV4::new(ip, SSDP_PORT));
                    }
                }
            }
            socks.push(sock);
        }
    }
    if socks.is_empty() {
        return Vec::new();
    }

    let mut locations = HashSet::new();
    let deadline = Instant::now() + Duration::from_millis(2200);
    let mut buf = [0u8; 4096];
    while Instant::now() < deadline {
        let mut any = false;
        for sock in &socks {
            while let Ok((n, _)) = sock.recv_from(&mut buf) {
                any = true;
                if let Ok(text) = std::str::from_utf8(&buf[..n])
                    && let Some(loc) = parse_ssdp_location(text)
                {
                    locations.insert(loc);
                }
            }
        }
        if !any {
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    let mut devices = Vec::new();
    for loc in locations {
        if let Some(dev) = fetch_dlna_renderer_from_location(&loc, false) {
            devices.push(dev);
        }
    }
    for dev in saved {
        if dev.protocol == CastProtocol::Dlna
            && (dev.endpoint.starts_with("http://") || dev.endpoint.starts_with("https://"))
            && !devices.iter().any(|d| d.id == dev.id)
            && let Some(found) = fetch_dlna_renderer_from_location(&dev.endpoint, true)
        {
            devices.push(found);
        }
    }
    devices
}

fn ssdp_unicast_probe(host: &str) -> Option<String> {
    let local_ip = primary_local_ipv4();
    let sock = UdpSocket::bind((local_ip, 0)).ok()?;
    let _ = sock.set_read_timeout(Some(Duration::from_millis(1200)));
    let addr = resolve_first_addr(&format!("{host}:{SSDP_PORT}"))?;
    let search = build_ssdp_msearch("urn:schemas-upnp-org:device:MediaRenderer:1");
    let _ = sock.send_to(search.as_bytes(), addr);
    let mut buf = [0u8; 4096];
    for _ in 0..4 {
        let Ok((n, _)) = sock.recv_from(&mut buf) else {
            break;
        };
        if let Ok(text) = std::str::from_utf8(&buf[..n])
            && let Some(loc) = parse_ssdp_location(text)
        {
            return Some(loc);
        }
    }
    None
}

fn build_ssdp_msearch(st: &str) -> String {
    format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {SSDP_ADDR}:{SSDP_PORT}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n"
    )
}

fn parse_ssdp_location(raw: &str) -> Option<String> {
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("location")
        {
            let loc = v.trim();
            if !loc.is_empty() {
                return Some(loc.to_string());
            }
        }
    }
    None
}

fn fetch_dlna_renderer_from_location(location: &str, manual: bool) -> Option<CastDevice> {
    let cfg = ureq::config::Config::builder()
        .timeout_global(Some(Duration::from_millis(2500)))
        .build();
    let agent = ureq::Agent::new_with_config(cfg);
    let resp = agent.get(location).call().ok()?;
    let xml = resp.into_body().read_to_string().ok()?;
    parse_dlna_device_xml(location, &xml, manual)
}

fn parse_dlna_device_xml(location: &str, xml: &str, manual: bool) -> Option<CastDevice> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let mut friendly_name = None;
    let mut model_name = None;
    let mut udn = None;
    let mut url_base = None;

    let mut av_transport_ctrl = None;
    let mut av_transport_type = None;
    let mut rendering_ctrl = None;
    let mut rendering_type = None;

    for node in doc.descendants() {
        match node.tag_name().name() {
            "URLBase" if url_base.is_none() => {
                url_base = node.text().map(|t| t.trim().to_string());
            }
            "friendlyName" if friendly_name.is_none() => {
                friendly_name = node.text().map(|t| t.trim().to_string());
            }
            "modelName" if model_name.is_none() => {
                model_name = node.text().map(|t| t.trim().to_string());
            }
            "UDN" if udn.is_none() => {
                udn = node.text().map(|t| t.trim().to_string());
            }
            "service" => {
                let mut stype = None;
                let mut ctrl = None;
                for ch in node.children() {
                    match ch.tag_name().name() {
                        "serviceType" => stype = ch.text().map(|t| t.trim().to_string()),
                        "controlURL" => ctrl = ch.text().map(|t| t.trim().to_string()),
                        _ => {}
                    }
                }
                if let (Some(st), Some(cu)) = (stype, ctrl) {
                    if st.contains(":service:AVTransport:") && av_transport_ctrl.is_none() {
                        av_transport_type = Some(st);
                        av_transport_ctrl = Some(cu);
                    } else if st.contains(":service:RenderingControl:") && rendering_ctrl.is_none()
                    {
                        rendering_type = Some(st);
                        rendering_ctrl = Some(cu);
                    }
                }
            }
            _ => {}
        }
    }

    let av_rel = av_transport_ctrl?;
    let base = url_base.as_deref().unwrap_or(location);
    let av_url = resolve_url(base, &av_rel);
    let rc_url = rendering_ctrl.as_deref().map(|r| resolve_url(base, r));

    let (host, port) = extract_host_and_port(location);
    let id = udn
        .map(|u| format!("dlna:{u}"))
        .unwrap_or_else(|| format!("dlna:{location}"));
    let name = friendly_name
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("DLNA ({host})"));
    let model = model_name
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "DLNA Renderer".to_string());

    let volume_supported = rc_url.is_some();
    Some(CastDevice {
        id,
        name,
        model,
        protocol: CastProtocol::Dlna,
        host,
        port,
        dlna: Some(DlnaEndpoints {
            location: location.to_string(),
            av_transport_url: av_url,
            av_transport_type: av_transport_type
                .unwrap_or_else(|| "urn:schemas-upnp-org:service:AVTransport:1".into()),
            rendering_control_url: rc_url,
            rendering_control_type: rendering_type
                .unwrap_or_else(|| "urn:schemas-upnp-org:service:RenderingControl:1".into()),
        }),
        volume_supported,
        manual,
    })
}

fn extract_host_and_port(url: &str) -> (String, u16) {
    let stripped = url
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://");
    let authority = stripped.split('/').next().unwrap_or(stripped);
    if let Some((h, p)) = authority.rsplit_once(':')
        && let Ok(port) = p.parse::<u16>()
    {
        return (h.to_string(), port);
    }
    (authority.to_string(), 80)
}

fn resolve_url(base: &str, rel: &str) -> String {
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    let scheme_end = base.find("://").map(|i| i + 3).unwrap_or(0);
    let origin_end = base[scheme_end..]
        .find('/')
        .map(|i| scheme_end + i)
        .unwrap_or(base.len());
    let origin = &base[..origin_end];
    if rel.starts_with('/') {
        format!("{origin}{rel}")
    } else {
        let dir_end = base
            .rfind('/')
            .filter(|&i| i >= scheme_end)
            .unwrap_or(base.len());
        format!("{}/{rel}", &base[..dir_end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ssdp_location_header_case_insensitively() {
        let raw = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nlocation: http://192.168.1.42:1400/xml/device_description.xml\r\nST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";
        assert_eq!(
            parse_ssdp_location(raw).as_deref(),
            Some("http://192.168.1.42:1400/xml/device_description.xml")
        );
    }

    #[test]
    fn parses_dlna_renderer_description_xml() {
        let xml = r#"<?xml version="1.0"?>
<root xmlns="urn:schemas-upnp-org:device-1-0">
  <device>
    <deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>
    <friendlyName>Denon AVR-X2700H</friendlyName>
    <modelName>AVR-X2700H</modelName>
    <UDN>uuid:abc-123</UDN>
    <serviceList>
      <service>
        <serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType>
        <controlURL>/AVTransport/ctrl</controlURL>
      </service>
      <service>
        <serviceType>urn:schemas-upnp-org:service:RenderingControl:1</serviceType>
        <controlURL>/RenderingControl/ctrl</controlURL>
      </service>
    </serviceList>
  </device>
</root>"#;
        let dev = parse_dlna_device_xml("http://192.168.1.42:8080/desc.xml", xml, false).unwrap();
        assert_eq!(dev.name, "Denon AVR-X2700H");
        assert_eq!(dev.host, "192.168.1.42");
        assert_eq!(dev.port, 8080);
        let dlna = dev.dlna.unwrap();
        assert_eq!(
            dlna.av_transport_url,
            "http://192.168.1.42:8080/AVTransport/ctrl"
        );
        assert_eq!(
            dlna.rendering_control_url.as_deref(),
            Some("http://192.168.1.42:8080/RenderingControl/ctrl")
        );
    }

    #[test]
    fn parses_mdns_google_cast_response_with_name_compression() {
        // Minimal DNS packet with 1 PTR + 1 SRV + 1 TXT + 1 A record for _googlecast._tcp.local
        let mut pkt = vec![
            0x00, 0x00, // ID
            0x84, 0x00, // Flags: response, authoritative
            0x00, 0x00, // QDCOUNT
            0x00, 0x04, // ANCOUNT = 4
            0x00, 0x00, 0x00, 0x00,
        ];
        // Offset 12: _googlecast._tcp.local\0
        let svc_off = pkt.len();
        pkt.extend_from_slice(b"\x0b_googlecast\x04_tcp\x05local\x00");
        // PTR -> Living._googlecast._tcp.local
        pkt.extend_from_slice(&12u16.to_be_bytes());
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        let inst_off = pkt.len() + 2;
        let ptr_rdata_len = 1 + 6 + 2; // "\x06Living" + pointer to svc_off
        pkt.extend_from_slice(&(ptr_rdata_len as u16).to_be_bytes());
        pkt.extend_from_slice(b"\x06Living");
        pkt.extend_from_slice(&((0xC000 | svc_off) as u16).to_be_bytes());

        // SRV for inst_off -> nest.local:8009
        pkt.extend_from_slice(&((0xC000 | inst_off) as u16).to_be_bytes());
        pkt.extend_from_slice(&33u16.to_be_bytes());
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        let srv_rdata_start = pkt.len() + 2;
        pkt.extend_from_slice(&(6u16 + 12u16).to_be_bytes());
        pkt.extend_from_slice(&0u16.to_be_bytes());
        pkt.extend_from_slice(&0u16.to_be_bytes());
        pkt.extend_from_slice(&8009u16.to_be_bytes());
        let host_off = pkt.len();
        assert_eq!(host_off, srv_rdata_start + 6);
        pkt.extend_from_slice(b"\x04nest\x05local\x00");

        // TXT for inst_off: fn=Living Room TV, md=Google TV, id=deadbeef
        pkt.extend_from_slice(&((0xC000 | inst_off) as u16).to_be_bytes());
        pkt.extend_from_slice(&16u16.to_be_bytes());
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        let txt1 = b"fn=Living Room TV";
        let txt2 = b"md=Google TV";
        let txt3 = b"id=deadbeef";
        let rdlen = (1 + txt1.len() + 1 + txt2.len() + 1 + txt3.len()) as u16;
        pkt.extend_from_slice(&rdlen.to_be_bytes());
        for t in [txt1.as_slice(), txt2.as_slice(), txt3.as_slice()] {
            pkt.push(t.len() as u8);
            pkt.extend_from_slice(t);
        }

        // A for host_off: 192.168.1.50
        pkt.extend_from_slice(&((0xC000 | host_off) as u16).to_be_bytes());
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        pkt.extend_from_slice(&4u16.to_be_bytes());
        pkt.extend_from_slice(&[192, 168, 1, 50]);

        let mut acc = MdnsAccumulator::default();
        parse_mdns_packet(&pkt, None, &mut acc);
        let devs = acc.into_cast_devices();
        assert_eq!(devs.len(), 1);
        assert_eq!(devs[0].name, "Living Room TV");
        assert_eq!(devs[0].model, "Google TV");
        assert_eq!(devs[0].id, "cast:deadbeef");
        assert_eq!(devs[0].host, "192.168.1.50");
        assert_eq!(devs[0].port, 8009);
    }

    #[test]
    fn parses_avahi_browse_machine_output_and_prefers_ipv4() {
        let sample = "\
+;enp7s0;IPv6;Tv-Hub-Mini-0f73d;_googlecast._tcp;local
+;enp7s0;IPv4;Chromecast-1795;_googlecast._tcp;local
=;enp7s0;IPv6;Tv-Hub-Mini-0f73d;_googlecast._tcp;local;hub.local;fd00::1234;8009;\"id=0f73d\" \"md=Tv Hub Mini\" \"fn=VardagsrumsLars\"
=;enp7s0;IPv4;Chromecast-1795;_googlecast._tcp;local;cc.local;192.168.0.100;8009;\"id=1795\" \"md=Chromecast\" \"fn=Sovrum \"
=;enp7s0;IPv4;Tv-Hub-Mini-0f73d;_googlecast._tcp;local;hub.local;192.168.0.103;8009;\"id=0f73d\" \"md=Tv Hub Mini\" \"fn=VardagsrumsLars\"
";
        let devs = parse_avahi_browse_output(sample);
        assert_eq!(devs.len(), 2);
        assert_eq!(devs[0].name, "Sovrum");
        assert_eq!(devs[0].host, "192.168.0.100");
        assert_eq!(devs[1].name, "VardagsrumsLars");
        assert_eq!(devs[1].host, "192.168.0.103");
        assert_eq!(devs[1].model, "Tv Hub Mini");
    }

    #[test]
    fn parses_proc_net_fib_trie_lan_addresses() {
        let sample = "\
Main:
  +-- 192.168.0.0/24 2 0 2
     +-- 192.168.0.110/32 0 0 0
Local:
  +-- 127.0.0.0/8 2 0 2
     |-- 127.0.0.1
        /32 host LOCAL
  +-- 192.168.0.0/24 2 0 2
     |-- 192.168.0.110
        /32 host LOCAL
     |-- 169.254.1.2
        /32 host LOCAL
";
        assert_eq!(
            parse_proc_net_fib_trie(sample),
            vec![Ipv4Addr::new(192, 168, 0, 110)]
        );
    }
}
