//! The `export` attribute that `fava-uniffi` re-exports as `fava_uniffi::export`.
#![doc = include_str!("../README.md")]

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{Block, ImplItem, Item, ItemFn, ItemImpl, parse_macro_input, parse_quote};

/// Exports a function, or every method of an `impl` block, through UniFFI, running each call
/// inside the runtime `fava-uniffi` owns.
///
/// The arguments are `#[uniffi::export]`'s own. A synchronous body runs with the runtime entered,
/// so it can spawn as it would in a Rust app. An `async` body is polled with the runtime entered
/// on every poll, from whichever thread the foreign side polls it.
#[proc_macro_attribute]
pub fn export(arguments: TokenStream, item: TokenStream) -> TokenStream {
    let arguments = TokenStream2::from(arguments);
    let item = parse_macro_input!(item as Item);
    let item = match item {
        Item::Fn(function) => Item::Fn(enter_function(function)),
        Item::Impl(implementation) => Item::Impl(enter_methods(implementation)),
        other => {
            return syn::Error::new_spanned(
                other,
                "fava_uniffi::export applies to a function or an impl block",
            )
            .into_compile_error()
            .into();
        }
    };
    quote! {
        #[::uniffi::export(#arguments)]
        #item
    }
    .into()
}

fn enter_function(mut function: ItemFn) -> ItemFn {
    function.block = Box::new(enter(function.sig.asyncness.is_some(), &function.block));
    function
}

fn enter_methods(mut implementation: ItemImpl) -> ItemImpl {
    for item in &mut implementation.items {
        if let ImplItem::Fn(method) = item {
            method.block = enter(method.sig.asyncness.is_some(), &method.block);
        }
    }
    implementation
}

fn enter(is_async: bool, body: &Block) -> Block {
    if is_async {
        parse_quote!({
            ::fava_uniffi::in_runtime(async move #body).await
        })
    } else {
        parse_quote!({
            let _fava_uniffi_runtime = ::fava_uniffi::enter();
            #body
        })
    }
}
