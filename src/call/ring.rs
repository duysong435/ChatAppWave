//! The sound of a call that rings, here or there. It is made here: a file of
//! two notes and a pause.

use std::{f32::consts::TAU, fs, path::PathBuf};

use nsh_core::{audio::PlayerSettings, prelude::*};

const RATE: u32 = 16_000;

/// Rings until dropped.
pub(super) struct Ring(AudioPlayer);

impl Ring {
    /// `there`: quietly, what the one who calls hears.
    pub(super) fn start(there: bool) -> Option<Self> {
        let path = file()?;
        let mut settings = PlayerSettings::default();
        settings.looped = true;
        settings.volume = if there { 0.25 } else { 1.0 };
        let player = audio_player(&path.to_string_lossy(), settings);
        player.play();
        Some(Self(player))
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        self.0.close();
    }
}

fn file() -> Option<PathBuf> {
    let folder = data_dir()?;
    let path = folder.join("ring.wav");
    if !path.exists() {
        fs::create_dir_all(&folder).ok()?;
        fs::write(&path, wav(&notes())).ok()?;
    }
    Some(path)
}

/// Three seconds: 0.4 s each of two notes, twice, then silence.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn notes() -> Vec<i16> {
    let note = RATE * 2 / 5;
    (0..RATE * 3)
        .map(|i| {
            let (which, at) = (i / note, i % note);
            let pitch = match which {
                0 | 2 => 660.0,
                1 | 3 => 880.0,
                _ => return 0,
            };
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
        let file = wav(&notes());
        assert_eq!(file.len(), 44 + RATE as usize * 6);
        assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize, file.len() - 8);
        assert!(notes().iter().any(|s| *s > 8_000));
    }
}
