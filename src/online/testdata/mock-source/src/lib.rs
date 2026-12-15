#![no_std]
use aidoku::{
	alloc::{String, Vec},
	imports::{defaults::defaults_get, net::Request},
	prelude::*,
	Chapter, FilterValue, Listing, ListingProvider, Manga, MangaPageResult, Page, PageContent,
	Result, Source, Viewer,
};

struct Mock;

fn base() -> String {
	defaults_get::<String>("url").unwrap_or_default()
}

fn list(url: String) -> Result<MangaPageResult> {
	let doc = Request::get(url)?.html()?;
	let mut entries = Vec::new();
	if let Some(items) = doc.select("a.m") {
		for item in items {
			entries.push(Manga {
				key: item.attr("data-key").unwrap_or_default(),
				title: item.text().unwrap_or_default(),
				cover: item.attr("abs:data-cover"),
				..Default::default()
			});
		}
	}
	Ok(MangaPageResult { entries, has_next_page: doc.select_first("a.next").is_some() })
}

impl Source for Mock {
	fn new() -> Self {
		Self
	}

	fn get_search_manga_list(&self, query: Option<String>, page: i32, _f: Vec<FilterValue>) -> Result<MangaPageResult> {
		list(format!("{}/search?q={}&page={page}", base(), query.unwrap_or_default()))
	}

	fn get_manga_update(&self, mut manga: Manga, details: bool, chapters: bool) -> Result<Manga> {
		let doc = Request::get(format!("{}/m/{}", base(), manga.key))?.html()?;
		if details {
			manga.description = doc.select_first("p.desc").and_then(|e| e.text());
			manga.authors = doc.select_first("span.author").and_then(|e| e.text()).map(|a| aidoku::alloc::vec![a]);
			manga.viewer = Viewer::RightToLeft;
		}
		if chapters {
			let mut list = Vec::new();
			if let Some(items) = doc.select("li.c") {
				for item in items {
					list.push(Chapter {
						key: item.attr("data-key").unwrap_or_default(),
						title: item.text(),
						chapter_number: item.attr("data-num").and_then(|n| n.parse().ok()),
						language: Some("en".into()),
						..Default::default()
					});
				}
			}
			manga.chapters = Some(list);
		}
		Ok(manga)
	}

	fn get_page_list(&self, _manga: Manga, chapter: Chapter) -> Result<Vec<Page>> {
		let doc = Request::get(format!("{}/c/{}", base(), chapter.key))?.html()?;
		let mut pages = Vec::new();
		if let Some(items) = doc.select("img.p") {
			for item in items {
				pages.push(Page {
					content: PageContent::url(item.attr("abs:src").unwrap_or_default()),
					..Default::default()
				});
			}
		}
		Ok(pages)
	}
}

impl ListingProvider for Mock {
	fn get_manga_list(&self, _listing: Listing, page: i32) -> Result<MangaPageResult> {
		list(format!("{}/popular?page={page}", base()))
	}
}

register_source!(Mock, ListingProvider);
