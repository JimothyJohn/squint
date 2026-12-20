//! The docs site `squint serve` carries at `/docs/`, black-box over HTTP, and
//! the `scripts/site.sh --check` staleness gate.
//!
//! Contract (coordinator brief, README "Docs site"):
//! * `/docs/` and `/docs/index.html` are the same 200 HTML page; `/docs`
//!   redirects (3xx) to `/docs/`.
//! * Eight pages (index, how, exact, use, record, embedded, measured,
//!   glossary) at `/docs/<name>.html`, 200 text/html; `assets/site.css` is
//!   text/css; `assets/label.jpg` is image/jpeg and a real JPEG.
//! * Every page has the same navbar linking all eight pages and marks exactly
//!   its own entry `aria-current="page"`.
//! * Every relative link, `#fragment`, stylesheet and image reference
//!   resolves (target served, fragment id present in the target).
//! * Nothing outside the site is reachable under `/docs/`; non-GET methods are
//!   refused; `/` links to `/docs/`.
//! * `scripts/site.sh --check` exits 0 on a clean tree and non-zero when a
//!   `docs/src` source changed without re-assembling (run on a temp copy).

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::*;

const PAGES: [&str; 8] = [
    "index", "how", "exact", "use", "record", "embedded", "measured", "glossary",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

/// A server on a blank still feed, its temp dir as working directory.
fn start(tag: &str) -> (TempDir, Server) {
    let dir = TempDir::new(tag);
    save(&blank_image(), &dir.join("feed.png"));
    let port = free_port();
    let server = Server::start(
        &["--image", "feed.png", "--out", "scans.jsonl"],
        dir.path(),
        port,
    );
    (dir, server)
}

/// Values of `attr="…"` / `attr='…'` in `html`, in order.
fn attrs(html: &str, attr: &str) -> Vec<String> {
    let mut out = Vec::new();
    for quote in ['"', '\''] {
        let pat = format!("{attr}={quote}");
        let mut rest = html;
        while let Some(i) = rest.find(&pat) {
            // Only a whole attribute name: preceded by whitespace.
            let before = rest[..i].chars().last();
            let after = &rest[i + pat.len()..];
            if let Some(j) = after.find(quote) {
                if before.is_some_and(char::is_whitespace) {
                    out.push(after[..j].to_string());
                }
                rest = &after[j..];
            } else {
                break;
            }
        }
    }
    out
}

/// `url(...)` references in a stylesheet.
fn css_urls(css: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = css;
    while let Some(i) = rest.find("url(") {
        let after = &rest[i + 4..];
        let Some(j) = after.find(')') else { break };
        let u = after[..j]
            .trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .to_string();
        if !u.starts_with("data:") {
            out.push(u);
        }
        rest = &after[j..];
    }
    out
}

fn is_external(href: &str) -> bool {
    let h = href.to_ascii_lowercase();
    h.starts_with("http:")
        || h.starts_with("https:")
        || h.starts_with("mailto:")
        || h.starts_with("//")
}

/// Resolves `href` against the page at `base` (an absolute path). Returns
/// (path, fragment); `path` is normalised (no `.`/`..` segments).
fn resolve(base: &str, href: &str) -> (String, Option<String>) {
    let (before_frag, frag) = match href.split_once('#') {
        Some((a, f)) => (a, Some(f.to_string())),
        None => (href, None),
    };
    let target = before_frag.split('?').next().unwrap_or("");
    if target.is_empty() {
        return (base.to_string(), frag);
    }
    let joined = if target.starts_with('/') {
        target.to_string()
    } else {
        let dir = &base[..base.rfind('/').map(|i| i + 1).unwrap_or(0)];
        format!("{dir}{target}")
    };
    let trailing = joined.ends_with('/');
    let mut segs: Vec<&str> = Vec::new();
    for s in joined.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    let mut path = format!("/{}", segs.join("/"));
    if trailing && path != "/" {
        path.push('/');
    }
    (path, frag)
}

#[test]
fn docs_index_and_root_are_the_same_page() {
    let (_d, s) = start("docs-index");
    let a = s.get("/docs/");
    let b = s.get("/docs/index.html");
    for (p, r) in [("/docs/", &a), ("/docs/index.html", &b)] {
        assert_eq!(r.status, 200, "{p}: {}", r.text());
        assert!(
            r.header("content-type")
                .is_some_and(|c| c.starts_with("text/html")),
            "{p}: {:?}",
            r.headers
        );
    }
    assert_eq!(a.body, b.body, "/docs/ and /docs/index.html differ");
}

#[test]
fn docs_without_slash_redirects_to_docs_slash() {
    let (_d, s) = start("docs-redirect");
    let r = s.get("/docs");
    assert!(
        (300..400).contains(&r.status),
        "GET /docs: {} {:?}",
        r.status,
        r.headers
    );
    let loc = r
        .header("location")
        .unwrap_or_else(|| panic!("no Location: {:?}", r.headers));
    let path = loc
        .strip_prefix("http://")
        .map(|rest| &rest[rest.find('/').unwrap_or(rest.len())..])
        .unwrap_or(loc);
    assert_eq!(resolve("/docs", path).0, "/docs/", "Location {loc:?}");
}

#[test]
fn eight_pages_and_two_assets_are_served() {
    let (_d, s) = start("docs-pages");
    for p in PAGES {
        let r = s.get(&format!("/docs/{p}.html"));
        assert_eq!(r.status, 200, "{p}.html: {}", r.status);
        assert!(
            r.header("content-type")
                .is_some_and(|c| c.starts_with("text/html")),
            "{p}.html: {:?}",
            r.headers
        );
        assert!(
            r.text().to_ascii_lowercase().contains("<html"),
            "{p}.html is not a page"
        );
    }
    let css = s.get("/docs/assets/site.css");
    assert_eq!(css.status, 200);
    assert!(
        css.header("content-type")
            .is_some_and(|c| c.starts_with("text/css")),
        "{:?}",
        css.headers
    );
    let jpg = s.get("/docs/assets/label.jpg");
    assert_eq!(jpg.status, 200);
    assert!(
        jpg.header("content-type")
            .is_some_and(|c| c.starts_with("image/jpeg")),
        "{:?}",
        jpg.headers
    );
    assert!(
        jpg.body.starts_with(&[0xFF, 0xD8, 0xFF]),
        "no JPEG SOI marker"
    );
    let img = image::load_from_memory_with_format(&jpg.body, image::ImageFormat::Jpeg)
        .expect("label.jpg decodes as a JPEG");
    assert!(img.width() > 0 && img.height() > 0);
}

/// The binary embeds the committed pages: what is served is byte for byte
/// what `docs/` holds (README "Docs site").
#[test]
fn served_pages_are_the_committed_files() {
    let (_d, s) = start("docs-committed");
    let docs = repo_root().join("docs");
    let mut files: Vec<String> = PAGES.iter().map(|p| format!("{p}.html")).collect();
    files.push("assets/site.css".into());
    files.push("assets/label.jpg".into());
    for f in files {
        let on_disk = fs::read(docs.join(&f)).unwrap_or_else(|e| panic!("docs/{f}: {e}"));
        let r = s.get(&format!("/docs/{f}"));
        assert_eq!(r.status, 200, "{f}");
        assert!(r.body == on_disk, "/docs/{f} differs from docs/{f}");
    }
}

/// The first `<nav …>…</nav>` of a page.
fn navbar(html: &str) -> Option<&str> {
    let i = html.find("<nav")?;
    let j = html[i..].find("</nav>")? + i + "</nav>".len();
    Some(&html[i..j])
}

#[test]
fn every_page_has_the_same_navbar_marking_only_itself() {
    let (_d, s) = start("docs-nav");
    let mut errs = Vec::new();
    let mut first: Option<(String, String)> = None;
    for p in PAGES {
        let path = format!("/docs/{p}.html");
        let html = s.get(&path).text();
        let Some(nav) = navbar(&html) else {
            errs.push(format!("{p}: no <nav>"));
            continue;
        };
        // Links all eight pages.
        let linked: BTreeSet<String> = attrs(nav, "href")
            .iter()
            .map(|h| resolve(&path, h).0)
            .collect();
        for q in PAGES {
            let want = format!("/docs/{q}.html");
            let alt = (q == "index").then(|| "/docs/".to_string());
            if !linked.contains(&want) && !alt.is_some_and(|a| linked.contains(&a)) {
                errs.push(format!("{p}: navbar does not link {q}.html ({linked:?})"));
            }
        }
        // Exactly one aria-current="page" in the whole page, on a link to itself.
        let marks = html.matches("aria-current=\"page\"").count()
            + html.matches("aria-current='page'").count();
        if marks != 1 {
            errs.push(format!("{p}: {marks} aria-current=\"page\" marks"));
        }
        if let Some(i) = nav.find("aria-current=\"page\"") {
            let tag_start = nav[..i].rfind('<').unwrap_or(0);
            let tag_end = nav[i..].find('>').map(|j| i + j).unwrap_or(nav.len());
            let tag = &nav[tag_start..tag_end];
            let hrefs = attrs(tag, "href");
            let me_ok = hrefs.iter().any(|h| {
                let r = resolve(&path, h).0;
                r == path || (p == "index" && r == "/docs/")
            });
            if !tag.starts_with("<a") || !me_ok {
                errs.push(format!(
                    "{p}: aria-current is on {tag:?}, not a link to {p}.html"
                ));
            }
        } else {
            errs.push(format!("{p}: the navbar marks no entry as current"));
        }
        // Same navbar everywhere, apart from where the mark sits.
        let norm = nav.replace(" aria-current=\"page\"", "");
        match &first {
            None => first = Some((p.to_string(), norm)),
            Some((fp, fnav)) if *fnav != norm => errs.push(format!(
                "{p}: navbar differs from {fp}'s:\n{norm}\n---\n{fnav}"
            )),
            _ => {}
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Every non-external link, fragment, stylesheet, image and CSS `url()` in
/// every page resolves on the server; every fragment names an id in its target.
#[test]
fn every_link_and_fragment_resolves() {
    let (_d, s) = start("docs-links");
    let mut cache: BTreeMap<String, (u16, String)> = BTreeMap::new();
    let mut fetch = |path: &str| -> (u16, String) {
        cache
            .entry(path.to_string())
            .or_insert_with(|| {
                let r = s.get(path);
                (r.status, r.text())
            })
            .clone()
    };
    let mut errs = Vec::new();
    let mut checked = 0;
    let mut fragments = 0;
    for p in PAGES {
        let base = format!("/docs/{p}.html");
        let (_, html) = fetch(&base);
        let mut refs = attrs(&html, "href");
        refs.extend(attrs(&html, "src"));
        for href in refs {
            if is_external(&href) || href.starts_with("data:") {
                continue;
            }
            let (target, frag) = resolve(&base, &href);
            let (status, body) = fetch(&target);
            checked += 1;
            if status != 200 {
                errs.push(format!("{p}.html: {href:?} -> {target} is {status}"));
                continue;
            }
            if let Some(f) = frag.filter(|f| !f.is_empty()) {
                fragments += 1;
                let ids = attrs(&body, "id");
                if !ids.contains(&f) {
                    errs.push(format!("{p}.html: {href:?} -> no id={f:?} in {target}"));
                }
            }
            if target.ends_with(".css") {
                for u in css_urls(&body) {
                    let (t, _) = resolve(&target, &u);
                    if fetch(&t).0 != 200 {
                        errs.push(format!("{target}: url({u}) -> {t} not served"));
                    }
                }
            }
        }
    }
    assert!(
        checked > PAGES.len() * 8,
        "only {checked} references found: link extraction broken?"
    );
    eprintln!("docs links: {checked} references, {fragments} fragments checked");
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Unknown names, the sources, files beside the server, the repo's own files
/// by absolute path, and traversal in every encoding: 404, never content.
#[test]
fn nothing_outside_the_site_is_reachable_under_docs() {
    let (d, mut s) = start("docs-traversal");
    let marker = "SQUINT-DOCS-TRAVERSAL-MARKER";
    // Bait in the server's working directory, where a disk-backed handler
    // would look.
    fs::create_dir_all(d.join("docs/src")).expect("mkdir");
    fs::write(d.join("docs/zz-bait.html"), marker).expect("write");
    fs::write(d.join("docs/src/index.html"), marker).expect("write");
    fs::write(d.join("Cargo.toml"), marker).expect("write");
    fs::write(d.join("bait.html"), marker).expect("write");
    let root = repo_root();
    let enc = |p: &Path| p.to_string_lossy().replace('/', "%2F");
    let repo_cargo = enc(&root.join("Cargo.toml"));
    let repo_src = enc(&root.join("docs/src/index.html"));
    let attempts: Vec<String> = vec![
        "/docs/nope.html".into(),
        "/docs/zz-bait.html".into(),
        "/docs/INDEX.HTML".into(),
        "/docs/index".into(),
        "/docs/index.htm".into(),
        "/docs/assets/".into(),
        "/docs/assets/nope.css".into(),
        "/docs/src/index.html".into(),
        "/docs/src/".into(),
        "/docs/test-targets.md".into(),
        "/docs/../Cargo.toml".into(),
        "/docs/../bait.html".into(),
        "/docs/..%2FCargo.toml".into(),
        "/docs/..%2Fbait.html".into(),
        "/docs/..%2F..%2F..%2F..%2FCargo.toml".into(),
        "/docs/%2E%2E%2FCargo.toml".into(),
        "/docs/%2e%2e/Cargo.toml".into(),
        "/docs/%252E%252E%252FCargo.toml".into(),
        "/docs/..%255CCargo.toml".into(),
        "/docs/..%5CCargo.toml".into(),
        "/docs/..\\Cargo.toml".into(),
        "/docs/assets/..%2F..%2FCargo.toml".into(),
        "/docs/assets/%2E%2E%2Fsrc%2Findex.html".into(),
        format!("/docs/{repo_cargo}"),
        format!("/docs/%2F{}", &repo_cargo[3..]),
        format!("/docs/{repo_src}"),
        "/docs/%2Fetc%2Fpasswd".into(),
        "/docs/index.html%00".into(),
        "/docs/index.html%00.css".into(),
        "/docs/%00".into(),
        "/docs/assets/site.css%00.html".into(),
        "/docs/%C0%AE%C0%AE%2FCargo.toml".into(),
        format!("/docs/{}.html", "a".repeat(5000)),
    ];
    let cargo_repo = fs::read_to_string(root.join("Cargo.toml")).expect("Cargo.toml");
    let mut errs = Vec::new();
    for a in &attempts {
        let r = http(s.port, "GET", a, &[]);
        let body = r.text();
        if body.contains(marker)
            || body.contains("[workspace]")
            || body.contains(cargo_repo.trim())
            || body.contains("root:")
        {
            errs.push(format!(
                "{a}: {} served a file from outside the site",
                r.status
            ));
        } else if r.status != 404 {
            errs.push(format!(
                "{a}: {} ({} bytes), expected 404",
                r.status,
                r.body.len()
            ));
        }
    }
    assert!(s.alive(), "server died: {}", s.stderr());
    assert_eq!(s.get("/docs/").status, 200, "site gone after the attempts");
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

#[test]
fn non_get_methods_on_docs_are_refused() {
    let (_d, s) = start("docs-methods");
    let mut errs = Vec::new();
    for path in [
        "/docs/",
        "/docs/index.html",
        "/docs/how.html",
        "/docs/assets/site.css",
        "/docs/assets/label.jpg",
        "/docs",
    ] {
        for m in ["POST", "PUT", "DELETE", "PATCH"] {
            let r = http(s.port, m, path, b"x=1");
            if !(400..500).contains(&r.status) {
                errs.push(format!("{m} {path}: {}", r.status));
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

#[test]
fn main_page_links_to_docs() {
    let (_d, s) = start("docs-mainlink");
    let r = s.get("/");
    assert_eq!(r.status, 200);
    let links: Vec<String> = attrs(&r.text(), "href")
        .iter()
        .map(|h| resolve("/", h).0)
        .collect();
    assert!(
        links.iter().any(|l| l == "/docs/"),
        "no link to /docs/ on /: {links:?}"
    );
}

/// Copies the repo's `docs/` and `scripts/` into a temp dir, so the check can
/// be broken without touching the tree.
fn site_copy(tag: &str) -> TempDir {
    let t = TempDir::new(tag);
    let root = repo_root();
    for d in ["docs", "scripts"] {
        let st = Command::new("cp")
            .args(["-R"])
            .arg(root.join(d))
            .arg(t.path())
            .status()
            .expect("cp");
        assert!(st.success(), "copying {d}");
    }
    t
}

fn site_sh(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new("sh")
        .arg(dir.join("scripts/site.sh"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run site.sh")
}

#[test]
fn site_check_passes_on_the_committed_pages() {
    let t = site_copy("site-clean");
    let o = site_sh(t.path(), &["--check"]);
    assert_eq!(o.status.code(), Some(0), "{}", describe(&o));
}

#[test]
fn site_check_fails_when_a_source_changes_without_reassembling() {
    let mut errs = Vec::new();
    for p in PAGES {
        let t = site_copy("site-stale");
        let src = t.join(&format!("docs/src/{p}.html"));
        let mut text = fs::read_to_string(&src).unwrap_or_else(|e| panic!("{p}: {e}"));
        text.push_str("\n<p>an edit nobody assembled</p>\n");
        fs::write(&src, text).expect("write");
        let o = site_sh(t.path(), &["--check"]);
        if o.status.success() {
            errs.push(format!(
                "docs/src/{p}.html edited: --check exit 0\n{}",
                describe(&o)
            ));
        }
        // Re-assembling makes it pass again.
        let w = site_sh(t.path(), &[]);
        let o = site_sh(t.path(), &["--check"]);
        if !w.status.success() || !o.status.success() {
            errs.push(format!(
                "{p}: after site.sh, --check still fails\n{}\n{}",
                describe(&w),
                describe(&o)
            ));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// The other direction: an assembled page edited by hand, or missing, is out
/// of date too.
#[test]
fn site_check_fails_when_an_assembled_page_is_edited_or_missing() {
    let t = site_copy("site-hand");
    let page = t.join("docs/how.html");
    let mut text = fs::read_to_string(&page).expect("read");
    text = text.replacen("</body>", "<p>hand edit</p></body>", 1);
    fs::write(&page, text).expect("write");
    let o = site_sh(t.path(), &["--check"]);
    assert!(
        !o.status.success(),
        "hand-edited docs/how.html: {}",
        describe(&o)
    );

    let t = site_copy("site-missing");
    fs::remove_file(t.join("docs/glossary.html")).expect("rm");
    let o = site_sh(t.path(), &["--check"]);
    assert!(
        !o.status.success(),
        "missing docs/glossary.html: {}",
        describe(&o)
    );
}

/// The check never writes: running it on a stale copy leaves every file as
/// it was.
#[test]
fn site_check_does_not_modify_anything() {
    let t = site_copy("site-readonly");
    let src = t.join("docs/src/use.html");
    let mut text = fs::read_to_string(&src).expect("read");
    text.push_str("\n<p>stale</p>\n");
    fs::write(&src, &text).expect("write");
    let snapshot = |dir: &Path| -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        for sub in ["docs", "docs/src", "docs/assets"] {
            for e in fs::read_dir(dir.join(sub)).expect("dir").flatten() {
                if e.path().is_file() {
                    m.insert(
                        format!("{sub}/{}", e.file_name().to_string_lossy()),
                        sha256_hex(&fs::read(e.path()).expect("read")),
                    );
                }
            }
        }
        m
    };
    let before = snapshot(t.path());
    let _ = site_sh(t.path(), &["--check"]);
    assert_eq!(snapshot(t.path()), before, "--check changed files");
}
