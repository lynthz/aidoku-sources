use aidoku::{
	Chapter,
	alloc::{String, Vec},
	imports::std::parse_date,
	prelude::*,
};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct ApiResponse {
	pub data: ChaptersData,
}

#[derive(Deserialize)]
pub struct ChaptersData {
	pub chapters: Vec<ChapterData>,
}

#[derive(Deserialize)]
pub struct ChapterData {
	pub chapter_name: String,
	pub chapter_slug: String,
	pub chapter_num: f32,
	pub updated_at: String,
}

impl ChapterData {
	pub fn into_chapter(self, base_url: &str, manga_key: &str) -> Chapter {
		let prefix = format!("Chapter {}", self.chapter_num);
		let title = self
			.chapter_name
			.strip_prefix(&prefix)
			.map(|s| s.trim_start_matches([':', '-', ' ']).trim())
			.or(Some(self.chapter_name.trim()))
			.filter(|s| !s.is_empty())
			.map(Into::into);
		let key = format!("{manga_key}/{}", self.chapter_slug);
		let url = Some(format!("{base_url}{key}"));

		Chapter {
			key,
			title,
			chapter_number: Some(self.chapter_num),
			date_uploaded: parse_date(&self.updated_at, "yyyy-MM-dd HH:mm:ss"),
			url,
			..Default::default()
		}
	}
}
