use aidoku::{
	alloc::{String, Vec},
	imports::defaults::defaults_get,
};

/// Pornographic titles are opt-in, as they are on the site.
const DEFAULT_RATINGS: &[&str] = &["safe", "suggestive", "erotica"];

/// The options under Formats in settings.json.
const ORIGIN_COUNT: usize = 4;

const DEFAULT_HOME_SECTIONS: &[&str] = &[
	"popular",
	"followed",
	"views",
	"fresh",
	"latest",
	"rated",
	"added",
	"completed",
	"year",
];

fn stored_list(key: &str, default: &[&str]) -> Vec<String> {
	defaults_get::<Vec<String>>(key)
		.unwrap_or_else(|| default.iter().map(|value| (*value).into()).collect())
}

pub fn content_ratings() -> Vec<String> {
	stored_list("contentRatings", DEFAULT_RATINGS)
}

/// Returns `None` when every format is enabled (no filtering needed), or `Some(list)`
/// when a subset (including empty) is selected.
pub fn origins() -> Option<Vec<String>> {
	match defaults_get::<Vec<String>>("origins") {
		Some(origins) if origins.len() < ORIGIN_COUNT => Some(origins),
		_ => None,
	}
}

pub fn hidden_tags() -> Vec<String> {
	defaults_get::<Vec<String>>("hiddenTags").unwrap_or_default()
}

pub fn deduplicate_chapters() -> bool {
	defaults_get::<bool>("deduplicateChapters").unwrap_or_default()
}

pub fn home_sections() -> Vec<String> {
	stored_list("homeSections", DEFAULT_HOME_SECTIONS)
}
