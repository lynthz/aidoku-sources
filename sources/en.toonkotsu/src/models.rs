use crate::helpers::{
	chapter_url, clean_text, cover_url, dedup_strings, manga_url, origin_of_lang,
	parse_iso_timestamp,
};
use aidoku::{
	Chapter, ContentRating, Manga, MangaStatus, Viewer,
	alloc::{
		String, Vec,
		collections::{BTreeMap, BTreeSet},
		format,
	},
};
use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Series {
	pub id: String,
	pub title: String,
	pub cover: Option<String>,
	pub status: Option<String>,
	pub authors: Option<Vec<String>>,
	pub artists: Option<Vec<String>>,
	pub original_language: Option<String>,
	pub tag_names: Option<Vec<String>>,
	pub genres: Option<Vec<String>>,
	pub adult: Option<bool>,
	pub suggestive: Option<bool>,
}

impl Series {
	fn content_rating(&self) -> ContentRating {
		if self.adult == Some(true) {
			ContentRating::NSFW
		} else if self.suggestive == Some(true) {
			ContentRating::Suggestive
		} else {
			ContentRating::Safe
		}
	}

	fn into_manga_with(self, description: Option<String>, large_cover: bool) -> Option<Manga> {
		if self.id.is_empty() {
			return None;
		}
		let content_rating = self.content_rating();
		let status = match self.status.as_deref() {
			Some("ongoing") => MangaStatus::Ongoing,
			Some("completed") => MangaStatus::Completed,
			Some("hiatus") => MangaStatus::Hiatus,
			Some("cancelled") => MangaStatus::Cancelled,
			_ => MangaStatus::Unknown,
		};
		let viewer = match origin_of_lang(self.original_language.as_deref()) {
			"ko" | "zh" => Viewer::Webtoon,
			"ja" => Viewer::RightToLeft,
			"en" => Viewer::LeftToRight,
			_ => Viewer::Unknown,
		};
		let authors = dedup_strings(self.authors.unwrap_or_default());
		let artists = dedup_strings(self.artists.unwrap_or_default());
		let raw_tags = self.tag_names.or(self.genres).unwrap_or_default();
		let tags = dedup_strings(raw_tags);
		let url = manga_url(&self.id);
		let cover = cover_url(&self.id, self.cover.as_deref(), large_cover);
		let key = self.id;
		Some(Manga {
			key,
			title: clean_text(&self.title),
			cover,
			authors: (!authors.is_empty()).then_some(authors),
			artists: (!artists.is_empty()).then_some(artists),
			description: description
				.as_deref()
				.map(clean_text)
				.filter(|text| !text.is_empty()),
			url: Some(url),
			tags: (!tags.is_empty()).then_some(tags),
			status,
			content_rating,
			viewer,
			..Default::default()
		})
	}

	pub fn into_manga(self) -> Option<Manga> {
		self.into_manga_with(None, false)
	}

	pub fn into_full_manga(self, description: Option<String>) -> Option<Manga> {
		self.into_manga_with(description, true)
	}
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ComicSeries {
	pub description: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct SeriesList {
	pub items: Option<Vec<Series>>,
	pub page: i32,
	pub pages: Option<i32>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum NumberOrText {
	Number(f64),
	Text(String),
}

impl NumberOrText {
	fn as_f32(&self) -> Option<f32> {
		match self {
			Self::Number(value) => Some(*value as f32),
			Self::Text(text) => text.trim().parse().ok(),
		}
	}

	fn as_slot_key(&self) -> String {
		match self {
			Self::Number(value) => format!("{value}"),
			Self::Text(text) => text.trim().into(),
		}
	}
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ChapterItem {
	pub id: String,
	pub volume: Option<NumberOrText>,
	pub number: Option<NumberOrText>,
	pub title: Option<String>,
	pub pages: Option<i32>,
	pub date: Option<String>,
	pub groups: Option<Vec<String>>,
	pub external: Option<String>,
}

impl ChapterItem {
	pub fn is_readable(&self) -> bool {
		!self.id.is_empty()
			&& self
				.external
				.as_deref()
				.is_none_or(|url| url.trim().is_empty())
			&& self.pages.unwrap_or_default() > 0
	}

	pub fn slot_key(&self, numbers_reset: bool) -> String {
		let num = self
			.number
			.as_ref()
			.map(NumberOrText::as_slot_key)
			.filter(|s| !s.is_empty());
		if numbers_reset {
			let vol = self
				.volume
				.as_ref()
				.map(NumberOrText::as_slot_key)
				.unwrap_or_default();
			format!("{vol}|{}", num.unwrap_or_default())
		} else {
			num.unwrap_or_else(|| {
				format!(
					"one:{}",
					self.title.as_deref().unwrap_or(self.id.as_str()).trim()
				)
			})
		}
	}

	pub fn into_chapter(self) -> Chapter {
		let url = chapter_url(&self.id);
		let scanlators = dedup_strings(self.groups.unwrap_or_default());
		let title = self
			.title
			.as_deref()
			.map(clean_text)
			.filter(|t| !t.is_empty());
		let chapter_number = self.number.as_ref().and_then(NumberOrText::as_f32);
		let volume_number = self.volume.as_ref().and_then(NumberOrText::as_f32);
		let date_uploaded = self.date.as_deref().and_then(parse_iso_timestamp);
		Chapter {
			key: self.id,
			title,
			chapter_number,
			volume_number,
			date_uploaded,
			scanlators: (!scanlators.is_empty()).then_some(scanlators),
			url: Some(url),
			..Default::default()
		}
	}
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ChaptersResponse {
	pub chapters: Option<Vec<ChapterItem>>,
	pub numbers_reset: bool,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct LatestUpdate {
	pub manga: Series,
	pub chapters: Option<Vec<ChapterItem>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct LatestResponse {
	pub updates: Option<Vec<LatestUpdate>>,
	pub items: Option<Vec<LatestUpdate>>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct BrowseTag {
	pub name: String,
	pub group: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ReaderChapterInfo {
	pub pages: Option<i32>,
	pub external: Option<String>,
}

/// Builds the chapter list ordered newest first. When `deduplicate` is true, keeps only the
/// first readable upload per chapter slot (matching the site's grid view).
pub fn chapter_list(
	entries: Vec<ChapterItem>,
	numbers_reset: bool,
	deduplicate: bool,
) -> Vec<Chapter> {
	let mut seen_ids = BTreeSet::new();
	let mut seen_slots = BTreeMap::new();
	let mut chapters = Vec::new();
	for item in entries {
		if !item.is_readable() || !seen_ids.insert(item.id.clone()) {
			continue;
		}
		if deduplicate {
			let slot = item.slot_key(numbers_reset);
			if seen_slots.contains_key(&slot) {
				continue;
			}
			seen_slots.insert(slot, ());
		}
		chapters.push(item.into_chapter());
	}
	// The API returns chapters in ascending reading order; Aidoku expects newest first.
	chapters.reverse();
	chapters
}
