//! The docs site, carried in the binary and served under `/docs/`.
//!
//! The pages are assembled by `scripts/site.sh` from `docs/src/` and committed
//! under `docs/`; this module embeds those files. Only the names listed here
//! are ever served, so the path in the URL never reaches the filesystem.

use axum::extract::Path as UrlPath;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};

const HTML: &str = "text/html; charset=utf-8";

macro_rules! page {
    ($name:literal) => {
        (
            $name,
            HTML,
            include_bytes!(concat!("../../../docs/", $name)).as_slice(),
        )
    };
}

/// Name under `/docs/`, content type, bytes.
const FILES: &[(&str, &str, &[u8])] = &[
    page!("index.html"),
    page!("how.html"),
    page!("exact.html"),
    page!("use.html"),
    page!("record.html"),
    page!("embedded.html"),
    page!("measured.html"),
    page!("glossary.html"),
    (
        "assets/site.css",
        "text/css; charset=utf-8",
        include_bytes!("../../../docs/assets/site.css"),
    ),
    (
        "assets/label.jpg",
        "image/jpeg",
        include_bytes!("../../../docs/assets/label.jpg"),
    ),
];

fn serve(name: &str) -> Response {
    match FILES.iter().find(|(n, _, _)| *n == name) {
        Some((_, kind, bytes)) => ([(header::CONTENT_TYPE, *kind)], *bytes).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `/docs` has to end in a slash for the pages' relative links to resolve.
pub async fn redirect() -> Redirect {
    Redirect::permanent("/docs/")
}

pub async fn index() -> Response {
    serve("index.html")
}

pub async fn file(UrlPath(path): UrlPath<String>) -> Response {
    serve(&path)
}
