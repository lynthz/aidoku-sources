#![no_std]
use aidoku::{
	Chapter, ContentRating, DeepLinkHandler, DeepLinkResult, FilterItem, FilterValue, Home,
	HomeComponent, HomeComponentValue, HomeLayout, ImageRequestProvider, Link, Listing,
	ListingProvider, Manga, MangaPageResult, Page, PageContent, PageContext, Result, Source,
	Viewer,
	alloc::{String, Vec, string::ToString, vec},
	helpers::uri::QueryParameters,
	imports::{error::AidokuError, html::Document, net::Request, std::send_partial_result},
	prelude::*,
};

mod helpers;
mod models;

use models::ApiResponse;

pub const BASE_URL: &str = "https://www.mangagoku.com";
const REFERER: &str = "https://www.mangagoku.com/";

struct MangaGoku;

impl MangaGoku {
	fn get_html(url: &str) -> Result<Document> {
		let html = Request::get(url)?.header("Referer", REFERER).html()?;
		if html
			.select_first("title")
			.and_then(|el| el.text())
			.as_deref()
			== Some("Just a moment...")
		{
			return Err(AidokuError::message("Blocked by Cloudflare protection"));
		}
		Ok(html)
	}

	fn parse_grid_page(html: &Document) -> MangaPageResult {
		let entries = html
			.select("main div.group")
			.map(|els| {
				els.filter_map(|el| {
					let link = el.select_first("h3 a")?;
					helpers::extract_manga_card(&el, &link)
				})
				.collect()
			})
			.unwrap_or_default();

		let has_next_page = html
			.select_first("nav[aria-label='Pagination'] a[aria-label='Next page']")
			.is_some();

		MangaPageResult {
			entries,
			has_next_page,
		}
	}

	fn parse_home_section(
		html: &Document,
		section_id: &str,
		fallback_title: &str,
		listing: Option<Listing>,
	) -> Option<HomeComponent> {
		let section = html.select_first(format!("section[data-home-section='{section_id}']"))?;
		let title = section
			.select_first("h2")
			.and_then(|h2| h2.text())
			.unwrap_or_else(|| fallback_title.into());

		let entries: Vec<Link> = section
			.select("div.group")
			.map(|els| {
				els.filter_map(|el| {
					let link = el.select_first("h3 a")?;
					helpers::extract_manga_card(&el, &link).map(Into::into)
				})
				.collect()
			})
			.unwrap_or_default();

		if entries.is_empty() {
			return None;
		}

		Some(HomeComponent {
			title: Some(title),
			subtitle: None,
			value: HomeComponentValue::Scroller { entries, listing },
		})
	}
}

impl Source for MangaGoku {
	fn new() -> Self {
		Self
	}

	fn get_search_manga_list(
		&self,
		query: Option<String>,
		page: i32,
		filters: Vec<FilterValue>,
	) -> Result<MangaPageResult> {
		let mut qs = QueryParameters::new();

		if let Some(q) = query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
			qs.push("q", Some(q));
		}

		for filter in filters {
			match filter {
				FilterValue::Text { id, value } => {
					let trimmed = value.trim();
					if !trimmed.is_empty() {
						qs.push(&id, Some(trimmed));
					}
				}
				FilterValue::Sort { index, .. } => {
					let sort = match index {
						0 => "latest",
						1 => "newest",
						2 => "relevance",
						3 => "views",
						4 => "follows",
						5 => "rating",
						6 => "chapters",
						7 => "az",
						_ => "latest",
					};
					qs.push("sort", Some(sort));
				}
				FilterValue::Select { id, value } => {
					if !value.is_empty() {
						qs.push(&id, Some(&value));
					}
				}
				FilterValue::MultiSelect {
					id,
					included,
					excluded,
				} if id == "genres" => {
					if !included.is_empty() {
						let slugs: Vec<String> = included
							.iter()
							.map(|g| helpers::normalize_genre_slug(g))
							.collect();
						qs.push("genres", Some(&slugs.join(",")));
					}
					if !excluded.is_empty() {
						let slugs: Vec<String> = excluded
							.iter()
							.map(|g| helpers::normalize_genre_slug(g))
							.collect();
						qs.push("exclude", Some(&slugs.join(",")));
					}
				}
				_ => {}
			}
		}

		if page > 1 {
			qs.push("page", Some(&page.to_string()));
		}

		let query_string = qs.to_string();
		let url = if query_string.is_empty() {
			format!("{BASE_URL}/search")
		} else {
			format!("{BASE_URL}/search?{query_string}")
		};

		let html = Self::get_html(&url)?;
		Ok(Self::parse_grid_page(&html))
	}

	fn get_manga_update(
		&self,
		mut manga: Manga,
		needs_details: bool,
		needs_chapters: bool,
	) -> Result<Manga> {
		if !manga.key.starts_with('/') {
			manga.key = format!("/{}", manga.key);
		}
		let url = format!("{BASE_URL}{}", manga.key);

		if needs_details {
			let html = Self::get_html(&url)?;

			manga.title = html
				.select_first("h1")
				.and_then(|h1| h1.text())
				.map(|t| t.trim().into())
				.filter(|t: &String| !t.is_empty())
				.ok_or_else(|| AidokuError::message("Missing manga details"))?;

			manga.cover = html
				.select_first("main img[alt]")
				.and_then(|img| img.attr("abs:src"))
				.or_else(|| {
					html.select_first("meta[property='og:image']")
						.and_then(|meta| meta.attr("content"))
				});

			manga.description = html
				.select_first("div.prose-summary")
				.and_then(|div| div.text())
				.map(|text| text.trim().into())
				.filter(|text: &String| !text.is_empty());

			manga.url = Some(url);

			manga.tags = html.select("main a[href^='/genre/']").map(|els| {
				els.filter_map(|el| el.text().map(|t| t.trim().into()))
					.filter(|t: &String| !t.is_empty())
					.collect::<Vec<String>>()
			});

			if let Some(rows) = html.select("aside > div > div") {
				for row in rows {
					let mut cols = row.children();
					let Some(label) = cols.next().and_then(|el| el.text()) else {
						continue;
					};
					let Some(val) = cols.next().and_then(|el| el.text()) else {
						continue;
					};
					match label.trim().to_ascii_lowercase().as_str() {
						"author" | "authors" => manga.authors = helpers::split_comma_list(&val),
						"artist" | "artists" => manga.artists = helpers::split_comma_list(&val),
						"status" => manga.status = helpers::parse_status(&val),
						_ => {}
					}
				}
			}

			let tags = manga.tags.as_deref().unwrap_or(&[]);
			manga.content_rating = if tags.iter().any(|e| {
				matches!(
					e.as_str(),
					"Adult"
						| "Mature" | "Smut"
						| "Yaoi" | "Hentai"
						| "Erotica" | "Pornographic"
						| "Netorare" | "Sm_bdsm"
				)
			}) {
				ContentRating::NSFW
			} else if tags.iter().any(|e| e == "Ecchi") {
				ContentRating::Suggestive
			} else {
				ContentRating::Safe
			};

			manga.viewer = if tags
				.iter()
				.any(|e| matches!(e.as_str(), "Manhwa" | "Manhua" | "Webtoons" | "Long Strip"))
			{
				Viewer::Webtoon
			} else {
				Viewer::RightToLeft
			};

			if needs_chapters {
				send_partial_result(&manga);
			}
		}

		if needs_chapters {
			let slug = manga
				.key
				.strip_prefix("/manga/")
				.unwrap_or(&manga.key)
				.trim_matches('/');
			let api_url = format!("{BASE_URL}/api/manga/{slug}/chapters?limit=-1");
			let response = Request::get(api_url)?
				.header("Referer", REFERER)
				.json_owned::<ApiResponse>()?;

			manga.chapters = Some(
				response
					.data
					.chapters
					.into_iter()
					.map(|ch| ch.into_chapter(BASE_URL, &manga.key))
					.collect(),
			);
		}

		Ok(manga)
	}

	fn get_page_list(&self, _manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		let path = if chapter.key.starts_with('/') {
			chapter.key
		} else {
			format!("/{}", chapter.key)
		};
		let url = format!("{BASE_URL}{path}");
		let html = Self::get_html(&url)?;

		Ok(html
			.select("div[data-page] img")
			.map(|els| {
				els.filter_map(|el| {
					let src = el.attr("abs:src").or_else(|| el.attr("src"))?;
					Some(Page {
						content: PageContent::url(src),
						..Default::default()
					})
				})
				.collect()
			})
			.unwrap_or_default())
	}
}

impl ListingProvider for MangaGoku {
	fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
		let path = match listing.id.as_str() {
			"latest" => "/manga-list/latest-manga",
			"hot" => "/manga-list/hot-manga",
			"new" => "/manga-list/new-manga",
			"completed" => "/manga-list/completed-manga",
			_ => return Err(AidokuError::message("Invalid listing")),
		};
		let url = if page > 1 {
			format!("{BASE_URL}{path}?page={page}")
		} else {
			format!("{BASE_URL}{path}")
		};

		let html = Self::get_html(&url)?;
		Ok(Self::parse_grid_page(&html))
	}
}

impl Home for MangaGoku {
	fn get_home(&self) -> Result<HomeLayout> {
		let html = Self::get_html(BASE_URL)?;
		let mut components = Vec::new();

		if let Some(popular) = Self::parse_home_section(
			&html,
			"popular",
			"Popular Manga",
			Some(Listing {
				id: "hot".into(),
				name: "Hot Manga".into(),
				..Default::default()
			}),
		) {
			components.push(popular);
		}

		if let Some(most_viewed) = html.select_first("section[data-home-section='most-viewed']") {
			let title = most_viewed
				.select_first("h2")
				.and_then(|h2| h2.text())
				.unwrap_or_else(|| "Most Viewed".into());
			let entries: Vec<Link> = most_viewed
				.select("a.group[href^='/manga/']")
				.map(|els| {
					els.filter_map(|el| helpers::extract_manga_card(&el, &el).map(Into::into))
						.collect()
				})
				.unwrap_or_default();
			if !entries.is_empty() {
				components.push(HomeComponent {
					title: Some(title),
					subtitle: None,
					value: HomeComponentValue::Scroller {
						entries,
						listing: None,
					},
				});
			}
		}

		if let Some(latest) = Self::parse_home_section(
			&html,
			"latest",
			"Latest Updates",
			Some(Listing {
				id: "latest".into(),
				name: "Latest Manga".into(),
				..Default::default()
			}),
		) {
			components.push(latest);
		}

		if let Some(recent) = Self::parse_home_section(
			&html,
			"recently-added",
			"Recently Added",
			Some(Listing {
				id: "new".into(),
				name: "New Manga".into(),
				..Default::default()
			}),
		) {
			components.push(recent);
		}

		if let Some(top_rated) = Self::parse_home_section(&html, "top-rated", "Top Rated", None) {
			components.push(top_rated);
		}

		let genres = html
			.select("#genres-menu a[href^='/genre/']")
			.map(|els| {
				els.filter_map(|el| {
					let href = el.attr("href")?;
					let slug = href.strip_prefix("/genre/")?.trim_matches('/');
					if slug.is_empty() || slug == "all" {
						return None;
					}
					let title = el.text()?.trim().into();
					Some(FilterItem {
						title,
						values: Some(vec![FilterValue::MultiSelect {
							id: "genres".into(),
							included: vec![slug.into()],
							excluded: Vec::new(),
						}]),
					})
				})
				.collect::<Vec<_>>()
			})
			.unwrap_or_default();

		if !genres.is_empty() {
			components.push(HomeComponent {
				title: Some("Genres".into()),
				subtitle: None,
				value: HomeComponentValue::Filters(genres),
			});
		}

		Ok(HomeLayout { components })
	}
}

impl ImageRequestProvider for MangaGoku {
	fn get_image_request(&self, url: String, _context: Option<PageContext>) -> Result<Request> {
		Ok(Request::get(url)?.header("Referer", REFERER))
	}
}

impl DeepLinkHandler for MangaGoku {
	fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
		let Some(path) = helpers::strip_domain(&url) else {
			return Ok(None);
		};
		let Some(path) = path.split(['?', '#']).next() else {
			return Ok(None);
		};
		let Some(rest) = path.strip_prefix("/manga/") else {
			return Ok(None);
		};
		let rest = rest.trim_matches('/');
		if rest.is_empty() {
			return Ok(None);
		}

		if let Some((manga_slug, _chapter_slug)) = rest.split_once('/') {
			Ok(Some(DeepLinkResult::Chapter {
				manga_key: format!("/manga/{manga_slug}"),
				key: format!("/manga/{rest}"),
			}))
		} else {
			Ok(Some(DeepLinkResult::Manga {
				key: format!("/manga/{rest}"),
			}))
		}
	}
}

register_source!(
	MangaGoku,
	ListingProvider,
	Home,
	ImageRequestProvider,
	DeepLinkHandler
);

#[cfg(test)]
mod test;
