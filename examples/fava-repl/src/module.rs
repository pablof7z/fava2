//! Modules (`docs/specs/e2e-apps.md`, A72): the bindings of one crate's public items. A binding
//! is Rust that calls the item: one forward per function or method, carrying the item's Rust
//! signature and one doc line for help and completion.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use fava::By;

use crate::console::Console;
use crate::query::Mapping;
use crate::value::Value;
use crate::widget::{Drawing, Widget};

pub(crate) type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Why a call did not return a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The function or method returned `Err`: a binding `$e =` captures it (A49).
    Call(String),
    /// The REPL's own error: it ends a script, even under `$e =`.
    Repl(String),
}

impl Failure {
    /// A fava error, named by its `Debug` form.
    pub fn call(error: &impl Debug) -> Self {
        Self::Call(format!("{error:?}"))
    }

    pub fn repl(message: impl Into<String>) -> Self {
        Self::Repl(message.into())
    }

    pub(crate) fn message(&self) -> &str {
        match self {
            Self::Call(message) | Self::Repl(message) => message,
        }
    }
}

/// How a method takes its receiver (A69).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receiver {
    /// `&self`.
    Ref,
    /// `self`.
    Value,
}

/// One parameter: its Rust name and type, as the item declares them.
#[derive(Debug, Clone, Copy)]
pub struct Param {
    pub(crate) name: &'static str,
    pub(crate) ty: &'static str,
}

impl Param {
    pub const fn new(name: &'static str, ty: &'static str) -> Self {
        Self { name, ty }
    }

    /// Whether the call passes its argument by reference, so a variable is not consumed. A
    /// forward is a closure, so nothing can read its use of an argument; `ty` is checked against
    /// the item's signature by `bindings::tests`, so this cannot drift from it unnoticed.
    pub(crate) fn by_reference(&self) -> bool {
        self.ty.starts_with('&')
    }
}

/// What a forward is called with.
pub struct Call {
    pub(crate) this: Option<Value>,
    pub(crate) args: Vec<Value>,
    pub(crate) params: &'static [Param],
    pub(crate) passwords: Option<Console>,
}

type Forward = Arc<dyn Fn(Call) -> BoxFuture<Result<Value, Failure>> + Send + Sync>;

/// An associated function, a free function or a method.
#[derive(Clone)]
pub struct Function {
    pub(crate) name: &'static str,
    /// `None` for an associated or free function.
    pub(crate) receiver: Option<Receiver>,
    pub(crate) params: &'static [Param],
    /// The final parameter repeats zero or more times; earlier parameters remain required.
    pub(crate) variadic: bool,
    /// The Rust signature, as help shows it.
    pub(crate) signature: &'static str,
    pub(crate) doc: &'static str,
    /// A struct or struct-like enum variant, written `Path { field: expr }` (A11): its `params`
    /// are the fields in declaration order.
    pub(crate) record: bool,
    /// What a session names without calling it, to pass as an argument (A103).
    pub(crate) named: Option<Named>,
    forward: Forward,
}

/// What a path names without `(`.
#[derive(Clone)]
pub enum Named {
    /// A function from an event to values, which `flat_map` takes.
    Mapping(Mapping),
    /// A unit variant of `By`, which `sorted` takes.
    Order(By),
    /// A unit variant of a module-defined enum, such as `AuthAction::List`.
    Value(Value),
}

impl Function {
    /// A function whose forward is synchronous.
    pub fn sync(
        name: &'static str,
        receiver: Option<Receiver>,
        params: &'static [Param],
        signature: &'static str,
        doc: &'static str,
        forward: impl Fn(Call) -> Result<Value, Failure> + Send + Sync + 'static,
    ) -> Self {
        Self::asynchronous(name, receiver, params, signature, doc, move |call| {
            let result = forward(call);
            async move { result }
        })
    }

    /// A function whose forward awaits.
    pub fn asynchronous<F, Fut>(
        name: &'static str,
        receiver: Option<Receiver>,
        params: &'static [Param],
        signature: &'static str,
        doc: &'static str,
        forward: F,
    ) -> Self
    where
        F: Fn(Call) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Value, Failure>> + Send + 'static,
    {
        Self {
            name,
            receiver,
            params,
            variadic: false,
            signature,
            doc,
            record: false,
            named: None,
            forward: Arc::new(move |call| Box::pin(forward(call))),
        }
    }

    /// A struct or struct-like enum variant built from its fields, which the forward reads as
    /// arguments in `fields` order. `signature` is `Name { field: Type, .. }`.
    pub fn record(
        name: &'static str,
        fields: &'static [Param],
        signature: &'static str,
        doc: &'static str,
        forward: impl Fn(Call) -> Result<Value, Failure> + Send + Sync + 'static,
    ) -> Self {
        Self {
            record: true,
            ..Self::sync(name, None, fields, signature, doc, forward)
        }
    }

    /// A Rust function from an event to values, which a session names (`public_keys`) and
    /// passes to `flat_map`. `signature` is the item's own; calling it with `(..)` is an error.
    pub fn mapping(
        name: &'static str,
        params: &'static [Param],
        signature: &'static str,
        doc: &'static str,
        apply: Mapping,
    ) -> Self {
        Self {
            named: Some(Named::Mapping(apply)),
            ..Self::sync(name, None, params, signature, doc, move |_| {
                Err(Failure::repl(format!(
                    "`{name}` is passed by name, as in `flat_map({name})`, not called"
                )))
            })
        }
    }

    /// A unit variant of `By`, which a session names (`By::Count`) and passes to `sorted`.
    /// `signature` is the variant as Rust writes it; calling it with `(..)` is an error.
    pub fn order(name: &'static str, signature: &'static str, doc: &'static str, by: By) -> Self {
        Self {
            named: Some(Named::Order(by)),
            ..Self::sync(name, None, &[], signature, doc, move |_| {
                Err(Failure::repl(format!(
                    "`By::{name}` is a unit variant, written without `(`"
                )))
            })
        }
    }

    /// A unit variant of a bound enum, written without `(` (such as `AuthAction::List`).
    pub fn unit(
        name: &'static str,
        signature: &'static str,
        doc: &'static str,
        value: Value,
    ) -> Self {
        Self {
            named: Some(Named::Value(value)),
            ..Self::sync(name, None, &[], signature, doc, move |_| {
                Err(Failure::repl(format!(
                    "`{signature}` is a unit variant, written without `(`"
                )))
            })
        }
    }

    pub(crate) fn invoke(&self, call: Call) -> BoxFuture<Result<Value, Failure>> {
        (self.forward)(call)
    }

    /// Repeats the final parameter, including its move/borrow semantics, for remaining arguments.
    #[must_use]
    pub fn variadic(mut self) -> Self {
        self.variadic = true;
        self
    }
}

/// The bindings of one Rust type: its associated functions, its methods and the widget that
/// draws a live value of it at a terminal, if it has one.
#[derive(Clone)]
pub struct TypeBinding {
    pub(crate) name: &'static str,
    pub(crate) functions: Vec<Function>,
    pub(crate) widget: Option<Arc<dyn Drawing>>,
}

impl TypeBinding {
    pub fn new(name: &'static str, functions: Vec<Function>) -> Self {
        Self {
            name,
            functions,
            widget: None,
        }
    }

    /// Draws a `Live` that holds a value of this type, at a terminal (A85).
    #[must_use]
    pub fn with_widget(mut self, widget: impl Widget) -> Self {
        self.widget = Some(Arc::new(widget));
        self
    }
}

/// The bindings of one crate, named by the crate's Rust name.
#[derive(Clone)]
pub struct Module {
    pub(crate) name: &'static str,
    pub(crate) types: Vec<TypeBinding>,
    /// Methods this crate adds to a type another crate owns, as an extension trait does
    /// (`FavaFollows::follows` on `Fava`). They are callable like the owner's methods and do not
    /// make the type's name this module's.
    pub(crate) extensions: Vec<TypeBinding>,
    /// Free functions.
    pub(crate) functions: Vec<Function>,
}

impl Module {
    /// An empty module named by its crate's Rust name.
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            types: Vec::new(),
            extensions: Vec::new(),
            functions: Vec::new(),
        }
    }

    /// Adds a free function.
    #[must_use]
    pub fn function(mut self, function: Function) -> Self {
        self.functions.push(function);
        self
    }

    /// Adds a type with its functions and methods.
    #[must_use]
    pub fn with_type(mut self, binding: TypeBinding) -> Self {
        self.types.push(binding);
        self
    }

    /// Adds methods to a type another module binds. The binding's name is that type's.
    #[must_use]
    pub fn with_extension(mut self, binding: TypeBinding) -> Self {
        self.extensions.push(binding);
        self
    }
}

/// What the session can name: the mounted modules' paths, and every bound type's methods.
pub(crate) struct Registry {
    mounted: BTreeMap<&'static str, Module>,
    /// Methods are callable whatever crate their type is from (A72).
    methods: BTreeMap<&'static str, Vec<Function>>,
    /// A type's widget draws whatever crate the type is from, as its methods are called.
    widgets: BTreeMap<&'static str, Arc<dyn Drawing>>,
}

impl Registry {
    pub(crate) fn new(mounted: Vec<Module>) -> Self {
        let mut methods: BTreeMap<&'static str, Vec<Function>> = BTreeMap::new();
        let mut widgets = BTreeMap::new();
        for module in crate::bindings::all()
            .into_iter()
            .chain(mounted.iter().cloned())
        {
            for binding in module.types.into_iter().chain(module.extensions) {
                if let Some(widget) = binding.widget {
                    widgets.entry(binding.name).or_insert(widget);
                }
                let entry = methods.entry(binding.name).or_default();
                for function in binding.functions {
                    if function.receiver.is_some()
                        && !entry.iter().any(|known| known.name == function.name)
                    {
                        entry.push(function);
                    }
                }
            }
        }
        let pane = crate::pane::pane_type_binding();
        let entry = methods.entry(pane.name).or_default();
        for function in pane.functions {
            if function.receiver.is_some()
                && !entry.iter().any(|known| known.name == function.name)
            {
                entry.push(function);
            }
        }
        Self {
            mounted: mounted
                .into_iter()
                .map(|module| (module.name, module))
                .collect(),
            methods,
            widgets,
        }
    }

    /// The widget that draws a value of the Rust type `type_name`.
    pub(crate) fn widget(&self, type_name: &str) -> Option<Arc<dyn Drawing>> {
        self.widgets.get(type_name).cloned()
    }

    pub(crate) fn modules(&self) -> impl Iterator<Item = &Module> {
        self.mounted.values()
    }

    pub(crate) fn module(&self, name: &str) -> Option<&Module> {
        self.mounted.get(name)
    }

    /// The path with its module written out. A path starting with a mounted module's name is
    /// already full; any other first name is an item (type or function) of exactly one mounted
    /// module (A72).
    pub(crate) fn resolve(&self, path: &[String]) -> Result<Vec<String>, String> {
        let Some(first) = path.first() else {
            return Err("an empty path".to_owned());
        };
        if self.mounted.contains_key(first.as_str()) {
            return Ok(path.to_vec());
        }
        let owners: Vec<&str> = self
            .mounted
            .values()
            .filter(|module| {
                module.types.iter().any(|binding| binding.name == first)
                    || module
                        .functions
                        .iter()
                        .any(|function| function.name == first)
            })
            .map(|module| module.name)
            .collect();
        match owners.as_slice() {
            [] => Err(format!(
                "no module or item is named `{first}`; `help!()` lists the modules"
            )),
            [owner] => Ok(std::iter::once((*owner).to_owned())
                .chain(path.iter().cloned())
                .collect()),
            [rest @ .., last] => Err(format!(
                "{first} is in {} and {last}; write the full path",
                rest.join(", ")
            )),
        }
    }

    /// The method `name` of the Rust type `type_name`.
    pub(crate) fn method(&self, type_name: &str, name: &str) -> Option<&Function> {
        self.methods
            .get(type_name)?
            .iter()
            .find(|function| function.name == name)
    }

    pub(crate) fn methods_of(&self, type_name: &str) -> &[Function] {
        self.methods.get(type_name).map_or(&[], Vec::as_slice)
    }

    /// The associated or free function a path names, in a mounted module.
    pub(crate) fn function(&self, path: &[String]) -> Result<&Function, String> {
        let full = self.resolve(path)?;
        let [module, rest @ ..] = full.as_slice() else {
            return Err("an empty path".to_owned());
        };
        let Some(found) = self.mounted.get(module.as_str()) else {
            return Err(format!("no module is named `{module}`"));
        };
        match rest {
            [function] => found
                .functions
                .iter()
                .find(|candidate| candidate.name == function)
                .ok_or_else(|| format!("`{module}` has no function `{function}`")),
            [type_name, function] => found
                .types
                .iter()
                .find(|binding| binding.name == type_name)
                .ok_or_else(|| format!("`{module}` has no type `{type_name}`"))?
                .functions
                .iter()
                .find(|candidate| candidate.name == function && candidate.receiver.is_none())
                .ok_or_else(|| format!("`{module}::{type_name}` has no function `{function}`")),
            _ => Err(format!("`{}` is not a function", path.join("::"))),
        }
    }
}
