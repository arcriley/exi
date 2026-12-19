// src/engine.rs
//
// The grammar state machine shared by the EXI reader and writer.
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
// The Apache license grants a patent license from every contributor
// so that changes are not submitted that violate a contributor's own
// patents in order to extort users for a separate licensing fee.
//
//!
//! # Shape
//!
//! [`State`] holds everything a stream's grammars track: the top-level
//! state, the stack of open elements, and the built-in element grammars
//! learned so far, and the learning budget. The session string tables
//! are kept beside it, not in it, so a reader can decode an
//! event against a counting view of the tables (see [`Probe`]) while it
//! reads the state.
//!
//! An event is handled in three steps, the same for both sides:
//!
//! 1. [`State::table`] gives the current state's code table. The writer
//!    finds the production for its event in it; the reader reads a code
//!    and looks the production up.
//! 2. The event's content is coded: names, then the value.
//! 3. One `on_*` method moves the state: learning, the next state,
//!    pushing or popping an element.
//!
//! Step 3 never fails for a reason the input or the caller can fix,
//! except the depth and learning limits, which it checks before
//! changing anything.

use alloc::vec::Vec;

use hashbrown::HashMap;
use rustc_hash::FxBuildHasher;

use crate::grammar::builtin::{ElementGrammar, Keep, Learn, TopLevel};
use crate::grammar::informed::{
    ElementId, IProd, Schema, SimpleTypeId, TypeId,
};
use crate::grammar::{EventCode, Grammars, Terminal};
use crate::options::{Coding, SchemaId};
use crate::tables::{Initial, SessionTables, ValueRules};
use crate::{
    Error, ErrorKind, Limits, Name, NameId, Options, Preserve, Result,
};

mod codes;
mod probe;
mod wire;

use codes::Table;
pub(crate) use codes::{CachedTable, TopTables, WriteCode};
pub(crate) use probe::{Probe, TryTables};
#[cfg(feature = "compression")]
pub(crate) use wire::decode_value;
pub(crate) use wire::{
    DVal, Decoded, Prepared, decode, emit_value, lexical_string, owned_name,
    prepare, value_str,
};

pub(crate) const XSI_NIL: NameId = NameId { uri: 2, local: 0 };
pub(crate) const XSI_TYPE: NameId = NameId { uri: 2, local: 1 };

type Map<K, V> = HashMap<K, V, FxBuildHasher>;

pub(crate) fn err(kind: ErrorKind, detail: &'static str) -> Error {
    Error::new(kind, detail)
}

fn internal(detail: &'static str) -> Error {
    err(ErrorKind::Internal, detail)
}

/// Checks that this build can code a stream with `opts` and `g` (reader
/// and writer tables).
pub(crate) fn check_options(opts: &Options, g: &Grammars<'_>) -> Result<()> {
    match opts.coding() {
        Coding::ByteAligned => {}
        Coding::BitPacked if cfg!(feature = "bit-packed") => {}
        Coding::BitPacked => {
            return Err(err(
                ErrorKind::Unsupported,
                "bit-packed bodies need the feature bit-packed",
            ));
        }
        Coding::PreCompression | Coding::Compression
            if cfg!(feature = "compression") => {}
        Coding::PreCompression | Coding::Compression => {
            return Err(err(
                ErrorKind::Unsupported,
                "pre-compression and compression need the feature compression",
            ));
        }
    }
    let informed = g.set().schema.as_ref();
    match (opts.schema_id(), informed.is_some()) {
        (SchemaId::Nil, true) => {
            return Err(err(
                ErrorKind::Schema,
                "schemaId nil with schema-informed grammars",
            ));
        }
        (SchemaId::Id(_), false) => {
            return Err(err(
                ErrorKind::Schema,
                "schemaId names a schema but the grammars are schema-less",
            ));
        }
        (SchemaId::BuiltinTypes, _) => {
            return Err(err(
                ErrorKind::Unsupported,
                "schemaId \"\" (built-in types only)",
            ));
        }
        _ => {}
    }
    if let Some(s) = informed {
        if !opts.strict() && opts.self_contained() {
            return Err(err(
                ErrorKind::Unsupported,
                "self-contained elements with schema-informed grammars",
            ));
        }
        if opts.fragment() && s.fragment.is_none() {
            return Err(err(
                ErrorKind::Unsupported,
                "element fragment grammars",
            ));
        }
    }
    Ok(())
}

/// Resolve a lexical xsi:type with the innermost bindings first.
/// An unbound prefix stays in the local name (EXI §8.4.3, §8.5.4.4.1).
pub(crate) fn resolve_qname<'a>(
    text: &'a str,
    mut bindings: impl Iterator<Item = (&'a str, &'a str)>,
) -> Name<'a> {
    let (prefix, local) = text.split_once(':').unwrap_or(("", text));
    let uri = match prefix {
        "xml" => "http://www.w3.org/XML/1998/namespace",
        _ => bindings.find(|(p, _)| *p == prefix).map_or("", |(_, u)| u),
    };
    if prefix.is_empty() {
        Name::new(uri, local)
    } else if uri.is_empty() {
        Name::local(text)
    } else {
        Name::new(uri, local).with_prefix(prefix)
    }
}

/// Starts a stream with its grammar state and empty session partitions.
pub(crate) fn new_session<'g>(
    opts: Options,
    grammars: &'g Grammars<'g>,
    limits: Limits,
    make_tables: impl FnOnce(
        &'g Initial<'g>,
        ValueRules,
        &Limits,
    ) -> SessionTables<'g>,
) -> (State<'g>, SessionTables<'g>) {
    let rules = ValueRules::unbounded()
        .capacity(opts.value_partition_capacity())
        .max_length(opts.value_max_length());
    let tables = make_tables(grammars.initial(), rules, &limits);
    (State::new(opts, grammars, limits), tables)
}

/// Where an element is in its grammar.
#[derive(Copy, Clone, Debug)]
pub(crate) enum FrameKind {
    /// `content` false: StartTagContent; true: ElementContent.
    Builtin { grammar: usize, content: bool },
    /// State `state` of type `ty`. `tag`: in the start tag, which ends
    /// at the first event that is not an attribute. `fresh`: in the
    /// first start tag (state 0, entered by SE or non-strict xsi:type
    /// and kept by its own attribute loops), where xsi:type
    /// and xsi:nil are allowed. `empty`: xsi:nil was true, the grammar
    /// is TypeEmpty.
    ///
    /// The start tag matters because EXI gives start-tag states more
    /// added productions than content states when strict is off (EXI
    /// 8.5.4.4.1): the last attribute state and the first content
    /// state have the same productions but are two states.
    Informed {
        ty: TypeId,
        state: u32,
        tag: bool,
        fresh: bool,
        empty: bool,
        nillable: bool,
    },
}

#[derive(Copy, Clone, Debug)]
pub(crate) struct Frame {
    pub name: NameId,
    pub prefix: Option<u32>,
    pub kind: FrameKind,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Top {
    /// DocContent or FragmentContent.
    Content,
    /// DocEnd.
    End,
    /// After ED.
    Done,
}

/// How a value is coded.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    /// A string with the value tables.
    Str,
    /// A name: `xsi:type` in built-in grammars.
    QName,
    /// `xsi:nil` under strict: a Boolean.
    Nil,
    /// `xsi:type` under strict: a type's name.
    TypeName,
    Typed(SimpleTypeId),
    /// A typed value under `Preserve.lexicalValues`: a string, with the
    /// restricted character set of the type's representation (EXI Table
    /// 7-2).
    Lexical(SimpleTypeId),
    /// `xsi:nil` under `Preserve.lexicalValues`: a string with the
    /// Boolean character set, which still decides the grammar.
    NilText,
    /// `xsi:type` under `Preserve.lexicalValues`, not strict: a string
    /// that still decides the grammar. Its prefix is resolved with the
    /// namespace declarations in the stream (EXI §8.5.4.4.1).
    TypeText,
}

impl Slot {
    /// A typed xsi:nil and every xsi:type travel with the structure
    /// because they choose the grammar (EXI §9.2.1).
    pub(crate) fn in_value_channel(self, name: NameId) -> bool {
        matches!(self, Self::Str | Self::Typed(_) | Self::Lexical(_))
            && name != XSI_TYPE
    }
}

/// Open elements keep their index as the name table grows. Recursive
/// occurrences of a name share the same learned productions.
#[derive(Default)]
struct Builtins {
    index: Map<NameId, usize>,
    grammars: Vec<ElementGrammar>,
}

pub(crate) struct State<'g> {
    pub schema: Option<&'g Schema>,
    #[cfg(feature = "std")]
    grammars: &'g Grammars<'g>,
    /// Per-stream cache of built code tables; populated from `grammars`
    /// on first miss under `std`, so hot-path lookups avoid the mutex
    /// and `Arc` refcount churn.
    tables: core::cell::RefCell<crate::grammar::TableCache>,
    pub opts: Options,
    pub keep: Keep,
    table_flags: u16,
    pub limits: Limits,
    pub budget: u64,
    #[cfg(feature = "std")]
    top_tables: alloc::sync::Arc<TopTables>,
    #[cfg(not(feature = "std"))]
    informed_top: Option<codes::InformedTop>,
    /// Built-in tables owned by this stream. With std, these are needed
    /// only inside SC or after a fragment learns.
    builtin_top: Option<TopLevel>,
    pub top: Top,
    elems: Builtins,
    pub stack: Vec<Frame>,
    /// The grammar state outside each open self-contained element,
    /// innermost last.
    saved: Vec<Saved>,
}

/// What a self-contained element moves aside: everything learned, and
/// the open elements.
struct Saved {
    builtin_top: Option<TopLevel>,
    top: Top,
    elems: Builtins,
    stack: Vec<Frame>,
}

impl<'g> State<'g> {
    pub fn new(
        opts: Options,
        g: &'g Grammars<'g>,
        limits: Limits,
    ) -> State<'g> {
        let keep = Keep::from_options(&opts);
        let schema = g.set().schema.as_ref();
        #[cfg(feature = "std")]
        let top_tables = g.top_tables(&opts, keep);
        #[cfg(not(feature = "std"))]
        let top_tables = TopTables::new(schema, &opts, keep);
        State {
            schema,
            #[cfg(feature = "std")]
            grammars: g,
            tables: Default::default(),
            keep,
            table_flags: Self::keep_bits(opts.strict(), keep) << 4,
            budget: limits.get_max_learned_productions(),
            limits,
            #[cfg(feature = "std")]
            top_tables,
            #[cfg(not(feature = "std"))]
            informed_top: top_tables.informed,
            #[cfg(feature = "std")]
            builtin_top: None,
            #[cfg(not(feature = "std"))]
            builtin_top: Some(top_tables.builtin),
            top: Top::Content,
            elems: Builtins::default(),
            stack: Vec::new(),
            saved: Vec::new(),
            opts,
        }
    }

    /// Open elements, counting those outside self-contained elements
    /// once.
    pub fn depth(&self) -> u32 {
        (self.saved.iter().map(|s| s.stack.len()).sum::<usize>()
            + self.stack.len()
            - self.saved.len()) as u32
    }

    /// Inside a self-contained element.
    pub fn in_sc(&self) -> bool {
        !self.saved.is_empty()
    }

    /// The top level uses the fragment grammar: option `fragment`, or
    /// inside a self-contained element.
    fn fragment(&self) -> bool {
        self.opts.fragment() || self.in_sc()
    }

    /// After SC: moves the learned grammars and open elements aside and
    /// starts again from the fragment grammar (built-in grammars
    /// module, "Self-contained elements").
    pub fn begin_sc(&mut self) {
        let fresh_top = Some(TopLevel::fragment(self.keep));
        self.saved.push(Saved {
            builtin_top: core::mem::replace(&mut self.builtin_top, fresh_top),
            top: core::mem::replace(&mut self.top, Top::Content),
            elems: core::mem::take(&mut self.elems),
            stack: core::mem::take(&mut self.stack),
        });
    }

    /// After the self-contained element's ED: puts the outer state back
    /// and ends the element there as if it were an ordinary child.
    pub fn end_sc(&mut self) -> Result<()> {
        let s = self
            .saved
            .pop()
            .ok_or_else(|| internal("no self-contained element is open"))?;
        self.builtin_top = s.builtin_top;
        self.top = s.top;
        self.elems = s.elems;
        self.stack = s.stack;
        self.stack.pop().ok_or_else(|| {
            internal("a self-contained element without its frame")
        })?;
        Ok(())
    }

    pub fn lexical(&self) -> bool {
        self.opts.preserve().contains(Preserve::LEXICAL_VALUES)
    }

    pub fn prefixes(&self) -> bool {
        self.opts.preserve().contains(Preserve::PREFIXES)
    }

    fn schema(&self) -> Result<&'g Schema> {
        self.schema
            .ok_or_else(|| internal("schema-informed frame without a schema"))
    }

    /// Whether `code` is one of the productions a non-strict informed
    /// state adds, rather than one of its own.
    pub fn deviates(&self, code: EventCode) -> bool {
        code.len() > 1
            && matches!(
                self.stack.last().map(|f| f.kind),
                Some(FrameKind::Informed { .. })
            )
    }

    /// The schema production of the current informed state with
    /// terminal `t`.
    fn iprod(&self, t: Terminal, code: EventCode) -> Option<&'g IProd> {
        let f = self.stack.last()?;
        let FrameKind::Informed { ty, state, .. } = f.kind else {
            return None;
        };
        let td = self.schema?.ty(ty);
        let prods = td.state(state);
        if let [i] = code.parts() {
            if let Some(prod) = prods.get(*i as usize) {
                if prod.term == t {
                    return Some(prod);
                }
            }
        }
        prods.iter().find(|p| p.term == t)
    }

    /// True when the current state is an informed state 0 offering
    /// xsi:type or xsi:nil through the extra productions strict adds.
    pub fn xsi_slot(&self, t: Terminal) -> Option<Slot> {
        let f = self.stack.last()?;
        let FrameKind::Informed {
            ty,
            fresh: true,
            empty: false,
            nillable,
            ..
        } = f.kind
        else {
            return None;
        };
        let td = self.schema?.ty(ty);
        match t {
            Terminal::AT(XSI_TYPE) if td.castable => Some(Slot::TypeName),
            Terminal::AT(XSI_NIL) if nillable => {
                Some(if self.lexical() { Slot::NilText } else { Slot::Nil })
            }
            _ => None,
        }
    }

    /// How the value of an AT event with terminal `t`, code `code` and
    /// name `id` is coded.
    #[inline]
    pub fn at_slot(&self, t: Terminal, code: EventCode, id: NameId) -> Slot {
        if matches!(
            self.stack.last().map(|f| f.kind),
            Some(FrameKind::Builtin { .. })
        ) {
            return match (id == XSI_TYPE, self.lexical()) {
                (true, false) => Slot::QName,
                (true, true) => Slot::TypeText,
                _ => Slot::Str,
            };
        }
        if self.opts.strict() {
            if let Some(s) = self.xsi_slot(t) {
                return s;
            }
        } else if self.deviates(code) {
            // Added productions: xsi:type and xsi:nil typed as EXI
            // says; the rest untyped.
            return match (t, code.len()) {
                (Terminal::AT(XSI_TYPE), 2) if !self.lexical() => Slot::QName,
                (Terminal::AT(XSI_TYPE), 2) => Slot::TypeText,
                (Terminal::AT(XSI_NIL), 2) if !self.lexical() => Slot::Nil,
                (Terminal::AT(XSI_NIL), 2) => Slot::NilText,
                _ => Slot::Str,
            };
        }
        self.iprod(t, code)
            .and_then(|p| p.ty)
            .map_or(Slot::Str, |ty| self.typed_slot(ty))
    }

    /// How the value of a CH event with code `code` is coded.
    pub fn ch_slot(&self, code: EventCode) -> Slot {
        if self.deviates(code) {
            return Slot::Str;
        }
        self.iprod(Terminal::CH, code)
            .and_then(|p| p.ty)
            .map_or(Slot::Str, |ty| self.typed_slot(ty))
    }

    fn typed_slot(&self, ty: SimpleTypeId) -> Slot {
        if self.lexical() { Slot::Lexical(ty) } else { Slot::Typed(ty) }
    }

    /// Whether a declared CH leads to a state with an EE production.
    pub fn can_end_after_characters(&self, code: EventCode) -> bool {
        let (Some(schema), Some(prod), Some(FrameKind::Informed { ty, .. })) = (
            self.schema,
            self.iprod(Terminal::CH, code),
            self.stack.last().map(|f| f.kind),
        ) else {
            return false;
        };
        schema
            .ty(ty)
            .states
            .get(prod.next as usize)
            .is_some_and(|state| state.iter().any(|p| p.term == Terminal::EE))
    }

    /// The declaration an SE with terminal `t`, code `code` and name
    /// `id` enters, or `None` for a built-in element grammar.
    pub fn child_for(
        &self,
        t: Terminal,
        code: EventCode,
        id: NameId,
    ) -> Option<ElementId> {
        if self.deviates(code) {
            return self.schema?.global_named(id);
        }
        let schema = self.schema?;
        match self.stack.last() {
            None if self.in_sc() => None,
            None => {
                let (table, elems, _) = self.informed_top()?;
                let i = table.entries().iter().position(|(x, _)| *x == t)?;
                elems[i].or_else(|| schema.global_named(id))
            }
            Some(Frame { kind: FrameKind::Informed { .. }, .. }) => {
                match self.iprod(t, code) {
                    Some(IProd { elem: Some(e), .. }) => Some(*e),
                    _ => schema.global_named(id),
                }
            }
            // In a built-in grammar of a schema-informed stream, an
            // element with a global declaration uses it (XHTML inside
            // SVG's foreignObject, say).
            Some(_) => schema.global_named(id),
        }
    }

    /// Checks the depth limit for one more element.
    pub fn check_depth(&self) -> Result<()> {
        if self.depth() >= self.limits.get_max_depth() {
            return Err(err(ErrorKind::Limit, "max_depth reached"));
        }
        Ok(())
    }

    /// The state after an added production (`deviates`) that leaves the
    /// start tag (SE, CH, ER, CM, PI): from the start tag, the first
    /// content state; in content, the same.
    fn after_deviation(
        state: &mut u32,
        tag: &mut bool,
        fresh: &mut bool,
        content: u32,
    ) {
        if *tag {
            *state = content;
        }
        *tag = false;
        *fresh = false;
    }

    /// A move along a production of the state. An attribute keeps the
    /// start tag, and the first start tag while it loops to state 0;
    /// anything else ends the start tag.
    fn follow(
        state: &mut u32,
        tag: &mut bool,
        fresh: &mut bool,
        next: u32,
        attribute: bool,
    ) {
        *fresh = *fresh && attribute && *state == 0 && next == 0;
        *tag = *tag && attribute;
        *state = next;
    }

    pub fn follow_value(&mut self, next: u32, attribute: bool) -> Result<()> {
        let Some(FrameKind::Informed { state, tag, fresh, .. }) =
            self.stack.last_mut().map(|f| &mut f.kind)
        else {
            return Err(internal("typed value outside an informed element"));
        };
        Self::follow(state, tag, fresh, next, attribute);
        Ok(())
    }

    fn content_of(&self, ty: TypeId) -> Result<u32> {
        Ok(self.schema()?.ty(ty).content)
    }

    /// SE with terminal `t`, code `code` and name `id`: learns, moves
    /// the parent, pushes the child.
    pub fn on_se(
        &mut self,
        t: Terminal,
        code: EventCode,
        id: NameId,
        prefix: Option<u32>,
    ) -> Result<()> {
        self.check_depth()?;
        let dev = self.deviates(code);
        let child = self.child_for(t, code, id);
        // Everything that can fail is checked before anything changes:
        // a new element grammar and a learned production may each need
        // one unit of budget.
        let existing = match child {
            None => self.elems.index.get(&id).copied(),
            Some(_) => None,
        };
        let new_grammar = child.is_none() && existing.is_none();
        let learns =
            t == Terminal::SeAny
                && (self.stack.last().is_some_and(|f| {
                    matches!(f.kind, FrameKind::Builtin { .. })
                }) || (self.stack.is_empty()
                    && self.fragment()
                    && (self.informed_top().is_none() || self.in_sc())));
        if (new_grammar as u64 + learns as u64) > self.budget {
            return Err(err(
                ErrorKind::Limit,
                "max_learned_productions reached",
            ));
        }
        let next =
            if dev { None } else { self.iprod(t, code).map(|p| p.next) };
        let content = match self.stack.last().map(|f| f.kind) {
            Some(FrameKind::Informed { ty, .. }) => self.content_of(ty)?,
            _ => 0,
        };
        match self.stack.last_mut() {
            None => {
                if self.top != Top::Content {
                    return Err(internal("SE after the document element"));
                }
                if learns {
                    #[cfg(feature = "std")]
                    let table = self.builtin_top.get_or_insert_with(|| {
                        self.top_tables.builtin.clone()
                    });
                    #[cfg(not(feature = "std"))]
                    let table =
                        self.builtin_top.as_mut().expect("owned tables");
                    table.learn_fragment_se(id, &mut self.budget)?;
                }
                if !self.fragment() {
                    self.top = Top::End;
                }
            }
            Some(f) => match &mut f.kind {
                FrameKind::Builtin { grammar, content } => {
                    if t == Terminal::SeAny {
                        let g = &mut self.elems.grammars[*grammar];
                        if *content {
                            g.learn_content(Learn::SE(id), &mut self.budget)?;
                        } else {
                            g.learn_start_tag(Learn::SE(id), &mut self.budget)?;
                        }
                    }
                    *content = true;
                }
                FrameKind::Informed { state, tag, fresh, .. } => {
                    if dev {
                        Self::after_deviation(state, tag, fresh, content);
                    } else {
                        Self::follow(
                            state,
                            tag,
                            fresh,
                            next.ok_or_else(|| {
                                internal("SE without a production")
                            })?,
                            false,
                        );
                    }
                }
            },
        }
        let kind = match child {
            Some(e) => {
                let ed = self.schema()?.elem(e);
                FrameKind::Informed {
                    ty: ed.ty,
                    state: 0,
                    tag: true,
                    fresh: true,
                    empty: false,
                    nillable: ed.nillable,
                }
            }
            None => {
                let grammar = existing.unwrap_or_else(|| {
                    self.budget -= 1;
                    let i = self.elems.grammars.len();
                    self.elems.grammars.push(ElementGrammar::new(self.keep));
                    self.elems.index.insert(id, i);
                    i
                });
                FrameKind::Builtin { grammar, content: false }
            }
        };
        self.stack.push(Frame { name: id, prefix, kind });
        Ok(())
    }

    /// AT with terminal `t`, code `code` and name `id` (not xsi:type
    /// nor xsi:nil in an informed state).
    #[inline]
    pub fn on_at(
        &mut self,
        t: Terminal,
        code: EventCode,
        id: NameId,
    ) -> Result<()> {
        let f = self
            .stack
            .last()
            .ok_or_else(|| internal("AT outside an element"))?;
        if let FrameKind::Builtin { grammar, content } = f.kind {
            if content {
                return Err(internal("AT in element content"));
            }
            if t == Terminal::AtAny {
                let g = &mut self.elems.grammars[grammar];
                let l = if id == XSI_TYPE {
                    Learn::XsiType(id)
                } else {
                    Learn::AT(id)
                };
                g.learn_start_tag(l, &mut self.budget)?;
            }
            return Ok(());
        }
        // An untyped value of a declared attribute follows its declared
        // production. Other added attributes leave the state alone.
        if code.len() > 1
            && !(code.len() == 3 && matches!(t, Terminal::AT(_)))
        {
            return Ok(());
        }
        let prod = self
            .iprod(t, code)
            .ok_or_else(|| internal("AT without a production"))?;
        self.follow_value(prod.next, true)
    }

    /// Resolves xsi:type and checks strict casts. Readers report a grammar error
    /// and writers report an event they cannot encode.
    pub fn xsi_type(
        &self,
        slot: Slot,
        uri: &str,
        local: &str,
        kind: ErrorKind,
    ) -> Result<Option<TypeId>> {
        if matches!(slot, Slot::QName | Slot::TypeText) {
            return Ok(self.schema.and_then(|s| s.type_named(uri, local)));
        }
        let schema = self.schema.ok_or_else(|| internal("no schema"))?;
        let ty = schema.type_named(uri, local).ok_or_else(|| {
            err(kind, "xsi:type names no type of the schema")
        })?;
        let Some(FrameKind::Informed { ty: current, .. }) =
            self.stack.last().map(|f| f.kind)
        else {
            return Err(internal("xsi:type outside an informed element"));
        };
        if !schema.ty(current).casts.contains(&ty) {
            return Err(err(
                kind,
                "xsi:type names a type that does not derive from the element's type",
            ));
        }
        Ok(Some(ty))
    }

    /// A built-in grammar learns the attribute even when its value
    /// selects a schema type for the rest of this element.
    pub fn on_xsi_type(
        &mut self,
        term: Terminal,
        code: EventCode,
        ty: Option<TypeId>,
    ) -> Result<()> {
        if matches!(self.stack.last().map(|f| f.kind), Some(FrameKind::Builtin { .. })) {
            self.on_at(term, code, XSI_TYPE)?;
        }
        let Some(ty) = ty else { return Ok(()) };
        let f = self.stack.last_mut()
            .ok_or_else(|| internal("xsi:type outside an element"))?;
        let nillable = matches!(f.kind, FrameKind::Informed { nillable: true, .. });
        f.kind = FrameKind::Informed {
            ty,
            state: 0,
            tag: true,
            // A strict cast consumes the start tag's xsi:type choice.
            fresh: !self.opts.strict(),
            empty: false,
            nillable,
        };
        Ok(())
    }

    /// Strict xsi:nil.
    pub fn on_xsi_nil(&mut self, nil: bool) -> Result<()> {
        match self.stack.last_mut().map(|f| &mut f.kind) {
            Some(FrameKind::Informed { empty, .. }) => {
                // TypeEmpty is a first start tag too (EXIficient), so
                // `fresh` stays.
                *empty |= nil;
                Ok(())
            }
            _ => Err(internal("xsi:nil outside an informed element")),
        }
    }

    /// CH with code `code`.
    pub fn on_ch(&mut self, code: EventCode) -> Result<()> {
        let dev = self.deviates(code);
        let next = if dev {
            None
        } else {
            self.iprod(Terminal::CH, code).map(|p| p.next)
        };
        let content = match self.stack.last().map(|f| f.kind) {
            Some(FrameKind::Informed { ty, .. }) => self.content_of(ty)?,
            _ => 0,
        };
        let f = self
            .stack
            .last_mut()
            .ok_or_else(|| internal("CH outside an element"))?;
        match &mut f.kind {
            FrameKind::Builtin { grammar, content } => {
                // A one-part CH already names a learned production.
                if code.len() > 1 {
                    let g = &mut self.elems.grammars[*grammar];
                    if *content {
                        g.learn_content(Learn::CH, &mut self.budget)?;
                    } else {
                        g.learn_start_tag(Learn::CH, &mut self.budget)?;
                    }
                }
                *content = true;
            }
            FrameKind::Informed { state, tag, fresh, .. } => {
                if dev {
                    Self::after_deviation(state, tag, fresh, content);
                } else {
                    Self::follow(
                        state,
                        tag,
                        fresh,
                        next.ok_or_else(|| {
                            internal("CH without a production")
                        })?,
                        false,
                    );
                }
            }
        }
        Ok(())
    }

    /// EE: learns, pops, and returns the element that ended.
    pub fn on_ee(&mut self, code: EventCode) -> Result<Frame> {
        let f = *self
            .stack
            .last()
            .ok_or_else(|| internal("EE outside an element"))?;
        if let FrameKind::Builtin { grammar, content: false } = f.kind {
            if code.len() > 1 {
                self.elems.grammars[grammar]
                    .learn_start_tag(Learn::EE, &mut self.budget)?;
            }
        }
        self.stack.pop();
        Ok(f)
    }

    /// NS, CM, PI, DT, ER, with code `code`.
    pub fn on_misc(&mut self, t: Terminal, code: EventCode) -> Result<()> {
        let dev = self.deviates(code);
        let content = match self.stack.last().map(|f| f.kind) {
            Some(FrameKind::Informed { ty, .. }) => self.content_of(ty)?,
            _ => 0,
        };
        match self.stack.last_mut().map(|f| &mut f.kind) {
            Some(FrameKind::Builtin { content, .. }) => {
                if !*content && t != Terminal::NS {
                    *content = true;
                }
            }
            // NS stays in the start tag; ER, CM and PI leave it.
            Some(FrameKind::Informed { state, tag, fresh, .. })
                if dev && t != Terminal::NS =>
            {
                Self::after_deviation(state, tag, fresh, content)
            }
            _ => {}
        }
        Ok(())
    }

    pub fn on_ed(&mut self) {
        self.top = Top::Done;
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use crate::grammar::GrammarSet;
    use crate::strings::{GlobalConfig, GlobalStrings};

    #[test]
    fn shared_fragment_tables_keep_learning_local() -> Result<()> {
        let set = GrammarSet::schemaless();
        let strings = GlobalStrings::new(GlobalConfig::new())?;
        let grammars = set.attach(&strings)?;
        let opts = Options::builder().fragment(true).build()?;
        let mut first = State::new(opts.clone(), &grammars, Limits::new());
        let second = State::new(opts, &grammars, Limits::new());
        assert!(alloc::sync::Arc::ptr_eq(
            &first.top_tables,
            &second.top_tables
        ));

        let name = NameId { uri: 0, local: 0 };
        let code = first.table()?.code(Terminal::SeAny).unwrap();
        first.on_se(Terminal::SeAny, code, name, None)?;
        let ee = first.table()?.code(Terminal::EE).unwrap();
        first.on_ee(ee)?;
        assert_eq!(
            first.table()?.code(Terminal::SE(name)),
            Some(EventCode::new(&[0]))
        );
        assert_eq!(second.table()?.code(Terminal::SE(name)), None);
        assert_eq!(second.table()?.code(Terminal::SeAny), Some(code));

        let opts = Options::builder()
            .fragment(true)
            .preserve(Preserve::COMMENTS)
            .build()?;
        let with_comments = State::new(opts, &grammars, Limits::new());
        assert!(with_comments.table()?.code(Terminal::CM).is_some());
        assert!(second.table()?.code(Terminal::CM).is_none());
        Ok(())
    }
}
