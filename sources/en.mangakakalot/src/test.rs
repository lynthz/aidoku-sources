#![expect(clippy::panic)]

use super::*;
use aidoku::{
	Listing, ListingProvider, Manga, MangaPageResult, PageContent, alloc::vec, imports::std::sleep,
};
use aidoku_test::aidoku_test;

const MANGA_KEY: &str = "/manga/solo-leveling";

fn source() -> MangaGoku {
	sleep(1);
	Source::new()
}

fn listing(id: &str) -> Listing {
	Listing {
		id: id.into(),
		..Default::default()
	}
}

fn assert_entries(result: &MangaPageResult) {
	assert!(result.has_next_page);
	assert!(
		result.entries.len() >= 10,
		"only {} entries",
		result.entries.len()
	);

	for manga in &result.entries {
		assert!(
			manga.key.starts_with("/manga/"),
			"unexpected key {:?} (title {:?})",
			manga.key,
			manga.title
		);
		assert!(!manga.title.is_empty());
		assert!(
			manga
				.cover
				.as_deref()
				.is_some_and(|cover| cover.starts_with("https://"))
		);
	}
}

#[aidoku_test]
fn browse_test() {
	let source = source();
	let result = source
		.get_search_manga_list(None, 1, vec![])
		.expect("browse failed");

	assert_entries(&result);
}

#[aidoku_test]
fn listings_test() {
	let source = source();

	for id in ["latest", "hot", "new", "completed"] {
		let result = source
			.get_manga_list(listing(id), 1)
			.expect("listing failed");

		assert_entries(&result);
		sleep(1);
	}
}

#[aidoku_test]
fn search_test() {
	let source = source();
	let result = source
		.get_search_manga_list(Some("solo leveling".into()), 1, vec![])
		.expect("search failed");

	assert!(result.entries.iter().any(|manga| manga.key == MANGA_KEY));
}

#[aidoku_test]
fn filter_test() {
	let source = source();
	let result = source
		.get_search_manga_list(
			None,
			1,
			vec![
				FilterValue::Select {
					id: "status".into(),
					value: "completed".into(),
				},
				FilterValue::MultiSelect {
					id: "genres".into(),
					included: vec!["action".into(), "fantasy".into()],
					excluded: vec![],
				},
			],
		)
		.expect("filter search failed");

	assert_entries(&result);
}

#[aidoku_test]
fn manga_details_test() {
	let manga = source()
		.get_manga_update(
			Manga {
				key: MANGA_KEY.into(),
				..Default::default()
			},
			true,
			true,
		)
		.expect("get_manga_update failed");

	assert_eq!(manga.title, "Solo Leveling");
	assert!(manga.cover.is_some());
	assert!(manga.description.is_some());
	assert!(manga.authors.as_ref().is_some_and(|a| !a.is_empty()));
	assert!(
		manga
			.url
			.as_deref()
			.is_some_and(|url| url.ends_with(MANGA_KEY))
	);

	let chapters = manga.chapters.expect("no chapters");
	assert!(chapters.len() >= 200);

	for chapter in &chapters {
		assert!(chapter.key.starts_with(MANGA_KEY));
		assert!(chapter.chapter_number.is_some());
		assert!(
			chapter
				.url
				.as_deref()
				.is_some_and(|url| url.starts_with("https://"))
		);
	}
}

#[aidoku_test]
fn page_list_test() {
	let source = source();
	let mut manga = source
		.get_manga_update(
			Manga {
				key: MANGA_KEY.into(),
				..Default::default()
			},
			false,
			true,
		)
		.expect("get_manga_update failed");
	let chapter = manga
		.chapters
		.take()
		.and_then(|chapters| chapters.into_iter().next())
		.expect("no chapters");
	sleep(1);

	let pages = source
		.get_page_list(manga, chapter)
		.expect("get_page_list failed");

	assert!(!pages.is_empty());
	for page in pages {
		match page.content {
			PageContent::Url(url, _) => assert!(url.starts_with("https://")),
			_ => panic!("expected a url page"),
		}
	}
}
