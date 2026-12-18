//! The static HTML site (`spec/doc.md`, DC13-DC18): an overview page, one page per module, one per item, syntax-
//! highlighted source pages, a docs.rs-style sidebar on every page, cross-links from signatures and doc comments, and a
//! client-side search index.
//!
//! The pages are built as strings from the model and need no template files. The stylesheet and the search script are
//! compiled into the `carrot` binary (`assets/`) and copied into the output, so the site is self-contained: it makes
//! no request to any other server and works when opened from disk.

use crate::highlight;
use crate::markdown::{self, LinkRender, escape};
use crate::model::*;
use std::fmt::Write;

const CSS: &str = include_str!("assets/doc.css");
const LOGO: &str = include_str!("../../../assets/logo.svg");
const SEARCH_JS: &str = include_str!("assets/search.js");

/// The path of the stylesheet and the script inside the site.
pub const CSS_PATH: &str = "static/doc.css";
pub const SEARCH_PATH: &str = "static/search.js";
pub const INDEX_PATH: &str = "search-index.js";
/// The page that shows the package's `examples/` programs (DC28).
pub const EXAMPLES_PATH: &str = "examples.html";

/// The anchor of one example on the examples page.
fn example_anchor(name: &str) -> String {
    format!("example-{name}")
}

/// A generated file: its path inside the output directory and its text.
pub struct Page {
    pub path: String,
    pub text: String,
}

fn module_dir(path: &[String]) -> String {
    if path.is_empty() { String::new() } else { format!("{}/", path.join("/")) }
}

/// The path of a module's page, from the site root.
pub fn module_page(path: &[String]) -> String {
    format!("{}index.html", module_dir(path))
}

/// The path of a module's syntax-highlighted source page, from the site root.
pub fn source_page(path: &[String]) -> String {
    if path.is_empty() { "src/main.html".to_string() } else { format!("src/{}.html", path.join("/")) }
}

/// An item's page as it is named inside its module's directory.
fn item_file(kind: Kind, name: &str) -> String {
    format!("{}.{}.html", kind.slug(), name)
}

/// The path of an item's page, from the site root.
pub fn item_page(module: &[String], kind: Kind, name: &str) -> String {
    format!("{}{}", module_dir(module), item_file(kind, name))
}

/// `../` once per directory a page is below the root.
fn to_root(page_path: &str) -> String {
    "../".repeat(page_path.matches('/').count())
}

fn anchor(kind: MemberKind, name: &str) -> String {
    format!("{}.{}", kind.slug(), name)
}

/// Generates every file of the site.
pub fn render(api: &Api) -> Vec<Page> {
    let mut pages = Vec::new();
    let site = Site { api };
    pages.push(Page { path: "index.html".to_string(), text: site.overview() });
    for m in &api.modules {
        if !m.path.is_empty() {
            pages.push(Page { path: module_page(&m.path), text: site.module(m) });
        }
        pages.push(Page { path: source_page(&m.path), text: site.source(m) });
        for item in &m.items {
            pages.push(Page { path: item_page(&m.path, item.kind, &item.name), text: site.item(m, item) });
        }
    }
    if !api.examples.is_empty() {
        pages.push(Page { path: EXAMPLES_PATH.to_string(), text: site.examples() });
    }
    pages.push(Page { path: CSS_PATH.to_string(), text: CSS.to_string() });
    pages.push(Page { path: SEARCH_PATH.to_string(), text: SEARCH_JS.to_string() });
    pages.push(Page { path: INDEX_PATH.to_string(), text: search_index(api) });
    pages
}

struct Site<'a> {
    api: &'a Api,
}

/// Renders the intra-doc links of one doc comment, in order.
struct Links<'a> {
    api: &'a Api,
    root: &'a str,
    links: &'a [Link],
    next: usize,
}

impl LinkRender for Links<'_> {
    fn link(&mut self, text_html: String) -> String {
        let Some(link) = self.links.get(self.next) else { return text_html };
        self.next += 1;
        match &link.resolution {
            Resolution::Broken => format!("<span class=\"broken-link\">{text_html}</span>"),
            Resolution::Hidden => format!("<span class=\"hidden-link\">{text_html}</span>"),
            Resolution::External => format!("<span class=\"external-link\">{text_html}</span>"),
            res => match target_url(self.api, res) {
                Some(url) => format!("<a href=\"{}{}\">{}</a>", self.root, escape(&url), text_html),
                None => text_html,
            },
        }
    }
}

/// The page (and anchor) a resolved link leads to, from the site root.
fn target_url(api: &Api, res: &Resolution) -> Option<String> {
    match res {
        Resolution::Module(path) => api.module(path).map(|_| module_page(path)),
        Resolution::Item { module, name, member } => {
            let item = api.item(module, name)?;
            let page = item_page(module, item.kind, name);
            match member {
                None => Some(page),
                Some(m) => {
                    let found = item
                        .members
                        .iter()
                        .chain(&item.methods)
                        .chain(&item.extensions)
                        .chain(&item.operators)
                        .chain(item.implementations.iter().flat_map(|i| i.members.iter()))
                        .find(|x| &x.name == m)?;
                    Some(format!("{page}#{}", anchor(found.kind, &found.name)))
                }
            }
        }
        _ => None,
    }
}

/// Renders a doc comment's Markdown with its links resolved and Carrot code blocks syntax-highlighted.
fn doc_html(api: &Api, root: &str, doc: &Option<Doc>) -> String {
    let Some(doc) = doc else { return String::new() };
    let blocks = markdown::parse(&doc.text);
    let mut links = Links { api, root, links: &doc.links, next: 0 };
    let rendered = highlight::highlight_doc_code_blocks(&markdown::render_blocks(&blocks, &mut links));
    format!("<div class=\"docs\">\n{rendered}</div>\n")
}

/// Leaves bracketed non-URL links as plain text when rendering a standalone Markdown document such as `README.md`.
struct PlainLinks;

impl LinkRender for PlainLinks {
    fn link(&mut self, text_html: String) -> String {
        text_html
    }
}

/// Renders raw Markdown (such as a package's `README.md`) with Carrot code blocks syntax-highlighted.
fn readme_html(readme: &str) -> String {
    let blocks = markdown::parse(readme);
    let mut links = PlainLinks;
    let rendered = highlight::highlight_doc_code_blocks(&markdown::render_blocks(&blocks, &mut links));
    if rendered.is_empty() { String::new() } else { format!("<div class=\"docs\">\n{rendered}</div>\n") }
}

/// Renders a top-level (package / module / item) doc comment inside a rustdoc-style collapsible `<details open>`.
fn top_doc_html(api: &Api, root: &str, doc: &Option<Doc>) -> String {
    let inner = doc_html(api, root, doc);
    if inner.is_empty() {
        return String::new();
    }
    format!(
        "<details open class=\"toggle top-doc\">\n\
         <summary class=\"hideme\"><span>Expand description</span></summary>\n\
         {inner}</details>\n"
    )
}

/// Renders the package overview's top documentation: the root module's top-of-file docs and/or the package's
/// `README.md`, inside a single collapsible `<details open class="toggle top-doc">` block.
fn overview_doc_html(api: &Api, root_docs: &Option<Doc>) -> String {
    let mod_inner = doc_html(api, "", root_docs);
    let readme_inner = api.readme.as_deref().map(readme_html).unwrap_or_default();
    let inner = match (mod_inner.is_empty(), readme_inner.is_empty()) {
        (true, true) => return String::new(),
        (false, true) => mod_inner,
        (true, false) => readme_inner,
        (false, false) => format!("{mod_inner}<hr class=\"doc-divider\">\n{readme_inner}"),
    };
    format!(
        "<details open class=\"toggle top-doc\">\n\
         <summary class=\"hideme\"><span>Expand description</span></summary>\n\
         {inner}</details>\n"
    )
}

/// Extracts top-level headings (`#` / `##`, rendered as `h3` with `id="doc-..."`) from rendered doc HTML for the
/// sidebar `Sections` list.
fn doc_headings(rendered_doc_html: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = rendered_doc_html;
    while let Some(pos) = rest.find("<h3 id=\"doc-") {
        let after = &rest[pos + "<h3 id=\"".len()..];
        let Some(id_end) = after.find("\">") else { break };
        let id = &after[..id_end];
        let body = &after[id_end + 2..];
        let Some(close) = body.find("</h3>") else { break };
        let title = strip_tags(&body[..close]);
        if !title.is_empty() {
            out.push((id.to_string(), title));
        }
        rest = &body[close + 5..];
    }
    out
}

fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

/// The first sentence of a doc comment, without links, for lists.
fn summary_html(doc: &Option<Doc>) -> String {
    let Some(doc) = doc else { return String::new() };
    escape(&markdown::summary_text(&markdown::parse(&doc.text)))
}

/// The first line of an example's description, for the overview table and the search index.
fn example_summary_plain(e: &Example) -> String {
    let text = e.description().unwrap_or_default();
    text.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()).unwrap_or("").to_string()
}

fn summary_plain(doc: &Option<Doc>) -> String {
    doc.as_ref().map(|d| markdown::summary_text(&markdown::parse(&d.text))).unwrap_or_default()
}

/// The stacked icon + label action buttons on the right side of `.main-heading`, matching docs.rs / rustdoc.
fn toolbar_html(show_summary: bool) -> String {
    let summary_btn = if show_summary {
        "<button id=\"toggle-all\" type=\"button\" class=\"toolbar-btn\" title=\"Collapse or expand all sections\">\
         <svg viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" aria-hidden=\"true\"><path fill=\"currentColor\" d=\"M3.2 4.5 8 9.3l4.8-4.8 1.2 1.2L8 11.7 2 5.7zm0 4.5L8 13.8l4.8-4.8 1.2 1.2L8 16.2 2 10.2z\"/></svg>\
         <span>Summary</span></button>\n"
    } else {
        ""
    };
    format!(
        "<div class=\"heading-toolbar\">\n\
         <button id=\"search-toggle\" type=\"button\" class=\"toolbar-btn\" title=\"Search documentation (S or /)\">\
         <svg viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" aria-hidden=\"true\"><path fill=\"currentColor\" d=\"M11.5 7a4.5 4.5 0 1 1-9 0 4.5 4.5 0 0 1 9 0m-.82 4.74a6 6 0 1 1 1.06-1.06l3.04 3.04a.75.75 0 1 1-1.06 1.06z\"/></svg>\
         <span>Search</span></button>\n\
         <button id=\"settings-toggle\" type=\"button\" class=\"toolbar-btn\" title=\"Theme and display settings\" aria-expanded=\"false\">\
         <svg viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" aria-hidden=\"true\"><path fill=\"currentColor\" d=\"M9.1 1.2a1 1 0 0 0-2.2 0l-.2 1.3a5.5 5.5 0 0 0-1.3.7l-1.2-.5a1 1 0 0 0-1.1 1.9l.9.9a5.5 5.5 0 0 0 0 1.4l-.9.9a1 1 0 0 0 1.1 1.9l1.2-.5c.4.3.8.5 1.3.7l.2 1.3a1 1 0 0 0 2.2 0l.2-1.3c.5-.2.9-.4 1.3-.7l1.2.5a1 1 0 0 0 1.1-1.9l-.9-.9a5.5 5.5 0 0 0 0-1.4l.9-.9a1 1 0 0 0-1.1-1.9l-1.2.5a5.5 5.5 0 0 0-1.3-.7zM8 10.2a2.2 2.2 0 1 1 0-4.4 2.2 2.2 0 0 1 0 4.4\"/></svg>\
         <span>Settings</span></button>\n\
         <button id=\"help-toggle\" type=\"button\" class=\"toolbar-btn\" title=\"Keyboard shortcuts (?)\" aria-expanded=\"false\">\
         <svg viewBox=\"0 0 16 16\" width=\"16\" height=\"16\" aria-hidden=\"true\"><path fill=\"currentColor\" d=\"M8 1.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13M0 8a8 8 0 1 1 16 0A8 8 0 0 1 0 8m5.4-1.6c.1-1.2 1.2-2.1 2.7-2.1 1.5 0 2.6.9 2.6 2.1 0 .9-.5 1.5-1.4 2-.6.3-.8.6-.8 1.1v.3H7.1v-.4c0-.9.4-1.5 1.2-1.9.7-.3 1-.6 1-1.1 0-.6-.5-1-1.2-1-.8 0-1.3.4-1.4 1.1zm1.7 5.2a.9.9 0 1 1 1.8 0 .9.9 0 0 1-1.8 0\"/></svg>\
         <span>Help</span></button>\n\
         {summary_btn}</div>"
    )
}

fn copy_path_btn(path: &str) -> String {
    format!(
        "<button type=\"button\" class=\"copy-path\" data-path=\"{}\" title=\"Copy item path to clipboard\" aria-label=\"Copy path\">\
         <svg viewBox=\"0 0 16 16\" width=\"15\" height=\"15\" aria-hidden=\"true\"><path fill=\"currentColor\" d=\"M0 6.75C0 5.784.784 5 1.75 5h1.5a.75.75 0 0 1 0 1.5h-1.5a.25.25 0 0 0-.25.25v7.5c0 .138.112.25.25.25h7.5a.25.25 0 0 0 .25-.25v-1.5a.75.75 0 0 1 1.5 0v1.5A1.75 1.75 0 0 1 9.25 16h-7.5A1.75 1.75 0 0 1 0 14.25Z\"/><path fill=\"currentColor\" d=\"M5 1.75C5 .784 5.784 0 6.75 0h7.5C15.216 0 16 .784 16 1.75v7.5A1.75 1.75 0 0 1 14.25 11h-7.5A1.75 1.75 0 0 1 5 9.25Zm1.75-.25a.25.25 0 0 0-.25.25v7.5c0 .138.112.25.25.25h7.5a.25.25 0 0 0 .25-.25v-7.5a.25.25 0 0 0-.25-.25Z\"/></svg>\
         </button>",
        escape(path)
    )
}

impl Site<'_> {
    fn layout(
        &self,
        page_path: &str,
        title: &str,
        current: Option<&Module>,
        sidebar_extra: &str,
        body: &str,
        is_source_page: bool,
    ) -> String {
        let root = to_root(page_path);
        let pkg = escape(&self.api.package);
        let mut out = String::new();
        let _ = write!(
            out,
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <title>{} - {pkg}</title>\n<link rel=\"stylesheet\" href=\"{root}{CSS_PATH}\">\n\
             <script>(function(){{try{{var t=localStorage.getItem(\"carrot-doc-theme\");\
             if(t===\"light\"||t===\"dark\")document.documentElement.setAttribute(\"data-theme\",t);}}catch(e){{}}}})();</script>\n\
             </head>\n<body{}>\n",
            escape(title),
            if is_source_page { " class=\"src-page\"" } else { "" }
        );
        let _ = write!(
            out,
            "<header class=\"mobile-topbar\">\n\
             <button id=\"sidebar-toggle\" type=\"button\" class=\"icon-btn\" aria-label=\"Toggle navigation\" aria-expanded=\"false\">&#9776;</button>\n\
             <a class=\"package\" href=\"{root}index.html\">{pkg}</a>\n\
             </header>\n"
        );
        let _ = write!(
            out,
            "<nav class=\"sidebar\" id=\"sidebar\" aria-label=\"Documentation navigation\">\n\
             <div class=\"sidebar-header\">\n\
             <div class=\"carrot-logo\">{LOGO}</div>\n\
             <a class=\"package\" href=\"{root}index.html\">{pkg}</a>\n\
             <span class=\"package-label\">package</span>\n\
             </div>\n"
        );
        if !sidebar_extra.is_empty() {
            out.push_str(sidebar_extra);
        }
        if is_source_page {
            out.push_str("<div class=\"sidebar-section\">\n<h2>Files</h2>\n<ul class=\"modules\">\n");
            for m in &self.api.modules {
                let class = if current.is_some_and(|c| c.path == m.path) { " class=\"current\"" } else { "" };
                let _ = writeln!(
                    out,
                    "<li{class}><a class=\"item-kind-module\" href=\"{root}{}\">{}</a></li>",
                    source_page(&m.path),
                    escape(&m.file_path)
                );
            }
            out.push_str("</ul>\n</div>\n");
        } else {
            let _ = writeln!(out, "<div class=\"sidebar-section\">\n<h2 class=\"sidebar-group\">In package {pkg}</h2>");
            out.push_str("<h3>Modules</h3>\n<ul class=\"modules\">\n");
            for m in self.api.modules.iter().filter(|m| m.listed) {
                let name = m.display(&self.api.package);
                let class = if current.is_some_and(|c| c.path == m.path) { " class=\"current\"" } else { "" };
                let _ = writeln!(
                    out,
                    "<li{class}><a class=\"item-kind-module\" href=\"{root}{}\">{}</a></li>",
                    module_page(&m.path),
                    escape(&name)
                );
            }
            out.push_str("</ul>\n</div>\n");
            if !self.api.examples.is_empty() {
                let class = if page_path == EXAMPLES_PATH { " class=\"current\"" } else { "" };
                let _ = writeln!(
                    out,
                    "<div class=\"sidebar-section\">\n<h3>Examples</h3>\n<ul class=\"modules\">\n\
                     <li{class}><a class=\"item-kind-example\" href=\"{root}{EXAMPLES_PATH}\">All examples</a></li>\n</ul>\n</div>"
                );
            }
            if let Some(m) = current {
                let mut items: Vec<&Item> = m.items.iter().collect();
                if !items.is_empty() {
                    let _ = writeln!(
                        out,
                        "<div class=\"sidebar-section\">\n<h3>In {}</h3>\n<ul class=\"items\">",
                        escape(&m.display(&self.api.package))
                    );
                    items.sort_by(|a, b| (a.kind.order(), &a.name).cmp(&(b.kind.order(), &b.name)));
                    for i in items {
                        let _ = writeln!(
                            out,
                            "<li><a class=\"item-kind-{}\" href=\"{root}{}\">{}</a></li>",
                            i.kind.slug(),
                            item_page(&m.path, i.kind, &i.name),
                            escape(&i.name)
                        );
                    }
                    out.push_str("</ul>\n</div>\n");
                }
            }
        }
        let _ = write!(
            out,
            "</nav>\n<div class=\"main-wrap\">\n\
             <div class=\"search-drawer\" id=\"search-drawer\" hidden>\n\
             <div class=\"search-wrap\">\n\
             <input id=\"search\" type=\"search\" placeholder=\"Search items, modules, methods... (Esc to close)\" autocomplete=\"off\" aria-label=\"Search the documentation\">\n\
             <kbd class=\"search-hint\" aria-hidden=\"true\">S</kbd>\n\
             </div>\n\
             </div>\n\
             <div class=\"popover\" id=\"settings-popover\" hidden>\n\
             <h3>Settings</h3>\n\
             <div class=\"setting-row\">\n\
             <span>Theme</span>\n\
             <div class=\"theme-choices\">\n\
             <button type=\"button\" class=\"theme-choice\" data-set-theme=\"dark\">Dark</button>\n\
             <button type=\"button\" class=\"theme-choice\" data-set-theme=\"light\">Light</button>\n\
             <button type=\"button\" class=\"theme-choice\" data-set-theme=\"system\">System</button>\n\
             </div>\n\
             </div>\n\
             </div>\n\
             <div class=\"popover\" id=\"help-popover\" hidden>\n\
             <h3>Keyboard Shortcuts</h3>\n\
             <dl class=\"shortcuts\">\n\
             <dt><kbd>S</kbd> / <kbd>/</kbd></dt><dd>Focus search</dd>\n\
             <dt><kbd>?</kbd></dt><dd>Toggle this help</dd>\n\
             <dt><kbd>Esc</kbd></dt><dd>Close search or popovers</dd>\n\
             </dl>\n\
             </div>\n\
             <main>\n<div id=\"search-results\" hidden></div>\n<div id=\"content\">\n"
        );
        out.push_str(body);
        let _ = write!(
            out,
            "</div>\n</main>\n</div>\n<script>window.CARROT_DOC_ROOT = \"{root}\";</script>\n\
             <script src=\"{root}{INDEX_PATH}\"></script>\n<script src=\"{root}{SEARCH_PATH}\"></script>\n</body>\n</html>\n"
        );
        out
    }

    fn overview(&self) -> String {
        let api = self.api;
        let mut body = String::new();
        let mut sidebar_extra = String::new();
        // A one-file target has one module with no path: its page is the overview.
        if let Some(m) = api.module(&[]) {
            return self.module_body_page("index.html", m);
        }
        let root_mod = api.modules.iter().find(|m| m.is_root);
        let source_link = root_mod
            .map(|r| format!("<a class=\"src-link\" href=\"{}\">Source</a>", source_page(&r.path)))
            .unwrap_or_default();
        let _ = writeln!(
            body,
            "<div class=\"main-heading\">\n\
             <div class=\"heading-title\">\n\
             <div class=\"title-row\"><h1>Package <span class=\"name\">{}</span></h1>{}</div>\n\
             {source_link}\n\
             </div>\n\
             {}\n\
             </div>",
            escape(&api.package),
            copy_path_btn(&api.package),
            toolbar_html(true)
        );
        let root_docs = root_mod.and_then(|r| r.docs.clone());
        let rendered_docs = overview_doc_html(api, &root_docs);
        let headings = doc_headings(&rendered_docs);
        if !headings.is_empty() {
            sidebar_extra.push_str("<div class=\"sidebar-section\">\n<h2>Sections</h2>\n<ul class=\"sections\">\n");
            for (id, title) in &headings {
                let _ = writeln!(sidebar_extra, "<li><a href=\"#{}\">{}</a></li>", escape(id), escape(title));
            }
            sidebar_extra.push_str("</ul>\n</div>\n");
        }
        let has_reexports = root_mod.is_some_and(|r| !r.reexports.is_empty());
        sidebar_extra.push_str("<div class=\"sidebar-section\">\n<h2>Package Items</h2>\n<ul class=\"sections\">\n");
        if has_reexports {
            sidebar_extra.push_str("<li><a href=\"#reexports\">Re-exports</a></li>\n");
        }
        sidebar_extra.push_str("<li><a href=\"#modules\">Modules</a></li>\n");
        if !api.examples.is_empty() {
            sidebar_extra.push_str("<li><a href=\"#examples\">Examples</a></li>\n");
        }
        sidebar_extra.push_str("</ul>\n</div>\n");

        body.push_str(&rendered_docs);
        if let Some(root_m) = root_mod
            && !root_m.reexports.is_empty()
        {
            body.push_str("<h2 id=\"reexports\">Re-exports</h2>\n<table class=\"items\">\n");
            for r in &root_m.reexports {
                let shown = self.reexport_link("", r);
                let _ = writeln!(
                    body,
                    "<tr><td><code>use {shown}</code></td><td>as <code>{}</code></td></tr>",
                    escape(&r.name)
                );
            }
            body.push_str("</table>\n");
        }
        body.push_str("<h2 id=\"modules\">Modules</h2>\n<table class=\"items\">\n");
        for m in api.modules.iter().filter(|m| m.listed) {
            let _ = writeln!(
                body,
                "<tr><td><a class=\"item-kind-module\" href=\"{}\">{}</a></td><td>{}</td></tr>",
                module_page(&m.path),
                escape(&m.display(&api.package)),
                summary_html(&m.docs)
            );
        }
        body.push_str("</table>\n");
        if !api.examples.is_empty() {
            body.push_str("<h2 id=\"examples\">Examples</h2>\n<table class=\"items\">\n");
            for e in &api.examples {
                let _ = writeln!(
                    body,
                    "<tr><td><a class=\"item-kind-example\" href=\"{EXAMPLES_PATH}#{}\">{}</a></td><td>{}</td></tr>",
                    escape(&example_anchor(&e.name)),
                    escape(&e.name),
                    escape(&example_summary_plain(e))
                );
            }
            body.push_str("</table>\n");
        }
        self.layout("index.html", &api.package, None, &sidebar_extra, &body, false)
    }

    /// The examples page: one section per program under `examples/`, with its description and every source file.
    fn examples(&self) -> String {
        let api = self.api;
        let mut body = String::new();
        let _ = writeln!(
            body,
            "<div class=\"main-heading\">\n\
             <div class=\"heading-title\">\n\
             <div class=\"breadcrumb\"><a href=\"index.html\">{}</a></div>\n\
             <div class=\"title-row\"><h1><span class=\"kind\">Package</span> <span class=\"name\">Examples</span></h1></div>\n\
             </div>\n\
             {}\n\
             </div>",
            escape(&api.package),
            toolbar_html(false)
        );
        let mut sidebar_extra =
            String::from("<div class=\"sidebar-section\">\n<h2>Examples</h2>\n<ul class=\"sections\">\n");
        for e in &api.examples {
            let id = example_anchor(&e.name);
            let _ = writeln!(sidebar_extra, "<li><a href=\"#{}\">{}</a></li>", escape(&id), escape(&e.name));
            let _ = writeln!(body, "<h2 id=\"{}\">{}</h2>", escape(&id), escape(&e.name));
            if let Some(text) = e.description() {
                body.push_str(&readme_html(&text));
            }
            for f in &e.files {
                let _ = writeln!(
                    body,
                    "<h3 class=\"example-file\">{}</h3>\n<pre><code class=\"language-carrot\">{}</code></pre>",
                    escape(&f.path),
                    highlight::carrot(f.source.trim_end_matches(['\n', '\r']))
                );
            }
        }
        sidebar_extra.push_str("</ul>\n</div>\n");
        self.layout(EXAMPLES_PATH, "Examples", None, &sidebar_extra, &body, false)
    }

    fn reexport_link(&self, root: &str, r: &Reexport) -> String {
        let cls = match &r.target {
            Resolution::Module(_) => Some("item-kind-module"),
            Resolution::Item { module, name, .. } => self.api.item(module, name).map(|i| match i.kind {
                Kind::Struct => "item-kind-struct",
                Kind::Enum => "item-kind-enum",
                Kind::ErrorEnum => "item-kind-error",
                Kind::Interface => "item-kind-interface",
                Kind::Function => "item-kind-fn",
                Kind::ExternFunction => "item-kind-extern",
                Kind::TypeAlias => "item-kind-type",
                Kind::Constant => "item-kind-const",
                Kind::Annotation => "item-kind-annotation",
            }),
            _ => None,
        };
        match target_url(self.api, &r.target) {
            Some(url) => match cls {
                Some(c) => format!("<a class=\"{c}\" href=\"{root}{}\">{}</a>", escape(&url), escape(&r.path)),
                None => format!("<a href=\"{root}{}\">{}</a>", escape(&url), escape(&r.path)),
            },
            None => format!("<span class=\"external-link\">{}</span>", escape(&r.path)),
        }
    }

    fn module(&self, m: &Module) -> String {
        self.module_body_page(&module_page(&m.path), m)
    }

    fn module_body_page(&self, page_path: &str, m: &Module) -> String {
        let api = self.api;
        let root = to_root(page_path);
        let name = m.display(&api.package);
        let mut body = String::new();
        let mut sidebar_extra = String::new();
        let breadcrumb = if !m.path.is_empty() {
            format!("<div class=\"breadcrumb\"><a href=\"{root}index.html\">{}</a></div>\n", escape(&api.package))
        } else {
            String::new()
        };
        let copy_path =
            if m.path.is_empty() || m.is_root { api.package.clone() } else { format!("{}.{}", api.package, name) };
        let _ = writeln!(
            body,
            "<div class=\"main-heading\">\n\
             <div class=\"heading-title\">\n\
             {breadcrumb}<div class=\"title-row\"><h1><span class=\"kind\">{}</span> <span class=\"name\">{}</span></h1>{}</div>\n\
             <div class=\"heading-meta\"><a class=\"src-link\" href=\"{root}{}\">Source</a> <span class=\"source\">&middot; {}</span></div>\n\
             </div>\n\
             {}\n\
             </div>",
            if m.path.is_empty() { "package" } else { "module" },
            escape(&name),
            copy_path_btn(&copy_path),
            source_page(&m.path),
            escape(&m.file_path),
            toolbar_html(true)
        );
        let rendered_docs = top_doc_html(api, &root, &m.docs);
        let headings = doc_headings(&rendered_docs);
        body.push_str(&rendered_docs);

        let mut kinds: Vec<Kind> = m.items.iter().map(|i| i.kind).collect();
        kinds.sort_by_key(|k| k.order());
        kinds.dedup();
        if !m.path.is_empty() {
            let _ = writeln!(
                sidebar_extra,
                "<div class=\"sidebar-section\">\n<h2 class=\"sidebar-group\">Module {}</h2>\n</div>",
                escape(&name)
            );
        }
        if !headings.is_empty() {
            sidebar_extra.push_str("<div class=\"sidebar-section\">\n<h3>Sections</h3>\n<ul class=\"sections\">\n");
            for (id, title) in &headings {
                let _ = writeln!(sidebar_extra, "<li><a href=\"#{}\">{}</a></li>", escape(id), escape(title));
            }
            sidebar_extra.push_str("</ul>\n</div>\n");
        }
        if !kinds.is_empty() || !m.extensions.is_empty() || !m.reexports.is_empty() {
            sidebar_extra.push_str("<div class=\"sidebar-section\">\n<h3>Module Items</h3>\n<ul class=\"sections\">\n");
            for kind in &kinds {
                let _ = writeln!(sidebar_extra, "<li><a href=\"#{}\">{}</a></li>", kind.slug(), kind.plural());
            }
            if !m.extensions.is_empty() {
                sidebar_extra.push_str("<li><a href=\"#extensions\">Extension methods</a></li>\n");
            }
            if !m.reexports.is_empty() {
                sidebar_extra.push_str("<li><a href=\"#reexports\">Re-exports</a></li>\n");
            }
            sidebar_extra.push_str("</ul>\n</div>\n");
        }
        for kind in kinds {
            let _ = writeln!(body, "<h2 id=\"{}\">{}</h2>\n<table class=\"items\">", kind.slug(), kind.plural());
            let mut items: Vec<&Item> = m.items.iter().filter(|i| i.kind == kind).collect();
            items.sort_by(|a, b| a.name.cmp(&b.name));
            for i in items {
                let badge = if i.private { " <span class=\"badge\">private</span>" } else { "" };
                let _ = writeln!(
                    body,
                    "<tr><td><a class=\"item-kind-{}\" href=\"{}\">{}</a>{badge}</td><td>{}</td></tr>",
                    i.kind.slug(),
                    item_file(i.kind, &i.name),
                    escape(&i.name),
                    summary_html(&i.docs)
                );
            }
            body.push_str("</table>\n");
        }
        if !m.extensions.is_empty() {
            body.push_str("<h2 id=\"extensions\">Extension methods</h2>\n");
            for e in &m.extensions {
                body.push_str(&self.member_html(&root, e));
            }
        }
        if !m.reexports.is_empty() {
            body.push_str("<h2 id=\"reexports\">Re-exports</h2>\n<table class=\"items\">\n");
            for r in &m.reexports {
                let shown = match target_url(api, &r.target) {
                    Some(url) => format!("<a href=\"{root}{}\">{}</a>", escape(&url), escape(&r.path)),
                    None => format!("<span class=\"external-link\">{}</span>", escape(&r.path)),
                };
                let _ = writeln!(
                    body,
                    "<tr><td><code>use {shown}</code></td><td>as <code>{}</code></td></tr>",
                    escape(&r.name)
                );
            }
            body.push_str("</table>\n");
        }
        self.layout(page_path, &name, Some(m), &sidebar_extra, &body, false)
    }

    /// Generates a syntax-highlighted source page for a module, with clickable line numbers (`#L1`, ...).
    fn source(&self, m: &Module) -> String {
        let page_path = source_page(&m.path);
        let root = to_root(&page_path);
        let mod_name = m.display(&self.api.package);
        let mut body = String::new();
        let _ = writeln!(
            body,
            "<div class=\"main-heading\">\n\
             <div class=\"heading-title\">\n\
             <div class=\"breadcrumb\"><a href=\"{root}index.html\">{}</a><span class=\"sep\">.</span><a href=\"{root}{}\">{}</a></div>\n\
             <div class=\"title-row\"><h1><span class=\"kind\">Source</span> <span class=\"name\">{}</span></h1></div>\n\
             </div>\n\
             {}\n\
             </div>",
            escape(&self.api.package),
            module_page(&m.path),
            escape(&mod_name),
            escape(&m.file_path),
            toolbar_html(false)
        );
        body.push_str("<div class=\"src-wrap\">\n<div class=\"src-lines\">\n");
        let lines: Vec<&str> = m.source.split('\n').collect();
        for (idx, line) in lines.iter().enumerate() {
            let n = idx + 1;
            let clean = line.strip_suffix('\r').unwrap_or(line);
            let _ = writeln!(
                body,
                "<div class=\"src-line\" id=\"L{n}\"><a class=\"src-num\" href=\"#L{n}\">{n}</a><span class=\"src-code\">{}</span></div>",
                highlight::carrot(clean)
            );
        }
        body.push_str("</div>\n</div>\n");
        let sidebar_extra = format!(
            "<div class=\"sidebar-section\">\n<h2>Docs</h2>\n<ul class=\"sections\">\n\
             <li><a href=\"{root}{}\">Module {}</a></li>\n\
             </ul>\n</div>\n",
            module_page(&m.path),
            escape(&mod_name)
        );
        self.layout(&page_path, &m.file_path, Some(m), &sidebar_extra, &body, true)
    }

    /// A signature with the names of documented items linked.
    fn sig_html(&self, root: &str, module: Option<&Module>, signature: &str, skip: Option<&str>) -> String {
        let mut out = String::new();
        let chars: Vec<char> = signature.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c.is_ascii_alphabetic() || c == '_' {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let after_dot = start > 0 && chars[start - 1] == '.';
                match (!after_dot && skip != Some(word.as_str())).then(|| self.find_type(module, &word)).flatten() {
                    Some((m, item)) => {
                        let _ = write!(
                            out,
                            "<a class=\"item-kind-{}\" href=\"{root}{}\">{}</a>",
                            item.kind.slug(),
                            escape(&item_page(&m.path, item.kind, &item.name)),
                            escape(&word)
                        );
                    }
                    None => out.push_str(&escape(&word)),
                }
            } else {
                out.push_str(&escape(&c.to_string()));
                i += 1;
            }
        }
        out
    }

    /// The documented item a bare name in a signature stands for: one in the same module, else the only one with
    /// that name in the package. Only types and interfaces are linked, which keeps `a`, `x`, and `new` plain.
    fn find_type<'a>(&'a self, module: Option<&Module>, name: &str) -> Option<(&'a Module, &'a Item)> {
        let linkable = |i: &Item| {
            matches!(
                i.kind,
                Kind::Struct | Kind::Enum | Kind::ErrorEnum | Kind::Interface | Kind::TypeAlias | Kind::Annotation
            )
        };
        if let Some(cur) = module.and_then(|c| self.api.module(&c.path))
            && let Some(i) = cur.items.iter().find(|i| i.name == name && linkable(i))
        {
            return Some((cur, i));
        }
        let mut found = self
            .api
            .modules
            .iter()
            .flat_map(|m| m.items.iter().filter(|i| i.name == name && linkable(i)).map(move |i| (m, i)));
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }

    fn member_html(&self, root: &str, m: &Member) -> String {
        let mut out = String::new();
        let id = anchor(m.kind, &m.name);
        let has_body = m.docs.is_some() || m.origin.is_some();
        let mut head = String::new();
        if m.kind == MemberKind::Operator {
            let _ = write!(head, "<code class=\"operator\">{}</code> ", escape(&m.display));
        }
        let kind_badge = match m.kind {
            MemberKind::Required => " <span class=\"badge\">required</span>",
            MemberKind::Provided => " <span class=\"badge\">provided</span>",
            MemberKind::Extension => " <span class=\"badge\">extension</span>",
            _ => "",
        };
        let private = if m.private { " <span class=\"badge\">private</span>" } else { "" };
        let instance = m
            .instance
            .as_ref()
            .map_or(String::new(), |i| format!(" <span class=\"badge\">for <code>{}</code></span>", escape(i)));
        let sig_line = format!(
            "<a class=\"anchor\" href=\"#{}\" aria-label=\"Link to {}\">&#167;</a> {head}<code>{}</code>{kind_badge}{private}{instance}",
            escape(&id),
            escape(&m.name),
            self.sig_html(root, None, &m.signature, None)
        );
        if has_body {
            let _ = writeln!(out, "<details open class=\"member\" id=\"{}\">", escape(&id));
            let _ = writeln!(out, "<summary class=\"signature\">{sig_line}</summary>");
            if let Some(o) = &m.origin {
                let note = match &o.import {
                    Some(import) => format!(
                        "declared in module <code>{}</code>; import it with <code>{}</code>",
                        escape(&o.module),
                        escape(import)
                    ),
                    None => format!("declared in <code>{}</code>", escape(&o.module)),
                };
                let _ = writeln!(out, "<p class=\"origin\">{note}</p>");
            }
            out.push_str(&doc_html(self.api, root, &m.docs));
            out.push_str("</details>\n");
        } else {
            let _ = writeln!(out, "<div class=\"member\" id=\"{}\">", escape(&id));
            let _ = writeln!(out, "<div class=\"signature\">{sig_line}</div>");
            out.push_str("</div>\n");
        }
        out
    }

    fn item(&self, m: &Module, item: &Item) -> String {
        let api = self.api;
        let page_path = item_page(&m.path, item.kind, &item.name);
        let root = to_root(&page_path);
        let mut body = String::new();
        let mut sidebar_extra = String::new();
        let private = if item.private { " <span class=\"badge\">private</span>" } else { "" };
        let mod_name = m.display(&api.package);
        let module_link =
            format!("<a class=\"item-kind-module\" href=\"{root}{}\">{}</a>", module_page(&m.path), escape(&mod_name));
        let breadcrumb = if m.path.is_empty() {
            format!("<div class=\"breadcrumb\"><a href=\"{root}index.html\">{}</a></div>\n", escape(&api.package))
        } else {
            format!(
                "<div class=\"breadcrumb\"><a href=\"{root}index.html\">{}</a><span class=\"sep\">.</span>{module_link}</div>\n",
                escape(&api.package)
            )
        };
        let line_count = m.source.split('\n').count() as u32;
        let src_href = if item.line >= 1 && item.line <= line_count {
            format!("{root}{}#L{}", source_page(&m.path), item.line)
        } else {
            format!("{root}{}", source_page(&m.path))
        };
        let copy_path = if m.path.is_empty() || m.is_root {
            format!("{}.{}", api.package, item.name)
        } else {
            format!("{}.{}.{}", api.package, mod_name, item.name)
        };
        let _ = writeln!(
            body,
            "<div class=\"main-heading\">\n\
             <div class=\"heading-title\">\n\
             {breadcrumb}<div class=\"title-row\"><h1><span class=\"kind\">{}</span> <span class=\"name item-kind-{}\">{}</span>{private}</h1>{}</div>\n\
             <div class=\"heading-meta\"><a class=\"src-link\" href=\"{src_href}\">Source</a> <span class=\"source\">&middot; in {module_link} &middot; {}:{}</span></div>\n\
             </div>\n\
             {}\n\
             </div>",
            item.kind.label(),
            item.kind.slug(),
            escape(&item.name),
            copy_path_btn(&copy_path),
            escape(&m.file_path),
            item.line,
            toolbar_html(true)
        );
        let _ = writeln!(
            body,
            "<pre class=\"signature item-decl\"><code>{}</code></pre>",
            self.sig_html(&root, Some(m), &item.signature, Some(&item.name))
        );
        let rendered_docs = top_doc_html(api, &root, &item.docs);
        let headings = doc_headings(&rendered_docs);
        body.push_str(&rendered_docs);
        if !item.reexported_by.is_empty() {
            let list: Vec<String> = item.reexported_by.iter().map(|n| format!("<code>{}</code>", escape(n))).collect();
            let _ = writeln!(body, "<p class=\"origin\">Re-exported by {}.</p>", list.join(", "));
        }
        let fields: Vec<Member> = item.members.iter().filter(|x| x.kind == MemberKind::Field).cloned().collect();
        let variants: Vec<Member> = item.members.iter().filter(|x| x.kind == MemberKind::Variant).cloned().collect();
        let required: Vec<Member> = if item.kind == Kind::Interface {
            item.methods.iter().filter(|x| x.kind == MemberKind::Required).cloned().collect()
        } else {
            Vec::new()
        };
        let provided: Vec<Member> = if item.kind == Kind::Interface {
            item.methods.iter().filter(|x| x.kind == MemberKind::Provided).cloned().collect()
        } else {
            Vec::new()
        };

        let _ = writeln!(
            sidebar_extra,
            "<div class=\"sidebar-section\">\n<h2 class=\"sidebar-group\">{} {}</h2>\n</div>",
            item.kind.label(),
            escape(&item.name)
        );
        if !headings.is_empty() {
            sidebar_extra.push_str("<div class=\"sidebar-section\">\n<h3>Sections</h3>\n<ul class=\"sections\">\n");
            for (id, title) in &headings {
                let _ = writeln!(sidebar_extra, "<li><a href=\"#{}\">{}</a></li>", escape(id), escape(title));
            }
            sidebar_extra.push_str("</ul>\n</div>\n");
        }
        let mut push_sidebar_group = |id: &str, title: &str, members: &[Member]| {
            if members.is_empty() {
                return;
            }
            let _ = writeln!(
                sidebar_extra,
                "<div class=\"sidebar-section\">\n<h3><a href=\"#{id}\">{title}</a></h3>\n<ul class=\"sections\">"
            );
            for mem in members {
                let _ = writeln!(
                    sidebar_extra,
                    "<li><a href=\"#{}\">{}</a></li>",
                    escape(&anchor(mem.kind, &mem.name)),
                    escape(&mem.display)
                );
            }
            sidebar_extra.push_str("</ul>\n</div>\n");
        };
        push_sidebar_group("fields", "Fields", &fields);
        push_sidebar_group("variants", "Variants", &variants);
        if item.kind == Kind::Interface {
            push_sidebar_group("required", "Required methods", &required);
            push_sidebar_group("provided", "Provided methods", &provided);
        } else {
            push_sidebar_group("methods", "Methods", &item.methods);
        }
        push_sidebar_group("operators", "Operators", &item.operators);
        push_sidebar_group("extensions", "Extension methods", &item.extensions);
        if !item.implementations.is_empty() {
            sidebar_extra.push_str(
                "<div class=\"sidebar-section\">\n<h3><a href=\"#implements\">Implements</a></h3>\n<ul class=\"sections\">\n",
            );
            for imp in &item.implementations {
                let _ = writeln!(
                    sidebar_extra,
                    "<li><a href=\"#impl.{}\">{}</a></li>",
                    escape(&imp.interface),
                    escape(&imp.interface)
                );
            }
            sidebar_extra.push_str("</ul>\n</div>\n");
        }

        let section = |body: &mut String, id: &str, title: &str, members: &[Member]| {
            if members.is_empty() {
                return;
            }
            let _ = writeln!(body, "<h2 id=\"{id}\">{title}</h2>");
            for mem in members {
                body.push_str(&self.member_html(&root, mem));
            }
        };
        section(&mut body, "fields", "Fields", &fields);
        section(&mut body, "variants", "Variants", &variants);
        if item.kind == Kind::Interface {
            section(&mut body, "required", "Required methods", &required);
            section(&mut body, "provided", "Provided methods", &provided);
        } else {
            section(&mut body, "methods", "Methods", &item.methods);
        }
        section(&mut body, "operators", "Operators", &item.operators);
        section(&mut body, "extensions", "Extension methods", &item.extensions);
        if !item.implementations.is_empty() {
            body.push_str("<h2 id=\"implements\">Implements</h2>\n");
            for imp in &item.implementations {
                let name = match imp.target.as_ref().and_then(|t| target_url(api, t)) {
                    Some(url) => format!(
                        "<a class=\"item-kind-interface\" href=\"{root}{}\">{}</a>",
                        escape(&url),
                        escape(&imp.interface)
                    ),
                    None => escape(&imp.interface),
                };
                let derived = if imp.derived { " <span class=\"badge\">derived</span>" } else { "" };
                let instance = imp
                    .instance
                    .as_ref()
                    .map_or(String::new(), |i| format!(" <span class=\"badge\">for <code>{}</code></span>", escape(i)));
                let wh = if imp.where_clause.is_empty() {
                    String::new()
                } else {
                    format!(" <code>{}</code>", escape(&imp.where_clause))
                };
                if imp.members.is_empty() {
                    let _ = writeln!(
                        body,
                        "<div class=\"impl\" id=\"impl.{}\"><div class=\"signature\"><a class=\"anchor\" href=\"#impl.{}\" aria-label=\"Link to impl {}\">&#167;</a> <code>{name}</code>{derived}{instance}{wh}</div></div>",
                        escape(&imp.interface),
                        escape(&imp.interface),
                        escape(&imp.interface)
                    );
                } else {
                    let _ = writeln!(
                        body,
                        "<details open class=\"impl\" id=\"impl.{}\"><summary class=\"signature\"><a class=\"anchor\" href=\"#impl.{}\" aria-label=\"Link to impl {}\">&#167;</a> <code>{name}</code>{derived}{instance}{wh}</summary>\n<div class=\"impl-items\">",
                        escape(&imp.interface),
                        escape(&imp.interface),
                        escape(&imp.interface)
                    );
                    for mem in &imp.members {
                        body.push_str(&self.member_html(&root, mem));
                    }
                    body.push_str("</div>\n</details>\n");
                }
            }
        }
        self.layout(&page_path, &item.name, Some(m), &sidebar_extra, &body, false)
    }
}

fn search_prefix(module: &Module, package: &str) -> String {
    if !module.listed {
        format!("{package}.")
    } else if module.path.is_empty() {
        String::new()
    } else {
        format!("{}.", module.display(package))
    }
}

/// The search index: a script that sets one global, so the site works from `file://` (a `fetch` of a JSON file would
/// be blocked there).
fn search_index(api: &Api) -> String {
    let mut entries: Vec<String> = Vec::new();
    let push = |entries: &mut Vec<String>, name: &str, path: &str, kind: &str, url: &str, desc: &str| {
        entries.push(format!(
            "{{\"n\":{},\"p\":{},\"k\":{},\"u\":{},\"d\":{}}}",
            js(name),
            js(path),
            js(kind),
            js(url),
            js(desc)
        ));
    };
    for m in &api.modules {
        let mname = m.display(&api.package);
        if m.listed && !m.path.is_empty() {
            let last = m.path.last().map_or("", String::as_str);
            push(&mut entries, last, &mname, "module", &module_page(&m.path), &summary_plain(&m.docs));
        }
        let prefix = search_prefix(m, &api.package);
        for e in &m.extensions {
            let url = format!("{}#{}", module_page(&m.path), anchor(e.kind, &e.name));
            push(
                &mut entries,
                &e.name,
                &format!("{prefix}{}", e.name),
                "extension method",
                &url,
                &summary_plain(&e.docs),
            );
        }
        for item in &m.items {
            let url = item_page(&m.path, item.kind, &item.name);
            let path = format!("{prefix}{}", item.name);
            push(&mut entries, &item.name, &path, item.kind.label(), &url, &summary_plain(&item.docs));
            for mem in item
                .members
                .iter()
                .chain(&item.methods)
                .chain(&item.operators)
                .chain(&item.extensions)
                .chain(item.implementations.iter().flat_map(|i| i.members.iter()))
            {
                let murl = format!("{url}#{}", anchor(mem.kind, &mem.name));
                push(
                    &mut entries,
                    &mem.name,
                    &format!("{path}.{}", mem.name),
                    mem.kind.label(),
                    &murl,
                    &summary_plain(&mem.docs),
                );
            }
        }
    }
    for root in api.modules.iter().filter(|module| module.is_root) {
        for reexport in &root.reexports {
            let path = format!("{}.{}", api.package, reexport.name);
            let Some(url) = target_url(api, &reexport.target) else { continue };
            let (kind, docs) = match &reexport.target {
                Resolution::Module(target) => {
                    let Some(module) = api.module(target) else { continue };
                    if module.listed && module.display(&api.package) == path {
                        continue;
                    }
                    ("module", &module.docs)
                }
                Resolution::Item { module, name, member: None } => {
                    let (Some(owner), Some(item)) = (api.module(module), api.item(module, name)) else { continue };
                    if format!("{}{name}", search_prefix(owner, &api.package)) == path {
                        continue;
                    }
                    (item.kind.label(), &item.docs)
                }
                _ => continue,
            };
            push(&mut entries, &reexport.name, &path, kind, &url, &summary_plain(docs));
        }
    }
    for e in &api.examples {
        push(
            &mut entries,
            &e.name,
            &format!("examples.{}", e.name),
            "example",
            &format!("{EXAMPLES_PATH}#{}", example_anchor(&e.name)),
            &example_summary_plain(e),
        );
    }
    format!("window.CARROT_DOC_INDEX = [\n{}\n];\n", entries.join(",\n"))
}

/// A JavaScript (and JSON) string literal. `<` is escaped so the text cannot close a `<script>` element.
fn js(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
