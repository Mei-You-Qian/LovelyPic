//! Thin GPUI client bridge for Lovely Forensic Workstation.
//!
//! Dual-licensed under `MIT OR Apache-2.0`. Depends ONLY on `lovely-ws-proto`,
//! `async-channel`, `tungstenite`, and optional `gpui` (zero
//! `gpui-component` dependency and zero `tokio`), with a feature-gated
//! zero-cost no-op mode when compiled with `--no-default-features`.

pub mod model;
#[cfg(feature = "transport")]
pub mod transport;

pub use model::{
    BridgeError, DatasetHandler, WorkstationConfig, WorkstationEvent, WorkstationStatus,
};
#[cfg(feature = "transport")]
pub use transport::TransportClient;

use lovely_ws_proto::{
    ArtifactPush, CaseClosingAck, FindingPush, FlagPush, IocPush, JobProgress, ModePolicy,
    ModePreset, PinPush, RelayRequest, SessionDiscovery, ThemeId, ThemeSync, TimelinePush,
};

#[cfg(feature = "workstation")]
mod gpui_impl {
    use gpui::{App, AppContext as _, AsyncApp, Context, Entity, EventEmitter, Global, WeakEntity};

    use super::*;

    /// GPUI `Global` singleton holding the reactive [`WorkstationHub`] entity.
    pub struct WorkstationGlobal {
        pub hub: Entity<WorkstationHub>,
    }

    impl Global for WorkstationGlobal {}

    impl WorkstationGlobal {
        /// Returns the registered [`WorkstationHub`] entity if initialized.
        pub fn try_hub(cx: &App) -> Option<Entity<WorkstationHub>> {
            cx.try_global::<Self>().map(|g| g.hub.clone())
        }

        /// Runs a closure with mutable access to [`WorkstationHub`] and its `Context`.
        pub fn update_hub<R>(
            cx: &mut App,
            f: impl FnOnce(&mut WorkstationHub, &mut Context<WorkstationHub>) -> R,
        ) -> Option<R> {
            let hub = Self::try_hub(cx)?;
            Some(hub.update(cx, f))
        }

        /// Cleanly shuts down the background WebSocket thread (call on window/app exit).
        pub fn shutdown(cx: &mut App) {
            let _ = Self::update_hub(cx, |hub, _cx| hub.shutdown());
        }
    }

    /// Reactive GPUI entity bridging the background WebSocket thread into the
    /// GPUI UI loop via `EventEmitter<WorkstationEvent>` and `cx.notify()`.
    pub struct WorkstationHub {
        client: TransportClient,
        status: WorkstationStatus,
        _pump_task: Option<gpui::Task<()>>,
    }

    impl EventEmitter<WorkstationEvent> for WorkstationHub {}

    impl WorkstationHub {
        fn new(client: TransportClient) -> Self {
            Self {
                status: client.status(),
                client,
                _pump_task: None,
            }
        }

        fn apply_event(&mut self, event: WorkstationEvent, cx: &mut Context<Self>) {
            match &event {
                WorkstationEvent::ConnectionChanged {
                    connected,
                    connecting,
                    session_id,
                    error,
                } => {
                    self.status.connected = *connected;
                    self.status.connecting = *connecting;
                    if session_id.is_some() {
                        self.status.session_id = session_id.clone();
                    }
                    self.status.last_error = error.clone();
                }
                WorkstationEvent::Welcome(welcome) => {
                    self.status.connected = true;
                    self.status.connecting = false;
                    self.status.session_id = Some(welcome.session_id.clone());
                    self.status.case_id = welcome.case_id.clone();
                    self.status.case_title = welcome.case_title.clone();
                    self.status.theme = Some(welcome.theme);
                    self.status.locale = Some(welcome.locale.clone());
                    self.status.mode = Some(welcome.mode);
                    self.status.policy = Some(welcome.policy);
                    self.status.last_error = None;
                }
                WorkstationEvent::ThemeSync(sync) => {
                    self.status.theme = Some(sync.theme);
                    if let Some(ref loc) = sync.locale {
                        self.status.locale = Some(loc.clone());
                    }
                }
                WorkstationEvent::ModeSync(sync) => {
                    self.status.mode = Some(sync.mode);
                    self.status.policy = Some(sync.policy);
                    if let Some(ref cid) = sync.case_id {
                        self.status.case_id = Some(cid.clone());
                    }
                }
                WorkstationEvent::EvidenceOpen(_)
                | WorkstationEvent::ViewJump(_)
                | WorkstationEvent::CaseClosing(_) => {}
            }
            cx.emit(event);
            cx.notify();
        }

        pub fn status(&self) -> WorkstationStatus {
            self.status.clone()
        }

        pub fn is_connected(&self) -> bool {
            self.status.connected
        }

        pub fn current_case(&self) -> Option<&str> {
            self.status.case_id.as_deref()
        }

        pub fn current_case_title(&self) -> Option<&str> {
            self.status.case_title.as_deref()
        }

        pub fn current_theme(&self) -> Option<ThemeId> {
            self.status.theme
        }

        pub fn current_mode(&self) -> Option<(ModePreset, ModePolicy)> {
            Some((self.status.mode?, self.status.policy?))
        }

        pub fn connect(&mut self) -> Result<(), BridgeError> {
            self.client.connect()
        }

        pub fn connect_session(&mut self, session_id: Option<String>) -> Result<(), BridgeError> {
            self.client.connect_session(session_id)
        }

        pub fn connect_discovery(&mut self, discovery: SessionDiscovery) -> Result<(), BridgeError> {
            self.client.connect_discovery(discovery)
        }

        pub fn disconnect(&mut self) -> Result<(), BridgeError> {
            self.client.disconnect()
        }

        pub fn shutdown(&mut self) {
            self.client.shutdown();
        }

        pub fn push_finding(&self, payload: FindingPush) -> Result<(), BridgeError> {
            self.client.push_finding(payload)
        }

        pub fn push_artifact(&self, payload: ArtifactPush) -> Result<(), BridgeError> {
            self.client.push_artifact(payload)
        }

        pub fn push_flag(&self, payload: FlagPush) -> Result<(), BridgeError> {
            self.client.push_flag(payload)
        }

        pub fn push_ioc(&self, payload: IocPush) -> Result<(), BridgeError> {
            self.client.push_ioc(payload)
        }

        pub fn push_timeline(&self, payload: TimelinePush) -> Result<(), BridgeError> {
            self.client.push_timeline(payload)
        }

        pub fn push_pin(&self, payload: PinPush) -> Result<(), BridgeError> {
            self.client.push_pin(payload)
        }

        pub fn request_relay(&self, payload: RelayRequest) -> Result<(), BridgeError> {
            self.client.request_relay(payload)
        }

        pub fn report_progress(&self, payload: JobProgress) -> Result<(), BridgeError> {
            self.client.report_progress(payload)
        }

        pub fn sync_theme(&self, payload: ThemeSync) -> Result<(), BridgeError> {
            self.client.sync_theme(payload)
        }

        pub fn ack_case_closing(&self, payload: CaseClosingAck) -> Result<(), BridgeError> {
            self.client.ack_case_closing(payload)
        }
    }

    impl Drop for WorkstationHub {
        fn drop(&mut self) {
            self.client.shutdown();
        }
    }

    /// Initializes the GPUI Workstation bridge, spawns its background WebSocket
    /// thread, registers [`WorkstationGlobal`], and starts the `async_channel`
    /// -> GPUI `cx.spawn` event pump.
    pub fn init_with_config(cx: &mut App, config: WorkstationConfig) -> Entity<WorkstationHub> {
        let (client, event_rx) = TransportClient::spawn(config);
        let hub = cx.new(|_cx| WorkstationHub::new(client));

        let weak_hub: WeakEntity<WorkstationHub> = hub.downgrade();
        let pump_task = cx.spawn(async move |cx: &mut AsyncApp| {
            while let Ok(event) = event_rx.recv().await {
                if weak_hub
                    .update(cx, |hub, cx| hub.apply_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });

        hub.update(cx, |state, _cx| {
            state._pump_task = Some(pump_task);
        });

        cx.set_global(WorkstationGlobal { hub: hub.clone() });
        hub
    }

    /// Alias for [`init_with_config`].
    #[inline]
    pub fn init(cx: &mut App, config: WorkstationConfig) -> Entity<WorkstationHub> {
        init_with_config(cx, config)
    }
}

#[cfg(feature = "workstation")]
pub use gpui_impl::{WorkstationGlobal, WorkstationHub, init, init_with_config};

#[cfg(not(feature = "workstation"))]
mod noop_impl {
    use super::*;

    /// Zero-cost no-op placeholder when compiled with `--no-default-features`.
    #[derive(Debug, Default)]
    pub struct WorkstationGlobal;

    impl WorkstationGlobal {
        #[inline]
        pub fn shutdown<C>(_cx: &mut C) {}
    }

    /// Zero-cost no-op placeholder hub when compiled with `--no-default-features`.
    #[derive(Debug, Default)]
    pub struct WorkstationHub;

    impl WorkstationHub {
        #[inline]
        pub fn status(&self) -> WorkstationStatus {
            WorkstationStatus::default()
        }

        #[inline]
        pub fn is_connected(&self) -> bool {
            false
        }

        #[inline]
        pub fn current_case(&self) -> Option<&str> {
            None
        }

        #[inline]
        pub fn current_case_title(&self) -> Option<&str> {
            None
        }

        #[inline]
        pub fn current_theme(&self) -> Option<ThemeId> {
            None
        }

        #[inline]
        pub fn current_mode(&self) -> Option<(ModePreset, ModePolicy)> {
            None
        }

        #[inline]
        pub fn connect(&mut self) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn connect_session(&mut self, _session_id: Option<String>) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn connect_discovery(&mut self, _discovery: SessionDiscovery) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn disconnect(&mut self) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn shutdown(&mut self) {}

        #[inline]
        pub fn push_finding(&self, _payload: FindingPush) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn push_artifact(&self, _payload: ArtifactPush) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn push_flag(&self, _payload: FlagPush) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn push_ioc(&self, _payload: IocPush) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn push_timeline(&self, _payload: TimelinePush) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn push_pin(&self, _payload: PinPush) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn request_relay(&self, _payload: RelayRequest) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn report_progress(&self, _payload: JobProgress) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn sync_theme(&self, _payload: ThemeSync) -> Result<(), BridgeError> {
            Ok(())
        }

        #[inline]
        pub fn ack_case_closing(&self, _payload: CaseClosingAck) -> Result<(), BridgeError> {
            Ok(())
        }
    }

    /// Zero-cost no-op initializer when compiled with `--no-default-features`.
    #[inline]
    pub fn init_with_config<C>(_cx: &mut C, _config: WorkstationConfig) -> WorkstationHub {
        WorkstationHub
    }

    /// Zero-cost no-op alias for [`init_with_config`].
    #[inline]
    pub fn init<C>(_cx: &mut C, _config: WorkstationConfig) -> WorkstationHub {
        WorkstationHub
    }
}

#[cfg(not(feature = "workstation"))]
pub use noop_impl::{WorkstationGlobal, WorkstationHub, init, init_with_config};
