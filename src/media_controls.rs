#[cfg(windows)]
use std::sync::mpsc::Receiver;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaAction {
    Play,
    Pause,
    Next,
    Previous,
    Seek(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaStatus {
    Closed,
    Changing,
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaSnapshot {
    pub title: Option<String>,
    pub artist: String,
    pub album: String,
    pub status: MediaStatus,
    pub position: f64,
    pub duration: f64,
    pub can_next: bool,
    pub can_previous: bool,
}

impl Default for MediaSnapshot {
    fn default() -> Self {
        Self {
            title: None,
            artist: String::new(),
            album: String::new(),
            status: MediaStatus::Closed,
            position: 0.0,
            duration: 0.0,
            can_next: false,
            can_previous: false,
        }
    }
}

#[cfg(windows)]
use std::sync::Arc;

#[cfg(windows)]
pub struct MediaControls {
    shared: Arc<win::Shared>,
    actions: Receiver<MediaAction>,
}

#[cfg(not(windows))]
pub struct MediaControls {}

#[cfg(windows)]
impl Drop for MediaControls {
    fn drop(&mut self) {
        win::stop(&self.shared);
    }
}

impl MediaControls {
    pub fn new(ctx: eframe::egui::Context) -> Self {
        #[cfg(windows)]
        {
            win::start(ctx)
        }

        #[cfg(not(windows))]
        {
            let _ = ctx;
            Self {}
        }
    }

    pub fn update(&self, snapshot: MediaSnapshot) {
        #[cfg(windows)]
        win::publish(&self.shared, snapshot);

        #[cfg(not(windows))]
        let _ = snapshot;
    }

    pub fn receive(&self) -> Option<MediaAction> {
        #[cfg(windows)]
        {
            self.actions.try_recv().ok()
        }

        #[cfg(not(windows))]
        {
            None
        }
    }
}

#[cfg(windows)]
mod win {
    use super::{MediaAction, MediaSnapshot, MediaStatus};

    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::{Arc, Mutex, OnceLock, mpsc};
    use std::thread;

    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Com::{
        COINIT_MULTITHREADED,
        CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW,
        DefWindowProcW,
        DestroyWindow,
        DispatchMessageW,
        GetMessageW,
        MSG,
        PostMessageW,
        PostQuitMessage,
        RegisterClassExW,
        WINDOW_EX_STYLE,
        WNDCLASSEXW,
        WM_APP,
        WM_CLOSE,
        WS_OVERLAPPED,
    };
    use windows::core::{HSTRING, factory, w};

    const WM_UPDATE: u32 = WM_APP + 1;

    pub(super) struct Shared {
        snapshot: Mutex<MediaSnapshot>,
        actions: mpsc::Sender<MediaAction>,
        hwnd: AtomicIsize,
        stopping: AtomicBool,
    }

    struct Controls {
        smtc: SystemMediaTransportControls,
        last_snapshot: Option<MediaSnapshot>,
    }

    static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();
    static CONTROLS: OnceLock<Mutex<Option<Controls>>> = OnceLock::new();

    pub(super) fn start(ctx: eframe::egui::Context) -> super::MediaControls {
        let (action_sender, actions) = mpsc::channel();
        let shared = Arc::new(Shared {
            snapshot: Mutex::new(MediaSnapshot::default()),
            actions: action_sender,
            hwnd: AtomicIsize::new(0),
            stopping: AtomicBool::new(false),
        });

        if SHARED.set(shared.clone()).is_ok() {
            let thread_shared = shared.clone();
            let thread_ctx = ctx.clone();
            if let Err(error) = thread::Builder::new()
                .name("aurora-windows-media-controls".to_owned())
                .spawn(move || {
                    if let Err(error) = run(thread_shared, thread_ctx) {
                        eprintln!("Windows media controls are unavailable: {error}");
                    }
                })
            {
                eprintln!("Could not start Windows media controls: {error}");
            }
        }

        super::MediaControls { shared, actions }
    }

    pub(super) fn publish(shared: &Shared, snapshot: MediaSnapshot) {
        *lock(&shared.snapshot) = snapshot;
        post_to_window(shared, WM_UPDATE);
    }

    pub(super) fn stop(shared: &Shared) {
        shared.stopping.store(true, Ordering::Release);
        post_to_window(shared, WM_CLOSE);
    }

    fn post_to_window(shared: &Shared, message: u32) {
        let hwnd = shared.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            let hwnd = HWND(hwnd as _);
            // SAFETY: the message is posted to the hidden window owned by this module.
            unsafe {
                let _ = PostMessageW(hwnd, message, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn run(
        shared: Arc<Shared>,
        ctx: eframe::egui::Context,
    ) -> windows::core::Result<()> {
        // This dedicated thread owns the WinRT apartment and its hidden window.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let _apartment = ComApartment;

        if shared.stopping.load(Ordering::Acquire) {
            return Ok(());
        }

        let hwnd = create_hidden_window()?;
        shared.hwnd.store(hwnd.0 as isize, Ordering::Release);
        if shared.stopping.load(Ordering::Acquire) {
            post_to_window(&shared, WM_CLOSE);
        }

        let interop = factory::<
            SystemMediaTransportControls,
            ISystemMediaTransportControlsInterop,
        >()?;
        // SAFETY: `hwnd` is a live hidden window created on this thread.
        let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };
        smtc.SetIsEnabled(false)?;
        smtc.SetIsPlayEnabled(true)?;
        smtc.SetIsPauseEnabled(true)?;
        smtc.SetIsNextEnabled(false)?;
        smtc.SetIsPreviousEnabled(false)?;

        let button_sender = shared.actions.clone();
        let button_ctx = ctx.clone();
        let button_handler = TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            let Some(args) = args.as_ref() else {
                return Ok(());
            };

            let action = match args.Button()? {
                SystemMediaTransportControlsButton::Play => MediaAction::Play,
                SystemMediaTransportControlsButton::Pause => MediaAction::Pause,
                SystemMediaTransportControlsButton::Next => MediaAction::Next,
                SystemMediaTransportControlsButton::Previous => MediaAction::Previous,
                _ => return Ok(()),
            };

            if button_sender.send(action).is_ok() {
                button_ctx.request_repaint();
            }
            Ok(())
        });
        smtc.ButtonPressed(&button_handler)?;

        let seek_sender = shared.actions.clone();
        let seek_ctx = ctx;
        let seek_handler = TypedEventHandler::<
            SystemMediaTransportControls,
            PlaybackPositionChangeRequestedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                let position = args.RequestedPlaybackPosition()?.Duration.max(0) as f64
                    / 10_000_000.0;
                if seek_sender.send(MediaAction::Seek(position)).is_ok() {
                    seek_ctx.request_repaint();
                }
            }
            Ok(())
        });
        smtc.PlaybackPositionChangeRequested(&seek_handler)?;

        let _ = CONTROLS.set(Mutex::new(Some(Controls {
            smtc,
            last_snapshot: None,
        })));
        apply_latest();

        let mut message = MSG::default();
        // SAFETY: process messages for the hidden window on its owning thread.
        unsafe {
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                DispatchMessageW(&message);
            }
        }

        if let Some(controls) = CONTROLS.get() {
            if let Some(controls) = lock(controls).take() {
                let _ = controls.smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed);
                let _ = controls.smtc.SetIsEnabled(false);
            }
        }

        shared.hwnd.store(0, Ordering::Release);
        Ok(())
    }

    fn create_hidden_window() -> windows::core::Result<HWND> {
        let instance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("AuroraMusic.MediaControls"),
            ..Default::default()
        };

        // SAFETY: the class definition and callback remain valid for the process lifetime.
        unsafe {
            RegisterClassExW(&class);
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("AuroraMusic.MediaControls"),
                w!("Aurora Music Media Controls"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                instance,
                None,
            )
        }
    }

    unsafe extern "system" fn window_proc(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_UPDATE {
            apply_latest();
            return LRESULT(0);
        }
        if message == WM_CLOSE {
            // SAFETY: close the hidden window and stop its owning thread's loop.
            unsafe {
                let _ = DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            return LRESULT(0);
        }

        // SAFETY: forward messages not used by the media-control bridge.
        unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
    }

    fn apply_latest() {
        let Some(shared) = SHARED.get() else {
            return;
        };
        let snapshot = lock(&shared.snapshot).clone();
        let Some(controls) = CONTROLS.get() else {
            return;
        };
        let mut controls = lock(controls);
        let Some(controls) = controls.as_mut() else {
            return;
        };

        if let Err(error) = apply(controls, snapshot) {
            eprintln!("Could not update Windows media controls: {error}");
        }
    }

    fn apply(
        controls: &mut Controls,
        snapshot: MediaSnapshot,
    ) -> windows::core::Result<()> {
        let has_track = snapshot.title.is_some();
        let previous = controls.last_snapshot.as_ref();

        if !has_track {
            if previous.is_some_and(|previous| previous.title.is_some()) {
                controls.smtc.DisplayUpdater()?.ClearAll()?;
                controls.smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
                controls.smtc.SetIsEnabled(false)?;
                controls.smtc.SetIsNextEnabled(false)?;
                controls.smtc.SetIsPreviousEnabled(false)?;
            }
            controls.last_snapshot = Some(snapshot);
            return Ok(());
        }

        let metadata_changed = previous.is_none_or(|previous| {
            previous.title != snapshot.title
                || previous.artist != snapshot.artist
                || previous.album != snapshot.album
        });
        let status_changed = previous.is_none_or(|previous| {
            previous.status != snapshot.status
        });
        let transport_changed = previous.is_none_or(|previous| {
            previous.can_next != snapshot.can_next
                || previous.can_previous != snapshot.can_previous
        });
        let timeline_changed = previous.is_none_or(|previous| {
            previous.status != snapshot.status
                || previous.duration != snapshot.duration
                || (previous.position - snapshot.position).abs() >= 1.0
        });

        if previous.is_none_or(|previous| previous.title.is_none()) {
            controls.smtc.SetIsEnabled(true)?;
            controls.smtc.SetIsPlayEnabled(true)?;
            controls.smtc.SetIsPauseEnabled(true)?;
        }

        if metadata_changed {
            let updater = controls.smtc.DisplayUpdater()?;
            updater.SetType(MediaPlaybackType::Music)?;
            let music = updater.MusicProperties()?;
            let title = snapshot.title.as_deref().unwrap_or("Unknown track");
            music.SetTitle(&HSTRING::from(title))?;
            music.SetArtist(&HSTRING::from(snapshot.artist.as_str()))?;
            music.SetAlbumTitle(&HSTRING::from(snapshot.album.as_str()))?;
            updater.Update()?;
        }

        if status_changed {
            controls.smtc.SetPlaybackStatus(match snapshot.status {
                MediaStatus::Closed => MediaPlaybackStatus::Closed,
                MediaStatus::Changing => MediaPlaybackStatus::Changing,
                MediaStatus::Playing => MediaPlaybackStatus::Playing,
                MediaStatus::Paused => MediaPlaybackStatus::Paused,
                MediaStatus::Stopped => MediaPlaybackStatus::Stopped,
            })?;
        }

        if transport_changed {
            controls.smtc.SetIsNextEnabled(snapshot.can_next)?;
            controls.smtc.SetIsPreviousEnabled(snapshot.can_previous)?;
        }

        let duration = finite_nonnegative(snapshot.duration);
        if timeline_changed && duration > 0.0 {
            let position = finite_nonnegative(snapshot.position).min(duration);
            let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
            timeline.SetStartTime(TimeSpan { Duration: 0 })?;
            timeline.SetMinSeekTime(TimeSpan { Duration: 0 })?;
            timeline.SetEndTime(to_time_span(duration))?;
            timeline.SetMaxSeekTime(to_time_span(duration))?;
            timeline.SetPosition(to_time_span(position))?;
            controls.smtc.UpdateTimelineProperties(&timeline)?;
        }

        controls.last_snapshot = Some(snapshot);
        Ok(())
    }

    fn finite_nonnegative(value: f64) -> f64 {
        if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        }
    }

    fn to_time_span(seconds: f64) -> TimeSpan {
        let max_seconds = i64::MAX as f64 / 10_000_000.0;
        let ticks = (finite_nonnegative(seconds).min(max_seconds) * 10_000_000.0).round();
        TimeSpan {
            Duration: ticks as i64,
        }
    }

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|error| error.into_inner())
    }

    struct ComApartment;

    impl Drop for ComApartment {
        fn drop(&mut self) {
            // SAFETY: this balances the successful CoInitializeEx in `run`.
            unsafe { CoUninitialize() };
        }
    }
}
