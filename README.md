# Aurora Music

Aurora Music is a native desktop music player written in Rust, using egui for its interface and Rodio/Symphonia for audio playback. It can import individual audio files or scan folders, display embedded cover art, and save library metadata and player preferences between runs. Imported tracks refer to their original files; the app does not copy or modify them.

## Features

- Import files or scan folders; drag and drop files into the app.
- Search and sort the library, mark favorites, and manage a playback queue.
- Shuffle, repeat, seek, and adjust volume.
- Dark/light themes, accent colors, compact lists, and optional artwork.
- A rounded, dark-themed music-note icon for the window and Windows executable.
- Keyboard shortcuts are listed in **Settings → Keyboard Shortcuts**.

The file picker and scanner use the extension list in `src/library.rs`. A file must also contain a codec the bundled audio decoder can read; a matching extension alone does not guarantee playback.

## Build and run

Install the stable Rust toolchain, then run from the repository root:

```sh
cargo run --release
```

Run the test suite with:

```sh
cargo test
```

The project enables X11 and Wayland support for Linux and has a Windows x64 build workflow. Native platform development libraries may be required by `eframe`, `rfd`, and the audio backend. Windows builds use the MSVC toolchain and are produced by the GitHub Actions workflow in `.github/workflows/build.yml`. The workflow provides both the directly runnable `Aurora-Music.exe` and an `Aurora-Music-Setup.exe` installer. The per-user installer creates a Start Menu shortcut, offers an optional desktop shortcut, and registers a normal Windows uninstaller under **Settings → Apps**; it does not require administrator access. Uninstalling removes the application but leaves the user's saved library and preferences intact.

## Persistence and files

The application uses eframe's native persistence to save its library entries and preferences. Library entries store file paths and metadata, not copies of audio files. Moving or deleting an imported file can make its saved library entry unavailable; re-import the new location if that happens.

## License

Aurora Music is distributed under the MIT License; see [`LICENSE`](LICENSE).
