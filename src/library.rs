use eframe::egui;

use lofty::config::ParseOptions;
use lofty::prelude::*;
use lofty::probe::Probe;

use serde::{Deserialize, Serialize};

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use std::sync::mpsc::{
    self,
    Receiver,
    Sender,
};

use std::thread;

use unicode_segmentation::UnicodeSegmentation;
use walkdir::WalkDir;

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3",
    "wav",
    "flac",
    "m4a",
    "aac",
    "ogg",
    "oga",
    "aiff",
    "aif",
    "mp4",
    "alac",
    "mka",
    "mp2",
    "mp1",
    "caf",
    "wave",
];

#[derive(
    Clone,
    Debug,
    Default,
    Serialize,
    Deserialize,
)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub format: String,
    pub favorite: bool,
}

#[derive(
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    Default,
)]
pub enum RepeatMode {
    #[default]
    Off,

    All,

    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Repeat off",
            Self::All => "Repeat all",
            Self::One => "Repeat one",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl TextSize {
    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }

    pub fn scale(self) -> f32 {
        match self {
            Self::Small => 0.9,
            Self::Medium => 1.0,
            Self::Large => 1.15,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct SavedState {
    pub tracks: Vec<Track>,
    pub dark_mode: bool,
    pub accent: usize,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub show_artwork: bool,
    pub compact_mode: bool,
    pub text_size: TextSize,
    pub auto_advance: bool,
}

impl Default for SavedState {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            dark_mode: true,
            accent: 0,
            volume: 0.70,
            shuffle: false,
            repeat: RepeatMode::Off,
            show_artwork: true,
            compact_mode: false,
            text_size: TextSize::Medium,
            auto_advance: true,
        }
    }
}

pub enum LibraryEvent {
    Tracks(Vec<Track>),
    Warnings {
        count: usize,
        examples: Vec<String>,
    },
    Finished,
}

const MAX_SCAN_WARNING_EXAMPLES: usize = 3;

fn record_scan_warning(
    count: &mut usize,
    examples: &mut Vec<String>,
    message: String,
) {
    *count = (*count).saturating_add(1);

    if examples.len() < MAX_SCAN_WARNING_EXAMPLES {
        examples.push(message);
    }
}

pub struct LibraryScanner {
    sender: Sender<LibraryEvent>,
    receiver: Receiver<LibraryEvent>,
}

impl LibraryScanner {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();

        Self {
            sender,
            receiver,
        }
    }

    pub fn start(
        &self,
        paths: Vec<PathBuf>,
        existing: HashSet<PathBuf>,
        ctx: egui::Context,
    ) {
        let sender = self.sender.clone();

        thread::spawn(move || {
            let mut known = existing;
            let mut batch = Vec::with_capacity(32);
            let mut warning_count = 0;
            let mut warning_examples = Vec::new();

            for root in paths {
                for result in WalkDir::new(root)
                    .follow_links(false)
                    .into_iter()
                {
                    let entry = match result {
                        Ok(entry) => entry,
                        Err(error) => {
                            record_scan_warning(
                                &mut warning_count,
                                &mut warning_examples,
                                error.to_string(),
                            );
                            continue;
                        }
                    };

                    if !entry.file_type().is_file() {
                        continue;
                    }

                    let source_path = entry.path();

                    if !is_audio(source_path) {
                        continue;
                    }

                    let path = match source_path.canonicalize() {
                        Ok(path) => path,
                        Err(error) => {
                            record_scan_warning(
                                &mut warning_count,
                                &mut warning_examples,
                                format!(
                                    "{}: {}",
                                    source_path.display(),
                                    error
                                ),
                            );
                            source_path.to_path_buf()
                        }
                    };

                    if !known.insert(path.clone()) {
                        continue;
                    }

                    let (track, metadata_warning) =
                        read_track_with_warning(&path);

                    if let Some(warning) = metadata_warning {
                        record_scan_warning(
                            &mut warning_count,
                            &mut warning_examples,
                            warning,
                        );
                    }

                    batch.push(track);

                    if batch.len() >= 32 {
                        let tracks = std::mem::replace(
                            &mut batch,
                            Vec::with_capacity(32),
                        );

                        if sender
                            .send(LibraryEvent::Tracks(tracks))
                            .is_err()
                        {
                            return;
                        }

                        ctx.request_repaint();
                    }
                }
            }

            if !batch.is_empty() {
                let _ = sender.send(
                    LibraryEvent::Tracks(batch),
                );
            }

            if warning_count > 0 {
                let _ = sender.send(
                    LibraryEvent::Warnings {
                        count: warning_count,
                        examples: warning_examples,
                    },
                );
            }

            let _ = sender.send(LibraryEvent::Finished);

            ctx.request_repaint();
        });
    }

    pub fn receive(&self) -> Option<LibraryEvent> {
        self.receiver.try_recv().ok()
    }
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            AUDIO_EXTENSIONS.contains(
                &extension.to_ascii_lowercase().as_str(),
            )
        })
        .unwrap_or(false)
}

pub fn read_track(path: &Path) -> Track {
    read_track_with_warning(path).0
}

fn read_track_with_warning(
    path: &Path,
) -> (Track, Option<String>) {
    let filename = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("Unknown Track")
        .to_owned();

    let format = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("Audio")
        .to_ascii_uppercase();

    let mut track = Track {
        path: path.to_path_buf(),
        title: filename,
        artist: "Unknown Artist".to_owned(),
        album: "Unknown Album".to_owned(),
        duration: 0.0,
        format,
        favorite: false,
    };

    let probe = match Probe::open(path) {
        Ok(probe) => probe,
        Err(error) => {
            return (
                track,
                Some(format!(
                    "Could not read metadata from {}: {}",
                    path.display(),
                    error
                )),
            );
        }
    };

    let options = ParseOptions::new()
        .read_cover_art(false);

    let file = match probe.options(options).read() {
        Ok(file) => file,
        Err(error) => {
            return (
                track,
                Some(format!(
                    "Could not parse metadata from {}: {}",
                    path.display(),
                    error
                )),
            );
        }
    };

    track.duration = file.properties()
        .duration()
        .as_secs_f64();

    if let Some(tag) = file
        .primary_tag()
        .or_else(|| file.first_tag())
    {
        if let Some(title) = tag.title() {
            if !title.trim().is_empty() {
                track.title = title.into_owned();
            }
        }

        if let Some(artist) = tag.artist() {
            if !artist.trim().is_empty() {
                track.artist = artist.into_owned();
            }
        }

        if let Some(album) = tag.album() {
            if !album.trim().is_empty() {
                track.album = album.into_owned();
            }
        }
    }

    (track, None)
}

pub struct ArtworkLoader {
    sender: Sender<(u64, PathBuf)>,
    receiver: Receiver<(u64, Option<egui::ColorImage>)>,
}

impl ArtworkLoader {
    pub fn new(ctx: egui::Context) -> Self {
        let (request_tx, request_rx) =
            mpsc::channel::<(u64, PathBuf)>();

        let (result_tx, result_rx) =
            mpsc::channel::<(u64, Option<egui::ColorImage>)>();

        thread::spawn(move || {
            while let Ok(mut request) = request_rx.recv() {
                while let Ok(newer) = request_rx.try_recv() {
                    request = newer;
                }

                let (id, path) = request;

                let artwork = load_artwork(&path);

                if result_tx.send((id, artwork)).is_err() {
                    break;
                }

                ctx.request_repaint();
            }
        });

        Self {
            sender: request_tx,
            receiver: result_rx,
        }
    }

    pub fn load(&self, id: u64, path: PathBuf) {
        let _ = self.sender.send((id, path));
    }

    pub fn receive(
        &self,
    ) -> Option<(u64, Option<egui::ColorImage>)> {
        self.receiver.try_recv().ok()
    }
}

fn load_artwork(path: &Path) -> Option<egui::ColorImage> {
    let file = lofty::read_from_path(path).ok()?;

    let tag = file
        .primary_tag()
        .or_else(|| file.first_tag())?;

    let picture = tag.pictures().first()?;

    if picture.data().len() > 12 * 1024 * 1024 {
        return None;
    }

    let reader = image::ImageReader::new(
        std::io::Cursor::new(picture.data()),
    )
    .with_guessed_format()
    .ok()?;

    let (width, height) = reader
        .into_dimensions()
        .ok()?;

    if u64::from(width) * u64::from(height) > 20_000_000 {
        return None;
    }

    let image = image::load_from_memory(
        picture.data(),
    )
    .ok()?;

    let image = image
        .thumbnail(420, 420)
        .to_rgba8();

    let size = [
        image.width() as usize,
        image.height() as usize,
    ];

    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        image.as_raw(),
    ))
}

pub fn format_time(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;

    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;

    if hours > 0 {
        format!(
            "{}:{:02}:{:02}",
            hours,
            minutes,
            seconds
        )
    } else {
        format!("{:02}:{:02}", minutes, seconds)
    }
}

pub fn shorten(text: &str, maximum: usize) -> String {
    let graphemes = text.graphemes(true).collect::<Vec<_>>();
    if graphemes.len() <= maximum {
        return text.to_owned();
    }
    if maximum == 0 {
        return String::new();
    }

    let prefix = graphemes
        .iter()
        .take(maximum - 1)
        .copied()
        .collect::<String>();
    format!("{prefix}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audio_extensions() {
        assert!(is_audio(Path::new("track.mp3")));
        assert!(is_audio(Path::new("track.FLAC")));
        assert!(is_audio(Path::new("track.wav")));
        assert!(!is_audio(Path::new("photo.png")));
    }

    #[test]
    fn test_time_formatting() {
        assert_eq!(format_time(0.0), "00:00");
        assert_eq!(format_time(65.0), "01:05");
        assert_eq!(format_time(3661.0), "1:01:01");
    }

    #[test]
    fn shortening_keeps_indic_graphemes_intact() {
        assert_eq!(shorten("किXY", 2), "कि…");
        assert_eq!(shorten("ক্ষXY", 2), "ক্ষ…");
        assert_eq!(shorten("কীXY", 2), "কী…");
        assert_eq!(shorten("বাংলা", 0), "");
    }

    #[test]
    fn test_repeat_mode() {
        assert!(RepeatMode::Off.next() == RepeatMode::All);
        assert!(RepeatMode::All.next() == RepeatMode::One);
        assert!(RepeatMode::One.next() == RepeatMode::Off);
    }

    #[test]
    fn scan_warning_examples_are_bounded_but_counted() {
        let mut count = 0;
        let mut examples = Vec::new();

        for index in 0..5 {
            record_scan_warning(
                &mut count,
                &mut examples,
                format!("problem {index}"),
            );
        }

        assert_eq!(count, 5);
        assert_eq!(examples.len(), MAX_SCAN_WARNING_EXAMPLES);
    }

    #[test]
    fn missing_track_metadata_returns_a_diagnostic() {
        let path = std::env::temp_dir().join(format!(
            "aurora-missing-track-{}.mp3",
            std::process::id()
        ));

        let (track, warning) = read_track_with_warning(&path);

        let expected_title = path
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();

        assert_eq!(track.title, expected_title);
        assert!(warning.is_some());
    }
}
