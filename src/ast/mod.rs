use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ast::expr::Expr;

pub mod expr;
pub mod stmt;

static NEXT_NODE_ID: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

impl NodeId {
    fn next_id() -> Self {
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
    body: Expr,
    lines: SourceLines,
}

impl Ast {
    pub fn new(expr: Expr, lines: SourceLines) -> Self {
        Self { body: expr, lines }
    }

    /// Returns the source line associated with the given node ID.
    pub fn line(&self, id: NodeId) -> usize {
        self.lines.get(&id).copied().unwrap()
    }

    #[cfg(test)]
    pub fn expr(&self) -> &Expr {
        &self.body
    }

    #[cfg(test)]
    pub fn into_expr(self) -> Expr {
        self.body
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
