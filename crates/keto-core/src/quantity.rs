use chrono::Duration;
use thiserror::Error;

/// Error returned when parsing a Kubernetes CPU or memory quantity string.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum QuantityError {
    #[error("empty quantity string")]
    Empty,
    #[error("negative quantity is not allowed: {0}")]
    Negative(String),
    #[error("invalid quantity '{0}'")]
    Invalid(String),
    #[error("quantity overflows u64: {0}")]
    Overflow(String),
}

/// Error returned when parsing a human-readable duration string.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum DurationError {
    #[error("empty duration string")]
    Empty,
    #[error("invalid duration '{0}'")]
    Invalid(String),
    #[error("duration must be positive: '{0}'")]
    NonPositive(String),
}

/// Parses a Kubernetes CPU quantity (e.g., `"500m"`, `"4"`, `"1.5"`) into millicores.
pub fn parse_cpu_millicores(input: &str) -> Result<u64, QuantityError> {
    let s = input.trim();
    if s.is_empty() {
        return Err(QuantityError::Empty);
    }
    if s.starts_with('-') {
        return Err(QuantityError::Negative(s.to_string()));
    }

    if let Some(milli_str) = s.strip_suffix('m') {
        if milli_str.is_empty() || milli_str.contains('.') {
            return Err(QuantityError::Invalid(s.to_string()));
        }
        return milli_str
            .parse::<u64>()
            .map_err(|_| QuantityError::Invalid(s.to_string()));
    }

    let value: f64 = s
        .parse()
        .map_err(|_| QuantityError::Invalid(s.to_string()))?;
    if !value.is_finite() || value < 0.0 {
        return Err(QuantityError::Invalid(s.to_string()));
    }

    let millis = (value * 1000.0).round();
    if millis > u64::MAX as f64 {
        return Err(QuantityError::Overflow(s.to_string()));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // finite, >= 0, <= u64::MAX
    Ok(millis as u64)
}

/// Parses a Kubernetes memory or storage quantity (e.g., `"512Mi"`, `"20Gi"`, `"1G"`) into bytes.
pub fn parse_bytes(input: &str) -> Result<u64, QuantityError> {
    let s = input.trim();
    if s.is_empty() {
        return Err(QuantityError::Empty);
    }
    if s.starts_with('-') {
        return Err(QuantityError::Negative(s.to_string()));
    }

    let (num_part, suffix) = split_quantity_number_and_suffix(s);
    if num_part.is_empty() {
        return Err(QuantityError::Invalid(s.to_string()));
    }

    let multiplier: u64 = match suffix {
        "" => 1,
        "Ki" => 1024,
        "Mi" => 1024_u64.pow(2),
        "Gi" => 1024_u64.pow(3),
        "Ti" => 1024_u64.pow(4),
        "Pi" => 1024_u64.pow(5),
        "Ei" => 1024_u64.pow(6),
        "k" | "K" => 1000,
        "M" => 1000_u64.pow(2),
        "G" => 1000_u64.pow(3),
        "T" => 1000_u64.pow(4),
        "P" => 1000_u64.pow(5),
        "E" => 1000_u64.pow(6),
        _ => return Err(QuantityError::Invalid(s.to_string())),
    };

    if !num_part.contains('.') && !num_part.contains(['e', 'E']) {
        let base = num_part
            .parse::<u64>()
            .map_err(|_| QuantityError::Invalid(s.to_string()))?;
        return base
            .checked_mul(multiplier)
            .ok_or_else(|| QuantityError::Overflow(s.to_string()));
    }

    let base: f64 = num_part
        .parse()
        .map_err(|_| QuantityError::Invalid(s.to_string()))?;
    if !base.is_finite() || base < 0.0 {
        return Err(QuantityError::Invalid(s.to_string()));
    }
    let bytes = (base * (multiplier as f64)).round();
    if bytes > u64::MAX as f64 {
        return Err(QuantityError::Overflow(s.to_string()));
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // finite, >= 0, <= u64::MAX
    Ok(bytes as u64)
}

fn split_quantity_number_and_suffix(s: &str) -> (&str, &str) {
    let bytes = s.as_bytes();
    let mut idx = 0;
    let mut saw_digit = false;
    let mut saw_dot = false;

    while idx < bytes.len() {
        let b = bytes[idx];
        if b.is_ascii_digit() {
            saw_digit = true;
            idx += 1;
        } else if b == b'.' && !saw_dot {
            saw_dot = true;
            idx += 1;
        } else if (b == b'e' || b == b'E') && saw_digit {
            let next_is_exp = bytes.get(idx + 1).is_some_and(|n| {
                n.is_ascii_digit()
                    || ((*n == b'+' || *n == b'-')
                        && bytes.get(idx + 2).is_some_and(u8::is_ascii_digit))
            });
            if !next_is_exp {
                break;
            }
            idx += 1;
            if matches!(bytes.get(idx), Some(b'+' | b'-')) {
                idx += 1;
            }
            while idx < bytes.len() && bytes[idx].is_ascii_digit() {
                idx += 1;
            }
            break;
        } else {
            break;
        }
    }

    s.split_at(idx)
}

/// Parses a duration string (e.g., `"30m"`, `"12h"`, `"1h30m"`, `"90s"`, `"2d"`).
pub fn parse_duration(input: &str) -> Result<Duration, DurationError> {
    let s = input.trim();
    if s.is_empty() {
        return Err(DurationError::Empty);
    }

    let mut total_secs: i64 = 0;
    let mut rest = s;

    while !rest.is_empty() {
        let digits_end = rest
            .find(|c: char| !c.is_ascii_digit())
            .ok_or_else(|| DurationError::Invalid(s.to_string()))?;
        if digits_end == 0 {
            return Err(DurationError::Invalid(s.to_string()));
        }

        let num_str = &rest[..digits_end];
        let value: i64 = num_str
            .parse()
            .map_err(|_| DurationError::Invalid(s.to_string()))?;
        let after_digits = &rest[digits_end..];

        let unit_end = after_digits
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(after_digits.len());
        let unit = &after_digits[..unit_end];

        let factor: i64 = match unit {
            "s" => 1,
            "m" => 60,
            "h" => 3600,
            "d" => 86400,
            _ => return Err(DurationError::Invalid(s.to_string())),
        };

        let segment = value
            .checked_mul(factor)
            .ok_or_else(|| DurationError::Invalid(s.to_string()))?;
        total_secs = total_secs
            .checked_add(segment)
            .ok_or_else(|| DurationError::Invalid(s.to_string()))?;
        rest = &after_digits[unit_end..];
    }

    if total_secs <= 0 {
        return Err(DurationError::NonPositive(s.to_string()));
    }

    Ok(Duration::seconds(total_secs))
}

/// Sanitizes an arbitrary string into a valid Kubernetes DNS-1123 label (`<= 63` chars).
#[must_use]
pub fn sanitize_k8s_name(input: &str) -> String {
    let mut out = String::with_capacity(input.len().min(63));
    let mut last_dash = false;

    for ch in input.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            if out.len() >= 63 {
                break;
            }
            out.push(lower);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            if out.len() >= 63 {
                break;
            }
            out.push('-');
            last_dash = true;
        }
    }

    while out.ends_with('-') {
        out.pop();
    }

    if out.is_empty() {
        return "default".to_string();
    }
    out
}

/// Checks whether `input` is strictly a valid RFC 1123 DNS label (`^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$`).
#[must_use]
pub fn is_valid_dns_label(input: &str) -> bool {
    if input.is_empty() || input.len() > 63 {
        return false;
    }
    let bytes = input.as_bytes();
    let is_alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !is_alnum(bytes[0]) || !is_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    bytes.iter().all(|&b| is_alnum(b) || b == b'-')
}
