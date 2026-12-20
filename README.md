# purrview

A small, dedicated viewer for an Elgato capture card on Linux: show the card's
picture fullscreen with as little input lag as possible, and play its sound.
Nothing else. The name is "preview" with a cat in it, because "el gato" is
"the cat".

## Hardware support

Purrview targets the **Elgato 4K S on Linux**. It finds video by the device
name and V4L2 index 0, requests NV12, and opens ALSA `hw:S,0` for 48 kHz
stereo S16_LE audio. It uses the default playback device. Other capture
cards and multiple identical cards are currently unsupported. The viewer
itself has no Omarchy, Hyprland or NVIDIA dependency.

## Install on Omarchy

Once hosted on GitHub, replace `OWNER` with the repository owner and run
this in a terminal.

```sh
git clone --depth 1 https://github.com/OWNER/purrview.git && sh purrview/install.sh --omarchy
```

From an existing checkout, run `sh install.sh --omarchy`. Omarchy installs
missing dependencies through pacman, which can prompt for a password.
The build and launcher installation run as your user. Search for
**Purrview** in the launcher. To update, run
`git -C purrview pull --ff-only && sh purrview/install.sh --omarchy`
from the parent directory.

## Running purrview

Install Rust, SDL3, ALSA development files and pkg-config. On Arch the
system packages are `sdl3`, `alsa-lib` and `pkgconf`.

Run `sh install.sh` to build and install **Purrview** in your app launcher.
The launcher uses `~/.local/bin/purrview`, so include `~/.local/bin` in
your desktop session's PATH. Run the same command to update the installed copy.

Run `cargo run --release` for 1080p60. The window follows the compositor's
tiling and fits the entire picture with black borders. Press **F** or **F11**
for fullscreen, **M** to mute or unmute, and **Q** or **Esc** to quit.

Select a mode with `cargo run --release -- 1080p120`, `4k30` or `4k60`.
The viewer requires uncompressed NV12. On the tested connection 4K tops
out at 30 fps in NV12. Only MJPEG offers 4K60 there.

The viewer opens the Elgato directly through V4L2 and keeps the newest
mapped frame for SDL3 to display. ALSA captures from `hw:S,0` and SDL3
plays to the default output. If capture is busy, video continues silently.
See the audio troubleshooting notes below and restart after freeing the device.

The following notes describe the original investigation.

## Why this exists

The use case is playing a console through the capture card while looking at a
PC monitor. What matters is input lag: the time between a controller action and
seeing it on screen.

Elgato's own viewer (Elgato Studio) exists only for Windows and macOS. On this
machine the alternatives were tried and each fell short:

- **mpv**: about one second of input lag and no sound, even with its
  low-latency options. Not usable.
- **OBS Studio**: picture and input lag are fine and sound works, but its
  fullscreen "projector" crashes OBS on this system (details below). OBS is
  also far more than a viewer.

So the goal is a tool that does what OBS does well for this one job, and can go
fullscreen.

## Goals

- Fullscreen (and windowed) picture from the card with minimal input lag.
- The card's sound, played on the default output, with a small buffer.
- Pick the capture mode: 1080p at 60 or 120 fps, 4K at 60 fps.
- A few keys: fullscreen toggle, mute, quit.

Not goals: recording, streaming, scenes, overlays. OBS stays for those.

## The hardware and how Linux sees it

Elgato 4K S, USB id `0fd9:00af`, on a USB 3 (SuperSpeed) port. It needs no
driver: it is a standard UVC video device plus a standard USB audio device.

**Video**: `/dev/video0` is the capture node (`/dev/video1` is only its
metadata node). The device number can change; find it by name.

| Format | Largest size | Notes |
|---|---|---|
| NV12 (Y/UV 4:2:0) | 3840x2160 | uncompressed |
| YUV420p | 3840x2160 | uncompressed |
| YUYV 4:2:2 | 2560x1080 / 1920x1080 | uncompressed |
| MJPEG | 3840x2160 | compressed; avoid, it costs decode time |
| 10-bit Y/UV 4:2:0 | 1920x1080 | ffmpeg could not use it |

Frame rates for NV12: 1920x1080 at 25, 30, 50, 60 and 120 fps; 3840x2160 at
25 and 30 fps on the latest check. Sizes in between (2560x1440, 3440x1440, 2560x1080,
1280x720 and SD) are offered too.

**Audio**: ALSA card with the id `S` (so `front:CARD=S,DEV=0` or `hw:S,0`). It
offers exactly one mode: S16_LE, 2 channels, 48000 Hz. It has no mixer controls
(no capture volume or switch). The card index is not stable; use the id.

Commands to check this again:

```bash
v4l2-ctl -d /dev/video0 --list-formats-ext
cat /proc/asound/cards
cat /proc/asound/card0/stream0          # card index may differ
```

## What was learned

### How OBS is set up here (the reference that works)

Read from the user's OBS scene file, not guessed:

- Video source `pipewire-camera-source` ("Videoaufnahmegerät (PipeWire)"), so
  OBS gets the frames through PipeWire's camera support, not by opening
  `/dev/video0` itself. Mode: 1920x1080, YUY2, 25 fps.
- Audio source `alsa_input_capture` on `front:CARD=S,DEV=0`, so OBS reads the
  card's sound directly from ALSA, bypassing the sound server.
- OBS ran at 30 fps with a 1920x1080 canvas.

Even at those low rates the user judged the input lag as fine. So the capture
path is not the problem; mpv's lag came from its own buffering.

Assumption, not verified in OBS's source: OBS is fast because it never queues
video. Each time it draws, it shows the newest frame and drops older ones, and
it does not hold the picture back to keep it in sync with the sound. Confirm
this before building on it. OBS is open source; the relevant plugins are
`linux-pipewire` (camera), `linux-v4l2` and `linux-alsa`.

### Sound: two traps

1. **Through the sound server the card was silent.** Reading the PipeWire
   source `alsa_input.usb-Elgato_Elgato_4K_S_<serial>-02.analog-stereo` gave
   digital silence (-91 dB) in every measurement, also while the video stream
   was open. OBS, reading ALSA directly, had sound according to the user. The
   cause was not found, and it is not proven that the console was making sound
   at the moments of measurement. Treat "PipeWire delivers silence" as an open
   question, not a fact.
2. **PipeWire keeps the device open after use.** Once anything has read that
   PipeWire source, it stays in state IDLE instead of suspending, and holds the
   ALSA device. A direct ALSA open then fails with "device or resource busy".
   This happened to OBS after the mpv tests. Releasing it:

   ```bash
   S=$(pactl list short sources | rg -i elgato | cut -f2)
   pactl suspend-source "$S" 1 && pactl suspend-source "$S" 0
   ```

   The lingering IDLE state may come from Superwhisper's "keep microphone
   ready" feature, which replaces WirePlumber's suspend behaviour on this
   machine. That is a suspicion, not verified.

Consequence for purrview: reading ALSA directly is the route known to work, but
then it must cope with a busy device. Reading through PipeWire would be the
better citizen, but only once trap 1 is understood.

### The OBS projector crash

Opening a projector (fullscreen or windowed) kills OBS with:

```
wp_linux_drm_syncobj_surface_v1#81: error 4: Missing acquire timeline
warning: The Wayland connection experienced a fatal error: Protokollfehler
```

That is a Wayland explicit-sync protocol error: Hyprland rejects a frame OBS
commits on the new surface and closes the connection. Versions at the time:
OBS 33.0.3, Qt 6.12.1, Hyprland 0.57.2, NVIDIA driver 620.85.02.

Two workarounds were proposed and not yet tested:
`__NV_DISABLE_EXPLICIT_SYNC=1 obs` and `QT_QPA_PLATFORM=xcb obs`.

purrview draws on the same compositor with the same driver, so it has to
present frames correctly under explicit sync. Test fullscreen early.

## Design sketch

- **Capture**: uncompressed NV12 from the card, memory-mapped buffers, a small
  buffer count. Keep only the newest frame; never queue.
- **Display**: upload the frame to the GPU, convert NV12 to RGB in a shader,
  present without waiting behind a queue of frames (mailbox or immediate
  rather than a FIFO), no synchronisation to the audio clock.
- **Sound**: capture from the card, play to the default output (currently a
  FiiO K7 USB DAC) with a small buffer, independent of the video path.
- **Frame rate**: follow the card's mode, not a fixed 30.

## Options considered before implementation

- **Toolkit.** The user's first idea was GPUI (gpui.rs). The alternative is a
  plain window with a GPU library (`winit` + `wgpu`), with `v4l` for capture
  and `alsa` for sound. The app is nearly all video surface and almost no UI,
  which favours the plain route. Whether GPUI on Linux can show a new
  full-screen frame 60 to 120 times a second without extra copies or lag is
  unknown and must be checked before choosing it. Not decided.
- **Video route.** Open `/dev/video0` directly (V4L2), or go through PipeWire
  like OBS does. Direct V4L2 is simpler and has fewer layers; PipeWire lets
  other programs share the card.
- **Sound route.** See the two traps above.

## The machine

- Omarchy (Arch Linux), Hyprland 0.57.2 on Wayland, no X11 session.
- NVIDIA GeForce RTX 3060, proprietary driver 620.85.02.
- Monitors, all at scale 1: 1920x1080 at 75 Hz (iiyama), 2560x1440 at 60 Hz,
  1920x1200 at 60 Hz.
- Rust 1.100.1. Installed and useful for testing: `ffmpeg`, `v4l-utils`,
  `mpv`, `obs-studio`, GStreamer (`gst-launch-1.0`), `pw-loopback`.

## Measuring instead of guessing

Checks that worked without opening a window or making a sound:

```bash
# Is there a picture? Prints the average brightness of a frame.
ffmpeg -hide_banner -nostats -f v4l2 -video_size 1920x1080 -framerate 60 \
  -input_format nv12 -i /dev/video0 -frames:v 5 \
  -vf signalstats,metadata=print:key=lavfi.signalstats.YAVG -f null - 2>&1 \
  | rg -o 'YAVG=[0-9.]+' | tail -1

# Is there sound on the PipeWire source? -91 dB means digital silence.
ffmpeg -hide_banner -nostats -f pulse -i "$S" -t 3 -af volumedetect -f null - 2>&1 \
  | rg 'max_volume'

# Who holds the card's audio device right now?
cat /proc/asound/card0/pcm0c/sub0/status
```

Note that the second check itself triggers trap 2; release the device
afterwards.

Input lag has not been measured with numbers yet, only judged by eye. A way to
measure it (for example filming controller and screen together) would make
comparisons with OBS meaningful.
