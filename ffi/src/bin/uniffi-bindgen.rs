//! The uniffi bindgen binary, from the exact `uniffi` version pinned in this
//! crate's manifest (the `cli` feature). Running it through the workspace —
//! `cargo run -p clarity-ffi --bin uniffi-bindgen -- …` — keeps the bindings
//! generator and the library at the same version, which the generated code's
//! contract checksum assumes. This is the same two lines as `uniffi`'s own
//! `uniffi-bindgen.rs`.

fn main() {
    uniffi::uniffi_bindgen_main();
}
