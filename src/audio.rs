use std::sync::mpsc::{Receiver, sync_channel};
use std::thread;

use alsa::pcm::{Access, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};
use anyhow::{Context, Result};
use sdl3::audio::{AudioFormat, AudioSpec, AudioStreamOwner};

// Five milliseconds of stereo PCM at 48 kHz.
const SAMPLES: usize = 240 * 2;

pub struct Playback {
    stream: AudioStreamOwner,
    input: Receiver<([i16; SAMPLES], usize)>,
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
            params.set_period_size_near(240, ValueOr::Nearest)?;
            params.set_buffer_size_near(960)?;
            pcm.hw_params(&params)?;
        }
        let spec = AudioSpec {
            freq: Some(48000),
            channels: Some(2),
            format: Some(AudioFormat::S16LE),
        };
        let stream = sdl
            .audio()?
            .default_playback_device()
            .open_device_stream(Some(&spec))?;
        stream.resume()?;
        let (sender, input) = sync_channel(4);
        thread::spawn(move || {
            if let Err(e) = record(pcm, sender) {
                eprintln!("Audio capture stopped: {e:#}");
            }
        });
        Ok(Self { stream, input })
    }

    pub fn feed(&self, muted: bool) -> Result<()> {
        for (samples, count) in self.input.try_iter() {
            if !muted && self.stream.queued_bytes()? < (SAMPLES * 2 * 4) as i32 {
                self.stream.put_data_i16(&samples[..count])?;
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
