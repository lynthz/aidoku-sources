use crate::{BASE_URL, net::Url};
use aidoku::{
	Manga, MangaPageResult, MangaStatus, Page, Result, Viewer,
	alloc::{String, Vec, string::ToString as _, vec},
	error,
	imports::html::{Document, ElementList},
	prelude::*,
	serde::Deserialize,
};
use regex::Regex;
use spin::Lazy;

// Compile the regex once instead of per chapter to keep the details call
// fast on interpreted runtimes (see Aidoku-Community/sources#829).
static CHAPTER_RE: Lazy<Regex> = Lazy::new(|| {
	#[expect(clippy::unwrap_used)]
	Regex::new(r"(?:第\s*)(\d+(?:\.\d+)?)|(\d+(?:\.\d+)?)\s*(?:话|話|章|回|卷|册|冊)").unwrap()
});

fn extract_chapter_number(title: &str) -> Option<f32> {
	if let Some(captures) = CHAPTER_RE.captures(title) {
		let num_match = captures.get(1).or_else(|| captures.get(2));
		if let Some(num_match) = num_match
			&& let Ok(num) = num_match.as_str().parse::<f32>()
		{
			return Some(num);
		}
	}
	None
}

#[derive(Deserialize)]
struct ChapterItem {
	id: u32,
	title: String,
}

type ChaptersJson = Vec<ChapterItem>;

pub trait MangaPage {
	fn update_details(&self, manga: &mut Manga) -> Result<()>;
	fn manga_page_result(&self, allows_empty: bool) -> Result<MangaPageResult>;
}

fn ensure_not_antibot(doc: &Document) -> Result<()> {
	let title = doc
		.select_first("title")
		.and_then(|t| t.text())
		.unwrap_or_default();
	if title.contains("Just a moment")
		|| title.contains("Attention Required")
		|| doc
			.select_first(
				"#cf-wrapper, #cf-error-details, .cf-turnstile, script[src*='/cdn-cgi/challenge-platform/']",
			)
			.is_some()
	{
		bail!("Blocked by anti-bot protection, please try again later");
	}
	Ok(())
}

impl MangaPage for Document {
	fn update_details(&self, manga: &mut Manga) -> Result<()> {
		ensure_not_antibot(self)?;

		let raw_title = self
			.select_first("title")
			.and_then(|title| title.text())
			.unwrap_or_default();
		let title = raw_title
			.replace(" - MYCOMIC - 我的漫畫", "")
			.trim()
			.to_string();
		let has_detail_markers = self
			.select_first(
				"body[x-data*='cdnUrl'], div[data-flux-badge], img.object-cover, meta[name='og:image'], div[x-data*='chapters']",
			)
			.is_some();
		if title.is_empty() || !has_detail_markers {
			bail!("Failed to parse manga details: missing expected page content");
		}
		manga.title = title;

		let cdn_base = self
			.select_first("body[x-data]")
			.and_then(|body| body.attr("x-data"))
			.and_then(|data| {
				data.find("cdnUrl: '").and_then(|start| {
					data[start + 9..]
						.find("'")
						.map(|end| format!("https://{}", &data[start + 9..start + 9 + end]))
				})
			})
			.unwrap_or_else(|| "https://biccam.com".to_string());

		manga.cover = self
			.select_first("meta[name='og:image']")
			.and_then(|meta| meta.attr("content"))
			.or_else(|| {
				self.select_first("img.object-cover")
					.and_then(|img| img.attr("src"))
			})
			.map(|cover| {
				if cover.starts_with("http") {
					cover
				} else if cover.starts_with("//") {
					format!("https:{}", cover)
				} else if cover.starts_with("/") {
					format!("{}{}", cdn_base, cover)
				} else {
					cover
				}
			});

		manga.authors = Some(vec![
			self.select_first("meta[name='author']")
				.and_then(|meta| meta.attr("content"))
				.unwrap_or_default(),
		]);

		manga.description = self
			.select_first("div[x-show='show']")
			.and_then(|div| div.text())
			.or_else(|| {
				self.select_first("meta[name='description']")
					.and_then(|meta| meta.attr("content"))
			});

		manga.status = match self
			.select_first("div[data-flux-badge]")
			.and_then(|badge| badge.text())
			.unwrap_or_default()
			.trim()
		{
			"連載中" => MangaStatus::Ongoing,
			"已完結" => MangaStatus::Completed,
			_ => MangaStatus::Unknown,
		};

		manga.url = Some(Url::manga(&manga.key).to_string());

		let country = self
			.select_first("a[href*='country']")
			.and_then(|a| a.text());

		let tags = self
			.select("a[href*='tag']")
			.map(|elements| elements.filter_map(|a| a.text()).collect::<Vec<String>>())
			.unwrap_or_default();

		manga.viewer = if let Some(ref c) = country {
			if c.contains("内地") || c.contains("韩国") || c.contains("韓國") {
				Viewer::Webtoon
			} else if c.contains("日本") {
				Viewer::RightToLeft
			} else {
				Viewer::LeftToRight
			}
		} else {
			Viewer::LeftToRight
		};

		let mut all_tags = Vec::new();
		if let Some(c) = country {
			all_tags.push(c);
		}
		all_tags.extend(tags);
		manga.tags = Some(all_tags);

		Ok(())
	}

	fn manga_page_result(&self, allows_empty: bool) -> Result<MangaPageResult> {
		ensure_not_antibot(self)?;

		let mut entries: Vec<Manga> = Vec::new();

		if let Some(items) = self.select(".group") {
			for item in items {
				let href = item
					.select_first("a")
					.and_then(|a| a.attr("href"))
					.unwrap_or_default();
				let id = href.split('/').rfind(|s| !s.is_empty()).unwrap_or_default();

				let img = item.select_first("a>img");
				let cover = img
					.as_ref()
					.and_then(|img| img.attr("data-src").or_else(|| img.attr("src")))
					.unwrap_or_default();
				let title = img
					.as_ref()
					.and_then(|img| img.attr("alt"))
					.unwrap_or_default();

				if !id.is_empty() && !title.is_empty() {
					entries.push(Manga {
						key: id.to_string(),
						cover: (!cover.is_empty()).then_some(cover),
						title,
						..Default::default()
					});
				}
			}
		}

		if entries.is_empty() {
			let is_mycomic_page = self
				.select_first("title")
				.and_then(|t| t.text())
				.is_some_and(|t| t.contains("MYCOMIC") || t.contains("我的漫畫"))
				&& self.select_first("a[href*='/comics']").is_some();
			if !allows_empty || !is_mycomic_page {
				bail!("No manga entries found: missing results container `.group`");
			}
		}

		let has_next_page = self.select_first("a[rel='next']").is_some();

		Ok(MangaPageResult {
			entries,
			has_next_page,
		})
	}
}

pub trait ChapterPage {
	fn chapters(&self, manga_id: &str) -> Result<Vec<aidoku::Chapter>>;
}

impl ChapterPage for Document {
	fn chapters(&self, _manga_id: &str) -> Result<Vec<aidoku::Chapter>> {
		ensure_not_antibot(self)?;

		let mut chapters: Vec<aidoku::Chapter> = Vec::new();
		let mut parsed_any = false;

		for element in self.try_select("div[x-data*='chapters']")? {
			let scanlator = element
				.select_first("div[data-flux-subheading] div")
				.and_then(|div| div.text())
				.unwrap_or_default()
				.trim()
				.to_string();

			let data = element.attr("x-data").unwrap_or_default();
			let text = if let Some(start) = data.find("chapters:") {
				if let Some(end) = data[start..].find("],") {
					data[start + 9..start + end + 1].trim()
				} else {
					continue;
				}
			} else {
				continue;
			};

			// Parse JSON array of chapter objects
			let Ok(chapters_data) = serde_json::from_str::<ChaptersJson>(text) else {
				continue;
			};
			parsed_any = true;
			let len = chapters_data.len();

			for (index, chapter_item) in chapters_data.into_iter().enumerate() {
				let chapter_id = chapter_item.id.to_string();
				let title = chapter_item.title;

				let chapter_num = (len - index) as f32;
				let chapter_or_volume = extract_chapter_number(&title).unwrap_or(chapter_num);
				let (ch, vo) = if scanlator == "单行本" || scanlator == "單行本" {
					(-1.0, chapter_or_volume)
				} else {
					(chapter_or_volume, -1.0)
				};

				let chapter_url = format!("{}/chapters/{}", BASE_URL, chapter_id);
				chapters.push(aidoku::Chapter {
					key: chapter_id,
					title: Some(title),
					volume_number: (vo >= 0.0).then_some(vo),
					chapter_number: (ch >= 0.0).then_some(ch),
					url: Some(chapter_url),
					scanlators: (!scanlator.is_empty()).then(|| vec![scanlator.clone()]),
					..Default::default()
				});
			}
		}

		if !parsed_any {
			bail!("Failed to parse chapters: missing chapter data");
		}

		Ok(chapters)
	}
}

pub trait PageList {
	fn pages(&self) -> Result<Vec<Page>>;
}

impl PageList for Document {
	fn pages(&self) -> Result<Vec<Page>> {
		ensure_not_antibot(self)?;

		let mut pages: Vec<Page> = Vec::new();
		for item in self.try_select("img.page")? {
			if let Some(url) = item.attr("data-src").or_else(|| item.attr("src"))
				&& !url.is_empty()
			{
				pages.push(Page {
					content: aidoku::PageContent::Url(url, None),
					..Default::default()
				});
			}
		}

		if pages.is_empty() {
			bail!("No pages found");
		}

		Ok(pages)
	}
}

trait TrySelect {
	fn try_select<S: AsRef<str>>(&self, css_query: S) -> Result<ElementList>;
}

impl TrySelect for Document {
	fn try_select<S: AsRef<str>>(&self, css_query: S) -> Result<ElementList> {
		self.select(&css_query)
			.filter(|list| !list.is_empty())
			.ok_or_else(|| error!("No element found for selector: `{}`", css_query.as_ref()))
	}
}
