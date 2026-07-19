use mdns_sd::{ServiceDaemon, ServiceInfo};

/// DNS-SD service type devices browse for. Anything advertising this on the
/// LAN is treated by firmware as "the clicker broker", so devices find the
/// desktop app by role rather than by a hardcoded hostname or IP.
const SERVICE_TYPE: &str = "_clicker-mqtt._tcp.local.";
const INSTANCE_NAME: &str = "clicker-broker";
const HOST_NAME: &str = "clicker-broker.local.";

/// Holds the running mDNS daemon. Dropping it un-advertises the service, so it
/// is kept alive for the whole app lifetime via Tauri's managed state.
pub struct Discovery {
    _daemon: ServiceDaemon,
}

/// Advertises the embedded MQTT broker over mDNS/DNS-SD on the given port.
///
/// `enable_addr_auto()` makes the daemon detect the machine's current IP(s) and
/// keep the advertisement updated as interfaces come and go — so a DHCP address
/// change (or switching Wi-Fi networks) is handled without any reconfiguration.
pub fn advertise_broker(port: u16) -> Result<Discovery, Box<dyn std::error::Error>> {
    let daemon = ServiceDaemon::new()?;
    let service = ServiceInfo::new(
        SERVICE_TYPE,
        INSTANCE_NAME,
        HOST_NAME,
        "",
        port,
        &[("path", "/")][..],
    )?
    .enable_addr_auto();

    daemon.register(service)?;
    Ok(Discovery { _daemon: daemon })
}
