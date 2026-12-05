// Copyright (C) 2026 Mathew McCulloch
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Tempo suggestions from repeated onsets in a Genesis capture.

const MAX_LAG_MS: usize = 2700;
const MIN_ONSETS: usize = 8;
const SOURCE_WEIGHTS: [f64; 3] = [2.0, 1.0, 0.5];

/// DAC voices, FM channels, and PSG channels, in that order. Compare
/// repeats within each voice so echo offsets and interleaved parts do not
/// look like additional beats.
pub(super) fn estimate(sources: [&[Vec<u64>]; 3], loop_samples: u32) -> Option<f64> {
    let mut lags = vec![0.0; MAX_LAG_MS + 1];
    for (lanes, weight) in sources.into_iter().zip(SOURCE_WEIGHTS) {
        let eligible = lanes.iter().filter(|lane| lane.len() >= MIN_ONSETS).count();
        if eligible == 0 {
            continue;
        }
        for lane in lanes.iter().filter(|lane| lane.len() >= MIN_ONSETS) {
            let mut onsets = lane.clone();
            onsets.sort_unstable();
            onsets.dedup();
            let pair_weight = weight / (eligible * onsets.len()) as f64;
            for (i, &start) in onsets.iter().enumerate() {
                for &end in &onsets[i + 1..] {
                    let delta = ((end - start) as f64 * 1000.0 / f64::from(os_vgm::SAMPLE_RATE)).round() as usize;
                    if delta > MAX_LAG_MS {
                        break;
                    }
                    if delta >= 70 {
                        lags[delta] += pair_weight;
                    }
                }
            }
        }
    }

    let kernel: Vec<_> = (-17..=17)
        .map(|offset: i32| {
            let spread = f64::from(offset) / 9.0;
            (-0.5 * spread * spread).exp()
        })
        .collect();
    let score = |bpm: f64| {
        let beat = 60_000.0 / bpm;
        [(0.5, 0.10), (1.0, 1.0), (2.0, 0.80), (3.0, 0.40), (4.0, 0.65)]
            .into_iter()
            .map(|(beats, weight)| {
                let at = (beat * beats).round() as usize;
                let smooth: f64 = lags[at - 17..=at + 17].iter().zip(&kernel).map(|(lag, kernel)| lag * kernel).sum();
                weight * smooth
            })
            .sum::<f64>()
    };
    // A pulse and its half-time interpretation can describe the same grid.
    // Use the 90–180 BPM octave as the editable suggestion.
    let candidates: Vec<_> = (900..=1800)
        .map(|i| {
            let bpm = f64::from(i) / 10.0;
            (bpm, score(bpm))
        })
        .collect();
    let (bpm, picked) = candidates.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let alternative = candidates
        .iter()
        .filter(|(other, _)| (other - bpm).abs() > bpm * 0.03)
        .map(|(_, score)| *score)
        .fold(0.0, f64::max);
    if picked < 0.12 || picked < alternative * 1.12 {
        return None;
    }

    // If the close rhythmic estimate and a whole-bar loop agree, the loop
    // duration gives the grid a more precise period over the entire song.
    let loop_minutes = f64::from(loop_samples) / (60.0 * f64::from(os_vgm::SAMPLE_RATE));
    let bars = (loop_minutes * bpm / 4.0).round();
    let refined = bars * 4.0 / loop_minutes;
    Some(if bars >= 2.0 && (refined - bpm).abs() <= 0.35 { refined } else { bpm })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tempo_needs_repeats_and_prefers_the_editable_beat_octave() {
        let rate = u64::from(os_vgm::SAMPLE_RATE);
        let beats = (0..24).map(|i| i * rate * 2 / 5 + 117).collect::<Vec<_>>();
        let offbeats = (0..24).map(|i| i * rate * 2 / 5 + rate / 5).collect::<Vec<_>>();
        assert_eq!(estimate([&[beats, offbeats], &[], &[]], (rate * 48 / 5) as u32), Some(150.0));
        assert_eq!(estimate([&[vec![1, 30, 2000]], &[], &[]], 0), None);
    }
}
