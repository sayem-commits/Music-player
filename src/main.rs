#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod audio;
mod library;
mod media_controls;
mod script_text;
mod theme;

use audio::{
    AudioCommand,
    AudioEngine,
    AudioEvent,
};

use library::{
    format_time,
    is_audio,
    read_track,
    shorten,
    ArtworkLoader,
    LibraryEvent,
    LibraryScanner,
    RepeatMode,
    SavedState,
    TextSize,
    AUDIO_EXTENSIONS,
};

use media_controls::{
    MediaAction,
    MediaControls,
    MediaSnapshot,
    MediaStatus,
};

use theme::{
    ModeIcon,
    NavIcon,
    Palette,
    TransportIcon,
};

use eframe::egui::{
    self,
    Color32,
    RichText,
};

use rand::seq::SliceRandom;

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;

use std::sync::mpsc::{
    self,
    Receiver,
    Sender,
};

use std::time::{Duration, Instant};

const APP_NAME: &str = "Aurora Music";
const DEVELOPER_NAME: &str = "SAYEM";
const DEVELOPER_GITHUB: &str = "https://github.com/sayem-commits";

const STORAGE_KEY: &str = "aurora_music_state";

fn application_icon() -> egui::IconData {
    let image = image::load_from_memory(
        include_bytes!("../assets/aurora-music-icon.png"),
    )
    .expect("embedded Aurora Music icon must be a valid image")
    .into_rgba8();

    egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    }
}

fn startup_audio_paths(args: impl IntoIterator<Item = OsString>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();

    args.into_iter()
        .map(PathBuf::from)
        .filter(|path| path.is_file() && is_audio(path))
        .map(|path| path.canonicalize().unwrap_or(path))
        .filter(|path| seen.insert(path.clone()))
        .collect()
}

#[cfg(windows)]
fn open_windows_default_apps_settings() -> Result<(), String> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let result = unsafe {
        ShellExecuteW(
            windows::Win32::Foundation::HWND::default(),
            w!("open"),
            w!("ms-settings:defaultapps"),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    if result.0 as usize <= 32 {
        Err("Windows could not open Default apps settings. Open Settings → Apps → Default apps manually.".to_owned())
    } else {
        Ok(())
    }
}

fn main() -> eframe::Result<()> {
    let startup_files = startup_audio_paths(std::env::args_os().skip(1));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_icon(std::sync::Arc::new(application_icon()))
            .with_inner_size([1240.0, 810.0])
            .with_min_inner_size([520.0, 460.0])
            .with_resizable(true),

        vsync: true,

        renderer: eframe::Renderer::Glow,

        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            Ok(Box::new(
                Aurora::new(cc, startup_files),
            ))
        }),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Library,
    Favorites,
    Queue,
    NowPlaying,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum SortMode {
    Added,
    Title,
    Artist,
    Album,
    Duration,
}

fn restore_queue_order(queue: &mut [usize], original_order: &[usize]) {
    let mut positions = HashMap::with_capacity(original_order.len());

    for (position, index) in original_order.iter().enumerate() {
        positions.entry(*index).or_insert(position);
    }

    queue.sort_by_key(|index| {
        positions.get(index).copied().unwrap_or(usize::MAX)
    });
}

fn next_queue_position(
    current: Option<usize>,
    queue_len: usize,
    repeat_all: bool,
    automatic: bool,
) -> Option<usize> {
    if queue_len == 0 {
        return None;
    }

    let next = current
        .map(|position| position.saturating_add(1))
        .unwrap_or(0);

    if next < queue_len {
        Some(next)
    } else if repeat_all || !automatic {
        Some(0)
    } else {
        None
    }
}

fn previous_queue_position(
    current: Option<usize>,
    queue_len: usize,
) -> Option<usize> {
    if queue_len == 0 {
        return None;
    }

    match current {
        Some(position) if position > 0 && position < queue_len => {
            Some(position - 1)
        }

        _ => Some(queue_len - 1),
    }
}

fn progress_fraction(position: f64, duration: f64) -> Option<f32> {
    if !position.is_finite()
        || !duration.is_finite()
        || duration <= 0.0
    {
        return None;
    }

    Some((position / duration).clamp(0.0, 1.0) as f32)
}

struct Aurora {
    state: SavedState,

    audio: AudioEngine,

    media_controls: MediaControls,

    scanner: LibraryScanner,

    artwork_loader: ArtworkLoader,

    artwork: Option<egui::TextureHandle>,

    script_text_cache: script_text::ScriptTextCache,

    page: Page,

    sort_mode: SortMode,

    search: String,

    search_open: bool,

    search_focus_requested: bool,

    visible: Vec<usize>,

    queue: Vec<usize>,

    queue_order: Vec<usize>,

    queue_position: Option<usize>,

    current: Option<usize>,

    playback_id: u64,

    playing: bool,

    loading: bool,

    loaded: bool,

    position: f64,

    duration: f64,

    seek_preview: Option<f64>,

    muted: bool,

    scanning: bool,

    dialog_open: bool,

    dialog_sender: Sender<Vec<PathBuf>>,

    dialog_receiver: Receiver<Vec<PathBuf>>,

    error: Option<String>,

    confirm_clear: bool,

    sleep_duration_minutes: u16,

    sleep_deadline: Option<Instant>,

    sleep_timer_expired: bool,
}

fn metadata_label(
    cache: &mut script_text::ScriptTextCache,
    ui: &mut egui::Ui,
    text: &str,
    font_size: f32,
    color: Color32,
    maximum_graphemes: usize,
    strong: bool,
) {
    let max_width = ui.available_width().max(1.0);
    if cache.label(ui, text, font_size, color, max_width) {
        return;
    }

    let rich_text = RichText::new(shorten(text, maximum_graphemes))
        .size(font_size)
        .color(color);
    if strong {
        ui.label(rich_text.strong());
    } else {
        ui.label(rich_text);
    }
}

impl Aurora {
    fn new(
        cc: &eframe::CreationContext<'_>,
        startup_files: Vec<PathBuf>,
    ) -> Self {
        let mut state: SavedState = cc.storage
            .and_then(|storage| {
                eframe::get_value(
                    storage,
                    STORAGE_KEY,
                )
            })
            .unwrap_or_default();

        state.accent = state.accent.min(
            theme::ACCENTS.len() - 1,
        );

        state.volume = state.volume.clamp(
            0.0,
            1.0,
        );

        let mut startup_track = None;
        for path in startup_files {
            let index = match state.tracks
                .iter()
                .position(|track| track.path == path)
            {
                Some(index) => index,
                None => {
                    let index = state.tracks.len();
                    state.tracks.push(read_track(&path));
                    index
                }
            };

            if startup_track.is_none() {
                startup_track = Some(index);
            }
        }

        theme::install_script_fonts(&cc.egui_ctx);

        theme::apply(
            &cc.egui_ctx,
            state.dark_mode,
            state.accent,
            state.text_size.scale(),
        );

        let (dialog_sender, dialog_receiver) =
            mpsc::channel();

        let visible = (
            0..state.tracks.len()
        )
        .collect();

        let mut app = Self {
            state,

            audio: AudioEngine::new(
                cc.egui_ctx.clone(),
            ),

            media_controls: MediaControls::new(
                cc.egui_ctx.clone(),
            ),

            scanner: LibraryScanner::new(),

            artwork_loader: ArtworkLoader::new(
                cc.egui_ctx.clone(),
            ),

            artwork: None,

            script_text_cache: script_text::ScriptTextCache::new(),

            page: Page::Home,

            sort_mode: SortMode::Added,

            search: String::new(),

            search_open: false,

            search_focus_requested: false,

            visible,

            queue: Vec::new(),

            queue_order: Vec::new(),

            queue_position: None,

            current: None,

            playback_id: 0,

            playing: false,

            loading: false,

            loaded: false,

            position: 0.0,

            duration: 0.0,

            seek_preview: None,

            muted: false,

            scanning: false,

            dialog_open: false,

            dialog_sender,

            dialog_receiver,

            error: None,

            confirm_clear: false,

            sleep_duration_minutes: 30,

            sleep_deadline: None,

            sleep_timer_expired: false,
        };

        if let Some(index) = startup_track {
            app.start_visible(index);
        }

        app
    }

    fn update_sleep_timer(&mut self, ctx: &egui::Context) {
        let Some(deadline) = self.sleep_deadline else {
            return;
        };

        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            self.sleep_deadline = None;
            self.sleep_timer_expired = true;

            if self.loaded && self.playing {
                self.audio.send(AudioCommand::Toggle);
            } else if self.loading {
                self.audio.send(AudioCommand::Stop);
                self.loading = false;
                self.loaded = false;
                self.playing = false;
            }
        } else {
            ctx.request_repaint_after(remaining.min(Duration::from_secs(1)));
        }
    }

    fn start_sleep_timer(&mut self) {
        let duration = Duration::from_secs(
            u64::from(self.sleep_duration_minutes) * 60,
        );
        self.sleep_deadline = Some(Instant::now() + duration);
        self.sleep_timer_expired = false;
    }

    fn cancel_sleep_timer(&mut self) {
        self.sleep_deadline = None;
        self.sleep_timer_expired = false;
    }

    fn effective_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.state.volume
        }
    }

    fn set_volume(&mut self, volume: f32) {
        self.state.volume = volume.clamp(
            0.0,
            1.0,
        );

        self.muted = false;

        self.audio.send(
            AudioCommand::Volume(
                self.effective_volume(),
            ),
        );
    }

    fn toggle_mute(&mut self) {
        self.muted = !self.muted;

        self.audio.send(
            AudioCommand::Volume(
                self.effective_volume(),
            ),
        );
    }

    fn play_index(&mut self, index: usize) {
        let Some(track) =
            self.state.tracks.get(index)
        else {
            return;
        };

        let path = track.path.clone();

        let duration = track.duration;

        self.playback_id =
            self.playback_id.wrapping_add(1);

        self.current = Some(index);

        self.position = 0.0;
        self.duration = duration;

        self.playing = false;
        self.loading = true;
        self.loaded = false;

        self.seek_preview = None;

        self.artwork = None;

        self.error = None;

        self.audio.send(
            AudioCommand::Play {
                id: self.playback_id,
                path: path.clone(),
                volume: self.effective_volume(),
            },
        );

        if self.state.show_artwork {
            self.artwork_loader.load(
                self.playback_id,
                path,
            );
        }
    }

    fn start_visible(
        &mut self,
        index: usize,
    ) {
        if self.visible.is_empty() {
            return;
        }

        self.queue_order = self.visible.clone();
        self.queue = self.queue_order.clone();

        if self.state.shuffle {
            self.queue.retain(
                |value| *value != index,
            );

            self.queue.shuffle(
                &mut rand::thread_rng(),
            );

            self.queue.insert(0, index);
        }

        self.queue_position =
            self.queue.iter().position(
                |value| *value == index,
            );

        self.play_index(index);
    }

    fn play_all(&mut self) {
        if self.visible.is_empty() {
            return;
        }

        let first = if self.state.shuffle {
            self.visible
                .choose(
                    &mut rand::thread_rng(),
                )
                .copied()
        } else {
            self.visible.first().copied()
        };

        if let Some(index) = first {
            self.start_visible(index);
        }
    }

    fn toggle_playback(&mut self) {
        if self.loaded || self.loading {
            self.audio.send(
                AudioCommand::Toggle,
            );
        } else if let Some(index) = self.current {
            self.play_index(index);
        } else if !self.queue.is_empty() {
            self.queue_position = Some(0);

            self.play_index(self.queue[0]);
        } else {
            self.play_all();
        }
    }

    fn media_play(&mut self) {
        if self.loaded {
            if !self.playing {
                self.audio.send(AudioCommand::Toggle);
            }
        } else if self.loading {
            return;
        } else if let Some(index) = self.current {
            self.play_index(index);
        } else if let Some(index) = self.queue.first().copied() {
            self.queue_position = Some(0);
            self.play_index(index);
        } else {
            self.play_all();
        }
    }

    fn media_pause(&mut self) {
        if self.playing || self.loading {
            self.audio.send(AudioCommand::Toggle);
        }
    }

    fn sync_media_controls(&mut self) {
        while let Some(action) = self.media_controls.receive() {
            match action {
                MediaAction::Play => self.media_play(),
                MediaAction::Pause => self.media_pause(),
                MediaAction::Next => self.next_track(false),
                MediaAction::Previous => self.previous_track(),
                MediaAction::Seek(position) => self.seek(position),
            }
        }

        let snapshot = if let Some(index) = self.current {
            let track = &self.state.tracks[index];
            let status = if self.loading {
                MediaStatus::Changing
            } else if self.playing {
                MediaStatus::Playing
            } else if self.loaded {
                MediaStatus::Paused
            } else {
                MediaStatus::Stopped
            };

            MediaSnapshot {
                title: Some(track.title.clone()),
                artist: track.artist.clone(),
                album: track.album.clone(),
                status,
                position: self.position,
                duration: if self.duration > 0.0 {
                    self.duration
                } else {
                    track.duration
                },
                can_next: !self.queue.is_empty(),
                can_previous: !self.queue.is_empty(),
            }
        } else {
            MediaSnapshot::default()
        };

        self.media_controls.update(snapshot);
    }

    fn seek(&mut self, seconds: f64) {
        if self.duration <= 0.0 || !self.loaded {
            return;
        }

        let position = seconds.clamp(
            0.0,
            self.duration,
        );

        self.position = position;

        self.audio.send(
            AudioCommand::Seek(position),
        );
    }

    fn next_track(&mut self, automatic: bool) {
        if automatic
            && self.state.repeat == RepeatMode::One
        {
            if let Some(index) = self.current {
                self.play_index(index);
                return;
            }
        }

        if self.queue.is_empty() {
            if !automatic {
                self.play_all();
            }

            return;
        }

        let Some(position) = next_queue_position(
            self.queue_position,
            self.queue.len(),
            self.state.repeat == RepeatMode::All,
            automatic,
        ) else {
            self.playing = false;
            self.loading = false;
            self.loaded = false;
            self.position = 0.0;

            return;
        };

        self.queue_position = Some(position);

        self.play_index(self.queue[position]);
    }

    fn previous_track(&mut self) {
        if self.position > 3.0 && self.loaded {
            self.seek(0.0);
            return;
        }

        self.skip_to_previous_track();
    }

    fn skip_to_previous_track(&mut self) {
        if self.queue.is_empty() {
            return;
        }

        let Some(position) = previous_queue_position(
            self.queue_position,
            self.queue.len(),
        ) else {
            return;
        };

        self.queue_position = Some(position);
        self.play_index(self.queue[position]);
    }

    fn toggle_shuffle(&mut self) {
        self.state.shuffle =
            !self.state.shuffle;

        let start = self.queue_position
            .map(|position| position + 1)
            .unwrap_or(0);

        if start < self.queue.len() {
            if self.state.shuffle {
                self.queue[start..].shuffle(
                    &mut rand::thread_rng(),
                );
            } else {
                restore_queue_order(
                    &mut self.queue[start..],
                    &self.queue_order,
                );
            }
        }
    }

    fn toggle_favorite(&mut self, index: usize) {
        if let Some(track) =
            self.state.tracks.get_mut(index)
        {
            track.favorite = !track.favorite;
        }

        self.rebuild_visible();
    }

    fn rebuild_visible(&mut self) {
        let query = self.search
            .trim()
            .to_lowercase();

        self.visible = self.state.tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| {
                if self.page == Page::Favorites
                    && !track.favorite
                {
                    return false;
                }

                if query.is_empty() {
                    return true;
                }

                track.title
                    .to_lowercase()
                    .contains(&query)

                    || track.artist
                        .to_lowercase()
                        .contains(&query)

                    || track.album
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|(index, _)| index)
            .collect();

        let tracks = &self.state.tracks;

        match self.sort_mode {
            SortMode::Added => {}

            SortMode::Title => {
                self.visible.sort_by_cached_key(
                    |index| {
                        tracks[*index]
                            .title
                            .to_lowercase()
                    },
                );
            }

            SortMode::Artist => {
                self.visible.sort_by_cached_key(
                    |index| {
                        tracks[*index]
                            .artist
                            .to_lowercase()
                    },
                );
            }

            SortMode::Album => {
                self.visible.sort_by_cached_key(
                    |index| {
                        tracks[*index]
                            .album
                            .to_lowercase()
                    },
                );
            }

            SortMode::Duration => {
                self.visible.sort_by(
                    |a, b| {
                        tracks[*a]
                            .duration
                            .total_cmp(
                                &tracks[*b].duration,
                            )
                    },
                );
            }
        }
    }

    fn change_page(&mut self, page: Page) {
        self.page = page;
        self.search_open = self.search_open || !self.search.is_empty();
        self.rebuild_visible();
    }

    fn import_paths(
        &mut self,
        paths: Vec<PathBuf>,
        ctx: &egui::Context,
    ) {
        if paths.is_empty() || self.scanning {
            return;
        }

        let existing: HashSet<PathBuf> = self
            .state
            .tracks
            .iter()
            .map(|track| track.path.clone())
            .collect();

        self.scanning = true;

        self.scanner.start(
            paths,
            existing,
            ctx.clone(),
        );
    }

    fn open_dialog(
        &mut self,
        folder: bool,
        ctx: &egui::Context,
    ) {
        if self.dialog_open || self.scanning {
            return;
        }

        self.dialog_open = true;

        let sender = self.dialog_sender.clone();

        let ctx = ctx.clone();

        std::thread::spawn(move || {
            let paths = if folder {
                rfd::FileDialog::new()
                    .set_title("Select Music Folder")
                    .pick_folder()
                    .into_iter()
                    .collect()
            } else {
                rfd::FileDialog::new()
                    .set_title("Add Music")
                    .add_filter(
                        "Audio Files",
                        AUDIO_EXTENSIONS,
                    )
                    .pick_files()
                    .unwrap_or_default()
            };

            let _ = sender.send(paths);

            ctx.request_repaint();
        });
    }

    fn process_events(
        &mut self,
        ctx: &egui::Context,
    ) {
        while let Some(event) = self.audio.receive() {
            match event {
                AudioEvent::Started {
                    id,
                    duration,
                } if id == self.playback_id => {
                    self.playing = true;
                    self.loading = false;
                    self.loaded = true;

                    if duration > 0.0 {
                        self.duration = duration;
                    }
                }

                AudioEvent::Position {
                    id,
                    seconds,
                } if id == self.playback_id => {
                    self.position = seconds;
                }

                AudioEvent::Playing {
                    id,
                    value,
                } if id == self.playback_id => {
                    self.playing = value;
                }

                AudioEvent::Finished {
                    id,
                } if id == self.playback_id => {
                    self.playing = false;
                    self.loading = false;
                    self.loaded = false;

                    if self.state.auto_advance {
                        self.next_track(true);
                    }
                }

                AudioEvent::Error {
                    id,
                    message,
                } if id == self.playback_id => {
                    self.error = Some(message);

                    self.playing = false;
                    self.loading = false;
                    self.loaded = false;
                }

                AudioEvent::Warning {
                    id,
                    message,
                } if id == self.playback_id => {
                    self.error = Some(message);
                }

                AudioEvent::DeviceError {
                    id,
                    message,
                } if id == self.playback_id => {
                    self.error = Some(message);

                    self.playing = false;
                    self.loading = false;
                    self.loaded = false;
                }

                _ => {}
            }
        }

        while let Ok(paths) =
            self.dialog_receiver.try_recv()
        {
            self.dialog_open = false;

            self.import_paths(paths, ctx);
        }

        let mut changed = false;

        while let Some(event) = self.scanner.receive() {
            match event {
                LibraryEvent::Tracks(tracks) => {
                    self.state.tracks.extend(tracks);

                    changed = true;
                }

                LibraryEvent::Warnings { count, examples } => {
                    let message = if examples.is_empty() {
                        format!(
                            "Import completed with {} warning(s).",
                            count
                        )
                    } else {
                        format!(
                            "Import completed with {} warning(s). Examples: {}",
                            count,
                            examples.join("; ")
                        )
                    };

                    self.error = Some(message);
                }

                LibraryEvent::Finished => {
                    self.scanning = false;
                }
            }
        }

        if changed {
            self.rebuild_visible();
        }

        while let Some((id, image)) =
            self.artwork_loader.receive()
        {
            if id != self.playback_id
                || !self.state.show_artwork
            {
                continue;
            }

            self.artwork = image.map(|image| {
                ctx.load_texture(
                    format!("cover-{}", id),
                    image,
                    egui::TextureOptions::LINEAR,
                )
            });
        }
    }

    fn keyboard(
        &mut self,
        ctx: &egui::Context,
    ) {
        if ctx.wants_keyboard_input() {
            return;
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::Space)
        }) {
            if self.current.is_some() {
                self.toggle_playback();
            }
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::ArrowRight)
        }) {
            if ctx.input(|i| i.modifiers.ctrl) {
                self.seek(self.position + 5.0);
            } else {
                self.next_track(false);
            }
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::ArrowLeft)
        }) {
            if ctx.input(|i| i.modifiers.ctrl) {
                self.seek(self.position - 5.0);
            } else {
                self.skip_to_previous_track();
            }
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::ArrowUp)
        }) {
            self.set_volume(
                self.state.volume + 0.05,
            );
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::ArrowDown)
        }) {
            self.set_volume(
                self.state.volume - 0.05,
            );
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::M)
        }) {
            self.toggle_mute();
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::N)
        }) {
            self.next_track(false);
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::P)
        }) {
            self.skip_to_previous_track();
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::S)
        }) {
            self.toggle_shuffle();
        }

        if ctx.input(|i| {
            i.key_pressed(egui::Key::R)
        }) {
            self.state.repeat =
                self.state.repeat.next();
        }

        if ctx.input(|i| {
            i.modifiers.command
                && i.key_pressed(egui::Key::O)
        }) {
            self.open_dialog(false, ctx);
        }

        if ctx.input(|i| {
            i.modifiers.command
                && i.key_pressed(egui::Key::F)
        }) {
            self.page = Page::Library;
            self.search_open = true;
            self.search_focus_requested = true;
            self.rebuild_visible();
        }
    }

    fn sidebar(
        &mut self,
        ctx: &egui::Context,
        colors: Palette,
    ) {
        let narrow = ctx.screen_rect().width() < 600.0;
        let width = if narrow { 64.0 } else { 78.0 };
        let margin = if narrow { 4.0 } else { 8.0 };

        egui::SidePanel::left("navigation")
            .exact_width(width)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(colors.sidebar)
                    .inner_margin(margin),
            )
            .show(ctx, |ui| {
                ui.add_space(10.0);

                ui.vertical_centered(|ui| {
                    theme::artwork(
                        ui,
                        None,
                        40.0,
                        colors,
                    );
                });

                ui.add_space(20.0);

                for (page, icon, label) in [
                    (Page::Home, NavIcon::Home, "Home"),
                    (Page::Library, NavIcon::Library, "Music Library"),
                    (Page::Favorites, NavIcon::Favorites, "Favorites"),
                    (Page::Queue, NavIcon::Queue, "Play Queue"),
                    (Page::NowPlaying, NavIcon::NowPlaying, "Now Playing"),
                ] {
                    if theme::nav_button(
                        ui,
                        icon,
                        label,
                        self.page == page,
                        colors,
                    ) {
                        self.change_page(page);
                    }
                }

                ui.add_space(12.0);

                if theme::nav_button(
                    ui,
                    NavIcon::AddMusic,
                    "Add Music",
                    false,
                    colors,
                ) {
                    self.open_dialog(false, ctx);
                }

                if theme::nav_button(
                    ui,
                    NavIcon::Folder,
                    "Add Folder",
                    false,
                    colors,
                ) {
                    self.open_dialog(true, ctx);
                }

                ui.with_layout(
                    egui::Layout::bottom_up(egui::Align::LEFT),
                    |ui| {
                        if theme::nav_button(
                            ui,
                            NavIcon::Settings,
                            "Settings",
                            self.page == Page::Settings,
                            colors,
                        ) {
                            self.change_page(Page::Settings);
                        }
                    },
                );
            });
    }

    fn player_bar(
        &mut self,
        ctx: &egui::Context,
        colors: Palette,
    ) {
        let compact = ctx.screen_rect().width() < 920.0;
        let height = if compact { 116.0 } else { 128.0 };
        let horizontal_margin = if compact { 14.0 } else { 22.0 };
        let vertical_margin = if compact { 8.0 } else { 10.0 };

        egui::TopBottomPanel::bottom("player_bar")
            .exact_height(height)
            .frame(
                egui::Frame::none()
                    .fill(colors.surface)
                    .inner_margin(egui::Margin::symmetric(
                        horizontal_margin,
                        vertical_margin,
                    )),
            )
            .show(ctx, |ui| {
                let duration = self.duration.max(0.0);
                let mut value = self.seek_preview
                    .unwrap_or(self.position)
                    .max(0.0);

                if duration > 0.0 {
                    value = value.min(duration);
                }

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format_time(value))
                            .size(12.0)
                            .color(colors.secondary),
                    );

                    let width = (ui.available_width() - 54.0).max(48.0);
                    let (bar_rect, response) = ui.allocate_exact_size(
                        egui::vec2(width, 26.0),
                        egui::Sense::click_and_drag(),
                    );
                    let track_rect = egui::Rect::from_center_size(
                        bar_rect.center(),
                        egui::vec2(bar_rect.width(), 8.0),
                    );

                    if duration > 0.0
                        && self.loaded
                        && (response.dragged()
                            || response.drag_stopped()
                            || response.clicked())
                    {
                        if let Some(pointer) = response.interact_pointer_pos() {
                            let fraction = (
                                (pointer.x - track_rect.left())
                                    / track_rect.width().max(1.0)
                            )
                            .clamp(0.0, 1.0);
                            value = f64::from(fraction) * duration;
                        }

                        if response.dragged() {
                            self.seek_preview = Some(value);
                        }

                        if response.drag_stopped() || response.clicked() {
                            self.seek_preview = None;
                            self.seek(value);
                        }
                    }

                    let painter = ui.painter();
                    painter.rect_filled(
                        track_rect,
                        4.0,
                        colors.progress_track,
                    );

                    if let Some(progress) = progress_fraction(value, duration) {
                        let filled_width = track_rect.width() * progress;
                        if filled_width > 0.0 {
                            let fill_rect = egui::Rect::from_min_max(
                                track_rect.min,
                                egui::pos2(
                                    track_rect.left() + filled_width,
                                    track_rect.bottom(),
                                ),
                            );
                            painter.rect_filled(
                                fill_rect,
                                4.0,
                                colors.accent,
                            );
                        }

                        if self.current.is_some() {
                            let knob_center = egui::pos2(
                                track_rect.left() + filled_width,
                                track_rect.center().y,
                            );
                            painter.circle_filled(
                                knob_center,
                                8.0,
                                colors.surface,
                            );
                            painter.circle_stroke(
                                knob_center,
                                7.5,
                                egui::Stroke::new(1.5, colors.accent),
                            );
                            painter.circle_filled(
                                knob_center,
                                4.5,
                                colors.accent,
                            );
                        }
                    } else if self.playing || self.loading {
                        let phase = (
                            ui.ctx().input(|input| input.time) * 0.65
                        )
                        .fract() as f32;
                        let segment_width =
                            (track_rect.width() * 0.20).max(18.0);
                        let segment_left = track_rect.left()
                            + (track_rect.width() - segment_width) * phase;
                        let segment = egui::Rect::from_min_size(
                            egui::pos2(segment_left, track_rect.top()),
                            egui::vec2(segment_width, track_rect.height()),
                        );
                        painter.rect_filled(segment, 4.0, colors.accent);
                    }

                    if response.hovered() {
                        if duration > 0.0 && self.loaded {
                            ui.ctx().set_cursor_icon(
                                egui::CursorIcon::PointingHand,
                            );
                            let _ = response.on_hover_text(
                                "Drag or click to seek",
                            );
                        } else if self.current.is_some() {
                            let _ = response.on_hover_text(
                                "Track duration unavailable",
                            );
                        }
                    }

                    let total_time = if duration > 0.0 {
                        format_time(duration)
                    } else {
                        "--:--".to_owned()
                    };
                    ui.label(
                        RichText::new(total_time)
                            .size(12.0)
                            .color(colors.secondary),
                    );
                });

                ui.add_space(if compact { 4.0 } else { 8.0 });

                ui.columns(3, |columns| {
                    columns[0].horizontal(|ui| {
                        let artwork_size = if compact { 42.0 } else { 57.0 };
                        theme::artwork(
                            ui,
                            self.artwork.as_ref(),
                            artwork_size,
                            colors,
                        );

                        ui.vertical(|ui| {
                            ui.add_space(3.0);
                            if let Some(index) = self.current {
                                let track = &self.state.tracks[index];
                                let title_limit = if compact { 15 } else { 25 };
                                let artist_limit = if compact { 17 } else { 28 };

                                metadata_label(
                                    &mut self.script_text_cache,
                                    ui,
                                    &track.title,
                                    if compact { 13.0 } else { 15.0 },
                                    colors.text,
                                    title_limit,
                                    true,
                                );
                                metadata_label(
                                    &mut self.script_text_cache,
                                    ui,
                                    &track.artist,
                                    12.0,
                                    colors.secondary,
                                    artist_limit,
                                    false,
                                );
                            } else {
                                ui.strong("Aurora Music");
                                if !compact {
                                    ui.label(
                                        RichText::new("Select a song")
                                            .color(colors.secondary),
                                    );
                                }
                            }
                        });
                    });

                    columns[1].vertical_centered(|ui| {
                        ui.horizontal(|ui| {
                            let controls_width = if compact { 138.0 } else { 252.0 };
                            let padding = (ui.available_width() - controls_width)
                                .max(0.0)
                                / 2.0;
                            ui.add_space(padding);

                            if !compact {
                                let tooltip = if self.state.shuffle {
                                    "Shuffle on"
                                } else {
                                    "Shuffle off"
                                };
                                if theme::mode_button(
                                    ui,
                                    ModeIcon::Shuffle,
                                    self.state.shuffle,
                                    tooltip,
                                    colors,
                                ) {
                                    self.toggle_shuffle();
                                }
                            }

                            if theme::transport_button(
                                ui,
                                TransportIcon::Previous,
                                false,
                                colors,
                            ) {
                                self.previous_track();
                            }

                            let icon = if self.playing || self.loading {
                                TransportIcon::Pause
                            } else {
                                TransportIcon::Play
                            };
                            if theme::transport_button(ui, icon, true, colors) {
                                self.toggle_playback();
                            }

                            if theme::transport_button(
                                ui,
                                TransportIcon::Next,
                                false,
                                colors,
                            ) {
                                self.next_track(false);
                            }

                            if !compact {
                                let repeat_icon = if self.state.repeat == RepeatMode::One {
                                    ModeIcon::RepeatOne
                                } else {
                                    ModeIcon::Repeat
                                };
                                let tooltip = format!(
                                    "Repeat {} — click to change",
                                    self.state.repeat.label(),
                                );
                                if theme::mode_button(
                                    ui,
                                    repeat_icon,
                                    self.state.repeat != RepeatMode::Off,
                                    &tooltip,
                                    colors,
                                ) {
                                    self.state.repeat = self.state.repeat.next();
                                }
                            }
                        });
                    });

                    columns[2].with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            if !compact {
                                ui.label(format!(
                                    "{:.0}%",
                                    (self.effective_volume() * 100.0).round(),
                                ));
                            }

                            if theme::volume_button(ui, self.muted, colors) {
                                self.toggle_mute();
                            }

                            let mut volume = self.state.volume;
                            let width = if compact { 70.0 } else { 110.0 };
                            if theme::volume_progress_slider(
                                ui,
                                &mut volume,
                                width,
                                colors,
                            ) {
                                self.set_volume(volume);
                            }
                        },
                    );
                });
            });
    }

    fn search_toolbar(&mut self, ui: &mut egui::Ui, colors: Palette) {
        ui.horizontal_wrapped(|ui| {
            let search_clicked = theme::search_button(ui, self.search_open, colors);
            if search_clicked {
                self.search_open = true;
                self.search_focus_requested = true;
            }

            if self.search_open {
                let available_width = ui.available_width().max(1.0);
                let search_width = available_width.min(230.0).max(80.0).min(available_width);
                let response = ui.add_sized(
                    [search_width, 36.0],
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search songs, artists, or albums"),
                );

                if search_clicked || self.search_focus_requested {
                    response.request_focus();
                    self.search_focus_requested = false;
                }
                if response.changed() {
                    self.rebuild_visible();
                }

                if theme::clear_search_button(ui, colors) {
                    self.search.clear();
                    self.search_open = false;
                    self.search_focus_requested = false;
                    self.rebuild_visible();
                }
            }
        });
    }

    fn home(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        colors: Palette,
    ) {
        theme::heading(
            ui,
            "Home",
            colors,
        );

        self.search_toolbar(ui, colors);
        ui.add_space(8.0);

        theme::compact_card(ui, colors, |ui| {
            ui.horizontal_wrapped(|ui| {
                theme::artwork(
                    ui,
                    self.artwork.as_ref(),
                    104.0,
                    colors,
                );

                ui.add_space(12.0);

                ui.vertical(|ui| {
                    ui.add_space(3.0);

                    ui.label(
                        RichText::new("AURORA MUSIC")
                            .size(12.0)
                            .strong()
                            .color(colors.accent),
                    );

                    if let Some(index) = self.current {
                        let track =
                            &self.state.tracks[index];

                        metadata_label(
                            &mut self.script_text_cache,
                            ui,
                            &track.title,
                            21.0,
                            colors.text,
                            40,
                            true,
                        );

                        metadata_label(
                            &mut self.script_text_cache,
                            ui,
                            &track.artist,
                            14.0,
                            colors.secondary,
                            48,
                            false,
                        );

                        ui.add_space(6.0);

                        if theme::primary_button(
                            ui,
                            if self.playing || self.loading {
                                "Pause"
                            } else {
                                "Play"
                            },
                            colors,
                        ) {
                            self.toggle_playback();
                        }
                    } else {
                        ui.label(
                            RichText::new(
                                "Your music. Your way.",
                            )
                            .size(21.0)
                            .strong(),
                        );

                        ui.label(
                            RichText::new(
                                "Add your favorite songs to get started.",
                            )
                            .color(colors.secondary),
                        );

                        ui.add_space(7.0);

                        ui.horizontal_wrapped(|ui| {
                            if theme::primary_button(ui, "Add Music", colors) {
                                self.open_dialog(false, ctx);
                            }

                            if ui.button("Open Folder").clicked() {
                                self.open_dialog(true, ctx);
                            }

                            if ui.button("Browse Library").clicked() {
                                self.change_page(Page::Library);
                            }
                        });
                    }
                });
            });
        });

        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Your Music")
                    .size(21.0)
                    .strong(),
            );

            let count = if self.search.trim().is_empty() {
                format!("{} songs", self.state.tracks.len())
            } else {
                format!("{} of {} songs", self.visible.len(), self.state.tracks.len())
            };
            ui.label(RichText::new(count).color(colors.secondary));

            if theme::primary_button(ui, "Play All", colors) {
                self.play_all();
            }
            if ui.button("Browse Library").clicked() {
                self.change_page(Page::Library);
            }
            if ui.button("Favorites").clicked() {
                self.change_page(Page::Favorites);
            }
        });

        ui.add_space(12.0);

        self.track_list(
            ui,
            colors,
            false,
        );
    }

    fn library_page(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        colors: Palette,
    ) {
        let title = if self.page == Page::Favorites {
            "Favorites"
        } else {
            "Music Library"
        };

        theme::heading(ui, title, colors);
        self.search_toolbar(ui, colors);
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            let previous_sort = self.sort_mode;
            egui::ComboBox::from_id_salt("music_sort")
                .selected_text(match self.sort_mode {
                    SortMode::Added => "Date Added",
                    SortMode::Title => "Title",
                    SortMode::Artist => "Artist",
                    SortMode::Album => "Album",
                    SortMode::Duration => "Duration",
                })
                .show_ui(ui, |ui| {
                    for (mode, label) in [
                        (SortMode::Added, "Date Added"),
                        (SortMode::Title, "Title"),
                        (SortMode::Artist, "Artist"),
                        (SortMode::Album, "Album"),
                        (SortMode::Duration, "Duration"),
                    ] {
                        ui.selectable_value(&mut self.sort_mode, mode, label);
                    }
                });

            if previous_sort != self.sort_mode {
                self.rebuild_visible();
            }

            if ui.button("+ Add Songs").clicked() {
                self.open_dialog(false, ctx);
            }
            if ui.button("Add Folder").clicked() {
                self.open_dialog(true, ctx);
            }
            if theme::primary_button(ui, "Play All", colors) {
                self.play_all();
            }
        });

        ui.add_space(12.0);

        ui.label(
            RichText::new(format!(
                "{} songs",
                self.visible.len()
            ))
            .color(colors.secondary),
        );

        ui.add_space(10.0);

        self.track_list(
            ui,
            colors,
            false,
        );
    }

    fn track_list(
        &mut self,
        ui: &mut egui::Ui,
        colors: Palette,
        queue_mode: bool,
    ) {
        let count = if queue_mode {
            self.queue.len()
        } else {
            self.visible.len()
        };

        if count == 0 {
            let no_matches = !queue_mode && !self.search.trim().is_empty();
            ui.vertical_centered(|ui| {
                ui.add_space(50.0);

                theme::artwork(
                    ui,
                    None,
                    85.0,
                    colors,
                );

                ui.add_space(16.0);

                ui.label(
                    RichText::new(if queue_mode {
                        "Your queue is empty"
                    } else if no_matches {
                        "No matching songs"
                    } else {
                        "No songs found"
                    })
                    .size(20.0)
                    .strong(),
                );

                ui.label(
                    RichText::new(if no_matches {
                        "Try another title, artist, or album search."
                    } else {
                        "Add music or drag audio files here."
                    })
                    .color(colors.secondary),
                );

                if no_matches && ui.button("Clear search").clicked() {
                    self.search.clear();
                    self.search_open = false;
                    self.search_focus_requested = false;
                    self.rebuild_visible();
                }
            });

            return;
        }

        let row_height = if self.state.compact_mode {
            42.0
        } else {
            62.0
        };

        let mut play_request = None;

        let mut favorite_request = None;

        let mut queue_request = None;

        let mut remove_request = None;

        egui::ScrollArea::vertical()
            .id_salt("song_list")
            .drag_to_scroll(true)
            .animated(true)
            .auto_shrink([false, false])
            .show_rows(
                ui,
                row_height,
                count,
                |ui, range| {
                    for row in range {
                        let index = if queue_mode {
                            self.queue[row]
                        } else {
                            self.visible[row]
                        };

                        let track =
                            &self.state.tracks[index];

                        let current =
                            self.current == Some(index);
                        let row_secondary = if current && self.state.dark_mode {
                            Color32::from_rgb(211, 224, 240)
                        } else {
                            colors.secondary
                        };

                        let background = if current {
                            colors.selected
                        } else {
                            colors.surface
                        };

                        let width = ui.available_width();

                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(
                                width,
                                row_height,
                            ),
                            egui::Sense::hover(),
                        );

                        ui.painter().rect_filled(
                            rect,
                            8.0,
                            background,
                        );

                        let controls_width = if width < 560.0 {
                            132.0
                        } else {
                            150.0
                        };

                        let content_rect = egui::Rect::from_min_max(
                            rect.min,
                            egui::pos2(
                                rect.right() - controls_width,
                                rect.bottom(),
                            ),
                        );

                        let response = ui.interact(
                            content_rect,
                            ui.id().with(("track", row)),
                            egui::Sense::click(),
                        );

                        if response.hovered() {
                            ui.painter().rect_filled(
                                content_rect,
                                8.0,
                                colors.hover,
                            );

                            ui.ctx().set_cursor_icon(
                                egui::CursorIcon::PointingHand,
                            );
                        }

                        if current {
                            let indicator =
                                egui::Rect::from_center_size(
                                    egui::pos2(
                                        rect.left() + 3.0,
                                        rect.center().y,
                                    ),
                                    egui::vec2(
                                        3.0,
                                        row_height * 0.60,
                                    ),
                                );

                            ui.painter().rect_filled(
                                indicator,
                                2.0,
                                colors.accent,
                            );
                        }

                        let x = rect.left() + 16.0;

                        ui.painter().text(
                            egui::pos2(
                                x,
                                rect.center().y,
                            ),
                            egui::Align2::LEFT_CENTER,
                            format!("{}", row + 1),
                            egui::FontId::proportional(12.0),
                            row_secondary,
                        );

                        let title_x = x + 40.0;

                        let title_y = if self.state.compact_mode {
                            rect.center().y
                        } else {
                            rect.center().y - 9.0
                        };

                        let title_limit = (
                            (content_rect.width() - 150.0)
                                / 8.0
                        )
                        .clamp(12.0, 48.0)
                            as usize;

                        let title_font_size = if current { 16.0 } else { 15.0 };
                        let title_position = egui::pos2(title_x, title_y);
                        let title_max_width = (content_rect.width() - 150.0).max(1.0);
                        if !self.script_text_cache.paint_left_center(
                            ui,
                            &track.title,
                            title_font_size,
                            colors.text,
                            title_position,
                            title_max_width,
                        ) {
                            ui.painter().text(
                                title_position,
                                egui::Align2::LEFT_CENTER,
                                shorten(&track.title, title_limit),
                                egui::FontId::proportional(title_font_size),
                                colors.text,
                            );
                        }

                        if !self.state.compact_mode {
                            let subtitle = format!("{}  -  {}", track.artist, track.album);
                            let subtitle_position = egui::pos2(
                                title_x,
                                rect.center().y + 11.0,
                            );
                            if !self.script_text_cache.paint_left_center(
                                ui,
                                &subtitle,
                                12.0,
                                row_secondary,
                                subtitle_position,
                                title_max_width,
                            ) {
                                ui.painter().text(
                                    subtitle_position,
                                    egui::Align2::LEFT_CENTER,
                                    shorten(&subtitle, title_limit + 6),
                                    egui::FontId::proportional(12.0),
                                    row_secondary,
                                );
                            }
                        }

                        ui.painter().text(
                            egui::pos2(
                                content_rect.right() - 8.0,
                                rect.center().y,
                            ),
                            egui::Align2::RIGHT_CENTER,
                            &track.format,
                            egui::FontId::proportional(11.0),
                            row_secondary,
                        );

                        if response.clicked() {
                            play_request =
                                Some((row, index));
                        }

                        response.on_hover_text(
                            format!(
                                "{}\n{}\n{}",
                                track.title,
                                track.artist,
                                track.path.display()
                            ),
                        );

                        let controls_rect =
                            egui::Rect::from_min_max(
                                egui::pos2(
                                    rect.right() - controls_width,
                                    rect.top(),
                                ),
                                rect.max,
                            );

                        ui.allocate_new_ui(
                            egui::UiBuilder::new()
                                .max_rect(controls_rect)
                                .layout(
                                    egui::Layout::left_to_right(
                                        egui::Align::Center,
                                    ),
                                ),
                            |ui| {
                                ui.spacing_mut()
                                    .item_spacing.x = 6.0;

                                ui.label(
                                    RichText::new(
                                        format_time(
                                            track.duration,
                                        ),
                                    )
                                    .size(12.0)
                                    .color(row_secondary),
                                );

                                if theme::favorite_button(
                                    ui,
                                    track.favorite,
                                    colors,
                                ) {
                                    favorite_request = Some(index);
                                }

                                if queue_mode {
                                    if ui
                                        .button("-")
                                        .on_hover_text(
                                            "Remove from queue",
                                        )
                                        .clicked()
                                    {
                                        remove_request =
                                            Some(row);
                                    }
                                } else if ui
                                    .button("+")
                                    .on_hover_text(
                                        "Add to queue",
                                    )
                                    .clicked()
                                {
                                    queue_request =
                                        Some(index);
                                }
                            },
                        );
                    }
                },
            );

        if let Some((row, index)) = play_request {
            if queue_mode {
                self.queue_position = Some(row);

                self.play_index(index);
            } else {
                self.start_visible(index);
            }
        }

        if let Some(index) = favorite_request {
            self.toggle_favorite(index);
        }

        if let Some(index) = queue_request {
            self.queue.push(index);
            self.queue_order.push(index);
        }

        if let Some(row) = remove_request {
            if row < self.queue.len() {
                let index = self.queue[row];
                let occurrence = self.queue[..=row]
                    .iter()
                    .filter(|queued| **queued == index)
                    .count()
                    .saturating_sub(1);

                self.queue.remove(row);

                if let Some(order_row) = self.queue_order
                    .iter()
                    .enumerate()
                    .filter(|(_, queued)| **queued == index)
                    .nth(occurrence)
                    .map(|(position, _)| position)
                {
                    self.queue_order.remove(order_row);
                }
            }

            if let Some(position) = self.queue_position {
                if row < position {
                    self.queue_position =
                        Some(position - 1);
                } else if row == position {
                    self.queue_position =
                        position.checked_sub(1);
                }
            }
        }
    }

    fn queue_page(
        &mut self,
        ui: &mut egui::Ui,
        colors: Palette,
    ) {
        theme::heading(
            ui,
            "Play Queue",
            colors,
        );

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} queued songs",
                    self.queue.len()
                ))
                .color(colors.secondary),
            );

            ui.with_layout(
                egui::Layout::right_to_left(
                    egui::Align::Center,
                ),
                |ui| {
                    if ui.button("Clear Queue").clicked() {
                        self.queue.clear();
                        self.queue_order.clear();

                        self.queue_position = None;
                    }

                    if theme::primary_button(
                        ui,
                        "Play Queue",
                        colors,
                    ) {
                        if let Some(index) =
                            self.queue.first().copied()
                        {
                            self.queue_position = Some(0);

                            self.play_index(index);
                        }
                    }
                },
            );
        });

        ui.add_space(16.0);

        self.track_list(
            ui,
            colors,
            true,
        );
    }

    fn now_playing(
        &mut self,
        ui: &mut egui::Ui,
        colors: Palette,
    ) {
        theme::heading(
            ui,
            "Now Playing",
            colors,
        );

        let Some(index) = self.current else {
            ui.vertical_centered(|ui| {
                ui.add_space(70.0);

                theme::artwork(
                    ui,
                    None,
                    180.0,
                    colors,
                );

                ui.add_space(20.0);

                ui.heading("Nothing playing");

                ui.label(
                    "Select a song from your library.",
                );
            });

            return;
        };

        let track = self.state.tracks[index].clone();

        egui::ScrollArea::vertical()
            .drag_to_scroll(true)
            .animated(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(20.0);

                    let size = (
                        ui.available_width() * 0.42
                    )
                    .clamp(180.0, 330.0);

                    theme::artwork(
                        ui,
                        self.artwork.as_ref(),
                        size,
                        colors,
                    );

                    ui.add_space(22.0);

                    metadata_label(
                        &mut self.script_text_cache,
                        ui,
                        &track.title,
                        28.0,
                        colors.text,
                        64,
                        true,
                    );

                    metadata_label(
                        &mut self.script_text_cache,
                        ui,
                        &track.artist,
                        18.0,
                        colors.secondary,
                        72,
                        false,
                    );

                    metadata_label(
                        &mut self.script_text_cache,
                        ui,
                        &track.album,
                        15.0,
                        colors.secondary,
                        72,
                        false,
                    );

                    ui.add_space(12.0);

                    ui.label(
                        RichText::new(
                            format!(
                                "{}  |  {}",
                                track.format,
                                format_time(self.duration)
                            ),
                        )
                        .color(colors.accent),
                    );

                    ui.add_space(18.0);

                    ui.horizontal(|ui| {
                        if theme::favorite_button(
                            ui,
                            track.favorite,
                            colors,
                        ) {
                            self.toggle_favorite(index);
                        }

                        ui.label(if track.favorite {
                            "In Favorites"
                        } else {
                            "Add to Favorites"
                        });
                    });
                });
            });
    }

    fn settings(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        colors: Palette,
    ) {
        theme::heading(
            ui,
            "Settings",
            colors,
        );

        egui::ScrollArea::vertical()
            .drag_to_scroll(true)
            .animated(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                theme::card(ui, colors, |ui| {
                    theme::section(
                        ui,
                        "Appearance",
                        colors,
                    );

                    let previous_theme = self.state.dark_mode;
                    ui.horizontal(|ui| {
                        ui.label("Theme");
                        egui::ComboBox::from_id_salt("appearance_theme")
                            .selected_text(if self.state.dark_mode { "Dark" } else { "Light" })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.state.dark_mode, true, "Dark");
                                ui.selectable_value(&mut self.state.dark_mode, false, "Light");
                            });
                    });
                    if previous_theme != self.state.dark_mode {
                        theme::apply(
                            ctx,
                            self.state.dark_mode,
                            self.state.accent,
                            self.state.text_size.scale(),
                        );
                    }

                    ui.add_space(10.0);

                    let previous_text_size = self.state.text_size;
                    ui.horizontal(|ui| {
                        ui.label("Text size");
                        egui::ComboBox::from_id_salt("text_size")
                            .selected_text(self.state.text_size.label())
                            .show_ui(ui, |ui| {
                                for size in [TextSize::Small, TextSize::Medium, TextSize::Large] {
                                    ui.selectable_value(
                                        &mut self.state.text_size,
                                        size,
                                        size.label(),
                                    );
                                }
                            });
                    });
                    if previous_text_size != self.state.text_size {
                        theme::apply(
                            ctx,
                            self.state.dark_mode,
                            self.state.accent,
                            self.state.text_size.scale(),
                        );
                    }

                    ui.add_space(10.0);

                    ui.checkbox(
                        &mut self.state.compact_mode,
                        "Compact song list",
                    );

                    ui.add_space(12.0);

                    if ui
                        .checkbox(
                            &mut self.state.show_artwork,
                            "Display album artwork",
                        )
                        .changed()
                    {
                        if self.state.show_artwork {
                            if let Some(index) = self.current {
                                self.artwork_loader.load(
                                    self.playback_id,
                                    self.state.tracks[index]
                                        .path
                                        .clone(),
                                );
                            }
                        } else {
                            self.artwork = None;
                        }
                    }

                    ui.add_space(15.0);

                    ui.label("Accent color");

                    ui.add_space(6.0);

                    if theme::accent_picker(
                        ui,
                        &mut self.state.accent,
                    ) {
                        theme::apply(
                            ctx,
                            self.state.dark_mode,
                            self.state.accent,
                            self.state.text_size.scale(),
                        );
                    }
                });

                ui.add_space(16.0);

                theme::card(ui, colors, |ui| {
                    theme::section(
                        ui,
                        "Playback",
                        colors,
                    );

                    ui.horizontal(|ui| {
                        let tooltip = if self.state.shuffle {
                            "Turn shuffle off"
                        } else {
                            "Turn shuffle on"
                        };
                        if theme::mode_button(
                            ui,
                            ModeIcon::Shuffle,
                            self.state.shuffle,
                            tooltip,
                            colors,
                        ) {
                            self.toggle_shuffle();
                        }
                        ui.label(if self.state.shuffle {
                            "Shuffle is on"
                        } else {
                            "Shuffle is off"
                        });
                    });

                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        let repeat_icon = if self.state.repeat == RepeatMode::One {
                            ModeIcon::RepeatOne
                        } else {
                            ModeIcon::Repeat
                        };
                        let current_repeat = self.state.repeat.label();
                        let tooltip = format!(
                            "Repeat {} — click to change",
                            current_repeat,
                        );
                        if theme::mode_button(
                            ui,
                            repeat_icon,
                            self.state.repeat != RepeatMode::Off,
                            &tooltip,
                            colors,
                        ) {
                            self.state.repeat = self.state.repeat.next();
                        }
                        ui.label(format!("Repeat: {}", current_repeat));
                    });

                    ui.add_space(8.0);

                    ui.checkbox(
                        &mut self.state.auto_advance,
                        "Play next track automatically",
                    );

                    ui.add_space(12.0);

                    ui.horizontal(|ui| {
                        ui.label("Volume");

                        let mut value = self.state.volume;
                        let width = (ui.available_width() - 50.0)
                            .clamp(36.0, 220.0);
                        if theme::volume_progress_slider(
                            ui,
                            &mut value,
                            width,
                            colors,
                        ) {
                            self.set_volume(value);
                        }
                        ui.label(format!("{:.0}%", value * 100.0));
                    });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Windows builds expose media keys, taskbar, and lock-screen controls.")
                            .size(12.0)
                            .color(colors.secondary),
                    );
                });

                ui.add_space(16.0);

                theme::card(ui, colors, |ui| {
                    theme::section(
                        ui,
                        "Sleep Timer",
                        colors,
                    );

                    ui.horizontal_wrapped(|ui| {
                        ui.label("Pause playback after");
                        egui::ComboBox::from_id_salt("sleep_timer_duration")
                            .selected_text(format!("{} min", self.sleep_duration_minutes))
                            .show_ui(ui, |ui| {
                                for (minutes, label) in [
                                    (5, "5 minutes"),
                                    (10, "10 minutes"),
                                    (15, "15 minutes"),
                                    (30, "30 minutes"),
                                    (45, "45 minutes"),
                                    (60, "1 hour"),
                                    (90, "1 hour 30 minutes"),
                                    (120, "2 hours"),
                                ] {
                                    ui.selectable_value(
                                        &mut self.sleep_duration_minutes,
                                        minutes,
                                        label,
                                    );
                                }
                            });

                        if self.sleep_deadline.is_some() {
                            if ui.button("Cancel timer").clicked() {
                                self.cancel_sleep_timer();
                            }
                        } else if ui.button("Start timer").clicked() {
                            self.start_sleep_timer();
                        }
                    });

                    if let Some(deadline) = self.sleep_deadline {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        ui.label(format!(
                            "Playback pauses in {}.",
                            format_time(remaining.as_secs_f64()),
                        ));
                    } else if self.sleep_timer_expired {
                        ui.label("Timer finished; playback was paused.");
                    } else {
                        ui.label("The timer is not saved when you close the app.");
                    }
                });

                #[cfg(windows)]
                {
                    ui.add_space(16.0);

                    theme::card(ui, colors, |ui| {
                        theme::section(ui, "Windows Default Apps", colors);
                        ui.label(
                            RichText::new(
                                "To make Aurora Music the default, open Windows Settings → Apps → Default apps, search for Aurora Music, then choose it for the audio formats you want. Windows requires you to confirm; the installer does not change your existing defaults.",
                            )
                            .color(colors.secondary),
                        );

                        ui.add_space(8.0);
                        if ui.button("Open Default apps settings").clicked() {
                            if let Err(message) = open_windows_default_apps_settings() {
                                self.error = Some(message);
                            }
                        }
                    });
                }

                ui.add_space(16.0);

                theme::card(ui, colors, |ui| {
                    theme::section(
                        ui,
                        "Music Library",
                        colors,
                    );

                    ui.label(
                        format!(
                            "{} imported tracks",
                            self.state.tracks.len()
                        ),
                    );

                    ui.add_space(10.0);

                    ui.horizontal(|ui| {
                        if ui.button("Add Songs").clicked() {
                            self.open_dialog(false, ctx);
                        }

                        if ui.button("Add Folder").clicked() {
                            self.open_dialog(true, ctx);
                        }
                    });

                    ui.add_space(10.0);

                    if !self.scanning {
                        if !self.confirm_clear {
                            if ui
                                .button(
                                    RichText::new(
                                        "Clear Library",
                                    )
                                    .color(
                                        Color32::from_rgb(
                                            230,
                                            85,
                                            85,
                                        ),
                                    ),
                                )
                                .clicked()
                            {
                                self.confirm_clear = true;
                            }
                        } else {
                            ui.label(
                                "Remove all songs from the library?",
                            );

                            ui.horizontal(|ui| {
                                if ui
                                    .button("Confirm")
                                    .clicked()
                                {
                                    self.audio.send(
                                        AudioCommand::Stop,
                                    );

                                    self.playback_id =
                                        self.playback_id
                                            .wrapping_add(1);

                                    self.state.tracks.clear();

                                    self.visible.clear();
                                    self.queue.clear();
                                    self.queue_order.clear();

                                    self.current = None;
                                    self.queue_position = None;

                                    self.playing = false;
                                    self.loading = false;
                                    self.loaded = false;

                                    self.position = 0.0;
                                    self.duration = 0.0;

                                    self.artwork = None;
                                    self.seek_preview = None;

                                    self.confirm_clear = false;
                                }

                                if ui
                                    .button("Cancel")
                                    .clicked()
                                {
                                    self.confirm_clear = false;
                                }
                            });
                        }
                    }

                    ui.label(
                        RichText::new(
                            "Your original music files will not be deleted.",
                        )
                        .size(12.0)
                        .color(colors.secondary),
                    );
                });

                ui.add_space(16.0);

                theme::card(ui, colors, |ui| {
                    theme::section(
                        ui,
                        "Keyboard Shortcuts",
                        colors,
                    );

                    egui::Grid::new("shortcuts")
                        .spacing([45.0, 12.0])
                        .striped(true)
                        .show(ui, |ui| {
                            for (key, action) in [
                                ("Space", "Play / Pause"),
                                ("Right Arrow", "Next track"),
                                ("Left Arrow", "Previous track"),
                                ("Ctrl + Right", "Seek forward 5 seconds"),
                                ("Ctrl + Left", "Seek back 5 seconds"),
                                ("Up Arrow", "Increase volume"),
                                ("Down Arrow", "Decrease volume"),
                                ("N", "Next track"),
                                ("P", "Previous track"),
                                ("M", "Mute / Unmute"),
                                ("S", "Shuffle"),
                                ("R", "Repeat mode"),
                                ("Ctrl + O", "Open music files"),
                                ("Ctrl + F", "Search songs, artists, or albums"),
                            ] {
                                ui.strong(key);

                                ui.label(action);

                                ui.end_row();
                            }
                        });
                });

                ui.add_space(16.0);

                theme::card(ui, colors, |ui| {
                    theme::section(
                        ui,
                        "About Aurora Music",
                        colors,
                    );

                    ui.strong("Aurora Music");

                    ui.label("Version 1.0.0");

                    ui.horizontal(|ui| {
                        ui.label("Developed by");
                        ui.hyperlink_to(DEVELOPER_NAME, DEVELOPER_GITHUB);
                    });

                });

                ui.add_space(20.0);
            });
    }
}

impl eframe::App for Aurora {
    fn save(
        &mut self,
        storage: &mut dyn eframe::Storage,
    ) {
        eframe::set_value(
            storage,
            STORAGE_KEY,
            &self.state,
        );
    }

    fn auto_save_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn update(
        &mut self,
        ctx: &egui::Context,
        _frame: &mut eframe::Frame,
    ) {
        if ctx.input(|input| input.raw_scroll_delta != egui::Vec2::ZERO) {
            ctx.input_mut(|input| {
                input.smooth_scroll_delta *= 1.35;
            });
        }

        self.process_events(ctx);
        self.update_sleep_timer(ctx);
        self.keyboard(ctx);
        self.sync_media_controls();

        let dropped_files = ctx.input(|input| {
            input.raw.dropped_files
                .iter()
                .filter_map(|file| {
                    file.path.clone()
                })
                .collect::<Vec<_>>()
        });

        if !dropped_files.is_empty() {
            self.import_paths(
                dropped_files,
                ctx,
            );
        }

        let colors = Palette::new(
            self.state.dark_mode,
            self.state.accent,
        );

        self.player_bar(ctx, colors);

        self.sidebar(ctx, colors);

        let window_width = ctx.screen_rect().width();
        let page_margin = if window_width < 700.0 {
            12.0
        } else if window_width < 900.0 {
            18.0
        } else {
            24.0
        };

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(colors.background)
                    .inner_margin(page_margin),
            )
            .show(ctx, |ui| {
                if let Some(message) =
                    self.error.clone()
                {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(message)
                                .color(
                                    Color32::from_rgb(
                                        235,
                                        90,
                                        90,
                                    ),
                                ),
                        );

                        if ui
                            .button("Dismiss")
                            .clicked()
                        {
                            self.error = None;
                        }
                    });

                    ui.add_space(12.0);
                }

                if self.scanning {
                    ui.horizontal(|ui| {
                        ui.spinner();

                        ui.label(
                            format!(
                                "Importing music... {} songs",
                                self.state.tracks.len()
                            ),
                        );
                    });

                    ui.add_space(12.0);
                }

                match self.page {
                    Page::Home => {
                        self.home(
                            ui,
                            ctx,
                            colors,
                        );
                    }

                    Page::Library
                    | Page::Favorites => {
                        self.library_page(
                            ui,
                            ctx,
                            colors,
                        );
                    }

                    Page::Queue => {
                        self.queue_page(
                            ui,
                            colors,
                        );
                    }

                    Page::NowPlaying => {
                        self.now_playing(
                            ui,
                            colors,
                        );
                    }

                    Page::Settings => {
                        self.settings(
                            ui,
                            ctx,
                            colors,
                        );
                    }
                }
            });

        if self.scanning {
            ctx.request_repaint_after(
                Duration::from_millis(100),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_files_keep_unicode_spaces_and_deduplicate() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "aurora-startup-{}-{}",
            std::process::id(),
            unique,
        ));
        std::fs::create_dir_all(&directory).unwrap();

        let first = directory.join("Música — नमस्ते — বাংলা.mp3");
        let second = directory.join("second song with spaces.wav");
        let ignored = directory.join("cover art.png");
        std::fs::write(&first, b"").unwrap();
        std::fs::write(&second, b"").unwrap();
        std::fs::write(&ignored, b"").unwrap();

        let paths = startup_audio_paths([
            first.as_os_str().to_os_string(),
            second.as_os_str().to_os_string(),
            first.as_os_str().to_os_string(),
            ignored.as_os_str().to_os_string(),
            directory.join("missing.mp3").into_os_string(),
        ]);

        assert_eq!(
            paths,
            vec![first.canonicalize().unwrap(), second.canonicalize().unwrap()],
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn disabling_shuffle_restores_the_original_order() {
        let original = vec![3, 0, 2, 1];
        let mut queue = vec![1, 3, 0, 2];

        restore_queue_order(&mut queue, &original);

        assert_eq!(queue, original);
    }

    #[test]
    fn queue_navigation_obeys_repeat_and_manual_wrap() {
        assert_eq!(next_queue_position(Some(0), 3, false, true), Some(1));
        assert_eq!(next_queue_position(Some(2), 3, false, true), None);
        assert_eq!(next_queue_position(Some(2), 3, true, true), Some(0));
        assert_eq!(next_queue_position(Some(2), 3, false, false), Some(0));
        assert_eq!(next_queue_position(None, 0, false, false), None);
    }

    #[test]
    fn previous_track_wraps_and_handles_an_empty_queue() {
        assert_eq!(previous_queue_position(Some(2), 3), Some(1));
        assert_eq!(previous_queue_position(Some(0), 3), Some(2));
        assert_eq!(previous_queue_position(None, 0), None);
    }

    #[test]
    fn progress_fraction_clamps_and_ignores_unknown_duration() {
        assert_eq!(progress_fraction(25.0, 100.0), Some(0.25));
        assert_eq!(progress_fraction(-1.0, 100.0), Some(0.0));
        assert_eq!(progress_fraction(120.0, 100.0), Some(1.0));
        assert_eq!(progress_fraction(10.0, 0.0), None);
        assert_eq!(progress_fraction(f64::NAN, 20.0), None);
        assert_eq!(progress_fraction(10.0, f64::INFINITY), None);
    }
}
