#![expect(clippy::unwrap_used)]

use super::*;
use aidoku::{
	Listing, ListingProvider,
	imports::defaults::{DefaultValue, defaults_set},
};
use aidoku_test::aidoku_test;

#[aidoku_test]
fn search_kimi_ga_haramu_all() {
	defaults_set("language", DefaultValue::String("All".into()));
	let source = Hitomi::new();
	let res = source
		.get_search_manga_list(Some("Kimi ga Haramu".into()), 1, vec![])
		.expect("search failed");
	assert!(res.entries.len() >= 21);
	assert!(res.entries.iter().any(|m| m.key == "3948065"));
}

#[aidoku_test]
fn search_kimi_ga_haramu_en() {
	defaults_set("language", DefaultValue::String("en".into()));
	let source = Hitomi::new();
	let res = source
		.get_search_manga_list(Some("Kimi ga Haramu".into()), 1, vec![])
		.expect("search failed");
	assert!(res.entries.len() >= 2);
	assert!(res.entries.iter().any(|m| m.key == "3948065"));
}

#[aidoku_test]
fn author_yoshio_ereki_all() {
	defaults_set("language", DefaultValue::String("All".into()));
	let source = Hitomi::new();
	let res = source
		.get_search_manga_list(
			None,
			1,
			vec![FilterValue::Text {
				id: "author".into(),
				value: "yoshio ereki".into(),
			}],
		)
		.expect("author search failed");
	assert_eq!(res.entries.len(), 25);
	assert!(res.has_next_page);
	// Newest works appear first (descending gallery ID order)
	let first_id: i64 = res.entries[0].key.parse().unwrap();
	let last_id: i64 = res.entries[res.entries.len() - 1].key.parse().unwrap();
	assert!(first_id > last_id);
}

#[aidoku_test]
fn author_yoshio_ereki_en() {
	defaults_set("language", DefaultValue::String("en".into()));
	let source = Hitomi::new();
	let res = source
		.get_search_manga_list(
			None,
			1,
			vec![FilterValue::Text {
				id: "author".into(),
				value: "yoshio ereki".into(),
			}],
		)
		.expect("author search failed");
	assert!(res.entries.len() >= 16);
}

#[aidoku_test]
fn search_empty_intersection_with_lang() {
	defaults_set("language", DefaultValue::String("en".into()));
	let source = Hitomi::new();
	let res = source
		.get_search_manga_list(Some("kimi nonexistentxyz999".into()), 1, vec![])
		.expect("search should return empty instead of error");
	assert!(res.entries.is_empty());
	assert!(!res.has_next_page);
}

#[aidoku_test]
fn search_colon_in_title() {
	defaults_set("language", DefaultValue::String("All".into()));
	let source = Hitomi::new();
	let res = source
		.get_search_manga_list(Some("Re:Zero".into()), 1, vec![])
		.expect("search with colon in title failed");
	assert!(!res.entries.is_empty());
}

#[aidoku_test]
fn sort_date_published() {
	defaults_set("language", DefaultValue::String("en".into()));
	let source = Hitomi::new();
	let res = source
		.get_search_manga_list(
			None,
			1,
			vec![FilterValue::Sort {
				id: String::new(),
				index: 1,
				ascending: false,
			}],
		)
		.expect("date published sort failed");
	assert_eq!(res.entries.len(), 25);
	assert!(res.has_next_page);
}

#[aidoku_test]
fn listing_recently_added() {
	defaults_set("language", DefaultValue::String("en".into()));
	let source = Hitomi::new();
	let res = source
		.get_manga_list(
			Listing {
				id: "date_added".into(),
				..Default::default()
			},
			1,
		)
		.expect("listing failed");
	assert_eq!(res.entries.len(), 25);
	assert!(res.has_next_page);
}

#[aidoku_test]
fn author_yoshio_ereki_all_pages() {
	defaults_set("language", DefaultValue::String("All".into()));
	let source = Hitomi::new();
	let mut total = 0usize;
	let mut page = 1;
	loop {
		let res = source
			.get_search_manga_list(
				None,
				page,
				vec![FilterValue::Text {
					id: "author".into(),
					value: "yoshio ereki".into(),
				}],
			)
			.expect("author page failed");
		total += res.entries.len();
		if !res.has_next_page {
			break;
		}
		assert_eq!(res.entries.len(), 25);
		page += 1;
	}
	assert!(total >= 123);
}

#[aidoku_test]
fn manga_update_and_pages_3948065() {
	let source = Hitomi::new();
	let manga = source
		.get_manga_update(
			Manga {
				key: "3948065".into(),
				..Default::default()
			},
			true,
			true,
		)
		.expect("get_manga_update failed");
	assert!(manga.title.contains("Kimi ga Haramu"));
	let chapters = manga.chapters.as_ref().expect("missing chapters");
	assert_eq!(chapters.len(), 1);
	let pages = source
		.get_page_list(manga.clone(), chapters[0].clone())
		.expect("get_page_list failed");
	assert!(!pages.is_empty());
}
