use crate::{App, Message};
use iced::Task;
use std::os::unix::{fs::FileTypeExt, net::UnixDatagram};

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
}

impl App {
    pub(super) fn simulate(&mut self, action: Action) -> Task<Message> {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        main_tests::app,
        settings::{Input, Page},
    };
    use std::os::unix::net::UnixDatagram;

    #[test]
    fn cancel_is_default_and_each_confirm_delivers_only_once() {
        use std::os::unix::fs::DirBuilderExt;
        let root = std::env::temp_dir().join(format!("zura-action-test-{}", std::process::id()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&root)
            .unwrap();
        let mut app = app();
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
}
