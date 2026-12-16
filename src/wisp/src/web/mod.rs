//! Our own small web engine: fetch -> parse HTML -> apply CSS -> lay out -> draw. No JavaScript.
pub mod css; pub mod dom; pub mod layout; pub mod net; pub mod paint;
