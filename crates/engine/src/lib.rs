//! Tamis reads CSV files of any size in chunks that need nothing from each
//! other but one state out of four.

pub mod bytes;
pub mod clean;
pub mod column;
pub mod date;
pub mod distinct;
pub mod export;
pub mod fetch;
pub mod filter;
pub mod frequent;
pub mod hash;
pub mod json;
pub mod key;
pub mod marks;
pub mod masks;
pub mod message;
pub mod number;
pub mod order;
pub mod profile;
pub mod quotes;
pub mod records;
pub mod sample;
pub mod scale;
pub mod search;
pub mod synth;
pub mod text;
pub mod value;
pub mod view;
pub mod worker;
