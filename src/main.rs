mod audio;

use std::sync::{Arc, Mutex};
use std::{env, fs, thread, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use sdl3::event::Event;
use sdl3::keyboard::Keycode;
use sdl3::pixels::{Color, PixelFormat};
use sdl3::sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX;
use sdl3::video::FullscreenType;

fn camera_path() -> Result<String> {
    for entry in fs::read_dir("/sys/class/video4linux")? {
        let path = entry?.path();
        if fs::read_to_string(path.join("name"))?.contains("Elgato 4K S")
            && fs::read_to_string(path.join("index"))?.trim() == "0"
        {
            return Ok(format!(
                "/dev/{}",
                path.file_name().unwrap().to_string_lossy()
            ));
        }
    }
    bail!("Elgato 4K S capture device not found")
}

fn main() -> Result<()> {
    let (width, height, fps) = match env::args().nth(1).as_deref() {
        None | Some("1080p60") => (1920, 1080, 60),
        Some("1080p120") => (1920, 1080, 120),
        Some("4k30") => (3840, 2160, 30),
        Some("4k60") => (3840, 2160, 60),
        _ => bail!("Usage: purrview [1080p60|1080p120|4k30|4k60]"),
    };
    let path = camera_path()?;
    let mut camera = rscam::new(&path).with_context(|| format!("Opening {path}"))?;
    camera
        .start(&rscam::Config {
            resolution: (width, height),
            interval: (1, fps),
            format: b"NV12",
            nbuffers: 4,
            ..Default::default()
        })
        .with_context(|| {
            format!(
                "Starting {width}x{height} NV12 at {fps} fps. Try 1080p60 or 4k30 if unsupported"
            )
        })?;

    // Dropping a superseded frame immediately returns its mmap buffer to V4L2.
    let camera = Arc::new(camera);
    let latest = Arc::new(Mutex::new(None));
    let pending = Arc::downgrade(&latest);
    let capture = camera.clone();
    thread::spawn(move || {
        loop {
            let frame = capture.capture();
            let Some(slot) = pending.upgrade() else { break };
            let failed = frame.is_err();
            *slot.lock().unwrap() = Some(frame);
            if failed {
                break;
            }
        }
    });

    let sdl = sdl3::init()?;
    let window = sdl
        .video()?
        .window("purrview", 1280, 720)
        .resizable()
        .build()?;
    let mut canvas = window.into_canvas();
    canvas.set_draw_color(Color::BLACK);
    canvas.set_logical_size(width, height, SDL_LOGICAL_PRESENTATION_LETTERBOX)?;
    let textures = canvas.texture_creator();
    let mut texture = textures.create_texture_streaming(PixelFormat::NV12, width, height)?;
    let mut events = sdl.event_pump()?;
    let mut audio = audio::Playback::open(&sdl)
        .map_err(|e| eprintln!("Audio unavailable: {e:#}"))
        .ok();
    let mut muted = false;
    let mut redraw = true;
    let mut has_picture = false;
    loop {
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } => return Ok(()),
                Event::Window { .. } => redraw = true,
                Event::KeyDown {
                    keycode: Some(key),
                    repeat: false,
                    ..
                } => match key {
                    Keycode::Escape | Keycode::Q => return Ok(()),
                    Keycode::F | Keycode::F11 => {
                        let enter = canvas.window().fullscreen_state() == FullscreenType::Off;
                        canvas.window_mut().set_fullscreen(enter)?;
                    }
                    Keycode::M => muted = !muted,
                    _ => {}
                },
                _ => {}
            }
        }
        if let Some(player) = &mut audio
            && let Err(e) = player.feed(muted)
        {
            eprintln!("Audio stopped: {e:#}");
            audio = None;
        }
        let frame = latest.lock().unwrap().take();
        if let Some(frame) = frame {
            let frame = frame.context("Reading Elgato video")?;
            ensure!(
                frame.len() == (width * height * 3 / 2) as usize,
                "Unexpected NV12 frame size: {}",
                frame.len()
            );
            texture.update(None, &frame, width as usize)?;
            has_picture = true;
            redraw = true;
        }
        if redraw {
            canvas.clear();
            if has_picture {
                canvas.copy(&texture, None, None)?;
            }
            ensure!(canvas.present(), "Presenting frame: {}", sdl3::get_error());
            redraw = false;
        } else {
            thread::sleep(Duration::from_millis(1));
        }
    }
}
