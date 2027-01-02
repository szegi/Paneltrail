// The functions that Aidoku sources call. Based on the test runner of aidoku-rs
// (https://github.com/Aidoku/aidoku-rs, MIT License, Copyright (c) 2022-2025 Skittyblock),
// changed for Paneltrail: requests go through ureq, and pictures drawn on a canvas or scripts run
// in a web view are not offered yet.
#![allow(dead_code, clippy::all)]

mod defaults;
mod defaults_imports;
mod env;
mod env_imports;
mod html;
mod html_imports;
pub mod limits;
mod net;
mod net_imports;
mod std_imports;
mod store;

pub use env::{FFIResult, Ptr, Rid, WasmEnv};

pub mod libs {
    pub use super::defaults::*;
    pub use super::html::*;
    pub use super::net::*;
    pub use super::store::*;
}

pub use libs::{DefaultValue, StoreItem, UserDefaults};
pub use net::agent;

use wasmer::*;

pub fn generate_imports(store: &mut Store, env: &FunctionEnv<WasmEnv>) -> Imports {
    imports! {
        "env" => {
            "abort" => Function::new_typed_with_env(store, env, env_imports::abort),
            "print" => Function::new_typed_with_env(store, env, env_imports::print),
            "sleep" => Function::new_typed_with_env(store, env, env_imports::sleep),
            "send_partial_result" => Function::new_typed_with_env(store, env, env_imports::send_partial_result),
        },
        "std" => {
            "destroy" => Function::new_typed_with_env(store, env, std_imports::destroy),
            "buffer_len" => Function::new_typed_with_env(store, env, std_imports::buffer_len),
            "read_buffer" => Function::new_typed_with_env(store, env, std_imports::read_buffer),
            "current_date" => Function::new_typed_with_env(store, env, std_imports::current_date),
            "utc_offset" => Function::new_typed_with_env(store, env, std_imports::utc_offset),
            "parse_date" => Function::new_typed_with_env(store, env, std_imports::parse_date),
        },
        "defaults" => {
            "get" => Function::new_typed_with_env(store, env, defaults_imports::get),
            "set" => Function::new_typed_with_env(store, env, defaults_imports::set),
        },
        "html" => {
            "parse" => Function::new_typed_with_env(store, env, html_imports::parse),
            "parse_fragment" => Function::new_typed_with_env(store, env, html_imports::parse_fragment),
            "escape" => Function::new_typed_with_env(store, env, html_imports::escape),
            "unescape" => Function::new_typed_with_env(store, env, html_imports::unescape),

            "kind" => Function::new_typed_with_env(store, env, html_imports::kind),

            "child_nodes" => Function::new_typed_with_env(store, env, html_imports::child_nodes),
            "has_attr" => Function::new_typed_with_env(store, env, html_imports::has_attr),
            "set_attr" => Function::new_typed_with_env(store, env, html_imports::set_attr),
            "remove_attr" => Function::new_typed_with_env(store, env, html_imports::remove_attr),

            "set_text" => Function::new_typed_with_env(store, env, html_imports::set_text),
            "set_html" => Function::new_typed_with_env(store, env, html_imports::set_html),
            "prepend" => Function::new_typed_with_env(store, env, html_imports::prepend),
            "append" => Function::new_typed_with_env(store, env, html_imports::append),
            "children" => Function::new_typed_with_env(store, env, html_imports::children),
            "base_uri" => Function::new_typed_with_env(store, env, html_imports::base_uri),
            "own_text" => Function::new_typed_with_env(store, env, html_imports::own_text),
            "data" => Function::new_typed_with_env(store, env, html_imports::data),
            "id" => Function::new_typed_with_env(store, env, html_imports::id),
            "tag_name" => Function::new_typed_with_env(store, env, html_imports::tag_name),
            "class_name" => Function::new_typed_with_env(store, env, html_imports::class_name),
            "has_class" => Function::new_typed_with_env(store, env, html_imports::has_class),
            "add_class" => Function::new_typed_with_env(store, env, html_imports::add_class),
            "remove_class" => Function::new_typed_with_env(store, env, html_imports::remove_class),

            "parent" => Function::new_typed_with_env(store, env, html_imports::parent),
            "siblings" => Function::new_typed_with_env(store, env, html_imports::siblings),
            "next" => Function::new_typed_with_env(store, env, html_imports::next),
            "previous" => Function::new_typed_with_env(store, env, html_imports::previous),

            "first" => Function::new_typed_with_env(store, env, html_imports::first),
            "last" => Function::new_typed_with_env(store, env, html_imports::last),
            "get" => Function::new_typed_with_env(store, env, html_imports::get),
            "size" => Function::new_typed_with_env(store, env, html_imports::size),

            "attr" => Function::new_typed_with_env(store, env, html_imports::attr),
            "outer_html" => Function::new_typed_with_env(store, env, html_imports::outer_html),
            "remove" => Function::new_typed_with_env(store, env, html_imports::remove),

            "select" => Function::new_typed_with_env(store, env, html_imports::select),
            "select_first" => Function::new_typed_with_env(store, env, html_imports::select_first),
            "text" => Function::new_typed_with_env(store, env, html_imports::text),
            "untrimmed_text" => Function::new_typed_with_env(store, env, html_imports::untrimmed_text),
            "html" => Function::new_typed_with_env(store, env, html_imports::html),
        },
        "net" => {
            "init" => Function::new_typed_with_env(store, env, net_imports::init),
            "send" => Function::new_typed_with_env(store, env, net_imports::send),
            "send_all" => Function::new_typed_with_env(store, env, net_imports::send_all),

            "set_url" => Function::new_typed_with_env(store, env, net_imports::set_url),
            "set_header" => Function::new_typed_with_env(store, env, net_imports::set_header),
            "set_body" => Function::new_typed_with_env(store, env, net_imports::set_body),
            "set_timeout" => Function::new_typed_with_env(store, env, net_imports::set_timeout),

            "data_len" => Function::new_typed_with_env(store, env, net_imports::data_len),
            "read_data" => Function::new_typed_with_env(store, env, net_imports::read_data),
            "get_image" => Function::new_typed_with_env(store, env, net_imports::get_image),
            "get_status_code" => Function::new_typed_with_env(store, env, net_imports::get_status_code),
            "get_url" => Function::new_typed_with_env(store, env, net_imports::get_url),
            "get_header" => Function::new_typed_with_env(store, env, net_imports::get_header),
            "html" => Function::new_typed_with_env(store, env, net_imports::html),

            "set_rate_limit" => Function::new_typed_with_env(store, env, net_imports::set_rate_limit),
        },
    }
}

/// Imports that are not offered (drawing on a canvas, scripts) answer with an error, so that a
/// source using them can still be loaded and the rest of it works.
pub fn fill_missing(store: &mut Store, module: &Module, imports: &mut Imports) {
    for import in module.imports().functions() {
        if imports.exists(import.module(), import.name()) {
            continue;
        }
        let ty = import.ty().clone();
        let results: Vec<Type> = ty.results().to_vec();
        let function = Function::new(store, &ty, move |_args| {
            Ok(results
                .iter()
                .map(|kind| match kind {
                    Type::I32 => Value::I32(-1),
                    Type::I64 => Value::I64(-1),
                    Type::F32 => Value::F32(-1.0),
                    Type::F64 => Value::F64(-1.0),
                    _ => Value::I32(-1),
                })
                .collect())
        });
        imports.define(import.module(), import.name(), function);
    }
}
