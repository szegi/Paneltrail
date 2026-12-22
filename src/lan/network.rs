//! Where this computer is in the home network, and the code to point a camera at.

use std::net::{IpAddr, Ipv4Addr};

/// The addresses of this computer that only the home network can reach.
pub(super) fn home_addresses() -> Vec<Ipv4Addr> {
    let mut found = adapters();
    if found.is_empty() {
        found.extend(way_out());
    }
    found.retain(|ip| is_home(IpAddr::V4(*ip)));
    found.dedup();
    found
}

/// Whether an address belongs to a home network and not to the internet.
pub(super) fn is_home(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(_) => false,
    }
}

/// The address used on the way to the rest of the world. Nothing is sent to find it.
fn way_out() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    }
}

/// Cable before Wi-Fi. A VPN, which other devices cannot reach, and networks of virtual
/// machines are left out.
#[cfg(windows)]
fn adapters() -> Vec<Ipv4Addr> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_INCLUDE_GATEWAYS, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    const CABLE: u32 = 6;
    const WIFI: u32 = 71;

    // In units of eight bytes, as the records in it have to lie.
    let mut room = vec![0u64; 8 * 1024];
    let mut size = (room.len() * 8) as u32;
    let first = room.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    let family = u32::from(AF_INET.0);
    // SAFETY: `first` points to `size` bytes that may be written.
    let failed = unsafe {
        GetAdaptersAddresses(
            family,
            GAA_FLAG_INCLUDE_GATEWAYS,
            None,
            Some(first),
            &mut size,
        )
    };
    if failed != 0 {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut next = first.cast_const();
    // SAFETY: the system filled the list in, and it lives as long as `room`.
    while let Some(adapter) = unsafe { next.as_ref() } {
        next = adapter.Next;
        let fits = adapter.OperStatus == IfOperStatusUp
            && matches!(adapter.IfType, CABLE | WIFI)
            && !adapter.FirstGatewayAddress.is_null();
        // SAFETY: as above; only IPv4 was asked for, so the address is one of those.
        let address = unsafe { adapter.FirstUnicastAddress.as_ref() };
        if let Some(address) = address.filter(|_| fits) {
            let socket = address.Address.lpSockaddr.cast::<SOCKADDR_IN>();
            // SAFETY: as above.
            if let Some(socket) = unsafe { socket.as_ref() } {
                // SAFETY: every reading of these four bytes is valid.
                let ip = unsafe { socket.sin_addr.S_un.S_addr };
                found.push((adapter.IfType, Ipv4Addr::from(ip.to_ne_bytes())));
            }
        }
    }
    found.sort();
    found.into_iter().map(|(_, ip)| ip).collect()
}

#[cfg(not(windows))]
fn adapters() -> Vec<Ipv4Addr> {
    Vec::new()
}

pub(super) fn qr_image(text: &str) -> Option<egui::ColorImage> {
    const MARGIN: i32 = 4;
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let side = code.size() + 2 * MARGIN;
    let pixels = (0..side * side).map(|i| {
        if code.get_module(i % side - MARGIN, i / side - MARGIN) {
            egui::Color32::BLACK
        } else {
            egui::Color32::WHITE
        }
    });
    Some(egui::ColorImage::new([side as usize; 2], pixels.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_internet_is_not_home() {
        for home in ["192.168.1.5", "10.0.0.2", "172.16.4.4", "127.0.0.1"] {
            assert!(is_home(home.parse().unwrap()), "{home}");
        }
        for away in ["8.8.8.8", "172.32.0.1", "0.0.0.0", "2001:db8::1"] {
            assert!(!is_home(away.parse().unwrap()), "{away}");
        }
    }

    #[test]
    fn the_code_has_a_white_margin() {
        let image = qr_image("http://192.168.1.5:8420/#k=0123456789abcdef").unwrap();
        assert_eq!(image.size[0], image.size[1]);
        assert_eq!(image.pixels[0], egui::Color32::WHITE);
        assert!(image.pixels.contains(&egui::Color32::BLACK));
    }
}
