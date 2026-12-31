use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use crate::cast::{CastDevice, DlnaEndpoints};
use crate::models::{CastProtocol, SavedCastDevice};

const MDNS_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;
const SSDP_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SSDP_PORT: u16 = 1900;

pub fn discover_lan_devices(saved: &[SavedCastDevice]) -> Vec<CastDevice> {
    let mdns_handle = std::thread::spawn(discover_google_cast);
    let saved_clone = saved.to_vec();
    let dlna_handle = std::thread::spawn(move || discover_dlna_renderers(&saved_clone));

    let mut out = mdns_handle.join().unwrap_or_default();
    let dlna = dlna_handle.join().unwrap_or_default();
    out.extend(dlna);

    // Probe any saved manual Google Cast devices that didn't answer multicast
    for dev in saved {
        if dev.protocol == CastProtocol::GoogleCast
            && !out.iter().any(|d| d.id == dev.id || d.host == dev.endpoint)
            && let Ok(found) = probe_manual_device(&dev.endpoint, Some(CastProtocol::GoogleCast))
        {
            out.push(CastDevice {
                manual: true,
                ..found
            });
        }
    }

    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.host.cmp(&b.host))
    });
    dedup_devices(out)
}

fn dedup_devices(devices: Vec<CastDevice>) -> Vec<CastDevice> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(devices.len());
    for d in devices {
        if seen.insert(d.id.clone()) {
            out.push(d);
        }
    }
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

fn discover_google_cast() -> Vec<CastDevice> {
    let local_ip = primary_local_ipv4();
    let Ok(sock) = UdpSocket::bind((local_ip, 0)) else {
        return Vec::new();
    };
    let _ = sock.set_multicast_loop_v4(false);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));

    let pkt_qm = build_mdns_ptr_query("_googlecast._tcp.local", true);
    let pkt_multicast = build_mdns_ptr_query("_googlecast._tcp.local", false);
    let target = SocketAddrV4::new(MDNS_ADDR, MDNS_PORT);
    let _ = sock.send_to(&pkt_qm, target);
    let _ = sock.send_to(&pkt_multicast, target);

    let mut acc = MdnsAccumulator::default();
    let deadline = Instant::now() + Duration::from_millis(1800);
    let mut buf = [0u8; 4096];
    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, src)) => {
                let src_v4 = match src {
                    SocketAddr::V4(v4) => Some(*v4.ip()),
                    SocketAddr::V6(_) => None,
                };
                parse_mdns_packet(&buf[..n], src_v4, &mut acc);
            }
            Err(_) => {
                if Instant::now() + Duration::from_millis(700) < deadline {
                    let _ = sock.send_to(&pkt_qm, target);
                }
            }
        }
    }
    acc.into_cast_devices()
}

fn build_mdns_ptr_query(service: &str, unicast_response: bool) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    // DNS Header: id=0, flags=0, qdcount=1, ancount=0, nscount=0, arcount=0
    pkt.extend_from_slice(&[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in service.trim_end_matches('.').split('.') {
        let bytes = label.as_bytes();
        pkt.push(bytes.len() as u8);
        pkt.extend_from_slice(bytes);
    }
    pkt.push(0);
    pkt.extend_from_slice(&12u16.to_be_bytes()); // QTYPE = PTR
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
                .filter(|s| !s.trim().is_empty())
                .cloned()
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
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| "Google Cast".to_string());
            let id = inst
                .txt
                .get("id")
                .filter(|s| !s.trim().is_empty())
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
    let local_ip = primary_local_ipv4();
    let Ok(sock) = UdpSocket::bind((local_ip, 0)) else {
        return Vec::new();
    };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));

    let search = build_ssdp_msearch("urn:schemas-upnp-org:device:MediaRenderer:1");
    let _ = sock.send_to(search.as_bytes(), SocketAddrV4::new(SSDP_ADDR, SSDP_PORT));
    if let Some(gw) = default_gateway_ipv4(local_ip) {
        let _ = sock.send_to(search.as_bytes(), SocketAddrV4::new(gw, SSDP_PORT));
    }
    for dev in saved {
        if dev.protocol == CastProtocol::Dlna
            && let Ok(ip) = dev.endpoint.parse::<Ipv4Addr>()
        {
            let _ = sock.send_to(search.as_bytes(), SocketAddrV4::new(ip, SSDP_PORT));
        }
    }

    let mut locations = HashSet::new();
    let deadline = Instant::now() + Duration::from_millis(1600);
    let mut buf = [0u8; 4096];
    while Instant::now() < deadline {
        if let Ok((n, _)) = sock.recv_from(&mut buf)
            && let Ok(text) = std::str::from_utf8(&buf[..n])
            && let Some(loc) = parse_ssdp_location(text)
        {
            locations.insert(loc);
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
}
