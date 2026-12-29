# Port Kit

The code shared by my unofficial game ports, written in Rust for Windows and Linux on top of [miniquad](https://github.com/not-fl3/miniquad). It contains no game files.

| Module | What it does |
|---|---|
| `pad` | Up to four Xbox gamepads, with hot-plugging and per-pad rumble (XInput on Windows, `/dev/input` on Linux); several pads can act as one |
| `window` | Window centred on the screen, with the ports' icon, Arc Dark title bar (Windows 11), borderless fullscreen with Alt+Enter or F11, game screen fitted to the window, mouse position on it, screen kept on while playing (Windows) |
| `clock` | Fixed frame rate (how many frames are due), local time |
| `audio` | Sound output ([cpal](https://github.com/RustAudio/cpal)) and Ogg Vorbis or MP3 decoding (features `vorbis` and `mp3`, [Symphonia](https://github.com/pdeljanov/Symphonia)) |
| `original` | Finds the player's own copy of the game, or lets them choose it, and recognises it by its CRC32 |
| `save` | Settings, progress and the path of the original in a grouped JSON file, written at every change, in `Documents\My Games` (`~/.local/share` on Linux) or next to the executable when a `portable.txt` is there |
| `folders` | The user's documents and pictures folders |
| `message` | Arc Dark error window shown when a game cannot start, with a button to the website, and a Browse button when the original is missing (printed to the terminal on Linux) |
| `crash` | On an internal error, shows it and saves a report next to the save file |
| `rollback` | Two-player game over a network: only the inputs travel, late ones are guessed, then the frames replayed |
| `lobby` | Arc Dark window (command line on Linux) where two players meet: on the same network, through a relay, by room name, or directly, one hosting the other with a short code instead of an IP address, the router opening the port by itself (UPnP); also opened by a small program next to the game, which can run a relay |
| `link`, `online` | The relay, which hides each player's address from the other, the connection, and the game run between them (in development) |
| `png` | PNG screenshots |
| `snapshot` | Test mode of debug builds: plays a given number of frames with scripted input and no sound, saves the window as PNG and quits |
| [build/](build/) | `port-kit-build`, called by each port's `build.rs`: puts the [icon](icon/), the [manifest](windows.manifest) (user rights, per-monitor DPI) and the name, version and author in the Windows executable |

```toml
[build-dependencies]
port-kit-build = { git = "https://github.com/Nyaldee/port-kit" }

[dependencies]
port-kit = { git = "https://github.com/Nyaldee/port-kit" }
```

On Linux, building needs `pkg-config` and `libasound2-dev`. `cargo run --example message` shows the error window, `cargo run --example crash` the one of a crash, `cargo run --example lobby` the online one, and `cargo run --example relay` starts a relay, which can also delay and lose messages for trials.

## License

Copyright (C) 2026 Nyaldee, [GNU GPL v3.0](LICENSE). [Claude](https://claude.com), Anthropic's AI, contributed to the code.
