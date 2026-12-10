use crate::{
	helpers::{allows, slugify_author},
	models::{ChaptersResponse, LatestResponse, Series, SeriesList},
	settings,
};
use aidoku::{
	Manga, MangaPageResult, Result,
	alloc::{String, Vec, format, string::ToString},
	helpers::uri::{QueryParameters, encode_uri_component},
	imports::net::{Request, Response},
	prelude::*,
};
use serde::de::DeserializeOwned;

pub const BASE_URL: &str = "https://toonkotsu.com";
pub const IMG_URL: &str = "https://img.toonkotsu.com";
pub const PAGE_SIZE: i32 = 36;

/// Browse sorts in `filters.json` order.
pub const SORTS: &[&str] = &[
	"relevance",
	"follows",
	"updated",
	"added",
	"rating",
	"year",
	"title",
];

#[derive(Default)]
pub struct BrowseParams {
	pub page: i32,
	pub query: String,
	pub sort: String,
	pub reverse: bool,
	pub included_genres: Vec<String>,
	pub excluded_genres: Vec<String>,
	pub genre_mode: String,
	pub demographics: Vec<String>,
	pub statuses: Vec<String>,
	pub origins: Option<Vec<String>>,
	pub author: String,
	pub year_min: String,
	pub year_max: String,
	pub chapters_min: String,
	pub chapters_max: String,
	pub score: String,
	pub added_days: String,
	pub ratings: Vec<String>,
	pub has_chapters: bool,
}

impl BrowseParams {
	pub fn new(sort: &str, page: i32) -> Self {
		Self {
			page: page.saturating_sub(1),
			sort: sort.into(),
			excluded_genres: settings::hidden_tags(),
			origins: settings::origins(),
			ratings: settings::content_ratings(),
			..Default::default()
		}
	}

	/// Returns true when the configured filters ask for an empty set (e.g. no ratings or no
	/// formats selected), since the site ignores empty/unknown parameter values.
	pub fn is_empty_selection(&self) -> bool {
		self.ratings.is_empty()
			|| self
				.origins
				.as_ref()
				.is_some_and(|origins| origins.is_empty())
	}

	fn query(&self) -> QueryParameters {
		let mut query = QueryParameters::new();
		let mut set = |name: &str, value: &str| {
			if !value.is_empty() {
				query.push(name, Some(value));
			}
		};
		set("limit", &PAGE_SIZE.to_string());
		set("page", &self.page.to_string());
		set("sort", &self.sort);
		if self.reverse {
			set("dir", "asc");
		}
		set("q", &self.query);
		set("tags", &self.included_genres.join(","));
		set("without", &self.excluded_genres.join(","));
		if self.genre_mode == "any" {
			set("mode", "any");
		}
		set("demographic", &self.demographics.join(","));
		set("status", &self.statuses.join(","));
		if let Some(origins) = &self.origins {
			set("origin", &origins.join(","));
		}
		let author_slug = slugify_author(&self.author);
		set("by", &author_slug);
		set("from", &self.year_min);
		set("to", &self.year_max);
		let min_ch = if self.chapters_min.is_empty() && self.has_chapters {
			"1"
		} else {
			&self.chapters_min
		};
		if !min_ch.is_empty() || !self.chapters_max.is_empty() {
			set("ch", &format!("{min_ch}-{}", self.chapters_max));
		}
		set("score", &self.score);
		set("added", &self.added_days);
		set("rating", &self.ratings.join(","));
		query
	}
}

fn site_headers(request: Request) -> Request {
	request
		.header("Accept", "application/json")
		.header("Origin", BASE_URL)
		.header("Referer", &format!("{BASE_URL}/"))
}

pub fn json_request(url: String) -> Result<Request> {
	Ok(site_headers(Request::get(url)?))
}

pub fn rsc_request(path: &str) -> Result<Request> {
	Ok(Request::get(format!("{BASE_URL}{path}"))?
		.header("RSC", "1")
		.header("Referer", &format!("{BASE_URL}/")))
}

pub fn browse_request(params: &BrowseParams) -> Result<Request> {
	json_request(format!("{BASE_URL}/api/browse?{}", params.query()))
}

pub fn popular_request(period: &str) -> Result<Request> {
	json_request(format!("{BASE_URL}/api/home/popular?period={period}"))
}

pub fn most_viewed_request(days: i32) -> Result<Request> {
	json_request(format!("{BASE_URL}/api/most-viewed?days={days}"))
}

pub fn latest_request(page: i32) -> Result<Request> {
	let page = page.saturating_sub(1);
	json_request(format!("{BASE_URL}/api/latest?page={page}"))
}

pub fn chapters_request(key: &str) -> Result<Request> {
	json_request(format!(
		"{BASE_URL}/api/chapters/{}",
		encode_uri_component(key)
	))
}

pub fn titles_request(key: &str) -> Result<Request> {
	json_request(format!(
		"{BASE_URL}/api/titles?ids={}",
		encode_uri_component(key)
	))
}

pub fn parse<T: DeserializeOwned>(response: Response) -> Result<T> {
	let status = response.status_code();
	if !(200..300).contains(&status) {
		bail!("Toonkotsu returned status {status}");
	}
	response.get_json_owned::<T>()
}

pub fn parse_text(response: Response) -> Result<String> {
	let status = response.status_code();
	if !(200..300).contains(&status) {
		bail!("Toonkotsu returned status {status}");
	}
	response.get_string()
}

/// Converts a `/api/browse`, `/api/home/popular`, or `/api/most-viewed` response into a page.
/// When `server_filtered` is true, `/api/browse` already applied `rating`, `origin`, and `without`.
pub fn series_page(
	response: Response,
	ratings: &[String],
	origins: Option<&[String]>,
	hidden_tags: &[String],
	server_filtered: bool,
	into_manga: fn(Series) -> Option<Manga>,
) -> Result<MangaPageResult> {
	let list: SeriesList = parse(response)?;
	let has_next_page = list.pages.is_some_and(|pages| list.page + 1 < pages);
	let entries = list
		.items
		.unwrap_or_default()
		.into_iter()
		.filter(|series| server_filtered || allows(series, ratings, origins, hidden_tags))
		.filter_map(into_manga)
		.collect();
	Ok(MangaPageResult {
		entries,
		has_next_page,
	})
}

pub fn latest_page(
	response: Response,
	ratings: &[String],
	origins: Option<&[String]>,
	hidden_tags: &[String],
) -> Result<MangaPageResult> {
	let data: LatestResponse = parse(response)?;
	let updates = data.updates.or(data.items).unwrap_or_default();
	let has_next_page = !updates.is_empty();
	let entries = updates
		.into_iter()
		.filter(|item| allows(&item.manga, ratings, origins, hidden_tags))
		.filter_map(|item| item.manga.into_manga())
		.collect();
	Ok(MangaPageResult {
		entries,
		has_next_page,
	})
}

pub fn parse_chapters(response: Response) -> Result<ChaptersResponse> {
	parse(response)
}
