use crate::BASE_URL;
use aidoku::{
	Manga, MangaStatus,
	alloc::{String, Vec},
	imports::html::Element,
	prelude::*,
};

/// Normalizes a full MangaGoku URL or path into a `/manga/<slug>` key.
pub fn normalize_manga_key(input: &str) -> Option<String> {
	let path = strip_domain(input)
		.unwrap_or(input)
		.split(['?', '#'])
		.next()?;
	let slug = path.strip_prefix("/manga/")?.trim_matches('/');
	if slug.is_empty() || slug.contains('/') {
		return None;
	}
	Some(format!("/manga/{slug}"))
}

pub fn strip_domain(url: &str) -> Option<&str> {
	for prefix in [
		"https://www.mangagoku.com",
		"https://mangagoku.com",
		"http://www.mangagoku.com",
		"http://mangagoku.com",
	] {
		if let Some(rest) = url.strip_prefix(prefix) {
			return Some(if rest.is_empty() { "/" } else { rest });
		}
	}
	None
}

pub fn extract_manga_card(container: &Element, link: &Element) -> Option<Manga> {
	let href = link.attr("href")?;
	let key = normalize_manga_key(&href)?;
	let title = link
		.attr("title")
		.or_else(|| link.text())
		.map(|t| t.trim().into())
		.filter(|t: &String| !t.is_empty())?;
	let cover = container
		.select_first("img")
		.and_then(|img| img.attr("abs:src"));
	let url = Some(format!("{BASE_URL}{key}"));

	Some(Manga {
		key,
		cover,
		title,
		url,
		..Default::default()
	})
}

pub fn parse_status(raw: &str) -> MangaStatus {
	match raw.trim().to_ascii_lowercase().as_str() {
		"ongoing" => MangaStatus::Ongoing,
		"completed" => MangaStatus::Completed,
		"hiatus" | "on hiatus" => MangaStatus::Hiatus,
		"cancelled" | "canceled" | "dropped" => MangaStatus::Cancelled,
		_ => MangaStatus::Unknown,
	}
}

pub fn split_comma_list(raw: &str) -> Option<Vec<String>> {
	let items: Vec<String> = raw
		.split(',')
		.map(str::trim)
		.filter(|s| !s.is_empty())
		.map(Into::into)
		.collect();
	(!items.is_empty()).then_some(items)
}

pub fn normalize_genre_slug(raw: &str) -> String {
	raw.trim().to_ascii_lowercase().replace([' ', '_'], "-")
}
