//! Shared primitives: the logger trail, the app's HTTP client, and the JVM app's SQLite open.
//! Windows HTTP clients resolve hostnames through Google Public DNS (8.8.8.8 and 8.8.4.4).

pub mod file_uri;
pub mod http;
pub mod log;
pub mod sqlite;
