use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, I24, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use symphonia::core::audio::{Channels, SampleBuffer};
use symphonia::core::codecs::{
    CodecParameters, Decoder, DecoderOptions, CODEC_TYPE_NULL,
};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

use std::cell::UnsafeCell;
use std::collections::VecDeque;
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const POSITION_UPDATE_INTERVAL: Duration = Duration::from_millis(50);
const BUFFER_SECONDS: usize = 4;
const PREBUFFER_MILLISECONDS: usize = 350;
const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);
const PRODUCER_WAIT: Duration = Duration::from_millis(2);
const RESAMPLER_TAPS: usize = 64;
const RESAMPLER_PHASES: usize = 1024;
const RESAMPLER_LEFT: i64 = 31;
const RESAMPLER_RIGHT: i64 = 32;
const RESAMPLER_CUTOFF_MARGIN: f64 = 0.985;
const LIMITER_CEILING: f32 = 1.0;
const UNDERRUN_LOG_INTERVAL: Duration = Duration::from_secs(5);
#[cfg(windows)]
const WINDOWS_OUTPUT_BUFFER_FRAMES: u32 = 4_096;

#[cfg(windows)]
struct AudioThreadPriorityGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for AudioThreadPriorityGuard {
    fn drop(&mut self) {
        use windows::Win32::System::Threading::AvRevertMmThreadCharacteristics;

        let _ = unsafe { AvRevertMmThreadCharacteristics(self.0) };
    }
}

#[cfg(windows)]
fn prioritize_audio_producer() -> Option<AudioThreadPriorityGuard> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Threading::{
        AvSetMmThreadCharacteristicsW, AvSetMmThreadPriority, AVRT_PRIORITY_HIGH,
    };

    // MMCSS's Audio task protects decoding/resampling from ordinary background
    // work without promoting the decoder to process-wide real-time priority.
    const AUDIO_TASK_NAME: [u16; 6] = [
        b'A' as u16,
        b'u' as u16,
        b'd' as u16,
        b'i' as u16,
        b'o' as u16,
        0,
    ];
    let mut task_index = 0;
    let task_name = PCWSTR::from_raw(AUDIO_TASK_NAME.as_ptr());
    let handle = unsafe { AvSetMmThreadCharacteristicsW(task_name, &mut task_index) }.ok()?;
    let _ = unsafe { AvSetMmThreadPriority(handle, AVRT_PRIORITY_HIGH) };
    Some(AudioThreadPriorityGuard(handle))
}

#[cfg(not(windows))]
fn prioritize_audio_producer() {}

fn report_audio_underruns(
    track_id: u64,
    state: &PlaybackState,
    events: &Sender<AudioEvent>,
) {
    let count = state.underruns.load(Ordering::Relaxed);
    let message = format!(
        "Aurora Music audio underruns: track_id={track_id}, count={count}\n"
    );

    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;

        let wide = message
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        unsafe {
            OutputDebugStringW(PCWSTR::from_raw(wide.as_ptr()));
        }
    }

    #[cfg(not(windows))]
    eprintln!("{message}");

    let _ = events.send(AudioEvent::UnderrunCount {
        id: track_id,
        count,
    });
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
    UnderrunCount {
        id: u64,
        count: u64,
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
        let (command_tx, command_rx) = mpsc::channel::<AudioCommand>();
        let (event_tx, event_rx) = mpsc::channel::<AudioEvent>();

        thread::spawn(move || audio_worker(command_rx, event_tx, ctx));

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

/// A single-producer/single-consumer ring. The decoder thread exclusively owns
/// `write`, while the CPAL callback exclusively owns `read`. Published samples
/// are synchronized with release/acquire ordering; the callback never locks or
/// allocates.
struct SpscRing {
    slots: Box<[UnsafeCell<f32>]>,
    capacity: usize,
    read: AtomicUsize,
    write: AtomicUsize,
}

// SAFETY: Only the producer writes a slot before publishing the write index;
// only the consumer reads that slot after acquiring the index. The producer
// will not overwrite a slot until the consumer publishes its new read index.
unsafe impl Sync for SpscRing {}

impl SpscRing {
    fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        let slots = (0..capacity)
            .map(|_| UnsafeCell::new(0.0))
            .collect::<Vec<_>>()
            .into_boxed_slice();

        Self {
            slots,
            capacity,
            read: AtomicUsize::new(0),
            write: AtomicUsize::new(0),
        }
    }

    fn len(&self) -> usize {
        let read = self.read.load(Ordering::Relaxed);
        let write = self.write.load(Ordering::Acquire);
        write.wrapping_sub(read).min(self.capacity)
    }

    /// Called only by the decoder thread.
    fn push(&self, samples: &[f32]) -> usize {
        let write = self.write.load(Ordering::Relaxed);
        let read = self.read.load(Ordering::Acquire);
        let queued = write.wrapping_sub(read).min(self.capacity);
        let count = samples.len().min(self.capacity.saturating_sub(queued));

        for (offset, sample) in samples[..count].iter().copied().enumerate() {
            let index = write.wrapping_add(offset) % self.capacity;
            // SAFETY: The producer owns every free slot and publishes it only
            // after the sample has been written.
            unsafe {
                *self.slots[index].get() = sample;
            }
        }

        self.write
            .store(write.wrapping_add(count), Ordering::Release);
        count
    }

    /// Called only by the CPAL callback. Unread output slots remain zero-filled.
    fn read_map_into<T, F>(&self, output: &mut [T], mut convert: F) -> usize
    where
        F: FnMut(f32) -> T,
    {
        let read = self.read.load(Ordering::Relaxed);
        let write = self.write.load(Ordering::Acquire);
        let available = write.wrapping_sub(read).min(self.capacity);
        let count = output.len().min(available);

        for (offset, target) in output[..count].iter_mut().enumerate() {
            let index = read.wrapping_add(offset) % self.capacity;
            // SAFETY: Acquire observes the producer's published write index.
            // The consumer owns this slot until it publishes the new read index.
            let sample = unsafe { *self.slots[index].get() };
            *target = convert(sample);
        }

        self.read
            .store(read.wrapping_add(count), Ordering::Release);
        count
    }

    /// Called only by the CPAL callback after the producer has reached a pause
    /// barrier or exited.
    fn discard_from_consumer(&self) {
        let write = self.write.load(Ordering::Acquire);
        self.read.store(write, Ordering::Release);
    }
}

struct PlaybackState {
    ring: SpscRing,
    sample_rate: u32,
    channels: usize,
    prebuffer_samples: usize,
    volume_bits: AtomicU32,
    paused: AtomicBool,
    producer_done: AtomicBool,
    output_armed: AtomicBool,
    consumed_frames: AtomicU64,
    underruns: AtomicU64,
    flush_requested: AtomicBool,
    flush_acknowledged: AtomicBool,
    stream_failed: AtomicBool,
}

impl PlaybackState {
    fn new(sample_rate: u32, channels: usize) -> Self {
        let capacity = (sample_rate as usize)
            .saturating_mul(channels)
            .saturating_mul(BUFFER_SECONDS)
            .max(channels.max(1));
        let prebuffer_samples = (sample_rate as usize)
            .saturating_mul(channels)
            .saturating_mul(PREBUFFER_MILLISECONDS)
            .checked_div(1_000)
            .unwrap_or(0)
            .max(channels)
            .min(capacity / 2);

        Self {
            ring: SpscRing::new(capacity),
            sample_rate,
            channels,
            prebuffer_samples,
            volume_bits: AtomicU32::new(1.0_f32.to_bits()),
            paused: AtomicBool::new(true),
            producer_done: AtomicBool::new(false),
            output_armed: AtomicBool::new(false),
            consumed_frames: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            flush_requested: AtomicBool::new(false),
            flush_acknowledged: AtomicBool::new(false),
            stream_failed: AtomicBool::new(false),
        }
    }

    fn set_volume(&self, volume: f32) {
        let safe_volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.volume_bits
            .store(safe_volume.to_bits(), Ordering::Relaxed);
    }

    fn reset_for_track(&self, volume: f32) {
        self.set_volume(volume);
        self.producer_done.store(false, Ordering::Release);
        self.output_armed.store(false, Ordering::Release);
        self.consumed_frames.store(0, Ordering::Relaxed);
        self.underruns.store(0, Ordering::Relaxed);
        self.paused.store(false, Ordering::Release);
    }
}

struct AudioOutput {
    _stream: Stream,
    state: Arc<PlaybackState>,
    stereo_available: bool,
}

impl AudioOutput {
    fn open() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "No default audio output device is available.".to_owned())?;
        let supported = device
            .default_output_config()
            .map_err(|error| format!("Unable to query the audio device: {error}"))?;
        let config: StreamConfig = supported.config();
        let sample_format = supported.sample_format();
        let sample_rate = config.sample_rate.0;
        let channels = usize::from(config.channels);

        if sample_rate == 0 || channels == 0 {
            return Err("The default audio device returned an invalid output format.".to_owned());
        }

        // Keep the device's native format, but ask WASAPI for a less jitter-sensitive
        // output period. Fall back to the host default if the device rejects it.
        let state = Arc::new(PlaybackState::new(sample_rate, channels));
        #[cfg(windows)]
        let stream_result = {
            let mut buffered_config = config.clone();
            buffered_config.buffer_size =
                cpal::BufferSize::Fixed(WINDOWS_OUTPUT_BUFFER_FRAMES);
            build_output_stream(&device, &buffered_config, sample_format, &state)
                .or_else(|_| build_output_stream(&device, &config, sample_format, &state))
        };
        #[cfg(not(windows))]
        let stream_result = build_output_stream(&device, &config, sample_format, &state);
        let stream = stream_result
            .map_err(|error| format!("Unable to create the audio output stream: {error}"))?;

        stream
            .play()
            .map_err(|error| format!("Unable to start the audio output stream: {error}"))?;

        Ok(Self {
            _stream: stream,
            state,
            stereo_available: channels >= 2,
        })
    }
}

// CPAL's WASAPI backend boosts its render worker to TIME_CRITICAL; the decoder
// producer has its own MMCSS Audio-task boost above.
fn build_output_stream(
    device: &cpal::Device,
    config: &StreamConfig,
    sample_format: SampleFormat,
    state: &Arc<PlaybackState>,
) -> Result<Stream, cpal::BuildStreamError> {
    match sample_format {
        SampleFormat::I8 => build_typed_stream::<i8>(device, config, Arc::clone(state)),
        SampleFormat::I16 => build_typed_stream::<i16>(device, config, Arc::clone(state)),
        SampleFormat::I24 => build_typed_stream::<I24>(device, config, Arc::clone(state)),
        SampleFormat::I32 => build_typed_stream::<i32>(device, config, Arc::clone(state)),
        SampleFormat::I64 => build_typed_stream::<i64>(device, config, Arc::clone(state)),
        SampleFormat::U8 => build_typed_stream::<u8>(device, config, Arc::clone(state)),
        SampleFormat::U16 => build_typed_stream::<u16>(device, config, Arc::clone(state)),
        SampleFormat::U32 => build_typed_stream::<u32>(device, config, Arc::clone(state)),
        SampleFormat::U64 => build_typed_stream::<u64>(device, config, Arc::clone(state)),
        SampleFormat::F32 => build_typed_stream::<f32>(device, config, Arc::clone(state)),
        SampleFormat::F64 => build_typed_stream::<f64>(device, config, Arc::clone(state)),
        _ => Err(cpal::BuildStreamError::StreamConfigNotSupported),
    }
}

fn build_typed_stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    state: Arc<PlaybackState>,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: SizedSample + FromSample<f32> + 'static,
{
    let error_state = Arc::clone(&state);
    device.build_output_stream(
        config,
        move |output: &mut [T], _| render_output(&state, output),
        move |_error| error_state.stream_failed.store(true, Ordering::Release),
        None,
    )
}

/// Render one device callback. This function and everything it calls is
/// allocation-free and lock-free; an empty ring is zero-filled and counted as
/// an underrun rather than blocking the WASAPI/CPAL thread.
fn render_output<T>(state: &PlaybackState, output: &mut [T])
where
    T: Sample + FromSample<f32>,
{
    for sample in output.iter_mut() {
        *sample = T::from_sample(0.0);
    }

    if state.flush_requested.load(Ordering::Acquire) {
        state.ring.discard_from_consumer();
        state.output_armed.store(false, Ordering::Relaxed);
        state.flush_acknowledged.store(true, Ordering::Release);
        return;
    }

    if state.paused.load(Ordering::Acquire) {
        return;
    }

    let producer_done = state.producer_done.load(Ordering::Acquire);
    let queued_samples = state.ring.len();
    if !state.output_armed.load(Ordering::Relaxed)
        && queued_samples < state.prebuffer_samples
        && !producer_done
    {
        return;
    }
    state.output_armed.store(true, Ordering::Relaxed);

    // Never emit a partly filled callback: keep queued audio intact, output one
    // silent block, then prebuffer again instead of creating a sharp sample gap.
    if queued_samples < output.len() && !state.producer_done.load(Ordering::Acquire) {
        state.underruns.fetch_add(1, Ordering::Relaxed);
        state.output_armed.store(false, Ordering::Release);
        return;
    }

    let volume = f32::from_bits(state.volume_bits.load(Ordering::Relaxed));
    let samples_read = state.ring.read_map_into(output, |sample| {
        T::from_sample(clamp_output_sample(sample * volume))
    });

    if samples_read != 0 && state.channels != 0 {
        state.consumed_frames.fetch_add(
            (samples_read / state.channels) as u64,
            Ordering::Relaxed,
        );
    }
}

/// Preserve in-range audio exactly; clamp only overs that would clip the device.
fn clamp_output_sample(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-LIMITER_CEILING, LIMITER_CEILING)
    } else {
        0.0
    }
}

fn flush_output_ring(state: &PlaybackState) -> bool {
    state.flush_acknowledged.store(false, Ordering::Relaxed);
    state.flush_requested.store(true, Ordering::Release);

    let deadline = Instant::now() + FLUSH_TIMEOUT;
    while !state.flush_acknowledged.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            state.flush_requested.store(false, Ordering::Release);
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }

    state.flush_requested.store(false, Ordering::Release);
    true
}

enum ProducerCommand {
    SetPaused(bool),
    PauseBarrier(Sender<()>),
    Seek {
        seconds: f64,
        reply: Sender<Result<(), String>>,
    },
    Shutdown,
}

enum ProducerEvent {
    Started { duration: f64 },
    Error(String),
}

struct ProducerHandle {
    commands: Sender<ProducerCommand>,
    events: Receiver<ProducerEvent>,
    thread: Option<JoinHandle<()>>,
}

impl ProducerHandle {
    fn shutdown(mut self) {
        let _ = self.commands.send(ProducerCommand::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn stop(self, state: &PlaybackState) {
        self.shutdown();
        state.producer_done.store(true, Ordering::Release);
    }
}

fn spawn_producer(
    path: PathBuf,
    state: Arc<PlaybackState>,
) -> Result<ProducerHandle, String> {
    let (command_tx, command_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel();
    let producer_state = Arc::clone(&state);
    let handle = thread::Builder::new()
        .name("aurora-audio-decoder".to_owned())
        .spawn(move || {
            producer_worker(path, producer_state, command_rx, event_tx);
        })
        .map_err(|error| format!("Unable to start the audio decoder thread: {error}"))?;

    Ok(ProducerHandle {
        commands: command_tx,
        events: event_rx,
        thread: Some(handle),
    })
}

struct DecodedPacket {
    sample_rate: u32,
    channels: Channels,
}

struct MediaDecoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    duration: f64,
    sample_buffer: Option<SampleBuffer<f32>>,
}

impl MediaDecoder {
    fn open(path: &PathBuf) -> Result<Self, String> {
        let file = File::open(path)
            .map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|value| value.to_str()) {
            hint.with_extension(extension);
        }

        let media_stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut format_options = FormatOptions::default();
        format_options.enable_gapless = true;
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                media_stream,
                &format_options,
                &MetadataOptions::default(),
            )
            .map_err(|error| format!("Unsupported audio format: {error}"))?;
        let mut format = probed.format;

        let (track_id, codec_params) = {
            let track = format
                .tracks()
                .iter()
                .find(|track| {
                    track.codec_params.codec != CODEC_TYPE_NULL
                        && (track.codec_params.channels.is_some()
                            || track.codec_params.sample_rate.is_some())
                })
                .or_else(|| {
                    format
                        .default_track()
                        .filter(|track| track.codec_params.codec != CODEC_TYPE_NULL)
                })
                .ok_or_else(|| "The file does not contain a supported audio track.".to_owned())?;
            (track.id, track.codec_params.clone())
        };

        let duration = codec_duration(&codec_params);
        let decoder = symphonia::default::get_codecs()
            .make(&codec_params, &DecoderOptions::default())
            .map_err(|error| format!("Unsupported audio codec: {error}"))?;

        Ok(Self {
            format,
            decoder,
            track_id,
            duration,
            sample_buffer: None,
        })
    }

    fn next_decoded_packet(
        &mut self,
        samples: &mut Vec<f32>,
    ) -> Result<Option<DecodedPacket>, String> {
        samples.clear();
        loop {
            let packet = match self.format.next_packet() {
                Ok(packet) => packet,
                Err(SymphoniaError::IoError(error))
                    if error.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    return Ok(None);
                }
                Err(SymphoniaError::ResetRequired) => {
                    return Err("The audio stream changed format unexpectedly.".to_owned());
                }
                Err(error) => return Err(format!("Unable to read audio data: {error}")),
            };

            if packet.track_id() != self.track_id {
                continue;
            }
            let trim_start = packet.trim_start as usize;
            let trim_end = packet.trim_end as usize;

            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                Err(SymphoniaError::DecodeError(_)) | Err(SymphoniaError::IoError(_)) => {
                    // A damaged packet is skipped; subsequent packets may still decode.
                    continue;
                }
                Err(SymphoniaError::ResetRequired) => {
                    return Err("The audio decoder requires an unsupported format reset.".to_owned());
                }
                Err(error) => return Err(format!("Unable to decode audio: {error}")),
            };

            let spec = *decoded.spec();
            let channels = spec.channels.count();
            if channels == 0 || spec.rate == 0 || decoded.frames() == 0 {
                continue;
            }

            let required_samples = decoded.capacity().saturating_mul(channels);
            let sample_buffer_needs_resize = match self.sample_buffer.as_ref() {
                Some(buffer) => buffer.capacity() < required_samples,
                None => true,
            };
            if sample_buffer_needs_resize {
                self.sample_buffer = Some(SampleBuffer::<f32>::new(
                    decoded.capacity() as u64,
                    spec,
                ));
            }

            let buffer = self.sample_buffer.as_mut().expect("sample buffer initialized");
            buffer.clear();
            buffer.copy_interleaved_ref(decoded);

            let decoded_samples = buffer.samples();
            let decoded_frames = decoded_samples.len() / channels;
            let start_frame = trim_start.min(decoded_frames);
            let end_frame = decoded_frames.saturating_sub(trim_end);
            if start_frame >= end_frame {
                continue;
            }
            let start_sample = start_frame * channels;
            let end_sample = end_frame * channels;

            samples.extend_from_slice(&decoded_samples[start_sample..end_sample]);
            return Ok(Some(DecodedPacket {
                sample_rate: spec.rate,
                channels: spec.channels,
            }));
        }
    }

    fn seek(&mut self, seconds: f64) -> Result<(), String> {
        let target = Time::from(seconds.max(0.0));
        self.format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: target,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|error| format!("Seek unavailable: {error}"))?;
        self.decoder.reset();
        Ok(())
    }
}

fn codec_duration(params: &CodecParameters) -> f64 {
    if let (Some(time_base), Some(frames)) = (params.time_base, params.n_frames) {
        let time = time_base.calc_time(frames);
        let seconds = time.seconds as f64 + time.frac;
        if seconds.is_finite() && seconds > 0.0 {
            return seconds;
        }
    }

    if let (Some(frames), Some(sample_rate)) = (params.n_frames, params.sample_rate) {
        if sample_rate != 0 {
            return frames as f64 / f64::from(sample_rate);
        }
    }

    0.0
}

struct ChannelMapper {
    source_roles: Vec<Channels>,
    output_roles: Vec<Channels>,
    output_channels: usize,
    mapped_frame: Vec<f32>,
}

impl ChannelMapper {
    fn new(source: Channels, output_channels: usize) -> Self {
        let source_roles = source.iter().collect::<Vec<_>>();
        let output_roles = standard_channel_roles(output_channels);
        Self {
            source_roles,
            output_roles,
            output_channels,
            mapped_frame: vec![0.0_f32; output_channels],
        }
    }

    fn map_interleaved(&mut self, source: &[f32], output: &mut Vec<f32>) {
        output.clear();
        if self.output_channels == 0 || self.source_roles.is_empty() {
            return;
        }

        let input_channels = self.source_roles.len();
        let frames = source.len() / input_channels;
        output.reserve(frames.saturating_mul(self.output_channels));

        for frame in source.chunks_exact(input_channels) {
            Self::map_frame(
                &self.source_roles,
                &self.output_roles,
                frame,
                &mut self.mapped_frame,
            );
            output.extend_from_slice(&self.mapped_frame);
        }
    }

    fn map_frame(
        source_roles: &[Channels],
        output_roles: &[Channels],
        source: &[f32],
        output: &mut [f32],
    ) {
        output.fill(0.0);
        if output.len() == 1 {
            let mut sum = 0.0_f32;
            let mut total_weight = 0.0_f32;
            for (index, role) in source_roles.iter().enumerate() {
                let weight = mono_weight(*role);
                sum += source[index] * weight;
                total_weight += weight;
            }
            if total_weight > 0.0 {
                output[0] = sum / total_weight;
            }
            return;
        }

        if output.len() == 2 {
            if source_roles.len() == 1 {
                output[0] = source[0];
                output[1] = source[0];
                return;
            }

            for (index, role) in source_roles.iter().enumerate() {
                let sample = source[index];
                match *role {
                    value if value == Channels::FRONT_LEFT => output[0] += sample,
                    value if value == Channels::FRONT_RIGHT => output[1] += sample,
                    value if value == Channels::FRONT_CENTRE => {
                        output[0] += sample * 0.707_106_77;
                        output[1] += sample * 0.707_106_77;
                    }
                    value if value == Channels::LFE1 || value == Channels::LFE2 => {
                        output[0] += sample * 0.5;
                        output[1] += sample * 0.5;
                    }
                    value if is_left_surround(value) => output[0] += sample * 0.707_106_77,
                    value if is_right_surround(value) => output[1] += sample * 0.707_106_77,
                    value if value == Channels::REAR_CENTRE => {
                        output[0] += sample * 0.5;
                        output[1] += sample * 0.5;
                    }
                    _ if index == 0 => output[0] += sample,
                    _ if index == 1 => output[1] += sample,
                    _ => {}
                }
            }
            return;
        }

        if source_roles.len() == 1 {
            output[0] = source[0];
            if output.len() > 1 {
                output[1] = source[0];
            }
            return;
        }

        if output_roles.len() == output.len() {
            for (input_index, source_role) in source_roles.iter().enumerate() {
                if let Some(output_index) = output_roles
                    .iter()
                    .position(|output_role| output_role == source_role)
                {
                    output[output_index] = source[input_index];
                }
            }
        } else {
            let copy_count = source.len().min(output.len());
            output[..copy_count].copy_from_slice(&source[..copy_count]);
        }
    }
}

fn mono_weight(role: Channels) -> f32 {
    if role == Channels::LFE1 || role == Channels::LFE2 {
        0.5
    } else if role == Channels::FRONT_CENTRE {
        0.707_106_77
    } else if role == Channels::FRONT_LEFT || role == Channels::FRONT_RIGHT {
        1.0
    } else {
        0.707_106_77
    }
}

fn is_left_surround(role: Channels) -> bool {
    role == Channels::FRONT_LEFT_CENTRE
        || role == Channels::REAR_LEFT
        || role == Channels::SIDE_LEFT
        || role == Channels::TOP_FRONT_LEFT
        || role == Channels::TOP_REAR_LEFT
        || role == Channels::REAR_LEFT_CENTRE
        || role == Channels::FRONT_LEFT_WIDE
        || role == Channels::FRONT_LEFT_HIGH
}

fn is_right_surround(role: Channels) -> bool {
    role == Channels::FRONT_RIGHT_CENTRE
        || role == Channels::REAR_RIGHT
        || role == Channels::SIDE_RIGHT
        || role == Channels::TOP_FRONT_RIGHT
        || role == Channels::TOP_REAR_RIGHT
        || role == Channels::REAR_RIGHT_CENTRE
        || role == Channels::FRONT_RIGHT_WIDE
        || role == Channels::FRONT_RIGHT_HIGH
}

fn standard_channel_roles(channels: usize) -> Vec<Channels> {
    match channels {
        1 => vec![Channels::FRONT_CENTRE],
        2 => vec![Channels::FRONT_LEFT, Channels::FRONT_RIGHT],
        3 => vec![
            Channels::FRONT_LEFT,
            Channels::FRONT_RIGHT,
            Channels::FRONT_CENTRE,
        ],
        4 => vec![
            Channels::FRONT_LEFT,
            Channels::FRONT_RIGHT,
            Channels::REAR_LEFT,
            Channels::REAR_RIGHT,
        ],
        5 => vec![
            Channels::FRONT_LEFT,
            Channels::FRONT_RIGHT,
            Channels::FRONT_CENTRE,
            Channels::REAR_LEFT,
            Channels::REAR_RIGHT,
        ],
        6 => vec![
            Channels::FRONT_LEFT,
            Channels::FRONT_RIGHT,
            Channels::FRONT_CENTRE,
            Channels::LFE1,
            Channels::REAR_LEFT,
            Channels::REAR_RIGHT,
        ],
        7 => vec![
            Channels::FRONT_LEFT,
            Channels::FRONT_RIGHT,
            Channels::FRONT_CENTRE,
            Channels::LFE1,
            Channels::REAR_CENTRE,
            Channels::SIDE_LEFT,
            Channels::SIDE_RIGHT,
        ],
        8 => vec![
            Channels::FRONT_LEFT,
            Channels::FRONT_RIGHT,
            Channels::FRONT_CENTRE,
            Channels::LFE1,
            Channels::REAR_LEFT,
            Channels::REAR_RIGHT,
            Channels::SIDE_LEFT,
            Channels::SIDE_RIGHT,
        ],
        _ => Vec::new(),
    }
}

struct SincResampler {
    input_rate: u32,
    output_rate: u32,
    channels: usize,
    step: f64,
    identity: bool,
    coefficients: Vec<f32>,
    samples: VecDeque<f32>,
    base_frame: u64,
    total_input_frames: u64,
    source_position: f64,
    output_frames: u64,
    first_frame: Vec<f32>,
    last_frame: Vec<f32>,
}

impl SincResampler {
    fn new(input_rate: u32, output_rate: u32, channels: usize) -> Self {
        let identity = input_rate == output_rate;
        let coefficients = if identity {
            Vec::new()
        } else {
            make_sinc_coefficients(input_rate, output_rate)
        };

        Self {
            input_rate,
            output_rate,
            channels,
            step: f64::from(input_rate) / f64::from(output_rate),
            identity,
            coefficients,
            samples: VecDeque::new(),
            base_frame: 0,
            total_input_frames: 0,
            source_position: 0.0,
            output_frames: 0,
            first_frame: Vec::new(),
            last_frame: vec![0.0; channels],
        }
    }

    fn append(&mut self, samples: &[f32]) {
        if self.channels == 0 {
            return;
        }
        let frames = samples.len() / self.channels;
        if frames == 0 {
            return;
        }
        if self.first_frame.is_empty() {
            self.first_frame
                .extend_from_slice(&samples[..self.channels]);
        }
        let last_start = (frames - 1) * self.channels;
        self.last_frame
            .copy_from_slice(&samples[last_start..last_start + self.channels]);
        self.samples.extend(samples.iter().copied());
        self.total_input_frames = self.total_input_frames.saturating_add(frames as u64);
    }

    fn process(&mut self, final_input: bool, output: &mut Vec<f32>) {
        output.clear();
        if self.channels == 0 {
            return;
        }

        if self.identity {
            output.extend(self.samples.drain(..));
            self.base_frame = self.total_input_frames;
            self.output_frames = self.total_input_frames;
            return;
        }

        let final_output_frames = if final_input {
            ((self.total_input_frames as f64 * f64::from(self.output_rate)
                / f64::from(self.input_rate))
                .round() as u64)
                .max(self.output_frames)
        } else {
            u64::MAX
        };

        loop {
            let center = self.source_position.floor() as i64;
            if final_input {
                if self.output_frames >= final_output_frames {
                    break;
                }
            } else if center + RESAMPLER_RIGHT >= self.total_input_frames as i64 {
                break;
            }

            let fraction = self.source_position - center as f64;
            let phase = ((fraction * RESAMPLER_PHASES as f64) as usize)
                .min(RESAMPLER_PHASES - 1);
            let coefficient_start = phase * RESAMPLER_TAPS;

            for channel in 0..self.channels {
                let mut value = 0.0_f64;
                for tap in 0..RESAMPLER_TAPS {
                    let input_frame = center + tap as i64 - RESAMPLER_LEFT;
                    let sample = self.sample_at(input_frame, channel);
                    value += f64::from(sample)
                        * f64::from(self.coefficients[coefficient_start + tap]);
                }
                output.push(value as f32);
            }

            self.output_frames = self.output_frames.saturating_add(1);
            self.source_position += self.step;
            self.discard_old_input();
        }
    }

    fn sample_at(&self, frame: i64, channel: usize) -> f32 {
        if frame < 0 {
            return self.first_frame.get(channel).copied().unwrap_or(0.0);
        }
        if frame >= self.total_input_frames as i64 {
            return self.last_frame.get(channel).copied().unwrap_or(0.0);
        }

        let relative_frame = (frame as u64).saturating_sub(self.base_frame) as usize;
        let sample_index = relative_frame
            .saturating_mul(self.channels)
            .saturating_add(channel);
        self.samples.get(sample_index).copied().unwrap_or(0.0)
    }

    fn discard_old_input(&mut self) {
        let earliest_needed = (self.source_position.floor() as i64 - RESAMPLER_LEFT).max(0) as u64;
        let discard_frames = earliest_needed
            .saturating_sub(self.base_frame)
            .min((self.samples.len() / self.channels) as u64) as usize;
        for _ in 0..discard_frames.saturating_mul(self.channels) {
            let _ = self.samples.pop_front();
        }
        self.base_frame = self.base_frame.saturating_add(discard_frames as u64);
    }

    fn reset(&mut self) {
        self.samples.clear();
        self.base_frame = 0;
        self.total_input_frames = 0;
        self.source_position = 0.0;
        self.output_frames = 0;
        self.first_frame.clear();
        self.last_frame.fill(0.0);
    }
}

fn make_sinc_coefficients(input_rate: u32, output_rate: u32) -> Vec<f32> {
    let rate_ratio = (f64::from(output_rate) / f64::from(input_rate)).min(1.0);
    let cutoff_twice = rate_ratio * RESAMPLER_CUTOFF_MARGIN;
    let mut coefficients = vec![0.0_f32; RESAMPLER_PHASES * RESAMPLER_TAPS];

    for phase in 0..RESAMPLER_PHASES {
        let fraction = phase as f64 / RESAMPLER_PHASES as f64;
        let mut sum = 0.0_f64;
        for tap in 0..RESAMPLER_TAPS {
            let distance = tap as f64 - RESAMPLER_LEFT as f64 - fraction;
            let normalized = distance / (RESAMPLER_TAPS as f64 / 2.0);
            let window = if normalized.abs() <= 1.0 {
                0.42 + 0.5 * (std::f64::consts::PI * normalized).cos()
                    + 0.08 * (2.0 * std::f64::consts::PI * normalized).cos()
            } else {
                0.0
            };
            let argument = std::f64::consts::PI * cutoff_twice * distance;
            let sinc = if argument.abs() < 1.0e-12 {
                1.0
            } else {
                argument.sin() / argument
            };
            let coefficient = cutoff_twice * sinc * window;
            coefficients[phase * RESAMPLER_TAPS + tap] = coefficient as f32;
            sum += coefficient;
        }

        if sum.abs() > 1.0e-12 {
            for tap in 0..RESAMPLER_TAPS {
                coefficients[phase * RESAMPLER_TAPS + tap] /= sum as f32;
            }
        }
    }

    coefficients
}

fn producer_worker(
    path: PathBuf,
    state: Arc<PlaybackState>,
    commands: Receiver<ProducerCommand>,
    events: Sender<ProducerEvent>,
) {
    let _audio_thread_priority = prioritize_audio_producer();
    let mut media = match MediaDecoder::open(&path) {
        Ok(media) => media,
        Err(message) => {
            state.producer_done.store(true, Ordering::Release);
            let _ = events.send(ProducerEvent::Error(message));
            return;
        }
    };
    let track_duration = media.duration;

    let mut channel_mapper: Option<ChannelMapper> = None;
    let mut resampler: Option<SincResampler> = None;
    let mut decoded_samples = Vec::new();
    let mut mapped = Vec::new();
    let mut pending_output = Vec::new();
    let mut pending_offset = 0;
    let mut has_started = false;
    let mut is_paused = false;
    let mut reached_eof = false;
    let mut eof_flushed = false;

    loop {
        if !process_producer_commands(
            &commands,
            &mut media,
            &mut resampler,
            &mut pending_output,
            &mut pending_offset,
            &mut is_paused,
            &mut reached_eof,
            &mut eof_flushed,
            &state,
        ) {
            break;
        }

        if is_paused {
            match commands.recv_timeout(POSITION_UPDATE_INTERVAL) {
                Ok(command) => {
                    if !handle_producer_command(
                        command,
                        &mut media,
                        &mut resampler,
                        &mut pending_output,
                        &mut pending_offset,
                        &mut is_paused,
                        &mut reached_eof,
                        &mut eof_flushed,
                        &state,
                    ) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
            continue;
        }

        if pending_offset < pending_output.len() {
            let written = state.ring.push(&pending_output[pending_offset..]);
            if written != 0 {
                pending_offset += written;
                continue;
            }

            match commands.recv_timeout(PRODUCER_WAIT) {
                Ok(command) => {
                    if !handle_producer_command(
                        command,
                        &mut media,
                        &mut resampler,
                        &mut pending_output,
                        &mut pending_offset,
                        &mut is_paused,
                        &mut reached_eof,
                        &mut eof_flushed,
                        &state,
                    ) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            continue;
        }

        pending_output.clear();
        pending_offset = 0;

        if reached_eof {
            if !eof_flushed {
                if let Some(resampler) = resampler.as_mut() {
                    resampler.process(true, &mut pending_output);
                }
                eof_flushed = true;
                if !pending_output.is_empty() {
                    continue;
                }
            }
            state.producer_done.store(true, Ordering::Release);
            match commands.recv_timeout(POSITION_UPDATE_INTERVAL) {
                Ok(command) => {
                    if !handle_producer_command(
                        command,
                        &mut media,
                        &mut resampler,
                        &mut pending_output,
                        &mut pending_offset,
                        &mut is_paused,
                        &mut reached_eof,
                        &mut eof_flushed,
                        &state,
                    ) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            continue;
        }

        match media.next_decoded_packet(&mut decoded_samples) {
            Ok(Some(packet)) => {
                let mapper = channel_mapper.get_or_insert_with(|| {
                    ChannelMapper::new(packet.channels, state.channels)
                });
                if decoded_samples.is_empty() || mapper.source_roles.is_empty() {
                    continue;
                }

                if !has_started {
                    has_started = true;
                    let _ = events.send(ProducerEvent::Started {
                        duration: track_duration,
                    });
                }

                mapper.map_interleaved(&decoded_samples, &mut mapped);
                if mapped.is_empty() {
                    continue;
                }

                let converter = resampler.get_or_insert_with(|| {
                    SincResampler::new(packet.sample_rate, state.sample_rate, state.channels)
                });
                converter.append(&mapped);
                converter.process(false, &mut pending_output);
            }
            Ok(None) => {
                reached_eof = true;
                if !has_started {
                    state.producer_done.store(true, Ordering::Release);
                    let _ = events.send(ProducerEvent::Error(
                        "No decodable audio samples were found in the file.".to_owned(),
                    ));
                    return;
                }
            }
            Err(message) => {
                state.producer_done.store(true, Ordering::Release);
                let _ = events.send(ProducerEvent::Error(message));
                return;
            }
        }
    }

    state.producer_done.store(true, Ordering::Release);
}

fn process_producer_commands(
    commands: &Receiver<ProducerCommand>,
    media: &mut MediaDecoder,
    resampler: &mut Option<SincResampler>,
    pending_output: &mut Vec<f32>,
    pending_offset: &mut usize,
    is_paused: &mut bool,
    reached_eof: &mut bool,
    eof_flushed: &mut bool,
    state: &PlaybackState,
) -> bool {
    loop {
        match commands.try_recv() {
            Ok(command) => {
                if !handle_producer_command(
                    command,
                    media,
                    resampler,
                    pending_output,
                    pending_offset,
                    is_paused,
                    reached_eof,
                    eof_flushed,
                    state,
                ) {
                    return false;
                }
            }
            Err(mpsc::TryRecvError::Empty) => return true,
            Err(mpsc::TryRecvError::Disconnected) => return false,
        }
    }
}

fn handle_producer_command(
    command: ProducerCommand,
    media: &mut MediaDecoder,
    resampler: &mut Option<SincResampler>,
    pending_output: &mut Vec<f32>,
    pending_offset: &mut usize,
    is_paused: &mut bool,
    reached_eof: &mut bool,
    eof_flushed: &mut bool,
    state: &PlaybackState,
) -> bool {
    match command {
        ProducerCommand::SetPaused(value) => {
            *is_paused = value;
        }
        ProducerCommand::PauseBarrier(reply) => {
            *is_paused = true;
            let _ = reply.send(());
        }
        ProducerCommand::Seek { seconds, reply } => {
            *is_paused = true;
            let result = media.seek(seconds);
            if result.is_ok() {
                pending_output.clear();
                *pending_offset = 0;
                if let Some(resampler) = resampler.as_mut() {
                    resampler.reset();
                }
                state.producer_done.store(false, Ordering::Release);
                *reached_eof = false;
                *eof_flushed = false;
            }
            let _ = reply.send(result);
        }
        ProducerCommand::Shutdown => return false,
    }
    true
}

fn audio_worker(
    commands: Receiver<AudioCommand>,
    events: Sender<AudioEvent>,
    ctx: eframe::egui::Context,
) {
    let mut output: Option<AudioOutput> = None;
    let mut producer: Option<ProducerHandle> = None;
    let mut current_id = 0_u64;
    let mut duration = 0.0_f64;
    let mut position_base = 0.0_f64;
    let mut is_playing = false;
    let mut has_terminal_error = false;
    let mut underrun_warning_sent = false;
    let mut next_underrun_report = Instant::now();

    loop {
        let command = match commands.recv_timeout(POSITION_UPDATE_INTERVAL) {
            Ok(command) => Some(command),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };

        if let Some(command) = command {
            match command {
                AudioCommand::Play { id, path, volume } => {
                    if producer.is_some() {
                        if let Some(active_output) = output.as_ref() {
                            report_audio_underruns(
                                current_id,
                                &active_output.state,
                                &events,
                            );
                        }
                    }
                    current_id = id;
                    duration = 0.0;
                    position_base = 0.0;
                    is_playing = true;
                    has_terminal_error = false;
                    underrun_warning_sent = false;
                    next_underrun_report = Instant::now();

                    if let Some(old_producer) = producer.take() {
                        if let Some(old_output) = output.as_ref() {
                            old_output.state.paused.store(true, Ordering::Release);
                            old_producer.stop(&old_output.state);
                        } else {
                            old_producer.shutdown();
                        }
                    }

                    let output_flushed = output.as_ref().map(|existing| {
                        existing.state.paused.store(true, Ordering::Release);
                        flush_output_ring(&existing.state)
                    });
                    if output_flushed == Some(false) {
                        output = None;
                    }

                    if output.is_none() {
                        match AudioOutput::open() {
                            Ok(opened) => output = Some(opened),
                            Err(message) => {
                                is_playing = false;
                                let _ = events.send(AudioEvent::DeviceError { id, message });
                                ctx.request_repaint();
                                continue;
                            }
                        }
                    }

                    let Some(active_output) = output.as_ref() else {
                        continue;
                    };
                    if !active_output.stereo_available {
                        let _ = events.send(AudioEvent::Warning {
                            id,
                            message: "The selected output device is mono; stereo audio will be downmixed.".to_owned(),
                        });
                    }
                    active_output.state.reset_for_track(volume);

                    match spawn_producer(path, Arc::clone(&active_output.state)) {
                        Ok(new_producer) => producer = Some(new_producer),
                        Err(message) => {
                            active_output.state.paused.store(true, Ordering::Release);
                            active_output.state.producer_done.store(true, Ordering::Release);
                            is_playing = false;
                            has_terminal_error = true;
                            let _ = events.send(AudioEvent::Error { id, message });
                        }
                    }
                }
                AudioCommand::Toggle => {
                    if let (Some(active_output), Some(active_producer)) =
                        (output.as_ref(), producer.as_ref())
                    {
                        is_playing = !is_playing;
                        active_output
                            .state
                            .paused
                            .store(!is_playing, Ordering::Release);
                        let _ = active_producer
                            .commands
                            .send(ProducerCommand::SetPaused(!is_playing));
                        let _ = events.send(AudioEvent::Playing {
                            id: current_id,
                            value: is_playing,
                        });
                    }
                }
                AudioCommand::Stop => {
                    is_playing = false;
                    if let Some(active_output) = output.as_ref() {
                        report_audio_underruns(current_id, &active_output.state, &events);
                        active_output.state.paused.store(true, Ordering::Release);
                        if let Some(old_producer) = producer.take() {
                            old_producer.stop(&active_output.state);
                        }
                        active_output.state.producer_done.store(true, Ordering::Release);
                        let _ = flush_output_ring(&active_output.state);
                    } else if let Some(old_producer) = producer.take() {
                        old_producer.shutdown();
                    }
                    let _ = events.send(AudioEvent::Playing {
                        id: current_id,
                        value: false,
                    });
                }
                AudioCommand::Volume(volume) => {
                    if let Some(active_output) = output.as_ref() {
                        active_output.state.set_volume(volume);
                    }
                }
                AudioCommand::Seek(seconds) => {
                    if let (Some(active_output), Some(active_producer)) =
                        (output.as_ref(), producer.as_ref())
                    {
                        if seconds.is_finite() {
                            let target = if duration > 0.0 {
                                seconds.clamp(0.0, duration)
                            } else {
                                seconds.max(0.0)
                            };
                            let was_playing = is_playing;
                            active_output.state.paused.store(true, Ordering::Release);

                            let (barrier_tx, barrier_rx) = mpsc::channel();
                            let barrier = active_producer
                                .commands
                                .send(ProducerCommand::PauseBarrier(barrier_tx))
                                .is_ok()
                                && barrier_rx.recv_timeout(FLUSH_TIMEOUT).is_ok();

                            if barrier && flush_output_ring(&active_output.state) {
                                let (reply_tx, reply_rx) = mpsc::channel();
                                let seek_sent = active_producer
                                    .commands
                                    .send(ProducerCommand::Seek {
                                        seconds: target,
                                        reply: reply_tx,
                                    })
                                    .is_ok();
                                let seek_result = if seek_sent {
                                    reply_rx.recv_timeout(FLUSH_TIMEOUT).ok()
                                } else {
                                    None
                                };

                                match seek_result {
                                    Some(Ok(())) => {
                                        position_base = target;
                                        active_output
                                            .state
                                            .consumed_frames
                                            .store(0, Ordering::Relaxed);
                                        active_output
                                            .state
                                            .output_armed
                                            .store(false, Ordering::Release);
                                        active_output
                                            .state
                                            .producer_done
                                            .store(false, Ordering::Release);
                                    }
                                    Some(Err(message)) => {
                                        let _ = events.send(AudioEvent::Warning {
                                            id: current_id,
                                            message,
                                        });
                                    }
                                    None => {
                                        let _ = events.send(AudioEvent::Warning {
                                            id: current_id,
                                            message: "The decoder did not respond to the seek request.".to_owned(),
                                        });
                                    }
                                }

                                if was_playing {
                                    let _ = active_producer
                                        .commands
                                        .send(ProducerCommand::SetPaused(false));
                                    active_output.state.paused.store(false, Ordering::Release);
                                }
                                is_playing = was_playing;
                            } else {
                                if was_playing {
                                    let _ = active_producer
                                        .commands
                                        .send(ProducerCommand::SetPaused(false));
                                    active_output.state.paused.store(false, Ordering::Release);
                                }
                                let _ = events.send(AudioEvent::Warning {
                                    id: current_id,
                                    message: "The audio output did not acknowledge the seek buffer reset.".to_owned(),
                                });
                            }
                        }
                    }
                }
                AudioCommand::Shutdown => break,
            }
        }

        let stream_failed = output
            .as_ref()
            .map(|active_output| {
                active_output
                    .state
                    .stream_failed
                    .swap(false, Ordering::AcqRel)
            })
            .unwrap_or(false);
        if stream_failed {
            let failed_state = output.as_ref().map(|active_output| {
                active_output.state.paused.store(true, Ordering::Release);
                Arc::clone(&active_output.state)
            });
            if let Some(old_producer) = producer.take() {
                if let Some(state) = failed_state.as_ref() {
                    old_producer.stop(state);
                } else {
                    old_producer.shutdown();
                }
            }
            output = None;
            is_playing = false;
            has_terminal_error = true;
            let _ = events.send(AudioEvent::DeviceError {
                id: current_id,
                message: "The audio device stream failed. Reconnect or select another output device, then try playback again.".to_owned(),
            });
        }

        let mut producer_error = None;
        if let Some(active_producer) = producer.as_ref() {
            loop {
                match active_producer.events.try_recv() {
                    Ok(ProducerEvent::Started { duration: track_duration }) => {
                        duration = track_duration;
                        let _ = events.send(AudioEvent::Started {
                            id: current_id,
                            duration: track_duration,
                        });
                    }
                    Ok(ProducerEvent::Error(message)) => {
                        producer_error = Some(message);
                        break;
                    }
                    Err(_) => break,
                }
            }
        }

        if let Some(message) = producer_error {
            if let Some(active_output) = output.as_ref() {
                active_output.state.paused.store(true, Ordering::Release);
                if let Some(old_producer) = producer.take() {
                    old_producer.stop(&active_output.state);
                }
                let _ = flush_output_ring(&active_output.state);
            }
            is_playing = false;
            has_terminal_error = true;
            let _ = events.send(AudioEvent::Error {
                id: current_id,
                message,
            });
        }

        if let Some(active_output) = output.as_ref() {
            let state = &active_output.state;
            if state.underruns.load(Ordering::Relaxed) >= 3 && !underrun_warning_sent {
                underrun_warning_sent = true;
                let count = state.underruns.load(Ordering::Relaxed);
                let _ = events.send(AudioEvent::Warning {
                    id: current_id,
                    message: format!(
                        "Playback encountered {count} audio buffer underruns and rebuffered. If it continues, check system load or try another output device."
                    ),
                });
            }

            if producer.is_some()
                && state.producer_done.load(Ordering::Acquire)
                && state.ring.len() == 0
                && !has_terminal_error
            {
                report_audio_underruns(current_id, state, &events);
                state.paused.store(true, Ordering::Release);
                if let Some(finished_producer) = producer.take() {
                    finished_producer.stop(state);
                }
                is_playing = false;
                let _ = events.send(AudioEvent::Finished { id: current_id });
            }

            if producer.is_some() {
                let seconds = position_base
                    + state.consumed_frames.load(Ordering::Relaxed) as f64
                        / f64::from(state.sample_rate);
                let seconds = if duration > 0.0 {
                    seconds.min(duration)
                } else {
                    seconds
                };
                let _ = events.send(AudioEvent::Position {
                    id: current_id,
                    seconds,
                });
            }
        }

        let now = Instant::now();
        if is_playing && now >= next_underrun_report {
            if let Some(active_output) = output.as_ref() {
                report_audio_underruns(current_id, &active_output.state, &events);
            }
            next_underrun_report = now + UNDERRUN_LOG_INTERVAL;
        }

        ctx.request_repaint();
    }

    if let Some(active_output) = output.as_ref() {
        active_output.state.paused.store(true, Ordering::Release);
        if let Some(old_producer) = producer.take() {
            old_producer.stop(&active_output.state);
        }
    } else if let Some(old_producer) = producer.take() {
        old_producer.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn underrun_diagnostics_publish_counter_to_ui() {
        let state = PlaybackState::new(48_000, 2);
        state.underruns.store(2, Ordering::Relaxed);
        let (events, received) = mpsc::channel();

        report_audio_underruns(42, &state, &events);

        assert!(matches!(
            received.try_recv(),
            Ok(AudioEvent::UnderrunCount { id: 42, count: 2 })
        ));
    }

    #[test]
    fn callback_zero_fills_and_reports_buffer_underrun() {
        let state = PlaybackState::new(48_000, 2);
        state.paused.store(false, Ordering::Relaxed);
        state.output_armed.store(true, Ordering::Relaxed);
        assert_eq!(state.ring.push(&[0.25, -0.25, 1.2, -1.2]), 4);

        let mut output = [1.0_f32; 8];
        render_output(&state, &mut output);

        assert_eq!(output, [0.0; 8]);
        assert_eq!(state.ring.len(), 4);
        assert_eq!(state.underruns.load(Ordering::Relaxed), 1);
        assert_eq!(state.consumed_frames.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn callback_rebuffers_after_underrun_without_dropping_queued_audio() {
        let mut state = PlaybackState::new(48_000, 2);
        state.prebuffer_samples = 8;
        state.paused.store(false, Ordering::Relaxed);
        state.ring.push(&[0.1; 8]);

        let mut output = [0.0_f32; 8];
        render_output(&state, &mut output);
        assert_eq!(output, [0.1; 8]);

        state.ring.push(&[0.75, -0.75]);
        output.fill(1.0);
        render_output(&state, &mut output);
        assert_eq!(output, [0.0; 8]);
        assert_eq!(state.ring.len(), 2);
        assert_eq!(state.underruns.load(Ordering::Relaxed), 1);
        assert!(!state.output_armed.load(Ordering::Relaxed));

        state.ring.push(&[0.5; 6]);
        render_output(&state, &mut output);
        assert_eq!(output, [0.75, -0.75, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5]);
        assert_eq!(state.underruns.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn output_clamp_does_not_change_samples_within_full_scale() {
        for sample in [-1.0, -0.99, -0.5, 0.0, 0.5, 0.99, 1.0] {
            assert_eq!(clamp_output_sample(sample), sample);
        }
        assert_eq!(clamp_output_sample(1.25), 1.0);
        assert_eq!(clamp_output_sample(-1.25), -1.0);
        assert_eq!(clamp_output_sample(f32::NAN), 0.0);
    }

    #[test]
    fn same_rate_resampling_preserves_samples_exactly() {
        let input = [0.0, 0.25, -0.75, 0.99, -1.0, 0.125];
        let mut resampler = SincResampler::new(48_000, 48_000, 2);
        resampler.append(&input);
        let mut output = Vec::new();
        resampler.process(false, &mut output);

        assert_eq!(output, input);
    }

    #[test]
    fn prebuffer_silence_is_not_counted_as_an_underrun() {
        let state = PlaybackState::new(48_000, 2);
        assert_eq!(state.prebuffer_samples, 33_600);
        state.paused.store(false, Ordering::Relaxed);
        let mut output = [1.0_f32; 16];
        render_output(&state, &mut output);

        assert_eq!(output, [0.0; 16]);
        assert_eq!(state.underruns.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn sinc_resampler_produces_device_rate_frames_and_finite_samples() {
        let mut resampler = SincResampler::new(44_100, 48_000, 1);
        let mut input = Vec::new();
        for frame in 0..4_410 {
            let time = frame as f32 / 44_100.0;
            input.push((time * 440.0 * std::f32::consts::TAU).sin() * 0.5);
        }

        let mut output = Vec::new();
        for chunk in input.chunks(441) {
            resampler.append(chunk);
            let mut converted = Vec::new();
            resampler.process(false, &mut converted);
            output.extend(converted);
        }
        let mut tail = Vec::new();
        resampler.process(true, &mut tail);
        output.extend(tail);

        assert_eq!(output.len(), 4_800);
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert!(output.iter().any(|sample| sample.abs() > 0.45));
    }

    #[test]
    fn sinc_resampler_preserves_high_audio_band_when_upsampling() {
        let mut resampler = SincResampler::new(44_100, 48_000, 1);
        let input = (0..4_410)
            .map(|frame| {
                let time = frame as f32 / 44_100.0;
                (time * 20_000.0 * std::f32::consts::TAU).sin() * 0.5
            })
            .collect::<Vec<_>>();
        let mut output = Vec::new();
        for chunk in input.chunks(441) {
            resampler.append(chunk);
            let mut converted = Vec::new();
            resampler.process(false, &mut converted);
            output.extend(converted);
        }
        let mut tail = Vec::new();
        resampler.process(true, &mut tail);
        output.extend(tail);

        let settled = &output[256..output.len() - 256];
        let rms = (settled
            .iter()
            .map(|sample| f64::from(*sample).powi(2))
            .sum::<f64>()
            / settled.len() as f64)
            .sqrt();
        assert!((rms - 0.5 / 2.0_f64.sqrt()).abs() < 0.01);
    }

    #[test]
    fn mono_audio_is_duplicated_for_stereo_output() {
        let mut mapper = ChannelMapper::new(Channels::FRONT_LEFT, 2);
        let mut output = Vec::new();
        mapper.map_interleaved(&[0.3, -0.2], &mut output);

        assert_eq!(output, vec![0.3, 0.3, -0.2, -0.2]);
    }
}
