use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ast::expr::Expr;
use crate::ast::stmt::Stmt;

pub mod expr;
pub mod stmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

impl NodeId {
    fn next() -> Self {
        static NEXT_NODE_ID: AtomicUsize = AtomicUsize::new(0);
        Self(NEXT_NODE_ID.fetch_add(1, Ordering::Relaxed))
    }
}

impl Deref for NodeId {
    type Target = usize;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug)]
pub struct Ast {
    body: Vec<Stmt>,
    lines: SourceLines,
}

impl Ast {
    pub fn new(body: Vec<Stmt>, lines: SourceLines) -> Self {
        Self { body, lines }
    }

    pub fn body(&self) -> &[Stmt] {
        self.body.as_slice()
    }

    pub fn is_empty(&self) -> bool {
        self.body.is_empty()
    }

    /// Returns the source line associated with the given node ID.
    pub fn line(&self, id: NodeId) -> usize {
        self.lines.get(&id).copied().unwrap()
    }
}

#[derive(Debug, Clone, Default)]
pub struct SourceLines(HashMap<NodeId, usize>);

impl Deref for SourceLines {
    type Target = HashMap<NodeId, usize>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for SourceLines {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
