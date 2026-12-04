mod api;
mod cache;
mod cached;
mod download;
mod http;
mod validation;

#[cfg(test)]
mod tests;

// Re-export the public API
pub use api::download_and_cache_image;
pub use cached::cached_game_image;

// Re-export items needed by other modules in game_images
pub(super) use download::read_limited_response;
pub(super) use http::http_client;
pub(super) use http::is_allowed_image_url;
pub use http::is_allowed_redirect_host;
pub(super) use validation::validate_image_bytes;
