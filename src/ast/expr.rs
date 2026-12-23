use std::rc::Rc;

use crate::ast::NodeId;
use crate::ast::expr::ExprKind::Grouping;
use crate::value::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    // Integer arithmetic operators
    Add,
    Sub,
    Mul,
    Div,
    Neg,

    // Integer comparison operators
    Eq, // ==
    Ne, // !=
    Gt, // >
    Ge, // >=
    Lt, // <
    Le, // <=

    // Boolean operators
    Not,
    And,
    Or,
}

#[derive(Debug, Clone)]
pub struct Expr {
    id: NodeId,
    kind: ExprKind,
}

impl Expr {
    fn new(kind: ExprKind) -> Self {
        Self {
            id: NodeId::next_id(),
            kind,
        }
    }

    pub fn new_literal(value: Value) -> Self {
        Self::new(ExprKind::Literal(value))
    }

    pub fn new_var(name: String) -> Self {
        Self::new(ExprKind::Var(name))
    }

    pub fn new_grouping(expr: Expr) -> Self {
        Self::new(ExprKind::Grouping(GroupingExpr {
            expr: Rc::new(expr),
        }))
    }

    pub fn new_unary(op: Op, expr: Expr) -> Self {
        Self::new(ExprKind::Unary(UnaryExpr {
            op,
            operand: Rc::new(expr),
        }))
    }

    pub fn new_binary(op: Op, lhs: Expr, rhs: Expr) -> Self {
        Self::new(ExprKind::Binary(BinaryExpr {
            left: Rc::new(lhs),
            op,
            right: Rc::new(rhs),
        }))
    }

    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn kind(&self) -> &ExprKind {
        &self.kind
    }

    /// Consumes this expression and returns its node ID and literal value.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Literal`].
    pub fn unwrap_literal(self) -> (NodeId, Value) {
        let ExprKind::Literal(value) = self.kind else {
            panic!();
        };
        (self.id, value)
    }

    /// Consumes this expression and returns its node ID and variable name.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Var`].
    pub fn unwrap_var(self) -> (NodeId, String) {
        let ExprKind::Var(name) = self.kind else {
            panic!();
        };
        (self.id, name)
    }

    /// Consumes this expression and returns its node ID and grouping expression.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Grouping`].
    pub fn unwrap_grouping(self) -> (NodeId, GroupingExpr) {
        let ExprKind::Grouping(expr) = self.kind else {
            panic!();
        };
        (self.id, expr)
    }

    /// Consumes this expression and returns its node ID and unary expression.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Unary`].
    pub fn unwrap_unary(self) -> (NodeId, UnaryExpr) {
        let ExprKind::Unary(expr) = self.kind else {
            panic!();
        };
        (self.id, expr)
    }

    /// Consumes this expression and returns its node ID and binary expression.
    ///
    /// # Panics
    ///
    /// Panics if this expression is not [`ExprKind::Binary`].
    pub fn unwrap_binary(self) -> (NodeId, BinaryExpr) {
        let ExprKind::Binary(expr) = self.kind else {
            panic!();
        };
        (self.id, expr)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub enum ExprKind {
    Literal(Value),
    Var(String),
    Grouping(GroupingExpr),
    Unary(UnaryExpr),
    Binary(BinaryExpr),
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct GroupingExpr {
    pub expr: Rc<Expr>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct UnaryExpr {
    pub op: Op,
    pub operand: Rc<Expr>,
}

#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct BinaryExpr {
    pub left: Rc<Expr>,
    pub op: Op,
    pub right: Rc<Expr>,
}

impl From<Value> for Expr {
    fn from(value: Value) -> Self {
        Self::new_literal(value)
    }
}

impl From<GroupingExpr> for Expr {
    fn from(expr: GroupingExpr) -> Self {
        Self::new(Grouping(expr))
    }
}

impl From<UnaryExpr> for Expr {
    fn from(expr: UnaryExpr) -> Self {
        Self::new(ExprKind::Unary(expr))
    }
}

impl From<BinaryExpr> for Expr {
    fn from(expr: BinaryExpr) -> Self {
        Self::new(ExprKind::Binary(expr))
    }
}
