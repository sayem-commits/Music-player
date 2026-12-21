use rodio::{
    Decoder,
    OutputStream,
    OutputStreamBuilder,
    Sink,
    Source,
};

use std::fs::File;
use std::path::PathBuf;

use std::sync::mpsc::{
    self,
    Receiver,
    RecvTimeoutError,
    Sender,
};

use std::thread;
use std::time::Duration;

const POSITION_UPDATE_INTERVAL: Duration = Duration::from_millis(50);
const STABILITY_BUFFER_FRAMES: u32 = 4096;

fn open_audio_stream() -> Result<OutputStream, rodio::StreamError> {
    // Music playback favors stable buffering over ultra-low latency. If the
    // device rejects this size, let Rodio retry supported configurations.
    let buffered = OutputStreamBuilder::from_default_device()
        .and_then(|builder| {
            builder
                .with_buffer_size(rodio::cpal::BufferSize::Fixed(
                    STABILITY_BUFFER_FRAMES,
                ))
                .open_stream_or_fallback()
        });

    buffered.or_else(|_| OutputStreamBuilder::open_default_stream())
}

pub enum AudioCommand {
    Play {
        id: u64,
        path: PathBuf,
        volume: f32,
    },

    Toggle,
    Stop,
    Seek(f64),
    Volume(f32),
    Shutdown,
}

pub enum AudioEvent {
    Started {
        id: u64,
        duration: f64,
    },

    Position {
        id: u64,
        seconds: f64,
    },

    Playing {
        id: u64,
        value: bool,
    },

    Finished {
        id: u64,
    },

    Error {
        id: u64,
        message: String,
    },

    Warning {
        id: u64,
        message: String,
    },

    DeviceError {
        id: u64,
        message: String,
    },
}

pub struct AudioEngine {
    sender: Sender<AudioCommand>,
    receiver: Receiver<AudioEvent>,
}

impl AudioEngine {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        let (command_tx, command_rx) =
            mpsc::channel::<AudioCommand>();

        let (event_tx, event_rx) =
            mpsc::channel::<AudioEvent>();

        thread::spawn(move || {
            audio_worker(command_rx, event_tx, ctx);
        });

        Self {
            sender: command_tx,
            receiver: event_rx,
        }
    }

    pub fn send(&self, command: AudioCommand) {
        let _ = self.sender.send(command);
    }

    pub fn receive(&self) -> Option<AudioEvent> {
        self.receiver.try_recv().ok()
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.sender.send(AudioCommand::Shutdown);
    }
}

fn audio_worker(
    commands: Receiver<AudioCommand>,
    events: Sender<AudioEvent>,
    ctx: eframe::egui::Context,
) {
    // Open the output device lazily when playback is requested. Keep the
    // worker alive after an initialization failure so a later Play command
    // can retry if the device becomes available.
    let mut stream = None;
    let mut sink: Option<Sink> = None;

    let mut current_id = 0_u64;
    let mut finished_reported = false;

    loop {
        let active = sink
            .as_ref()
            .is_some_and(|player| !player.is_paused());

        let command = if active {
            match commands.recv_timeout(POSITION_UPDATE_INTERVAL) {
                Ok(command) => Some(command),

                Err(RecvTimeoutError::Timeout) => None,

                Err(RecvTimeoutError::Disconnected) => {
                    break;
                }
            }
        } else {
            match commands.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            }
        };

        if let Some(command) = command {
            match command {
                AudioCommand::Play {
                    id,
                    path,
                    volume,
                } => {
                    current_id = id;

                    // Keep an exhausted sink around for automatic transitions.
                    // Reusing it avoids repeatedly attaching fresh mixer sources
                    // to the output stream at every song boundary.
                    let reuse_sink = sink
                        .as_ref()
                        .is_some_and(|player| player.empty());

                    if !reuse_sink {
                        if let Some(old_sink) = sink.take() {
                            old_sink.stop();
                        }
                    }

                    let file = match File::open(&path) {
                        Ok(file) => file,

                        Err(error) => {
                            let _ = events.send(
                                AudioEvent::Error {
                                    id,
                                    message: format!(
                                        "Cannot open {}: {}",
                                        path.display(),
                                        error
                                    ),
                                },
                            );

                            ctx.request_repaint();
                            continue;
                        }
                    };

                    let decoder = match Decoder::try_from(file) {
                        Ok(decoder) => decoder,

                        Err(error) => {
                            let _ = events.send(
                                AudioEvent::Error {
                                    id,
                                    message: format!(
                                        "Unsupported audio: {}",
                                        error
                                    ),
                                },
                            );

                            ctx.request_repaint();
                            continue;
                        }
                    };

                    let duration = decoder
                        .total_duration()
                        .map(|time| time.as_secs_f64())
                        .unwrap_or(0.0);

                    if stream.is_none() {
                        match open_audio_stream() {
                            Ok(output_stream) => {
                                stream = Some(output_stream);
                            }

                            Err(error) => {
                                let _ = events.send(
                                    AudioEvent::DeviceError {
                                        id,
                                        message: format!(
                                            "Unable to open audio device: {}",
                                            error
                                        ),
                                    },
                                );

                                ctx.request_repaint();
                                continue;
                            }
                        }
                    }

                    if sink.is_none() {
                        let Some(output_stream) = stream.as_ref() else {
                            continue;
                        };

                        sink = Some(Sink::connect_new(
                            output_stream.mixer(),
                        ));
                    }

                    let Some(player) = sink.as_ref() else {
                        continue;
                    };

                    player.set_volume(
                        volume.clamp(0.0, 1.0),
                    );

                    player.append(decoder);
                    player.play();
                    finished_reported = false;

                    let _ = events.send(
                        AudioEvent::Started {
                            id,
                            duration,
                        },
                    );
                }

                AudioCommand::Toggle => {
                    if let Some(player) = &sink {
                        if !player.empty() {
                            if player.is_paused() {
                                player.play();
                            } else {
                                player.pause();
                            }

                            let _ = events.send(
                                AudioEvent::Playing {
                                    id: current_id,
                                    value: !player.is_paused(),
                                },
                            );
                        }
                    }
                }

                AudioCommand::Stop => {
                    if let Some(player) = sink.take() {
                        player.stop();
                    }
                    finished_reported = false;

                    let _ = events.send(
                        AudioEvent::Playing {
                            id: current_id,
                            value: false,
                        },
                    );
                }

                AudioCommand::Volume(volume) => {
                    if let Some(player) = &sink {
                        player.set_volume(
                            volume.clamp(0.0, 1.0),
                        );
                    }
                }

                AudioCommand::Seek(seconds) => {
                    if let Some(player) = &sink {
                        if seconds.is_finite() {
                            let target = Duration::from_secs_f64(
                                seconds.clamp(0.0, 1_000_000.0),
                            );

                            if let Err(error) =
                                player.try_seek(target)
                            {
                                let _ = events.send(
                                    AudioEvent::Warning {
                                        id: current_id,
                                        message: format!(
                                            "Seek unavailable: {}",
                                            error
                                        ),
                                    },
                                );
                            }
                        }
                    }
                }

                AudioCommand::Shutdown => {
                    if let Some(player) = sink.take() {
                        player.stop();
                    }

                    break;
                }
            }
        }

        if let Some(player) = &sink {
            if player.empty() {
                if !finished_reported {
                    // Keep the empty sink paused so the next track can reuse its
                    // mixer connection instead of rebuilding it after each song.
                    player.pause();
                    finished_reported = true;

                    let _ = events.send(
                        AudioEvent::Finished {
                            id: current_id,
                        },
                    );
                }
            } else {
                let _ = events.send(
                    AudioEvent::Position {
                        id: current_id,
                        seconds: player.get_pos().as_secs_f64(),
                    },
                );
            }
        }

        ctx.request_repaint();
    }
}
