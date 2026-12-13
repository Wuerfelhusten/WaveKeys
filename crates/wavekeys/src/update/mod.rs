// Copyright (c) Modding Forge

//! Updates from the GitHub releases: a check shortly after the start and on
//! request, a dialog that offers the new version, download with SHA-256 check,
//! and a silent run of the installer, which starts WaveKeys again. After an
//! update, the first start shows what changed.

mod changelog;
mod net;
mod release;
mod state;
mod version;

use crate::{
    platform::shell,
    settings::Settings,
    ui::{self, NoteLine, Theme, UpdateDialog, WhatsNewDialog},
};
use anyhow::{Context as _, anyhow, ensure};
use net::Http;
use release::{Installer, Release};
use slint::{CloseRequestResponse, ComponentHandle, ModelRc, Timer, VecModel};
use state::UpdateState;
use std::{
    cell::{Cell, RefCell},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    rc::{Rc, Weak},
    thread,
    time::Duration,
};
use tokio::sync::mpsc;
use tracing::{info, warn};
use version::Version;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

/// Delay of the automatic check, so it does not compete with the start.
const CHECK_DELAY: Duration = Duration::from_secs(5);
/// How long "Installing" shows before WaveKeys exits for the installer.
const EXIT_DELAY: Duration = Duration::from_millis(800);
/// How long a normal shutdown may take after [`EXIT_DELAY`] before the
/// process ends anyway.
const EXIT_GRACE: Duration = Duration::from_secs(3);
const CHANGELOG_URL: &str = "https://github.com/Wuerfelhusten/WaveKeys/blob/master/CHANGELOG.md";
/// Arguments for an unattended run of the Inno Setup installer.
const SILENT_SETUP: [&str; 4] = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"];

/// Results from the worker threads.
enum Message {
    Checked {
        manual: bool,
        result: Result<Option<Release>, String>,
    },
    Progress {
        received: u64,
        total: u64,
    },
    Downloaded(Result<PathBuf, String>),
}

/// Stages of the update dialog, as `ui/dialogs.slint` numbers them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Offered = 0,
    Downloading = 1,
    Installing = 2,
    Failed = 3,
}

pub struct Updater {
    this: Weak<Updater>,
    tx: mpsc::UnboundedSender<Message>,
    settings: Rc<Settings>,
    state: RefCell<UpdateState>,
    offered: RefCell<Option<Release>>,
    dialog: RefCell<Option<UpdateDialog>>,
    stage: Cell<Stage>,
    whats_new: RefCell<Option<WhatsNewDialog>>,
    /// A check or download runs.
    busy: Cell<bool>,
    check_timer: Timer,
}

impl Updater {
    /// Shows "What's new" after an update, schedules the automatic check and
    /// connects the "Check for updates" button. Keep the result alive.
    pub fn start(settings: Rc<Settings>) -> Rc<Self> {
        let (tx, mut messages) = mpsc::unbounded_channel();
        let updater = Rc::new_cyclic(|this| Self {
            this: this.clone(),
            tx,
            settings,
            state: RefCell::new(UpdateState::load()),
            offered: RefCell::new(None),
            dialog: RefCell::new(None),
            stage: Cell::new(Stage::Offered),
            whats_new: RefCell::new(None),
            busy: Cell::new(false),
            check_timer: Timer::default(),
        });

        let this = updater.this.clone();
        if let Err(error) = slint::spawn_local(async move {
            while let Some(message) = messages.recv().await {
                upgrade(&this, |updater| updater.handle(message));
            }
        }) {
            warn!(%error, "updates are disabled");
            return updater;
        }

        let this = updater.this.clone();
        updater.settings.on_check_updates(move || {
            upgrade(&this, |updater| updater.check(true));
        });
        let this = updater.this.clone();
        updater
            .check_timer
            .start(slint::TimerMode::SingleShot, CHECK_DELAY, move || {
                upgrade(&this, |updater| updater.check(false));
            });
        updater.show_whats_new_after_update();
        updater
    }

    fn handle(&self, message: Message) {
        match message {
            Message::Checked { manual, result } => self.checked(manual, result),
            Message::Progress { received, total } => self.progress(received, total),
            Message::Downloaded(result) => self.downloaded(result),
        }
    }

    /// Asks GitHub for a newer release. `manual` checks report their result
    /// in the settings and also offer an ignored version.
    fn check(&self, manual: bool) {
        if self.busy.replace(true) {
            return;
        }
        if manual {
            self.settings
                .set_update_status("Checking for updates…", true);
        }
        let tx = self.tx.clone();
        spawn("update check", move || {
            let result = in_mta(|| {
                let json = Http::new()?.text(&feed_url())?;
                Ok(release::newest(&json, &Version::current())?)
            });
            let _ = tx.send(Message::Checked {
                manual,
                result: result.map_err(|error| format!("{error:#}")),
            });
        });
    }

    fn checked(&self, manual: bool, result: Result<Option<Release>, String>) {
        self.busy.set(false);
        match result {
            Ok(Some(release)) => {
                info!(version = %release.version, "update available");
                if manual {
                    let status = format!("Version {} available", release.version);
                    self.settings.set_update_status(&status, false);
                } else if self.state.borrow().is_ignored(&release.version) {
                    info!(version = %release.version, "update ignored by the user");
                    return;
                }
                self.offer(release);
            }
            Ok(None) => {
                info!(manual, "WaveKeys is up to date");
                if manual {
                    self.settings
                        .set_update_status("WaveKeys is up to date", false);
                }
            }
            Err(error) => {
                warn!(%error, "update check failed");
                if manual {
                    self.settings
                        .set_update_status("Could not check for updates", false);
                }
            }
        }
    }

    fn offer(&self, release: Release) {
        let Some(dialog) = self.dialog() else { return };
        dialog.set_version(release.version.to_string().into());
        dialog.set_current(Version::current().to_string().into());
        dialog.set_has_installer(release.installer.is_some());
        self.set_stage(&dialog, Stage::Offered);
        *self.offered.borrow_mut() = Some(release);
        show(&dialog);
    }

    /// The update dialog, created on first use.
    fn dialog(&self) -> Option<UpdateDialog> {
        if let Some(dialog) = self.dialog.borrow().as_ref() {
            return Some(dialog.clone_strong());
        }
        let dialog = match UpdateDialog::new() {
            Ok(dialog) => dialog,
            Err(error) => {
                warn!(%error, "could not create the update dialog");
                return None;
            }
        };
        ui::style(&dialog.global::<Theme<'_>>());
        let this = self.this.clone();
        dialog.on_download(move || upgrade(&this, Self::download));
        let this = self.this.clone();
        dialog.on_ignore(move || upgrade(&this, Self::ignore));
        let this = self.this.clone();
        dialog.on_open_release(move || {
            upgrade(&this, |updater| {
                if let Some(release) = updater.offered.borrow().as_ref() {
                    shell::open(&release.page);
                }
            });
        });
        let this = self.this.clone();
        dialog.on_dismiss(move || upgrade(&this, Self::close_dialog));
        let this = self.this.clone();
        dialog.window().on_close_requested(move || {
            let mut response = CloseRequestResponse::HideWindow;
            upgrade(&this, |updater| {
                if matches!(updater.stage.get(), Stage::Downloading | Stage::Installing) {
                    // Closing would hide an update that still runs.
                    response = CloseRequestResponse::KeepWindowShown;
                } else {
                    updater.release_dialog();
                }
            });
            response
        });
        *self.dialog.borrow_mut() = Some(dialog.clone_strong());
        Some(dialog)
    }

    fn set_stage(&self, dialog: &UpdateDialog, stage: Stage) {
        self.stage.set(stage);
        dialog.set_stage(stage as i32);
    }

    fn ignore(&self) {
        if let Some(release) = self.offered.borrow().as_ref() {
            info!(version = %release.version, "ignoring update");
            let mut state = self.state.borrow_mut();
            state.ignored = Some(release.version.to_string());
            state.save();
        }
        self.close_dialog();
    }

    fn close_dialog(&self) {
        if let Some(dialog) = self.dialog.borrow().as_ref() {
            let _ = dialog.hide();
        }
        self.release_dialog();
    }

    /// Drops the dialog after the current event, freeing its window.
    fn release_dialog(&self) {
        let this = self.this.clone();
        Timer::single_shot(Duration::ZERO, move || {
            upgrade(&this, |updater| {
                let visible = updater
                    .dialog
                    .borrow()
                    .as_ref()
                    .is_some_and(|dialog| dialog.window().is_visible());
                if !visible {
                    updater.dialog.borrow_mut().take();
                }
            });
        });
    }

    fn download(&self) {
        let Some(release) = self.offered.borrow().clone() else {
            return;
        };
        let Some(installer) = release.installer else {
            shell::open(&release.page);
            self.close_dialog();
            return;
        };
        if self.busy.replace(true) {
            return;
        }
        if let Some(dialog) = self.dialog() {
            dialog.set_progress(0.0);
            dialog.set_progress_text(megabytes(0, installer.size).into());
            self.set_stage(&dialog, Stage::Downloading);
        }
        info!(url = %installer.url, "downloading update");
        let tx = self.tx.clone();
        spawn("update download", move || {
            let result = in_mta(|| fetch_installer(&installer, &tx));
            let _ = tx.send(Message::Downloaded(
                result.map_err(|error| format!("{error:#}")),
            ));
        });
    }

    fn progress(&self, received: u64, total: u64) {
        if let Some(dialog) = self.dialog.borrow().as_ref() {
            dialog.set_progress(if total == 0 {
                0.0
            } else {
                received as f32 / total as f32
            });
            dialog.set_progress_text(megabytes(received, total).into());
        }
    }

    fn downloaded(&self, result: Result<PathBuf, String>) {
        self.busy.set(false);
        let Some(dialog) = self.dialog() else { return };
        let started = result.and_then(|setup| {
            info!(setup = %setup.display(), "starting the installer");
            Command::new(&setup)
                .args(SILENT_SETUP)
                .spawn()
                .map_err(|error| format!("Could not start the installer: {error}"))
        });
        match started {
            Ok(_) => {
                self.set_stage(&dialog, Stage::Installing);
                // The installer replaces this program and starts it again.
                info!("exiting for the installer");
                Timer::single_shot(EXIT_DELAY, || {
                    if let Err(error) = slint::quit_event_loop() {
                        warn!(%error, "could not stop the event loop");
                    }
                });
                // Waiting for the installer to close WaveKeys takes it about 30
                // seconds; never let a stuck shutdown hold up the update.
                spawn("update exit", || {
                    thread::sleep(EXIT_DELAY + EXIT_GRACE);
                    warn!("WaveKeys did not stop in time; exiting for the installer");
                    std::process::exit(0);
                });
            }
            Err(error) => {
                warn!(%error, "update failed");
                dialog.set_error(error.into());
                self.set_stage(&dialog, Stage::Failed);
                show(&dialog);
            }
        }
    }

    /// Shows the changes since the previous version if this start follows an
    /// update.
    fn show_whats_new_after_update(&self) {
        let previous = {
            let mut state = self.state.borrow_mut();
            let recorded = state.last_version.clone();
            let previous = state.take_previous_version();
            if state.last_version != recorded {
                state.save();
            }
            previous
        };
        let Some(previous) = previous else { return };
        let current = Version::current();
        let mut lines = changelog::since(&previous, &current);
        if lines.is_empty() {
            return;
        }
        // A single version is already in the title.
        if lines
            .iter()
            .filter(|line| line.kind == changelog::Kind::Version)
            .count()
            == 1
        {
            lines.retain(|line| line.kind != changelog::Kind::Version);
        }
        let model: Vec<NoteLine> = lines
            .into_iter()
            .map(|line| NoteLine {
                kind: match line.kind {
                    changelog::Kind::Version => 0,
                    changelog::Kind::Section => 1,
                    changelog::Kind::Bullet => 2,
                    changelog::Kind::Paragraph => 3,
                },
                text: line.text.into(),
            })
            .collect();

        let dialog = match WhatsNewDialog::new() {
            Ok(dialog) => dialog,
            Err(error) => {
                warn!(%error, "could not create the What's new dialog");
                return;
            }
        };
        info!(%previous, %current, "showing what's new");
        ui::style(&dialog.global::<Theme<'_>>());
        dialog.set_version(current.to_string().into());
        dialog.set_lines(ModelRc::new(VecModel::from(model)));
        dialog.on_open_changelog(|| shell::open(CHANGELOG_URL));
        let this = self.this.clone();
        dialog.on_dismiss(move || upgrade(&this, Self::close_whats_new));
        let this = self.this.clone();
        dialog.window().on_close_requested(move || {
            upgrade(&this, Self::close_whats_new);
            CloseRequestResponse::HideWindow
        });
        show(&dialog);
        *self.whats_new.borrow_mut() = Some(dialog);
    }

    fn close_whats_new(&self) {
        if let Some(dialog) = self.whats_new.borrow().as_ref() {
            let _ = dialog.hide();
        }
        let this = self.this.clone();
        Timer::single_shot(Duration::ZERO, move || {
            upgrade(&this, |updater| {
                updater.whats_new.borrow_mut().take();
            });
        });
    }
}

/// Downloads the installer, checks its SHA-256 and saves it to the temporary
/// folder.
fn fetch_installer(
    installer: &Installer,
    tx: &mpsc::UnboundedSender<Message>,
) -> anyhow::Result<PathBuf> {
    let http = Http::new()?;
    let expected = if let Some(hash) = &installer.sha256 {
        hash.clone()
    } else {
        let url = installer
            .checksum_url
            .as_deref()
            .ok_or_else(|| anyhow!("the release has no checksum for {}", installer.name))?;
        release::parse_checksum(&http.text(url)?)
            .ok_or_else(|| anyhow!("invalid checksum file {url}"))?
    };
    let progress = tx.clone();
    let size = installer.size;
    let download = http.download(&installer.url, move |received, total| {
        let _ = progress.send(Message::Progress {
            received,
            total: total.unwrap_or(size),
        });
    })?;
    ensure!(
        download.sha256 == expected,
        "the download is damaged (SHA-256 {} instead of {expected})",
        download.sha256
    );
    // Only the file name of the asset; it must not choose the folder.
    let name = Path::new(&installer.name)
        .file_name()
        .context("invalid installer name")?;
    let path = env::temp_dir().join(name);
    fs::write(&path, &download.bytes)
        .with_context(|| format!("save the installer to {}", path.display()))?;
    Ok(path)
}

/// The release list, overridable in debug builds for tests against a local
/// server: `WAVEKEYS_UPDATE_FEED=http://127.0.0.1:8000/releases.json`.
fn feed_url() -> String {
    if cfg!(debug_assertions)
        && let Ok(url) = env::var("WAVEKEYS_UPDATE_FEED")
    {
        return url;
    }
    release::RELEASES_URL.to_owned()
}

/// Runs `work` on a thread with the Windows Runtime initialized.
fn in_mta<T>(work: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    // SAFETY: initializes this worker thread; balanced by `RoUninitialize`
    // after `work` has dropped all Windows Runtime objects.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.context("initialize Windows Runtime")?;
    let result = work();
    // SAFETY: pairs the successful `RoInitialize` above.
    unsafe { RoUninitialize() };
    result
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = thread::Builder::new().name(name.to_owned()).spawn(work) {
        warn!(%error, "could not start the {name} thread");
    }
}

fn show<C>(dialog: &C)
where
    C: ComponentHandle + 'static,
    for<'a> Theme<'a>: slint::Global<'a, C>,
{
    if let Err(error) = dialog.show() {
        warn!(%error, "could not show a dialog");
        return;
    }
    ui::present(dialog, true);
}

fn megabytes(received: u64, total: u64) -> String {
    let mb = |bytes: u64| bytes as f64 / 1_048_576.0;
    format!("{:.1} MB of {:.1} MB", mb(received), mb(total))
}

fn upgrade(updater: &Weak<Updater>, action: impl FnOnce(&Updater)) {
    if let Some(updater) = updater.upgrade() {
        action(&updater);
    }
}
