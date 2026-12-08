//! Shared by the replay tests: reads a recording (format: tools/fish_duel_dx/replay.ev3s.in).
#![allow(dead_code)]

/// What the pages of the full replay say (format: tools/fish_duel_dx/replay.ev3s.in).
pub struct Recording {
    pub format: u32,
    pub program: u32,
    pub seed: u32,
    pub ticks: usize,
    pub check: u32,
    /// per channel: 0 = steps (a reel, a reading), 1 = switch
    pub kinds: Vec<u32>,
    /// per channel: numbers in its stream
    pub lens: Vec<usize>,
    /// numbers used (header + streams)
    pub words: usize,
    /// per tick: one number per channel
    pub moves: Vec<f32>,
}

/// Bits of a list of 10-bit numbers, first bit first.
pub struct Bits<'a> {
    words: &'a [u32],
    pos: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> u32 {
        let b = self.words.get(self.pos / 10).map(|w| w >> (9 - self.pos % 10) & 1).unwrap_or(0);
        self.pos += 1;
        b
    }
    fn bits(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |v, _| v * 2 + self.bit())
    }
    /// Exp-Golomb code of order k
    fn eg(&mut self, k: u32) -> u32 {
        let mut zeros = 0;
        while self.bit() == 0 {
            zeros += 1;
            assert!(zeros < 32, "broken code");
        }
        let q = (1 << zeros) + self.bits(zeros);
        ((q - 1) << k) + self.bits(k)
    }
}

pub fn decode_replay(words: &[u32]) -> Recording {
    let mut h = Bits { words, pos: 0 };
    let (format, program, seed, ticks, check) = (h.bits(4), h.bits(16), h.bits(16), h.bits(12) as usize, h.bits(10));
    let channels = h.bits(4) as usize;
    let (mut kinds, mut lens) = (vec![], vec![]);
    for _ in 0..channels {
        kinds.push(h.bits(2));
        lens.push(h.bits(10) as usize);
    }
    let mut start = h.pos.div_ceil(10);
    let mut cols: Vec<Vec<i32>> = vec![];
    for (c, len) in lens.iter().enumerate() {
        let mut b = Bits { words: &words[start..start + len], pos: 0 };
        start += len;
        let mut out: Vec<i32> = vec![];
        if kinds[c] == 0 {
            // steps
            let (mut prev, mut a, mut n) = (0i32, 4u32, 1u32);
            while out.len() < ticks {
                if prev == 0 {
                    let rest = b.eg(2) as usize;
                    out.resize((out.len() + rest).min(ticks), 0);
                    if out.len() == ticks {
                        break;
                    }
                    let e = b.eg(0) as i32;
                    prev = if e % 2 == 0 { e / 2 + 1 } else { -(e + 1) / 2 };
                } else {
                    let mut k = 0;
                    while (n << k) < a {
                        k += 1;
                    }
                    let mut q = 0;
                    while q < 12 && b.bit() == 1 {
                        q += 1;
                    }
                    let e = if q < 12 { (q << k) + b.bits(k) } else { b.bits(8) };
                    prev += if e % 2 == 1 { (e as i32 + 1) / 2 } else { -(e as i32 / 2) };
                    a += e;
                    n += 1;
                    if n >= 16 {
                        a /= 2;
                        n = 8;
                    }
                }
                out.push(prev);
            }
        } else {
            // a switch
            let mut state = 0;
            while out.len() < ticks {
                let same = b.eg(2) as usize;
                out.resize((out.len() + same).min(ticks), state);
                if out.len() < ticks {
                    state = 1 - state;
                    out.push(state);
                }
            }
        }
        assert!(b.pos <= len * 10 && b.pos + 10 > len * 10, "stream {c}: {} of {} bits read", b.pos, len * 10);
        cols.push(out);
    }
    let moves = (0..ticks).flat_map(|i| (0..channels).map(move |c| (c, i))).map(|(c, i)| cols[c][i] as f32).collect();
    Recording { format, program, seed, ticks, check, kinds, lens, words: start, moves }
}
