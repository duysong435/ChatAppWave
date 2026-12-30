//! The sounds of a call that nobody answered yet. They are made here: files
//! of a few notes and a pause. On Android a call that comes has the sound the
//! user chose.

use std::{f32::consts::TAU, fs, path::PathBuf};

use nsh_core::{audio::PlayerSettings, prelude::*};

use crate::sounds::Playing;

const RATE: u32 = 16_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sound {
    /// Somebody calls the user.
    Here,
    /// The user calls, and it rings there.
    There,
    /// The user calls, and no device there has the call: it is off, or the
    /// app is closed.
    Unreached,
}

impl Sound {
    /// What the one who calls hears.
    pub(super) fn calling(rings: bool) -> Self {
        if rings { Self::There } else { Self::Unreached }
    }

    /// The file, and what it plays: the pitch of each 0.4 s of three seconds,
    /// 0 for silence.
    fn tune(self) -> (&'static str, [f32; 7]) {
        match self {
            Self::Here | Self::There => ("ring.wav", [660.0, 880.0, 660.0, 880.0, 0.0, 0.0, 0.0]),
            Self::Unreached => ("unreached.wav", [425.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
        }
    }
}

/// Rings until dropped.
pub(super) enum Ring {
    Made(AudioPlayer),
    /// Held for its end.
    Chosen { _sound: Playing },
}

impl Ring {
    pub(super) fn start(sound: Sound, conversation: Option<&str>) -> Option<Self> {
        if sound == Sound::Here && cfg!(target_os = "android") {
            return Some(Self::Chosen { _sound: Playing::ring(conversation) });
        }
        let path = file(sound)?;
        let mut settings = PlayerSettings::default();
        settings.looped = true;
        settings.volume = if sound == Sound::Here { 1.0 } else { 0.25 };
        let player = audio_player(&path.to_string_lossy(), settings);
        player.play();
        Some(Self::Made(player))
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        if let Self::Made(player) = self {
            player.close();
        }
    }
}

fn file(sound: Sound) -> Option<PathBuf> {
    let folder = data_dir()?;
    let (name, pitches) = sound.tune();
    let path = folder.join(name);
    if !path.exists() {
        fs::create_dir_all(&folder).ok()?;
        fs::write(&path, wav(&notes(&pitches))).ok()?;
    }
    Some(path)
}

/// Three seconds: 0.4 s of each pitch, then silence.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn notes(pitches: &[f32]) -> Vec<i16> {
    let note = RATE * 2 / 5;
    (0..RATE * 3)
        .map(|i| {
            let (which, at) = (i / note, i % note);
            let pitch = pitches.get(which as usize).copied().unwrap_or(0.0);
            // Fades, so that the notes do not click.
            let edge = at.min(note - at) as f32 / (note as f32 * 0.15);
            let wave = (TAU * pitch * at as f32 / RATE as f32).sin();
            (wave * edge.min(1.0) * 9_000.0) as i16
        })
        .collect()
}

/// 16-bit mono PCM as a WAV file.
#[allow(clippy::cast_possible_truncation)]
fn wav(samples: &[i16]) -> Vec<u8> {
    let bytes = samples.len() as u32 * 2;
    let mut file = Vec::with_capacity(44 + bytes as usize);
    file.extend(b"RIFF");
    file.extend((36 + bytes).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(RATE.to_le_bytes());
    file.extend((RATE * 2).to_le_bytes());
    file.extend(2_u16.to_le_bytes());
    file.extend(16_u16.to_le_bytes());
    file.extend(b"data");
    file.extend(bytes.to_le_bytes());
    samples.iter().for_each(|sample| file.extend(sample.to_le_bytes()));
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_says_its_own_size() {
        let file = wav(&notes(&Sound::Here.tune().1));
        assert_eq!(file.len(), 44 + RATE as usize * 6);
        assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize, file.len() - 8);
    }

    #[test]
    fn the_one_who_calls_hears_whether_it_rings_there() {
        let heard = |rings| Sound::calling(rings).tune();
        assert_ne!(heard(true), heard(false));
        for rings in [true, false] {
            let samples = notes(&heard(rings).1);
            assert!(samples.iter().any(|s| *s > 8_000));
            assert!(samples[RATE as usize * 2..].iter().all(|s| *s == 0));
        }
    }
}
