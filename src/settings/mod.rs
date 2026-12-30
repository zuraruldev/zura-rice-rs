mod power;
mod view;

use crate::{App, Message};
use iced::{Task, widget::image::Handle, window::Id};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use power::Action;
use std::path::PathBuf;
use zura_rice_rs::{config::Config, preferences, wallpaper};

const PREVIEW_SIZE: (u32, u32) = (384, 216);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    Wallpaper,
    Sidebar,
    Session,
}
impl Page {
    pub const ALL: [Self; 3] = [Self::Wallpaper, Self::Sidebar, Self::Session];
    pub fn label(self) -> &'static str {
        match self {
            Self::Wallpaper => "Wallpaper",
            Self::Sidebar => "Sidebar",
            Self::Session => "Session",
        }
    }
    fn next(self) -> Self {
        match self {
            Self::Wallpaper => Self::Sidebar,
            Self::Sidebar => Self::Session,
            Self::Session => Self::Wallpaper,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Input {
    Page(Page),
    Next,
    Move(isize),
    Choose(usize),
    Activate,
    Cancel,
    Accept(bool),
    Confirm(Action),
    Close,
}

pub(super) struct Panel {
    pub id: Id,
    pub page: Page,
    pub files: Vec<PathBuf>,
    pub pending: Option<Action>,
    accept: bool,
    selected: usize,
    preview: Option<Handle>,
    preview_epoch: u64,
    preview_task: Option<iced::task::Handle>,
    scan_failed: bool,
    apply_when_ready: bool,
    error: Option<&'static str>,
}

impl Panel {
    pub(super) fn set_choices(
        &mut self,
        choices: Result<Vec<PathBuf>, String>,
        current: Option<&PathBuf>,
    ) {
        match choices {
            Ok(files) => self.files = files.into_iter().filter(|p| Some(p) != current).collect(),
            Err(error) => {
                eprintln!("wallpaper picker: {error}");
                self.scan_failed = true;
            }
        }
    }
    pub(super) fn notice(&self) -> Option<&'static str> {
        self.error
            .or((self.scan_failed && self.page == Page::Wallpaper)
                .then_some("Could not list wallpapers"))
    }
    fn new(page: Page) -> Self {
        Self {
            id: Id::unique(),
            page,
            files: vec![],
            pending: None,
            accept: false,
            selected: 0,
            preview: None,
            preview_epoch: 0,
            preview_task: None,
            scan_failed: false,
            apply_when_ready: false,
            error: None,
        }
    }
    fn count(&self) -> usize {
        match self.page {
            Page::Wallpaper => self.files.len() + 2,
            Page::Sidebar => 2,
            Page::Session => Action::ALL.len(),
        }
    }
    fn cancel(&mut self) {
        self.pending = None;
        self.accept = false;
        self.error = None;
        self.apply_when_ready = false;
    }
    fn switch(&mut self, page: Page) {
        self.cancel();
        self.page = page;
        self.selected = 0;
        self.preview = None;
        self.stop_preview();
        self.preview_epoch += 1;
    }
    fn select(&mut self, index: usize) -> Task<Message> {
        if index >= self.count() || self.pending.is_some() {
            return Task::none();
        }
        self.cancel();
        self.selected = index;
        self.preview_epoch += 1;
        self.preview = None;
        self.stop_preview();
        if self.page != Page::Wallpaper || index < 2 {
            return Task::none();
        }
        let path = self.files[index - 2].clone();
        let (id, epoch) = (self.id, self.preview_epoch);
        let (task, handle) = Task::perform(decode(path, PREVIEW_SIZE), move |result| {
            Message::SettingsPreview(id, epoch, result)
        })
        .abortable();
        self.preview_task = Some(handle.abort_on_drop());
        task
    }
    fn stop_preview(&mut self) {
        if let Some(handle) = self.preview_task.take() {
            handle.abort();
        }
    }
}

async fn decode(path: PathBuf, size: (u32, u32)) -> Result<Handle, &'static str> {
    static SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let permit = SLOT.acquire().await.map_err(|_| "Preview unavailable")?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let pixels = wallpaper::load(&path, size)
            .map_err(|_| "Cannot open this image. Choose another file.")?;
        Ok(Handle::from_rgba(size.0, size.1, pixels.into_raw()))
    })
    .await
    .map_err(|_| "Preview unavailable")?
}

impl App {
    pub(super) fn settings_id(&self) -> Option<Id> {
        self.settings.as_ref().map(|panel| panel.id)
    }
    pub(super) fn settings_status(&self) -> String {
        let Some(panel) = &self.settings else {
            return "settings=false page=none confirm=none".into();
        };
        format!(
            "settings=true page={} confirm={}",
            panel.page.label().to_ascii_lowercase(),
            panel.pending.map_or("none", Action::wire)
        )
    }
    pub(super) fn open_settings(&mut self, page: Page) -> Task<Message> {
        if self.capture.is_active() || self.settings_busy() {
            return Task::none();
        }
        if let Some(panel) = &mut self.settings {
            if panel.page == page || page == Page::Wallpaper {
                return self.close_settings();
            }
            panel.switch(page);
            return Task::none();
        }
        let close = Task::batch([
            self.close(),
            self.close_search(),
            self.close_left_sidebar(),
            self.close_right_sidebar(),
        ]);
        let panel = Panel::new(page);
        let id = panel.id;
        self.settings = Some(panel);
        let settings = NewLayerShellSettings {
            size: Some((740, 500)),
            anchor: Anchor::empty(),
            layer: Layer::Overlay,
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            exclusive_zone: Some(-1),
            namespace: Some("zura-settings".into()),
            ..Default::default()
        };
        let scan = Task::perform(
            async {
                tokio::task::spawn_blocking(preferences::choices)
                    .await
                    .map_err(|_| "picker unavailable".to_owned())?
            },
            move |choices| Message::SettingsChoices(id, choices),
        );
        Task::batch([
            close,
            Task::done(Message::NewLayerShell { settings, id }),
            scan,
        ])
    }
    pub(super) fn close_settings(&mut self) -> Task<Message> {
        self.settings
            .take()
            .map_or_else(Task::none, |p| self.retire_window(p.id))
    }
    pub(super) fn settings_input(&mut self, id: Id, input: Input) -> Task<Message> {
        if self.settings_busy() {
            return Task::none();
        }
        let Some(p) = self.settings.as_mut().filter(|p| p.id == id) else {
            return Task::none();
        };
        match input {
            Input::Close => return self.close_settings(),
            Input::Cancel => p.cancel(),
            Input::Page(page) => p.switch(page),
            Input::Next => p.switch(p.page.next()),
            Input::Accept(accept) if p.pending.is_some() => p.accept = accept,
            Input::Confirm(action) if p.pending == Some(action) => {
                return self.execute_session_action(action);
            }
            Input::Activate if p.pending.is_some() => {
                if p.accept
                    && let Some(action) = p.pending
                {
                    return self.execute_session_action(action);
                }
                p.cancel();
            }
            Input::Move(delta) if p.pending.is_none() => {
                let next = (p.selected as isize + delta).rem_euclid(p.count() as isize) as usize;
                return p.select(next);
            }
            Input::Choose(index) if p.pending.is_none() && index < p.count() => {
                let task = p.select(index);
                if p.page == Page::Wallpaper {
                    return task;
                }
                return self.activate_setting();
            }
            Input::Activate => return self.activate_setting(),
            _ => {}
        }
        Task::none()
    }
    fn activate_setting(&mut self) -> Task<Message> {
        let Some(p) = &mut self.settings else {
            return Task::none();
        };
        let mut next = self.config.clone();
        match p.page {
            Page::Session => {
                p.cancel();
                p.pending = Action::ALL.get(p.selected).copied();
                return Task::none();
            }
            Page::Sidebar if p.selected == 0 => next.show_audio_toggle = !next.show_audio_toggle,
            Page::Sidebar => next.show_game_mode_toggle = !next.show_game_mode_toggle,
            Page::Wallpaper if p.selected == 0 => return self.close_settings(),
            Page::Wallpaper if p.selected == 1 => next.wallpaper = None,
            Page::Wallpaper if p.preview_task.is_some() => {
                p.apply_when_ready = true;
                return Task::none();
            }
            Page::Wallpaper if p.preview.is_none() => return Task::none(),
            Page::Wallpaper => next.wallpaper = p.files.get(p.selected - 2).cloned(),
        }
        let previous = self.config.clone();
        self.saving_settings = true;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    preferences::save(&previous, &next)
                        .inspect_err(|e| eprintln!("settings: {e}"))
                        .map_err(|_| "Could not save. Reload settings and try again.")?;
                    Ok(Box::new(Saved { next }))
                })
                .await
                .map_err(|_| "Could not save settings")?
            },
            Message::SettingsSaved,
        )
    }
    pub(super) fn settings_saved(
        &mut self,
        result: Result<Box<Saved>, &'static str>,
    ) -> Task<Message> {
        self.saving_settings = false;
        let reload = std::mem::take(&mut self.reload_pending);
        let task = self.finish_save(result);
        if reload {
            Task::batch([task, Task::done(Message::Reload)])
        } else {
            task
        }
    }
    fn finish_save(&mut self, result: Result<Box<Saved>, &'static str>) -> Task<Message> {
        match result {
            Err(reason) => {
                if let Some(p) = &mut self.settings {
                    p.error = Some(reason);
                } else {
                    eprintln!("settings: {reason}");
                }
                Task::none()
            }
            Ok(saved) => {
                let changed = self.config.wallpaper != saved.next.wallpaper;
                self.config = saved.next;
                let close = self.close_settings();
                if changed {
                    return Task::batch([close, self.load()]);
                }
                close
            }
        }
    }
    pub(super) fn settings_preview(
        &mut self,
        id: Id,
        epoch: u64,
        res: Result<Handle, &'static str>,
    ) -> Task<Message> {
        if let Some(p) = &mut self.settings
            && p.id == id
            && p.preview_epoch == epoch
            && p.preview_task.is_some()
        {
            p.preview_task = None;
            match res {
                Ok(handle) => p.preview = Some(handle),
                Err(reason) => p.error = Some(reason),
            }
            if std::mem::take(&mut p.apply_when_ready) && p.preview.is_some() {
                return self.activate_setting();
            }
        }
        Task::none()
    }
}

#[derive(Debug, Clone)]
pub(super) struct Saved {
    next: Config,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::main_tests::app;

    #[test]
    fn changing_wallpapers_cancels_pending_preview_and_ignores_late_pixels() {
        let mut app = app();
        let _ = app.open_settings(Page::Wallpaper);
        let p = app.settings.as_mut().unwrap();
        let id = p.id;
        p.files = vec!["one.jpg".into(), "two.png".into()];
        let _task = p.select(2);
        let epoch = p.preview_epoch;
        let first = p.preview_task.as_ref().unwrap().clone();
        let _ = app.settings_input(id, Input::Activate);
        let _ = app.settings_input(id, Input::Move(1));
        assert!(first.is_aborted());
        let stale = Handle::from_rgba(1, 1, vec![0; 4]);
        let _ = app.settings_preview(id, epoch, Ok(stale));
        assert!(app.settings.as_ref().unwrap().preview.is_none());
        assert!(!app.saving_settings);
        let _ = app.settings_input(id, Input::Next);
        let _ = app.settings_preview(id, epoch + 1, Err("stale"));
        assert!(app.settings.as_ref().unwrap().error.is_none());
    }

    #[test]
    fn saving_black_invalidates_in_flight_desktop_decode() {
        let mut app = app();
        app.config.wallpaper = Some("/original.png".into());
        let generation = app.generation;
        let _ = app.open_settings(Page::Wallpaper);
        let id = app.settings_id().unwrap();
        let _ = app.settings_input(id, Input::Choose(1));
        let _ = app.settings_input(id, Input::Activate);
        assert!(app.saving_settings);
        let next = Config {
            wallpaper: None,
            ..app.config.clone()
        };
        let _ = app.settings_saved(Ok(Box::new(Saved { next })));
        let _ = app.update(Message::Wallpaper(
            generation,
            Ok(Handle::from_rgba(1, 1, vec![255; 4])),
        ));
        assert!(app.settings.is_none() && app.wallpaper.is_none() && !app.saving_settings);
    }

    #[test]
    fn applying_wallpaper_reloads_at_desktop_resolution() {
        let mut app = app();
        let before = app.generation;
        let _ = app.open_settings(Page::Wallpaper);
        let next = Config {
            wallpaper: Some("/next.png".into()),
            ..app.config.clone()
        };
        let _ = app.settings_saved(Ok(Box::new(Saved { next: next.clone() })));
        assert_eq!(app.config.wallpaper, next.wallpaper);
        assert_eq!(app.generation, before + 1);
        assert!(app.settings.is_none());
    }
}
