#[derive(Clone, Debug)]
pub struct LyricLine {
    pub time: Option<f64>,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedLyrics {
    pub lines: Vec<LyricLine>,
    pub synced: bool,
}

impl ParsedLyrics {
    pub fn parse(raw: &str) -> Self {
        let mut lines = Vec::new();
        let mut synced = false;

        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if is_metadata_tag(trimmed) {
                continue;
            }

            let (timestamps, text) = extract_timestamps(trimmed);
            if !timestamps.is_empty() {
                synced = true;
                let text = if text.is_empty() {
                    "♪".to_string()
                } else {
                    text.to_string()
                };
                for t in timestamps {
                    lines.push(LyricLine {
                        time: Some(t),
                        text: text.clone(),
                    });
                }
            } else {
                lines.push(LyricLine {
                    time: None,
                    text: trimmed.to_string(),
                });
            }
        }

        if synced {
            lines.sort_by(|a, b| {
                a.time
                    .unwrap_or(f64::INFINITY)
                    .partial_cmp(&b.time.unwrap_or(f64::INFINITY))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }

        Self { lines, synced }
    }

    pub fn active_index(&self, current_time: f64) -> Option<usize> {
        if !self.synced || self.lines.is_empty() {
            return None;
        }
        let target = current_time + 0.08;
        let mut active = None;
        for (idx, line) in self.lines.iter().enumerate() {
            if let Some(t) = line.time {
                if t <= target {
                    active = Some(idx);
                } else {
                    break;
                }
            }
        }
        active
    }
}

fn is_metadata_tag(line: &str) -> bool {
    if !line.starts_with('[') {
        return false;
    }
    let Some(end) = line.find(']') else {
        return false;
    };
    let inner = &line[1..end];
    if let Some((tag, _)) = inner.split_once(':') {
        !tag.is_empty() && tag.bytes().all(|b| b.is_ascii_alphabetic())
    } else {
        false
    }
}

fn extract_timestamps(mut line: &str) -> (Vec<f64>, &str) {
    let mut times = Vec::new();
    while line.starts_with('[') {
        let Some(end) = line.find(']') else {
            break;
        };
        let inner = &line[1..end];
        if let Some(sec) = parse_timestamp(inner) {
            times.push(sec);
            line = &line[end + 1..];
        } else {
            break;
        }
    }
    (times, line.trim())
}

fn parse_timestamp(s: &str) -> Option<f64> {
    let (min_str, rest) = s.split_once(':')?;
    if min_str.is_empty() || min_str.len() > 2 || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mins: f64 = min_str.parse().ok()?;
    let (sec_str, frac_opt) = if let Some((a, b)) = rest.split_once('.') {
        (a, Some(b))
    } else if let Some((a, b)) = rest.split_once(':') {
        (a, Some(b))
    } else {
        (rest, None)
    };
    if sec_str.len() != 2 || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let secs: f64 = sec_str.parse().ok()?;
    let frac = if let Some(f) = frac_opt {
        if f.is_empty() || f.len() > 3 || !f.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let val: f64 = f.parse().ok()?;
        val / 10f64.powi(f.len() as i32)
    } else {
        0.0
    };
    Some(mins * 60.0 + secs + frac)
}
