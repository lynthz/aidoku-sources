use crate::{
	api::{BASE_URL, IMG_URL},
	models::{ComicSeries, Series},
};
use aidoku::{
	alloc::{String, Vec, format},
	helpers::uri::encode_uri_component,
	imports::{html::Html, std::current_date},
};

/// Series IDs on the reworked site are lowercase alphanumeric strings starting with `w`
/// (currently 9 characters, e.g. `wwzq61b2n`).
pub fn is_manga_id(id: &str) -> bool {
	id.len() >= 5
		&& id.starts_with('w')
		&& id
			.bytes()
			.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// Maps an original language code to its site format (`ja`, `ko`, `zh`, `en`).
pub fn origin_of_lang(lang: Option<&str>) -> &'static str {
	match lang {
		Some(lang) if lang.starts_with("ja") => "ja",
		Some(lang) if lang.starts_with("ko") => "ko",
		Some(lang) if lang.starts_with("zh") => "zh",
		_ => "en",
	}
}

/// Maps a series card to a rating bucket for client-side filtering on endpoints that do not
/// filter by rating server-side.
///
/// The reworked API sets `adult: true` for both erotica and pornographic titles; `Hentai` and
/// `Smut` tags distinguish pornographic titles from erotica ones like Berserk/Vagabond.
pub fn rating_id(series: &Series) -> &'static str {
	let tags = series.tag_names.as_deref().unwrap_or_default();
	if series.adult == Some(true) {
		if tags.iter().any(|tag| tag == "Hentai" || tag == "Smut") {
			"pornographic"
		} else {
			"erotica"
		}
	} else if series.suggestive == Some(true) {
		"suggestive"
	} else {
		"safe"
	}
}

pub fn allows(
	series: &Series,
	ratings: &[String],
	origins: Option<&[String]>,
	hidden_tags: &[String],
) -> bool {
	let rating = rating_id(series);
	if !ratings.iter().any(|value| value == rating) {
		return false;
	}
	if let Some(origins) = origins {
		let origin = origin_of_lang(series.original_language.as_deref());
		if !origins.iter().any(|value| value == origin) {
			return false;
		}
	}
	if !hidden_tags.is_empty()
		&& let Some(tags) = series.tag_names.as_deref()
		&& tags
			.iter()
			.any(|tag| hidden_tags.iter().any(|h| h.eq_ignore_ascii_case(tag)))
	{
		return false;
	}
	true
}

pub fn cover_url(id: &str, cover: Option<&str>, large: bool) -> Option<String> {
	let cover = cover.filter(|cover| !cover.is_empty())?;
	if cover.starts_with("http") {
		return Some(cover.into());
	}
	let size = if large { 512 } else { 256 };
	Some(format!("{IMG_URL}/api/cover/{id}/{cover}?s={size}"))
}

pub fn manga_url(id: &str) -> String {
	format!("{BASE_URL}/manga/{id}")
}

pub fn chapter_url(id: &str) -> String {
	format!("{BASE_URL}/read/{}", encode_uri_component(id))
}

pub fn page_url(chapter_id: &str, index: i32) -> String {
	format!(
		"{IMG_URL}/api/page/{}/data/{index}",
		encode_uri_component(chapter_id)
	)
}

pub fn clean_text(text: &str) -> String {
	let text = text.trim();
	if !text.contains('&') {
		return text.into();
	}
	Html::unescape(text).unwrap_or_else(|| text.into())
}

/// Extracts `(manga_id, Option<chapter_id>)` from `/manga/{id}`, `/t/{id}`, or `/read/{chapter_id}`.
pub fn keys_from_url(url: &str) -> Option<(String, Option<String>)> {
	if let Some(rest) = url
		.split("/manga/")
		.nth(1)
		.or_else(|| url.split("/t/").nth(1))
	{
		let id = rest.split(['/', '?', '#']).next()?;
		if is_manga_id(id) {
			return Some((id.into(), None));
		}
	}
	if let Some(rest) = url.split("/read/").nth(1) {
		let raw = rest.split(['/', '?', '#']).next()?;
		let chapter_id = raw.replace("%7E", "~").replace("%7e", "~");
		let manga_id = chapter_id.split('~').next()?;
		if is_manga_id(manga_id) {
			return Some((manga_id.into(), Some(chapter_id)));
		}
	}
	None
}

/// Converts an author string into the lowercase `[a-z0-9-]` slug accepted by `/api/browse?by=`.
pub fn slugify_author(input: &str) -> String {
	let mut out = String::new();
	let mut prev_dash = true;
	for ch in input.trim().chars() {
		if ch.is_ascii_alphanumeric() {
			out.push(ch.to_ascii_lowercase());
			prev_dash = false;
		} else if !prev_dash {
			out.push('-');
			prev_dash = true;
		}
	}
	while out.ends_with('-') {
		out.pop();
	}
	if out.len() > 80 {
		out.truncate(80);
		while out.ends_with('-') {
			out.pop();
		}
	}
	out
}

/// Days since Unix epoch (1970-01-01) from a proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
	let y = year - if month <= 2 { 1 } else { 0 };
	let era = y.div_euclid(400);
	let yoe = y.rem_euclid(400);
	let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
	let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
	era * 146097 + doe - 719468
}

/// Parses an ISO-8601 UTC date or timestamp (`YYYY-MM-DD` or `YYYY-MM-DDTHH:MM:SS[.sss]Z`).
pub fn parse_iso_timestamp(value: &str) -> Option<i64> {
	let value = value.trim();
	let (date_part, time_part) = match value.split_once('T') {
		Some((d, t)) => (d, Some(t)),
		None => (value, None),
	};
	let mut date_parts = date_part.split('-');
	let year: i64 = date_parts.next()?.parse().ok()?;
	let month: i64 = date_parts.next()?.parse().ok()?;
	let day: i64 = date_parts.next()?.parse().ok()?;
	if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
		return None;
	}
	let mut seconds = days_from_civil(year, month, day) * 86400;
	if let Some(time) = time_part {
		let time = time.trim_end_matches('Z');
		let time = time.split('.').next().unwrap_or(time);
		let mut time_parts = time.split(':');
		let hour: i64 = time_parts.next()?.parse().ok()?;
		let minute: i64 = time_parts.next()?.parse().ok()?;
		let second: i64 = time_parts.next()?.parse().ok()?;
		seconds += hour * 3600 + minute * 60 + second;
	}
	Some(seconds)
}

/// Returns the current UTC year from Aidoku's clock, falling back to 2026 if unavailable.
pub fn current_year() -> i32 {
	let now = current_date();
	if now <= 0 {
		return 2026;
	}
	let z = now.div_euclid(86400) + 719468;
	let era = z.div_euclid(146097);
	let doe = z.rem_euclid(146097);
	let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
	let y = yoe + era * 400;
	let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
	let mp = (5 * doy + 2) / 153;
	let m = mp + if mp < 10 { 3 } else { -9 };
	(y + if m <= 2 { 1 } else { 0 }) as i32
}

fn extract_json_delimited<'a>(
	haystack: &'a str,
	needle: &str,
	open: u8,
	close: u8,
) -> Option<&'a str> {
	let pos = haystack.find(needle)?;
	let rest = &haystack[pos..];
	let start = rest.bytes().position(|b| b == open)?;
	let bytes = rest.as_bytes();
	let mut depth = 0usize;
	let mut in_string = false;
	let mut escaped = false;
	for (idx, &b) in bytes.iter().enumerate().skip(start) {
		if in_string {
			if escaped {
				escaped = false;
			} else if b == b'\\' {
				escaped = true;
			} else if b == b'"' {
				in_string = false;
			}
			continue;
		}
		if b == b'"' {
			in_string = true;
		} else if b == open {
			depth += 1;
		} else if b == close {
			depth -= 1;
			if depth == 0 {
				return Some(&rest[start..=idx]);
			}
		}
	}
	None
}

/// Extracts a balanced JSON object `{...}` starting at the first `{` at or after `needle`.
pub fn extract_json_object<'a>(haystack: &'a str, needle: &str) -> Option<&'a str> {
	extract_json_delimited(haystack, needle, b'{', b'}')
}

/// Extracts a balanced JSON array `[...]` starting at the first `[` at or after `needle`.
pub fn extract_json_array<'a>(haystack: &'a str, needle: &str) -> Option<&'a str> {
	extract_json_delimited(haystack, needle, b'[', b']')
}

/// Extracts the `ComicSeries` JSON-LD object from a Next.js RSC payload, whether emitted
/// inline as an escaped JSON string or as a separate `T<len>,` text chunk.
pub fn extract_rsc_comic_series(rsc: &str) -> Option<ComicSeries> {
	if let Some(json) = extract_json_object(
		rsc,
		"{\"@context\":\"https://schema.org\",\"@type\":\"ComicSeries\"",
	) && let Ok(parsed) = serde_json::from_str::<ComicSeries>(json)
	{
		return Some(parsed);
	}
	let marker = "\"{\\\"@context\\\":\\\"https://schema.org\\\",\\\"@type\\\":\\\"ComicSeries\\\"";
	let start = rsc.find(marker)?;
	let bytes = rsc.as_bytes();
	let mut escaped = false;
	let mut end = None;
	for (idx, &b) in bytes.iter().enumerate().skip(start + 1) {
		if escaped {
			escaped = false;
		} else if b == b'\\' {
			escaped = true;
		} else if b == b'"' {
			end = Some(idx);
			break;
		}
	}
	let end = end?;
	let unescaped: String = serde_json::from_str(&rsc[start..=end]).ok()?;
	serde_json::from_str::<ComicSeries>(&unescaped).ok()
}

pub fn dedup_strings(values: Vec<String>) -> Vec<String> {
	let mut out = Vec::with_capacity(values.len());
	for value in values {
		let cleaned = clean_text(&value);
		if !cleaned.is_empty() && !out.iter().any(|existing: &String| existing == &cleaned) {
			out.push(cleaned);
		}
	}
	out
}
