//! Thin bindings for the relay's retained request and its fixed filter updates.

use std::any::Any;
use std::sync::Arc;

use fava_live::Changes;
use fava_relay::{Req, ReqOptions};
use serde_json::{Value as Json, json};

use crate::convert;
use crate::module::{Function, Receiver, TypeBinding};
use crate::value::{AppObject, LiveView, Native, Value, progress_json};

use super::params;

pub(super) struct Options(pub(super) ReqOptions);

impl AppObject for Options {
    fn type_name(&self) -> &'static str {
        "ReqOptions"
    }
    fn render(&self) -> Json {
        json!({ "groupable": self.0.groupable })
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(super) struct Request(pub(super) Req);

impl AppObject for Request {
    fn type_name(&self) -> &'static str {
        "Req"
    }
    fn is_clone(&self) -> bool {
        false
    }
    fn render(&self) -> Json {
        json!({ "progress": progress_json(&self.0.progress().snapshot()) })
    }
    fn watch(&self) -> Vec<Changes> {
        vec![self.0.progress().changes()]
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub(super) fn request_value(request: Req) -> Value {
    Value::Native(Native::App(Arc::new(Request(request))))
}

pub(super) fn options_binding() -> TypeBinding {
    TypeBinding::new(
        "ReqOptions",
        vec![Function::sync(
            "default",
            None,
            params![],
            "pub fn default() -> ReqOptions",
            "Groupable relay request options with no callbacks.",
            |_| {
                Ok(Value::Native(Native::App(Arc::new(Options(
                    ReqOptions::default(),
                )))))
            },
        )],
    )
}

pub(super) fn request_binding() -> TypeBinding {
    TypeBinding::new(
        "Req",
        vec![
            Function::sync(
                "progress",
                Some(Receiver::Ref),
                params![],
                "pub fn progress(&self) -> Live<ReqProgress>",
                "This retained request's current relay progress.",
                |call| {
                    Ok(Value::Native(Native::Live(LiveView::new(
                        call.app::<Request>()?.0.progress(),
                        |progress| Value::from_json(progress_json(progress)),
                    ))))
                },
            ),
            Function::sync(
                "set_filters",
                Some(Receiver::Ref),
                params![("filters", "Vec<FilterSnapshot>")],
                "pub fn set_filters(&self, filters: Vec<FilterSnapshot>)",
                "Changes this same retained request's filters; the relay reuses existing coverage and backfills only what is new.",
                |call| {
                    let filters = call.convert(0, convert::filter_list)?;
                    call.app::<Request>()?
                        .0
                        .set_filters(filters.iter().map(fava::snapshot).collect());
                    Ok(Value::Null)
                },
            ),
        ],
    )
}
