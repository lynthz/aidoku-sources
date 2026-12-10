use crate::{
	Toonkotsu,
	api::{self, rsc_request},
	helpers::extract_json_array,
	models::BrowseTag,
	settings,
};
use aidoku::{
	DynamicFilters, DynamicSettings, Filter, GroupSetting, MultiSelectFilter, MultiSelectSetting,
	Result, Setting,
	alloc::{String, Vec, vec},
	prelude::*,
};

/// The site's tag groups, which all filter `tags` / `without` on `/api/browse`.
pub const GROUPS: &[(&str, &str)] = &[
	("genres", "Genres"),
	("themes", "Themes"),
	("content", "Content"),
	("format", "Format"),
];

fn group_index(group: Option<&str>) -> usize {
	match group {
		Some("theme") => 1,
		Some("content") => 2,
		Some("format") => 3,
		_ => 0,
	}
}

/// Fetches the site's browse tag list, omitting explicit `content` tags (and `Hentai`/`Smut`)
/// unless pornographic titles are enabled.
fn listed_tags() -> Result<Vec<BrowseTag>> {
	let rsc = api::parse_text(rsc_request("/browse?_rsc")?.send()?)?;
	let array = extract_json_array(&rsc, "\"tags\":[")
		.ok_or_else(|| error!("Toonkotsu did not return browse tags"))?;
	let tags: Vec<BrowseTag> = serde_json::from_str(array)
		.map_err(|_| error!("Toonkotsu returned unreadable browse tags"))?;
	let allow_pornographic = settings::content_ratings()
		.iter()
		.any(|rating| rating == "pornographic");
	Ok(tags
		.into_iter()
		.filter(|tag| {
			if allow_pornographic {
				true
			} else {
				tag.group.as_deref() != Some("content")
					&& tag.name != "Hentai"
					&& tag.name != "Smut"
			}
		})
		.collect())
}

impl DynamicFilters for Toonkotsu {
	fn get_dynamic_filters(&self) -> Result<Vec<Filter>> {
		let mut grouped: Vec<Vec<String>> = vec![Vec::new(); GROUPS.len()];
		for tag in listed_tags()? {
			grouped[group_index(tag.group.as_deref())].push(tag.name);
		}

		Ok(GROUPS
			.iter()
			.zip(grouped)
			.filter(|(_, options)| !options.is_empty())
			.map(|((id, title), mut options)| {
				options.sort();
				MultiSelectFilter {
					id: (*id).into(),
					title: Some((*title).into()),
					is_genre: true,
					uses_tag_style: true,
					can_exclude: true,
					options: options.into_iter().map(Into::into).collect(),
					..Default::default()
				}
				.into()
			})
			.collect())
	}
}

/// Hidden tags are populated from the site's tag list.
impl DynamicSettings for Toonkotsu {
	fn get_dynamic_settings(&self) -> Result<Vec<Setting>> {
		let mut tags: Vec<String> = listed_tags()?.into_iter().map(|tag| tag.name).collect();
		tags.sort();
		Ok(vec![
			GroupSetting {
				title: "Exclusions".into(),
				footer: Some(
					"Titles carrying any of these are left out of Discover, listings and search, \
					 unless a search asks for the tag."
						.into(),
				),
				items: vec![
					MultiSelectSetting {
						key: "hiddenTags".into(),
						title: "Hidden Tags".into(),
						values: tags.into_iter().map(Into::into).collect(),
						refreshes: Some(vec!["content".into()]),
						..Default::default()
					}
					.into(),
				],
				..Default::default()
			}
			.into(),
		])
	}
}
