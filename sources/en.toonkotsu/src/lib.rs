#![no_std]
extern crate alloc;

mod api;
mod filters;
mod helpers;
mod home;
mod models;
mod reader;
mod settings;

use aidoku::{
	Chapter, DeepLinkHandler, DeepLinkResult, FilterValue, ImageRequestProvider, Listing,
	ListingProvider, Manga, MangaPageResult, Page, PageContext, Result, Source,
	alloc::{String, Vec, format, string::ToString, vec},
	imports::net::Request,
	prelude::*,
};
use api::{BASE_URL, BrowseParams, SORTS};
use helpers::{extract_json_object, extract_rsc_comic_series};
use models::{Series, SeriesList, chapter_list};

struct Toonkotsu;

fn fetch_series_detail(key: &str) -> Result<Manga> {
	let path = format!("/manga/{key}?_rsc");
	let rsc = api::parse_text(api::rsc_request(&path)?.send()?)?;
	let description = extract_rsc_comic_series(&rsc).and_then(|ld| ld.description);
	let marker = format!("\"manga\":{{\"id\":\"{key}\"");
	let series = if let Some(json) = extract_json_object(&rsc, &marker) {
		serde_json::from_str::<Series>(json)
			.map_err(|_| error!("Toonkotsu returned unreadable series data"))?
	} else {
		let list: SeriesList = api::parse(api::titles_request(key)?.send()?)?;
		list.items
			.and_then(|items| items.into_iter().next())
			.ok_or_else(|| error!("Toonkotsu did not return this series"))?
	};
	series
		.into_full_manga(description)
		.ok_or_else(|| error!("Toonkotsu did not return this series"))
}

impl Source for Toonkotsu {
	fn new() -> Self {
		Self
	}

	fn get_search_manga_list(
		&self,
		query: Option<String>,
		page: i32,
		filters: Vec<FilterValue>,
	) -> Result<MangaPageResult> {
		if let Some((key, _)) = query
			.as_deref()
			.map(str::trim)
			.and_then(helpers::keys_from_url)
		{
			return Ok(MangaPageResult {
				entries: vec![fetch_series_detail(&key)?],
				has_next_page: false,
			});
		}

		let mut params = BrowseParams {
			query: query.unwrap_or_default(),
			..BrowseParams::new("relevance", page)
		};

		for filter in filters {
			match filter {
				FilterValue::Sort {
					id,
					index,
					ascending,
				} if id == "sort" => {
					if let Some(sort) = SORTS.get(index as usize) {
						params.sort = (*sort).into();
						params.reverse = ascending;
					}
				}
				FilterValue::Select { id, value } => match id.as_str() {
					"genre_mode" => params.genre_mode = value,
					"score" => params.score = value,
					// Sent when a tag is tapped on a title page
					"genre" => params.included_genres.push(value),
					_ => {}
				},
				FilterValue::Text { id, value } if id == "author" => params.author = value,
				FilterValue::Range { id, from, to } => {
					let bound = |value: Option<f32>| {
						value
							.map(|value| (value as i32).to_string())
							.unwrap_or_default()
					};
					match id.as_str() {
						"year" => (params.year_min, params.year_max) = (bound(from), bound(to)),
						"chapters" => {
							(params.chapters_min, params.chapters_max) = (bound(from), bound(to));
						}
						_ => {}
					}
				}
				FilterValue::MultiSelect {
					id,
					included,
					excluded,
				} => match id.as_str() {
					"demographics" => params.demographics = included,
					"statuses" => params.statuses = included,
					// Overrides the content ratings / formats settings for this search.
					"ratings" => params.ratings = included,
					"origins" => params.origins = Some(included),
					// Every tag group filters the same `tags` / `without` browse parameters.
					_ if filters::GROUPS.iter().any(|(group, _)| *group == id) => {
						params.included_genres.extend(included);
						params.excluded_genres.extend(excluded);
					}
					_ => {}
				},
				FilterValue::Check { id, value } if id == "has_chapters" => {
					params.has_chapters = value == 1;
				}
				_ => {}
			}
		}

		// A hidden tag the search explicitly asks for is shown for that search.
		let included = &params.included_genres;
		params.excluded_genres.retain(|tag| !included.contains(tag));

		// Best Match ranks by the search term, so Most Read stands in when there is no query.
		if params.sort == "relevance" && params.query.is_empty() {
			params.sort = "follows".into();
		}

		if params.is_empty_selection() {
			return Ok(MangaPageResult::default());
		}

		api::series_page(
			api::browse_request(&params)?.send()?,
			&params.ratings,
			params.origins.as_deref(),
			&params.excluded_genres,
			true,
			Series::into_manga,
		)
	}

	fn get_manga_update(
		&self,
		mut manga: Manga,
		needs_details: bool,
		needs_chapters: bool,
	) -> Result<Manga> {
		if needs_details {
			manga.copy_from(fetch_series_detail(&manga.key)?);
		}
		if needs_chapters {
			let data = api::parse_chapters(api::chapters_request(&manga.key)?.send()?)?;
			manga.chapters = Some(chapter_list(
				data.chapters.unwrap_or_default(),
				data.numbers_reset,
				settings::deduplicate_chapters(),
			));
		}
		Ok(manga)
	}

	fn get_page_list(&self, _manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		reader::pages(&chapter.key)
	}
}

impl ListingProvider for Toonkotsu {
	fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
		home::listing_page(&listing.id, page)
	}
}

impl ImageRequestProvider for Toonkotsu {
	fn get_image_request(&self, url: String, _context: Option<PageContext>) -> Result<Request> {
		Ok(Request::get(url)?.header("Referer", &format!("{BASE_URL}/")))
	}
}

impl DeepLinkHandler for Toonkotsu {
	fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
		Ok(
			helpers::keys_from_url(&url).map(|(manga_key, chapter)| match chapter {
				Some(key) => DeepLinkResult::Chapter { manga_key, key },
				None => DeepLinkResult::Manga { key: manga_key },
			}),
		)
	}
}

register_source!(
	Toonkotsu,
	Home,
	ListingProvider,
	DynamicFilters,
	DynamicSettings,
	ImageRequestProvider,
	DeepLinkHandler
);
