use crate::{App, Message};
use iced::{Task, window::Id};
use std::os::unix::{fs::FileTypeExt, net::UnixDatagram};
use zura_rice_rs::{actions, config::Config, session::SessionMode};

const PROBE: &str = "zura-session-probe.sock";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Lock,
    Logout,
    Suspend,
    Reboot,
    Shutdown,
}
impl Action {
    pub const ALL: [Self; 5] = [
        Self::Lock,
        Self::Logout,
        Self::Suspend,
        Self::Reboot,
        Self::Shutdown,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Logout => "Log out",
            Self::Suspend => "Suspend",
            Self::Reboot => "Restart",
            Self::Shutdown => "Shut down",
        }
    }
    pub fn wire(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Logout => "logout",
            Self::Suspend => "suspend",
            Self::Reboot => "reboot",
            Self::Shutdown => "shutdown",
        }
    }
    pub fn command(self, config: &Config) -> Vec<String> {
        let custom = match self {
            Self::Lock => config.lock_command.as_ref(),
            Self::Logout => config.logout_command.as_ref(),
            Self::Suspend => config.suspend_command.as_ref(),
            Self::Reboot => config.reboot_command.as_ref(),
            Self::Shutdown => config.shutdown_command.as_ref(),
        };
        if let Some(argv) = custom {
            return argv.clone();
        }
        match self {
            Self::Lock => vec!["/usr/bin/loginctl".into(), "lock-session".into()],
            Self::Logout => vec!["/usr/bin/hyprctl".into(), "dispatch".into(), "exit".into()],
            Self::Suspend => vec!["/usr/bin/systemctl".into(), "suspend".into()],
            Self::Reboot => vec!["/usr/bin/systemctl".into(), "reboot".into()],
            Self::Shutdown => vec!["/usr/bin/systemctl".into(), "poweroff".into()],
        }
    }
}

impl App {
    pub(super) fn execute_session_action(&mut self, action: Action) -> Task<Message> {
        match self.session_mode {
            SessionMode::Isolated => self.simulate(action),
            SessionMode::Login => self.run_login_action(action),
        }
    }

    fn simulate(&mut self, action: Action) -> Task<Message> {
        let Some(panel) = self.settings.as_mut() else {
            return Task::none();
        };
        if panel.pending.take() != Some(action) {
            return Task::none();
        }
        panel.cancel();
        // The isolated shell has no system-bus or command fallback for power actions.
        let endpoint = self.socket_path.with_file_name(PROBE);
        let sent = endpoint
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_socket())
            && UnixDatagram::unbound()
                .and_then(|socket| {
                    socket.set_nonblocking(true)?;
                    socket.send_to(action.wire().as_bytes(), endpoint)
                })
                .is_ok_and(|n| n == action.wire().len());
        if sent {
            return self.close_settings();
        }
        panel.error = Some("Test receiver unavailable. No action was taken.");
        Task::none()
    }

    fn run_login_action(&mut self, action: Action) -> Task<Message> {
        if self.session_action.is_some() {
            return Task::none();
        }
        let Some(panel) = self.settings.as_mut() else {
            return Task::none();
        };
        if panel.pending.take() != Some(action) {
            return Task::none();
        }
        let panel_id = panel.id;
        panel.cancel();
        self.session_action = Some(panel_id);
        let argv = action.command(&self.config);
        Task::perform(actions::run_session_command(argv), move |res| {
            Message::SessionActionDone(panel_id, res)
        })
    }

    pub(crate) fn session_action_done(&mut self, id: Id, res: Result<(), String>) -> Task<Message> {
        if self.session_action != Some(id) {
            return Task::none();
        }
        self.session_action = None;
        let reload = std::mem::take(&mut self.reload_pending);
        let task = match res {
            Ok(()) => {
                if self.settings_id() == Some(id) {
                    self.close_settings()
                } else {
                    Task::none()
                }
            }
            Err(err) => {
                eprintln!("session: {err}");
                if let Some(panel) = self.settings.as_mut().filter(|p| p.id == id) {
                    panel.error = Some("Session action failed or was cancelled.");
                }
                Task::none()
            }
        };
        if reload {
            Task::batch([task, Task::done(Message::Reload)])
        } else {
            task
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        main_tests::{app, login_app},
        settings::{Input, Page},
    };
    use std::os::unix::net::UnixDatagram;

    #[test]
    fn cancel_is_default_and_each_confirm_delivers_only_once() {
        use std::os::unix::fs::DirBuilderExt;
        let root = std::env::temp_dir().join(format!("zura-action-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let mut app = app();
        // Isolated mode must ignore configured login commands and send only to the probe.
        app.config.lock_command = Some(vec!["/usr/bin/false".into()]);
        app.socket_path = root.join("shell.sock");
        let receiver = UnixDatagram::bind(root.join(PROBE)).unwrap();
        receiver.set_nonblocking(true).unwrap();
        let mut buf = [0; 32];
        for (index, action) in Action::ALL.into_iter().enumerate() {
            let _ = app.open_settings(Page::Session);
            let id = app.settings_id().unwrap();
            let _ = app.settings_input(id, Input::Choose(index));
            let _ = app.settings_input(id, Input::Activate);
            assert!(app.settings.as_ref().unwrap().pending.is_none());
            let _ = app.settings_input(id, Input::Confirm(action));
            assert!(receiver.recv(&mut buf).is_err());
            let _ = app.settings_input(id, Input::Choose(index));
            let _ = app.settings_input(id, Input::Accept(true));
            let _ = app.settings_input(id, Input::Activate);
            let _ = app.settings_input(id, Input::Confirm(action));
            assert!(app.settings.is_none());
            let n = receiver.recv(&mut buf).unwrap();
            assert_eq!(&buf[..n], action.wire().as_bytes());
            assert_eq!(
                receiver.recv(&mut buf).unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
        drop(receiver);
        std::fs::remove_dir_all(root).unwrap();
        let _ = app.open_settings(Page::Session);
        let id = app.settings_id().unwrap();
        let _ = app.settings_input(id, Input::Choose(0));
        let _ = app.settings_input(id, Input::Confirm(Action::Lock));
        assert!(app.settings.as_ref().unwrap().error.is_some());
    }

    #[test]
    fn login_mode_resolves_commands_and_runs_session_command() {
        let defaults = Config::default();
        assert_eq!(
            Action::Lock.command(&defaults),
            ["/usr/bin/loginctl", "lock-session"]
        );
        assert_eq!(
            Action::Logout.command(&defaults),
            ["/usr/bin/hyprctl", "dispatch", "exit"]
        );
        assert_eq!(
            Action::Suspend.command(&defaults),
            ["/usr/bin/systemctl", "suspend"]
        );
        assert_eq!(
            Action::Reboot.command(&defaults),
            ["/usr/bin/systemctl", "reboot"]
        );
        assert_eq!(
            Action::Shutdown.command(&defaults),
            ["/usr/bin/systemctl", "poweroff"]
        );
        let custom = Config {
            lock_command: Some(vec!["/usr/bin/true".into()]),
            shutdown_command: Some(vec!["/usr/bin/false".into()]),
            ..defaults
        };
        assert_eq!(Action::Lock.command(&custom), ["/usr/bin/true"]);
        assert_eq!(Action::Shutdown.command(&custom), ["/usr/bin/false"]);

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(
            rt.block_on(actions::run_session_command(vec!["/usr/bin/true".into()]))
                .is_ok()
        );
        let err = rt
            .block_on(actions::run_session_command(vec!["/usr/bin/false".into()]))
            .unwrap_err();
        assert_eq!(err, "session command exited with code 1");
        assert!(rt.block_on(actions::run_session_command(vec![])).is_err());
    }

    #[test]
    fn login_session_busy_blocks_overlays_defers_reload_and_ignores_stale_done() {
        let mut app = login_app();
        let _ = app.open_settings(Page::Session);
        let id = app.settings_id().unwrap();
        // Enter alone cancels without setting session_action
        let _ = app.settings_input(id, Input::Choose(0));
        let _ = app.settings_input(id, Input::Activate);
        assert!(!app.settings_busy());

        // Explicit Right + Enter sets session_action and guards Dismiss/Reload/overlays/capture
        let _ = app.settings_input(id, Input::Choose(0));
        let _ = app.settings_input(id, Input::Accept(true));
        let _ = app.settings_input(id, Input::Activate);
        assert_eq!(app.session_action, Some(id));
        let _ = app.update(Message::Dismiss);
        let _ = app.open_right_sidebar();
        let _ = app.start_capture(true);
        let _ = app.update(Message::Reload);
        assert_eq!(app.settings_id(), Some(id));
        assert!(app.reload_pending && !app.capture.is_active());

        // Stale panel id cannot clear active session_action
        let _ = app.update(Message::SessionActionDone(Id::unique(), Ok(())));
        assert_eq!(app.session_action, Some(id));

        // Failure keeps Settings open, shows static error, and flushes deferred reload
        let _ = app.update(Message::SessionActionDone(id, Err("denied".into())));
        assert_eq!(app.session_action, None);
        assert!(!app.reload_pending);
        assert_eq!(
            app.settings.as_ref().unwrap().error,
            Some("Session action failed or was cancelled.")
        );

        // Success closes Settings cleanly
        let _ = app.settings_input(id, Input::Choose(0));
        let _ = app.settings_input(id, Input::Confirm(Action::Lock));
        let _ = app.update(Message::SessionActionDone(id, Ok(())));
        assert!(app.settings.is_none() && app.session_action.is_none());
    }
}
