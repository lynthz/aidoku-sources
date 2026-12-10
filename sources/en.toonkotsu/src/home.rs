use crate::{
	Toonkotsu,
	api::{
		self, BrowseParams, browse_request, latest_page, latest_request, most_viewed_request,
		popular_request,
	},
	helpers::{allows, current_year},
	models::{LatestResponse, Series},
	settings,
};
use aidoku::{
	Home, HomeComponent, HomeComponentValue, HomeLayout, HomePartialResult, Link, Listing,
	ListingKind, MangaPageResult, MangaWithChapter, Result,
	alloc::{String, Vec, string::ToString},
	imports::{
		net::{Request, Response},
		std::send_partial_result,
	},
	prelude::*,
};

#[derive(Clone, Copy)]
enum Layout {
	Featured,
	Ranked,
	Chapters,
	Row,
}

/// Home sections matching the reworked site: listing id, title, and layout.
const SECTIONS: &[(&str, &str, Layout)] = &[
	("popular", "Most Popular", Layout::Featured),
	("followed", "Most Read", Layout::Ranked),
	("views", "Most Viewed This Week", Layout::Row),
	("fresh", "New and Popular", Layout::Row),
	("latest", "Latest Titles", Layout::Chapters),
	("rated", "Top Rated", Layout::Row),
	("added", "Recently Added", Layout::Row),
	("completed", "Finished and Loved", Layout::Row),
	("year", "Best of the Year", Layout::Row),
	("short", "Short Reads", Layout::Row),
	("binge", "Long and Finished", Layout::Row),
];

fn browse_params_for_section(id: &str, page: i32) -> Option<BrowseParams> {
	let params = match id {
		"followed" => BrowseParams::new("follows", page),
		"fresh" => {
			let mut params = BrowseParams::new("follows", page);
			params.added_days = "30".into();
			params
		}
		"rated" => BrowseParams::new("rating", page),
		"added" => BrowseParams::new("added", page),
		"completed" => {
			let mut params = BrowseParams::new("rating", page);
			params.statuses = aidoku::alloc::vec!["completed".into()];
			params
		}
		"year" => {
			let mut params = BrowseParams::new("rating", page);
			let year = current_year().to_string();
			params.year_min = year.clone();
			params.year_max = year;
			params
		}
		"short" => {
			let mut params = BrowseParams::new("rating", page);
			params.statuses = aidoku::alloc::vec!["completed".into()];
			params.chapters_max = "30".into();
			params
		}
		"binge" => {
			let mut params = BrowseParams::new("follows", page);
			params.statuses = aidoku::alloc::vec!["completed".into()];
			params.chapters_min = "100".into();
			params
		}
		_ => return None,
	};
	Some(params)
}

pub fn listing_page(id: &str, page: i32) -> Result<MangaPageResult> {
	let ratings = settings::content_ratings();
	let origins = settings::origins();
	let hidden = settings::hidden_tags();
	if ratings.is_empty() || origins.as_ref().is_some_and(Vec::is_empty) {
		return Ok(MangaPageResult::default());
	}
	match id {
		"popular" => api::series_page(
			popular_request("day")?.send()?,
			&ratings,
			origins.as_deref(),
			&hidden,
			false,
			Series::into_manga,
		),
		"views" => api::series_page(
			most_viewed_request(7)?.send()?,
			&ratings,
			origins.as_deref(),
			&hidden,
			false,
			Series::into_manga,
		),
		"latest" => latest_page(
			latest_request(page)?.send()?,
			&ratings,
			origins.as_deref(),
			&hidden,
		),
		_ => {
			let params =
				browse_params_for_section(id, page).ok_or_else(|| error!("Unknown listing"))?;
			api::series_page(
				browse_request(&params)?.send()?,
				&ratings,
				origins.as_deref(),
				&hidden,
				true,
				Series::into_manga,
			)
		}
	}
}

fn section_request(id: &str) -> Result<(Request, bool)> {
	match id {
		"popular" => Ok((popular_request("day")?, false)),
		"views" => Ok((most_viewed_request(7)?, false)),
		"latest" => Ok((latest_request(1)?, false)),
		_ => {
			let params =
				browse_params_for_section(id, 1).ok_or_else(|| error!("Unknown section"))?;
			Ok((browse_request(&params)?, true))
		}
	}
}

fn listing(id: &str, name: &str) -> Option<Listing> {
	Some(Listing {
		id: id.into(),
		name: name.into(),
		kind: ListingKind::Default,
	})
}

struct ContentFilter<'a> {
	ratings: &'a [String],
	origins: Option<&'a [String]>,
	hidden: &'a [String],
}

fn links(
	response: Response,
	filter: &ContentFilter<'_>,
	server_filtered: bool,
) -> Result<Vec<Link>> {
	Ok(api::series_page(
		response,
		filter.ratings,
		filter.origins,
		filter.hidden,
		server_filtered,
		Series::into_manga,
	)?
	.entries
	.into_iter()
	.map(Link::from)
	.collect())
}

fn latest_entries(response: Response, filter: &ContentFilter<'_>) -> Result<Vec<MangaWithChapter>> {
	let data: LatestResponse = api::parse(response)?;
	let updates = data.updates.or(data.items).unwrap_or_default();
	let mut entries: Vec<MangaWithChapter> = Vec::new();
	for item in updates {
		if !allows(&item.manga, filter.ratings, filter.origins, filter.hidden) {
			continue;
		}
		let Some(chapter) = item
			.chapters
			.unwrap_or_default()
			.into_iter()
			.find(|ch| ch.is_readable())
		else {
			continue;
		};
		let Some(manga) = item.manga.into_manga() else {
			continue;
		};
		if entries.iter().any(|entry| entry.manga.key == manga.key) {
			continue;
		}
		entries.push(MangaWithChapter {
			manga,
			chapter: chapter.into_chapter(),
		});
	}
	Ok(entries)
}

fn fill(
	layout: Layout,
	id: &str,
	name: &str,
	response: Response,
	filter: &ContentFilter<'_>,
	server_filtered: bool,
) -> Result<HomeComponentValue> {
	Ok(match layout {
		Layout::Featured => HomeComponentValue::BigScroller {
			entries: api::series_page(
				response,
				filter.ratings,
				filter.origins,
				filter.hidden,
				server_filtered,
				Series::into_manga,
			)?
			.entries,
			auto_scroll_interval: None,
		},
		Layout::Ranked => HomeComponentValue::MangaList {
			ranking: true,
			page_size: Some(5),
			entries: links(response, filter, server_filtered)?,
			listing: listing(id, name),
		},
		Layout::Chapters => HomeComponentValue::MangaChapterList {
			page_size: Some(5),
			entries: latest_entries(response, filter)?,
			listing: listing(id, name),
		},
		Layout::Row => HomeComponentValue::Scroller {
			entries: links(response, filter, server_filtered)?,
			listing: listing(id, name),
		},
	})
}

impl Home for Toonkotsu {
	fn get_home(&self) -> Result<HomeLayout> {
		let shown = settings::home_sections();
		let sections: Vec<_> = SECTIONS
			.iter()
			.filter(|(id, ..)| shown.iter().any(|value| value == id))
			.collect();
		send_partial_result(&HomePartialResult::Layout(HomeLayout {
			components: sections
				.iter()
				.map(|(_, name, layout)| HomeComponent {
					title: Some(String::from(*name)),
					subtitle: None,
					value: match layout {
						Layout::Featured => HomeComponentValue::empty_big_scroller(),
						Layout::Ranked => HomeComponentValue::empty_manga_list(),
						Layout::Chapters => HomeComponentValue::empty_manga_chapter_list(),
						Layout::Row => HomeComponentValue::empty_scroller(),
					},
				})
				.collect(),
		}));

		let ratings = settings::content_ratings();
		let origins = settings::origins();
		let hidden = settings::hidden_tags();
		if ratings.is_empty() || origins.as_ref().is_some_and(Vec::is_empty) {
			return Ok(HomeLayout::default());
		}
		let filter = ContentFilter {
			ratings: &ratings,
			origins: origins.as_deref(),
			hidden: &hidden,
		};

		let prepared = sections
			.into_iter()
			.map(|section| section_request(section.0).map(|(req, sf)| (section, req, sf)))
			.collect::<Result<Vec<_>>>()?;
		let mut requests = Vec::with_capacity(prepared.len());
		let mut meta = Vec::with_capacity(prepared.len());
		for (section, req, sf) in prepared {
			requests.push(req);
			meta.push((section, sf));
		}

		for (((id, name, layout), server_filtered), response) in
			meta.into_iter().zip(Request::send_all(requests))
		{
			let Ok(value) = response
				.map_err(Into::into)
				.and_then(|response| fill(*layout, id, name, response, &filter, server_filtered))
			else {
				continue;
			};
			send_partial_result(&HomePartialResult::Component(HomeComponent {
				title: Some(String::from(*name)),
				subtitle: None,
				value,
			}));
		}

		Ok(HomeLayout::default())
	}
}
