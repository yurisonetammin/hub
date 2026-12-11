use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use serde_json::{json, Value};
use tokio::sync::broadcast;

use super::{auth::Gate, cert, http};
use crate::workspace::{
    events::{Bus, Subscription},
    managed::Service,
    Store,
};

const MAX_CONNECTIONS: usize = 32;
pub(super) type Transport = rustls::StreamOwned<rustls::ServerConnection, TcpStream>;

pub(super) struct Context {
    pub store: Store,
    pub service: Service,
    pub hud: Option<hud_core::HudStateManager>,
    pub bus: Arc<Bus>,
    pub changes: broadcast::Sender<()>,
    pub gate: Arc<Gate>,
    pub running: AtomicBool,
    pub risk: AtomicBool,
    pub origin: String,
    pub host: String,
    pub epoch: String,
    pub pem: String,
    pub trust_fingerprint: String,
}

pub(super) struct Running {
    context: Arc<Context>,
    _sink: Subscription,
    listener: Option<JoinHandle<()>>,
}

pub(super) fn start(store: &Store, service: &Service, hud: Option<hud_core::HudStateManager>, ip: Ipv4Addr, port: u16) -> Result<Running, String> {
    let hooks = store.1.get().ok_or("The workbench runtime is unavailable.")?;
    let bus = Arc::clone(&hooks.bus);
    let listener = TcpListener::bind(SocketAddrV4::new(ip, port)).map_err(|error| error.to_string())?;
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let host = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .to_string();
    let data = store
        .0
        .parent()
        .ok_or("The workbench data directory is unavailable.")?;
    let identity = cert::load(data, ip)?;
    let (changes, _) = broadcast::channel(128);
    let live = changes.clone();
    let sink = bus.subscribe(Arc::new(move |_| {
        let _ = live.send(());
    }));
    let context = Arc::new(Context {
        store: store.clone(),
        service: service.clone(),
        hud,
        bus,
        changes,
        gate: Arc::new(Gate::load(store, identity.fingerprint)?),
        running: AtomicBool::new(true),
        risk: AtomicBool::new(false),
        origin: format!("https://{host}"),
        host,
        epoch: uuid::Uuid::new_v4().to_string(),
        pem: identity.pem,
        trust_fingerprint: identity.trust_fingerprint,
    });
    let shared = Arc::clone(&context);
    let worker = thread::Builder::new()
        .name("workspace-https".into())
        .spawn(move || {
            let visitors = Arc::new(AtomicUsize::new(0));
            while shared.running.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) if visitors.load(Ordering::Acquire) < MAX_CONNECTIONS => {
                        visitors.fetch_add(1, Ordering::AcqRel);
                        let lease = Lease(Arc::clone(&visitors));
                        let context = Arc::clone(&shared);
                        let tls = Arc::clone(&identity.tls);
                        let _ = thread::Builder::new()
                            .name("workspace-https-client".into())
                            .spawn(move || {
                                let _lease = lease;
                                // Winsock can inherit the listener's nonblocking mode on accept.
                                if stream.set_nonblocking(false).is_err() {
                                    return;
                                }
                                if let Ok(session) = rustls::ServerConnection::new(tls) {
                                    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                                    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
                                    let mut stream = Transport::new(session, stream);
                                    let _ = http::serve(&context, &mut stream);
                                    stream.conn.send_close_notify();
                                    let _ = std::io::Write::flush(&mut stream);
                                }
                            });
                    }
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(25))
                    }
                    Err(_) => break,
                }
            }
            shared.running.store(false, Ordering::Release);
            shared.gate.close();
        })
        .map_err(|error| error.to_string())?;
    Ok(Running {
        context,
        _sink: sink,
        listener: Some(worker),
    })
}

struct Lease(Arc<AtomicUsize>);

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Running {
    pub fn gate(&self) -> &Gate {
        &self.context.gate
    }

    pub fn status(&self) -> Result<Value, String> {
        Ok(
            json!({"enabled":self.context.running.load(Ordering::Acquire), "bind":self.context.host,
            "origin":self.context.origin, "fingerprint":self.context.gate.fingerprint, "certificate":self.context.pem, "trustFingerprint":self.context.trust_fingerprint,
            "allowHighRisk":self.context.risk.load(Ordering::Acquire),"devices":self.context.gate.devices()?}),
        )
    }

    pub fn set_risk(&self, allow: bool) {
        self.context.risk.store(allow, Ordering::Release);
        self.context
            .bus
            .emit(crate::workspace::events::WorkspaceEvent::AttentionChanged { seq: 0 });
    }

    pub fn issue(&self) -> Result<Value, String> {
        let (code, expiry) = self.context.gate.invite()?;
        let fingerprint = &self.context.gate.fingerprint;
        let origin = &self.context.origin;
        Ok(json!({"code":code,"expiresAt":expiry,"uri":format!("{origin}/#code={code}&fp={fingerprint}")}))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.context.running.store(false, Ordering::Release);
        self.context.gate.close();
        if let Some(thread) = self.listener.take() {
            let _ = thread.join();
        }
    }
}
