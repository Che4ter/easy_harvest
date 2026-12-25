//! What the measures need of the sources: functions, structs, the types that stand in
//! declarations, what is public, and what tests assign.

use syn::visit::{self, Visit};
use syn::{
    BinOp, Expr, Field, FnArg, Generics, ImplItem, ImplItemConst, ImplItemFn, Item, ItemConst,
    ItemEnum, ItemFn, ItemImpl, ItemStatic, ItemStruct, ItemTrait, ItemType, Pat, ReturnType,
    Signature, TraitItemFn, Type, Visibility,
};

use crate::source::{Source, attributes_in_impl, attributes_of, is_test_only};

pub(crate) struct Function<'a> {
    /// The type of the `impl` block it stands in.
    pub(crate) owner: Option<String>,
    pub(crate) sig: &'a Signature,
    /// The lines between its braces that hold code: no comments, no blank lines.
    pub(crate) lines: usize,
}

/// A type in a declaration: of a field, parameter, result, alias or constant.
pub(crate) struct Typed<'a> {
    /// The name of the field, parameter or constant; empty for others.
    pub(crate) name: String,
    pub(crate) ty: &'a Type,
    pub(crate) line: usize,
    pub(crate) is_constant: bool,
}

pub(crate) struct Facts<'a> {
    pub(crate) source: &'a Source,
    pub(crate) functions: Vec<Function<'a>>,
    pub(crate) structs: Vec<&'a ItemStruct>,
    pub(crate) types: Vec<Typed<'a>>,
    /// Each result of a function and each alias, where an error type can stand.
    pub(crate) results: Vec<(&'a Type, usize)>,
    /// The names of the items declared `pub`, and their lines.
    pub(crate) public: Vec<(String, usize)>,
    /// The names in the declarations of public items: who uses the item needs them too.
    pub(crate) named_in_public: Vec<String>,
    /// The left sides of the assignments in tests.
    pub(crate) set_in_tests: Vec<(&'a Expr, usize)>,
    in_test: bool,
    owner: Option<String>,
}

impl<'a> Facts<'a> {
    pub(crate) fn of(source: &'a Source) -> Self {
        let mut facts = Self {
            source,
            functions: Vec::new(),
            structs: Vec::new(),
            types: Vec::new(),
            results: Vec::new(),
            public: Vec::new(),
            named_in_public: Vec::new(),
            set_in_tests: Vec::new(),
            in_test: source.is_test,
            owner: None,
        };
        facts.visit_file(&source.file);
        facts
    }

    fn typed(&mut self, name: &str, ty: &'a Type, line: usize) {
        self.types.push(Typed {
            name: name.to_owned(),
            ty,
            line,
            is_constant: false,
        });
    }

    fn constant(&mut self, vis: &Visibility, name: &syn::Ident, ty: &'a Type) {
        self.public_item(vis, name);
        self.types.push(Typed {
            name: name.to_string(),
            ty,
            line: name.span().start().line,
            is_constant: true,
        });
    }

    fn public_item(&mut self, vis: &Visibility, name: &syn::Ident) {
        if is_public(vis) && !self.in_test {
            let line = name.span().start().line;
            self.public.push((name.to_string(), line));
        }
    }

    fn function(&mut self, sig: &'a Signature, body: Option<&syn::Block>) {
        for input in &sig.inputs {
            if let FnArg::Typed(input) = input {
                let name = match &*input.pat {
                    Pat::Ident(name) => name.ident.to_string(),
                    _ => String::new(),
                };
                let line = sig.ident.span().start().line;
                self.typed(&name, &input.ty, line);
            }
        }
        if let ReturnType::Type(_, ty) = &sig.output {
            let line = sig.ident.span().start().line;
            self.typed("", ty, line);
            self.results.push((ty, line));
        }
        self.functions.push(Function {
            owner: self.owner.clone(),
            sig,
            lines: body.map_or(0, |body| self.lines_of(body)),
        });
    }

    fn lines_of(&self, body: &syn::Block) -> usize {
        let braces = body.brace_token.span;
        let (open, close) = (braces.open().start(), braces.close().start());
        let words = self.source.words.iter();
        let mut lines: Vec<_> = words
            .filter(|word| open < word.at && word.at < close)
            .map(|word| word.at.line)
            .collect();
        lines.dedup();
        lines.len()
    }
}

fn is_public(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Public(_))
}

/// All names in a type or declaration.
#[derive(Default)]
pub(crate) struct Names(pub(crate) Vec<String>);

impl Visit<'_> for Names {
    fn visit_ident(&mut self, i: &syn::Ident) {
        self.0.push(i.to_string());
    }
}

pub(crate) fn names_in(ty: &Type) -> Vec<String> {
    let mut names = Names::default();
    names.visit_type(ty);
    names.0
}

fn names_in_generics(generics: &Generics) -> Vec<String> {
    let mut names = Names::default();
    names.visit_generics(generics);
    names.0
}

fn names_in_signature(sig: &Signature) -> Vec<String> {
    let mut names = Names::default();
    names.visit_signature(sig);
    // Its own name is no use of it.
    names.0.retain(|name| sig.ident != name);
    names.0
}

impl<'a> Visit<'a> for Facts<'a> {
    fn visit_item(&mut self, i: &'a Item) {
        let before = self.in_test;
        self.in_test |= is_test_only(attributes_of(i));
        visit::visit_item(self, i);
        self.in_test = before;
    }

    fn visit_impl_item(&mut self, i: &'a ImplItem) {
        let before = self.in_test;
        self.in_test |= is_test_only(attributes_in_impl(i));
        visit::visit_impl_item(self, i);
        self.in_test = before;
    }

    fn visit_item_fn(&mut self, i: &'a ItemFn) {
        if !self.in_test {
            self.public_item(&i.vis, &i.sig.ident);
            if is_public(&i.vis) {
                self.named_in_public.extend(names_in_signature(&i.sig));
            }
            self.function(&i.sig, Some(&i.block));
        }
        visit::visit_item_fn(self, i);
    }

    fn visit_impl_item_fn(&mut self, i: &'a ImplItemFn) {
        if !self.in_test {
            self.public_item(&i.vis, &i.sig.ident);
            if is_public(&i.vis) {
                self.named_in_public.extend(names_in_signature(&i.sig));
            }
            self.function(&i.sig, Some(&i.block));
        }
        visit::visit_impl_item_fn(self, i);
    }

    fn visit_trait_item_fn(&mut self, i: &'a TraitItemFn) {
        if !self.in_test {
            self.named_in_public.extend(names_in_signature(&i.sig));
            self.function(&i.sig, i.default.as_ref());
        }
        visit::visit_trait_item_fn(self, i);
    }

    fn visit_item_impl(&mut self, i: &'a ItemImpl) {
        let owner = match &*i.self_ty {
            Type::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
            _ => None,
        };
        let before = std::mem::replace(&mut self.owner, owner);
        visit::visit_item_impl(self, i);
        self.owner = before;
    }

    fn visit_item_struct(&mut self, i: &'a ItemStruct) {
        if self.in_test {
            return;
        }
        self.public_item(&i.vis, &i.ident);
        self.structs.push(i);
        if is_public(&i.vis) {
            self.named_in_public.extend(names_in_generics(&i.generics));
        }
        visit::visit_item_struct(self, i);
    }

    fn visit_item_enum(&mut self, i: &'a ItemEnum) {
        if self.in_test {
            return;
        }
        self.public_item(&i.vis, &i.ident);
        if is_public(&i.vis) {
            for field in i.variants.iter().flat_map(|v| &v.fields) {
                self.named_in_public.extend(names_in(&field.ty));
            }
        }
        visit::visit_item_enum(self, i);
    }

    fn visit_field(&mut self, i: &'a Field) {
        if self.in_test {
            return;
        }
        let (name, line) = match &i.ident {
            Some(name) => (name.to_string(), name.span().start().line),
            None => (
                String::new(),
                syn::spanned::Spanned::span(&i.ty).start().line,
            ),
        };
        self.typed(&name, &i.ty, line);
        if is_public(&i.vis) {
            self.named_in_public.extend(names_in(&i.ty));
        }
    }

    fn visit_item_trait(&mut self, i: &'a ItemTrait) {
        if !self.in_test {
            self.public_item(&i.vis, &i.ident);
        }
        visit::visit_item_trait(self, i);
    }

    fn visit_item_type(&mut self, i: &'a ItemType) {
        if self.in_test {
            return;
        }
        self.public_item(&i.vis, &i.ident);
        let line = i.ident.span().start().line;
        self.typed("", &i.ty, line);
        self.results.push((&i.ty, line));
        if is_public(&i.vis) {
            self.named_in_public.extend(names_in(&i.ty));
        }
    }

    fn visit_item_const(&mut self, i: &'a ItemConst) {
        if !self.in_test {
            self.constant(&i.vis, &i.ident, &i.ty);
        }
    }

    fn visit_item_static(&mut self, i: &'a ItemStatic) {
        if !self.in_test {
            self.constant(&i.vis, &i.ident, &i.ty);
        }
    }

    fn visit_impl_item_const(&mut self, i: &'a ImplItemConst) {
        if !self.in_test {
            self.constant(&i.vis, &i.ident, &i.ty);
        }
    }

    fn visit_expr(&mut self, i: &'a Expr) {
        let left = match i {
            Expr::Assign(assign) => Some((&*assign.left, assign.eq_token.span.start().line)),
            Expr::Binary(binary) => match &binary.op {
                BinOp::AddAssign(sign) => Some((&*binary.left, sign.spans[0].start().line)),
                BinOp::SubAssign(sign) => Some((&*binary.left, sign.spans[0].start().line)),
                _ => None,
            },
            _ => None,
        };
        if self.in_test {
            self.set_in_tests.extend(left);
        }
        visit::visit_expr(self, i);
    }
}
