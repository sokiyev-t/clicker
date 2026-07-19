use mdns_sd::{ServiceDaemon, ServiceInfo};

/// DNS-SD service type devices browse for. Every desktop app advertises this;
/// they're told apart by the per-instance name and the `devices` TXT record.
const SERVICE_TYPE: &str = "_clicker-mqtt._tcp.local.";

/// Holds the running mDNS daemon plus this app's identity, so the advertisement
/// can be re-published whenever the set of owned (selected) devices changes.
/// Dropping it un-advertises the service, so it lives for the whole app.
pub struct Discovery {
    daemon: ServiceDaemon,
    instance_id: String,
    port: u16,
}

impl Discovery {
    fn instance_name(&self) -> String {
        format!("clicker-{}", self.instance_id)
    }
    fn host_name(&self) -> String {
        // Unique per app so two instances on one LAN don't collide on the A record.
        format!("clicker-{}.local.", self.instance_id)
    }

    fn build_service(&self, owned: &[String]) -> Result<ServiceInfo, Box<dyn std::error::Error>> {
        // `devices` lists the IDs this app owns; a device connects only to the
        // app whose list contains its own ID. `id` identifies the app instance.
        let devices = owned.join(",");
        let props: [(&str, &str); 2] = [("id", &self.instance_id), ("devices", &devices)];
        let info = ServiceInfo::new(
            SERVICE_TYPE,
            &self.instance_name(),
            &self.host_name(),
            "",
            self.port,
            &props[..],
        )?
        .enable_addr_auto();
        Ok(info)
    }

    /// Re-publishes the advertisement with a new owned-device list. Called when
    /// the user changes which devices are selected.
    pub fn update_owned(&self, owned: &[String]) {
        match self.build_service(owned) {
            Ok(info) => {
                if let Err(e) = self.daemon.register(info) {
                    eprintln!("mDNS re-register failed: {e:?}");
                }
            }
            Err(e) => eprintln!("mDNS service build failed: {e:?}"),
        }
    }
}

/// Advertises the embedded MQTT broker over mDNS/DNS-SD, tagged with this app's
/// instance ID and the list of devices it owns. `enable_addr_auto()` keeps the
/// advertised IP current across DHCP / network changes.
pub fn advertise_broker(
    port: u16,
    instance_id: String,
    owned: &[String],
) -> Result<Discovery, Box<dyn std::error::Error>> {
    let daemon = ServiceDaemon::new()?;
    let discovery = Discovery {
        daemon,
        instance_id,
        port,
    };
    let info = discovery.build_service(owned)?;
    discovery.daemon.register(info)?;
    Ok(discovery)
}
