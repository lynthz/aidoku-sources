use crate::{
	api::{self, rsc_request},
	helpers::{extract_json_object, page_url},
	models::ReaderChapterInfo,
};
use aidoku::{
	Page, PageContent, Result,
	alloc::{Vec, format},
	helpers::uri::encode_uri_component,
	prelude::*,
};

pub fn pages(chapter_key: &str) -> Result<Vec<Page>> {
	let path = format!("/read/{}?_rsc", encode_uri_component(chapter_key));
	let rsc = api::parse_text(rsc_request(&path)?.send()?)?;
	let marker = format!("\"chapter\":{{\"id\":\"{chapter_key}\"");
	let json = extract_json_object(&rsc, &marker)
		.or_else(|| extract_json_object(&rsc, "\"chapter\":{\"id\":"))
		.ok_or_else(|| error!("Toonkotsu did not return chapter pages"))?;
	let info: ReaderChapterInfo = serde_json::from_str(json)
		.map_err(|_| error!("Toonkotsu returned unreadable chapter data"))?;
	if let Some(external) = info.external.filter(|url| !url.trim().is_empty()) {
		bail!("This chapter is only available externally: {external}");
	}
	let total = info.pages.unwrap_or_default();
	if total <= 0 {
		bail!("No pages found for this chapter");
	}
	Ok((0..total)
		.map(|index| Page {
			content: PageContent::url(page_url(chapter_key, index)),
			..Default::default()
		})
		.collect())
}
