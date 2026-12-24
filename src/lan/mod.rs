//! Reading on other devices in the home network: a TV, a tablet, a phone or an e-reader opens a
//! page in its browser, picks a comic from the library and gets pages in the size of its screen.
//! This computer does the work; nothing is installed on the device.
//!
//! [`window`] shows the address and the code, [`server`] answers the browsers, [`pages`] makes
//! the pictures, and [`network`] finds out where this computer is.

mod access;
mod http;
mod network;
mod pages;
mod panels;
mod server;
mod window;

pub use panels::Guiding;
pub use server::Reached;
pub use window::Window;
