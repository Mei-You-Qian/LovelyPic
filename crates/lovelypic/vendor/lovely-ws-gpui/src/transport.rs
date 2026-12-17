//! Lightweight OS-thread WebSocket JSON-RPC 2.0 transport (zero `tokio`,
//! zero TLS, zero `gpui-component`).

use std::io::ErrorKind;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use lovely_ws_proto::{
    ArtifactPush, CaseClosing, CaseClosingAck, EvidenceOpen, FindingPush, FlagPush, IocPush,
    JobProgress, MAX_FRAME_BYTES, ModeSync, PROTOCOL_VERSION, PinPush, ProtocolError, RelayRequest,
    RpcError, RpcId, RpcNotification, RpcRequest, RpcResponse, SessionDiscovery, SessionHello,
    SessionWelcome, StatusHeartbeat, ThemeSync, TimelinePush, ViewJump, WireMessage, error_codes,
    is_dataset_method, methods, resolve_session_discovery, validate_loopback_url,
};
use serde::Serialize;
use serde_json::json;
use tungstenite::Message;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::header::{AUTHORIZATION, HeaderValue};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;

use crate::model::{BridgeError, WorkstationConfig, WorkstationEvent, WorkstationStatus};

const IO_POLL_SLICE: Duration = Duration::from_millis(25);

enum WorkerCmd {
    Connect(Option<String>),
    ConnectDiscovery(SessionDiscovery),
    Disconnect,
    Shutdown,
    SendFrame(String),
    AckCaseClosing(CaseClosingAck),
}

/// Thread-safe handle to the background OS-thread WebSocket transport.
#[derive(Clone)]
pub struct TransportClient {
    cmd_tx: mpsc::Sender<WorkerCmd>,
    status: Arc<RwLock<WorkstationStatus>>,
    next_id: Arc<AtomicU64>,
}

impl TransportClient {
    /// Spawns the background WebSocket client thread and returns the client
    /// handle paired with an `async_channel::Receiver<WorkstationEvent>` ready
    /// to be awaited inside GPUI's `cx.spawn`.
    pub fn spawn(
        config: WorkstationConfig,
    ) -> (Self, async_channel::Receiver<WorkstationEvent>) {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = async_channel::unbounded();
        let status = Arc::new(RwLock::new(WorkstationStatus::default()));
        let next_id = Arc::new(AtomicU64::new(1));

        let worker = TransportWorker {
            config,
            cmd_rx,
            event_tx,
            status: Arc::clone(&status),
            next_id: Arc::clone(&next_id),
            pending_case_closing_req: None,
            started_at: Instant::now(),
        };

        let _ = thread::Builder::new()
            .name("lovely-ws-gpui".to_owned())
            .spawn(move || worker.run());

        (
            Self {
                cmd_tx,
                status,
                next_id,
            },
            event_rx,
        )
    }

    pub fn status(&self) -> WorkstationStatus {
        self.status
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn is_connected(&self) -> bool {
        self.status.read().map(|g| g.connected).unwrap_or(false)
    }

    pub fn current_case(&self) -> Option<String> {
        self.status.read().ok().and_then(|g| g.case_id.clone())
    }

    pub fn connect(&self) -> Result<(), BridgeError> {
        self.cmd_tx
            .send(WorkerCmd::Connect(None))
            .map_err(|_| BridgeError::ChannelClosed)
    }

    pub fn connect_session(&self, session_id: Option<String>) -> Result<(), BridgeError> {
        self.cmd_tx
            .send(WorkerCmd::Connect(session_id))
            .map_err(|_| BridgeError::ChannelClosed)
    }

    pub fn connect_discovery(&self, discovery: SessionDiscovery) -> Result<(), BridgeError> {
        discovery.validate()?;
        self.cmd_tx
            .send(WorkerCmd::ConnectDiscovery(discovery))
            .map_err(|_| BridgeError::ChannelClosed)
    }

    pub fn disconnect(&self) -> Result<(), BridgeError> {
        self.cmd_tx
            .send(WorkerCmd::Disconnect)
            .map_err(|_| BridgeError::ChannelClosed)
    }

    pub fn shutdown(&self) {
        let _ = self.cmd_tx.send(WorkerCmd::Shutdown);
    }

    pub fn push_finding(&self, payload: FindingPush) -> Result<(), BridgeError> {
        self.send_notification(methods::FINDING_PUSH, &payload)
    }

    pub fn push_artifact(&self, payload: ArtifactPush) -> Result<(), BridgeError> {
        self.send_notification(methods::ARTIFACT_PUSH, &payload)
    }

    pub fn push_flag(&self, payload: FlagPush) -> Result<(), BridgeError> {
        self.send_notification(methods::FLAG_PUSH, &payload)
    }

    pub fn push_ioc(&self, payload: IocPush) -> Result<(), BridgeError> {
        self.send_notification(methods::IOC_PUSH, &payload)
    }

    pub fn push_timeline(&self, payload: TimelinePush) -> Result<(), BridgeError> {
        self.send_notification(methods::TIMELINE_PUSH, &payload)
    }

    pub fn push_pin(&self, payload: PinPush) -> Result<(), BridgeError> {
        self.send_notification(methods::PIN_PUSH, &payload)
    }

    pub fn request_relay(&self, payload: RelayRequest) -> Result<(), BridgeError> {
        self.send_request(methods::RELAY_REQUEST, &payload)
    }

    pub fn report_progress(&self, payload: JobProgress) -> Result<(), BridgeError> {
        self.send_notification(methods::JOB_PROGRESS, &payload)
    }

    pub fn sync_theme(&self, payload: ThemeSync) -> Result<(), BridgeError> {
        self.send_notification(methods::THEME_SYNC, &payload)
    }

    pub fn ack_case_closing(&self, payload: CaseClosingAck) -> Result<(), BridgeError> {
        if !self.is_connected() {
            return Err(BridgeError::NotConnected);
        }
        self.cmd_tx
            .send(WorkerCmd::AckCaseClosing(payload))
            .map_err(|_| BridgeError::ChannelClosed)
    }

    fn send_notification<T: Serialize>(&self, method: &str, payload: &T) -> Result<(), BridgeError> {
        if !self.is_connected() {
            return Err(BridgeError::NotConnected);
        }
        let notif = RpcNotification::from_payload(method, payload)?;
        let frame = WireMessage::Notification(notif).encode_frame()?;
        self.cmd_tx
            .send(WorkerCmd::SendFrame(frame))
            .map_err(|_| BridgeError::ChannelClosed)
    }

    fn send_request<T: Serialize>(&self, method: &str, payload: &T) -> Result<(), BridgeError> {
        if !self.is_connected() {
            return Err(BridgeError::NotConnected);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = RpcRequest::from_payload(id, method, payload)?;
        let frame = WireMessage::Request(req).encode_frame()?;
        self.cmd_tx
            .send(WorkerCmd::SendFrame(frame))
            .map_err(|_| BridgeError::ChannelClosed)
    }
}

struct TransportWorker {
    config: WorkstationConfig,
    cmd_rx: mpsc::Receiver<WorkerCmd>,
    event_tx: async_channel::Sender<WorkstationEvent>,
    status: Arc<RwLock<WorkstationStatus>>,
    next_id: Arc<AtomicU64>,
    pending_case_closing_req: Option<RpcId>,
    started_at: Instant,
}

impl TransportWorker {
    fn emit(&self, event: WorkstationEvent) {
        let _ = self.event_tx.try_send(event);
    }

    fn set_connection_state(
        &self,
        connected: bool,
        connecting: bool,
        session_id: Option<String>,
        error: Option<String>,
    ) {
        {
            let mut guard = self
                .status
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.connected = connected;
            guard.connecting = connecting;
            if session_id.is_some() {
                guard.session_id = session_id.clone();
            }
            guard.last_error = error.clone();
        }
        self.emit(WorkstationEvent::ConnectionChanged {
            connected,
            connecting,
            session_id,
            error,
        });
    }

    fn resolve_discovery(
        &self,
        session_id: &Option<String>,
        discovery_override: &Option<SessionDiscovery>,
    ) -> Result<Option<SessionDiscovery>, String> {
        if let Some(d) = discovery_override {
            d.validate().map_err(|e| e.to_string())?;
            return Ok(Some(d.clone()));
        }
        resolve_session_discovery(session_id.as_deref(), self.config.discovery_dir.as_deref())
            .map_err(|e| e.to_string())
    }

    fn run(mut self) {
        let mut desired_connected = self.config.auto_connect;
        let mut active_session_id = self.config.session_id.clone();
        let mut active_discovery_override = self.config.discovery_override.clone();
        let mut backoff = self.config.initial_backoff;

        loop {
            if !desired_connected {
                match self.cmd_rx.recv() {
                    Ok(WorkerCmd::Connect(sid)) => {
                        active_session_id = sid;
                        active_discovery_override = None;
                        desired_connected = true;
                        backoff = self.config.initial_backoff;
                    }
                    Ok(WorkerCmd::ConnectDiscovery(d)) => {
                        active_discovery_override = Some(d);
                        desired_connected = true;
                        backoff = self.config.initial_backoff;
                    }
                    Ok(WorkerCmd::Disconnect) => {
                        self.set_connection_state(false, false, active_session_id.clone(), None);
                    }
                    Ok(WorkerCmd::Shutdown) | Err(_) => break,
                    Ok(WorkerCmd::SendFrame(_)) | Ok(WorkerCmd::AckCaseClosing(_)) => {}
                }
                continue;
            }

            let discovery = match self.resolve_discovery(&active_session_id, &active_discovery_override) {
                Ok(Some(d)) => d,
                Ok(None) => {
                    self.set_connection_state(
                        false,
                        true,
                        active_session_id.clone(),
                        Some("no active workstation session discovered".to_owned()),
                    );
                    if !self.wait_backoff(
                        backoff,
                        &mut desired_connected,
                        &mut active_session_id,
                        &mut active_discovery_override,
                    ) {
                        break;
                    }
                    backoff = (backoff * 2).min(self.config.max_backoff);
                    continue;
                }
                Err(err) => {
                    self.set_connection_state(false, false, active_session_id.clone(), Some(err));
                    if !self.wait_backoff(
                        backoff,
                        &mut desired_connected,
                        &mut active_session_id,
                        &mut active_discovery_override,
                    ) {
                        break;
                    }
                    backoff = (backoff * 2).min(self.config.max_backoff);
                    continue;
                }
            };

            if let Err(err) = validate_loopback_url(&discovery.ws_url) {
                self.set_connection_state(
                    false,
                    false,
                    Some(discovery.session_id.clone()),
                    Some(format!("refusing non-loopback workstation URL: {err}")),
                );
                desired_connected = false;
                continue;
            }

            self.set_connection_state(false, true, Some(discovery.session_id.clone()), None);

            let mut request = match discovery.ws_url.as_str().into_client_request() {
                Ok(req) => req,
                Err(err) => {
                    self.set_connection_state(
                        false,
                        false,
                        Some(discovery.session_id.clone()),
                        Some(format!("invalid ws request: {err}")),
                    );
                    desired_connected = false;
                    continue;
                }
            };

            let auth_header = match HeaderValue::from_str(&format!("Bearer {}", discovery.token)) {
                Ok(v) => v,
                Err(err) => {
                    self.set_connection_state(
                        false,
                        false,
                        Some(discovery.session_id.clone()),
                        Some(format!("invalid bearer token: {err}")),
                    );
                    desired_connected = false;
                    continue;
                }
            };
            request.headers_mut().insert(AUTHORIZATION, auth_header);

            let ws_cfg = WebSocketConfig {
                max_message_size: Some(MAX_FRAME_BYTES),
                max_frame_size: Some(MAX_FRAME_BYTES),
                ..Default::default()
            };

            let mut socket =
                match tungstenite::client::connect_with_config(request, Some(ws_cfg), 3) {
                Ok((ws, _resp)) => ws,
                Err(err) => {
                    self.set_connection_state(
                        false,
                        desired_connected,
                        Some(discovery.session_id.clone()),
                        Some(format!("workstation connect failed: {err}")),
                    );
                    if !self.wait_backoff(
                        backoff,
                        &mut desired_connected,
                        &mut active_session_id,
                        &mut active_discovery_override,
                    ) {
                        break;
                    }
                    backoff = (backoff * 2).min(self.config.max_backoff);
                    continue;
                }
            };

            // Configure short read timeout so outbound frames & shutdown are serviced promptly.
            if let MaybeTlsStream::Plain(tcp) = socket.get_mut() {
                let _ = tcp.set_read_timeout(Some(IO_POLL_SLICE));
                let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
            }

            backoff = self.config.initial_backoff;

            let hello_id = RpcId::Number(self.next_id.fetch_add(1, Ordering::Relaxed));
            let hello = SessionHello {
                protocol_version: PROTOCOL_VERSION,
                tool_id: self.config.tool_id.clone(),
                tool_name: self.config.tool_name.clone(),
                tool_version: self.config.tool_version.clone(),
                framework: self.config.framework,
                pid: std::process::id(),
                session_id: discovery.session_id.clone(),
                capabilities: self.config.capabilities.clone(),
                license_state: self.config.license_state,
                instance_id: None,
                data_dir: self.config.data_dir.clone(),
            };

            let hello_frame = match RpcRequest::from_payload(
                hello_id.clone(),
                methods::SESSION_HELLO,
                &hello,
            )
            .and_then(|req| WireMessage::Request(req).encode_frame())
            {
                Ok(frame) => frame,
                Err(err) => {
                    self.set_connection_state(
                        false,
                        false,
                        Some(discovery.session_id.clone()),
                        Some(format!("failed to encode session.hello: {err}")),
                    );
                    desired_connected = false;
                    continue;
                }
            };

            if let Err(err) = socket.send(Message::Text(hello_frame)) {
                self.set_connection_state(
                    false,
                    desired_connected,
                    Some(discovery.session_id.clone()),
                    Some(format!("failed to send session.hello: {err}")),
                );
                if !self.wait_backoff(
                    backoff,
                    &mut desired_connected,
                    &mut active_session_id,
                    &mut active_discovery_override,
                ) {
                    break;
                }
                backoff = (backoff * 2).min(self.config.max_backoff);
                continue;
            }

            self.set_connection_state(true, false, Some(discovery.session_id.clone()), None);

            let mut last_heartbeat = Instant::now();
            let mut shutdown_requested = false;
            let mut reconnect_now = false;
            let (async_reply_tx, async_reply_rx) = mpsc::channel::<String>();

            'connected: loop {
                // 1. Drain outbound commands and async dataset replies first.
                loop {
                    match self.cmd_rx.try_recv() {
                        Ok(WorkerCmd::SendFrame(frame)) => {
                            if socket.send(Message::Text(frame)).is_err() {
                                break 'connected;
                            }
                        }
                        Ok(WorkerCmd::AckCaseClosing(ack)) => {
                            let wire = if let Some(req_id) = self.pending_case_closing_req.take() {
                                RpcResponse::ok_payload(req_id, &ack).map(WireMessage::Response)
                            } else {
                                RpcNotification::from_payload(methods::CASE_CLOSING_ACK, &ack)
                                    .map(WireMessage::Notification)
                            };
                            if let Ok(frame) = wire.and_then(|w| w.encode_frame())
                                && socket.send(Message::Text(frame)).is_err()
                            {
                                break 'connected;
                            }
                        }
                        Ok(WorkerCmd::Connect(sid)) => {
                            active_session_id = sid;
                            active_discovery_override = None;
                            desired_connected = true;
                            reconnect_now = true;
                            let _ = socket.close(None);
                            break 'connected;
                        }
                        Ok(WorkerCmd::ConnectDiscovery(d)) => {
                            active_discovery_override = Some(d);
                            desired_connected = true;
                            reconnect_now = true;
                            let _ = socket.close(None);
                            break 'connected;
                        }
                        Ok(WorkerCmd::Disconnect) => {
                            desired_connected = false;
                            let _ = socket.close(None);
                            break 'connected;
                        }
                        Ok(WorkerCmd::Shutdown) | Err(mpsc::TryRecvError::Disconnected) => {
                            desired_connected = false;
                            shutdown_requested = true;
                            let _ = socket.close(None);
                            break 'connected;
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                    }
                }

                while let Ok(frame) = async_reply_rx.try_recv() {
                    if socket.send(Message::Text(frame)).is_err() {
                        break 'connected;
                    }
                }

                // 2. Periodic heartbeat.
                if last_heartbeat.elapsed() >= self.config.heartbeat_interval {
                    last_heartbeat = Instant::now();
                    let hb = StatusHeartbeat {
                        tool_id: self.config.tool_id.clone(),
                        session_id: discovery.session_id.clone(),
                        pid: std::process::id(),
                        uptime_secs: self.started_at.elapsed().as_secs(),
                        active_jobs: 0,
                        license_state: self.config.license_state,
                        busy: false,
                        timestamp: String::new(),
                    };
                    if let Ok(frame) = RpcNotification::from_payload(methods::STATUS_HEARTBEAT, &hb)
                        .and_then(|n| WireMessage::Notification(n).encode_frame())
                        && socket.send(Message::Text(frame)).is_err()
                    {
                        break 'connected;
                    }
                }

                // 3. Read next inbound frame (blocks at most IO_POLL_SLICE).
                match socket.read() {
                    Ok(Message::Text(text)) => {
                        if let Some(reply) =
                            self.handle_inbound_text(&text, &hello_id, &async_reply_tx)
                            && socket.send(Message::Text(reply)).is_err()
                        {
                            break 'connected;
                        }
                    }
                    Ok(Message::Binary(bin)) => {
                        if let Ok(text) = std::str::from_utf8(&bin)
                            && let Some(reply) =
                                self.handle_inbound_text(text, &hello_id, &async_reply_tx)
                            && socket.send(Message::Text(reply)).is_err()
                        {
                            break 'connected;
                        }
                    }
                    Ok(Message::Ping(payload)) => {
                        let _ = socket.send(Message::Pong(payload));
                    }
                    Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => {}
                    Ok(Message::Close(_)) => break 'connected,
                    Err(tungstenite::Error::Io(ref err))
                        if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(_) => break 'connected,
                }
            }

            self.pending_case_closing_req = None;
            self.set_connection_state(
                false,
                desired_connected && !shutdown_requested,
                Some(discovery.session_id.clone()),
                None,
            );

            if shutdown_requested {
                break;
            }

            if desired_connected && !reconnect_now {
                if !self.wait_backoff(
                    backoff,
                    &mut desired_connected,
                    &mut active_session_id,
                    &mut active_discovery_override,
                ) {
                    break;
                }
                backoff = (backoff * 2).min(self.config.max_backoff);
            }
        }
    }

    fn wait_backoff(
        &mut self,
        delay: Duration,
        desired_connected: &mut bool,
        active_session_id: &mut Option<String>,
        active_discovery_override: &mut Option<SessionDiscovery>,
    ) -> bool {
        let deadline = Instant::now() + delay;
        loop {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return true;
            };
            match self.cmd_rx.recv_timeout(remaining) {
                Ok(WorkerCmd::Connect(sid)) => {
                    *active_session_id = sid;
                    *active_discovery_override = None;
                    *desired_connected = true;
                    return true;
                }
                Ok(WorkerCmd::ConnectDiscovery(d)) => {
                    *active_discovery_override = Some(d);
                    *desired_connected = true;
                    return true;
                }
                Ok(WorkerCmd::Disconnect) => {
                    *desired_connected = false;
                    self.set_connection_state(false, false, active_session_id.clone(), None);
                    return true;
                }
                Ok(WorkerCmd::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return false;
                }
                Ok(WorkerCmd::SendFrame(_)) | Ok(WorkerCmd::AckCaseClosing(_)) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => return true,
            }
        }
    }

    fn handle_inbound_text(
        &mut self,
        text: &str,
        hello_id: &RpcId,
        async_reply_tx: &mpsc::Sender<String>,
    ) -> Option<String> {
        let msg = WireMessage::decode_frame(text.as_bytes()).ok()?;
        match msg {
            WireMessage::Response(resp) => {
                if resp.id.as_ref() == Some(hello_id)
                    && resp.error.is_none()
                    && let Some(result) = resp.result
                    && let Ok(welcome) = serde_json::from_value::<SessionWelcome>(result)
                {
                    self.apply_welcome(welcome);
                }
                None
            }
            WireMessage::Notification(notif) => {
                self.dispatch_inbound_call(None, &notif.method, notif.params, async_reply_tx)
            }
            WireMessage::Request(req) => {
                self.dispatch_inbound_call(Some(req.id), &req.method, req.params, async_reply_tx)
            }
        }
    }

    fn apply_welcome(&self, welcome: SessionWelcome) {
        {
            let mut guard = self
                .status
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.connected = true;
            guard.connecting = false;
            guard.session_id = Some(welcome.session_id.clone());
            guard.case_id = welcome.case_id.clone();
            guard.case_title = welcome.case_title.clone();
            guard.theme = Some(welcome.theme);
            guard.locale = Some(welcome.locale.clone());
            guard.mode = Some(welcome.mode);
            guard.policy = Some(welcome.policy);
            guard.last_error = None;
        }
        self.emit(WorkstationEvent::Welcome(welcome));
    }

    fn dispatch_inbound_call(
        &mut self,
        req_id: Option<RpcId>,
        method: &str,
        params: serde_json::Value,
        async_reply_tx: &mpsc::Sender<String>,
    ) -> Option<String> {
        match method {
            methods::SESSION_WELCOME => match serde_json::from_value::<SessionWelcome>(params) {
                Ok(welcome) => {
                    self.apply_welcome(welcome);
                    encode_ok_if_request(req_id)
                }
                Err(err) => encode_err_if_request(
                    req_id,
                    error_codes::INVALID_PARAMS,
                    &format!("invalid session.welcome: {err}"),
                ),
            },
            methods::THEME_SYNC => match serde_json::from_value::<ThemeSync>(params) {
                Ok(sync) => {
                    {
                        let mut guard = self
                            .status
                            .write()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        guard.theme = Some(sync.theme);
                        if let Some(ref loc) = sync.locale {
                            guard.locale = Some(loc.clone());
                        }
                    }
                    self.emit(WorkstationEvent::ThemeSync(sync));
                    encode_ok_if_request(req_id)
                }
                Err(err) => encode_err_if_request(
                    req_id,
                    error_codes::INVALID_PARAMS,
                    &format!("invalid theme.sync: {err}"),
                ),
            },
            methods::MODE_SYNC => match serde_json::from_value::<ModeSync>(params) {
                Ok(sync) => {
                    {
                        let mut guard = self
                            .status
                            .write()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        guard.mode = Some(sync.mode);
                        guard.policy = Some(sync.policy);
                        if let Some(ref cid) = sync.case_id {
                            guard.case_id = Some(cid.clone());
                        }
                    }
                    self.emit(WorkstationEvent::ModeSync(sync));
                    encode_ok_if_request(req_id)
                }
                Err(err) => encode_err_if_request(
                    req_id,
                    error_codes::INVALID_PARAMS,
                    &format!("invalid mode.sync: {err}"),
                ),
            },
            methods::EVIDENCE_OPEN => match serde_json::from_value::<EvidenceOpen>(params) {
                Ok(open) => {
                    self.emit(WorkstationEvent::EvidenceOpen(open));
                    encode_ok_if_request(req_id)
                }
                Err(err) => encode_err_if_request(
                    req_id,
                    error_codes::INVALID_PARAMS,
                    &format!("invalid evidence.open: {err}"),
                ),
            },
            methods::VIEW_JUMP => match serde_json::from_value::<ViewJump>(params) {
                Ok(jump) => {
                    self.emit(WorkstationEvent::ViewJump(jump));
                    encode_ok_if_request(req_id)
                }
                Err(err) => encode_err_if_request(
                    req_id,
                    error_codes::INVALID_PARAMS,
                    &format!("invalid view.jump: {err}"),
                ),
            },
            methods::CASE_CLOSING => match serde_json::from_value::<CaseClosing>(params) {
                Ok(closing) => {
                    self.pending_case_closing_req = req_id;
                    self.emit(WorkstationEvent::CaseClosing(closing));
                    None
                }
                Err(err) => encode_err_if_request(
                    req_id,
                    error_codes::INVALID_PARAMS,
                    &format!("invalid case.closing: {err}"),
                ),
            },
            m if is_dataset_method(m) => {
                let Some(handler) = self.config.dataset_handler.as_ref().map(Arc::clone) else {
                    return encode_err_if_request(
                        req_id,
                        error_codes::METHOD_NOT_FOUND,
                        "Method not found",
                    );
                };
                let method_owned = m.to_owned();
                let reply_tx = async_reply_tx.clone();
                let _ = thread::Builder::new()
                    .name("lovely-ws-gpui-dataset".to_owned())
                    .spawn(move || {
                        let outcome = (handler)(method_owned, params);
                        let Some(id) = req_id else {
                            return;
                        };
                        if let Some(frame) = encode_dataset_response(id, outcome) {
                            let _ = reply_tx.send(frame);
                        }
                    });
                None
            }
            _ => encode_err_if_request(
                req_id,
                error_codes::METHOD_NOT_FOUND,
                &format!("unknown method '{method}'"),
            ),
        }
    }
}

fn encode_ok_if_request(req_id: Option<RpcId>) -> Option<String> {
    let id = req_id?;
    WireMessage::Response(RpcResponse::ok(id, json!({ "ok": true })))
        .encode_frame()
        .ok()
}

fn encode_err_if_request(req_id: Option<RpcId>, code: i32, message: &str) -> Option<String> {
    let id = req_id?;
    WireMessage::Response(RpcResponse::err(Some(id), RpcError::new(code, message)))
        .encode_frame()
        .ok()
}

fn encode_dataset_response(
    id: RpcId,
    outcome: Result<serde_json::Value, (i32, String)>,
) -> Option<String> {
    let resp = match outcome {
        Ok(result) => RpcResponse::ok(id.clone(), result),
        Err((code, message)) => RpcResponse::err(Some(id.clone()), RpcError::new(code, message)),
    };
    match WireMessage::Response(resp).encode_frame() {
        Ok(frame) => Some(frame),
        Err(err) => {
            let code = match err {
                ProtocolError::FrameTooLarge { .. } => error_codes::FRAME_TOO_LARGE,
                _ => error_codes::INTERNAL_ERROR,
            };
            WireMessage::Response(RpcResponse::err(
                Some(id),
                RpcError::new(code, err.to_string()),
            ))
            .encode_frame()
            .ok()
        }
    }
}
