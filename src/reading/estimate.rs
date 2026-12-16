use super::LONGEST_PAGE;

/// The mean, without letting a page that was left open speak for all others.
pub(super) fn typical(times: &[f32]) -> f32 {
    let mut sorted = times.to_vec();
    sorted.sort_by(f32::total_cmp);
    let longest = sorted[sorted.len() / 2] * LONGEST_PAGE;
    times.iter().map(|t| t.min(longest)).sum::<f32>() / times.len() as f32
}

/// How long the rest of the open comic takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Estimate {
    pub seconds: f64,
    pub pages_left: usize,
    pub seconds_per_page: f64,
}

/// Whether the comic can be finished before going to sleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bedtime {
    /// Minutes left between the last page and bedtime.
    Fits { spare: u32 },
    /// Minutes the last page would be late, and the pages that can be read in time.
    TooLong { late: u32, pages: usize },
    /// Minutes since bedtime.
    Passed { since: u32 },
}

impl Estimate {
    /// `now` is in seconds and `bedtime` in minutes since midnight. `None` while bedtime is
    /// still far away.
    pub fn bedtime(&self, now: u32, bedtime: u16) -> Option<Bedtime> {
        const DAY: u32 = 24 * 3600;
        const EVENING: u32 = 6 * 3600;
        const NIGHT: u32 = 4 * 3600;
        let until = (u32::from(bedtime) * 60 + DAY - now % DAY) % DAY;
        if until > DAY - NIGHT {
            return Some(Bedtime::Passed {
                since: (DAY - until) / 60,
            });
        }
        if until > EVENING {
            return None;
        }
        let spare = f64::from(until) - self.seconds;
        Some(if spare >= 0.0 {
            Bedtime::Fits {
                spare: (spare / 60.0) as u32,
            }
        } else {
            Bedtime::TooLong {
                late: (-spare / 60.0).ceil() as u32,
                pages: (f64::from(until) / self.seconds_per_page.max(1.0)) as usize,
            }
        })
    }
}
