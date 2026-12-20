use std::sync::mpsc::{Receiver, sync_channel};
use std::thread;

use alsa::pcm::{Access, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};
use anyhow::{Context, Result};
use sdl3::audio::{AudioFormat, AudioSpec, AudioStreamOwner};

// Five milliseconds of stereo PCM at 48 kHz.
const FRAMES: usize = 240;
const SAMPLES: usize = FRAMES * 2;
const BYTES_PER_FRAME: i32 = size_of::<[i16; 2]>() as i32;
// PipeWire may consume 1024 frames at once. Allow another two capture periods
// for scheduling jitter before starting playback.
const PREFILL: i32 = 1024 + 2 * FRAMES as i32;
const MAX_QUEUED: i32 = 2 * PREFILL;

pub struct Playback {
    stream: AudioStreamOwner,
    input: Receiver<([i16; SAMPLES], usize)>,
    playing: bool,
    muted: bool,
}

impl Playback {
    pub fn open(sdl: &sdl3::Sdl) -> Result<Self> {
        let pcm = PCM::new("hw:S,0", Direction::Capture, true)
            .context("Opening Elgato hw:S,0 (check whether PipeWire or OBS holds it)")?;
        {
            let params = HwParams::any(&pcm)?;
            params.set_access(Access::RWInterleaved)?;
            params.set_format(Format::s16())?;
            params.set_channels(2)?;
            params.set_rate(48000, ValueOr::Nearest)?;
            params.set_period_size_near(FRAMES as i64, ValueOr::Nearest)?;
            params.set_buffer_size_near(8 * FRAMES as i64)?;
            pcm.hw_params(&params)?;
        }
        let spec = AudioSpec {
            freq: Some(48000),
            channels: Some(2),
            format: Some(AudioFormat::S16LE),
        };
        sdl3::hint::set("SDL_AUDIO_DEVICE_SAMPLE_FRAMES", "256");
        let stream = sdl
            .audio()?
            .default_playback_device()
            .open_device_stream(Some(&spec))?;
        let (sender, input) = sync_channel(4);
        thread::spawn(move || {
            if let Err(e) = record(pcm, sender) {
                eprintln!("Audio capture stopped: {e:#}");
            }
        });
        Ok(Self {
            stream,
            input,
            playing: false,
            muted: false,
        })
    }

    pub fn feed(&mut self, muted: bool) -> Result<()> {
        if muted != self.muted {
            self.stream.set_gain(if muted { 0.0 } else { 1.0 })?;
            self.muted = muted;
        }
        for (samples, count) in self.input.try_iter() {
            let queued = self.stream.queued_bytes()? / BYTES_PER_FRAME;
            if self.playing && (queued == 0 || queued > MAX_QUEUED) {
                self.stream.pause()?;
                self.stream.clear()?;
                self.playing = false;
            }
            self.stream.put_data_i16(&samples[..count])?;
            if !self.playing && self.stream.queued_bytes()? / BYTES_PER_FRAME >= PREFILL {
                self.stream.resume()?;
                self.playing = true;
            }
        }
        Ok(())
    }
}

fn record(pcm: PCM, sender: std::sync::mpsc::SyncSender<([i16; SAMPLES], usize)>) -> Result<()> {
    let io = pcm.io_i16()?;
    let mut samples = [0; SAMPLES];
    pcm.start()?;
    loop {
        let read = pcm.wait(Some(100)).and_then(
            |ready| {
                if ready { io.readi(&mut samples) } else { Ok(0) }
            },
        );
        match read {
            Ok(0) => continue,
            Ok(frames) => {
                if sender.send((samples, frames * 2)).is_err() {
                    return Ok(());
                }
            }
            Err(error) => {
                pcm.try_recover(error, true)?;
                pcm.start()?;
            }
        }
    }
}
