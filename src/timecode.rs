//! SMPTE timecode: reading, counting in frames, and drop-frame (29.97 and 59.94 images/s, written with a `;`), which
//! skips the first numbers of each minute except every tenth one, to stay on the clock.

/// Timecode written in a media.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timecode {
    pub h: u32,
    pub m: u32,
    pub s: u32,
    pub f: u32,
    pub drop: bool,
}

impl Timecode {
    /// "01:00:10:05", or "01:00:10;05" (drop-frame).
    pub fn parse(s: &str) -> Option<Timecode> {
        let v: Vec<u32> = s.split([':', ';', '.']).filter_map(|x| x.trim().parse().ok()).collect();
        let [h, m, sec, f] = v[..] else { return None };
        Some(Timecode { h, m, s: sec, f, drop: s.contains(';') })
    }

    /// SMPTE 12M word of an EXR (`timeCode`): numbers in BCD, bit 6 for drop-frame.
    pub fn from_smpte(v: u32) -> Timecode {
        let bcd = |sh: u32, tens: u32| ((v >> sh) & 0xF) + ((v >> (sh + 4)) & tens) * 10;
        Timecode { h: bcd(24, 0x3), m: bcd(16, 0x7), s: bcd(8, 0x7), f: bcd(0, 0x3), drop: v & (1 << 6) != 0 }
    }

    /// Number of the frame since 00:00:00:00, at `base` numbers per second.
    pub fn frames(&self, base: i64) -> i64 {
        let minutes = self.h as i64 * 60 + self.m as i64;
        let n = (minutes * 60 + self.s as i64) * base + self.f as i64;
        n - skipped(base, self.drop) * (minutes - minutes / 10)
    }
}

impl std::fmt::Display for Timecode {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let sep = if self.drop { ';' } else { ':' };
        write!(out, "{:02}:{:02}:{:02}{sep}{:02}", self.h, self.m, self.s, self.f)
    }
}

/// Numbers skipped at the start of a minute. Drop-frame only exists over 30 and its multiples.
fn skipped(base: i64, drop: bool) -> i64 {
    if drop && base > 0 && base % 30 == 0 {
        base / 15
    } else {
        0
    }
}

/// Timecode of frame `n` since 00:00:00:00 (back to 0 after 24 h), at `base` numbers per second.
pub fn at(n: i64, base: i64, drop: bool) -> Timecode {
    let base = base.max(1);
    let skip = skipped(base, drop);
    let (minute, ten) = (base * 60 - skip, base * 600 - 9 * skip);
    let n = n.rem_euclid(ten * 144);
    let (tens, rest) = (n / ten, n % ten);
    // the first minute of the ten keeps all its numbers
    let n = n + skip * (9 * tens + if rest >= base * 60 { (rest - skip) / minute } else { 0 });
    let [h, m, s, f] = [n / (3600 * base), (n / (60 * base)) % 60, (n / base) % 60, n % base].map(|v| v as u32);
    Timecode { h, m, s, f, drop: skip > 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(tc: &str, by: i64, base: i64) -> String {
        let t = Timecode::parse(tc).unwrap();
        at(t.frames(base) + by, base, t.drop).to_string()
    }

    #[test]
    fn drop_frame_skips_numbers() {
        assert_eq!(step("01:00:59;29", 1, 30), "01:01:00;02");
        assert_eq!(step("01:01:00;02", -1, 30), "01:00:59;29");
        assert_eq!(step("01:09:59;29", 1, 30), "01:10:00;00", "every tenth minute keeps them");
        assert_eq!(step("00:00:59;59", 1, 60), "00:01:00;04");
        assert_eq!(step("23:59:59;29", 1, 30), "00:00:00;00");
        // one hour of the clock at 29.97: 107,892 images
        assert_eq!(step("00:00:00;00", 107_892, 30), "01:00:00;00");
    }

    #[test]
    fn other_timecodes_count_every_frame() {
        assert_eq!(step("01:00:59:29", 1, 30), "01:01:00:00");
        assert_eq!(step("00:00:00:00", -1, 25), "23:59:59:24");
        // a drop-frame mark makes no sense at 24 or 25 images/s
        assert_eq!(step("10:00:59;23", 1, 24), "10:01:00:00");
    }

    #[test]
    fn every_frame_of_a_day_reads_back() {
        for (base, drop) in [(30, true), (60, true), (25, false)] {
            let day = at(-1, base, drop).frames(base) + 1;
            for n in (0..day).step_by(7) {
                assert_eq!(at(n, base, drop).frames(base), n);
            }
        }
    }

    #[test]
    fn read_from_files() {
        let t = Timecode { h: 1, m: 0, s: 10, f: 5, drop: true };
        assert_eq!(Timecode::parse("01:00:10;05"), Some(t));
        assert_eq!(Timecode::parse("01:00:10:05"), Some(Timecode { drop: false, ..t }));
        assert_eq!(Timecode::parse(""), None);
        assert_eq!(Timecode::from_smpte(0x0100_1045), t);
        assert_eq!(Timecode::from_smpte(0x0100_1005), Timecode { drop: false, ..t });
    }
}
