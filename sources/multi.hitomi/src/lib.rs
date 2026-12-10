#![no_std]
use aidoku::{
	Chapter, DeepLinkHandler, DeepLinkResult, FilterValue, HashMap, ImageRequestProvider, Listing,
	ListingProvider, Manga, MangaPageResult, Page, PageContent, PageContext, Result, Source,
	alloc::{String, Vec, string::ToString, vec},
	imports::{
		net::Request,
		std::{current_date, parse_date},
	},
	prelude::*,
};
use core::cell::RefCell;

mod gg;
mod models;
mod search;
mod settings;
#[cfg(test)]
mod test;

use gg::*;
use search::*;

use crate::gg::get_new_gg;

pub const BASE_URL: &str = "https://hitomi.la";
pub const REFERER: &str = "https://hitomi.la/";
pub const LTN_URL: &str = "https://ltn.gold-usergeneratedcontent.net";
pub const CDN_DOMAIN: &str = "gold-usergeneratedcontent.net";
pub const PAGE_SIZE: i32 = 25;

struct Hitomi {
	gg_cache: RefCell<Option<(GgState, i64)>>,
}

fn replace_smart_quotes(s: &str) -> String {
	s.replace(['“', '”'], "\"")
		.replace(['‘', '’'], "'")
		.replace(['–', '—'], "-")
}

fn intersect_ids(result_ids: &mut Vec<i64>, has_base: &mut bool, mut other: Vec<i64>) {
	if !*has_base {
		*result_ids = other;
		*has_base = true;
	} else if !result_ids.is_empty() {
		other.sort_unstable();
		result_ids.retain(|id| other.binary_search(id).is_ok());
	}
}

fn search_plain_or_colon(index: &GalleriesIndex, term: &str) -> Result<Vec<i64>> {
	if !term.contains(':') {
		return index.search(term);
	}
	let parts: Vec<&str> = term.split(':').filter(|p| !p.is_empty()).collect();
	if parts.is_empty() {
		return Ok(Vec::new());
	}
	let mut acc: Vec<i64> = Vec::new();
	let mut has_base = false;
	for part in parts {
		let ids = index.search(part)?;
		intersect_ids(&mut acc, &mut has_base, ids);
		if acc.is_empty() {
			break;
		}
	}
	Ok(acc)
}

fn fetch_galleries(ids: &[i64]) -> Result<Vec<Manga>> {
	if ids.is_empty() {
		return Ok(Vec::new());
	}
	let mut reqs: Vec<Request> = Vec::with_capacity(ids.len());
	for id in ids {
		let url = format!("{LTN_URL}/galleries/{id}.js");
		reqs.push(Request::get(&url)?.header("Referer", REFERER));
	}
	let responses = Request::send_all(reqs);
	let mut entries = Vec::with_capacity(ids.len());
	for resp in responses {
		if let Ok(r) = resp
			&& (200..300).contains(&r.status_code())
			&& let Ok(body) = r.get_string()
			&& let Some(g) = parse_galleryinfo_js(&body)
		{
			entries.push(g.into());
		}
	}
	Ok(entries)
}

#[derive(Clone, Copy)]
enum TermTarget {
	Positive(usize),
	Or(usize),
	Negative,
}

impl Source for Hitomi {
	fn new() -> Self {
		Self {
			gg_cache: RefCell::new(None),
		}
	}

	fn get_search_manga_list(
		&self,
		query: Option<String>,
		page: i32,
		filters: Vec<FilterValue>,
	) -> Result<MangaPageResult> {
		let lang = settings::get_nozomi_language();

		let mut sort_area: Option<String> = None;
		let mut sort_tag: String = "index".into();
		let mut type_filter: Option<String> = None;

		let mut artist_filter: Option<String> = None;
		let mut group_filter: Option<String> = None;
		let mut author_name: Option<String> = None;
		let mut genre_filter: Option<String> = None;

		for f in filters {
			match f {
				FilterValue::Sort { index, .. } => match index {
					1 => {
						sort_area = Some("date".into());
						sort_tag = "published".into();
					}
					2 => {
						sort_area = Some("popular".into());
						sort_tag = "today".into();
					}
					3 => {
						sort_area = Some("popular".into());
						sort_tag = "week".into();
					}
					4 => {
						sort_area = Some("popular".into());
						sort_tag = "month".into();
					}
					5 => {
						sort_area = Some("popular".into());
						sort_tag = "year".into();
					}
					_ => {
						sort_area = None;
						sort_tag = "index".into();
					}
				},
				FilterValue::Text { id, value } if !value.trim().is_empty() => {
					let normalized = value.trim().to_lowercase().replace(' ', "_");
					match id.as_str() {
						"author" => author_name = Some(normalized),
						"artist" => artist_filter = Some(format!("artist:{normalized}")),
						"group" => group_filter = Some(format!("group:{normalized}")),
						_ => {}
					}
				}
				FilterValue::Select { id, value } => match id.as_str() {
					"type" if !value.is_empty() => {
						type_filter = Some(value);
					}
					"genre" => {
						// '♀' -> female:, '♂' -> male:
						let mut v = value.to_lowercase();
						let female = v.contains('♀');
						let male = v.contains('♂');
						// remove gender symbols and normalize
						v = v.replace(['♀', '♂'], "").trim().replace(' ', "_");
						genre_filter = Some(if female {
							format!("female:{v}")
						} else if male {
							format!("male:{v}")
						} else {
							format!("tag:{v}")
						});
					}
					_ => {}
				},
				_ => {}
			}
		}

		let raw_q = replace_smart_quotes(query.as_deref().unwrap_or_default().trim());
		let raw_q = raw_q.trim();

		// numeric ID or URL shortcut — resolve to gallery ID and return directly
		let shortcut_id: Option<i64> = if raw_q.is_empty() {
			None
		} else if let Ok(id) = raw_q.parse::<i64>() {
			Some(id)
		} else if raw_q.contains("hitomi.la") {
			extract_hitomi_id(raw_q)
		} else {
			None
		};
		if let Some(id) = shortcut_id
			&& let Some(g) = fetch_gallery(id)
		{
			return Ok(MangaPageResult {
				entries: vec![g.into()],
				has_next_page: false,
			});
		}

		let mut positive_terms: Vec<String> = Vec::new();
		let mut negative_terms: Vec<String> = Vec::new();
		let mut or_groups: Vec<Vec<String>> = Vec::new();

		let tokens: Vec<String> = raw_q.split_whitespace().map(|t| t.to_lowercase()).collect();
		let mut current_or: Vec<String> = Vec::new();
		for (i, tok) in tokens.iter().enumerate() {
			if tok == "or" {
				continue;
			}
			let or_prev = i > 0 && tokens[i - 1] == "or";
			let or_next = i + 1 < tokens.len() && tokens[i + 1] == "or";
			if or_prev || or_next {
				if let Some(stripped) = tok.strip_prefix('-') {
					if !stripped.is_empty() {
						negative_terms.push(stripped.into());
					}
				} else {
					current_or.push(tok.as_str().into());
				}
				if !or_next && !current_or.is_empty() {
					or_groups.push(core::mem::take(&mut current_or));
				}
				continue;
			}
			if let Some(neg) = tok.strip_prefix('-') {
				if !neg.is_empty() {
					negative_terms.push(neg.into());
				}
			} else {
				positive_terms.push(tok.as_str().into());
			}
		}

		if let Some(t) = artist_filter {
			positive_terms.push(t);
		}
		if let Some(t) = group_filter {
			positive_terms.push(t);
		}
		if let Some(t) = genre_filter {
			positive_terms.push(t);
		}

		let is_default_sort = sort_area.is_none() && sort_tag == "index";
		if is_default_sort
			&& positive_terms.is_empty()
			&& author_name.is_none()
			&& or_groups.is_empty()
			&& let Some(t) = type_filter.take()
		{
			positive_terms.push(format!("type:{t}"));
		}

		if lang != "all"
			&& is_default_sort
			&& !positive_terms
				.iter()
				.chain(negative_terms.iter())
				.chain(or_groups.iter().flatten())
				.any(|t| t.starts_with("language:"))
		{
			positive_terms.push(format!("language:{lang}"));
		}

		let sort_nozomi_url = match &sort_area {
			Some(area) => format!("{LTN_URL}/{area}/{sort_tag}-{lang}.nozomi"),
			None => format!("{LTN_URL}/{sort_tag}-{lang}.nozomi"),
		};

		let use_sort_base =
			(positive_terms.is_empty() && author_name.is_none() && or_groups.is_empty())
				|| !is_default_sort;

		let mut positive_results: Vec<Vec<i64>> = vec![Vec::new(); positive_terms.len()];
		let mut or_results: Vec<Vec<i64>> = vec![Vec::new(); or_groups.len()];
		let mut negative_ids: Vec<i64> = Vec::new();
		let mut nozomi_requests: Vec<(TermTarget, String)> = Vec::new();
		let mut galleries_index: Option<GalleriesIndex> = None;

		let mut lookup_plain = |term: &str| -> Result<Vec<i64>> {
			if galleries_index.is_none() {
				galleries_index = Some(GalleriesIndex::load()?);
			}
			search_plain_or_colon(
				galleries_index
					.as_ref()
					.ok_or_else(|| error!("Failed to load galleriesindex"))?,
				term,
			)
		};

		for (i, term) in positive_terms.iter().enumerate() {
			if let Some(url) = nozomi_url_for_ns_tag(term, &lang) {
				nozomi_requests.push((TermTarget::Positive(i), url));
			} else {
				positive_results[i] = lookup_plain(term)?;
			}
		}

		for (gi, group) in or_groups.iter().enumerate() {
			for term in group {
				if let Some(url) = nozomi_url_for_ns_tag(term, &lang) {
					nozomi_requests.push((TermTarget::Or(gi), url));
				} else {
					or_results[gi].extend(lookup_plain(term)?);
				}
			}
		}

		for term in &negative_terms {
			if let Some(url) = nozomi_url_for_ns_tag(term, &lang) {
				nozomi_requests.push((TermTarget::Negative, url));
			} else {
				negative_ids.extend(lookup_plain(term)?);
			}
		}

		if !nozomi_requests.is_empty() {
			let mut reqs: Vec<Request> = Vec::with_capacity(nozomi_requests.len());
			for (_target, url) in &nozomi_requests {
				reqs.push(Request::get(url)?.header("Referer", REFERER));
			}
			let responses = Request::send_all(reqs);
			for (idx, resp) in responses.into_iter().enumerate() {
				let target = nozomi_requests[idx].0;
				let ids = match resp {
					Ok(r) => decode_nozomi_response(&r)?,
					Err(e) => match target {
						TermTarget::Negative => Vec::new(),
						TermTarget::Positive(_) | TermTarget::Or(_) => return Err(e.into()),
					},
				};
				match target {
					TermTarget::Positive(i) => positive_results[i] = ids,
					TermTarget::Or(gi) => or_results[gi].extend(ids),
					TermTarget::Negative => negative_ids.extend(ids),
				}
			}
		}

		// "author" from detail page: union of artist: and group: nozomis (parallel)
		if let Some(ref name) = author_name {
			let artist_term = format!("artist:{name}");
			let group_term = format!("group:{name}");
			let mut reqs: Vec<Request> = Vec::new();
			if let Some(url) = nozomi_url_for_ns_tag(&artist_term, &lang) {
				reqs.push(Request::get(&url)?.header("Referer", REFERER));
			}
			if let Some(url) = nozomi_url_for_ns_tag(&group_term, &lang) {
				reqs.push(Request::get(&url)?.header("Referer", REFERER));
			}

			let mut union: Vec<i64> = Vec::new();
			if !reqs.is_empty() {
				let responses = Request::send_all(reqs);
				for r in responses.into_iter().flatten() {
					union.extend(decode_nozomi_response(&r)?);
				}
			}
			union.sort_unstable_by(|a, b| b.cmp(a));
			union.dedup();
			positive_results.push(union);
		}

		negative_ids.sort_unstable();
		negative_ids.dedup();

		let mut has_base = use_sort_base;
		let mut result_ids: Vec<i64> = if use_sort_base {
			fetch_nozomi(&sort_nozomi_url)?
		} else {
			Vec::new()
		};

		for pos_ids in positive_results {
			intersect_ids(&mut result_ids, &mut has_base, pos_ids);
		}

		for mut or_ids in or_results {
			or_ids.sort_unstable_by(|a, b| b.cmp(a));
			or_ids.dedup();
			intersect_ids(&mut result_ids, &mut has_base, or_ids);
		}

		if let Some(ref t) = type_filter {
			let type_url = format!("{LTN_URL}/type/{t}-{lang}.nozomi");
			let type_ids = fetch_nozomi(&type_url)?;
			intersect_ids(&mut result_ids, &mut has_base, type_ids);
		}

		if !negative_ids.is_empty() {
			result_ids.retain(|id| negative_ids.binary_search(id).is_err());
		}

		let start = ((page.max(1) - 1) * PAGE_SIZE) as usize;
		let end = (start + PAGE_SIZE as usize).min(result_ids.len());
		let has_next_page = end < result_ids.len();
		let page_ids = if start < result_ids.len() {
			&result_ids[start..end]
		} else {
			&[]
		};

		let entries = fetch_galleries(page_ids)?;

		Ok(MangaPageResult {
			entries,
			has_next_page,
		})
	}

	fn get_manga_update(
		&self,
		mut manga: Manga,
		needs_details: bool,
		needs_chapters: bool,
	) -> Result<Manga> {
		let id: i64 = manga
			.key
			.parse()
			.map_err(|_| error!("Invalid gallery id"))?;
		let mut gallery = fetch_gallery(id).ok_or_else(|| error!("Failed to fetch gallery"))?;
		let chapters = if needs_chapters {
			let scanlators = if needs_details {
				gallery
					.language
					.as_ref()
					.filter(|l| !l.is_empty())
					.map(|l| vec![l.clone()])
			} else {
				gallery
					.language
					.take()
					.filter(|l| !l.is_empty())
					.map(|l| vec![l])
			};
			let date_part = gallery.date.split_whitespace().next().unwrap_or("");
			let date_uploaded = parse_date(date_part, "yyyy-MM-dd");
			let chapter = Chapter {
				key: manga.key.clone(),
				chapter_number: Some(1.0),
				date_uploaded,
				url: Some(format!("{BASE_URL}/reader/{id}.html")),
				scanlators,
				..Default::default()
			};
			Some(vec![chapter])
		} else {
			None
		};
		if needs_details {
			let new_manga: Manga = gallery.into();
			manga.copy_from(new_manga);
		}
		if needs_chapters {
			manga.chapters = chapters;
		}
		Ok(manga)
	}

	fn get_page_list(&self, _manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		let id: i64 = chapter
			.key
			.parse()
			.map_err(|_| error!("Invalid gallery id"))?;
		let gallery = fetch_gallery(id).ok_or_else(|| error!("Failed to fetch gallery"))?;

		// Fetch gg.js to get current subdomain routing state
		{
			let now = current_date();
			let needs_update = {
				let cached = self.gg_cache.borrow();
				cached.as_ref().is_none_or(|&(_, ts)| now - ts > 60)
			};
			if needs_update && let Some(gg) = get_new_gg() {
				*self.gg_cache.borrow_mut() = Some((gg, now));
			}
		}
		let cache = self.gg_cache.borrow();
		let gg = cache
			.as_ref()
			.ok_or_else(|| error!("Failed to fetch gg.js"))?;

		let reader_url = format!("{BASE_URL}/reader/{id}.html");
		let pages = gallery
			.files
			.iter()
			.map(|f| {
				let ext = if f.is_gif() { "webp" } else { "avif" };
				let url = image_url(&f.hash, ext, &gg.0);
				let mut ctx: PageContext = HashMap::new();
				ctx.insert("referer".into(), reader_url.clone());
				Page {
					content: PageContent::url_context(url, ctx),
					..Default::default()
				}
			})
			.collect();
		Ok(pages)
	}
}

impl ListingProvider for Hitomi {
	fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
		let lang = settings::get_nozomi_language();
		let url = match listing.id.as_str() {
			"popular_today" => format!("{LTN_URL}/popular/today-{lang}.nozomi"),
			"popular_week" => format!("{LTN_URL}/popular/week-{lang}.nozomi"),
			"popular_month" => format!("{LTN_URL}/popular/month-{lang}.nozomi"),
			"popular_year" => format!("{LTN_URL}/popular/year-{lang}.nozomi"),
			_ => format!("{LTN_URL}/index-{lang}.nozomi"),
		};
		let (ids, has_next_page) = fetch_nozomi_page(&url, page)?;
		let entries = fetch_galleries(&ids)?;

		Ok(MangaPageResult {
			entries,
			has_next_page,
		})
	}
}

/// Extract a gallery ID from any hitomi.la URL format:
/// - https://hitomi.la/reader/123456.html
/// - https://hitomi.la/g/123456/
/// - https://hitomi.la/galleries/manga-title-123456.html
fn extract_hitomi_id(url: &str) -> Option<i64> {
	if let Some(idx) = url.find("/reader/") {
		let rest = &url[idx + "/reader/".len()..];
		let end = rest.find('.').unwrap_or(rest.len());
		return rest[..end].parse().ok();
	}
	if let Some(idx) = url.find("/g/") {
		let rest = &url[idx + "/g/".len()..];
		let end = rest.find('/').unwrap_or(rest.len());
		return rest[..end].parse().ok();
	}
	if let Some(dot) = url.rfind(".html") {
		let path = &url[..dot];
		if let Some(dash) = path.rfind('-') {
			let maybe_id = &path[dash + 1..];
			if maybe_id.chars().all(|c| c.is_ascii_digit()) {
				return maybe_id.parse().ok();
			}
		}
	}
	None
}

impl DeepLinkHandler for Hitomi {
	fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
		if !url.contains("hitomi.la") {
			return Ok(None);
		}
		Ok(extract_hitomi_id(&url).map(|id| DeepLinkResult::Manga {
			key: id.to_string(),
		}))
	}
}

impl ImageRequestProvider for Hitomi {
	fn get_image_request(&self, url: String, context: Option<PageContext>) -> Result<Request> {
		let referer = context
			.as_ref()
			.and_then(|c| c.get("referer").map(|s| s.as_str()))
			.unwrap_or(REFERER);
		Ok(Request::get(url)?
			.header("Referer", referer)
			.header("Origin", BASE_URL)
			.header(
				"Accept",
				"image/webp,image/avif,image/apng,image/svg+xml,image/*,*/*;q=0.8",
			))
	}
}

register_source!(
	Hitomi,
	ListingProvider,
	ImageRequestProvider,
	DeepLinkHandler
);
