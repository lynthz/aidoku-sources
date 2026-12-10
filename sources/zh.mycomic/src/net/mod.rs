use crate::BASE_URL;
use aidoku::{
	FilterValue, Result,
	alloc::{String, string::ToString as _},
	error,
	helpers::uri::encode_uri,
	imports::{
		html::{Document, Html},
		net::Request,
	},
	prelude::*,
};
use core::fmt::{Display, Formatter, Result as FmtResult};

fn is_antibot_html(html: &str) -> bool {
	html.contains("<title>Just a moment...</title>")
		|| html.contains("Attention Required! | Cloudflare")
		|| html.contains("window._cf_chl_opt")
		|| html.contains("__cf_chl_")
		|| html.contains("/cdn-cgi/challenge-platform/")
		|| html.contains("id=\"cf-error-details\"")
		|| html.contains("cf-turnstile")
		|| html.contains("Enable JavaScript and cookies to continue")
		|| html.contains("Sorry, you have been blocked")
}

const GENRE_OPTIONS: &[&str] = &[
	"所有", "魔幻", "魔法", "熱血", "冒險", "懸疑", "偵探", "愛情", "戀愛", "校園", "搞笑", "四格",
	"科幻", "神鬼", "舞蹈", "音樂", "百合", "後宮", "機戰", "格鬥", "恐怖", "萌系", "武俠", "社會",
	"歷史", "耽美", "勵志", "職場", "生活", "治癒", "偽娘", "黑道", "戰爭", "競技", "體育", "美食",
	"腐女", "宅男", "推理", "雜誌",
];

const GENRE_IDS: &[&str] = &[
	"",
	"mohuan",
	"mofa",
	"rexue",
	"maoxian",
	"xuanyi",
	"zhentan",
	"aiqing",
	"lianai",
	"xiaoyuan",
	"gaoxiao",
	"sige",
	"kehuan",
	"shengui",
	"wudao",
	"yinyue",
	"baihe",
	"hougong",
	"jizhan",
	"gedou",
	"kongbu",
	"mengxi",
	"wuxia",
	"shehui",
	"lishi",
	"danmei",
	"lizhi",
	"zhichang",
	"shenghuo",
	"zhiyu",
	"weiniang",
	"heidao",
	"zhanzheng",
	"jingji",
	"tiyu",
	"meishi",
	"funv",
	"zhainan",
	"tuili",
	"zazhi",
];

#[derive(Clone)]
pub enum Url {
	Filter {
		tag: String,
		country: String,
		audience: String,
		year: String,
		end: String,
		sort: String,
		page: i32,
	},
	Search {
		query: String,
		page: i32,
	},
	Author {
		author: String,
	},
	Manga {
		id: String,
	},
	Chapter {
		chapter_id: String,
	},
}

impl Url {
	pub fn request(&self) -> Result<Request> {
		let url = self.to_string();
		let mut request = Request::get(url)?.header("Origin", BASE_URL);

		// Add special referer for search requests
		if let Url::Search { .. } = self {
			request = request.header("Referer", &format!("{}/comics", BASE_URL));
		}

		Ok(request)
	}

	pub fn allows_empty_results(&self) -> bool {
		match self {
			Self::Search { .. } | Self::Author { .. } => true,
			Self::Filter {
				tag,
				country,
				audience,
				year,
				end,
				sort,
				page,
			} => {
				*page > 1
					|| !tag.is_empty()
					|| !country.is_empty()
					|| !audience.is_empty()
					|| !year.is_empty()
					|| !end.is_empty()
					|| !sort.is_empty()
			}
			Self::Manga { .. } | Self::Chapter { .. } => false,
		}
	}

	pub fn html(&self) -> Result<Document> {
		let response = self.request()?.send()?;
		if response
			.get_header("cf-mitigated")
			.is_some_and(|value| value.eq_ignore_ascii_case("challenge"))
		{
			bail!("Blocked by anti-bot protection, please try again later");
		}

		let status = response.status_code();
		let body = response.get_string();
		if let Ok(ref text) = body
			&& is_antibot_html(text)
		{
			bail!("Blocked by anti-bot protection, please try again later");
		}

		if status == 429 {
			if let Some(retry_after) = response.get_header("Retry-After") {
				bail!(
					"Rate limited (HTTP 429). Please wait {} seconds before trying again",
					retry_after
				);
			}
			bail!("Rate limited (HTTP 429), please try again later");
		}

		if status == 403 {
			bail!("Blocked by anti-bot protection (HTTP 403), please try again later");
		}

		if !(200..300).contains(&status) {
			bail!("HTTP error: {}", status);
		}

		let html = body?;
		let base_url = response.get_url().unwrap_or_else(|| self.to_string());
		Html::parse_with_url(html, base_url).map_err(|_| error!("Failed to parse HTML"))
	}

	pub fn from_query_or_filters(
		query: Option<&str>,
		page: i32,
		filters: &[FilterValue],
	) -> Result<Self> {
		if let Some(q) = query {
			return Ok(Self::Search {
				query: encode_uri(q),
				page,
			});
		}

		let mut tag = String::new();
		let mut country = String::new();
		let mut audience = String::new();
		let mut year = String::new();
		let mut end = String::new();
		let mut sort = String::new();

		for filter in filters {
			match filter {
				FilterValue::Text { id, value } => match id.as_str() {
					"author" => {
						// Author search: /comics?filter[author]=encoded_value
						return Ok(Self::Author {
							author: encode_uri(value),
						});
					}
					_ => {
						// Title search
						return Ok(Self::Search {
							query: encode_uri(value),
							page,
						});
					}
				},
				FilterValue::Select { id, value } => match id.as_str() {
					"地区" => country = value.clone(),
					"受众" => audience = value.clone(),
					"年份" => year = value.clone(),
					"进度" => end = value.clone(),
					"类型" => tag = value.clone(),
					"genre" => {
						if let Some(index) = GENRE_OPTIONS
							.iter()
							.position(|&option| option == value.as_str())
							&& let Some(id) = GENRE_IDS.get(index)
						{
							tag = id.to_string();
						}
					}
					_ => {}
				},
				FilterValue::Sort {
					id,
					index,
					ascending,
				} if id.as_str() == "排序" => {
					let sorts = ["", "update", "views"];
					if let Some(s) = sorts.get(*index as usize) {
						sort = s.to_string();
						if !sort.is_empty() && !*ascending {
							sort = format!("-{}", sort);
						}
					}
				}
				_ => {}
			}
		}

		Ok(Self::Filter {
			tag,
			country,
			audience,
			year,
			end,
			sort,
			page,
		})
	}

	pub fn manga(id: impl Into<String>) -> Self {
		Self::Manga { id: id.into() }
	}

	pub fn chapter(chapter_id: impl Into<String>) -> Self {
		Self::Chapter {
			chapter_id: chapter_id.into(),
		}
	}
}

impl Display for Url {
	fn fmt(&self, f: &mut Formatter<'_>) -> FmtResult {
		match self {
			Url::Filter {
				tag,
				country,
				audience,
				year,
				end,
				sort,
				page,
			} => {
				write!(
					f,
					"{}/comics?filter[tag]={}&filter[country]={}&filter[audience]={}&filter[year]={}&filter[end]={}&sort={}&page={}",
					BASE_URL, tag, country, audience, year, end, sort, page
				)
			}
			Url::Search { query, page } => {
				write!(f, "{}/comics?q={}&page={}", BASE_URL, query, page)
			}
			Url::Author { author } => {
				write!(f, "{}/comics?filter[author]={}", BASE_URL, author)
			}
			Url::Manga { id } => {
				write!(f, "{}/comics/{}", BASE_URL, id)
			}
			Url::Chapter { chapter_id } => {
				write!(f, "{}/chapters/{}", BASE_URL, chapter_id)
			}
		}
	}
}
