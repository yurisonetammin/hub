//! Explicitly enabled workbench gateway. Desktop settings are local-only.

mod api;
mod auth;
mod cert;
mod http;
mod relay;
mod server;
#[cfg(test)]
mod server_tests;
mod ssh;
mod views;
mod websocket;

use std::{net::Ipv4Addr, sync::Mutex};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::workspace::{managed::Service, Store};

#[derive(Default)]
pub(super) struct Manager {
    running: Mutex<Option<server::Running>>,
    relay: relay::Client,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Action {
    Status,
    Start {
        #[serde(default)]
        lan: bool,
        address: Option<Ipv4Addr>,
        port: Option<u16>,
    },
    Stop,
    Risk {
        allow: bool,
    },
    Issue,
    Revoke {
        device: Option<String>,
    },
    Hosts,
    AddHost {
        id: Option<String>,
        name: String,
        target: String,
        port: Option<u16>,
    },
    DeleteHost {
        id: String,
    },
    TestHost {
        id: String,
    },
    InspectHost {
        id: String,
        path: String,
    },
    BindProject {
        room: String,
        host: Option<String>,
        path: Option<String>,
    },
    Relay {
        action: relay::Action,
    },
}

pub(super) fn command(
    store: &Store,
    service: &Service,
    manager: &Manager,
    hud: Option<&hud_core::HudStateManager>,
    action: Action,
) -> Result<Value, String> {
    match action {
        Action::Start { lan, address, port } => manager.start(store, service, hud.cloned(), lan, address, port),
        Action::Stop => manager.stop(store),
        Action::Status => manager.status(store),
        Action::Risk { allow } => {
            let guard = manager.running.lock().map_err(|error| error.to_string())?;
            let running = guard.as_ref().ok_or("Enable the gateway first.")?;
            running.set_risk(allow);
            running.status()
        }
        Action::Issue => {
            let guard = manager.running.lock().map_err(|error| error.to_string())?;
            guard.as_ref().ok_or("Enable the gateway first.")?.issue()
        }
        Action::Revoke { device } => {
            let guard = manager.running.lock().map_err(|error| error.to_string())?;
            if let Some(running) = guard.as_ref() {
                running.gate().revoke(store, device.as_deref())?;
                running.status()
            } else {
                auth::Gate::load(store, String::new())?.revoke(store, device.as_deref())?;
                status_off(store)
            }
        }
        Action::Hosts => ssh::list(store),
        Action::AddHost {
            id,
            name,
            target,
            port,
        } => ssh::save(store, id.as_deref(), &name, &target, port.unwrap_or(22)),
        Action::DeleteHost { id } => ssh::delete(store, &id),
        Action::TestHost { id } => ssh::test(store, &id),
        Action::InspectHost { id, path } => ssh::inspect(store, &id, &path),
        Action::BindProject { room, host, path } => ssh::bind(store, &room, host.as_deref(), path.as_deref()),
        Action::Relay { action } => manager.relay.command(store, action),
    }
}

fn status_off(store: &Store) -> Result<Value, String> {
    Ok(json!({"enabled":false,"bind":"127.0.0.1","allowHighRisk":false,
        "devices":auth::Gate::load(store,String::new())?.devices()?}))
}

impl Manager {
    fn status(&self, store: &Store) -> Result<Value, String> {
        let guard = self.running.lock().map_err(|error| error.to_string())?;
        guard
            .as_ref()
            .map_or_else(|| status_off(store), server::Running::status)
    }

    fn start(
        &self,
        store: &Store,
        service: &Service,
        hud: Option<hud_core::HudStateManager>,
        lan: bool,
        ip: Option<Ipv4Addr>,
        port: Option<u16>,
    ) -> Result<Value, String> {
        let ip = bind_address(lan, ip)?;
        let mut guard = self.running.lock().map_err(|error| error.to_string())?;
        if guard.is_some() {
            return Err("Stop the gateway before changing its listener.".into());
        }
        let running = server::start(store, service, hud, ip, port.unwrap_or(0))?;
        let result = running.status()?;
        *guard = Some(running);
        Ok(result)
    }

    fn stop(&self, store: &Store) -> Result<Value, String> {
        let mut guard = self.running.lock().map_err(|error| error.to_string())?;
        drop(guard.take());
        status_off(store)
    }
}

fn bind_address(lan: bool, address: Option<Ipv4Addr>) -> Result<Ipv4Addr, String> {
    if !lan {
        return Ok(Ipv4Addr::LOCALHOST);
    }
    let ip = address.ok_or("Select an IPv4 interface for LAN access.")?;
    let first = ip.octets()[0];
    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_broadcast()
        || first == 0
        || first >= 240
    {
        return Err("Select a specific unicast IPv4 interface for LAN access.".into());
    }
    Ok(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_defaults_to_loopback_and_lan_never_accepts_a_wildcard() {
        assert_eq!(bind_address(false, None).unwrap(), Ipv4Addr::LOCALHOST);
        assert_eq!(
            bind_address(false, Some(Ipv4Addr::UNSPECIFIED)).unwrap(),
            Ipv4Addr::LOCALHOST
        );
        assert!(bind_address(true, None).is_err());
        assert!(bind_address(true, Some(Ipv4Addr::UNSPECIFIED)).is_err());
        assert!(bind_address(true, Some(Ipv4Addr::new(239, 1, 2, 3))).is_err());
        assert!(bind_address(true, Some(Ipv4Addr::new(192, 168, 1, 20))).is_ok());
    }
}
