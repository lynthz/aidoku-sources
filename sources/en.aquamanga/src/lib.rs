#![no_std]
use aidoku::{
	Chapter, ContentRating, FilterItem, FilterValue, HomeComponent, HomeComponentValue, HomeLayout,
	Link, Listing, ListingKind, Manga, MangaPageResult, MangaStatus, MangaWithChapter, Result,
	Source, Viewer,
	alloc::{String, Vec, string::ToString, vec},
	helpers::{string::StripPrefixOrSelf, uri::QueryParameters},
	imports::{
		html::{Document, Element},
		net::Request,
		std::current_date,
	},
	prelude::*,
};
use madara::{
	Impl, LoadMoreStrategy, Madara,
	helpers::{self, ElementImageAttr},
};

const BASE_URL: &str = "https://aquamanga.io";

const BROWSE_GENRES: &[(&str, &str)] = &[
	("Action", "action"),
	("Adventure", "adventure"),
	("Comedy", "comedy"),
	("Drama", "drama"),
	("Fantasy", "fantasy"),
	("Romance", "romance"),
	("Isekai", "isekai"),
	("Supernatural", "supernatural"),
	("Horror", "horror"),
	("Mystery", "mystery"),
	("Martial Arts", "martial-arts"),
	("Regression", "regression"),
	("Reincarnation", "reincarnation"),
	("Survival", "survival"),
	("System", "system"),
];

struct AquaManga;

impl Impl for AquaManga {
	fn new() -> Self {
		Self
	}

	fn params(&self) -> madara::Params {
		madara::Params {
			base_url: BASE_URL.into(),
			use_load_more_request: LoadMoreStrategy::Never,
			use_new_chapter_endpoint: true,
			default_viewer: Viewer::Webtoon,
			details_title_selector: "h1.aqua-sp-title, h1.aqua-series-info__title".into(),
			details_cover_selector: ".aqua-sp-cover img".into(),
			details_author_selector: ".aqua-sp-fact a[href*='/manga-author/']".into(),
			details_artist_selector: ".aqua-sp-fact a[href*='/manga-artist/']".into(),
			details_description_selector: ".aqua-series-synopsis".into(),
			details_tag_selector: ".aqua-series-genres a".into(),
			details_status_selector: ".aqua-sp-status".into(),
			details_type_selector: ".aqua-sp-tag".into(),
			chapter_selector: "#aqua-ch-list a.aqua-ch-item, #aqua-ch-list-hidden a.aqua-ch-item".into(),
			..Default::default()
		}
	}

	fn get_manga_status(&self, str: &str) -> MangaStatus {
		match str.trim().to_ascii_lowercase().as_str() {
			"ongoing" | "on-going" | "serialization" => MangaStatus::Ongoing,
			"completed" | "end" => MangaStatus::Completed,
			"on hold" | "hiatus" => MangaStatus::Hiatus,
			"cancelled" | "canceled" | "dropped" => MangaStatus::Cancelled,
			_ => MangaStatus::Unknown,
		}
	}

	fn get_manga_content_rating(&self, _html: &Document, manga: &Manga) -> ContentRating {
		if let Some(ref tags) = manga.tags {
			let mut suggestive = false;
			for tag in tags {
				match tag.to_ascii_lowercase().as_str() {
					"adult" | "mature" | "pornographic" | "r-18" | "erotica"
					| "sexual violence" => {
						return ContentRating::NSFW;
					}
					"ecchi" | "suggestive" => suggestive = true,
					_ => {}
				}
			}
			if suggestive {
				return ContentRating::Suggestive;
			}
		}
		ContentRating::Safe
	}

	fn parse_chapter_element(&self, params: &madara::Params, element: Element) -> Option<Chapter> {
		let url = element.attr("abs:href")?;
		let key: String = url.strip_prefix_or_self(&params.base_url).into();
		let title_text = element
			.select_first(".aqua-ch-item__name")
			.and_then(|e| e.text())?;
		let chapter_number = element
			.attr("data-num")
			.and_then(|n| n.parse::<f32>().ok())
			.or_else(|| helpers::find_first_f32(&title_text));
		let date_uploaded = element
			.select_first(".aqua-ch-item__time")
			.and_then(|e| e.text())
			.map(|s| helpers::parse_chapter_date(params, s.trim()))
			.filter(|&ts| ts > 0);

		Some(Chapter {
			key,
			title: helpers::chapter_title(title_text, chapter_number),
			chapter_number,
			date_uploaded,
			locked: helpers::chapter_locked(params, &element),
			url: Some(url),
			..Default::default()
		})
	}

	fn get_manga_list(
		&self,
		_params: &madara::Params,
		listing: Listing,
		page: i32,
	) -> Result<MangaPageResult> {
		let query = match listing.name.as_str() {
			"Latest Updates" => Some("m_orderby=latest"),
			"Popular" => Some("m_orderby=popular"),
			"Most Views" => Some("m_orderby=views"),
			"New Series" => Some("m_orderby=new-manga"),
			"Completed" => Some("manga_status=end&m_orderby=latest"),
			_ => None,
		};
		let url = build_archive_url(page, query);
		parse_manga_list(&url)
	}

	fn get_search_manga_list(
		&self,
		_params: &madara::Params,
		query: Option<String>,
		page: i32,
		filters: Vec<FilterValue>,
	) -> Result<MangaPageResult> {
		let mut qs = QueryParameters::new();

		if let Some(q) = query
			&& !q.is_empty()
		{
			qs.push("search", Some(&q));
		}

		for filter in filters {
			match filter {
				FilterValue::Sort { id, index, .. } if id == "m_orderby" => {
					let order = match index {
						1 => Some("latest"),
						2 => Some("popular"),
						3 => Some("views"),
						4 => Some("new-manga"),
						5 => Some("alphabet"),
						_ => None,
					};
					if let Some(order) = order {
						qs.push("m_orderby", Some(order));
					}
				}
				FilterValue::Select { id, value } if id == "manga_status" => {
					let status = match value.as_str() {
						"on-going" | "Ongoing" => Some("on-going"),
						"end" | "Completed" => Some("end"),
						_ => None,
					};
					if let Some(status) = status {
						qs.push("manga_status", Some(status));
					}
				}
				FilterValue::MultiSelect { id, included, .. } if id == "genre[]" => {
					for genre in &included {
						qs.push("genre[]", Some(genre));
					}
				}
				_ => {}
			}
		}

		let qs_str = qs.to_string();
		let url = build_archive_url(page, (!qs_str.is_empty()).then_some(qs_str.as_str()));
		parse_manga_list(&url)
	}

	fn get_home(&self, params: &madara::Params) -> Result<HomeLayout> {
		let make_listing = |name: &str| Listing {
			id: String::from(name),
			name: String::from(name),
			kind: ListingKind::Default,
		};

		let html = Request::get(BASE_URL)?.html()?;
		let mut components: Vec<HomeComponent> = Vec::new();

		let hero_entries: Vec<Manga> = html
			.select("#aqua-hero-slider article.aqua-hero-slide")
			.map(|items| {
				items
					.filter_map(|item| {
						let link = item.select_first(".aqua-hero-slide__title a")?;
						let href = link.attr("href")?;
						let title = link.text()?;
						let cover = item
							.select_first(".aqua-hero-slide__cover")
							.and_then(|img| img.img_attr(false));
						let description = item
							.select_first(".aqua-hero-slide__excerpt")
							.and_then(|el| el.text());
						let tags = item
							.select(".aqua-hero-slide__genre")
							.map(|els| {
								els.filter_map(|el| el.text())
									.filter(|s| !s.is_empty())
									.collect::<Vec<_>>()
							})
							.filter(|v| !v.is_empty());

						Some(Manga {
							key: strip_base(href),
							title,
							cover,
							description,
							tags,
							..Default::default()
						})
					})
					.collect()
			})
			.unwrap_or_default();

		if !hero_entries.is_empty() {
			components.push(HomeComponent {
				title: Some(String::from("Popular Today")),
				value: HomeComponentValue::BigScroller {
					entries: hero_entries,
					auto_scroll_interval: Some(5.0),
				},
				..Default::default()
			});
		}

		let popular_today: Vec<Link> = html
			.select("#aqua-popular-scroll a.aqua-popular-card")
			.map(|items| {
				items
					.filter_map(|item| {
						let href = item.attr("href")?;
						let title = item
							.select_first(".aqua-popular-card__title")
							.and_then(|el| el.text())?;
						let cover = item
							.select_first(".aqua-popular-card__cover")
							.and_then(|img| img.img_attr(false));
						Some(
							Manga {
								key: strip_base(href),
								title,
								cover,
								..Default::default()
							}
							.into(),
						)
					})
					.collect()
			})
			.unwrap_or_default();

		if !popular_today.is_empty() {
			components.push(HomeComponent {
				title: Some(String::from("Trending Now")),
				value: HomeComponentValue::Scroller {
					entries: popular_today,
					listing: Some(make_listing("Popular")),
				},
				..Default::default()
			});
		}

		let latest_entries: Vec<MangaWithChapter> = html
			.select("#aqua-latest-section .aqua-manga-grid article.aqua-manga-card")
			.map(|items| {
				items
					.take(15)
					.filter_map(|item| {
						let manga = parse_manga_card(&item)?;
						let pill = item.select_first(".aqua-chapter-pill")?;
						let chapter_key = strip_base(pill.attr("href").unwrap_or_default());
						let chapter_title = pill
							.select_first(".aqua-chapter-pill__name")
							.and_then(|el| el.text());
						let date_uploaded = pill
							.select_first(".aqua-chapter-pill__time")
							.and_then(|el| el.text())
							.and_then(|s| parse_pill_date(params, s.trim()));
						Some(MangaWithChapter {
							manga,
							chapter: Chapter {
								key: chapter_key,
								title: chapter_title,
								date_uploaded,
								..Default::default()
							},
						})
					})
					.collect()
			})
			.unwrap_or_default();

		if !latest_entries.is_empty() {
			components.push(HomeComponent {
				title: Some(String::from("Latest Updates")),
				value: HomeComponentValue::MangaChapterList {
					page_size: Some(5),
					entries: latest_entries,
					listing: Some(make_listing("Latest Updates")),
				},
				..Default::default()
			});
		}

		let new_series: Vec<Link> = html
			.select("#aqua-new-series-scroll a.aqua-manga-card")
			.map(|items| {
				items
					.filter_map(|item| {
						let href = item.attr("href")?;
						let title = item
							.select_first(".aqua-manga-card__title")
							.and_then(|el| el.text())?;
						let cover = item
							.select_first(".aqua-manga-card__cover")
							.and_then(|img| img.img_attr(false));
						Some(
							Manga {
								key: strip_base(href),
								title,
								cover,
								..Default::default()
							}
							.into(),
						)
					})
					.collect()
			})
			.unwrap_or_default();

		if !new_series.is_empty() {
			components.push(HomeComponent {
				title: Some(String::from("New Series")),
				value: HomeComponentValue::Scroller {
					entries: new_series,
					listing: Some(make_listing("New Series")),
				},
				..Default::default()
			});
		}

		let ranked_entries: Vec<Link> = html
			.select(
				"section.aqua-ranking ol.aqua-ranking__list[data-range='week'] li.aqua-rank-item",
			)
			.map(|items| {
				items
					.filter_map(|item| {
						let link = item.select_first("a.aqua-rank-item__link")?;
						let href = link.attr("href")?;
						let title = item
							.select_first(".aqua-rank-item__title")
							.and_then(|el| el.text())?;
						let cover = item
							.select_first(".aqua-rank-item__cover img")
							.and_then(|img| img.img_attr(false));
						Some(
							Manga {
								key: strip_base(href),
								title,
								cover,
								..Default::default()
							}
							.into(),
						)
					})
					.collect()
			})
			.unwrap_or_default();

		if !ranked_entries.is_empty() {
			components.push(HomeComponent {
				title: Some(String::from("Most Popular")),
				value: HomeComponentValue::MangaList {
					ranking: true,
					page_size: Some(5),
					entries: ranked_entries,
					listing: Some(make_listing("Most Views")),
				},
				..Default::default()
			});
		}

		let mut browse_items: Vec<FilterItem> = vec![
			FilterItem {
				title: String::from("Manga"),
				values: Some(vec![FilterValue::MultiSelect {
					id: String::from("genre[]"),
					included: vec![String::from("manga")],
					excluded: vec![],
				}]),
			},
			FilterItem {
				title: String::from("Manhwa"),
				values: Some(vec![FilterValue::MultiSelect {
					id: String::from("genre[]"),
					included: vec![String::from("manhwa")],
					excluded: vec![],
				}]),
			},
			FilterItem {
				title: String::from("Manhua"),
				values: Some(vec![FilterValue::MultiSelect {
					id: String::from("genre[]"),
					included: vec![String::from("manhua")],
					excluded: vec![],
				}]),
			},
			FilterItem {
				title: String::from("Completed"),
				values: Some(vec![FilterValue::Select {
					id: String::from("manga_status"),
					value: String::from("end"),
				}]),
			},
			FilterItem {
				title: String::from("Ongoing"),
				values: Some(vec![FilterValue::Select {
					id: String::from("manga_status"),
					value: String::from("on-going"),
				}]),
			},
		];

		for (title, slug) in BROWSE_GENRES {
			browse_items.push(FilterItem {
				title: String::from(*title),
				values: Some(vec![FilterValue::MultiSelect {
					id: String::from("genre[]"),
					included: vec![String::from(*slug)],
					excluded: vec![],
				}]),
			});
		}

		components.push(HomeComponent {
			title: Some(String::from("Browse")),
			value: HomeComponentValue::Filters(browse_items),
			..Default::default()
		});

		Ok(HomeLayout { components })
	}
}

fn build_archive_url(page: i32, query: Option<&str>) -> String {
	let base = if page <= 1 {
		format!("{}/manga/", BASE_URL)
	} else {
		format!("{}/manga/page/{}/", BASE_URL, page)
	};
	match query {
		Some(qs) if !qs.is_empty() => format!("{base}?{qs}"),
		_ => base,
	}
}

fn strip_base(s: String) -> String {
	s.strip_prefix(BASE_URL).map(String::from).unwrap_or(s)
}

fn parse_pill_date(params: &madara::Params, s: &str) -> Option<i64> {
	if s.is_empty() {
		return None;
	}
	if s.contains(' ') {
		return Some(helpers::parse_chapter_date(params, s));
	}
	let split_idx = s.find(|c: char| !c.is_ascii_digit())?;
	let num = s[..split_idx].parse::<i64>().ok()?;
	let unit = &s[split_idx..];
	let mult = match unit {
		"s" => 1,
		"m" => 60,
		"h" => 3600,
		"d" => 86400,
		"w" => 7 * 86400,
		"mo" => 30 * 86400,
		"y" => 365 * 86400,
		_ => return None,
	};
	Some(current_date() - num * mult)
}

fn parse_manga_card(item: &Element) -> Option<Manga> {
	let link = item.select_first(".aqua-manga-card__title a")?;
	let href = link.attr("href")?;
	let title = link.text()?;
	let cover = item
		.select_first(".aqua-manga-card__cover")
		.and_then(|img| img.img_attr(false));
	Some(Manga {
		key: strip_base(href),
		title,
		cover,
		..Default::default()
	})
}

fn parse_manga_html(html: Document) -> MangaPageResult {
	let entries: Vec<Manga> = html
		.select("article.aqua-manga-card")
		.map(|items| items.filter_map(|item| parse_manga_card(&item)).collect())
		.unwrap_or_default();

	let has_next_page = html
		.select_first(".aqua-archive-pagination a.next.page-numbers, a.next.page-numbers")
		.is_some();

	MangaPageResult {
		entries,
		has_next_page,
	}
}

fn parse_manga_list(url: &str) -> Result<MangaPageResult> {
	Ok(parse_manga_html(Request::get(url)?.html()?))
}

register_source!(
	Madara<AquaManga>,
	ListingProvider,
	Home,
	DeepLinkHandler,
	MigrationHandler,
	ImageRequestProvider
);
